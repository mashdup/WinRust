// The macOS style: one slim bar of Liquid Glass (liquid.rs) as wide as what is on it. Left to right: Start, a search
// pill, the apps (a soft tile behind the one in front, a short line under each running one), the tray and status
// icons, and the time and date on one line. No rim, no shadow, nothing that moves under the pointer: hovering only
// lights a tile, so a frame is cheap. App icons are scaled smoothly from hi-res sources by GDI+.
use super::*;
use windows_sys::Win32::Graphics::GdiPlus::{
    ColorAdjustTypeDefault, ColorMatrix, ColorMatrixFlagsDefault, GdipAddPathArc, GdipClosePathFigure, GdipCreateBitmapFromScan0, GdipCreateImageAttributes, GdipCreatePath, GdipDeletePath, GdipDisposeImage,
    GdipDisposeImageAttributes, GdipDrawImageRectRect, GdipDrawLine, GdipFillPath, GdipSetImageAttributesColorMatrix, GdipSetInterpolationMode, GdipSetPixelOffsetMode, GdipSetSmoothingMode, GpBitmap, GpImage,
    GpImageAttributes, InterpolationModeHighQualityBicubic, PixelOffsetModeHighQuality,
};

const PIXEL_FORMAT_32BPP_ARGB: i32 = 0x0026_200A;

thread_local! {
    static SEEN: RefCell<HashMap<isize, u64>> = RefCell::new(HashMap::new()); // when each dock icon first showed
}

/// 0..1 over 260 ms after an icon first appears on the dock: a new window's icon pops in instead of snapping into place.
unsafe fn appear(key: isize) -> f32 {
    let now = now_ms();
    let t0 = SEEN.with_borrow_mut(|m| {
        if m.len() > 512 {
            m.clear(); // closed windows are never pruned one by one; a clear only replays the pop-in
        }
        *m.entry(key).or_insert(now)
    });
    let t = now.saturating_sub(t0) as f32 / 260.0;
    if t >= 1.0 {
        return 1.0;
    }
    BUSY.set(true);
    ease(t)
}

thread_local! {
    static BMPS: RefCell<HashMap<isize, (usize, Vec<u8>)>> = RefCell::new(HashMap::new()); // HICON -> GDI+ bitmap and its pixels
    static BOUNCE: RefCell<HashMap<isize, (u64, bool)>> = RefCell::new(HashMap::new()); // button key -> (since, attention)
    static NAMES: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new()); // exe -> product name
    static UNDER: Cell<(bool, [i32; 4])> = const { Cell::new((false, [0; 4])) }; // a window lies under the dock, and where
}

fn size_step() -> i32 {
    [-4, 0, 6][i18n::style::bar_size() as usize % 3]
}

/// The app icon and the dock's height in logical px: each has its own setting (Oxid settings, Dock); unset, the icon
/// size setting takes the icon from 30 to 38 px and the dock is 9 px more.
fn sizes() -> (f32, f32) {
    let g = i18n::style::glass_cfg();
    i18n::style::dock_sizes(g.icon, g.dock, (22 + size_step()) as f32 + 16.0 * i18n::style::icon_size() as f32 / 100.0)
}

/// The size of the side text and of the side symbols (1.0: 13 px and 16 px): they follow the dock's height.
pub(crate) fn side() -> (f32, f32) {
    i18n::style::dock_side(sizes().1)
}

/// The dock's status group, px from its left edge: the language's slot, then one pill with the network symbol, the
/// volume and the battery with its percentage. The three symbols are one height, and the air between their ink is
/// the same as at the pill's two ends.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(crate) struct Status {
    pub lang: i32,      // the language slot's width
    pub pill: i32,      // where the pill starts
    pub wifi: (i32, i32), // the network symbol: its centre and its size (the symbol is 1.25 of it wide, as tall as it)
    pub vol: i32,       // the volume's ink: its left edge
    pub bat: (i32, i32, i32), // the battery: its left edge (-1: none), width and height
    pub pct: i32,       // the percentage's left edge
    pub cuts: (i32, i32), // where the volume's and the battery's parts of the pill start, for the pointer
    pub w: i32,         // the whole group
}

/// `u`: px per unit (a symbol's box is 16 units); `vol_w`: the volume glyph's ink; `pct_w`: the percentage's text,
/// None without a battery.
pub(crate) fn status_layout(u: f32, vol_w: i32, pct_w: Option<i32>) -> Status {
    let r = |v: f32| (v * u).round() as i32;
    let (pad, gap) = (r(9.0), r(9.0));
    let (lang, size) = (r(36.0), r(13.5)); // as tall as the volume glyph's ink
    let wifi_w = (size as f32 * 1.25).round() as i32;
    let pill = lang + r(2.0);
    let x0 = pill + pad;
    let vol = x0 + wifi_w + gap;
    let mut st = Status { lang, pill, wifi: (x0 + wifi_w / 2, size), vol, bat: (-1, r(22.0), r(11.0)), cuts: (vol - gap / 2, i32::MAX), ..Default::default() };
    let mut end = vol + vol_w;
    if let Some(pw) = pct_w {
        st.bat.0 = end + gap;
        st.cuts.1 = st.bat.0 - gap / 2;
        st.pct = st.bat.0 + st.bat.1 + r(2.5) + r(5.5); // after the battery's nub
        end = st.pct + pw;
    }
    st.w = end + pad;
    st
}

thread_local! {
    static STATUS: Cell<(u64, Status, [i32; 4])> = const { Cell::new((0, Status { lang: 0, pill: 0, wifi: (0, 0), vol: 0, bat: (0, 0, 0), pct: 0, cuts: (0, 0), w: 0 }, [0; 4])) };
}

/// The status group as it stands now, and the volume glyph's ink in its font: where it starts in the glyph's cell
/// (x, then y from the cell's top) and its size. Measured again only when the fonts or the percentage change.
pub(crate) unsafe fn status() -> (Status, [i32; 4]) {
    let [_, f_small, f_glyph, _] = bar_fonts();
    let pct = BAT.get().0;
    let u = side().1 * crate::SCALE.get();
    let key = crate::FONTS.get().1 ^ key_of((pct, u.to_bits())) | 1;
    let (k, st, ink) = STATUS.get();
    if k == key {
        return (st, ink);
    }
    use windows_sys::Win32::Graphics::Gdi::{GetGlyphOutlineW, GetTextMetricsW, FIXED, GGO_METRICS, GLYPHMETRICS, MAT2, TEXTMETRICW};
    let dc = CreateCompatibleDC(null_mut());
    let old = SelectObject(dc, f_glyph);
    let (mut gm, mut tm): (GLYPHMETRICS, TEXTMETRICW) = (zeroed(), zeroed());
    let one = FIXED { fract: 0, value: 1 };
    let m = MAT2 { eM11: one, eM12: FIXED { fract: 0, value: 0 }, eM21: FIXED { fract: 0, value: 0 }, eM22: one };
    GetTextMetricsW(dc, &mut tm);
    let em = (16.0 * u).round() as i32;
    // the loudest glyph: the others are the same speaker with fewer waves, so they all start where it starts
    let ink = if GetGlyphOutlineW(dc, 0xE995, GGO_METRICS, &mut gm, 0, null_mut(), &m) != u32::MAX && gm.gmBlackBoxX > 0 {
        [gm.gmptGlyphOrigin.x, gm.gmBlackBoxX as i32, tm.tmAscent - gm.gmptGlyphOrigin.y, gm.gmBlackBoxY as i32]
    } else {
        [0, em, em / 8, em * 3 / 4]
    };
    let pw = (pct >= 0).then(|| text_size(dc, f_small, &format!("{pct}%")).0);
    SelectObject(dc, old);
    DeleteDC(dc);
    let st = status_layout(u, ink[1], pw);
    STATUS.set((key, st, ink));
    (st, ink)
}

/// An app icon, px.
pub(crate) fn icon_rest() -> f32 {
    sizes().0 * crate::SCALE.get()
}

/// The bar's height: the icon and a little air, room for the line under a running app.
pub(crate) fn bar_height() -> i32 {
    (sizes().1 * crate::SCALE.get()).round() as i32
}

