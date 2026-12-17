//! Where a program puts the window it opens.
//!
//! All of them used to pass `CW_USEDEFAULT, CW_USEDEFAULT`, which is the cascade Windows does for a program that has no
//! opinion: the window lands wherever the last one would have, and a size in pixels (1280x800 for the disk and photo
//! windows) does not follow the scaling at all. On a 1280x800 screen at 125% the result hangs off both sides and its
//! title bar ends up under the taskbar. `centered` puts it in the middle of the monitor the user is on, keeps a margin
//! from the edges, and shrinks it when the size asked for is bigger than the work area.
use std::mem::size_of;

use windows_sys::Win32::{
    Foundation::POINT,
    Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST},
    UI::WindowsAndMessaging::GetCursorPos,
};

/// A rectangle for `CreateWindowExW`: the size after fitting, and the place that centres it.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Place {
    /// `(x, y, width, height)`, the order `CreateWindowExW` wants them in.
    pub fn rect(self) -> (i32, i32, i32, i32) {
        (self.x, self.y, self.w, self.h)
    }
}

/// The work area of the monitor under the pointer: a window is usually asked for from where the user clicked, and before
/// there is a window there is nothing better to ask.
fn work_area() -> Option<(i32, i32, i32, i32)> {
    unsafe {
        let mut p = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut p) == 0 {
            return None;
        }
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
            return None;
        }
        let r = mi.rcWork;
        Some((r.left, r.top, r.right - r.left, r.bottom - r.top))
    }
}

/// `w` x `h` centred on that work area, a margin from every edge; asked for more than fits, the window is made as large
/// as the margin allows instead of hanging off the screen.
pub fn centered(w: i32, h: i32) -> Place {
    let Some((left, top, aw, ah)) = work_area() else {
        return Place { x: 0, y: 0, w, h }; // no work area to speak of: leave it to Windows
    };
    let m = (aw.min(ah) / 24).max(24); // about 4% of the shorter side
    let max_w = (aw - 2 * m).max(aw / 2);
    let max_h = (ah - 2 * m).max(ah / 2);
    let w = w.clamp(1, max_w);
    let h = h.clamp(1, max_h);
    Place { x: left + (aw - w) / 2, y: top + (ah - h) / 2, w, h }
}

#[cfg(test)]
mod tests {
    use super::Place;

    #[test]
    fn rect_keeps_the_order_of_create_window() {
        let p = Place { x: 1, y: 2, w: 3, h: 4 };
        assert_eq!(p.rect(), (1, 2, 3, 4));
    }
}
