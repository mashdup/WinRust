//! topbar: getting out of the way of full screen windows.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

thread_local! {
    pub(super) static DESK_T: Cell<u64> = const { Cell::new(0) }; // last moment the bar had a reason to stay on the desktop
    pub(super) static FS_OFF: Cell<u64> = const { Cell::new(0) }; // when a fullscreen window was last missing, ms (0 = it is there)
    pub(super) static FS_POLL: Cell<bool> = const { Cell::new(true) }; // timer 3 runs (set in main)
}

/// True when the foreground window covers the whole primary monitor (game, F11 video, presentation).
/// A maximized window does not: the bar's reserved strip keeps it below the bar.
pub(super) unsafe fn fullscreen_now(bar: HWND) -> bool {
    fullscreen_monitors(bar).iter().any(|m| (m[0], m[1]) == (0, 0))
}

fn quns_is_fullscreen(state: i32) -> bool {
    matches!(state, 2..=4) // QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, QUNS_PRESENTATION_MODE
}

/// True when Windows reports a fullscreen game, video, or presentation via `SHQueryUserNotificationState`.
pub(crate) unsafe fn quns_fullscreen() -> bool {
    let mut q = 0;
    windows_sys::Win32::UI::Shell::SHQueryUserNotificationState(&mut q) >= 0 && quns_is_fullscreen(q)
}

/// Does a fullscreen window keep its monitor while `fg` has the focus? Yes unless something else was brought up on that
/// very monitor: working on another screen does not end a video or a game on this one.
pub(super) fn keeps_fullscreen(is_fg: bool, fg_is_desktop: bool, fg_on_its_monitor: bool) -> bool {
    is_fg || fg_is_desktop || !fg_on_its_monitor
}

/// Every monitor a fullscreen window covers: the foreground one's, and those of windows seen fullscreen that still are.
pub(crate) unsafe fn fullscreen_monitors(bar: HWND) -> Vec<[i32; 4]> {
    thread_local!(static HELD: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) });
    let now = fg_covers(bar);
    let fg = GetForegroundWindow();
    let mut cls = [0u16; 16];
    let n = GetClassNameW(fg, cls.as_mut_ptr(), 16).max(0) as usize;
    let desktop = fg.is_null() || fg == GetShellWindow() || matches!(String::from_utf16_lossy(&cls[..n]).as_str(), "Progman" | "WorkerW");
    let fg_mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
    let mut found: Vec<[i32; 4]> = now.iter().map(|m| [m.left, m.top, m.right, m.bottom]).collect();
    HELD.with_borrow_mut(|held| {
        if now.is_some() && !fg.is_null() && !held.contains(&(fg as isize)) {
            held.push(fg as isize);
        }
        held.retain(|&h| {
            let w = h as HWND;
            let mut cloaked = 0u32;
            if IsWindow(w) == 0 || IsWindowVisible(w) == 0 || IsIconic(w) != 0 {
                return false;
            }
            DwmGetWindowAttribute(w, 14, &mut cloaked as *mut _ as *mut _, 4);
            let mon = MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST);
            let mut mi: MONITORINFO = zeroed();
            mi.cbSize = size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(mon, &mut mi);
            let mut r: RECT = zeroed();
            GetWindowRect(w, &mut r);
            let caption = GetWindowLongW(w, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION;
            let m = mi.rcMonitor;
            let keep = cloaked == 0 && covers_monitor(r, m, caption, IsZoomed(w) != 0) && keeps_fullscreen(w == fg, desktop, mon == fg_mon);
            if keep {
                found.push([m.left, m.top, m.right, m.bottom]);
            }
            keep
        });
    });
    found
}