/// One app's cell.
pub(crate) fn cell() -> i32 {
    icon_rest().round() as i32 + sc(18)
}

/// The size app icons are loaded at.
pub(crate) fn icon_load_px() -> i32 {
    icon_rest().round() as i32 // drawn at this size: no scaling
}

/// The air a divider stands in.
pub(crate) fn divider_room() -> i32 {
    sc(29)
}

/// The air between the pieces of the right group (tray, status, clock).
pub(crate) fn group_gap() -> i32 {
    sc(10)
}

pub(crate) fn pad() -> i32 {
    sc(12)
}

/// A small button of the bar (search as an icon, Task View).
fn small() -> i32 {
    sc(40)
}

/// Search: its left edge and width (width 0 when it is switched off), and whether it is the pill (else an icon).
pub(crate) fn search() -> (i32, i32, bool) {
    let x = pad() + cell();
    match i18n::style::glass_cfg().search {
        1 => (x + sc(8), sc(190), true),
        2 => (x, small(), false),
        _ => (x, 0, false),
    }
}

/// The Task View button: its left edge and width (0 when it is switched off). It follows search.
pub(crate) fn taskview() -> (i32, i32) {
    let (sx, sw, pill) = search();
    (sx + sw + if pill { sc(6) } else { 0 }, if i18n::style::glass_cfg().taskview { small() } else { 0 })
}

/// Where the first app's cell starts: after Start, search, Task View and a divider.
pub(crate) fn apps_x0() -> i32 {
    let (tx, tw) = taskview();
    tx + tw + divider_room()
}

/// The middle of search or Task View, along the bar (for their labels).
pub(crate) fn lead_cx(h: i32) -> i32 {
    let (x, w) = if h == SEARCH { let s = search(); (s.0, s.1) } else { taskview() };
    x + w / 2
}

thread_local! {
    static NOTES: Cell<usize> = const { Cell::new(0) }; // notifications that wait, as last counted
}

/// The notification bell's width: wider when it shows a number (0 when it is switched off).
pub(crate) fn bell_w() -> i32 {
    if !i18n::style::glass_cfg().bell { 0 } else if NOTES.get() > 0 { sc(50) } else { sc(34) }
}

/// The bell's left edge: it stands left of the clock.
pub(crate) fn bell_x(l: &Layout) -> i32 {
    l.clock.0 - group_gap() - bell_w()
}

/// Where the apps end (`n`: buttons on the bar, Start included).
fn apps_end(n: i32) -> i32 {
    if n > 1 { apps_x0() + (n - 1) * cell() } else { apps_x0() - divider_room() }
}

/// The width the bar wants: everything on it, and no more.
pub(crate) unsafe fn target_w() -> i32 {
    let big = 100_000;
    let l = layout(big);
    let w = apps_end(primary_n() as i32) + divider_room() + (big - l.apps.0);
    w.min(GetSystemMetrics(SM_CXSCREEN) - sc(16))
}

pub(crate) unsafe fn width() -> i32 {
    target_w()
}

/// The bar takes its new width when what is on it changed (asked for after the frame, not inside it).
pub(crate) unsafe fn follow_width(hwnd: HWND) {
    let mut cr: RECT = zeroed();
    GetClientRect(hwnd, &mut cr);
    if cr.right != target_w() {
        SetTimer(hwnd, 41, 1, None);
    }
}

pub(crate) unsafe fn width_step(hwnd: HWND) {
    KillTimer(hwnd, 41);
    let (x, w) = bar_x_w();
    SetWindowPos(hwnd, null_mut(), x, bar_y(), w, bar_h(), SWP_NOZORDER | SWP_NOACTIVATE);
    InvalidateRect(hwnd, null(), 0);
    corner_place(hwnd);
}

// ---------- the corner ----------
//
// The bottom right corner of the screen shows the desktop, as the end of the Windows taskbar does. Nothing is drawn
// there: a window of 1/255 opacity (a fully clear one would not be clicked) in the bar's own strip, right of the bar.

static CORNER: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

unsafe extern "system" fn corner_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_LBUTTONUP => {
            let (down, up) = winrust_common::desktop::toggle_report();
            liquid::note(&format!("corner click: minimized {down}, restored {up}"));
            0
        }
        WM_MOUSEACTIVATE => 3, // MA_NOACTIVATE: the click takes the focus from nobody
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

/// The corner is there whenever the dock is up, over the desktop and over an app alike (a maximized one that reaches
/// under the dock too: "show the desktop" is wanted most from inside an app). Only full screen keeps it away.
pub(crate) fn corner_wanted(full_screen: bool, dock_up: bool, dock: bool, picking: bool) -> bool {
    dock && dock_up && !full_screen && !picking
}

pub(crate) unsafe fn corner_hide() {
    let c = CORNER.load(Relaxed) as HWND;
    if !c.is_null() {
        ShowWindow(c, SW_HIDE);
    }
}

/// Puts the corner where it belongs (made on first use): right of the bar, in the strip the bar keeps free. Hidden
/// while something fills the whole screen (a film, a game): its corner is its own.
pub(crate) unsafe fn corner_place(bar: HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, RegisterClassW, SetLayeredWindowAttributes, LWA_ALPHA, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP};
    let mut c = CORNER.load(Relaxed) as HWND;
    if c.is_null() {
        let class = wide("topbar-corner");
        let inst = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null());
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(corner_proc);
        wc.hInstance = inst;
        wc.lpszClassName = class.as_ptr();
        wc.hbrBackground = GetStockObject(BLACK_BRUSH) as _;
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        RegisterClassW(&wc);
        c = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, class.as_ptr(), null(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), inst, null());
        if c.is_null() {
            return;
        }
        SetLayeredWindowAttributes(c, 0, 1, LWA_ALPHA);
        CORNER.store(c as isize, Relaxed);
    }
    let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
    // the bar's own test (it is out of the way then too), and a look of its own: the bar's settles for a moment
    // first, and a click in that moment would be the film's
    let full = crate::FULLSCREEN.load(Relaxed) || crate::fullscreen_now(bar);
    let mut b: RECT = zeroed();
    GetWindowRect(bar, &mut b);
    // Not while a region of the screen is being picked either: the corner was raised over the dimmed screen again
    // every second, so a selection begun in it (the dock's right end, say) showed the desktop instead.
    if !corner_wanted(full, IsWindowVisible(bar) != 0, crate::mac_dock(), crate::clip::running()) {
        ShowWindow(c, SW_HIDE);
        return;
    }
    let w = sc(72).min(sw - b.right - sc(2)).max(sc(5));
    let h = (sh - b.top + sc(2)).clamp(sc(20), sc(90));
    // it is topmost from its creation on: once shown it keeps its place in the order, as the bar does, instead of
    // climbing over whatever came up since (a screen capture's overlay, a menu)
    let keep = if IsWindowVisible(c) != 0 { SWP_NOZORDER } else { 0 };
    SetWindowPos(c, HWND_TOPMOST, sw - w, sh - h, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW | keep);
}

/// Apps may reach under the dock: "fill the screen" is chosen, or some apps are set to. The dock keeps no strip of
/// the screen then, because Windows lets a maximized window be made smaller than the work area but never larger:
/// everything fills, and fit_app shortens the windows that are to stop above the dock.
pub(crate) fn floats() -> bool {
    i18n::style::glass_cfg().fill || !i18n::style::dock_apps().is_empty()
}

/// This window's app takes the whole screen when maximized (the setting, turned around for the apps in dock-apps.txt).
unsafe fn fills(w: HWND) -> bool {
    let exe = exe_of(w);
    let name = exe.rsplit('\\').next().unwrap_or("").to_lowercase();
    i18n::style::glass_cfg().fill != (!name.is_empty() && i18n::style::dock_apps().contains(&name))
}

