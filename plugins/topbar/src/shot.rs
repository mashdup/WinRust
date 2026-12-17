//! topbar: shot (split out of main.rs; shares its items through `super::*`).
use super::*;

/// PrtSc without explorer: the whole desktop (all monitors) to the clipboard and to Pictures\Screenshots\<date time>.png.
/// The system's own capture overlay (ms-screenclip:) does not come up without explorer as the shell. Returns the file name.
/// `topbar --shot` does the same from a command line.
pub(crate) unsafe fn screenshot() -> Option<String> {
    let prev = windows_sys::Win32::UI::HiDpi::SetThreadDpiAwarenessContext(-4isize as _); // real pixels of every monitor (#77)
    let (x, y, w, h) = (GetSystemMetrics(76), GetSystemMetrics(77), GetSystemMetrics(78), GetSystemMetrics(79)); // virtual screen
    if w <= 0 || h <= 0 {
        windows_sys::Win32::UI::HiDpi::SetThreadDpiAwarenessContext(prev);
        return None;
    }
    let (scr, mem) = (GetDC(null_mut()), CreateCompatibleDC(GetDC(null_mut())));
    let bmp = CreateCompatibleBitmap(scr, w, h);
    let old = SelectObject(mem, bmp);
    BitBlt(mem, 0, 0, w, h, scr, x, y, SRCCOPY | 0x4000_0000); // CAPTUREBLT: layered windows (the wallpaper, overlays) too
    SelectObject(mem, old);
    DeleteDC(mem);
    ReleaseDC(null_mut(), scr);
    windows_sys::Win32::UI::HiDpi::SetThreadDpiAwarenessContext(prev);
    save_bitmap(bmp)
}

