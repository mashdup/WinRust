//! topbar: hiding the stock Windows taskbar and bringing it back.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

pub(super) unsafe fn set_state(hwnd: HWND, state: usize) {
    let mut ab: APPBARDATA = zeroed();
    ab.cbSize = size_of::<APPBARDATA>() as u32;
    ab.hWnd = hwnd;
    ab.lParam = state as isize;
    SHAppBarMessage(ABM_SETSTATE, &mut ab);
}

/// Hides the real taskbar and sets it to auto-hide so Windows gives its work-area strip back.
pub(super) unsafe fn hide_taskbar() {
    set_state(tray()[0], ABS_AUTOHIDE as usize);
    for t in ours_to_hide() {
        ShowWindow(t, SW_HIDE);
    }
}

/// Explorer's taskbars the bar replaces: the other monitors' ones while it has bars there (a display without a taskbar
/// counts as one), and on a display without a taskbar always.
pub(super) unsafe fn ours_to_hide() -> Vec<HWND> {
    let all = second::enabled();
    tray().into_iter().enumerate().filter(|&(i, t)| !t.is_null() && (i == 0 || all || second::hidden_at(t))).map(|(_, t)| t).collect()
}

pub(super) fn taskbar_state_file() -> PathBuf {
    appdata_file("topbar-taskbar-state.txt")
}

/// The taskbar mode (always on top / auto-hide bits) the user had before the bar hid it. It lives in a file so that
/// `--restore` (reshell's watchdog after a crash) puts back the user's own mode, not the Windows default.
pub(super) fn saved_taskbar_state() -> Option<usize> {
    std::fs::read_to_string(taskbar_state_file()).ok()?.trim().parse().ok()
}

pub(super) fn forget_taskbar_state() {
    let _ = std::fs::remove_file(taskbar_state_file());
}

/// At start: the mode to give back later. A file left by a crashed run wins (explorer's current mode is then our own
/// auto-hide); otherwise the current mode is the user's and is written down. Without explorer's taskbar: the default.
pub(super) unsafe fn remember_taskbar_state() -> usize {
    if let Some(s) = saved_taskbar_state() {
        return s;
    }
    let tb = tray()[0];
    if tb.is_null() {
        return ABS_ALWAYSONTOP as usize;
    }
    let mut ab: APPBARDATA = zeroed();
    ab.cbSize = size_of::<APPBARDATA>() as u32;
    ab.hWnd = tb;
    let s = SHAppBarMessage(ABM_GETSTATE, &mut ab);
    let _ = std::fs::write(taskbar_state_file(), s.to_string());
    s
}

pub(super) unsafe fn show_taskbar(state: usize) {
    let tb = tray()[0];
    if tb.is_null() {
        // No explorer taskbar (rs-shell): start explorer to bring back the native taskbar (#302).
        let _ = winrust_common::proc::start_shell_explorer();
        return;
    }
    set_state(tb, state);
    for t in tray().into_iter().filter(|t| !t.is_null()) {
        ShowWindow(t, SW_SHOWNA);
    }
}

// explorer re-shows its taskbar on hover / restart; hide it again
pub(super) unsafe fn hide_taskbar_if_shown() {
    if ours_to_hide().into_iter().any(|t| IsWindowVisible(t) != 0) {
        hide_taskbar();
    }
}
