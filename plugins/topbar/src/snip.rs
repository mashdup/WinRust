//! topbar: which capture hotkey the bar takes for itself (split out of run.rs; pure, so it can be tested on the host).

const VK_SNAPSHOT: u32 = 0x2C; // PrtSc
const S: u32 = b'S' as u32;

/// The capture key the bar handles instead of letting it through.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Snip {
    PrtSc,
    WinShiftS,
}

/// `no_snip`: the user asked the bar not to intercept the capture keys.
/// `explorer_up`: Explorer's taskbar runs, so it opens its own capture for PrtSc.
/// `down`: the key went down (PrtSc is taken on both, its release included).
pub(crate) fn owned(no_snip: bool, explorer_up: bool, vk: u32, down: bool, win: bool, shift: bool) -> Option<Snip> {
    if no_snip {
        return None; // the user wants the keys to reach Windows and other capture tools
    }
    if !explorer_up && vk == VK_SNAPSHOT {
        return Some(Snip::PrtSc);
    }
    if vk == S && down && win && shift {
        return Some(Snip::WinShiftS);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prtsc_is_ours_only_without_explorer() {
        assert_eq!(owned(false, false, VK_SNAPSHOT, true, false, false), Some(Snip::PrtSc));
        assert_eq!(owned(false, false, VK_SNAPSHOT, false, false, false), Some(Snip::PrtSc)); // the release too
        assert_eq!(owned(false, true, VK_SNAPSHOT, true, false, false), None);
    }

    #[test]
    fn win_shift_s_only_on_key_down() {
        assert_eq!(owned(false, true, S, true, true, true), Some(Snip::WinShiftS));
        assert_eq!(owned(false, true, S, false, true, true), None);
        assert_eq!(owned(false, true, S, true, false, true), None);
        assert_eq!(owned(false, true, S, true, true, false), None);
        assert_eq!(owned(false, true, b'X' as u32, true, true, true), None);
    }

    #[test]
    fn no_snip_lets_both_through() {
        assert_eq!(owned(true, false, VK_SNAPSHOT, true, false, false), None);
        assert_eq!(owned(true, true, S, true, true, true), None);
    }
}
