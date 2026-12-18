//! topbar: a bar on every other monitor (#124), like Windows 11's: Start, the same pins and windows, the clock, and the
//! tray icons chosen for that monitor (#305). The system group stays on the primary one.
//! shortcut: always horizontal (a side bar or the dock is a plain strip here), the primary monitor's scale, no tooltips
//! or previews; a button with several windows steps through them. A right click opens the same menus as on the primary
//! bar (app menu, the bar menu, Start, the clock), over this bar at the click.
use super::*;
use super::workarea::{bar_rect, work};
use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, HMONITOR, MONITORINFOEXW};

thread_local! {
    static BARS: RefCell<Vec<(HWND, [i32; 4])>> = const { RefCell::new(Vec::new()) }; // window and its monitor (l, t, r, b)
    static HOT: Cell<(HWND, i32)> = const { Cell::new((null_mut(), NONE)) };
    static HIDDEN: RefCell<(u64, String)> = const { RefCell::new((0, String::new())) }; // (read at, the displays without a bar)
    static APPLIED: RefCell<Option<String>> = const { RefCell::new(None) }; // the list the bars and taskbars follow now
}

/// The displays without a taskbar (rust-settings' Display page writes the list), read at most once a second.
fn hidden() -> String {
    let now = unsafe { now_ms() };
    HIDDEN.with_borrow_mut(|(at, list)| {
        if now.saturating_sub(*at) > 1000 {
            (*at, *list) = (now, winrust_common::bar_displays::list());
        }
        list.clone()
    })
}

/// No taskbar on this display (`dev` is its GDI name, \\.\DISPLAY2). The main display is never asked.
fn hidden_display(list: &str, dev: &[u16]) -> bool {
    !list.is_empty() && winrust_common::bar_displays::monitor_key(dev).is_some_and(|k| winrust_common::bar_displays::listed(list, &k))
}

/// Explorer's taskbar `t` of another monitor sits on a display without a taskbar.
pub(crate) unsafe fn hidden_at(t: HWND) -> bool {
    let list = hidden();
    if list.is_empty() {
        return false;
    }
    let mut mi: MONITORINFOEXW = zeroed();
    mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    GetMonitorInfoW(MonitorFromWindow(t, MONITOR_DEFAULTTONEAREST), &mut mi as *mut _ as *mut MONITORINFO) != 0
        && mi.monitorInfo.dwFlags & 1 == 0 // MONITORINFOF_PRIMARY
        && hidden_display(&list, &mi.szDevice)
}

/// A display was taken off or put back on the list: the bars follow, and Explorer's taskbar comes back on a display that is
/// back on the list while the bar keeps to the primary monitor. Once a second, from the bar's timer.
pub(crate) unsafe fn follow_hidden() {
    let list = hidden();
    if APPLIED.with_borrow(|a| a.as_ref() == Some(&list)) {
        return;
    }
    sync();
    let hide = ours_to_hide();
    for t in tray().into_iter().skip(1).filter(|t| !t.is_null() && !hide.contains(t)) {
        ShowWindow(t, SW_SHOWNA);
    }
    hide_taskbar_if_shown();
    refresh_windows(); // the buttons follow at once: that display's windows move to the primary bar or back to their own
}

/// The monitor of `id` (`mon_id`) has a bar of its own. False for one without a taskbar: its windows go on the primary bar.
pub(crate) fn has_bar(id: isize) -> bool {
    bars().iter().any(|(_, m)| ((m[0] as i64) << 32 | (m[1] as i64 & 0xffff_ffff)) as isize == id)
}

fn off_marker() -> PathBuf {
    appdata_file("topbar-primary-only.txt")
}

pub(crate) fn enabled() -> bool {
    !off_marker().exists()
}

pub(crate) fn set_enabled(on: bool) {
    let _ = if on { std::fs::remove_file(off_marker()) } else { std::fs::write(off_marker(), "1") };
    if !on {
        for &t in unsafe { tray() }.iter().skip(1).filter(|&&t| !unsafe { hidden_at(t) }) {
            unsafe { ShowWindow(t, SW_SHOWNA) }; // our bars go: explorer's own come back on those monitors (not on a display without a taskbar)
        }
    }
}

fn bars() -> Vec<(HWND, [i32; 4])> {
    BARS.with_borrow(|b| b.clone())
}

