//! topbar: programs, shortcuts, package ids and their icons.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

thread_local! {
    pub(super) static EXE_CACHE: RefCell<HashMap<usize, (u32, String)>> = RefCell::new(HashMap::new()); // hwnd -> (pid, exe): refresh runs twice a second
    pub(super) static EXE_ICONS: RefCell<HashMap<String, HICON>> = RefCell::new(HashMap::new()); // crisp icons of running apps, by exe
}

pub(super) unsafe fn exe_of(h: HWND) -> String {
    let mut pid = 0u32;
    GetWindowThreadProcessId(h, &mut pid);
    if let Some(e) = EXE_CACHE.with_borrow(|c| c.get(&(h as usize)).filter(|(p, e)| *p == pid && !e.is_empty()).map(|(_, e)| e.clone())) {
        return e;
    }
    let p = OpenProcess(0x1000, 0, pid); // PROCESS_QUERY_LIMITED_INFORMATION
    if p.is_null() {
        return String::new();
    }
    let (mut b, mut n) = ([0u16; 520], 520u32);
    let ok = QueryFullProcessImageNameW(p, 0, b.as_mut_ptr(), &mut n);
    CloseHandle(p);
    let exe = if ok == 0 { String::new() } else { String::from_utf16_lossy(&b[..n as usize]).to_lowercase() };
    EXE_CACHE.with_borrow_mut(|c| {
        if c.len() > 512 {
            c.clear(); // closed windows never leave on their own
        }
        c.insert(h as usize, (pid, exe.clone()));
    });
    exe
}

/// Full exe path of the process that owns the window, keeping the case the file system reports (for showing/copying to the user).
pub(super) unsafe fn exe_raw(h: HWND) -> String {
    let mut pid = 0u32;
    GetWindowThreadProcessId(h, &mut pid);
    let p = OpenProcess(0x1000, 0, pid); // PROCESS_QUERY_LIMITED_INFORMATION
    if p.is_null() {
        return String::new();
    }
    let (mut b, mut n) = ([0u16; 520], 520u32);
    let ok = QueryFullProcessImageNameW(p, 0, b.as_mut_ptr(), &mut n);
    CloseHandle(p);
    if ok == 0 { String::new() } else { String::from_utf16_lossy(&b[..n as usize]) }
}

pub(super) unsafe extern "system" fn collect(h: HWND, lp: LPARAM) -> i32 {
    let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
    let mut cloaked = 0u32; // UWP windows that are suspended / on another desktop are visible but cloaked
    DwmGetWindowAttribute(h, 14, &mut cloaked as *mut _ as *mut _, 4);
    let mut cls = [0u16; 32];
    let n = GetClassNameW(h, cls.as_mut_ptr(), 32) as usize;
    let ours = String::from_utf16_lossy(&cls[..n]) == "topbar";
    let skipped = SKIP.with_borrow(|s| s.contains(&h));
    if IsWindowVisible(h) != 0 && GetWindow(h, GW_OWNER).is_null() && cloaked == 0 && !ours && winrust_common::window_list::listed(GetWindowTextLengthW(h) > 0, ex) && app_style(ex) && !skipped {
        (*(lp as *mut Vec<HWND>)).push(h);
    }
    1
}

/// Extended styles of a window that gets a button: not a tool window unless it asks for one (WS_EX_APPWINDOW), and never a
/// tool window that cannot be activated: that is an overlay (a full-screen layer of a tray app), even with WS_EX_APPWINDOW.
/// Such apps also call ITaskbarList::DeleteTab (SKIP), but one that did it before the bar started and does not repeat it on
/// TaskbarCreated is only caught here.
pub(super) fn app_style(ex: u32) -> bool {
    let overlay = ex & WS_EX_TOOLWINDOW != 0 && ex & 0x0800_0000 != 0; // WS_EX_NOACTIVATE
    (ex & WS_EX_TOOLWINDOW == 0 || ex & WS_EX_APPWINDOW != 0) && !overlay
}

/// "%windir%\explorer.exe" -> "C:\Windows\explorer.exe" (unknown variables stay as they are).
/// A Run-box command ("cmd", "%appdata%", "control") as a real path the shell can draw an icon for: environment
/// variables expanded, a bare name looked up on PATH like Win+R does. Anything else comes back as it was.
pub(super) unsafe fn resolve_cmd(s: &str) -> String {
    use windows_sys::Win32::Storage::FileSystem::SearchPathW;
    let e = expand_env(s);
    if e.contains(['\\', '/', ':']) {
        return e;
    }
    let mut b = [0u16; 520];
    let n = SearchPathW(null(), wide(&e).as_ptr(), wide(".exe").as_ptr(), b.len() as u32, b.as_mut_ptr(), null_mut()) as usize;
    if n > 0 && n < b.len() { String::from_utf16_lossy(&b[..n]) } else { e }
}

