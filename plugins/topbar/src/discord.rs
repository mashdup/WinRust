//! Discord's unread count, read from its window title ("(3) Discord | Friends"). Under Explorer the app's own overlay
//! badge goes to Explorer's hidden taskbar, so the bar would show nothing; the title is what Discord itself reports.

/// discord.exe, discordptb.exe, discordcanary.exe, discorddevelopment.exe (`exe` is a lower-case full path).
pub(crate) fn is_discord(exe: &str) -> bool {
    let name = exe.rsplit(['\\', '/']).next().unwrap_or(exe);
    matches!(name, "discord.exe" | "discordptb.exe" | "discordcanary.exe" | "discorddevelopment.exe")
}

/// The count at the start of a Discord title; "99+" is 100. Only "(N) Discord…", never a number elsewhere in it.
pub(crate) fn title_count(title: &str) -> Option<u32> {
    let (raw, tail) = title.strip_prefix('(')?.split_once(") ")?;
    let brand = tail.split_once(" | ").map_or(tail, |(b, _)| b);
    if !matches!(brand, "Discord" | "Discord PTB" | "Discord Canary" | "Discord Development") {
        return None;
    }
    if raw == "99+" {
        return Some(100);
    }
    if raw.is_empty() || raw.len() > 9 || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    raw.parse::<u32>().ok().map(|n| n.min(100))
}

pub(crate) fn label(n: u32) -> String {
    if n > 99 { "99+".into() } else { n.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_from_discords_own_title() {
        assert_eq!(title_count("(3) Discord | Friends"), Some(3));
        assert_eq!(title_count("(0) Discord"), Some(0));
        assert_eq!(title_count("(99+) Discord"), Some(100));
        assert_eq!(title_count("(150) Discord Canary | Friends"), Some(100));
        assert_eq!(title_count("(9) Discord PTB"), Some(9));
        assert_eq!(label(100), "99+");
        assert_eq!(label(13), "13");
    }

    #[test]
    fn no_invented_counts() {
        for s in ["Discord", "Discord | (10) channel", "(3) Discord discussion", "(3) Brave", "(x) Discord", "(-1) Discord", "() Discord", "(999999999999999999) Discord", "(3+) Discord"] {
            assert_eq!(title_count(s), None, "{s}");
        }
    }

    #[test]
    fn only_discord_programs() {
        assert!(is_discord(r"c:\users\a\appdata\local\discord\app-1.0\discord.exe"));
        assert!(is_discord(r"c:\x\discordcanary.exe"));
        assert!(!is_discord(r"c:\x\update.exe"));
        assert!(!is_discord(r"c:\x\notdiscord.exe"));
    }
}
