//! Which taskbar buttons windows share. One button per app, but a generic host process (Store apps in
//! ApplicationFrameHost, java, python...) can host windows of several apps, so such a window is told apart by its
//! AppUserModelID instead of its executable alone (#90, #518).

/// A process that hosts windows of other apps.
pub(crate) fn is_host(exe: &str) -> bool {
    const HOSTS: [&str; 8] = [
        "applicationframehost.exe",
        "javaw.exe",
        "java.exe",
        "pythonw.exe",
        "python.exe",
        "mmc.exe",
        "rundll32.exe",
        "dllhost.exe",
    ];
    HOSTS.iter().any(|h| exe.rsplit('\\').next() == Some(*h))
}

/// The key windows of one button share. None = a button of its own.
pub(crate) fn group_key(exe: &str, aumid: &str) -> Option<String> {
    // a host process is shared by several apps, so only its windows that carry an app id can be grouped;
    // windows of an ordinary app belong together whether or not they have one
    if exe.is_empty() || (is_host(exe) && aumid.is_empty()) {
        return None;
    }
    Some(format!("{exe}|{aumid}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: &str = r"c:\windows\system32\applicationframehost.exe";
    const NOTES: &str = "microsoft.microsoftstickynotes_8wekyb3d8bbwe!app";
    const CALC: &str = "microsoft.windowscalculator_8wekyb3d8bbwe!app";

    #[test]
    fn windows_of_one_store_app_group() {
        assert!(
            group_key(FRAME, NOTES).is_some(),
            "a hosted window with an app id can be grouped"
        );
        assert_eq!(group_key(FRAME, NOTES), group_key(FRAME, NOTES));
        assert_ne!(
            group_key(FRAME, NOTES),
            group_key(FRAME, CALC),
            "different Store apps stay apart"
        );
        assert_eq!(
            group_key(FRAME, ""),
            None,
            "a host window without an app id cannot be told from another app"
        );
    }

    #[test]
    fn ordinary_apps_group_by_executable() {
        let exe = r"c:\program files\brave\brave.exe";
        assert_eq!(group_key(exe, ""), group_key(exe, ""));
        assert_eq!(group_key(exe, ""), Some(format!("{exe}|")));
        assert_ne!(group_key(exe, ""), group_key(exe, "brave.profile1"));
        assert_eq!(group_key("", "x"), None);
    }
}
