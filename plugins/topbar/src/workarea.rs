//! The strip the bar reserves on a monitor: pure geometry, kept apart from the Win32 code so it also compiles and
//! tests on the host (`rustc --test plugins/topbar/src/workarea.rs`).

/// The bar's rectangle on a monitor.
pub(crate) fn bar_rect([l, t, r, b]: [i32; 4], h: i32, top: bool) -> [i32; 4] {
    if top { [l, t, r, t + h] } else { [l, b - h, r, b] }
}

/// What stays for maximized windows when the bar takes `strip` pixels.
pub(crate) fn work([l, t, r, b]: [i32; 4], strip: i32, top: bool) -> [i32; 4] {
    if top { [l, t + strip, r, b] } else { [l, t, r, b - strip] }
}

/// True when a monitor's work area is not what the bar reserves: its strip was lost (a fullscreen app or a display
/// change can reset it).
pub(crate) fn work_area_lost(monitor: [i32; 4], work_area: [i32; 4], strip: i32, top: bool) -> bool {
    work_area != work(monitor, strip, top)
}

/// True when the bar has to place itself again: the primary monitor's reserved area changed, or another monitor lost
/// its strip. `primary` is (reserved, current) on the primary monitor, `None` when it could not be read.
pub(crate) fn drifted(primary: Option<([i32; 4], [i32; 4])>, others: &[([i32; 4], [i32; 4])], strip: i32, top: bool) -> bool {
    primary.is_some_and(|(want, now)| want != now) || others.iter().any(|&(monitor, work_area)| work_area_lost(monitor, work_area, strip, top))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: [i32; 4] = [0, 0, 1920, 1200];
    const SIDE: [i32; 4] = [1920, 0, 3840, 1280];

    #[test]
    fn bar_and_work_follow_the_edge() {
        assert_eq!(bar_rect(MAIN, 40, true), [0, 0, 1920, 40]);
        assert_eq!(work(MAIN, 40, true), [0, 40, 1920, 1200]);
        assert_eq!(bar_rect(SIDE, 40, false), [1920, 1240, 3840, 1280]);
        assert_eq!(work(SIDE, 40, false), [1920, 0, 3840, 1240]);
    }

    #[test]
    fn nothing_drifts_when_every_monitor_keeps_its_strip() {
        let primary = Some(([0, 40, 1920, 1200], [0, 40, 1920, 1200]));
        let others = [(SIDE, [1920, 40, 3840, 1280])];
        assert!(!drifted(primary, &others, 40, true));
    }

    #[test]
    fn a_lost_strip_on_another_monitor_still_counts() {
        // the primary is exactly as reserved; the second monitor maximizes under the bar again (#601)
        let primary = Some(([0, 40, 1920, 1200], [0, 40, 1920, 1200]));
        let others = [(SIDE, [1920, 0, 3840, 1280])];
        assert!(drifted(primary, &others, 40, true));
    }

    #[test]
    fn a_bottom_bar_reserves_the_bottom_of_each_monitor() {
        // the second monitor's strip is gone: its work area is the whole monitor again
        let others = [(SIDE, [1920, 0, 3840, 1280])];
        assert!(drifted(None, &others, 40, false));
        assert!(!drifted(None, &[(SIDE, [1920, 0, 3840, 1240])], 40, false));
    }

    #[test]
    fn auto_hide_reserves_nothing() {
        let others = [(SIDE, [1920, 0, 3840, 1280])];
        assert!(!drifted(None, &others, 0, true));
    }
}
