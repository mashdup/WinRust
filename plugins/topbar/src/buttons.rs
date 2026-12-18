//! topbar: the window list, the buttons, their order, layout and hit testing.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

pub(super) static SHELL_EXPLORER: AtomicBool = AtomicBool::new(true); // Explorer is the shell, even without a taskbar of its own
thread_local! {
    pub(super) static TICK: Cell<u32> = const { Cell::new(0) };
    // hwnd -> (pid, when read, AppUserModelID, icon): the AUMID is a COM call and a host app's icon up to two 40 ms
    // WM_GETICON round trips, too much for every refresh; re-read after META_TTL (apps set both shortly after start)
    pub(super) static META: RefCell<HashMap<usize, (u32, u64, String, HICON)>> = RefCell::new(HashMap::new());
}

pub(crate) fn refresh_buttons() {
    if file_manager::replacement() != i18n::replacement_file_manager() {
        unsafe { load_pins(); }
    }
    let mut wins: Vec<HWND> = Vec::new();
    unsafe { EnumWindows(Some(collect), &mut wins as *mut _ as LPARAM) };
    OVERLAYS.with_borrow_mut(|icons| icons.retain(|&(w, icon)| unsafe {
        if IsWindow(w) != 0 { return true; }
        DestroyIcon(icon);
        false
    }));
    BTNS.set(build_buttons(wins));
}