fn rect([left, top, right, bottom]: [i32; 4]) -> RECT {
    RECT { left, top, right, bottom }
}

/// Every monitor but the primary one.
pub unsafe fn others() -> Vec<[i32; 4]> {
    monitors().into_iter().map(|(m, ..)| m).collect()
}

/// Every monitor but the primary one and its current work area, for the drift check in main.
pub(crate) unsafe fn work_areas() -> Vec<([i32; 4], [i32; 4])> {
    if !enabled() { return Vec::new(); }
    with_bar()
}

/// The other monitors that get a bar: all but the displays without a taskbar. (monitor rect, current work area)
unsafe fn with_bar() -> Vec<([i32; 4], [i32; 4])> {
    let list = hidden();
    monitors().into_iter().filter(|(.., dev)| !hidden_display(&list, dev)).map(|(m, w, _)| (m, w)).collect()
}

type Monitor = ([i32; 4], [i32; 4], [u16; 32]);

/// Every monitor but the primary one: (monitor rect, current work area, GDI name).
unsafe fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> i32 {
        let mut mi: MONITORINFOEXW = zeroed();
        mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(m, &mut mi as *mut _ as *mut MONITORINFO) != 0 && mi.monitorInfo.dwFlags & 1 == 0 {
            // MONITORINFOF_PRIMARY
            let (r, w) = (mi.monitorInfo.rcMonitor, mi.monitorInfo.rcWork);
            (*(lp as *mut Vec<Monitor>)).push(([r.left, r.top, r.right, r.bottom], [w.left, w.top, w.right, w.bottom], mi.szDevice));
        }
        1
    }
    let mut v: Vec<Monitor> = Vec::new();
    EnumDisplayMonitors(null_mut(), null(), Some(each), &mut v as *mut _ as LPARAM);
    v
}

fn height() -> i32 {
    if vert() { sc(BAR_H) } else { bar_h() }
}

/// True when the bar has to place itself again: some other monitor's work area is not what its bar reserves (#601).
/// `primary` is the primary monitor's (reserved, current) work area, `None` when it could not be read.
pub(crate) unsafe fn drifted(primary: Option<([i32; 4], [i32; 4])>) -> bool {
    let strip = if i18n::style::autohide() { 0 } else { height() };
    workarea::drifted(primary, &work_areas(), strip, at_top())
}

/// Creates, moves or removes the bars to match the monitors and settings. Called whenever the main bar is placed.
pub(crate) unsafe fn sync() {
    APPLIED.set(Some(hidden()));
    let want: Vec<[i32; 4]> = if enabled() { with_bar().into_iter().map(|(m, _)| m).collect() } else { Vec::new() };
    if bars().iter().map(|b| b.1).ne(want.iter().copied()) {
        release();
        let hi = GetModuleHandleW(null());
        let class = wide("topbar_second");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..zeroed() });
        let made = want.iter().map(|&m| (CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED, class.as_ptr(), null(), WS_POPUP, m[0], m[1], 1, 1, null_mut(), null_mut(), hi, null()), m)).collect();
        BARS.set(made);
    }
    for (w, m) in bars() {
        apply_opacity(w);
        material::apply(w);
        let b = bar_rect(m, height(), at_top());
        SetWindowPos(w, HWND_TOPMOST, b[0], b[1], b[2] - b[0], b[3] - b[1], SWP_NOACTIVATE);
        set_work_area(rect(wanted_work(m)));
        InvalidateRect(w, null(), 0);
    }
    update(BAR.load(Relaxed) as HWND);
}

/// The work area a bar's monitor should have.
fn wanted_work(m: [i32; 4]) -> [i32; 4] {
    work(m, if i18n::style::autohide() { 0 } else { height() }, at_top())
}