/// The monitor the foreground window covers whole, if it covers one.
pub(super) unsafe fn fg_covers(bar: HWND) -> Option<RECT> {
    let fg = GetForegroundWindow();
    if fg.is_null() || fg == bar || IsWindowVisible(fg) == 0 {
        return None;
    }
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST), &mut mi);
    let m = mi.rcMonitor;
    // A fullscreen game brought back with Alt+Tab gets the foreground while still minimized and only then switches the screen
    // over: if the bar stayed on top then, the game lost fullscreen again. The window that was fullscreen counts as such
    // while it comes back, and so does any Direct3D game Windows itself reports as fullscreen.
    let mut quns = 0;
    if windows_sys::Win32::UI::Shell::SHQueryUserNotificationState(&mut quns) >= 0 && quns == 3 {
        return Some(m); // QUNS_RUNNING_D3D_FULL_SCREEN
    }
    if IsIconic(fg) != 0 {
        return (fg as isize == FS_WND.get()).then_some(m);
    }
    let mut cls = [0u16; 64];
    let n = GetClassNameW(fg, cls.as_mut_ptr(), 64).max(0) as usize;
    if matches!(String::from_utf16_lossy(&cls[..n]).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "RustExplorer" | "WinRustClip" | "WinRustBarSettings") {
        return None; // the desktop itself is full size (rs-shell's desktop is a rust-explorer window; a file manager is never "fullscreen")
    }
    let mut r: RECT = zeroed();
    GetWindowRect(fg, &mut r);
    let caption = GetWindowLongW(fg, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION;
    // a maximized window that fills the screen under the macOS dock is an app, not a game: the dock decides for itself.
    // Not one that dropped its whole frame, though: that is a browser's video or a player gone full screen
    let style = GetWindowLongW(fg, GWL_STYLE) as u32;
    let fs = covers_monitor(r, m, caption, IsZoomed(fg) != 0) && !(IsZoomed(fg) != 0 && mac_dock() && mac::floats() && !bare(style));
    // Screen-capture tools keep their own full-screen overlay (topmost, borderless, usually a tool window) up while
    // the selection is made: the bar sliding away under it flickered (#224) and, for overlays held for the whole
    // capture, the bar sat the capture out and only came back ~1.5 s after it. Keep the bar in place for them.
    // Known exes first (portable builds rename the exe, so Sniplite is matched by its file-name prefix), then any
    // borderless topmost tool/layered window: a fullscreen game or video is neither while covering the screen.
    let exe = if fs { exe_of(fg).to_lowercase() } else { String::new() };
    let file = exe.rsplit('\\').next().unwrap_or("");
    let capture = file.starts_with("sniplite")
        || [
            "snippingtool.exe", "screenclippinghost.exe", "snipaste.exe", "pixpin.exe", "fscapture.exe",
            "greenshot.exe", "sharex.exe", "screentogif.exe", "flameshot.exe", "winshuncapture.exe",
            "picpick.exe",
        ].contains(&file);
    let exs = GetWindowLongW(fg, GWL_EXSTYLE) as u32;
    let overlay = exs & WS_EX_TOPMOST != 0
        && exs & WS_EX_APPWINDOW == 0
        && exs & (WS_EX_TOOLWINDOW | WS_EX_LAYERED) != 0;
    if capture || overlay {
        return None;
    }
    if fs {
        FS_WND.set(fg as isize);
    }
    fs.then_some(m)
}

/// A game switching into fullscreen leaves the screen without any foreground window for a moment, again and again until it
/// settles: the bar must not come back in that moment (it would land on top and knock the game out of fullscreen, which then
/// tries again, in a loop). So the bar returns only once fullscreen has been gone for 1.5 s without a break.
pub(super) unsafe fn fs_settled(now_fs: bool) -> bool {
    if now_fs {
        FS_OFF.set(0);
        return true;
    }
    if !FULLSCREEN.load(Relaxed) {
        return false;
    }
    if now_ms().saturating_sub(FS_LEFT.get()) < 1500 {
        FS_OFF.set(0);
        return false;
    }
    // the same window back with a frame (video left fullscreen) or gone: no game switching, no wait (#269)
    let w = FS_WND.get() as HWND;
    if !w.is_null() && (IsWindow(w) == 0 || (GetForegroundWindow() == w && IsIconic(w) == 0 && GetWindowLongW(w, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION)) {
        FS_OFF.set(0);
        return false;
    }
    let now = now_ms();
    if FS_OFF.get() == 0 {
        FS_OFF.set(now);
    }
    if now.saturating_sub(FS_OFF.get()) < 1500 {
        return true;
    }
    FS_OFF.set(0);
    false
}

/// A window with no frame left at all, neither a title nor a sizing border. Maximized and as big as the monitor it is
/// an app in full screen: Chromium browsers and some players stay "maximized" when their video takes the screen,
/// and they take off both. An app that is frameless by design keeps the sizing border while it is merely maximized.
pub(crate) fn bare(style: u32) -> bool {
    style & WS_CAPTION != WS_CAPTION && style & WS_THICKFRAME == 0
}

/// A framed maximized window overhangs the monitor by its border and is not fullscreen (#88); but a game in "borderless
/// window" mode that keeps its caption style while sized to the monitor (SDL, GLFW, Dota 2 and others) is. Such a window
/// can sit a pixel past the monitor edge (Minecraft: 1921 wide on a 1920 monitor), so it has to "cover", not "equal".
pub(super) fn covers_monitor(r: RECT, m: RECT, caption: bool, zoomed: bool) -> bool {
    if caption && zoomed {
        return false; // a framed maximized window: not a game (#88)
    }
    if caption && (r.left < m.left - 1 || r.top < m.top - 1) {
        return false; // its border overhangs: a framed window sized like a maximized one (Firefox after restore, #237)
    }
    r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
}

/// The hidden icons are open, or a menu (a tray app's) is: auto-hide waits (#345).
pub(super) unsafe fn tray_in_use() -> bool {
    IsWindowVisible(TRAYFLY.get()) != 0 || IsWindowVisible(FindWindowW(wide("#32768").as_ptr(), null())) != 0
}

/// A window in the way of a bar at `bar` ([left, top, right, bottom]). Our file manager and the desktop share a class
/// and the desktop is as big as the screen, so those count only maximized.
pub(super) fn in_the_way(class: &str, zoomed: bool, win: [i32; 4], bar: [i32; 4]) -> bool {
    if matches!(class, "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "WinRustClip") {
        return false;
    }
    zoomed || (class != "RustExplorer" && win[0] < bar[2] && win[2] > bar[0] && win[1] < bar[3] && win[3] > bar[1])
}

/// Smart auto-hide: the foreground window on the bar's monitor is maximized or reaches under the bar (#458).
pub(crate) unsafe fn front_covers(bar_wnd: HWND, bar: [i32; 4]) -> bool {
    let fg = GetForegroundWindow();
    if fg.is_null() || fg == bar_wnd || IsIconic(fg) != 0 || IsWindowVisible(fg) == 0
        || MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) != MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTONEAREST) {
        return false;
    }
    let mut cls = [0u16; 64];
    let n = GetClassNameW(fg, cls.as_mut_ptr(), 64).max(0) as usize;
    let mut r: RECT = zeroed();
    GetWindowRect(fg, &mut r);
    in_the_way(&String::from_utf16_lossy(&cls[..n]), IsZoomed(fg) != 0, [r.left, r.top, r.right, r.bottom], bar)
}

