//! The files waiting on the clipboard to be pasted (#681): a cut file shows a dimmed icon (like Explorer), a copied one a thin
//! accent outline. The set is read again whenever the clipboard changes; the rows ask it while they are drawn, so the cue
//! also comes back after going to another folder and back.
#![allow(unsafe_op_in_unsafe_fn)]

use super::*;
use std::collections::HashSet;

pub const WM_CLIPCUE: u32 = WM_APP + 12; // posted by WM_CLIPBOARDUPDATE: read the clipboard again (not inside the notification, the clipboard may still be busy)
pub const NONE: u8 = 0;
pub const COPY: u8 = 1;
pub const CUT: u8 = 2;

thread_local! {
    static CLIP: RefCell<(HashSet<String>, bool)> = RefCell::new((HashSet::new(), false)); // normalised paths, cut?
}

/// A path as it is compared: lower case, one kind of slash, no `\\?\` prefix and no trailing slash.
pub fn key(p: &Path) -> String {
    let s = p.to_string_lossy().replace('/', "\\").to_lowercase();
    let s = s.strip_prefix("\\\\?\\").unwrap_or(&s);
    if s.len() > 3 { s.trim_end_matches('\\').to_string() } else { s.to_string() }
}

/// NONE, COPY or CUT for a file: is it one of the files on the clipboard?
pub fn state(p: &Path) -> u8 {
    CLIP.with_borrow(|(set, cut)| if set.is_empty() || !set.contains(&key(p)) { NONE } else if *cut { CUT } else { COPY })
}

pub fn any() -> bool { CLIP.with_borrow(|(set, _)| !set.is_empty()) }

/// Starts listening to the clipboard for this window.
pub unsafe fn listen(h: HWND) {
    windows_sys::Win32::System::DataExchange::AddClipboardFormatListener(h);
    refresh();
}

/// Takes the files on the clipboard and repaints the list when the cue changed.
pub unsafe fn refresh() {
    let now = if windows_sys::Win32::System::DataExchange::IsClipboardFormatAvailable(15 /* CF_HDROP */) != 0 { sh::clip_get() } else { None };
    let (set, cut) = now.map_or((HashSet::new(), false), |(paths, cut)| (paths.iter().map(|p| key(p)).collect(), cut));
    let changed = CLIP.with_borrow_mut(|c| if *c != (set.clone(), cut) { *c = (set, cut); true } else { false });
    if !changed { return; }
    let list = ST.with_borrow(|st| st.list);
    if list.is_null() { return; }
    if desk() { desk_alpha::request_render(list); } else { InvalidateRect(list, ptr::null(), 0); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_ignore_case_slashes_prefix_and_trailing_slash() {
        assert_eq!(key(Path::new(r"C:\Users\Bob\A.TXT")), key(Path::new("c:/users/bob/a.txt")));
        assert_eq!(key(Path::new(r"\\?\C:\Dir\")), key(Path::new(r"c:\dir")));
        assert_eq!(key(Path::new(r"C:\")), r"c:\");
        assert_ne!(key(Path::new(r"C:\a")), key(Path::new(r"C:\ab")));
    }

    #[test]
    fn state_follows_the_set_and_the_cut_flag() {
        CLIP.with_borrow_mut(|c| *c = ([key(Path::new(r"C:\x\a.txt"))].into_iter().collect(), true));
        assert_eq!(state(Path::new(r"c:\X\A.txt")), CUT);
        assert_eq!(state(Path::new(r"C:\x\b.txt")), NONE);
        CLIP.with_borrow_mut(|c| c.1 = false);
        assert_eq!(state(Path::new(r"C:\x\a.txt")), COPY);
        CLIP.with_borrow_mut(|c| *c = (HashSet::new(), false));
        assert_eq!(state(Path::new(r"C:\x\a.txt")), NONE);
    }
}