/// Hidden under a fullscreen window of its monitor, and with auto-hide while the pointer is away.
pub(crate) unsafe fn update(main: HWND) {
    let list = bars();
    if list.is_empty() {
        return;
    }
    let covered = fullscreen_monitors(main);
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    for (w, m) in list {
        let shown = IsWindowVisible(w) != 0;
        let b = bar_rect(m, height(), at_top());
        let edge = if at_top() { pt.y <= m[1] } else { pt.y >= m[3] - 1 };
        let over = pt.x >= b[0] && pt.x < b[2] && (edge || (shown && pt.y >= b[1] && pt.y < b[3]));
        let hides = match i18n::style::autohide_mode() {
            i18n::style::AutoHide::Always => true,
            i18n::style::AutoHide::Smart => front_covers(w, b),
            i18n::style::AutoHide::Off => false,
        };
        let show = !covered.contains(&m) && (!hides || over || fly::any_open());
        if show != shown {
            if show {
                SetWindowPos(w, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            } else {
                ShowWindow(w, SW_HIDE);
            }
        }
    }
}

pub(crate) unsafe fn invalidate() {
    for (w, _) in bars() {
        InvalidateRect(w, null(), 0);
    }
}

/// Removes the bars and gives their strips back.
pub(crate) unsafe fn release() {
    for (w, _) in BARS.take() {
        material::forget(w);
        DestroyWindow(w);
    }
    restore_work_areas();
}

/// Also for `--restore`: a killed bar's strips are still reserved.
pub(crate) unsafe fn restore_work_areas() {
    for m in others() {
        set_work_area(rect(m));
    }
}

/// (left of the first button, button width) for `n` buttons on a bar `w` wide whose right `side` pixels hold the tray
/// and the clock. Centred on the whole bar like the main one, pushed left only when the row would reach the right group;
/// keeping `side` free at both ends halved the room on a narrow (portrait) monitor and shrank every button.
fn row(w: i32, n: i32, gap: i32, min: i32, max: i32, side: i32, left: bool) -> (i32, i32) {
    let n = n.max(1);
    let room = (w - side - 2 * gap).max(1);
    let bw = ((room + gap) / n - gap).clamp(min, max);
    let used = n * (bw + gap) - gap;
    (if left { gap } else { ((w - used) / 2).min(w - side - gap - used).max(gap) }, bw)
}

/// (smallest, largest compact, largest labeled) button width in never-combine mode: the main bar's (`buttons::layout`),
/// so both follow the chosen bar size.
fn limits() -> (i32, i32, i32) {
    let s = i18n::style::bar_size() as usize % 3;
    (sc(16), sc(44 + [-6, 0, 8][s]), sc(160 + [-12, 0, 20][s]))
}

/// The right group's width: the clock, the chevron and the `kept` tray icons this monitor shows (what `tray_x` draws).
fn side_w(kept: usize) -> i32 {
    clock_w() + (kept as i32 + 1) * sc(TRAY_W)
}

/// A button is about 1.5x the icon wide with a hair of air between buttons: tighter than Windows' 8 px padding so the row
/// stays compact while the icons themselves are large (24 px through the app icon size, see `icon_px`).
const BTN_W: i32 = 36; // button width, logical px
const BTN_GAP: i32 = 2; // gap between buttons, logical px

fn clock_w() -> i32 {
    sc(96)
}

const CHEV: i32 = -20; // chooses the tray icons of this monitor
const TRAY_W: i32 = 28; // one tray cell, logical px

/// topbar-tray-monitors.txt: one "left,top<TAB>icon key" line per icon kept on a monitor.
fn kept(file: &str, monitor: [i32; 4]) -> Vec<String> {
    let id = format!("{},{}\t", monitor[0], monitor[1]);
    file.lines().filter_map(|l| l.strip_prefix(&id)).map(str::to_string).collect()
}

fn flipped(file: &str, monitor: [i32; 4], key: &str) -> String {
    let line = format!("{},{}\t{key}", monitor[0], monitor[1]);
    let mut v: Vec<&str> = file.lines().filter(|l| *l != line).collect();
    if v.len() == file.lines().count() {
        v.push(&line);
    }
    v.join("\n")
}

fn tray_file() -> PathBuf {
    appdata_file("topbar-tray-monitors.txt")
}

thread_local! {
    static KEPT: RefCell<Option<String>> = const { RefCell::new(None) }; // the file, read once: paint asks all the time
}

fn kept_file() -> String {
    KEPT.with_borrow_mut(|k| k.get_or_insert_with(|| std::fs::read_to_string(tray_file()).unwrap_or_default()).clone())
}

fn monitor_of(hwnd: HWND) -> [i32; 4] {
    bars().into_iter().find(|b| b.0 == hwnd).map_or([0; 4], |b| b.1)
}

/// Indices into TAPPS of the running icons this bar shows.
fn icons(hwnd: HWND) -> Vec<usize> {
    let keys = kept(&kept_file(), monitor_of(hwnd));
    TAPPS.with_borrow(|t| (0..t.len()).filter(|&i| !t[i].hidden && keys.contains(&t[i].key)).collect())
}

/// Left edge of tray cell `k` (the chevron is the leftmost, k = 0) on a bar `width` wide with `n` icons.
fn tray_x(width: i32, n: usize, k: usize) -> i32 {
    width - clock_w() - (n as i32 + 1 - k as i32) * sc(TRAY_W)
}

fn tray_icon_bounds(client: RECT, count: usize, slot: usize) -> RECT {
    let size = sc(16);
    let left = tray_x(client.right, count, slot + 1) + (sc(TRAY_W) - size) / 2;
    let top = client.bottom / 2 - size / 2;
    RECT { left, top, right: left + size, bottom: top + size }
}

pub(super) unsafe fn tray_icon_rects(index: usize) -> Vec<(HWND, RECT)> {
    bars().into_iter().filter_map(|(window, _)| {
        if IsWindowVisible(window) == 0 { return None; }
        let shown = icons(window);
        let slot = shown.iter().position(|&i| i == index)?;
        let mut client = RECT::default();
        (GetClientRect(window, &mut client) != 0)
            .then_some((window, tray_icon_bounds(client, shown.len(), slot)))
    }).collect()
}

unsafe fn choose(hwnd: HWND) {
    let monitor = monitor_of(hwnd);
    let keys = kept(&kept_file(), monitor);
    let all: Vec<(String, String)> = TAPPS.with_borrow(|t| t.iter().filter(|x| !x.hidden).map(|x| (x.key.clone(), x.tip.lines().next().unwrap_or("").trim().to_string())).collect());
    let items = all.iter().map(|(key, tip)| fly::MItem::new(if tip.is_empty() { key.clone() } else { tip.clone() }).on(keys.contains(key))).collect();
    let head = (null_mut(), "\u{E7F4}", t!("Значки на этом мониторе", "Icons on this monitor", ja: "このモニターのアイコン", pt: "Ícones neste monitor", zh: "此显示器上的图标", es: "Iconos en este monitor", de: "Symbole auf diesem Monitor", fr: "Icônes sur cet écran", tr: "Bu ekrandaki simgeler", tw: "此顯示器上的圖示").to_string(), t!("Нажмите, чтобы показать или убрать", "Click to show or hide", ja: "クリックで表示 / 非表示", pt: "Clique para mostrar ou ocultar", zh: "点击显示或隐藏", es: "Haz clic para mostrar u ocultar", de: "Klicken zum Ein- oder Ausblenden", fr: "Cliquez pour afficher ou masquer", tr: "Göstermek veya gizlemek için tıkla", tw: "按一下以顯示或隱藏").to_string());
    let mut b: RECT = zeroed();
    GetWindowRect(hwnd, &mut b);
    fly::menu((b.left + b.right) / 2, Some(head), items, move |i| {
        if let Some((key, _)) = all.get(i) {
            let new = flipped(&kept_file(), monitor, key);
            let _ = std::fs::write(tray_file(), &new);
            KEPT.set(Some(new));
            invalidate();
        }
    });
    fly::move_to_bar(fly::Kind::Menu, b, at_top());
}

/// The BTNS indices this bar shows, Start first.
unsafe fn shown(w: HWND) -> Vec<usize> {
    if crate::opt(crate::Opt::OwnMonitor) == 0 {
        return (0..BTNS.with_borrow(|b| b.len())).collect();
    }
    let m = crate::mon_id(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST));
    BTNS.with_borrow(|b| {
        let own = |i: &usize| b[*i].mon == m;
        // Start, then pins with no window here (their primary entry launches), then this monitor's buttons
        let idle = |i: &usize| *i > 0 && b[*i].mon == 0 && b[*i].pin.is_some() && !b.iter().any(|o| o.mon == m && o.pin == b[*i].pin);
        std::iter::once(0).chain((0..b.len()).filter(idle)).chain((0..b.len()).filter(own)).collect()
    })
}