/// Where the shown primary bar is.
pub(super) unsafe fn bar_area() -> [i32; 4] {
    if vert() {
        let x = if i18n::style::side() == i18n::style::Side::Left { 0 } else { GetSystemMetrics(SM_CXSCREEN) - bar_h() };
        [x, 0, x + bar_h(), GetSystemMetrics(SM_CYSCREEN)]
    } else {
        let (x, w) = bar_x_w();
        [x, bar_top(), x + w, bar_top() + bar_h()]
    }
}

// Start is an explicit request to see the bar, even during the fullscreen settling delay.
pub(super) fn hide_for_fullscreen(fullscreen: bool, start_open: bool) -> bool {
    fullscreen && !start_open
}

pub(super) unsafe fn fs_update(hwnd: HWND) {
    update_remote_fg(GetForegroundWindow());
    second::update(hwnd);
    let fs = hide_for_fullscreen(fs_settled(fullscreen_now(hwnd)), fly::is_open(fly::Kind::Start));
    // a fullscreen game keeps the screen: the pointer at the bottom edge does not bring the bar (games park it at the
    // edges all the time); Win opens Start, which brings the bar with it
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    // auto-hide: the bar leaves 2 s after the pointer does and comes back at the bottom edge (an open flyout keeps it)
    let now = now_ms();
    let sh = GetSystemMetrics(SM_CYSCREEN);
    let sw = GetSystemMetrics(SM_CXSCREEN);
    let on_primary = pt.x >= 0 && pt.x < sw && pt.y >= 0 && pt.y < sh;
    let over = (on_primary && if vert() {
        if i18n::style::side() == i18n::style::Side::Left { pt.x <= 0 || (pt.x < bar_h() && BAR_P.get() > 0.0) } else { pt.x >= sw - 1 || (pt.x >= sw - bar_h() && BAR_P.get() > 0.0) }
    } else if at_top() { pt.y <= 0 || (pt.y < bar_h() && BAR_P.get() > 0.0) } else { pt.y >= sh - 1 || (pt.y >= sh - bar_h() - dock_gap() && BAR_P.get() > 0.0) }) || shelf::under(pt);
    if mac_dock() {
        mac::fit_app(GetForegroundWindow()); // a window just maximized gets its app's height without waiting for the 1 s tick
    }
    let mac_cov = mac_dock() && mac::covered(hwnd);
    let hides = mac_cov || match i18n::style::autohide_mode() {
        i18n::style::AutoHide::Always => true,
        i18n::style::AutoHide::Smart => !fly::any_open() && front_covers(hwnd, bar_area()),
        i18n::style::AutoHide::Off => dock_covered(),
    };
    if fs || !hides || fly::any_open() || over || tray_in_use() {
        DESK_T.set(now);
    }
    // out of a full-screen app's way at once; auto-hide waits for the pointer to be gone a while
    let delay = if mac_cov { 250 } else { match opt(Opt::HideDelay) { 0 if mac_dock() => 500, 0 => 2000, ms => ms as u64 } }; // #321
    if mac_dock() && !vert() && !at_top() {
        let watch = !fs && hides;
        if watch && !EDGE.get().0 {
            SetTimer(hwnd, 44, 20, None);
        }
        EDGE.set((watch, delay));
    }
    let desk = !fs && hides && now.saturating_sub(DESK_T.get()) >= delay;
    if DESK_HIDE.swap(desk, Relaxed) != desk {
        bar_anim(hwnd);
    }
    if FULLSCREEN.swap(fs, Relaxed) != fs {
        island::wake(); // hides over a fullscreen app, comes back after it
        if fs {
            mac::corner_hide(); // at once: the screen's corner is the film's (its "leave full screen" is often there)
            fly::close_now();
            hide_tip(hwnd);
            thumbs::hide_preview();
        }
        bar_anim(hwnd);
    }
    // the 250 ms watch is only needed while the pointer decides (auto-hide, dock, bar away); otherwise
    // the foreground event, ABN_FULLSCREENAPP and the 1 s tick call this
    let poll = i18n::style::autohide() || dock() || DESK_HIDE.load(Relaxed) || FS_OFF.get() != 0;
    if FS_POLL.replace(poll) != poll {
        if poll {
            SetTimer(hwnd, 3, 250, None);
        } else {
            KillTimer(hwnd, 3);
        }
    }
}

