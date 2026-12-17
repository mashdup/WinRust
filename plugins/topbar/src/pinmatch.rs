//! Which pin a window belongs to: the rule that puts a window on a pinned button, kept apart from the Win32 code so it
//! also compiles and tests on the host (`rustc --test plugins/topbar/src/pinmatch.rs`).

/// One pin of the window's executable: its index in the bar's pin list and the AppUserModelID its shortcut carries
/// (lower-case, "" when it has none).
pub(crate) type PinKey<'a> = (usize, &'a str);

/// The pin a window belongs to, if any. `pins` are the pins of the window's executable in bar order; `claimed` remembers
/// which AUMID-less pins already stand for a window's AppUserModelID in this pass.
pub(crate) fn pick_pin(pins: &[PinKey], claimed: &mut Vec<(usize, String)>, id: &str) -> Option<usize> {
    if let Some((i, _)) = pins.iter().find(|(_, a)| !id.is_empty() && *a == id) {
        return Some(*i);
    }
    if id.is_empty() {
        return pins.iter().find(|(_, a)| a.is_empty()).map(|(i, _)| *i);
    }
    // A pin without an AppUserModelID cannot tell web apps apart: it stands for one of them only, and the next
    // different one gets its own button instead of joining it (#508).
    if let Some((i, _)) = claimed.iter().find(|(_, a)| a == id) {
        return Some(*i);
    }
    let free = pins.iter().find(|(i, a)| a.is_empty() && !claimed.iter().any(|(c, _)| c == i)).map(|(i, _)| *i)?;
    claimed.push((free, id.to_string()));
    Some(free)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two web apps of one browser, neither pin carrying an AppUserModelID: each window must get a button of its own
    /// instead of both collapsing into the first pin (#508).
    #[test]
    fn web_apps_of_one_browser_do_not_share_a_pin() {
        let pins = [(0, ""), (1, "")];
        let mut claimed = Vec::new();
        assert_eq!(pick_pin(&pins, &mut claimed, "brave_webapp_a"), Some(0));
        assert_eq!(pick_pin(&pins, &mut claimed, "brave_webapp_b"), Some(1));
    }

    /// One pin cannot stand for two different web apps: the second one stays a button of its own.
    #[test]
    fn one_pin_takes_only_one_unknown_web_app() {
        let pins = [(0, "")];
        let mut claimed = Vec::new();
        assert_eq!(pick_pin(&pins, &mut claimed, "webapp_a"), Some(0));
        assert_eq!(pick_pin(&pins, &mut claimed, "webapp_b"), None);
    }

    /// Several windows of the same web app stay together on the pin they already claimed.
    #[test]
    fn windows_of_the_same_web_app_share_their_pin() {
        let pins = [(0, ""), (1, "")];
        let mut claimed = Vec::new();
        assert_eq!(pick_pin(&pins, &mut claimed, "webapp_a"), Some(0));
        assert_eq!(pick_pin(&pins, &mut claimed, "webapp_a"), Some(0));
    }

    /// A pin that carries the window's own AppUserModelID still wins, AUMID-less pins or not.
    #[test]
    fn an_exact_app_id_still_wins() {
        let pins = [(0, ""), (1, "exact")];
        let mut claimed = Vec::new();
        assert_eq!(pick_pin(&pins, &mut claimed, "exact"), Some(1));
    }

    /// Windows without an AppUserModelID keep grouping on the first AUMID-less pin: two Notepad windows, one button.
    #[test]
    fn windows_without_an_app_id_keep_grouping() {
        let pins = [(0, "")];
        let mut claimed = Vec::new();
        assert_eq!(pick_pin(&pins, &mut claimed, ""), Some(0));
        assert_eq!(pick_pin(&pins, &mut claimed, ""), Some(0));
    }

    /// A pin that belongs to another app is never taken by a window with an AppUserModelID.
    #[test]
    fn a_pin_with_another_app_id_never_takes_it() {
        let pins = [(0, "other")];
        let mut claimed = Vec::new();
        assert_eq!(pick_pin(&pins, &mut claimed, "mine"), None);
    }
}