pub(super) fn expand_env(s: &str) -> String {
    let parts: Vec<&str> = s.split('%').collect();
    let mut out = String::new();
    for (i, p) in parts.iter().enumerate() {
        match std::env::var(p) {
            // odd pieces sit between two '%': a variable name
            Ok(v) if i % 2 == 1 && i + 1 < parts.len() => out.push_str(&v),
            _ if i % 2 == 1 && i + 1 < parts.len() => out.push_str(&format!("%{p}%")),
            _ if i % 2 == 1 => out.push_str(&format!("%{p}")), // a lone '%' with nothing to close it
            _ => out.push_str(p),
        }
    }
    out
}

/// Target exe of a shortcut, as written in the link, "" if it has none (e.g. Store apps).
pub(super) unsafe fn lnk_path(lnk: &[u16]) -> String {
    read_link(lnk, None, None)
}

/// Start needs both fields. Load the shortcut once and share the result across its list passes.
pub(super) unsafe fn read_link(lnk: &[u16], has_args: Option<&mut bool>, factory: Option<&windows::Win32::System::Com::IClassFactory>) -> String {
    (|| -> Option<String> {
        let sl: IShellLinkW = match factory {
            Some(f) => f.CreateInstance(None),
            None => CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER),
        }.ok()?;
        sl.cast::<IPersistFile>().ok()?.Load(PCWSTR(lnk.as_ptr()), STGM(0)).ok()?;
        if let Some(args) = has_args {
            let mut buf = [0u16; 2048];
            *args = sl.GetArguments(&mut buf).is_ok() && buf[0] != 0;
        }
        let mut b = [0u16; 520];
        sl.GetPath(&mut b, null_mut(), 0).ok()?;
        let path = String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0)?]);
        if !path.is_empty() {
            return Some(path);
        }
        // shell links without a file target (the File Explorer pin) usually take their icon from the app's exe:
        // "%windir%\explorer.exe,0" -> match the app's windows by that exe
        let mut idx = 0;
        sl.GetIconLocation(&mut b, &mut idx).ok()?;
        let icon = String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0)?]);
        let icon = expand_env(&icon);
        icon.ends_with(".exe").then_some(icon)
    })()
    .unwrap_or_default()
}

/// Target exe of a shortcut (lower-case), "" if it has none (e.g. Store apps).
pub(super) unsafe fn lnk_target(lnk: &[u16]) -> String {
    lnk_path(lnk).to_lowercase()
}

/// Like `lnk_icon`, but takes an explicit pixel size (safe from background threads) and only resolves `lnk_target`
/// via COM if `item_icon` returns null.
pub(super) unsafe fn lnk_icon_at(lnk: &[u16], px: i32) -> HICON {
    let ic = item_icon(&resolve_cmd(&wstr_of(lnk)), px);
    if !ic.is_null() {
        return ic;
    }
    let target = lnk_target(lnk);
    let mut icon: HICON = null_mut();
    if !target.is_empty() {
        ExtractIconExW(wide(&target).as_ptr(), 0, null_mut(), &mut icon, 1);
    }
    if icon.is_null() {
        let mut sfi: SHFILEINFOW = zeroed();
        SHGetFileInfoW(lnk.as_ptr(), 0, &mut sfi, size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_SMALLICON);
        icon = sfi.hIcon;
    }
    icon
}

/// The target's own icon: SHGetFileInfo on the .lnk adds the shortcut arrow, so that is only the fallback.
pub(super) unsafe fn lnk_icon(lnk: &[u16], target: &str) -> HICON {
    let ic = msix_exe_icon(target);
    if !ic.is_null() {
        return ic;
    }
    let ic = item_icon(&resolve_cmd(&wstr_of(lnk)), icon_px());
    if !ic.is_null() {
        return ic;
    }
    let mut icon: HICON = null_mut();
    if !target.is_empty() {
        ExtractIconExW(wide(target).as_ptr(), 0, null_mut(), &mut icon, 1);
    }
    if icon.is_null() {
        let mut sfi: SHFILEINFOW = zeroed();
        SHGetFileInfoW(lnk.as_ptr(), 0, &mut sfi, size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_SMALLICON);
        icon = sfi.hIcon;
    }
    icon
}