/// Each button's (x, width) on a bar `width` wide that shows `kept` tray icons. Reserving room for up to 8 tray icons
/// of the whole tray here, as before, squeezed the buttons on bars that show only a few of them.
unsafe fn slots(width: i32, list: &[usize], kept: usize) -> Vec<(i32, i32)> {
    let gap = sc(BTN_GAP);
    let side = side_w(kept);
    if !crate::uncombine() {
        let (x0, bw) = row(width, list.len() as i32, gap, sc(16), sc(BTN_W), side, i18n::style::align_left());
        return (0..list.len()).map(|slot| (x0 + slot as i32 * (bw + gap), bw)).collect();
    }
    let own = crate::opt(crate::Opt::OwnMonitor) != 0;
    let labeled: Vec<bool> = BTNS.with_borrow(|btns| {
        list.iter()
            .map(|&i| i > 0 && btns.get(i).is_some_and(|b| !(own && b.mon == 0) && !b.wins.is_empty()))
            .collect()
    });
    let labeled_n = labeled.iter().filter(|&&on| on).count() as i32;
    let compact_n = labeled.len() as i32 - labeled_n;
    let avail = (width - side - 2 * gap).max(1);
    let (icon_min, icon_max, label_max) = limits();
    let (bw, lw) = crate::compute_widths(avail, gap, compact_n, labeled_n, icon_min, icon_max, label_max, false);
    let row_w = compact_n * bw + labeled_n * lw + (labeled.len() as i32 - 1).max(0) * gap;
    let right_limit = width - side - gap - row_w;
    let mut cur = if i18n::style::align_left() { gap } else { ((width - row_w) / 2).min(right_limit).max(gap) };
    labeled
        .into_iter()
        .map(|on| {
            let w_i = if on { lw } else { bw };
            let out = (cur, w_i);
            cur += w_i + gap;
            out
        })
        .collect()
}