pub(super) fn build_buttons(wins: Vec<HWND>) -> Vec<Btn> {
    let split = uncombine();
    let ordered = if split {
        ORDER.with_borrow_mut(|o| {
            o.retain(|w| wins.contains(w));
            for &w in &wins {
                if !o.contains(&w) {
                    o.push(w);
                }
            }
            o.clone()
        })
    } else {
        wins
    };
    let mut btns = vec![Btn { pin: None, wins: vec![], icon: null_mut(), mon: 0, title: String::new() }];
    PINS.with_borrow(|pins| btns.extend((0..pins.len()).map(|i| Btn { pin: Some(i), wins: vec![], icon: null_mut(), mon: 0, title: String::new() })));
    let active = file_manager::replacement().is_some();
    let manager = PINS.with_borrow(|p| p.iter().position(|p| p.file_manager));
    let mut loose: Vec<HWND> = Vec::new();
    let mut anchors: Vec<(DragButton, DragButton)> = Vec::new();
    // AUMID-less pins already standing for a window's AppUserModelID: a browser's web apps must not all collapse into
    // the first pin (#508)
    let mut claimed: Vec<(usize, String)> = Vec::new();
    let explorer = file_explorer_exe();
    let explorer_pinned = !active && PINS.with_borrow(|p| p.iter().any(|p| p.target == explorer));
    for w in ordered {
        let exe = unsafe { exe_of(w) };
        if active && unsafe { file_manager::window(w, &exe) } {
            if let Some(i) = manager { btns[1 + i].wins.push(w); } else { loose.push(w); }
            continue;
        }
        let exe = as_pinned_exe(&exe, &explorer, explorer_pinned);
        // pins of one exe (two browser profiles, #132) tell their windows apart by AppUserModelID; a pin without one
        // stands for a single web app, never for all of them (#508)
        let pin = PINS.with_borrow(|p| {
            let mine: Vec<usize> = (0..p.len()).filter(|&i| !p[i].file_manager && !p[i].target.is_empty() && p[i].target == exe).collect();
            let id = unsafe { win_meta(w).0 };
            if mine.is_empty() {
                return (0..p.len()).find(|&i| !p[i].file_manager && pin_of_other_exe(&p[i].target, &p[i].args, &p[i].aumid, &exe, &id));
            }
            let keys: Vec<pinmatch::PinKey> = mine.iter().map(|&i| (i, p[i].aumid.as_str())).collect();
            pinmatch::pick_pin(&keys, &mut claimed, &id)
        });
        match pin {
            Some(i) if !split || btns[1 + i].wins.is_empty() => {
                btns[1 + i].wins.push(w);
                if split {
                    btns[1 + i].title = unsafe { win_title(w) };
                }
            }
            Some(i) => {
                let meta_icon = unsafe { win_meta(w).1 };
                let pin_icon = PINS.with_borrow(|p| p.get(i).map_or(null_mut(), |x| x.icon));
                let icon = if meta_icon.is_null() { pin_icon } else { meta_icon };
                btns.push(Btn { pin: None, wins: vec![w], icon, mon: 0, title: unsafe { win_title(w) } });
                PINS.with_borrow(|p| {
                    if let Some(p) = p.get(i) {
                        anchors.push((DragButton::Window(w as isize), DragButton::Pin(p.lnk.clone())));
                    }
                });
            }
            None => loose.push(w),
        }
    }
    if split {
        for w in loose {
            btns.push(Btn { pin: None, wins: vec![w], icon: unsafe { win_meta(w).1 }, mon: 0, title: unsafe { win_title(w) } });
        }
    } else {
        // EnumWindows lists by z-order, so clicking a window would jump its button to the front: keep the order they first appeared in
        let mut keys: Vec<String> = vec![String::new(); btns.len()]; // keys[i] belongs to btns[i]; "" matches nothing
        ORDER.with_borrow_mut(|o| {
            o.retain(|w| loose.contains(w));
            o.extend(loose.iter().filter(|w| !o.contains(w)).copied().collect::<Vec<_>>());
            for &w in o.iter() {
                // windows of one app share a button (a click then offers the list); a generic host (Store apps, java...) is told apart by
                // the window's own AppUserModelID, which is part of the key: a web app installed from Brave runs as brave.exe too (#118, #117)
                let exe = unsafe { exe_of(w) };
                let meta = unsafe { win_meta(w) };
                let key = if active && unsafe { file_manager::window(w, &exe) } { Some(file_manager::UNPINNED.to_string()) }
                    else { group_key(&exe, &meta.0) };
                let same = key.as_ref().and_then(|key| keys.iter().position(|k| k == key));
                match same {
                    Some(i) => btns[i].wins.push(w),
                    None => {
                        btns.push(Btn { pin: None, wins: vec![w], icon: meta.1, mon: 0, title: String::new() });
                        keys.push(key.unwrap_or_default());
                    }
                }
            }
        });
    }
    let keys: Vec<DragButton> = btns.iter().skip(1).filter_map(key_for_button).collect();
    BUTTON_ORDER.with_borrow_mut(|order| {
        order.retain(|key| keys.contains(key));
        for key in &keys {
            if !order.contains(key) {
                if let Some((_, anchor)) = anchors.iter().find(|(k, _)| k == key) {
                    if let Some(pos) = order.iter().position(|x| x == anchor) {
                        let mut ins = pos + 1;
                        while order.get(ins).is_some_and(|k| anchors.iter().any(|(ak, aa)| ak == k && aa == anchor)) {
                            ins += 1;
                        }
                        order.insert(ins, key.clone());
                        continue;
                    }
                }
                order.push(key.clone());
            }
        }
        btns[1..].sort_by_key(|b| key_for_button(b).and_then(|key| order.iter().position(|x| *x == key)).unwrap_or(usize::MAX));
    });
    let mut primary = btns.len();
    if opt(Opt::OwnMonitor) != 0 && second::enabled() {
        // Asked by geometry, never by the bar window's current monitor: a bar that slides away (fullscreen, auto-hide)
        // can end up at the other monitor's edge, which made the secondary bar think it had no windows (pins only).
        let main = unsafe { mon_id(MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTONEAREST)) };
        // a display without a taskbar has no bar to show its windows: they go on the primary one
        let of = |w: HWND| match unsafe { mon_id(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST)) } {
            m if m == main || second::has_bar(m) => m,
            _ => main,
        };
        (btns, primary) = by_monitor(btns, main, of);
    }
    PRIMARY_N.set(primary);
    btns
}

