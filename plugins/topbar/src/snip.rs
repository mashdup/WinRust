//! topbar: which capture hotkey the bar takes for itself (split out of run.rs; pure, so it can be tested on the host).
use crate::shotcfg::{ALT, PRTSC, SHIFT, WIN, hotkey};

const S: u32 = b'S' as u32;

/// The capture the bar makes instead of letting the key through.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Snip {
    Screen,
    Window,
    Region,
}

/// `no_snip`: the user asked the bar not to intercept the capture keys.
/// `explorer_up`: Explorer's taskbar runs, so it opens its own capture for PrtSc, unless `always`.
/// `set`: the user's screenshot hotkey (0: PrtSc); a key of their own is taken under Explorer too.
/// `down`: the key went down (the hotkey is taken on both, its release included). `mods`: shotcfg's modifier bits.
pub(crate) fn owned(no_snip: bool, explorer_up: bool, always: bool, set: u32, vk: u32, down: bool, mods: u32) -> Option<Snip> {
    if no_snip {
        return None; // the user wants the keys to reach Windows and other capture tools
    }
    if vk == S && down && mods & (WIN | SHIFT) == WIN | SHIFT {
        return Some(Snip::Region);
    }
    let prtsc = set == 0 || set == PRTSC;
    let window = |alt: bool| if alt { Snip::Window } else { Snip::Screen };
    if prtsc && vk == PRTSC && !explorer_up {
        return Some(window(mods & ALT != 0)); // nobody else takes PrtSc here, whatever is held with it
    }
    if prtsc && !always {
        return None;
    }
    hotkey(set, vk, mods).map(window)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shotcfg::CTRL;

    #[test]
    fn prtsc_is_ours_only_without_explorer_unless_asked() {
        assert_eq!(owned(false, false, false, 0, PRTSC, true, 0), Some(Snip::Screen));
        assert_eq!(owned(false, false, false, 0, PRTSC, false, 0), Some(Snip::Screen)); // the release too
        assert_eq!(owned(false, false, false, 0, PRTSC, true, WIN), Some(Snip::Screen));
        assert_eq!(owned(false, true, false, 0, PRTSC, true, 0), None);
        assert_eq!(owned(false, true, true, 0, PRTSC, true, 0), Some(Snip::Screen));
        assert_eq!(owned(false, true, true, 0, PRTSC, true, WIN), None); // Windows' own Win+PrtSc
    }

    #[test]
    fn alt_takes_the_window() {
        assert_eq!(owned(false, false, false, 0, PRTSC, true, ALT), Some(Snip::Window));
        assert_eq!(owned(false, true, true, 0, PRTSC, true, ALT), Some(Snip::Window));
    }

    #[test]
    fn a_key_of_ones_own_leaves_prtsc_alone() {
        let set = CTRL | 0x70;
        assert_eq!(owned(false, true, false, set, 0x70, true, CTRL), Some(Snip::Screen));
        assert_eq!(owned(false, true, false, set, 0x70, true, 0), None);
        assert_eq!(owned(false, false, false, set, PRTSC, true, 0), None);
    }

    #[test]
    fn win_shift_s_only_on_key_down() {
        assert_eq!(owned(false, true, false, 0, S, true, WIN | SHIFT), Some(Snip::Region));
        assert_eq!(owned(false, true, false, 0, S, false, WIN | SHIFT), None);
        assert_eq!(owned(false, true, false, 0, S, true, SHIFT), None);
        assert_eq!(owned(false, true, false, 0, S, true, WIN), None);
    }

    #[test]
    fn no_snip_lets_all_through() {
        assert_eq!(owned(true, false, true, 0, PRTSC, true, 0), None);
        assert_eq!(owned(true, true, false, 0, S, true, WIN | SHIFT), None);
    }
}