/// CLOCK, CHEV, TAPP + the icon's place on this bar, a button index (0 = Start) or NONE.
unsafe fn hit(w: HWND, x: i32) -> i32 {
    let mut r: RECT = zeroed();
    GetClientRect(w, &mut r);
    if x >= r.right - clock_w() {
        return CLOCK;
    }
    let n_icons = icons(w).len();
    if x >= tray_x(r.right, n_icons, 0) {
        let k = ((x - tray_x(r.right, n_icons, 0)) / sc(TRAY_W).max(1)) as usize;
        return if k == 0 { CHEV } else { TAPP + k as i32 - 1 };
    }
    let list = shown(w);
    slots(r.right, &list, n_icons).iter().enumerate().find(|&(_, &(sx, sw))| x >= sx && x < sx + sw).map_or(NONE, |(idx, _)| list[idx] as i32)
}

unsafe fn paint(hwnd: HWND) {
    let material = material::apply(hwnd);
    let mut ps: PAINTSTRUCT = zeroed();
    let wdc = BeginPaint(hwnd, &mut ps);
    let mut cr: RECT = zeroed();
    GetClientRect(hwnd, &mut cr);
    let alpha = bar_alpha();
    let dc = CreateCompatibleDC(wdc);
    let (bmp, bits) = back_buffer(wdc, cr.right, cr.bottom, material || alpha < 255);
    let old = SelectObject(dc, bmp);
    SetBkMode(dc, TRANSPARENT as i32);
    let [f_txt, f_small, _, f_bold] = bar_fonts();
    let of = SelectObject(dc, f_txt);
    fill(dc, cr, pal().bg, 0);
    let edge = if at_top() { cr.bottom - 1 } else { 0 };
    fill(dc, RECT { left: 0, top: edge, right: cr.right, bottom: edge + 1 }, pal().line, 0);
    let bg = background(bits, cr.right, cr.bottom);

    let (top, bot) = (sc(4), cr.bottom - sc(4));
    let mid = (top + bot) / 2;
    let hot = if HOT.get().0 == hwnd { HOT.get().1 } else { NONE };
    let fg = GetForegroundWindow();
    let list = shown(hwnd);
    let kept = icons(hwnd);
    let slots = slots(cr.right, &list, kept.len());
    BTNS.with_borrow(|btns| {
        for (slot, &i) in list.iter().enumerate() {
            let Some(b) = btns.get(i) else { continue };
            let (x, bw) = slots[slot];
            let r = RECT { left: x, top, right: x + bw, bottom: bot };
            let away = crate::opt(crate::Opt::OwnMonitor) != 0 && b.mon == 0;
            let labeled = crate::uncombine() && i > 0 && !away && !b.wins.is_empty() && bw > sc(60);
            let act = !away && b.wins.contains(&fg);
            let att = !act && FLASH.with_borrow(|f| b.wins.iter().any(|w| f.contains(w)));
            if att {
                fill(dc, r, mix(pal().bg, pal().accent, 0.4), sc(8));
            } else if act {
                fill(dc, r, mix(pal().active, pal().accent, 0.12), sc(8));
            } else if hot == i as i32 {
                fill(dc, r, pal().hover, sc(8));
            } else if labeled {
                fill(dc, r, mix(pal().bg, pal().text, 0.05), sc(8));
            }
            if i == 0 {
                // four tiles, about as large as the app icons
                let (t, g, cx) = (sc(10), sc(2).max(1), (r.left + r.right) / 2);
                for (dx, dy) in [(-1, -1), (0, -1), (-1, 0), (0, 0)] {
                    let (px, py) = (cx + if dx < 0 { -t - g } else { g }, mid + if dy < 0 { -t - g } else { g });
                    fill(dc, RECT { left: px, top: py, right: px + t, bottom: py + t }, pal().accent, sc(3));
                }
                continue;
            }
            let ic = match b.pin {
                Some(p) => PINS.with_borrow(|pins| pins.get(p).map_or(null_mut(), |p| p.icon)),
                None => b.icon,
            };
            let ic = if ic.is_null() { b.wins.first().map_or(ic, |&w| icon_of(w)) } else { ic };
            if labeled {
                let isz = icon_px().min(labeled_icon_cap()).min((bot - top - sc(8)).max(sc(12)));
                let ix = x + sc(8);
                task_icon(dc, ic, ix, mid - isz / 2 - sc(1), isz, att, &b.wins);
                let min = b.wins.iter().all(|&w| IsIconic(w) != 0);
                let tc = if act || att { pal().text } else if min { mix(pal().dim, pal().text, 0.3) } else { mix(pal().text, pal().dim, 0.15) };
                text(dc, &b.title, RECT { left: ix + isz + sc(6), top, right: x + bw - sc(8), bottom: bot - sc(2) }, tc, DT_LEFT);
                let pw = if act { sc(24) } else { sc(8) };
                let col = if act || att { pal().accent } else if min { mix(pal().dim, pal().bg, 0.45) } else { pal().dim };
                app_mark(dc, RECT { left: x + (bw - pw) / 2, top: bot - sc(4), right: x + (bw + pw) / 2, bottom: bot - sc(1) }, bw, &b.wins, col, act || att, false);
            } else {
                let isz = icon_px().min(bw - sc(6));
                task_icon(dc, ic, x + (bw - isz) / 2, mid - isz / 2 - sc(2), isz, att, &b.wins);
                if !away && !b.wins.is_empty() {
                    let pw = if act { sc(18) } else { sc(6) };
                    app_mark(dc, RECT { left: x + (bw - pw) / 2, top: bot - sc(4), right: x + (bw + pw) / 2, bottom: bot - sc(1) }, bw, &b.wins, if act || att { pal().accent } else { pal().dim }, act || att, false);
                }
            }
        }
    });

    let cell = |k: usize| {
        let left = tray_x(cr.right, kept.len(), k);
        RECT { left, top, right: left + sc(TRAY_W), bottom: bot }
    };
    if hot == CHEV {
        fill(dc, cell(0), pal().hover, sc(8));
    }
    text(dc, if at_top() { "⌄" } else { "⌃" }, cell(0), pal().dim, DT_CENTER);
    TAPPS.with_borrow(|t| {
        for (k, &i) in kept.iter().enumerate() {
            let r = cell(k + 1);
            if hot == TAPP + k as i32 {
                fill(dc, r, pal().hover, sc(8));
            }
            let bounds = tray_icon_bounds(cr, kept.len(), k);
            let size = bounds.right - bounds.left;
            icon_contrast::draw(dc, bounds.left, bounds.top, t[i].icon, size);
        }
    });

    let cb = RECT { left: cr.right - clock_w(), top, right: cr.right - sc(6), bottom: bot };
    if hot == CLOCK {
        fill(dc, cb, pal().hover, sc(8));
    }
    let (tm, dt) = clock_texts();
    SelectObject(dc, f_bold);
    text(dc, &tm, RECT { bottom: mid + sc(1), ..cb }, pal().text, DT_CENTER);
    SelectObject(dc, f_small);
    text(dc, &dt, RECT { top: mid - sc(1), ..cb }, mix(pal().dim, pal().text, 0.35), DT_CENTER);

    if material {
        material::composite(bits, &bg, alpha);
        BitBlt(wdc, 0, 0, cr.right, cr.bottom, dc, 0, 0, SRCCOPY);
    } else {
        present(hwnd, wdc, dc, bits, &bg, cr, alpha);
    }
    SelectObject(dc, of);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(hwnd, &ps);
}