/// The frame a maximized window of this bar's screen hangs over the edges by, None for any other window.
unsafe fn zoomed_here(w: HWND) -> Option<(RECT, i32)> {
    if IsWindowVisible(w) == 0 || IsIconic(w) != 0 || IsZoomed(w) == 0 {
        return None;
    }
    let mut r: RECT = zeroed();
    GetWindowRect(w, &mut r);
    let frame = -r.left;
    ((0..=sc(16)).contains(&frame) && r.right == GetSystemMetrics(SM_CXSCREEN) + frame && r.top == -frame).then_some((r, frame))
}

/// A maximized window gets the height its app is set to: the whole screen, or down to the dock. Only the size
/// changes, as when the work area changes: the window stays maximized.
pub(crate) unsafe fn fit_app(w: HWND) {
    if !crate::mac_dock() || i18n::style::autohide() || !floats() || IsHungAppWindow(w) != 0 {
        return;
    }
    let Some((r, frame)) = zoomed_here(w) else { return };
    if crate::bare(GetWindowLongW(w, GWL_STYLE) as u32) {
        return; // in full screen (a video): never cut down to the dock
    }
    let sh = GetSystemMetrics(SM_CYSCREEN);
    let want = if fills(w) { sh } else { sh - bar_h() - dock_gap() } + frame;
    if (r.bottom - want).abs() > 1 {
        SetWindowPos(w, null_mut(), 0, 0, r.right - r.left, want - r.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// The dock lies over an app that fills the screen and is set to get out of its way: the topmost window that
/// reaches under the dock is such a maximized one.
pub(crate) unsafe fn covered(bar: HWND) -> bool {
    if !floats() || i18n::style::glass_cfg().float || i18n::style::autohide() {
        return false;
    }
    app_under(bar)
}

/// The topmost window that reaches under the dock is an app that fills the screen (maximized and set to, or snapped
/// to a side): what shows around the dock is the app, not the desktop.
pub(crate) unsafe fn app_under(bar: HWND) -> bool {
    use windows_sys::Win32::Graphics::Dwm::DwmGetWindowAttribute;
    let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
    let top = sh - bar_h() - dock_gap();
    let (x, bw) = bar_x_w();
    let mut w = GetTopWindow(null_mut());
    let mut left = 400; // never the whole list: the answer is near the top
    while !w.is_null() && left > 0 {
        left -= 1;
        let ex = GetWindowLongW(w, GWL_EXSTYLE) as u32;
        let mut r: RECT = zeroed();
        let mut cloak = 0u32;
        if w != bar && IsWindowVisible(w) != 0 && IsIconic(w) == 0 && ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT) == 0 && GetWindowRect(w, &mut r) != 0 && r.bottom > top + sc(4) && r.right > x && r.left < x + bw && r.top < sh && r.left < sw {
            DwmGetWindowAttribute(w, 14, &mut cloak as *mut u32 as _, 4); // DWMWA_CLOAKED: another desktop's, or a sleeping store app's
            if cloak == 0 {
                let mut cls = [0u16; 32];
                let n = GetClassNameW(w, cls.as_mut_ptr(), 32).max(0) as usize;
                if matches!(String::from_utf16_lossy(&cls[..n]).as_str(), "Progman" | "WorkerW" | "RustExplorer") {
                    return false; // the desktop
                }
                // a maximized app that fills the screen, or a window snapped to a side (it runs the screen's whole height)
                return match zoomed_here(w) {
                    Some(_) => fills(w),
                    None => IsZoomed(w) == 0 && r.top >= -sc(16) && r.top <= sc(2) && r.bottom >= sh && r.bottom <= sh + sc(16),
                };
            }
        }
        w = GetWindow(w, GW_HWNDNEXT);
    }
    false
}

/// The apps on the dock, written down for Oxid's settings app when they change (it lists them for the exceptions).
unsafe fn seen_apps() {
    thread_local! { static LAST: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) }; }
    let n = BTNS.with_borrow(|b| b.len());
    let mut v: Vec<(String, String)> = vec![];
    for i in 1..n {
        let Some((p, w, pin_id, stem)) = button_app(i) else { continue };
        let file = p.rsplit('\\').next().unwrap_or("").to_lowercase();
        if file.ends_with(".exe") && !is_host(&p) && !v.iter().any(|x| x.0 == file) {
            let name = real_name(&p, w, &pin_id);
            v.push((file, if name.is_empty() { stem } else { name }));
        }
    }
    if LAST.with_borrow(|l| *l != v) {
        i18n::style::set_dock_seen(&v);
        LAST.set(v);
    }
}

/// Once a second: when the window in front lies under the bar (or just left), the glass copies the screen again.
/// A maximized window never does: the bar keeps its own strip.
pub(crate) unsafe fn tick(hwnd: HWND) {
    let fg = GetForegroundWindow();
    let (mut over, mut at) = (false, [0; 4]);
    if !fg.is_null() && fg != hwnd && IsIconic(fg) == 0 && IsWindowVisible(fg) != 0 && IsWindowVisible(hwnd) != 0 {
        let (mut r, mut b): (RECT, RECT) = (zeroed(), zeroed());
        GetWindowRect(fg, &mut r);
        GetWindowRect(hwnd, &mut b);
        // a maximized window hangs over its edges by its (invisible) frame: that part does not count
        let frame = if IsZoomed(fg) != 0 {
            let mut mi: MONITORINFO = zeroed();
            mi.cbSize = size_of::<MONITORINFO>() as u32;
            let mon_left = if GetMonitorInfoW(MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST), &mut mi) != 0 { mi.rcMonitor.left } else { 0 };
            (mon_left - r.left).clamp(0, sc(16))
        } else {
            0
        };
        over = r.bottom - frame > b.top && r.top < b.bottom && r.right > b.left && r.left < b.right;
        at = [r.left, r.top, r.right, r.bottom];
    }
    // "fill the screen" switched, or the list of exceptions changed: the strip comes or goes, the windows follow
    thread_local! { static FIT: RefCell<Option<(bool, Vec<String>)>> = const { RefCell::new(None) }; }
    fit_app(fg);
    let now = (i18n::style::glass_cfg().fill, i18n::style::dock_apps());
    if FIT.with_borrow(|f| f.as_ref() != Some(&now)) {
        let first = FIT.replace(Some(now)).is_none();
        if !first {
            place(hwnd);
        }
        BTNS.with_borrow(|b| b.iter().flat_map(|b| &b.wins).for_each(|&w| fit_app(w)));
    }
    seen_apps();
    // what lies under the glass moves (a page scrolls): looked at again every other second (the setting: every one
    // to ten, or never), not while the bar is in use. The new look is blended in, not swapped (fade.rs).
    thread_local! { static AGE: Cell<u32> = const { Cell::new(0) }; }
    let age = AGE.get() + 1;
    AGE.set(age);
    let every = i18n::style::glass_cfg().look as u32;
    if over && every > 0 && age.is_multiple_of(every) && HOT.get() == NONE && !fly::any_open() {
        liquid::refresh(hwnd);
        InvalidateRect(hwnd, null(), 0);
    }
    corner_place(hwnd);
    // the bell's number: Windows is asked every few seconds (in a thread), the answer is counted here
    if i18n::style::glass_cfg().bell {
        thread_local! { static N: Cell<u32> = const { Cell::new(0) }; }
        let n = N.get();
        N.set(n + 1);
        if n % 5 == 1 {
            notif::refresh();
        }
        let count = notif::LIST.lock().map(|l| l.as_ref().map_or(0, |v| v.len())).unwrap_or(0);
        if NOTES.replace(count) != count {
            InvalidateRect(hwnd, null(), 0);
        }
    }
    let (was, was_at) = UNDER.replace((over, at));
    if over != was || (over && at != was_at) {
        liquid::refresh(hwnd);
        InvalidateRect(hwnd, null(), 0);
    }
}

/// An app starts (or asks for attention): its icon bounces until a window shows up (at most a few seconds).
pub(crate) unsafe fn bounce(key: isize, attention: bool) {
    BOUNCE.with_borrow_mut(|m| {
        m.entry(key).or_insert((now_ms(), attention));
    });
    let bar = BAR.load(Relaxed) as HWND;
    InvalidateRect(bar, null(), 0);
}