/// Icon of a Store (MSIX) app's exe, from its app id: the exe itself (WhatsApp.Root.exe) may embed none and the shell then
/// gives a blank one. Null if `exe` is not inside a package folder or no app id matches.
pub(super) unsafe fn msix_exe_icon(exe: &str) -> HICON {
    let Some((family, _)) = msix_family(exe) else { return null_mut() };
    let prefix = format!("{family}!");
    let Some(id) = fly::apps_folder().into_iter().map(|a| a.1).find(|id| id.to_lowercase().starts_with(&prefix)) else { return null_mut() };
    item_icon(&format!(r"shell:AppsFolder\{id}"), icon_px())
}

/// Size app icons are drawn at. Icons are loaded at exactly this size:
/// a 32 px icon stretched by DrawIconEx comes out jagged.
pub(super) fn icon_px() -> i32 {
    if mac_dock() {
        return mac::icon_load_px();
    }
    // Auto follows the bar size the way Explorer's does: 16 / 24 / 32 px (#490). The general "Icons" percentage
    // scales the bar's other symbols, not these.
    sc(app_icon::logical(i18n::style::bar_size(), i18n::style::icon_size(), opt(Opt::AppIconPx)))
}

/// The largest icon a labeled button ("never combine") draws: 20 px unless the user chose an app icon size.
pub(super) fn labeled_icon_cap() -> i32 {
    if opt(Opt::AppIconPx) == 0 { sc(20) } else { icon_px() }
}

/// Icon of a file, shortcut (its target's icon, no arrow) or shell item ("shell:AppsFolder\<app id>") rendered by the
/// shell at exactly `px` pixels, the way Explorer gets its icons. Null if the shell has none.
pub(super) unsafe fn item_icon(path: &str, px: i32) -> HICON {
    use windows::Win32::{
        Foundation::SIZE,
        UI::Shell::{IShellItem, IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY},
    };
    let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide(path).as_ptr()), None) else { return null_mut() };
    let Ok(f) = item.cast::<IShellItemImageFactory>() else { return null_mut() };
    let Ok(bmp) = f.GetImage(SIZE { cx: px, cy: px }, SIIGBF_ICONONLY) else { return null_mut() };
    let color = bmp.0 as HBITMAP;
    let mask = CreateBitmap(px, px, 1, 1, null()); // ignored: the 32-bit colour bitmap carries the alpha
    let ii = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
    let ic = CreateIconIndirect(&ii);
    DeleteObject(mask);
    DeleteObject(color);
    ic
}

/// Recreate cached app icons after the size changes so they remain crisp.
pub(super) unsafe fn reload_icons() {
    mac::forget_icons();
    PINS.with_borrow_mut(|pins| {
        for pin in pins.iter_mut() {
            let icon = lnk_icon(&pin.lnk, &pin.target);
            if !pin.icon.is_null() { DestroyIcon(pin.icon); }
            pin.icon = icon;
        }
    });
    EXE_ICONS.with_borrow_mut(|icons| {
        for icon in icons.values() {
            if !icon.is_null() { DestroyIcon(*icon); }
        }
        icons.clear();
    });
    fly::clear_icons();
    refresh_buttons();
}