/// Start and the calendar open next to this bar instead of the primary one.
unsafe fn panel(hwnd: HWND, kind: fly::Kind) {
    fly::toggle_click(kind);
    let mut b: RECT = zeroed();
    GetWindowRect(hwnd, &mut b);
    fly::move_to_bar(kind, b, at_top());
}

unsafe fn press_button(hwnd: HWND, i: i32, msg: u32) {
    match i {
        CLOCK if msg == WM_LBUTTONDOWN => panel(hwnd, fly::Kind::Cal),
        CHEV if msg == WM_LBUTTONDOWN => choose(hwnd),
        0 if msg == WM_LBUTTONDOWN => panel(hwnd, fly::Kind::Start),
        1.. => {
            let mut wins = BTNS.with_borrow(|b| b.get(i as usize).map(|b| b.wins.clone())).unwrap_or_default();
            if crate::opt(crate::Opt::OwnMonitor) != 0 {
                wins.retain(|&w| MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST) == MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST));
            }
            let at = wins.iter().position(|&w| w == GetForegroundWindow());
            match msg {
                // several windows: the next one each click (the list menu belongs to the primary bar)
                WM_LBUTTONDOWN if wins.len() > 1 => {
                    let w = wins[at.map_or(0, |a| (a + 1) % wins.len())];
                    if IsIconic(w) != 0 {
                        ShowWindow(w, SW_RESTORE);
                    }
                    SetForegroundWindow(w);
                }
                // idle here but maybe open elsewhere: launch, and never touch that monitor's windows
                WM_LBUTTONDOWN | WM_MBUTTONDOWN if wins.is_empty() && crate::opt(crate::Opt::OwnMonitor) != 0 => {
                    if msg == WM_LBUTTONDOWN {
                        let pin = BTNS.with_borrow(|b| b.get(i as usize).and_then(|b| b.pin));
                        if let Some(l) = pin.and_then(|p| PINS.with_borrow(|v| v.get(p).map(|x| x.lnk.clone()))) {
                            crate::open(&l);
                        }
                    }
                }
                WM_LBUTTONDOWN => click(i, true, false),
                WM_MBUTTONDOWN => click(i, false, true),
                _ => {}
            }
        }
        _ => {}
    }
}