/// A monitor's identity that survives display changes and bar moves: the origin of its rectangle in virtual-screen
/// coordinates (unlike HMONITOR, which Windows may re-create). The primary monitor is (0, 0) = 0, the same value `Btn.mon`
/// uses for the primary entries of `by_monitor`.
pub(crate) unsafe fn mon_id(mon: HMONITOR) -> isize {
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(mon, &mut mi) == 0 {
        return 0;
    }
    ((mi.rcMonitor.left as i64) << 32 | (mi.rcMonitor.top as i64 & 0xffff_ffff)) as isize
}

/// One entry per button and monitor, so every index-based click, menu and preview sees only that bar's windows (#350).
/// The primary bar's entries come first (their number is returned); Start and pins stay on it even without windows.
pub(super) fn by_monitor(btns: Vec<Btn>, main: isize, of: impl Fn(HWND) -> isize) -> (Vec<Btn>, usize) {
    let mut others: Vec<isize> = btns.iter().flat_map(|b| &b.wins).map(|&w| of(w)).filter(|&m| m != main).collect();
    others.sort();
    others.dedup();
    let (mut out, mut primary) = (Vec::new(), 0);
    for m in std::iter::once(main).chain(others) {
        for (i, b) in btns.iter().enumerate() {
            let wins: Vec<HWND> = b.wins.iter().copied().filter(|&w| of(w) == m).collect();
            // secondary bars draw Start and idle pins from the primary entries
            if !wins.is_empty() || (m == main && (i == 0 || b.pin.is_some())) {
                out.push(Btn { pin: b.pin, wins, icon: b.icon, mon: if m == main { 0 } else { m }, title: b.title.clone() });
            }
        }
        if m == main {
            primary = out.len();
        }
    }
    (out, primary)
}

/// How many of BTNS the primary bar shows.
pub(super) fn primary_n() -> usize {
    PRIMARY_N.get().min(BTNS.with_borrow(|b| b.len()))
}

pub(super) unsafe fn win_meta(w: HWND) -> (String, HICON) {
    let mut pid = 0u32;
    GetWindowThreadProcessId(w, &mut pid);
    let now = now_ms();
    if let Some(v) = META.with_borrow(|m| m.get(&(w as usize)).filter(|e| e.0 == pid && now.saturating_sub(e.1) < META_TTL).map(|e| (e.2.clone(), e.3))) {
        return v;
    }
    let aumid = win_aumid(w);
    let v = (aumid.clone(), win_icon(w, &aumid));
    META.with_borrow_mut(|m| {
        if m.len() > 512 {
            m.clear(); // closed windows never leave on their own
        }
        m.insert(w as usize, (pid, now, v.0.clone(), v.1));
    });
    v
}