/// Icon of a running window for its bar button: its exe's icon at the exact size (cached), else what the window reports.
/// Every process of the app these windows belong to, the windows' own first. "End process" ended only the process
/// that owns the window, and much of an app is often elsewhere: a Store app's window belongs to ApplicationFrameHost
/// (ending that left the app running and took the frames of every other Store app), a browser or an Electron app
/// keeps helpers and a tray process going, and some start again from a helper that was left.
/// So: the app behind a Store frame instead of the frame host; everything those processes started; and every other
/// process of the same program file in this session. Programs that belong to Windows (File Explorer is the shell's
/// own process) get no such sweep: only the window's process and what it started.
///
/// Returns how many of them own the windows, and the list.
unsafe fn app_processes(wins: &[HWND]) -> (usize, Vec<u32>) {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn ProcessIdToSessionId(pid: u32, session: *mut u32) -> i32;
    }
    use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetProcessTimes};
    // when a process began (0: not to be asked)
    let born = |pid: u32| -> u64 {
        let p = OpenProcess(0x1000, 0, pid);
        if p.is_null() {
            return 0;
        }
        let mut t: [FILETIME; 4] = zeroed();
        let ok = GetProcessTimes(p, &mut t[0], &mut t[1], &mut t[2], &mut t[3]);
        CloseHandle(p);
        if ok == 0 { 0 } else { (t[0].dwHighDateTime as u64) << 32 | t[0].dwLowDateTime as u64 }
    };
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    let image = |pid: u32| -> String {
        let p = OpenProcess(0x1000, 0, pid); // PROCESS_QUERY_LIMITED_INFORMATION
        if p.is_null() {
            return String::new();
        }
        let (mut b, mut n) = ([0u16; 520], 520u32);
        let ok = QueryFullProcessImageNameW(p, 0, b.as_mut_ptr(), &mut n);
        CloseHandle(p);
        if ok == 0 { String::new() } else { String::from_utf16_lossy(&b[..n as usize]).to_lowercase() }
    };
    let mut roots: Vec<u32> = vec![];
    for &w in wins {
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, &mut pid);
        if image(pid).ends_with(r"\applicationframehost.exe") {
            // the app is the process of the CoreWindow inside the frame
            let core = FindWindowExW(w, null_mut(), wide("Windows.UI.Core.CoreWindow").as_ptr(), null());
            let mut app = 0u32;
            if !core.is_null() {
                GetWindowThreadProcessId(core, &mut app);
            }
            if app == 0 || app == pid {
                continue; // an empty frame: nothing of the app to end, and the host is not ours to end
            }
            pid = app;
        }
        if pid != 0 && pid != GetCurrentProcessId() && !roots.contains(&pid) {
            roots.push(pid);
        }
    }
    // every process: (id, parent id)
    let mut all: Vec<(u32, u32)> = vec![];
    let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    let mut e: PROCESSENTRY32W = zeroed();
    e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
    let mut ok = Process32FirstW(snap, &mut e) != 0;
    while ok {
        all.push((e.th32ProcessID, e.th32ParentProcessID));
        ok = Process32NextW(snap, &mut e) != 0;
    }
    CloseHandle(snap);
    let mut out = roots.clone();
    // the same program file, in this session. Not for a program that runs other people's programs (a script host, a
    // console): its other processes are other apps.
    const HOSTS: [&str; 16] = ["python.exe", "pythonw.exe", "java.exe", "javaw.exe", "node.exe", "electron.exe", "dotnet.exe", "powershell.exe", "pwsh.exe", "cmd.exe", "conhost.exe", "wscript.exe", "cscript.exe", "mshta.exe", "rundll32.exe", "msiexec.exe"];
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase() + r"\";
    let files: Vec<String> = roots.iter().map(|&p| image(p)).filter(|f| !f.is_empty() && !f.starts_with(&windir) && !HOSTS.iter().any(|h| f.ends_with(&format!(r"\{h}")))).collect();
    let (mut mine, mut theirs) = (0u32, 0u32);
    ProcessIdToSessionId(GetCurrentProcessId(), &mut mine);
    if !files.is_empty() {
        for &(pid, _) in &all {
            if pid > 4 && pid != GetCurrentProcessId() && !out.contains(&pid) && ProcessIdToSessionId(pid, &mut theirs) != 0 && theirs == mine && files.contains(&image(pid)) {
                out.push(pid);
            }
        }
    }
    // what they started, and what those started. A parent id may be the number of a process long gone that one of
    // ours now has: a child is one that began after its parent. Never this bar.
    let mut i = 0;
    while i < out.len() {
        let parent = out[i];
        let since = born(parent);
        for &(pid, pp) in &all {
            if pp == parent && pid > 4 && pid != GetCurrentProcessId() && !out.contains(&pid) && since != 0 && born(pid) >= since {
                out.push(pid);
            }
        }
        i += 1;
    }
    (roots.len(), out)
}