/// How high the icon of `key` is in its bounce now (0 = resting). `running`: its window is up, the launch bounce ends
/// with the hop it is in.
unsafe fn hop(key: isize, running: bool, attention: bool) -> f32 {
    const PERIOD: f32 = 420.0;
    let now = now_ms();
    if attention {
        BOUNCE.with_borrow_mut(|m| {
            m.entry(key).or_insert((now, true));
        });
    }
    let Some((t0, att)) = BOUNCE.with_borrow(|m| m.get(&key).copied()) else { return 0.0 };
    let t = now.saturating_sub(t0) as f32;
    let n = (t / PERIOD).floor();
    // a launch hops until the window shows (12 s at most); attention hops three times and rests, again while it flashes
    let over = if att { !attention && n >= 1.0 || n >= 3.0 } else { running && n >= 1.0 || t > 12_000.0 };
    if over {
        BOUNCE.with_borrow_mut(|m| m.remove(&key));
        if att && attention {
            // still flashing: a pause, then three more hops
            BOUNCE.with_borrow_mut(|m| m.insert(key, (now + 1600, true)));
        }
        return 0.0;
    }
    if t < 0.0 || now < t0 {
        return 0.0;
    }
    BUSY.set(true);
    let p = (t % PERIOD) / PERIOD;
    (std::f32::consts::PI * p).sin() * if att { 0.7 } else { 1.0 }
}

/// GDI+ bitmap of an icon with its alpha (GdipCreateBitmapFromHICON drops it), cached by handle.
unsafe fn bitmap_of(ic: HICON) -> *mut GpBitmap {
    if ic.is_null() {
        return null_mut();
    }
    if let Some(b) = BMPS.with_borrow(|m| m.get(&(ic as isize)).map(|b| b.0)) {
        return b as *mut GpBitmap;
    }
    let mut ii: ICONINFO = zeroed();
    if GetIconInfo(ic, &mut ii) == 0 {
        return null_mut();
    }
    let mut bm: BITMAP = zeroed();
    let src = if ii.hbmColor.is_null() { ii.hbmMask } else { ii.hbmColor };
    GetObjectW(src, size_of::<BITMAP>() as i32, &mut bm as *mut _ as _);
    let (w, h) = (bm.bmWidth, if ii.hbmColor.is_null() { bm.bmHeight / 2 } else { bm.bmHeight });
    let mut out = null_mut();
    if w > 0 && h > 0 && !ii.hbmColor.is_null() {
        let mut bi: BITMAPINFO = zeroed();
        bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: 0, ..zeroed() };
        let mut px = vec![0u8; (w * h * 4) as usize];
        let dc = GetDC(null_mut());
        GetDIBits(dc, ii.hbmColor, 0, h as u32, px.as_mut_ptr() as _, &mut bi, DIB_RGB_COLORS);
        if !px.chunks(4).any(|p| p[3] != 0) {
            // an old icon without alpha: the mask says what is transparent
            let mut m = vec![0u8; (w * h * 4) as usize];
            GetDIBits(dc, ii.hbmMask, 0, h as u32, m.as_mut_ptr() as _, &mut bi, DIB_RGB_COLORS);
            for (p, q) in px.chunks_mut(4).zip(m.chunks(4)) {
                p[3] = if q[0] == 0 { 255 } else { 0 };
            }
        }
        ReleaseDC(null_mut(), dc);
        let mut b: *mut GpBitmap = null_mut();
        if GdipCreateBitmapFromScan0(w, h, w * 4, PIXEL_FORMAT_32BPP_ARGB, px.as_mut_ptr(), &mut b) == 0 && !b.is_null() {
            BMPS.with_borrow_mut(|m| {
                if m.len() > 400 {
                    forget_icons_in(m);
                }
                m.insert(ic as isize, (b as usize, px));
            });
            out = b;
        }
    }
    if !ii.hbmColor.is_null() {
        DeleteObject(ii.hbmColor);
    }
    if !ii.hbmMask.is_null() {
        DeleteObject(ii.hbmMask);
    }
    out
}

unsafe fn forget_icons_in(m: &mut HashMap<isize, (usize, Vec<u8>)>) {
    for (b, _) in m.values() {
        GdipDisposeImage(*b as *mut GpImage);
    }
    m.clear();
}

/// Drops the cached bitmaps (the icons were loaded again: their handles may be reused).
pub(crate) unsafe fn forget_icons() {
    BMPS.with_borrow_mut(|m| forget_icons_in(m));
}

/// A GDI+ canvas over `dc`, smoothing on.
pub(crate) unsafe fn canvas(dc: HDC) -> *mut GpGraphics {
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 {
        return null_mut();
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHighQuality);
    g
}

/// Draws `ic` at (x, y) `s` px wide, smoothly scaled; `dark` 0..1 dims it (pressed). Falls back to DrawIconEx.
pub(crate) unsafe fn draw_icon(dc: HDC, ic: HICON, x: f32, y: f32, s: f32, dark: f32) {
    let b = bitmap_of(ic);
    let g = if b.is_null() { null_mut() } else { canvas(dc) };
    if g.is_null() {
        DrawIconEx(dc, x as i32, y as i32, ic, s as i32, s as i32, 0, null_mut(), DI_NORMAL);
        return;
    }
    let (mut bw, mut bh) = (0u32, 0u32);
    windows_sys::Win32::Graphics::GdiPlus::GdipGetImageWidth(b as *mut GpImage, &mut bw);
    windows_sys::Win32::Graphics::GdiPlus::GdipGetImageHeight(b as *mut GpImage, &mut bh);
    if (s - bw as f32).abs() < 0.5 {
        // drawn at its own size: nothing to resample
        GdipSetInterpolationMode(g, windows_sys::Win32::Graphics::GdiPlus::InterpolationModeNearestNeighbor);
    }
    let mut attrs: *mut GpImageAttributes = null_mut();
    if dark > 0.01 {
        let k = 1.0 - 0.45 * dark.min(1.0);
        let mut m: ColorMatrix = zeroed();
        m.m[0] = k;
        m.m[6] = k;
        m.m[12] = k;
        m.m[18] = 1.0;
        m.m[24] = 1.0;
        GdipCreateImageAttributes(&mut attrs);
        GdipSetImageAttributesColorMatrix(attrs, ColorAdjustTypeDefault, 1, &m, null(), ColorMatrixFlagsDefault);
    }
    GdipDrawImageRectRect(g, b as *mut GpImage, x, y, s, s, 0.0, 0.0, bw as f32, bh as f32, UnitPixel, attrs, 0, null_mut());
    if !attrs.is_null() {
        GdipDisposeImageAttributes(attrs);
    }
    GdipDeleteGraphics(g);
}

/// A rounded rectangle path (`rad` = corner radius) in `g`.
unsafe fn round_path(x: f32, y: f32, w: f32, h: f32, rad: f32) -> *mut GpPath {
    let d = (2.0 * rad).min(w).min(h).max(0.5);
    let mut path: *mut GpPath = null_mut();
    GdipCreatePath(FillModeAlternate, &mut path);
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    path
}

fn argb(c: u32, a: f32) -> u32 {
    ((a.clamp(0.0, 1.0) * 255.0).round() as u32) << 24 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255)
}

/// A hairline on glass (dividers, separators in panels): solid, a step off the glass.
pub(crate) fn hair() -> u32 {
    if style().light() { rgb(198, 201, 208) } else { rgb(72, 72, 78) }
}

pub(crate) unsafe fn fill_round(dc: HDC, x: f32, y: f32, w: f32, h: f32, rad: f32, c: u32, a: f32) {
    if a <= 0.004 || w <= 0.0 || h <= 0.0 || liquid::fill(dc, x, y, w, h, rad, c, a) {
        return;
    }
    let g = canvas(dc);
    if g.is_null() {
        return;
    }
    let path = round_path(x, y, w, h, rad);
    let mut br: *mut GpSolidFill = null_mut();
    GdipCreateSolidFill(argb(c, a), &mut br);
    GdipFillPath(g, br as *mut GpBrush, path);
    GdipDeleteBrush(br as *mut GpBrush);
    GdipDeletePath(path);
    GdipDeleteGraphics(g);
}