/// Screen x of the middle of button `i` on this bar, when the bar shows it.
unsafe fn button_cx(hwnd: HWND, i: i32) -> Option<i32> {
    let (mut r, mut b): (RECT, RECT) = (zeroed(), zeroed());
    if GetClientRect(hwnd, &mut r) == 0 || GetWindowRect(hwnd, &mut b) == 0 {
        return None;
    }
    let list = shown(hwnd);
    let slot = list.iter().position(|&x| x as i32 == i)?;
    let (sx, sw) = *slots(r.right, &list, icons(hwnd).len()).get(slot)?;
    Some(b.left + sx + sw / 2)
}

/// Right click on this bar: the primary bar's menus, opened over this bar at the click.
unsafe fn right_click(hwnd: HWND, x: i32) {
    let h = hit(hwnd, x);
    let mut b: RECT = zeroed();
    GetWindowRect(hwnd, &mut b);
    let top = at_top();
    match h {
        NONE => {
            let cx = b.left + x;
            fly::context_menu(cx);
            fly::move_menu(cx, b, top);
        }
        CHEV => choose(hwnd),
        CLOCK => {
            let cx = b.right - clock_w() / 2;
            clock_menu(cx);
            fly::move_menu(cx, b, top);
        }
        0 => {
            let cx = button_cx(hwnd, 0).unwrap_or(b.left + x);
            start_menu(cx);
            fly::move_menu(cx, b, top);
        }
        i if i > 0 => {
            let cx = button_cx(hwnd, i).unwrap_or(b.left + x);
            app_menu_on(hwnd, i, Some((cx, b, top)));
        }
        _ => {} // a tray icon: its own menu comes from the icon itself on WM_RBUTTONUP
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = (lp & 0xffff) as i16 as i32;
    match msg {
        WM_PAINT => paint(hwnd),
        WM_ERASEBKGND => return 1,
        WM_DWMCOMPOSITIONCHANGED => {
            material::forget(hwnd);
            material::apply(hwnd);
            InvalidateRect(hwnd, null(), 0);
            return 0;
        }
        WM_MOUSEMOVE => {
            let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            TrackMouseEvent(&mut tme);
            let now = (hwnd, hit(hwnd, x));
            if HOT.replace(now) != now {
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_MOUSELEAVE => {
            HOT.set((null_mut(), NONE));
            InvalidateRect(hwnd, null(), 0);
        }
        WM_LBUTTONUP | WM_RBUTTONUP if (TAPP..TAPP + 64).contains(&hit(hwnd, x)) => {
            let k = (hit(hwnd, x) - TAPP) as usize;
            if let Some(&i) = icons(hwnd).get(k) {
                let t = TAPPS.with_borrow(|t| t.get(i).map(|x| (x.hwnd, x.uid, x.cb, x.ver)));
                t.into_iter().for_each(|t| tray_click(t, msg == WM_LBUTTONUP));
            }
        }
        WM_LBUTTONDOWN | WM_MBUTTONDOWN => {
            press_button(hwnd, hit(hwnd, x), msg);
            InvalidateRect(hwnd, null(), 0);
        }
        WM_RBUTTONDOWN => {
            right_click(hwnd, x);
            InvalidateRect(hwnd, null(), 0);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_at_the_monitors_edge() {
        let m = [1920, -200, 3840, 880]; // right of the primary, higher up
        assert_eq!(bar_rect(m, 40, false), [1920, 840, 3840, 880]);
        assert_eq!(bar_rect(m, 40, true), [1920, -200, 3840, -160]);
        assert_eq!(work(m, 40, false), [1920, -200, 3840, 840]);
        assert_eq!(work(m, 0, true), m); // auto-hide reserves nothing
    }

    #[test]
    fn each_monitor_keeps_its_own_tray_icons() {
        let (a, b) = ([1920, 0, 3840, 1080], [-1280, 0, 0, 1024]);
        let f = flipped("", a, "steam");
        let f = flipped(&f, b, "discord");
        assert_eq!(kept(&f, a), ["steam"]);
        assert_eq!(kept(&f, b), ["discord"]);
        assert_eq!(kept(&flipped(&f, a, "steam"), a), Vec::<String>::new());
    }

    #[test]
    fn buttons_centered_and_shrinking() {
        assert_eq!(row(1000, 3, 4, 14, 44, 96, false), (430, 44));
        assert_eq!(row(1000, 3, 4, 14, 44, 96, true), (4, 44));
        let (x0, bw) = row(1000, 40, 4, 14, 44, 96, false);
        let used = 40 * (bw + 4) - 4;
        assert!(bw < 44 && x0 >= 4 && x0 + used <= 1000 - 96 - 4); // pushed left, clear of the tray and clock
    }

    #[test]
    fn a_portrait_monitor_keeps_full_size_buttons() {
        // a 1440 px wide portrait monitor at 125 % next to a 150 % primary: 1728 px in the bar's 150 % space, 23 buttons,
        // BTN_W 36 -> 54, gap 2 -> 3, the clock 144 + the chevron 42 on the right. Keeping clock + 8 tray icons free at
        // both ends left 768 px for the row, so every button was 30 px.
        let (x0, bw) = row(1728, 23, 3, 24, 54, 144 + 42, false);
        assert_eq!(bw, 54);
        assert!(x0 >= 3 && x0 + 23 * (bw + 3) - 3 <= 1728 - 186 - 3);
        assert_eq!(row(1728, 60, 3, 24, 54, 144 + 42, false).1, 24); // a row that cannot fit stops at the smallest width
    }
}
