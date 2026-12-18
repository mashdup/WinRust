//! rust-explorer: "Open with…" (#667, #729). Windows' own picker needs Explorer as the shell (without it `openas` fails or leaves a
//! 0x0 dummy window), so then we list the file type's handlers ourselves, like Explorer's "Open with" list, and run the chosen one.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use windows::{
    Win32::{
        Foundation::HWND as WHWND,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IDataObject},
        UI::Shell::{ASSOC_FILTER, ASSOC_FILTER_NONE, ASSOC_FILTER_RECOMMENDED, BHID_DataObject, Common::COMDLG_FILTERSPEC, FileOpenDialog, IAssocHandler, IFileOpenDialog, IShellItem, SHAssocEnumHandlers, SHCreateItemFromParsingName, SIGDN_FILESYSPATH},
    },
    core::{HSTRING, PCWSTR, PWSTR},
};
use windows_sys::Win32::Graphics::Gdi::{BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, HBITMAP, SelectObject};

const MENU_OTHER: i32 = 0x7000; // "Choose another app…"; the handlers are 1, 2, 3…

/// What the list shows: the indexes of `found` ((name, exe) of each handler) in the order of the menu. Handlers without a name are
/// left out; the same name, or the same program under two names, comes once. By name, not by how Windows happened to list them.
pub(super) fn menu_order(found: &[(String, String)]) -> Vec<usize> {
    let mut shown: Vec<usize> = vec![];
    for (i, (name, exe)) in found.iter().enumerate() {
        let name = name.trim();
        let twin = |j: &usize| {
            let (n, e) = &found[*j];
            n.trim().eq_ignore_ascii_case(name) || (!exe.is_empty() && e.eq_ignore_ascii_case(exe))
        };
        if !name.is_empty() && !shown.iter().any(twin) { shown.push(i); }
    }
    shown.sort_by_cached_key(|&i| found[i].0.trim().to_lowercase());
    shown
}

/// The arguments for a program that was picked by hand: the file, quoted (a path may hold spaces; it cannot hold `"`).
pub(super) fn file_arg(file: &str) -> String { format!("\"{file}\"") }

/// The file an icon location points to ("path,index" is already split by the shell). Packaged apps give "@{…ms-resource:…}": no icon file.
pub(super) fn icon_file(loc: &str) -> Option<&str> {
    let loc = loc.trim().trim_matches('"');
    (!loc.is_empty() && !loc.starts_with('@')).then_some(loc)
}

/// A 32-bit icon drawn onto an empty bitmap keeps its alpha; an old icon (no alpha channel) comes out with alpha 0 everywhere and
/// would be invisible, so then every pixel that has a colour becomes opaque.
pub(super) fn fix_alpha(px: &mut [u32]) {
    if px.iter().any(|p| p >> 24 != 0) { return; }
    for p in px.iter_mut().filter(|p| **p != 0) { *p |= 0xFF00_0000; }
}

/// The icon at `loc` (path and index) as a small 32-bit bitmap for a menu item; null when there is none. The caller deletes it.
pub(super) unsafe fn icon_bitmap(file: &str, index: i32) -> HBITMAP {
    use windows_sys::Win32::{Graphics::Gdi::GetDC, UI::{Shell::ExtractIconExW, WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx, GetSystemMetrics, SM_CXSMICON}}};
    let (mut large, mut small) = (ptr::null_mut(), ptr::null_mut());
    if ExtractIconExW(w(file).as_ptr(), index, &mut large, &mut small, 1) == 0 { return ptr::null_mut(); }
    let icon = if small.is_null() { large } else { small };
    let size = GetSystemMetrics(SM_CXSMICON).max(16);
    let mut bi: BITMAPINFO = std::mem::zeroed();
    bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: size, biHeight: -size, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed() };
    let (mut bits, screen) = (ptr::null_mut(), GetDC(ptr::null_mut()));
    let bitmap = CreateDIBSection(screen, &bi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
    let dc = CreateCompatibleDC(screen);
    windows_sys::Win32::Graphics::Gdi::ReleaseDC(ptr::null_mut(), screen);
    if !bitmap.is_null() && !bits.is_null() {
        let old = SelectObject(dc, bitmap as _);
        DrawIconEx(dc, 0, 0, icon, size, size, 0, ptr::null_mut(), DI_NORMAL);
        SelectObject(dc, old);
        fix_alpha(std::slice::from_raw_parts_mut(bits as *mut u32, (size * size) as usize));
    }
    DeleteDC(dc);
    if !large.is_null() { DestroyIcon(large); }
    if !small.is_null() { DestroyIcon(small); }
    bitmap
}

/// A string the shell allocated, as ours.
pub(super) unsafe fn take(p: PWSTR) -> String {
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as _));
    s
}