/// A soft rounded wash over the glass (hover, the app in front, the open panel's item) of strength `a`: a veil of
/// white on dark glass, of black on light glass.
pub(crate) unsafe fn wash(dc: HDC, r: RECT, a: f32, rad: i32) {
    let (c, a) = if style().light() { (rgb(20, 24, 34), a * 0.62) } else { (rgb(255, 255, 255), a) };
    fill_round(dc, r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32, rad as f32, c, a);
}

/// A field on the glass (the search pill): lighter than the glass around it.
pub(crate) unsafe fn field(dc: HDC, r: RECT, lit: f32, rad: i32) {
    let a = if style().light() { 0.5 + 0.3 * lit } else { 0.09 + 0.08 * lit };
    fill_round(dc, r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32, rad as f32, rgb(255, 255, 255), a);
}

/// Start: four rounded squares in the text colour.
unsafe fn start_mark(dc: HDC, cx: f32, cy: f32, s: f32, c: u32, a: f32) {
    let gap = (s * 0.1).round().max(1.0);
    let q = ((s - gap) / 2.0).round();
    let (x, y) = ((cx - q - gap / 2.0).round(), (cy - q - gap / 2.0).round());
    for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        fill_round(dc, x + i as f32 * (q + gap), y + j as f32 * (q + gap), q, q, q * 0.22, c, a);
    }
}

/// Task View: a window with another behind it, in outline.
unsafe fn windows_mark(dc: HDC, cx: f32, cy: f32, s: f32, c: u32, a: f32) {
    let g = canvas(dc);
    if g.is_null() {
        return;
    }
    let mut pen: *mut GpPen = null_mut();
    let t = (s * 0.1).max(1.0);
    GdipCreatePen1(argb(c, a), t, UnitPixel, &mut pen);
    let (w, h, off) = (s * 0.72, s * 0.6, s * 0.26);
    let (x, y) = (cx - s / 2.0, cy - (h + off) / 2.0);
    // the one behind: only what shows past the front one (its top and right edges)
    let back = round_path(x + off, y, w, h, s * 0.14);
    windows_sys::Win32::Graphics::GdiPlus::GdipSetClipRectI(g, (x + w + t).floor() as i32, (y - t) as i32, s as i32, (h + off) as i32, windows_sys::Win32::Graphics::GdiPlus::CombineModeReplace);
    windows_sys::Win32::Graphics::GdiPlus::GdipDrawPath(g, pen, back);
    windows_sys::Win32::Graphics::GdiPlus::GdipSetClipRectI(g, x as i32, (y - t) as i32, (s + t) as i32, (off - t * 0.5).ceil() as i32, windows_sys::Win32::Graphics::GdiPlus::CombineModeReplace);
    windows_sys::Win32::Graphics::GdiPlus::GdipDrawPath(g, pen, back);
    windows_sys::Win32::Graphics::GdiPlus::GdipResetClip(g);
    GdipDeletePath(back);
    let front = round_path(x, y + off, w, h, s * 0.14);
    windows_sys::Win32::Graphics::GdiPlus::GdipDrawPath(g, pen, front);
    GdipDeletePath(front);
    GdipDeletePen(pen);
    GdipDeleteGraphics(g);
}

/// A magnifier, drawn (the icon font is sized by the icon setting, a drawn one stays crisp at any size).
unsafe fn magnifier(dc: HDC, cx: f32, cy: f32, s: f32, c: u32, a: f32) {
    let g = canvas(dc);
    if g.is_null() {
        return;
    }
    let mut pen: *mut GpPen = null_mut();
    GdipCreatePen1(argb(c, a), (s * 0.13).max(1.0), UnitPixel, &mut pen);
    let d = s * 0.68;
    let (x, y) = (cx - s / 2.0, cy - s / 2.0);
    windows_sys::Win32::Graphics::GdiPlus::GdipDrawEllipse(g, pen, x, y, d, d);
    GdipDrawLine(g, pen, x + d * 0.86, y + d * 0.86, x + s, y + s);
    GdipDeletePen(pen);
    GdipDeleteGraphics(g);
}

/// An upright hairline (a divider).
unsafe fn divider(dc: HDC, x: i32, h: i32) {
    let air = (h as f32 * 0.28).min(sc(13) as f32); // a small dock keeps a line worth the name
    fill_round(dc, x as f32, air, sc(1).max(1) as f32, h as f32 - 2.0 * air, 0.0, pal().text, 0.2);
}

/// The product name of an exe ("Google Chrome"), else its file name; cached.
pub(crate) unsafe fn app_name(exe: &str) -> String {
    use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    if let Some(n) = NAMES.with_borrow(|m| m.get(exe).cloned()) {
        return n;
    }
    let stem = || std::path::Path::new(exe).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let w = wide(exe);
    let size = GetFileVersionInfoSizeW(w.as_ptr(), null_mut());
    let mut name = String::new();
    if size > 0 {
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(w.as_ptr(), 0, size, buf.as_mut_ptr() as _) != 0 {
            // the first language / code page the file lists
            let (mut p, mut n) = (null_mut(), 0u32);
            if VerQueryValueW(buf.as_ptr() as _, wide(r"\VarFileInfo\Translation").as_ptr(), &mut p, &mut n) != 0 && n >= 4 {
                let (lang, cp) = (*(p as *const u16), *(p as *const u16).add(1));
                for key in ["FileDescription", "ProductName"] {
                    let q = wide(&format!(r"\StringFileInfo\{lang:04x}{cp:04x}\{key}"));
                    let (mut v, mut vn) = (null_mut(), 0u32);
                    if VerQueryValueW(buf.as_ptr() as _, q.as_ptr(), &mut v, &mut vn) != 0 && vn > 1 {
                        let s = String::from_utf16_lossy(std::slice::from_raw_parts(v as *const u16, vn as usize - 1)).trim().to_string();
                        if !s.is_empty() && s.len() < 48 {
                            name = s;
                            break;
                        }
                    }
                }
            }
        }
    }
    if name.is_empty() {
        name = stem();
    }
    NAMES.with_borrow_mut(|m| m.insert(exe.to_string(), name.clone()));
    name
}

/// What people call the app: its name in the Start menu (a store app's by its app id, any other by the exe its
/// shortcut starts), else what the exe says of itself. "" when nothing is known. `w` is a window of it, if one is open;
/// `pin_id` the app id its pin carries, if it is pinned.
pub(crate) unsafe fn real_name(exe: &str, w: HWND, pin_id: &str) -> String {
    thread_local! { static IDS: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new()); } // store app ids, by exe
    let low = exe.to_lowercase();
    let mut id = pin_id.to_lowercase();
    if id.is_empty() && !w.is_null() {
        if is_host(exe) {
            id = win_aumid(w); // a store app in Windows' frame window: the window carries the id
        } else if low.contains("\\windowsapps\\") {
            id = IDS.with_borrow(|m| m.get(&low).cloned()).unwrap_or_else(|| {
                let mut pid = 0;
                GetWindowThreadProcessId(w, &mut pid);
                let id = proc_aumid(pid).to_lowercase();
                IDS.with_borrow_mut(|m| m.insert(low.clone(), id.clone()));
                id
            });
        }
    }
    // A store app that is not running (pinned to Start by its program file) has no window to ask for its id. Its
    // folder names the package: "...\WindowsApps\Microsoft.ScreenSketch_11.2610.23.0_x64__8wekyb3d8bbwe\..." is
    // the family microsoft.screensketch_8wekyb3d8bbwe, and the app ids of the Start menu begin with that and a "!".
    let family = low.split_once("\\windowsapps\\").and_then(|(_, rest)| {
        let parts: Vec<&str> = rest.split('\\').next()?.split('_').collect();
        (parts.len() >= 5).then(|| format!("{}_{}!", parts[0], parts[parts.len() - 1]))
    });
    let found = fly::APP_NAMES.lock().unwrap().as_ref().and_then(|(exes, ids)| {
        ids.get(&id)
            .filter(|_| !id.is_empty())
            .or_else(|| exes.get(&low))
            .or_else(|| family.as_ref().filter(|_| id.is_empty()).and_then(|f| ids.iter().find(|(k, _)| k.starts_with(f.as_str())).map(|(_, v)| v)))
            .cloned()
    });
    match found {
        Some(n) => n,
        None if low.is_empty() || is_host(exe) => String::new(),
        None if low.ends_with("\\explorer.exe") => t!("Проводник", "File Explorer", ja: "エクスプローラー", pt: "Explorador de Arquivos", zh: "文件资源管理器").into(),
        None => app_name(exe),
    }
}

