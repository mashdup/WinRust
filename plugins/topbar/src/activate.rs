//! topbar: bringing a window to the front, opening and closing apps.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

thread_local! {
    // windows topbar itself minimized while maximized: they must come back maximized even if the placement flags lost it (#268)
    pub(super) static WAS_MAX: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
}

/// Something dragged from another window and held over an app button brings that app forward (#265).
// shortcut: polled by the 1 s tick, so 1-2 s; an OLE drop target if that feels slow
pub(super) unsafe fn drag_hover(hwnd: HWND) {
    let mut p = POINT { x: 0, y: 0 };
    GetCursorPos(&mut p);
    // our own presses are in BUTTON_DRAG: not a drag from outside
    let held = GetAsyncKeyState(VK_LBUTTON as i32) < 0 && BUTTON_DRAG.with_borrow(|d| d.is_none()) && WindowFromPoint(p) == hwnd;
    let mut h = NONE;
    if held {
        ScreenToClient(hwnd, &mut p);
        h = hit(hwnd, p.x, p.y);
    }
    if DRAG_OVER.replace(h) != h || button_key(h).is_none() { return; }
    let w = BTNS.with_borrow(|b| b.get(h as usize).and_then(|b| b.wins.first().copied()));
    if let Some(w) = w.filter(|&w| GetForegroundWindow() != w) { bring(w); }
}

/// SetForegroundWindow that also works when the request comes from a keyboard hook (we have not "received input" then).
pub(super) unsafe fn force_fg(hw: HWND) {
    winrust_common::fg::force(hw);
}

/// Restores a minimized window without injecting a keystroke into whatever was in front: see `fg::force_restore`.
pub(super) unsafe fn force_fg_restore(hw: HWND) {
    winrust_common::fg::force_restore(hw);
}

/// Records that `w` is being minimized from a maximized state, so `bring` returns it maximized.
pub(super) unsafe fn note_minimize(w: HWND) {
    WAS_MAX.with_borrow_mut(|v| {
        v.retain(|&x| x != w && IsWindow(x) != 0);
        if IsZoomed(w) != 0 {
            v.push(w);
        }
    });
}

/// Switches to a window (Alt+Tab, its button, a preview, a menu). A maximized one comes back maximized in a single step; any
/// other minimized one goes through SwitchToThisWindow, the call Windows' own Alt+Tab makes: it activates and restores in one
/// step. Restoring first and activating after made a fullscreen game get the foreground, lose it to the previous window and
/// get it again; it then gave up on fullscreen (stayed black).
pub(crate) unsafe fn bring(w: HWND) {
    // WPF_RESTORETOMAXIMIZED: the window was maximized before it was minimized, so it must come back maximized.
    const RESTORE_TO_MAX: u32 = 0x0002;
    let mut wp: WINDOWPLACEMENT = zeroed();
    wp.length = size_of::<WINDOWPLACEMENT>() as u32;
    let placed = GetWindowPlacement(w, &mut wp) != 0;
    let was_iconic = IsIconic(w) != 0;
    let remembered = WAS_MAX.with_borrow_mut(|v| v.iter().position(|&x| x == w).map(|i| { v.swap_remove(i); }));
    let was_max = was_iconic && (remembered.is_some() || (placed && wp.flags & RESTORE_TO_MAX != 0));
    if was_max && placed {
        // show it maximized straight away: SwitchToThisWindow first restores it, and maximizing after visibly flickers
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(MonitorFromRect(&wp.rcNormalPosition, MONITOR_DEFAULTTONEAREST), &mut mi) != 0 {
            clamp_rect(&mut wp.rcNormalPosition, workspace(mi.rcWork, mi.rcMonitor));
        }
        wp.showCmd = 3; // SW_SHOWMAXIMIZED
        if SetWindowPlacement(w, &wp) == 0 {
            SwitchToThisWindow(w, 1);
        }
        if GetForegroundWindow() != w {
            force_fg(w);
        }
    } else if was_iconic {
        // `force_restore` confirms the restore before anything else asks for the foreground: `SwitchToThisWindow` returns
        // before the window is actually in front, and following it at once with a foreground call is what left Edge hung
        // (the call itself used to inject an Alt keystroke into whichever window was in front then).
        force_fg_restore(w);
    } else if GetForegroundWindow() != w {
        force_fg(w); // the click that called us owns the foreground, so showing it may not have taken it
    }
}

