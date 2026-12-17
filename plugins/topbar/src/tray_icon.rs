//! The rule for a tray icon update (NIF_ICON), kept free of Windows types so it can be tested on any host.
//!
//! Apps blink their tray icon by alternating a real hIcon with hIcon = 0. The empty frame is the
//! "off" half of that blink, not a no-op: dropping it leaves the icon permanently visible (#622).

/// What a NIF_ICON frame does to the icon we store for one tray item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconFrame {
    /// Leave the stored icon as it is.
    Keep,
    /// Drop the stored icon: the sender asked for an empty frame.
    Clear,
    /// Replace the stored icon with the freshly copied one.
    Show,
}

/// `stored`: an icon is currently shown for this item. `raw_null`: the frame carries hIcon = 0.
/// `copied`: CopyIcon returned a usable handle for a non-null hIcon.
pub fn icon_frame(stored: bool, raw_null: bool, copied: bool) -> IconFrame {
    if raw_null {
        if stored { IconFrame::Clear } else { IconFrame::Keep }
    } else if copied {
        IconFrame::Show
    } else {
        IconFrame::Keep
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_frame_clears_a_shown_icon() {
        // WeChat sends hIcon = 0 between two real icons; that frame must hide the icon.
        assert_eq!(icon_frame(true, true, false), IconFrame::Clear);
    }

    #[test]
    fn off_frame_without_an_icon_changes_nothing() {
        assert_eq!(icon_frame(false, true, false), IconFrame::Keep);
    }

    #[test]
    fn on_frame_replaces_the_icon() {
        assert_eq!(icon_frame(true, false, true), IconFrame::Show);
        assert_eq!(icon_frame(false, false, true), IconFrame::Show);
    }

    #[test]
    fn a_failed_copy_keeps_the_icon() {
        assert_eq!(icon_frame(true, false, false), IconFrame::Keep);
    }
}