/// Dock button `i`'s app: (exe path, a window of it or null, its pin's app id, its pin's file name).
unsafe fn button_app(i: usize) -> Option<(String, HWND, String, String)> {
    BTNS.with_borrow(|b| {
        let b = b.get(i)?;
        PINS.with_borrow(|pins| {
            let pin = b.pin.and_then(|p| pins.get(p));
            let w = b.wins.first().copied().unwrap_or(null_mut());
            let exe = if w.is_null() { pin.map(|p| p.target.clone()).unwrap_or_default() } else { exe_of(w) };
            let stem = pin.map(|p| std::path::Path::new(&wstr_of(&p.lnk)).file_stem().unwrap_or_default().to_string_lossy().into_owned()).unwrap_or_default();
            Some((exe, w, pin.map(|p| p.aumid.clone()).unwrap_or_default(), stem))
        })
    })
}

/// The name label of dock button `i`: the app's name (not a window title, as on a Mac).
pub(crate) unsafe fn label(i: i32) -> String {
    if i == 0 {
        return t!("Пуск", "Start", ja: "スタート", pt: "Iniciar", zh: "开始").into();
    }
    let Some((exe, w, pin_id, stem)) = button_app(i as usize) else { return String::new() };
    let name = real_name(&exe, w, &pin_id);
    if !name.is_empty() {
        name
    } else if !stem.is_empty() {
        stem
    } else if !w.is_null() {
        win_title(w)
    } else {
        String::new()
    }
}

/// The time and the date on one line.
pub(crate) unsafe fn clock_line() -> String {
    let mut t: SYSTEMTIME = zeroed();
    GetLocalTime(&mut t);
    let mut b = [0u16; 40];
    let n = GetDateFormatW(0x0400, 0, &t, wide("ddd d").as_ptr(), b.as_mut_ptr(), 40).max(1) as usize - 1;
    format!("{}  \u{2022}  {}", clock_texts().0, String::from_utf16_lossy(&b[..n]))
}