/// "End process": ends every process of the app (see app_processes). `dry`: only says which, in the trace.
pub(super) unsafe fn end_app(wins: &[HWND], dry: bool) {
    let (own, pids) = app_processes(wins);
    liquid::note(&format!("end app: {own} own the windows, all: {pids:?}"));
    if dry {
        return;
    }
    for (i, pid) in pids.into_iter().enumerate() {
        let p = OpenProcess(1, 0, pid); // PROCESS_TERMINATE; works on elevated apps when the bar itself runs elevated
        // Windows asks for rights only for the processes that own the windows (one prompt an app, as before). The
        // rest of the app is ended where that is allowed: a helper that is gone already, or one this bar may not
        // end, is passed over without a prompt each.
        if (p.is_null() || TerminateProcess(p, 1) == 0) && i < own {
            ShellExecuteW(null_mut(), wide("runas").as_ptr(), wide("taskkill.exe").as_ptr(), wide(&format!("/F /T /PID {pid}")).as_ptr(), null(), SW_HIDE);
        }
        if !p.is_null() {
            CloseHandle(p);
        }
    }
}

/// Whether a window's AppUserModelID names an app of its own rather than the program that runs it: an installed web
/// app (a Chrome PWA runs in chrome.exe) or a profile of one app. Its button then shows that app's icon, not the exe's
/// (#684). Pure, tested.
pub(super) fn own_app_id(win_aumid: &str, proc_aumid: &str) -> bool {
    !win_aumid.is_empty() && !win_aumid.eq_ignore_ascii_case(proc_aumid)
}

/// Apps run by a generic host (Store apps in ApplicationFrameHost, Java games in javaw, scripts in python...) would all
/// get the host's icon: those keep the window's own icon.
pub(super) unsafe fn win_icon(w: HWND, aumid: &str) -> HICON {
    // A window that names its own icon (PKEY_AppUserModel_RelaunchIconResource, as Explorer's taskbar honours) keeps it:
    // two profiles of one app (Claude Desktop, browser profiles) then look apart, without a pin for each
    let res = win_relaunch_icon(w);
    if !res.is_empty() {
        let ic = EXE_ICONS.with_borrow_mut(|m| *m.entry(format!("relaunch:{res}")).or_insert_with(|| relaunch_icon(&res, icon_px())));
        if !ic.is_null() {
            return ic;
        }
    }
    let exe = exe_of(w);
    let own = |w| {
        let i = icon_of(w);
        if i.is_null() { LoadIconW(null_mut(), IDI_APPLICATION) } else { i } // never a blank button (#91)
    };
    if exe.is_empty() || is_host(&exe) {
        // a Store app lives in ApplicationFrameHost: the shell draws the icon of the app id of the frame's CoreWindow
        if exe.ends_with("applicationframehost.exe") {
            let ic = store_icon(w);
            if !ic.is_null() {
                return ic;
            }
        }
        return own(w);
    }
    // A window that names an app of its own (an installed web app runs in its browser's exe, #684) is drawn by that
    // app's Start menu entry, as Explorer's taskbar does: the window's own icon is often just the browser's.
    if !aumid.is_empty() {
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, &mut pid);
        if own_app_id(aumid, &proc_aumid(pid)) {
            // no Start menu entry: the exe's icon as before (the window's own is small and, for a web app, the browser's)
            let ic = app_aumid_icon(aumid);
            if !ic.is_null() {
                return ic;
            }
        }
    }
    // A packaged app whose exe carries no icon of its own (WinUI apps: WhatsApp) would get the shell's blank
    // "application" picture: its logo is in the package, the shell draws it for the app id.
    if exe.contains(r"\windowsapps\") && windows_sys::Win32::UI::Shell::ExtractIconExW(wide(&exe).as_ptr(), -1, null_mut(), null_mut(), 0) == 0 {
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, &mut pid);
        let ic = app_id_icon(pid);
        if !ic.is_null() {
            return ic;
        }
    }
    let ic = EXE_ICONS.with_borrow_mut(|m| *m.entry(exe.clone()).or_insert_with(|| {
        let ic = msix_exe_icon(&exe);
        if ic.is_null() { item_icon(&exe, icon_px()) } else { ic }
    }));
    if ic.is_null() { own(w) } else { ic }
}

