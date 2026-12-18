//! Start uses the shell item's own elevation verb. AppContainer apps may have no such verb.
use super::*;
use windows::{
    Win32::UI::{
        Shell::{BHID_SFUIObject, CMINVOKECOMMANDINFO, CMF_NORMAL, GCS_VERBA, IContextMenu, IShellItem, SHCreateItemFromParsingName},
        WindowsAndMessaging::HMENU as Menu,
    },
    core::{PCSTR, PSTR},
};

pub(super) enum Launcher<'a> {
    File(&'a [u16]),
    Packaged(IContextMenu, usize),
}

impl<'a> Launcher<'a> {
    pub(super) fn for_app(path: &'a [u16], text: &str) -> Option<Self> {
        if text.is_empty() || text.starts_with(GROUP) { return None; }
        if !text.starts_with("shell:") { return Some(Self::File(path)); }
        text.strip_prefix(r"shell:AppsFolder\")?;
        // Ask only on demand. Never resolve a package's private executable or elevate a command interpreter.
        unsafe {
            let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None).ok()?;
            let menu: IContextMenu = item.BindToHandler(None, &BHID_SFUIObject).ok()?;
            let popup = CreatePopupMenu();
            if popup.is_null() { return None; }
            let result = menu.QueryContextMenu(Menu(popup), 0, 1, 0x7fff, CMF_NORMAL);
            let command = if result.is_ok() {
                (0..(result.0 as usize & 0xffff)).find(|&offset| {
                    let mut verb = [0u8; 64];
                    menu.GetCommandString(offset, GCS_VERBA, None, PSTR(verb.as_mut_ptr()), verb.len() as u32).is_ok()
                        && verb[..6].eq_ignore_ascii_case(b"runas\0")
                })
            } else { None };
            DestroyMenu(popup);
            command.map(|offset| Self::Packaged(menu, offset))
        }
    }

    pub(super) fn launch(self) {
        close();
        unsafe {
            match self {
                Self::File(path) => {
                    ShellExecuteW(null_mut(), wide("runas").as_ptr(), path.as_ptr(), null(), null(), SW_SHOWNORMAL);
                }
                Self::Packaged(menu, offset) => {
                    // Numeric command offsets belong to the same IContextMenu that supplied the verb.
                    let info = CMINVOKECOMMANDINFO {
                        cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
                        lpVerb: PCSTR(offset as *const u8),
                        nShow: SW_SHOWNORMAL,
                        ..Default::default()
                    };
                    let _ = menu.InvokeCommand(&info);
                }
            }
        }
    }
}

fn chord(ctrl: bool, shift: bool, other: bool) -> bool { ctrl && shift && !other }

// Intercept before TranslateMessage so a cancelled prompt cannot also trigger ordinary Enter.
pub(crate) fn start_admin_key(msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN || msg.wParam != VK_RETURN as usize
        || !is_open(Kind::Start) || msg.hwnd != FH.get() { return false; }
    let held = |key: u16| unsafe { GetKeyState(key as i32) < 0 };
    if !chord(held(VK_CONTROL), held(VK_SHIFT), [VK_MENU, VK_LWIN, VK_RWIN].into_iter().any(held)) { return false; }
    if msg.lParam & (1 << 30) != 0 { return true; }
    let index = match enter_target() {
        Act::Fav(ai) => Some(ai),
        Act::App(i) => filtered().get(i).copied(),
        _ => None,
    };
    let Some(app) = index.and_then(|i| APPS.lock().unwrap().get(i).cloned()) else { return true };
    if let Some(admin) = Launcher::for_app(&app.path, &app.path_str) {
        admin.launch();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ctrl_shift_enter_requests_elevation() {
        for mask in 0..8 {
            assert_eq!(chord(mask & 1 != 0, mask & 2 != 0, mask & 4 != 0), mask == 3);
        }
    }

    #[test]
    fn groups_and_shell_locations_are_not_programs() {
        for s in ["", GROUP, "shell:Downloads"] {
            assert!(Launcher::for_app(&wide(s), s).is_none());
        }
        let p = r"C:\Tools\example.lnk";
        assert!(matches!(Launcher::for_app(&wide(p), p), Some(Launcher::File(_))));
    }

    #[test]
    #[ignore = "inspect the local shell's verbs without launching anything"]
    fn inspect_apps_folder() {
        unsafe {
            let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let mut supported = 0;
            let mut packages = 0;
            for (_, id) in apps_folder() {
                if !id.contains('!') { continue; }
                packages += 1;
                let text = format!(r"shell:AppsFolder\{id}");
                let can = Launcher::for_app(&wide(&text), &text).is_some();
                if can { supported += 1; }
                if id.contains("WindowsTerminal") || id.contains("WindowsCalculator") {
                    eprintln!("{id} runas={can}");
                }
            }
            eprintln!("{supported}/{packages} packaged entries offer runas");
            assert!(packages > 0);
            if init.is_ok() { windows::Win32::System::Com::CoUninitialize(); }
        }
    }
}