/// Paints the bar over its glass.
pub(crate) unsafe fn paint(dc: HDC, cr: RECT, fonts: [HFONT; 4]) {
    let [f_txt, f_small, f_glyph, _] = fonts;
    let h = cr.bottom;
    let _l = liquid::Span::new("    layout");
    let l = layout(cr.right);
    drop(_l);
    let fg = GetForegroundWindow();
    let hot = HOT.get();
    let ink = pal().text;
    let rest = icon_rest();
    let mid = h / 2;
    let n = primary_n() as i32;
    let tile = |x: i32, w: i32| {
        let m = (w / 6).min(sc(4));
        RECT { left: x + m, top: sc(3), right: x + w - m, bottom: h - sc(3) }
    };
    let lit = |k: i32, on: bool| hv(k, on) * 0.1 + press_t(k) * 0.07;

    // Start
    let start_w = l.btn_width(0);
    wash(dc, tile(l.start_x, start_w), lit(0, hot == 0 || fly::is_open(fly::Kind::Start)), sc(9));
    start_mark(dc, l.start_x as f32 + start_w as f32 / 2.0, mid as f32, (rest * 0.56).round(), ink, 0.9 - 0.3 * press_t(0));

    // search: a pill, or just the magnifier
    let (sx, sw, pill) = search();
    if sw > 0 && !pill {
        wash(dc, tile(sx - sc(2), sw + sc(4)), lit(SEARCH, hot == SEARCH), sc(9));
        magnifier(dc, (sx + sw / 2) as f32, mid as f32, sc(16) as f32, ink, 0.9 - 0.3 * press_t(SEARCH));
    }
    // Task View: two windows, one behind the other
    let (tx, tw) = taskview();
    if tw > 0 {
        wash(dc, tile(tx - sc(2), tw + sc(4)), lit(TASKVIEW, hot == TASKVIEW || IsWindowVisible(SWWND.get()) != 0), sc(9));
        windows_mark(dc, (tx + tw / 2) as f32, mid as f32, sc(18) as f32, ink, 0.9 - 0.3 * press_t(TASKVIEW));
    }
    if sw > 0 && pill {
        let r = RECT { left: sx, top: sc(6), right: sx + sw, bottom: h - sc(6) };
        field(dc, r, hv(SEARCH, hot == SEARCH) + press_t(SEARCH), (r.bottom - r.top) / 2);
        magnifier(dc, (r.left + sc(19)) as f32, mid as f32, sc(13) as f32, ink, 0.6);
        SelectObject(dc, f_txt);
        text(dc, t!("Поиск", "Search", ja: "検索", pt: "Pesquisar", zh: "搜索"), RECT { left: r.left + sc(34), right: r.right - sc(10), ..r }, pal().dim, DT_LEFT);
    }
    if n > 1 {
        divider(dc, apps_x0() - divider_room() / 2, h);
    }
    let _a = liquid::Span::new("    apps");

    // the apps: a tile behind the one in front, a short line under each running one
    let a0 = apps_x0();
    let apps_limit = (l.apps.0 - divider_room()).max(a0);
    let app_rest = if l.bw >= cell() {
        rest
    } else {
        let air = (sc(18) as f32 * l.bw as f32 / cell().max(1) as f32).round().clamp(sc(4) as f32, sc(18) as f32);
        rest.min((l.bw as f32 - air).max(sc(10) as f32))
    };
    let saved = SaveDC(dc);
    IntersectClipRect(dc, a0, 0, apps_limit, h);
    BTNS.with_borrow(|btns| {
        for (i, b) in btns.iter().take(PRIMARY_N.get()).enumerate().skip(1) {
            let k = i as i32;
            let x = l.btn_pos(k);
            if x >= apps_limit {
                break;
            }
            let cx = x as f32 + l.bw as f32 / 2.0;
            let act = b.wins.contains(&fg);
            let tp = press_t(k);
            let key = b.pin.map(|p| -(p as isize) - 1).or_else(|| b.wins.first().map(|&w| w as isize)).unwrap_or(0);
            let att = !act && FLASH.with_borrow(|f| b.wins.iter().any(|w| f.contains(w)));
            wash(dc, tile(x, l.bw), if act { 0.13 } else { 0.0 } + lit(k, hot == k), sc(9));
            let s = (app_rest * (0.7 + 0.3 * appear(key))).round();
            let lift = hop(key, !b.wins.is_empty(), att) * sc(4) as f32;
            let ic = match b.pin {
                Some(p) => PINS.with_borrow(|pins| pins.get(p).map_or(null_mut(), |p| p.icon)),
                None => b.icon,
            };
            let ic = if ic.is_null() { b.wins.first().map_or(ic, |&w| icon_of(w)) } else { ic };
            if !ic.is_null() {
                draw_icon(dc, ic, (cx - s / 2.0).round(), ((h as f32 - s) / 2.0 - sc(1) as f32 - lift).round(), s, tp);
            }
            if !b.wins.is_empty() && i18n::style::glass_cfg().dots {
                let min = b.wins.iter().all(|&w| IsIconic(w) != 0);
                let w = if act { sc(14).min((l.bw - sc(4)).max(sc(5))) } else { sc(5).min((l.bw - sc(2)).max(sc(3))) } as f32;
                let t = (sc(4) as f32 * 0.5).max(2.0);
                let (c, a) = if att { (pal().accent, 1.0) } else { (ink, if act { 0.78 } else if min { 0.3 } else { 0.46 }) };
                fill_round(dc, cx - w / 2.0, h as f32 - sc(5) as f32 * 0.5 - t, w, t, t / 2.0, c, a);
            }
        }
    });
    RestoreDC(dc, saved);
    let apps_right = if n > 1 { (a0 + (n - 1) * l.bw).min(apps_limit) } else { a0 - divider_room() };
    divider(dc, apps_right + divider_room() / 2, h);

    drop(_a);
    let _r = liquid::Span::new("    right");
    // the right group: the same pieces as the other styles, soft washes for hover
    let (top, bot) = (sc(6), h - sc(6));
    let cell = |x: i32, w: i32| RECT { left: x, top, right: x + w, bottom: bot };
    let open_tf = IsWindowVisible(TRAYFLY.get()) != 0;
    wash(dc, cell(l.apps.0, sc(24)), lit(TAPP, hot == TAPP || open_tf), sc(8));
    let turn = ease(hv(TF_KEY, open_tf));
    let cc = cell(l.apps.0, sc(24));
    chevron(dc, (cc.left + cc.right) / 2, mid, icon_sc(5), 180.0 + 180.0 * turn, mix(ink, pal().accent, turn));
    let bar = bar_idx();
    TAPPS.with_borrow(|t| {
        for (k, &ix) in bar.iter().enumerate() {
            let (i, ti) = (k + 1, &t[ix]);
            let x = l.apps.0 + i as i32 * sc(24);
            wash(dc, cell(x, sc(24)), lit(TAPP + i as i32, hot == TAPP + i as i32), sc(8));
            if !ti.icon.is_null() {
                let size = icon_sc(16);
                DrawIconEx(dc, x + (sc(24) - size) / 2, mid - size / 2, ti.icon, size, size, 0, null_mut(), DI_NORMAL);
            }
        }
    });
    SelectObject(dc, f_txt);
    widgets::paint(dc, l.wid.0, top, bot);
    paint_power(dc, &l, hot, f_glyph, |s, len| RECT { left: s, top, right: s + len, bottom: bot });
    let tb = RECT { left: l.sys.0, top, right: l.sys.1, bottom: bot };
    let (st, vink) = status();
    wash(dc, cell(tb.left, st.lang), lit(LANG, hot == LANG), sc(8));
    let grp = RECT { left: tb.left + st.pill, top, right: tb.right, bottom: bot };
    let tg = hv(SYS_GRP, matches!(hot, WIFI_I | VOL_I | BAT_I) || fly::is_open(fly::Kind::Quick));
    wash(dc, grp, tg * 0.1 + press_t(WIFI_I).max(press_t(VOL_I)).max(press_t(BAT_I)) * 0.07, sc(8));
    SelectObject(dc, f_small);
    let lang = LANG_LABEL.with_borrow(|label| shelf::short_lang(label)); // EN, AR: two letters, as on the notch
    text(dc, &lang, cell(tb.left, st.lang), mix(ink, pal().dim, 0.3), DT_CENTER);
    net_icon(dc, tb.left + st.wifi.0, mid, st.wifi.1, f_glyph);
    SelectObject(dc, f_glyph);
    let (vol, muted) = VOL.get();
    let vg = if muted || vol == 0 { "\u{E74F}" } else if vol < 34 { "\u{E993}" } else if vol < 67 { "\u{E994}" } else { "\u{E995}" };
    // by its ink, not its cell: the speaker starts where the layout says and stands level with its neighbours
    SetTextColor(dc, if muted { BAD } else { ink });
    let vw = wide(vg);
    windows_sys::Win32::Graphics::Gdi::TextOutW(dc, tb.left + st.vol - vink[0], mid - vink[3] / 2 - vink[2], vw.as_ptr(), vw.len() as i32 - 1);
    let (pct, ac) = BAT.get();
    if pct >= 0 {
        // the battery: a rounded outline, the charge as a fill, the percentage beside it
        let x = tb.left + st.bat.0;
        let (bw, bh) = (st.bat.1, st.bat.2);
        let by = mid - bh / 2;
        let g = canvas(dc);
        if !g.is_null() {
            let mut pen: *mut GpPen = null_mut();
            GdipCreatePen1(argb(ink, 0.55), sc(1) as f32, UnitPixel, &mut pen);
            let o = round_path(x as f32 + 0.5, by as f32 + 0.5, bw as f32 - 1.0, bh as f32 - 1.0, sc(3) as f32);
            windows_sys::Win32::Graphics::GdiPlus::GdipDrawPath(g, pen, o);
            GdipDeletePen(pen);
            GdipDeletePath(o);
            let col = if ac { GOOD } else if pct <= 15 { BAD } else { ink };
            let fw = ((bw - sc(4)) as f32 * pct as f32 / 100.0).max(sc(2) as f32);
            let f = round_path(x as f32 + sc(2) as f32, by as f32 + sc(2) as f32, fw, (bh - sc(4)) as f32, sc(1) as f32 + 0.5);
            let mut br: *mut GpSolidFill = null_mut();
            GdipCreateSolidFill(argb(col, 1.0), &mut br);
            GdipFillPath(g, br as *mut GpBrush, f);
            GdipDeletePath(f);
            let nub = round_path((x + bw) as f32 + sc(1) as f32 * 0.5, (by + bh / 2) as f32 - sc(2) as f32, sc(2) as f32, sc(4) as f32, sc(1) as f32);
            windows_sys::Win32::Graphics::GdiPlus::GdipSetSolidFillColor(br, argb(ink, 0.55));
            GdipFillPath(g, br as *mut GpBrush, nub);
            GdipDeletePath(nub);
            GdipDeleteBrush(br as *mut GpBrush);
            GdipDeleteGraphics(g);
        }
        SelectObject(dc, f_small);
        text(dc, &format!("{pct}%"), RECT { left: tb.left + st.pct, top, right: tb.right + sc(40), bottom: bot }, ink, DT_LEFT | DT_NOCLIP);
    }
    // the bell: lit in the accent with their number when notifications wait
    let bw = bell_w();
    if bw > 0 {
        let b = cell(bell_x(&l), bw);
        let count = NOTES.get();
        wash(dc, b, lit(BELL, hot == BELL), sc(8));
        SelectObject(dc, f_glyph);
        let gl = RECT { right: if count > 0 { b.left + sc(30) } else { b.right }, ..b };
        text(dc, if count > 0 { "\u{EA8F}" } else { "\u{EA8F}" }, gl, if count > 0 { ink } else { mix(ink, pal().dim, 0.5) }, DT_CENTER);
        if count > 0 {
            // the number in a small accent capsule
            let s = if count > 9 { "9+".to_string() } else { count.to_string() };
            let (pw, ph) = (sc(if count > 9 { 20 } else { 16 }) as f32, sc(16) as f32);
            let px = (b.left + sc(27)) as f32;
            fill_round(dc, px, mid as f32 - ph / 2.0, pw, ph, ph / 2.0, pal().accent, 1.0);
            SelectObject(dc, f_small);
            text(dc, &s, RECT { left: px as i32, top: b.top, right: (px + pw) as i32, bottom: b.bottom }, rgb(255, 255, 255), DT_CENTER);
        }
    }
    // the clock: the time and the date on one line
    let cb = cell(l.clock.0, l.clock.1 - l.clock.0);
    wash(dc, cb, lit(CLOCK, hot == CLOCK || fly::is_open(fly::Kind::Cal)), sc(8));
    SelectObject(dc, f_txt);
    text(dc, &clock_line(), cb, ink, DT_CENTER);
}

/// The bar's corner radius for a bar `h` px tall (the roundness setting: nearly square .. capsule).
pub(crate) fn radius(h: i32) -> i32 {
    if !crate::mac_dock() {
        return 0;
    }
    let k = i18n::style::glass_cfg().round as f32 / 100.0;
    ((h as f32 / 2.0) * (0.12 + 0.88 * k)) as i32
}

/// A 32-bit top-down DIB section (a glass window's back buffer), and its pixels.
pub(crate) unsafe fn dib(wdc: HDC, w: i32, h: i32) -> (HBITMAP, *mut u32) {
    let mut bi: BITMAPINFO = zeroed();
    bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w.max(1), biHeight: -h.max(1), biPlanes: 1, biBitCount: 32, biCompression: 0, ..zeroed() };
    let mut bits = null_mut();
    let bmp = CreateDIBSection(wdc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    (bmp, bits as *mut u32)
}

