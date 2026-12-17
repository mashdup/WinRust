//! Win+D without Explorer: minimize every app window, press again to bring the same windows back.
//! Used by reshell (keyboard hook) and rs-shell (when it is the shell).
use std::sync::Mutex;
use crate::window_list;
use windows_sys::{
    core::BOOL,
    Win32::{Foundation::{HWND, LPARAM}, Graphics::Dwm::DwmGetWindowAttribute, UI::WindowsAndMessaging::*},
};

/// The windows the last press minimized, and the ones that stayed open through it (a window that refuses to minimize).
static HIDDEN: Mutex<(Vec<isize>, Vec<isize>)> = Mutex::new((Vec::new(), Vec::new()));

/// The next press brings the windows back if nothing changed since: they are all still minimized and no window was
/// opened meanwhile. Anything else on screen means "minimize": after a window was brought back by hand the old list
/// must not turn the next press into a silent "restore". A window that stays open however often it is minimized (a
/// background app's helper window) does not count as "something opened": it kept every press from restoring.
pub fn toggle() {
    toggle_report();
}

/// `toggle`, and what it did: (windows minimized, windows brought back).
pub fn toggle_report() -> (usize, usize) {
    let mut st = HIDDEN.lock().unwrap();
    unsafe {
        let open = || {
            let mut v: Vec<isize> = vec![];
            EnumWindows(Some(collect), &mut v as *mut _ as LPARAM);
            v
        };
        let v = open();
        let untouched = !st.0.is_empty() && st.0.iter().all(|&h| IsWindow(h as HWND) == 0 || IsIconic(h as HWND) != 0) && v.iter().all(|h| st.1.contains(h));
        if untouched || v.is_empty() {
            // back in the order they lay in: the lowest first, so the one that was in front ends in front
            st.0.iter().rev().for_each(|&h| { if IsWindow(h as HWND) != 0 { ShowWindow(h as HWND, SW_RESTORE); } });
            let n = st.0.len();
            *st = (Vec::new(), Vec::new());
            (0, n)
        } else {
            v.iter().for_each(|&h| { ShowWindow(h as HWND, SW_MINIMIZE); });
            let stayed = open();
            *st = (v.into_iter().filter(|h| !stayed.contains(h)).collect(), stayed);
            (st.0.len(), 0)
        }
    }
}

unsafe extern "system" fn collect(h: HWND, lp: LPARAM) -> BOOL {
    unsafe {
        let mut cloaked = 0u32; // DWMWA_CLOAKED: UWP ghosts that are "visible" but not on screen
        DwmGetWindowAttribute(h, 14, &mut cloaked as *mut _ as _, 4);
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        let tool = ex & WS_EX_TOOLWINDOW != 0; // topbar, desktop, tray hosts
        if IsWindowVisible(h) != 0 && IsIconic(h) == 0 && !tool && cloaked == 0 && GetWindow(h, GW_OWNER).is_null() && window_list::listed(GetWindowTextLengthW(h) > 0, ex) && !is_desktop(h) {
            (*(lp as *mut Vec<isize>)).push(h as isize);
        }
        1
    }
}

/// The desktop itself (Explorer's, or the rust-explorer one, which also registers as "Progman") must never be minimized.
fn is_desktop(h: HWND) -> bool {
    let mut cls = [0u16; 32];
    let n = unsafe { GetClassNameW(h, cls.as_mut_ptr(), cls.len() as i32) } as usize;
    is_desktop_class(&String::from_utf16_lossy(&cls[..n]))
}

fn is_desktop_class(c: &str) -> bool {
    matches!(c, "Progman" | "WorkerW")
}

#[cfg(test)]
mod tests {
    #[test]
    fn desktop_classes() {
        assert!(super::is_desktop_class("Progman"));
        assert!(!super::is_desktop_class("Notepad"));
    }
}