/// A minimized window that Windows left as a caption stub on the desktop (it sits at the bottom left with its restore /
/// maximize / close buttons) goes off screen, as explorer's taskbar would have done. Restoring it is unaffected.
pub(super) unsafe fn hide_stub(w: HWND) {
    let mut r: RECT = zeroed();
    if IsIconic(w) != 0 && GetWindowRect(w, &mut r) != 0 && r.left > -30000 {
        SetWindowPos(w, null_mut(), -32000, -32000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// Whether this status tick should broadcast TaskbarCreated so apps re-register their tray icons. A tray that already
/// has some icons is not complete: at logon the system's own icons arrive at once while the apps started before the bar
/// kept theirs in Explorer's hidden tray, so the ask must not stop at the first icon (#552).
pub(super) fn announce_due(tick: u32, icons: usize) -> bool {
    let ask = if tick < 60 { tick % 4 == 2 } else { tick % 60 == 2 };
    ask && (icons == 0 || tick < 60)
}

pub(super) fn refresh() {
    refresh_windows();
    refresh_status();
}

/// The buttons: on window events (win_event) and every few seconds as a safety net.
pub(super) fn refresh_windows() {
    refresh_buttons();
    BTNS.with_borrow(|b| b.iter().flat_map(|b| &b.wins).for_each(|&w| unsafe { hide_stub(w); fit_normal(w); fit_restored(w); mac::fit_app(w) }));
}

/// Everything polled once a second: battery, volume, wifi, explorer, dead tray icons.
pub(super) fn refresh_status() {
    let n = TICK.get();
    TICK.set(n + 1);
    rem::check(); // a reminder that fell due pops up
    unsafe {
        shelf::update(); // the notch's clock and apps
        shelf::retop();
        let mut p: SYSTEM_POWER_STATUS = zeroed();
        let ok = GetSystemPowerStatus(&mut p) != 0 && p.BatteryFlag & 128 == 0 && p.BatteryLifePercent <= 100;
        BAT.set(if ok { (p.BatteryLifePercent as i32, p.ACLineStatus == 1) } else { (-1, false) });
        read_volume();
        let up = !find_other("Shell_TrayWnd").is_null();
        // asked again only for a new shell window: it walks the process list
        thread_local!(static SHELL: Cell<usize> = const { Cell::new(usize::MAX) });
        let shell = GetShellWindow() as usize;
        if SHELL.replace(shell) != shell {
            SHELL_EXPLORER.store(winrust_common::settings::explorer_shell(), Relaxed);
        }
        if EXPLORER_UP.swap(up, Relaxed) && !up {
            place(BAR.load(Relaxed) as HWND); // Explorer (started for Settings) is gone and took the reserved strip with it
            // icons that apps put into Explorer's (hidden) tray went with it: ask every app to register again, now with us.
            // The empty-tray check below misses this when some icons already reached the bar.
            announce();
        }
        if !up && n % 4 == 1 && opt(Opt::NoToasts) == 0 {
            notif::poll(); // Explorer shows the pop-ups itself when it is there (#223)
        }
        // icons may still be missing (apps started before us, or explorer restarted): ask them to register again. Every
        // 4 s for the first minute, then once a minute: a PC with no tray apps at all should not wake every window in the
        // session forever
        if announce_due(n, TAPPS.with_borrow(|t| t.len())) {
            announce();
        }
        if n.is_multiple_of(3) {
            read_wifi();
        }
        refresh_discord();
    }
    unsafe {
        // icons of apps that died without NIM_DELETE
        let gone = TAPPS.with_borrow_mut(|t| {
            let n = t.len();
            t.retain(|x| {
                let alive = IsWindow(x.hwnd) != 0;
                if !alive {
                    DestroyIcon(x.icon);
                }
                alive
            });
            t.len() != n
        });
        if gone {
            fly_refresh(); // the open overflow flyout kept drawing the dead icon until the pointer moved over it (#737)
        }
        sync_host(); // kept in front of explorer's Shell_TrayWnd, over the bar
    }
}

/// What sits in slot `i` of the row: `first` = Start before the lead buttons (#226), `corner` = Start is not in the row at all.
pub(super) fn slot_key(i: i32, lead: &[i32], first: bool, corner: bool) -> i32 {
    let n = lead.len() as i32;
    if corner {
        return if i < n { lead[i as usize] } else { i - n + 1 };
    }
    match i - first as i32 {
        -1 => 0,
        k if k < n => lead[k as usize],
        _ => i - n,
    }
}

pub(crate) fn compute_widths(avail: i32, gap: i32, compact_n: i32, labeled_n: i32, icon_min: i32, icon_max: i32, label_max: i32, fit: bool) -> (i32, i32) {
    if fit {
        return (icon_max, label_max);
    }
    let total = (compact_n + labeled_n).max(1);
    let gaps = (total - 1).max(0) * gap;
    if labeled_n > 0 && avail - gaps - compact_n * icon_max >= labeled_n * icon_max {
        let lw = ((avail - gaps - compact_n * icon_max) / labeled_n).clamp(icon_max, label_max);
        (icon_max, lw)
    } else {
        let bw = ((avail - gaps) / total).clamp(icon_min, icon_max);
        (bw, bw)
    }
}

/// The x to draw `key` at when its slot is at `target`: a step of the glide from where it was; asks for another frame until it arrives.
pub(super) fn slide_x(key: &Option<DragButton>, target: i32) -> i32 {
    let Some(key) = key else { return target };
    SLIDE.with_borrow_mut(|v| {
        let at = match v.iter_mut().find(|(k, _)| k == key) {
            Some(e) => e,
            None => { v.push((key.clone(), target as f32)); v.last_mut().unwrap() }
        };
        let d = target as f32 - at.1;
        at.1 = if d.abs() < 1.0 { target as f32 } else { at.1 + d * 0.3 };
        if at.1 != target as f32 { BUSY.set(true); }
        at.1.round() as i32
    })
}

pub(super) fn move_item<T>(items: &mut Vec<T>, from: usize, to: usize) -> bool {
    if from >= items.len() || to >= items.len() || from == to { return false; }
    let item = items.remove(from);
    items.insert(to, item);
    true
}

pub(super) fn button_key(index: i32) -> Option<DragButton> {
    if index < 1 { return None; }
    BTNS.with_borrow(|b| b.get(index as usize).and_then(key_for_button))
}

pub(super) fn key_for_button(button: &Btn) -> Option<DragButton> {
    match button.pin {
        Some(i) => PINS.with_borrow(|pins| pins.get(i).map(|p| DragButton::Pin(p.lnk.clone()))),
        None => button.wins.first().map(|w| DragButton::Window(*w as isize)),
    }
}

pub(super) fn save_button_order() {
    BUTTON_ORDER.with_borrow(|order| {
        let pins = order.iter().filter_map(|key| match key { DragButton::Pin(path) => Some(std::path::Path::new(&wstr_of(path)).file_name().unwrap_or_default().to_string_lossy().into_owned()), _ => None }).collect::<Vec<_>>().join("\n");
        let _ = std::fs::write(appdata_file("topbar-pin-order.txt"), pins);
    });
}

pub(super) fn reorder_buttons(from: DragButton, to: DragButton) {
    let changed = BUTTON_ORDER.with_borrow_mut(|order| {
        if let (Some(from), Some(to)) = (order.iter().position(|x| *x == from), order.iter().position(|x| *x == to)) {
            move_item(order, from, to)
        } else {
            false
        }
    });
    if changed {
        let pins: Vec<Vec<u16>> = BUTTON_ORDER.with_borrow(|order| order.iter().filter_map(|key| match key { DragButton::Pin(path) => Some(path.clone()), _ => None }).collect());
        PINS.with_borrow_mut(|items| items.sort_by_key(|item| pins.iter().position(|p| *p == item.lnk).unwrap_or(usize::MAX)));
        refresh_buttons();
    }
}

pub(super) unsafe fn drag_target(hwnd: HWND, x: i32, y: i32) -> Option<DragButton> {
    let mut rect: RECT = zeroed();
    GetClientRect(hwnd, &mut rect);
    let (axis, length) = if vert() { (y, rect.bottom) } else { (x, rect.right) };
    let layout = layout(length);
    let count = primary_n() as i32;
    let lead = layout.lead - i32::from(i18n::style::start_left()); // the same slots as Layout::btn_pos
    let limit = if mac_dock() { layout.apps.0 - mac::divider_room() } else { layout.apps.0 };
    let slot = if layout.btn_x.is_empty() {
        drag_slot(axis, layout.x0, layout.bw, layout.gap, count, limit, lead)
    } else if count <= 1 || axis < layout.x0 || axis >= limit {
        None
    } else {
        let n = (count as usize).min(layout.btn_x.len());
        Some((1..n).find(|&i| axis < layout.btn_x[i] + layout.btn_w[i] + layout.gap / 2).unwrap_or(n - 1) as i32)
    };
    slot.and_then(button_key)
}

/// The button under `axis`: button i sits in slot i + `lead` from x0 (Layout::btn_pos); Start (0) is never a target.
pub(super) fn drag_slot(axis: i32, x0: i32, bw: i32, gap: i32, count: i32, apps_left: i32, lead: i32) -> Option<i32> {
    if count <= 1 || bw <= 0 || gap < 0 || axis < x0 || axis >= apps_left { return None; }
    Some(((axis - x0 + gap / 2) / (bw + gap) - lead).clamp(1, count - 1))
}

pub(super) fn layout(w: i32) -> Layout {
    if mac_dock() {
        // the dock: apps from the left in even cells, the right group at the right end as in the other styles
        let pad = mac::pad();
        let g = mac::group_gap(); // the pieces of the right group stand apart
        let clock = (w - pad - clock_w(), w - pad);
        let bell = if mac::bell_w() > 0 { mac::bell_w() + g } else { 0 }; // the bell stands between them and the clock
        let power = (clock.0 - g - bell - sc(32) * power_keys().len() as i32, clock.0 - g - bell);
        let sys = (power.0 - sys_w(), power.0);
        let wid = (sys.0 - g - widgets::width(), sys.0 - g);
        let apps = (wid.0 - sc(24) * tray_count() as i32, wid.0);
        let start_w = mac::cell();
        let n = primary_n() as i32;
        let a0 = mac::apps_x0();
        let room = (apps.0 - mac::divider_room() - a0).max(0);
        let bw = fit::dock_cell(n - 1, room, start_w, sc(16));
        let btn_x = (0..n).map(|i| if i == 0 { pad } else { a0 + (i - 1) * bw }).collect();
        let btn_w = (0..n).map(|i| if i == 0 { start_w } else { bw }).collect();
        return Layout { lead: 0, gear_x: -100_000, start_x: pad, x0: a0 - bw, bw, gap: 0, power, apps, sys, wid, clock, btn_x, btn_w, edge: false };
    }
    let gap = sc(4);
    let clock = (w - sc(6) - clock_w(), w - sc(6));
    let power = if power_keys().is_empty() {
        (clock.0, clock.0)
    } else {
        (clock.0 - sc(4) - sc(32) * power_keys().len() as i32, clock.0 - sc(4))
    };
    let sys = (power.0 - sc(4) - sys_w(), power.0 - sc(4));
    let wid = (sys.0 - widgets::width(), sys.0);
    let apps = (wid.0 - sc(24) * tray_count() as i32, wid.0);
    let sl = i18n::style::start_left();
    let btns_len = primary_n() as i32;
    let lead = lead_keys().len() as i32;
    let sz_idx = i18n::style::bar_size() as usize % 3;
    if show_labels() {
        let labeled: Vec<bool> = BTNS.with_borrow(|b| b.iter().take(primary_n()).enumerate().map(|(i, b)| i > 0 && !b.wins.is_empty()).collect());
        let (icon_min, icon_max, label_max) = (sc(16), sc(44 + [-6, 0, 8][sz_idx]), sc(160 + [-12, 0, 20][sz_idx]));
        let labeled_n = labeled.iter().filter(|&&on| on).count() as i32;
        let idle_pins = labeled.iter().skip(1).filter(|&&on| !on).count() as i32;
        let compact_n = lead + i32::from(!sl) + idle_pins;
        let right_edge = apps.0 - sc(8);
        let base_left = sc(GEAR_X.0) + if opt(Opt::NoGear) != 0 { 0 } else { sc(GEAR_X.1 + 6) };
        let avail = (right_edge - (base_left + if sl { icon_max + gap } else { 0 })).max(1);
        let (bw, lw) = compute_widths(avail, gap, compact_n, labeled_n, icon_min, icon_max, label_max, fit_mode());
        let (start_left_x, gear_x) = if sl {
            let sx = sc(GEAR_X.0);
            (sx, sx + bw + gap)
        } else {
            (0, sc(GEAR_X.0))
        };
        let left_min = gear_x + if opt(Opt::NoGear) != 0 { 0 } else { sc(GEAR_X.1 + 6) };
        let gaps = (compact_n + labeled_n - 1).max(0) * gap;
        let row_w = compact_n * bw + labeled_n * lw + gaps;
        let right_limit = right_edge - row_w;
        let centered = (w - row_w) / 2;
        let x0 = if i18n::style::align_left() { left_min } else { centered }.min(right_limit).max(left_min);
        let edge = x0 == left_min;
        let start_x = if sl { start_left_x } else { x0 + if opt(Opt::StartFirst) != 0 { 0 } else { lead * (bw + gap) } };
        let mut btn_x = Vec::with_capacity(labeled.len());
        let mut btn_w = Vec::with_capacity(labeled.len());
        if !labeled.is_empty() {
            btn_x.push(start_x);
            btn_w.push(bw);
        }
        let mut cur = x0 + (lead + i32::from(!sl)) * (bw + gap);
        for &on in labeled.iter().skip(1) {
            let w_i = if on { lw } else { bw };
            btn_x.push(cur);
            btn_w.push(w_i);
            cur += w_i + gap;
        }
        return Layout { lead, gear_x, start_x, x0, bw, gap, power, apps, sys, wid, clock, btn_x, btn_w, edge };
    }
    // A Win 11 taskbar button has one fixed width: the icon plus the same air on both sides. Deriving it from "whatever is
    // left" made the whole row breathe with the tray, the clock and the widgets, so one digit more in "CPU 100%" shrank
    // every icon and slid the row sideways (#466, #436, #346, #235). A row that truly does not fit is compressed instead,
    // and never below 16 px.
    let total_n = (btns_len + lead).max(1); // + the search and Task View slots
    let group_n = (total_n - i32::from(sl)).max(1);
    let pitch = fit::compact_width(icon_px(), sc(8)); // the number `fit_content_w()` reserves per compact button
    let gear_air = if opt(Opt::NoGear) != 0 { 0 } else { sc(GEAR_X.1 + 6) };
    let left_min = sc(GEAR_X.0) + if sl { pitch + gap } else { 0 } + gear_air; // clear of the gear (and Start if pinned left)
    let room = (apps.0 - sc(8) - left_min).max(sc(16)); // from the left end of the row to the tray icons
    let bw = if fit_mode() || group_n * (pitch + gap) - gap <= room { pitch } else { (((room + gap) / group_n) - gap).clamp(sc(16), pitch) };
    let group_w = group_n * (bw + gap) - gap;
    // ...but never so far right that the windows' buttons run into the tray: then the whole row shifts left
    let right_limit = (apps.0 - sc(8) - group_w).max(left_min);
    let start_left_x = if sl { sc(GEAR_X.0) } else { 0 };
    let gear_x = if sl { sc(GEAR_X.0) + bw + gap } else { sc(GEAR_X.0) };
    let x0 = if i18n::style::align_left() { left_min } else { ((w - group_w) / 2).clamp(left_min, right_limit) };
    let start_x = if sl { start_left_x } else { x0 + if opt(Opt::StartFirst) != 0 { 0 } else { lead * (bw + gap) } };
    Layout { lead, gear_x, start_x, x0, bw, gap, power, apps, sys, wid, clock, btn_x: Vec::new(), btn_w: Vec::new(), edge: x0 == left_min }
}

pub(super) unsafe fn hit(hwnd: HWND, x: i32, y: i32) -> i32 {
    let mut r: RECT = zeroed();
    GetClientRect(hwnd, &mut r);
    // a side bar runs the same layout along its height
    let (x, l) = if vert() { (y, layout(r.bottom)) } else { (x, layout(r.right)) };
    let (sl, gear) = (i18n::style::start_left(), opt(Opt::NoGear) == 0);
    if mac_dock() {
        let n = primary_n() as i32;
        let (sx, sw, _) = mac::search();
        let (tx, tw) = mac::taskview();
        if x < l.start_x + l.btn_width(0) {
            return 0; // Start reaches to the bar's left end
        }
        if sw > 0 && x >= sx && x < sx + sw {
            return SEARCH;
        }
        if tw > 0 && x >= tx && x < tx + tw {
            return TASKVIEW;
        }
        let bx = mac::bell_x(&l);
        if mac::bell_w() > 0 && x >= bx && x < bx + mac::bell_w() {
            return BELL;
        }
        let a0 = mac::apps_x0();
        let apps_end = (a0 + (n - 1) * l.bw).min(l.apps.0 - mac::divider_room());
        if n > 1 && x >= a0 && x < apps_end {
            return 1 + (x - a0) / l.bw;
        }
        if x < l.apps.0 {
            return NONE; // a divider's air
        }
    } else if sl {
        if x < l.start_x + l.bw {
            return 0; // Start reaches all the way to the screen corner
        }
        if gear && x >= l.gear_x && x < l.gear_x + sc(GEAR_X.1) {
            return GEAR;
        }
    } else if gear && x < l.gear_x + sc(GEAR_X.1) {
        return GEAR;
    }
    // Start pinned left and the gear already reach the corner. Without them the row's first button takes the padding
    // before it when the row starts at the bar's start and the bar at the screen's edge: the corner pixel opens it (#675)
    let corner = x >= 0 && !sl && !gear && l.edge && { // x < 0: a captured drag that left the bar, not the corner
        let (bx, by) = bar_pos();
        if vert() { by <= 0 } else { bx <= 0 }
    };
    let first = || slot_key(0, lead_keys(), opt(Opt::StartFirst) != 0, sl);
    if x >= l.clock.1 {
        return SHOWDESK;
    }
    if x >= l.clock.0 {
        return CLOCK;
    }
    if x >= l.power.0 {
        return power_keys().get(((x - l.power.0) / sc(32)) as usize).copied().unwrap_or(NONE);
    }
    if x >= l.sys.0 {
        let d = x - l.sys.0;
        if mac_dock() {
            let st = mac::status().0;
            return if d < st.lang { LANG } else if d < st.cuts.0 { WIFI_I } else if d < st.cuts.1 || BAT.get().0 < 0 { VOL_I } else { BAT_I };
        }
        let (lw, ww) = (sc(lang_slot()), sc(SYS_WIFI));
        return if d < lw { LANG } else if d < lw + ww { WIFI_I } else if d < lw + ww + sc(SYS_VOL) { VOL_I } else if BAT.get().0 >= 0 { BAT_I } else { NONE };
    }
    if x >= l.wid.0 {
        return if x < l.wid.0 + widgets::meter_width() { CPU_METER } else { NONE };
    }
    if x >= l.apps.0 {
        // no chevron when nothing is hidden: the first kept icon then sits in its slot
        return TAPP + (x - l.apps.0) / sc(24) + i32::from(!tray::chevron_shown());
    }
    if !l.btn_x.is_empty() {
        let lead_n = l.lead + i32::from(!sl);
        let d = x - l.x0;
        if d < 0 {
            return if corner { first() } else { NONE };
        }
        let slot = d / (l.bw + l.gap);
        if slot < lead_n {
            return if d % (l.bw + l.gap) >= l.bw { NONE } else { slot_key(slot, lead_keys(), opt(Opt::StartFirst) != 0, sl) };
        }
        for i in 1..l.btn_x.len() {
            let bx = l.btn_x[i];
            if x >= bx && x < bx + l.btn_w[i] {
                return i as i32;
            }
        }
        return NONE;
    }
    let n = primary_n() as i32 + l.lead - i32::from(sl);
    let (d, i) = (x - l.x0, (x - l.x0) / (l.bw + l.gap));
    if d < 0 && corner && n > 0 { first() } else if d < 0 || d % (l.bw + l.gap) >= l.bw || i >= n { NONE } else { slot_key(i, lead_keys(), opt(Opt::StartFirst) != 0, sl) }
}