/// One program that can open the file: a handler Windows knows (Store apps too, run through `IAssocHandler`), or, with `program`, a
/// desktop program from the Start menu (`exe` is its path; it gets the file as its argument).
#[derive(Clone)]
pub(super) struct App { pub name: String, pub exe: String, pub icon: Option<(String, i32)>, pub program: bool }

/// `items` in the order of the menu, see `menu_order`; `key` gives the name and the exe of one.
pub(super) fn ordered<T>(items: Vec<T>, key: impl Fn(&T) -> (&str, &str)) -> Vec<T> {
    let keys: Vec<(String, String)> = items.iter().map(|i| { let (n, e) = key(i); (n.to_string(), e.to_string()) }).collect();
    let mut items: Vec<Option<T>> = items.into_iter().map(Some).collect();
    menu_order(&keys).into_iter().filter_map(|i| items[i].take()).collect()
}

/// The handlers Windows has for the file's type (RECOMMENDED: the ones Explorer's own list shows; NONE: every app that can open it).
pub(super) unsafe fn enum_handlers(file: &Path, filter: ASSOC_FILTER) -> Vec<(App, IAssocHandler)> {
    let Some(ext) = file.extension() else { return vec![] };
    let Ok(list) = SHAssocEnumHandlers(&HSTRING::from(format!(".{}", ext.to_string_lossy())), filter) else { return vec![] };
    let mut all = vec![];
    loop {
        let mut one: [Option<IAssocHandler>; 1] = [None];
        let mut got = 0u32;
        if list.Next(&mut one, Some(&mut got)).is_err() || got == 0 { break; }
        let Some(h) = one[0].take() else { break };
        let name = h.GetUIName().map(|p| take(p)).unwrap_or_default();
        let exe = h.GetName().map(|p| take(p)).unwrap_or_default();
        let (mut loc, mut index) = (PWSTR::null(), 0i32);
        let icon = match h.GetIconLocation(&mut loc, &mut index) { Ok(()) if !loc.is_null() => icon_file(&take(loc)).map(|f| (f.to_string(), index)), _ => None };
        all.push((App { name, exe, icon, program: false }, h));
    }
    all
}

/// The programs registered for the file's type, without duplicates, in the order of the menu.
unsafe fn handlers(file: &Path) -> Vec<(String, Option<(String, i32)>, IAssocHandler)> {
    ordered(enum_handlers(file, ASSOC_FILTER_RECOMMENDED), |(a, _)| (&a.name, &a.exe)).into_iter().map(|(a, h)| (a.name, a.icon, h)).collect()
}

/// The handler object of `app` (found again by name and exe: the lists of the chooser carry only text).
pub(super) unsafe fn find_handler(file: &Path, app: &App) -> Option<IAssocHandler> {
    [ASSOC_FILTER_RECOMMENDED, ASSOC_FILTER_NONE].into_iter().find_map(|f| enum_handlers(file, f).into_iter().find(|(a, _)| a.name == app.name && a.exe.eq_ignore_ascii_case(&app.exe)).map(|(_, h)| h))
}
/// Runs `handler` on the file, as Explorer does for an entry of its "Open with" list.
pub(super) unsafe fn run_handler(handler: &IAssocHandler, file: &Path) -> windows::core::Result<()> {
    let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(file.as_os_str()), None)?;
    let data: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
    handler.Invoke(&data)
}

/// "Choose another app on this PC…": a program picked in a file dialog gets the file as its argument. A program that asks for more
/// rights shows the usual UAC prompt (ShellExecute), nothing here elevates by itself.
pub(super) unsafe fn run_other(h: HWND, file: &Path) {
    let Ok(dialog) = CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) else { return };
    let (name, spec) = (HSTRING::from(t!("Программы (*.exe)", "Programs (*.exe)", ja: "プログラム (*.exe)", pt: "Programas (*.exe)", zh: "程序 (*.exe)", es: "Programas (*.exe)", de: "Programme (*.exe)", fr: "Programmes (*.exe)", tr: "Programlar (*.exe)", tw: "程式 (*.exe)")), HSTRING::from("*.exe"));
    let _ = dialog.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(spec.as_ptr()) }]);
    let _ = dialog.SetTitle(&HSTRING::from(t!("Выберите приложение", "Choose an app", ja: "アプリを選択", pt: "Escolha um aplicativo", zh: "选择应用", es: "Elige una aplicación", de: "App auswählen", fr: "Choisir une application", tr: "Bir uygulama seçin", tw: "選擇應用程式")));
    if dialog.Show(Some(WHWND(h))).is_err() { return; } // cancelled
    let Ok(exe) = dialog.GetResult().and_then(|r| r.GetDisplayName(SIGDN_FILESYSPATH)) else { return };
    run_exe(h, &take(exe), file);
}