/// Releases a Win key with an unassigned key tap before it (so no Start opens): one SendInput call, so no real key lands in
/// between. false = Windows took nothing or only a part.
pub(super) unsafe fn win_release(vk: u16) -> bool {
    let key = |vk: u16, flags: u32| {
        let mut i: INPUT = zeroed();
        i.r#type = INPUT_KEYBOARD;
        i.Anonymous.ki.wVk = vk;
        i.Anonymous.ki.dwFlags = flags;
        i
    };
    let v = [key(0xE8, 0), key(0xE8, KEYEVENTF_KEYUP), key(vk, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY)];
    SendInput(v.len() as u32, v.as_ptr(), size_of::<INPUT>() as i32) == v.len() as u32
}

/// WM_CLOSE. A window of an elevated app ignores it from our normal-rights process (UIPI), so then
/// ask for admin once (UAC) and let an elevated taskkill send the close request.
pub(super) unsafe fn close_window(w: HWND) {
    if PostMessageW(w, WM_CLOSE, 0, 0) == 0 {
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, &mut pid);
        ShellExecuteW(null_mut(), wide("runas").as_ptr(), wide("taskkill.exe").as_ptr(), wide(&format!("/PID {pid}")).as_ptr(), null(), SW_HIDE);
    }
}

/// App id of the Store app a .lnk of a pin points into (its package folder), None for anything else.
pub(super) unsafe fn msix_app_id(lnk: &str) -> Option<String> {
    let (family, _) = msix_family(&lnk_target(&wide(lnk)))?;
    let prefix = format!("{family}!").to_lowercase();
    fly::apps_folder().into_iter().map(|a| a.1).find(|id| id.to_lowercase().starts_with(&prefix))
}

/// Starts a Store app by its app id. false = it did not start (the caller falls back to explorer).
pub(super) unsafe fn activate_app(aumid: &str) -> bool {
    use windows::Win32::UI::Shell::{ACTIVATEOPTIONS, ApplicationActivationManager, IApplicationActivationManager};
    CoCreateInstance::<_, IApplicationActivationManager>(&ApplicationActivationManager, None, CLSCTX_ALL)
        .and_then(|m| m.ActivateApplication(PCWSTR(wide(aumid).as_ptr()), PCWSTR::null(), ACTIVATEOPTIONS(0)))
        .is_ok()
}

/// Opens a file, shortcut, URI or program with the desktop user's normal token: the bar itself may run elevated (see the
/// launcher), and everything started from it must not inherit that.
pub(super) unsafe fn open(path: &[u16]) {
    let n = path.iter().position(|&c| c == 0).unwrap_or(path.len());
    let p = String::from_utf16_lossy(&path[..n]);
    // the bar never takes the foreground (WS_EX_NOACTIVATE), so what it starts (via explorer / runas) may not come to the
    // front either; it did get the click, which lets it hand that right on (#207)
    AllowSetForegroundWindow(u32::MAX); // ASFW_ANY
    if winrust_common::open_this_pc(&p) {
        return;
    }
    if p.to_lowercase().ends_with(".lnk") || p.to_lowercase().ends_with(".appref-ms") {
        bump(&p);
    }
    if p.to_lowercase().starts_with("ms-settings:") {
        return winrust_common::settings::open(&p); // needs Explorer as shell: it is started for the time Settings is open
    }
    if let Some(exe) = file_manager::replacement() && let Some(target) = file_manager::target(&p, &exe) {
        target.launch(&exe, false);
        return;
    }
    // Store (MSIX) apps: by app id through the activation manager. A path into the protected package folder ("no app
    // associated") and shell:AppsFolder via explorer ("class not registered" when Explorer is not the shell) both fail.
    let aumid = if p.to_lowercase().starts_with(r"shell:appsfolder\") { Some(p[r"shell:appsfolder\".len()..].to_string()) } else { msix_app_id(&p) };
    if aumid.is_some_and(|id| activate_app(&id)) {
        return;
    }
    // A program is a path to Explorer, and Explorer is not the shell on a WinRust machine: `explorer.exe wt.exe` only
    // opens a folder window, so the Win+X "Terminal" item showed the file manager and a task manager never started.
    if winrust_common::launch::is_program(&p) {
        winrust_common::launch::program(&p);
        return;
    }
    // Everything else through explorer.exe: it hands paths, shortcuts, shell addresses and URIs to the shell with the
    // desktop user's normal token. ShellExecuteW from here would inherit this bar's admin rights, and an elevated app
    // cannot receive files dragged in from normal windows (UIPI), and PrtSc / Win+Shift+S (ms-screenclip:) do not work
    // when started elevated. With an argument and no explorer shell running, explorer.exe hands the target to its COM
    // host and does not become a shell or raise a taskbar.
    if Command::new("explorer.exe").arg(&p).spawn().is_err() {
        ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(&p).as_ptr(), null(), null(), SW_SHOWNORMAL);
    }
}
