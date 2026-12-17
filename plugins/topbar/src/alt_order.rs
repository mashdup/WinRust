//! Alt+Tab order for the switcher.
//!
//! `EnumWindows` lists windows in z-order, and the topmost band comes before every normal window:
//! an always-on-top overlay (a game's FPS meter, a mini player, a docking tool) is therefore
//! listed right after the active window and takes the first pick of Alt+Tab. The switcher should
//! keep the normal tiering: the foreground window, then the normal windows, then the topmost ones.

/// Reorders `wins` (z-order, each with its `WS_EX_TOPMOST` flag) for the switcher.
/// `foreground` is the active window, if any. The order inside each tier is kept.
pub fn switcher_order<T: Copy + PartialEq>(wins: &[(T, bool)], foreground: Option<T>) -> Vec<T> {
    let (mut first, mut normal, mut top) = (Vec::new(), Vec::new(), Vec::new());
    for &(w, topmost) in wins {
        if Some(w) == foreground {
            first.push(w);
        } else if topmost {
            top.push(w);
        } else {
            normal.push(w);
        }
    }
    first.extend(normal);
    first.extend(top);
    first
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_always_on_top_overlay_does_not_take_the_first_pick() {
        // z-order from EnumWindows: the overlay is topmost, so it comes before every normal window
        let wins = [(1, true), (2, false), (3, false)];
        assert_eq!(switcher_order(&wins, Some(2)), [2, 3, 1]);
    }

    #[test]
    fn the_foreground_window_stays_first_even_when_it_is_topmost() {
        let wins = [(1, true), (2, true), (3, false)];
        assert_eq!(switcher_order(&wins, Some(1)), [1, 3, 2]);
    }

    #[test]
    fn without_a_foreground_window_normal_windows_come_first() {
        let wins = [(1, true), (2, false), (3, true), (4, false)];
        assert_eq!(switcher_order(&wins, None), [2, 4, 1, 3]);
    }

    #[test]
    fn each_tier_keeps_its_z_order() {
        let wins = [(1, false), (2, true), (3, false), (4, true), (5, false)];
        assert_eq!(switcher_order(&wins, Some(3)), [3, 1, 5, 2, 4]);
    }
}