/// A first install: opens the welcome page of Oxid's settings, once. The mark is written before the page opens, so a
/// bar that starts again in the meantime does not open a second one. The page runs as the user, not as the
/// administrator the bar is: the settings it writes have to stay the user's own files.
pub(crate) unsafe fn welcome() {
    if !crate::mac() || !i18n::style::welcome_due() {
        return;
    }
    let Some(app) = std::env::current_exe().ok().map(|p| p.with_file_name("oxid-settings.exe")).filter(|p| p.exists()) else { return };
    i18n::style::welcome_seen();
    i18n::launch::executable_args(&app, &["--welcome"]);
}

/// The name of the account the bar runs as, as Windows shows it ("Ada Lovelace"); a local account has only its user
/// name. Asked once.
pub(crate) fn user_name() -> String {
    #[link(name = "secur32")]
    unsafe extern "system" {
        fn GetUserNameExW(format: i32, name: *mut u16, len: *mut u32) -> u8;
    }
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        let mut b = [0u16; 256];
        let mut n = b.len() as u32;
        let full = if unsafe { GetUserNameExW(3 /* NameDisplay */, b.as_mut_ptr(), &mut n) } != 0 { String::from_utf16_lossy(&b[..(n as usize).min(b.len())]).trim().to_string() } else { String::new() };
        if full.is_empty() { std::env::var("USERNAME").unwrap_or_default() } else { full }
    })
    .clone()
}

/// The picture of that account, or null when it has none: Windows keeps the sizes it made of it listed under
/// HKLM\...\AccountPicture\Users\<the account's SID>. Loaded once.
unsafe fn account_picture() -> *mut GpImage {
    use windows_sys::Win32::{
        Graphics::GdiPlus::GdipLoadImageFromFile,
        Security::{Authorization::ConvertSidToStringSidW, GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser},
        System::{Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW}, Threading::{GetCurrentProcess, OpenProcessToken}},
    };
    thread_local! { static PICTURE: Cell<Option<isize>> = const { Cell::new(None) }; }
    if let Some(p) = PICTURE.get() {
        return p as *mut GpImage;
    }
    let mut img: *mut GpImage = null_mut();
    let mut tok = null_mut();
    if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) != 0 {
        let mut buf = [0u64; 64];
        let mut need = 0;
        let mut sid = null_mut();
        if GetTokenInformation(tok, TokenUser, buf.as_mut_ptr() as _, size_of_val(&buf) as u32, &mut need) != 0 && ConvertSidToStringSidW((*(buf.as_ptr() as *const TOKEN_USER)).User.Sid, &mut sid) != 0 {
            let len = (0..).take_while(|&i| *sid.add(i) != 0).count();
            let key = wide(&format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\AccountPicture\Users\{}", String::from_utf16_lossy(std::slice::from_raw_parts(sid, len))));
            windows_sys::Win32::Foundation::LocalFree(sid as _);
            // 96 px is enough for the small round picture at any scale; the others in case that one is missing
            for size in ["Image96", "Image192", "Image64", "Image48"] {
                let mut path = [0u16; 520];
                let mut n = (path.len() * 2) as u32;
                if RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), wide(size).as_ptr(), RRF_RT_REG_SZ, null_mut(), path.as_mut_ptr().cast(), &mut n) == 0 && GdipLoadImageFromFile(path.as_ptr(), &mut img) == 0 && !img.is_null() {
                    break;
                }
                img = null_mut();
            }
        }
        CloseHandle(tok);
    }
    PICTURE.set(Some(img as isize));
    img
}

/// The account's picture as a disc `s` px across at (x, y). false = the account has none (nothing is drawn).
pub(crate) unsafe fn draw_avatar(dc: HDC, x: f32, y: f32, s: f32) -> bool {
    use windows_sys::Win32::Graphics::GdiPlus::{GdipCreateTexture, GdipDeleteBrush, GdipFillEllipse, GdipGetImageHeight, GdipGetImageWidth, GdipScaleTextureTransform, GdipTranslateTextureTransform, GpBrush, GpTexture, MatrixOrderAppend, WrapModeClamp};
    let img = account_picture();
    let g = if img.is_null() { null_mut() } else { canvas(dc) };
    if g.is_null() {
        return false;
    }
    let (mut iw, mut ih) = (0u32, 0u32);
    GdipGetImageWidth(img, &mut iw);
    GdipGetImageHeight(img, &mut ih);
    let mut brush: *mut GpTexture = null_mut();
    let ok = iw > 0 && ih > 0 && GdipCreateTexture(img, WrapModeClamp, &mut brush) == 0 && !brush.is_null();
    if ok {
        // the picture fills the disc: scaled by its shorter side and centred, then moved to where the disc is
        let k = s / iw.min(ih) as f32;
        GdipScaleTextureTransform(brush, k, k, MatrixOrderAppend);
        GdipTranslateTextureTransform(brush, x - (iw as f32 * k - s) / 2.0, y - (ih as f32 * k - s) / 2.0, MatrixOrderAppend);
        GdipFillEllipse(g, brush as *mut GpBrush, x, y, s, s);
        GdipDeleteBrush(brush as *mut GpBrush);
    }
    GdipDeleteGraphics(g);
    ok
}

/// Windows has an update waiting for a restart (Settings, Windows Update: "Restart required"): it leaves this key
/// until the restart is done. Asked of the registry every ten seconds at most.
pub(crate) fn update_waits() -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, RegCloseKey, RegOpenKeyExW};
    thread_local! { static LAST: Cell<(u64, bool)> = const { Cell::new((0, false)) }; }
    let now = unsafe { now_ms() }.max(1);
    let (at, was) = LAST.get();
    if at != 0 && now.saturating_sub(at) < 10_000 {
        return was;
    }
    let mut key = null_mut();
    let waits = unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired").as_ptr(), 0, KEY_QUERY_VALUE, &mut key) } == 0;
    if waits {
        unsafe { RegCloseKey(key) };
    }
    LAST.set((now, waits));
    waits
}

/// Restarts (or shuts down) letting Windows finish its update on the way, as its own "Update and restart" and
/// "Update and shut down" do; a plain restart leaves the update waiting. false = Windows refused, nothing happens.
pub(crate) unsafe fn power_with_update(restart: bool) -> bool {
    use windows_sys::Win32::{
        Security::{AdjustTokenPrivileges, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY},
        System::{
            Shutdown::{InitiateShutdownW, SHTDN_REASON_FLAG_PLANNED, SHTDN_REASON_MAJOR_OPERATINGSYSTEM, SHTDN_REASON_MINOR_UPGRADE, SHUTDOWN_INSTALL_UPDATES, SHUTDOWN_POWEROFF, SHUTDOWN_RESTART},
            Threading::{GetCurrentProcess, OpenProcessToken},
        },
    };
    // the right to shut down is in every user's token, switched off until asked for
    let mut tok = null_mut();
    if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut tok) != 0 {
        let mut tp: TOKEN_PRIVILEGES = zeroed();
        tp.PrivilegeCount = 1;
        tp.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        if LookupPrivilegeValueW(null(), wide("SeShutdownPrivilege").as_ptr(), &mut tp.Privileges[0].Luid) != 0 {
            AdjustTokenPrivileges(tok, 0, &tp, 0, null_mut(), null_mut());
        }
        CloseHandle(tok);
    }
    let how = if restart { SHUTDOWN_RESTART } else { SHUTDOWN_POWEROFF };
    // nobody is logged off by force: with someone else signed in Windows refuses, and the plain restart is used
    InitiateShutdownW(null_mut(), null_mut(), 0, how | SHUTDOWN_INSTALL_UPDATES, SHTDN_REASON_MAJOR_OPERATINGSYSTEM | SHTDN_REASON_MINOR_UPGRADE | SHTDN_REASON_FLAG_PLANNED) == 0
}