/// Starts the program `exe` with the file as its argument.
pub(super) unsafe fn run_exe(h: HWND, exe: &str, file: &Path) {
    let (dir, args) = (file.parent().map_or(String::new(), |p| p.to_string_lossy().into_owned()), file_arg(&file.to_string_lossy()));
    let r = ShellExecuteW(h, w("open").as_ptr(), w(exe).as_ptr(), w(&args).as_ptr(), w(&dir).as_ptr(), SW_SHOWNORMAL) as usize;
    if r <= 32 { cant_start(h, exe); }
}

pub(super) fn cant_start(h: HWND, what: &str) {
    warn(h, &tf!("Не удалось запустить {}", "Couldn't start {}", ja: "{} を起動できませんでした", pt: "Não foi possível iniciar {}", zh: "无法启动 {}", what));
}

/// "Open with…" for one file. Windows' picker first (it works when Explorer is the shell); without Explorer our own list at the pointer.
pub(super) fn open_with(h: HWND, file: &Path) {
    let before = sh::top_windows();
    let r = unsafe { ShellExecuteW(h, w("openas").as_ptr(), w(&file.to_string_lossy()).as_ptr(), ptr::null(), ptr::null(), SW_SHOWNORMAL) } as usize;
    if r > 32 {
        sh::keep_on_screen(before);
        return;
    }
    unsafe {
        let found = handlers(file);
        let m = CreatePopupMenu();
        let mut bitmaps: Vec<HBITMAP> = vec![];
        for (i, (name, icon, _)) in found.iter().enumerate() {
            let bitmap = icon.as_ref().map_or(ptr::null_mut(), |(f, index)| icon_bitmap(f, *index));
            if bitmap.is_null() { menu::item(m, i + 1, "\u{E7AC}", name, false); } else { menu::item_icon(m, i + 1, name, bitmap); bitmaps.push(bitmap); }
        }
        if !found.is_empty() { menu::sep(m); }
        menu::item(m, MENU_OTHER as usize, "\u{E712}", t!("Выбрать другое приложение на этом компьютере…", "Choose another app on this PC…", ja: "この PC で別のアプリを選択…", pt: "Escolher outro aplicativo neste PC…", zh: "在这台电脑上选择其他应用…", es: "Elegir otra aplicación en este equipo…", de: "Andere App auf diesem PC auswählen …", fr: "Choisir une autre application sur ce PC…", tr: "Bu bilgisayarda başka bir uygulama seç…", tw: "在此電腦上選擇其他應用程式…"), false);
        let id = menu::track_at(h, m, None);
        for b in bitmaps { DeleteObject(b as _); }
        match id {
            MENU_OTHER => appchooser::choose(h, file),
            i if i >= 1 && (i as usize) <= found.len() => {
                if let Err(e) = run_handler(&found[i as usize - 1].2, file) { warn(h, &e.message()); }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(v: &[(&str, &str)]) -> Vec<(String, String)> { v.iter().map(|(n, e)| (n.to_string(), e.to_string())).collect() }

    #[test]
    fn the_list_is_by_name_without_twins_and_nameless_ones() {
        let f = found(&[("Zen", r"C:\z\zen.exe"), ("Notepad", r"C:\n\notepad.exe"), ("", r"C:\x.exe"), ("notepad", r"C:\n2\notepad.exe"), ("Zen Browser", r"c:\z\ZEN.exe"), ("Code", "")]);
        assert_eq!(menu_order(&f), vec![5, 1, 0]);
        assert!(menu_order(&[]).is_empty());
    }

    #[test]
    fn two_handlers_without_an_exe_are_not_twins_unless_they_share_the_name() {
        let f = found(&[("A", ""), ("B", ""), (" a ", "")]);
        assert_eq!(menu_order(&f), vec![0, 1]);
    }

    #[test]
    fn the_file_is_quoted_for_the_program() {
        assert_eq!(file_arg(r"C:\My Files\a b.txt"), r#""C:\My Files\a b.txt""#);
    }

    #[test]
    fn packaged_apps_have_no_icon_file() {
        assert_eq!(icon_file(r"C:\a\b.exe"), Some(r"C:\a\b.exe"));
        assert_eq!(icon_file(r#""C:\a b\c.exe""#), Some(r"C:\a b\c.exe"));
        assert_eq!(icon_file("@{Microsoft.Paint_11?ms-resource://x/Files/a.png}"), None);
        assert_eq!(icon_file("  "), None);
    }

    #[test]
    fn an_icon_without_alpha_becomes_opaque_and_one_with_alpha_stays() {
        let mut old = [0u32, 0x00FF_0000, 0x0000_00FF];
        fix_alpha(&mut old);
        assert_eq!(old, [0, 0xFFFF_0000, 0xFF00_00FF]);
        let mut new = [0u32, 0x80_40_00_00, 0x00FF_0000];
        fix_alpha(&mut new);
        assert_eq!(new, [0, 0x80_40_00_00, 0x00FF_0000]);
    }
}