/// The dock is in the way of the window in front (one dragged down under it): it hides like over the
/// desktop and comes back when the pointer touches the bottom edge.
pub(super) unsafe fn dock_covered() -> bool {
    if !dock() || mac_dock() {
        return false;
    }
    let fg = GetForegroundWindow();
    // a maximized window never hides the dock (it could stay gone until the window was restored)
    if fg.is_null() || IsIconic(fg) != 0 || IsZoomed(fg) != 0 || fg == BAR.load(Relaxed) as HWND || fly::any_open() {
        return false;
    }
    let mut r: RECT = zeroed();
    GetWindowRect(fg, &mut r);
    let (x, w) = bar_x_w();
    let top = GetSystemMetrics(SM_CYSCREEN) - bar_h() - dock_gap();
    r.bottom > top && r.right > x && r.left < x + w
}

/// A bar that should be on screen but is hidden or off its edge (a late display change at boot) is put back (#287).
pub(super) unsafe fn keep_in_place(hwnd: HWND) {
    let mut r: RECT = zeroed();
    GetWindowRect(hwnd, &mut r);
    // A content-fit bar has to take its new width even while it is slid away: with auto-hide "always" the bar is off
    // screen most of the time and no window event would re-place it, so it kept the width of an earlier content and
    // the row ran over the tray and the widget pills (#540). Never touch it over a fullscreen game.
    let wrong_height = vert() && r.bottom - r.top != GetSystemMetrics(SM_CYSCREEN);
    let wrong_width = !vert() && r.right - r.left != bar_x_w().1;
    if !FULLSCREEN.load(Relaxed) && (wrong_height || wrong_width) {
        place(hwnd);
        return;
    }
    if FULLSCREEN.load(Relaxed) || DESK_HIDE.load(Relaxed) || i18n::style::autohide_mode() == i18n::style::AutoHide::Always {
        return;
    }
    if BAR_P.get() < 1.0 {
        bar_anim(hwnd);
        return;
    }
    if IsWindowVisible(hwnd) == 0 || (r.left, r.top) != bar_pos() {
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        place(hwnd);
    }
}

#[cfg(test)]
mod quns_tests {
    use super::quns_is_fullscreen;

    #[test]
    fn matches_fullscreen_and_presentation_states() {
        assert!(!quns_is_fullscreen(1)); // QUNS_NOT_PRESENT
        assert!(quns_is_fullscreen(2));  // QUNS_BUSY
        assert!(quns_is_fullscreen(3));  // QUNS_RUNNING_D3D_FULL_SCREEN
        assert!(quns_is_fullscreen(4));  // QUNS_PRESENTATION_MODE
        assert!(!quns_is_fullscreen(5)); // QUNS_ACCEPTS_NOTIFICATIONS
        assert!(!quns_is_fullscreen(6)); // QUNS_QUIET_TIME
        assert!(!quns_is_fullscreen(7)); // QUNS_APP
    }
}