/// Saves a screen bitmap as Pictures\Screenshots\Screenshot <date time>.png and puts it on the clipboard (which then owns it).
/// Returns the file name when either worked.
pub(crate) unsafe fn save_bitmap(bmp: HBITMAP) -> Option<String> {
    use windows_sys::Win32::{
        Graphics::GdiPlus::{GdipCreateBitmapFromHBITMAP, GdipDisposeImage, GdipSaveImageToFile, GpBitmap, GpImage},
        System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
    };
    let mut t: SYSTEMTIME = zeroed();
    GetLocalTime(&mut t);
    let name = format!("Screenshot {:04}-{:02}-{:02} {:02}-{:02}-{:02}.png", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    let dir = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(r"Pictures\Screenshots");
    let _ = std::fs::create_dir_all(&dir);
    let mut gb: *mut GpBitmap = null_mut();
    let mut saved = false;
    if GdipCreateBitmapFromHBITMAP(bmp, null_mut(), &mut gb) == 0 && !gb.is_null() {
        let png = windows_sys::core::GUID { data1: 0x557c_f406, data2: 0x1a04, data3: 0x11d3, data4: [0x9a, 0x73, 0x00, 0x00, 0xf8, 0x1e, 0xf3, 0x2e] }; // PNG encoder
        saved = GdipSaveImageToFile(gb as *mut GpImage, wide(&dir.join(&name).to_string_lossy()).as_ptr(), &png, null()) == 0;
        GdipDisposeImage(gb as *mut GpImage);
    }
    let mut clip = false;
    if OpenClipboard(null_mut()) != 0 {
        EmptyClipboard();
        clip = !SetClipboardData(2, bmp as _).is_null(); // CF_BITMAP: the clipboard owns the bitmap from here on
        CloseClipboard();
    }
    if !clip {
        DeleteObject(bmp);
    }
    (saved || clip).then_some(name)
}

/// The clipper saved a region (its file name is left in `clip::DONE`): say so above the bar for a moment.
pub(crate) unsafe fn clip_notice(bar: HWND) {
    let name = clip::DONE.lock().ok().and_then(|mut d| d.take()).unwrap_or_default();
    notice(bar, &name, tf!("Фрагмент сохранён: {name}\nи скопирован в буфер обмена", "Snip saved: {name}\nand copied to the clipboard", ja: "スニップを保存しました: {name}\nクリップボードにもコピーしました", pt: "Recorte salvo: {name}\ne copiado para a área de transferência", zh: "截图已保存：{name}\n并已复制到剪贴板", es: "Recorte guardado: {name}\ny copiado al portapapeles", de: "Ausschnitt gespeichert: {name}\nund in die Zwischenablage kopiert", fr: "Capture enregistrée : {name}\\net copiée dans le presse-papiers", tr: "Ekran kesiti kaydedildi: {name}\nPanoya da kopyalandı", tw: "螢幕擷取畫面已儲存：{name}\n並已複製到剪貼簿"));
}

/// PrtSc pressed: take the screenshot, then say so above the bar for a moment.
pub(crate) unsafe fn screenshot_notice(bar: HWND) {
    let shot = screenshot();
    let msg = match &shot {
        Some(n) => tf!("Скриншот сохранён: {n}\nи скопирован в буфер обмена", "Screenshot saved: {n}\nand copied to the clipboard", ja: "スクリーンショットを保存しました: {n}\nクリップボードにもコピーしました", pt: "Captura de tela salva: {n}\ne copiada para a área de transferência", zh: "截图已保存：{n}\n并已复制到剪贴板", es: "Captura guardada: {n}\ny copiada al portapapeles", de: "Screenshot gespeichert: {n}\nund in die Zwischenablage kopiert", fr: "Capture d’écran enregistrée : {n}\\net copiée dans le presse-papiers", tr: "Ekran görüntüsü kaydedildi: {n}\nPanoya da kopyalandı", tw: "截圖已儲存：{n}\n並已複製到剪貼簿"),
        None => t!("Не удалось сделать скриншот", "Could not take a screenshot", ja: "スクリーンショットを撮影できませんでした", pt: "Não foi possível capturar a tela", zh: "无法截图", es: "No se pudo hacer la captura de pantalla", de: "Screenshot konnte nicht erstellt werden", fr: "Impossible de prendre une capture d’écran", tr: "Ekran görüntüsü alınamadı", tw: "無法擷取螢幕畫面").to_string(),
    };
    if let Some(n) = &shot {
        return notice(bar, n, msg);
    }
    KillTimer(bar, 2);
    if show_tip(msg, GetSystemMetrics(SM_CXSCREEN) / 2) {
        SetTimer(bar, 6, 2500, None); // timer 6 hides the tip
    }
}

thread_local! {
    static NOTICE: RefCell<Option<PathBuf>> = const { RefCell::new(None) }; // the picture the notice on screen opens
}

/// A picture was taken (`name` in Pictures\Screenshots): say so above the bar. While the notice is up, a click on it
/// opens the picture for editing, before it is pasted or sent anywhere.
unsafe fn notice(bar: HWND, name: &str, plain: String) {
    let file = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(r"Pictures\Screenshots").join(name);
    let can = !name.is_empty() && file.is_file();
    let msg = if can { t!("Снимок скопирован\nНажмите, чтобы изменить его", "Screenshot copied\nClick to edit it").to_string() } else { plain };
    forget_notice();
    hide_tip(bar);
    if show_tip(msg, GetSystemMetrics(SM_CXSCREEN) / 2) {
        NOTICE.set(can.then_some(file));
        SetTimer(bar, 6, if can { 5000 } else { 2500 }, None); // timer 6 hides the tip
    }
}

/// The tip on screen is the notice of a picture, and a click opens it.
pub(crate) fn notice_on() -> bool {
    NOTICE.with_borrow(|n| n.is_some())
}

/// The notice is over (its time ran out, or something else is said in its place).
pub(crate) fn forget_notice() {
    NOTICE.set(None);
}

/// The notice was clicked: it goes, and its picture opens in an editor.
pub(crate) unsafe fn notice_click(bar: HWND) {
    if let Some(file) = NOTICE.take() {
        KillTimer(bar, 6);
        hide_tip(bar);
        // The bar runs with admin rights and the editors are store apps, which belong to the user's own session:
        // the bar starts itself again there (`--edit`), with the user's normal token, and that one opens the picture.
        let own = std::env::current_exe().map(|exe| i18n::launch::executable_args(&exe, &["--edit", &file.to_string_lossy()])).unwrap_or(false);
        if !own {
            edit(&file);
        }
    }
}

/// Opens a picture for editing: in Snipping Tool (its window is made for marking a screenshot up, copying and sharing
/// it), else in Paint, else in whatever edits or opens such a file. `topbar --edit <file>` does the same.
pub(crate) unsafe fn edit(file: &std::path::Path) -> bool {
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SHELLEXECUTEINFOW};
    let path = wide(&file.to_string_lossy());
    if let Some(class) = editor_class(&png_apps()) {
        let (class, verb) = (wide(&class), wide("open"));
        let mut i: SHELLEXECUTEINFOW = zeroed();
        i.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        i.fMask = 0x1 | 0x400; // SEE_MASK_CLASSNAME, and no message box of its own when it fails
        i.lpVerb = verb.as_ptr();
        i.lpFile = path.as_ptr();
        i.lpClass = class.as_ptr();
        i.nShow = SW_SHOWNORMAL;
        if ShellExecuteExW(&mut i) != 0 {
            return true;
        }
    }
    ["edit", "open"].iter().any(|verb| ShellExecuteW(null_mut(), wide(verb).as_ptr(), path.as_ptr(), null(), null(), SW_SHOWNORMAL) as isize > 32)
}

/// The apps that offer to open PNG files: the class each is registered under, and its app id.
unsafe fn png_apps() -> Vec<(String, String)> {
    use windows_sys::Win32::System::Registry::*;
    let mut k = null_mut();
    if RegOpenKeyExW(HKEY_CLASSES_ROOT, wide(r".png\OpenWithProgids").as_ptr(), 0, KEY_READ, &mut k) != 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for i in 0..64 {
        let (mut name, mut n) = ([0u16; 128], 128u32);
        if RegEnumValueW(k, i, name.as_mut_ptr(), &mut n, null(), null_mut(), null_mut(), null_mut()) != 0 {
            break;
        }
        let class = String::from_utf16_lossy(&name[..n as usize]);
        let (mut app, mut len) = ([0u16; 200], 400u32);
        let key = wide(&format!(r"{class}\Application"));
        if RegGetValueW(HKEY_CLASSES_ROOT, key.as_ptr(), wide("AppUserModelID").as_ptr(), RRF_RT_REG_SZ, null_mut(), app.as_mut_ptr().cast(), &mut len) == 0 {
            let app = String::from_utf16_lossy(&app[..(len as usize / 2).min(200)]);
            out.push((class, app.trim_end_matches('\0').to_string()));
        }
    }
    RegCloseKey(k);
    out
}

/// Which of them edits a screenshot: Snipping Tool before Paint.
pub(crate) fn editor_class(apps: &[(String, String)]) -> Option<String> {
    ["microsoft.screensketch_", "microsoft.paint_"].iter().find_map(|want| apps.iter().find(|(_, app)| app.to_lowercase().starts_with(want)).map(|(class, _)| class.clone()))
}