/// Icon of the Store app behind an ApplicationFrameHost window (cached by app id), null if it cannot be found.
pub(super) unsafe fn store_icon(frame: HWND) -> HICON {
    let core = FindWindowExW(frame, null_mut(), wide("Windows.UI.Core.CoreWindow").as_ptr(), null());
    if core.is_null() {
        return null_mut();
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(core, &mut pid);
    app_id_icon(pid)
}

/// Icon of the packaged app that process `pid` runs (cached by app id), null if it is not one.
unsafe fn app_id_icon(pid: u32) -> HICON {
    let app = proc_aumid(pid);
    if app.is_empty() {
        return null_mut();
    }
    let id = format!(r"shell:AppsFolder\{app}");
    EXE_ICONS.with_borrow_mut(|m| *m.entry(id.clone()).or_insert_with(|| item_icon(&id, icon_px())))
}

/// Icon of the app a window's AppUserModelID names, from its Start menu entry, cached by id: null if the shell has none.
unsafe fn app_aumid_icon(aumid: &str) -> HICON {
    let id = format!(r"shell:AppsFolder\{aumid}");
    EXE_ICONS.with_borrow_mut(|m| *m.entry(format!("aumid:{aumid}")).or_insert_with(|| item_icon(&id, icon_px())))
}

/// The app id of a store app's process ("5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App"), "" for any other program.
pub(super) unsafe fn proc_aumid(pid: u32) -> String {
    use windows_sys::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
    let p = OpenProcess(windows_sys::Win32::System::Threading::PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if p.is_null() {
        return String::new();
    }
    let mut buf = [0u16; 256];
    let mut len = buf.len() as u32;
    let ok = GetApplicationUserModelId(p, &mut len, buf.as_mut_ptr()) == 0;
    CloseHandle(p);
    if ok { wstr_of(&buf) } else { String::new() }
}

/// "c:\program files\windowsapps\claude_5.1.0.0_x64__pzs8\app\claude.exe" -> ("claude_pzs8", "app\claude.exe"):
/// the package family (name + publisher id, the same across versions) and the path inside the package folder.
pub(super) fn msix_family(target: &str) -> Option<(String, String)> {
    let l = target.to_lowercase();
    let (_, tail) = l.split_once(r"\windowsapps\")?;
    let (folder, rest) = tail.split_once('\\')?;
    let parts: Vec<&str> = folder.split('_').collect(); // name_version_arch_resourceid_publisherid
    (parts.len() == 5).then(|| (format!("{}_{}", parts[0], parts[4]), rest.to_string()))
}

/// A pin of a Store (MSIX) app points into its versioned package folder, which is gone after every app update
/// ("Windows cannot find ...\Claude_5.11492.5.0_x64__...\claude.exe"). Re-points the .lnk to the installed version.
/// Returns the new target (lower-case), None if the target exists or is not in a package.
pub(super) unsafe fn fix_msix_pin(lnk: &[u16], target: &str) -> Option<String> {
    use windows_sys::Win32::Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily};
    if target.is_empty() || std::path::Path::new(target).exists() {
        return None;
    }
    let (family, rest) = msix_family(target)?;
    let fam = wide(&family);
    let (mut count, mut len) = (0u32, 0u32);
    GetPackagesByPackageFamily(fam.as_ptr(), &mut count, null_mut(), &mut len, null_mut()); // sizes only
    if count == 0 {
        return None; // the app was uninstalled
    }
    let (mut names, mut buf) = (vec![null_mut::<u16>(); count as usize], vec![0u16; len as usize]);
    if GetPackagesByPackageFamily(fam.as_ptr(), &mut count, names.as_mut_ptr(), &mut len, buf.as_mut_ptr()) != 0 {
        return None;
    }
    let mut path = [0u16; 520];
    let mut plen = path.len() as u32;
    if GetPackagePathByFullName(names[0], &mut plen, path.as_mut_ptr()) != 0 {
        return None;
    }
    let new = std::path::Path::new(&wstr_of(&path)).join(&rest);
    if !new.exists() {
        return None;
    }
    let new = new.to_string_lossy().to_lowercase();
    let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
    let pf = sl.cast::<IPersistFile>().ok()?;
    pf.Load(PCWSTR(lnk.as_ptr()), STGM(0)).ok()?;
    sl.SetPath(PCWSTR(wide(&new).as_ptr())).ok()?;
    pf.Save(PCWSTR(lnk.as_ptr()), true).ok()?;
    Some(new)
}

pub(super) fn pin_order_file() -> PathBuf {
    appdata_file("topbar-pin-order.txt")
}

/// The pins' current order, as the .lnk file names, one per line.
pub(super) unsafe fn save_pin_order() {
    let text: String = PINS.with_borrow(|p| p.iter().map(|x| format!("{}
", std::path::Path::new(&wstr_of(&x.lnk)).file_name().unwrap_or_default().to_string_lossy())).collect());
    let _ = std::fs::write(pin_order_file(), text);
}

/// What makes two pins the same app: the target exe and its arguments, or the app id of a Store app (no file target).
/// ("", "") when neither is known.
pub(super) unsafe fn pin_key(lnk: &[u16]) -> (String, String) {
    let target = lnk_target(lnk);
    if !target.is_empty() {
        return (target, lnk_args(lnk).to_lowercase());
    }
    let id = lnk_aumid(lnk).to_lowercase();
    (if id.is_empty() { id } else { format!("aumid:{id}") }, String::new())
}

/// The AppUserModelID a shortcut carries (Store and web app pins), "" if none.
pub(super) unsafe fn lnk_aumid(lnk: &[u16]) -> String {
    use windows::{core::GUID, Win32::{Foundation::PROPERTYKEY, System::Com::{CoTaskMemFree, StructuredStorage::PropVariantToStringAlloc}, UI::Shell::PropertiesSystem::IPropertyStore}};
    (|| -> Option<String> {
        let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        sl.cast::<IPersistFile>().ok()?.Load(PCWSTR(lnk.as_ptr()), STGM(0)).ok()?;
        let ps: IPropertyStore = sl.cast().ok()?;
        let key = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 }; // PKEY_AppUserModel_ID
        let v = ps.GetValue(&key).ok()?;
        let p = PropVariantToStringAlloc(&v).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    })()
    .unwrap_or_default()
}

/// The icon resource ("file,index") a window names in PKEY_AppUserModel_RelaunchIconResource, "" if none.
pub(super) unsafe fn win_relaunch_icon(h: HWND) -> String {
    use windows::{core::GUID, Win32::{Foundation::{HWND as WHWND, PROPERTYKEY}, System::Com::{CoTaskMemFree, StructuredStorage::PropVariantToStringAlloc}, UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow}}};
    (|| -> Option<String> {
        let ps: IPropertyStore = SHGetPropertyStoreForWindow(WHWND(h)).ok()?;
        let key = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 3 }; // RelaunchIconResource
        let p = PropVariantToStringAlloc(&ps.GetValue(&key).ok()?).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    })()
    .unwrap_or_default()
}

/// "C:\x\app.ico,0" or "app.exe,-101" rendered at `px` pixels; null if it cannot be loaded.
pub(super) unsafe fn relaunch_icon(res: &str, px: i32) -> HICON {
    use windows_sys::Win32::UI::Shell::SHDefExtractIconW;
    let (file, idx) = match res.rsplit_once(',') {
        Some((f, i)) if i.trim().parse::<i32>().is_ok() => (f, i.trim().parse::<i32>().unwrap_or(0)),
        _ => (res, 0),
    };
    let file = expand_env(file.trim().trim_matches('"'));
    if file.is_empty() {
        return null_mut();
    }
    let mut big: HICON = null_mut();
    let hr = SHDefExtractIconW(wide(&file).as_ptr(), idx, 0, &mut big, null_mut(), px as u32 & 0xFFFF);
    if hr != 0 { null_mut() } else { big }
}

/// The AppUserModelID a window carries (Store apps, installed web apps), "" if none.
pub(super) unsafe fn win_aumid(h: HWND) -> String {
    use windows::{core::GUID, Win32::{Foundation::{HWND as WHWND, PROPERTYKEY}, System::Com::{CoTaskMemFree, StructuredStorage::PropVariantToStringAlloc}, UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow}}};
    (|| -> Option<String> {
        let ps: IPropertyStore = SHGetPropertyStoreForWindow(WHWND(h)).ok()?;
        let key = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 }; // PKEY_AppUserModel_ID
        let p = PropVariantToStringAlloc(&ps.GetValue(&key).ok()?).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    })()
    .unwrap_or_default()
    .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A web app installed from a browser runs in the browser's exe but names the app: its button must not take the
    /// browser's icon (#684).
    #[test]
    fn an_installed_web_app_is_an_app_of_its_own() {
        assert!(own_app_id("chrome._crx_abcdef", "chrome"));
        assert!(own_app_id("brave.profile2", "brave"), "a second profile of one browser");
        assert!(own_app_id("chrome._crx_abcdef", ""), "a process with no app id still runs an app");
    }

    /// A Store app's window id is its process's: nothing of its own to resolve.
    #[test]
    fn a_window_named_like_its_process_is_the_process() {
        assert!(!own_app_id("microsoft.windowscalculator_8wekyb3d8bbwe!app", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"));
        assert!(!own_app_id("", "chrome"), "a window with no id has nothing to tell");
    }
}
