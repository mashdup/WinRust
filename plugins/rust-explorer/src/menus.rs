//! rust-explorer: the context menus and "open terminal here".
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

/// The menu for rows inside a zip. They are no shell items, so this is a small menu of our own.
pub(super) fn zip_menu(h: HWND, paths: &[PathBuf]) {
    let id = unsafe {
        let m = CreatePopupMenu();
        let items = [
            (1usize, t!("Открыть", "Open", ja: "開く", pt: "Abrir", zh: "打开", es: "Abrir", de: "Öffnen", fr: "Ouvrir", tr: "Aç", tw: "開啟", ko: "열기")),
            (2, t!("Копировать", "Copy", ja: "コピー", pt: "Copiar", zh: "复制", es: "Copia", de: "Kopieren", fr: "Copie", tr: "Kopyala", tw: "複製")),
            (3, t!("Извлечь сюда", "Extract here", ja: "ここに展開", pt: "Extrair aqui", zh: "解压到此处", es: "Extraer aquí", de: "Hier entpacken", fr: "Extraire ici", tr: "Buraya çıkar", tw: "解壓縮至此處")),
        ];
        for (i, lbl) in items { AppendMenuW(m, MF_STRING, i, w(lbl).as_ptr()); }
        let mut pt: POINT = std::mem::zeroed();
        GetCursorPos(&mut pt);
        let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, ptr::null());
        DestroyMenu(m);
        id
    };
    let Some((arc, names)) = zip_names(paths) else { return };
    match id {
        1 => if let [p] = paths {
            let is_dir = ST.with_borrow(|st| st.rows.iter().any(|r| r.dir && st.dir.join(&r.name) == *p));
            unsafe { activate(h, p.clone(), is_dir) };
        },
        2 => match materialize(&arc, &names) {
            Ok(v) => { let _ = sh::clip_set(h, &v, false); }
            Err(e) => warn(h, &e),
        },
        3 => {
            // next to the archive, in a new folder named after it; no progress yet (shortcut: fire and forget)
            let (Some(parent), Some(stem)) = (arc.parent(), arc.file_stem()) else { return };
            let out = jobs::free_name(parent, &stem.to_string_lossy(), true);
            std::thread::spawn(move || _ = zipx::extract_some(&arc, &names, &out));
        }
        _ => {}
    }
}

/// Opens a command prompt in `dir`.
pub(super) fn open_cmd(dir: &Path) {
    let comspec = env::var_os("COMSPEC").unwrap_or_else(|| "cmd.exe".into());
    let _ = std::process::Command::new(comspec).current_dir(dir).spawn();
}

/// A folder on disk a console can start in: not the Recycle Bin, a phone or the inside of an archive.
pub(super) fn console_dir(dir: &Path) -> bool { dir.is_absolute() && dir.is_dir() && zipx::split_zip(dir).is_none() && !sh::is_portable(&dir.to_path_buf()) }

/// cmd's arguments to start in `dir`. Inside quotes only `%` still means something to cmd (file names cannot hold `"`):
/// each one goes outside the quotes as `^%`, so a folder named `%x%` is not expanded; /V:OFF keeps `!` plain.
pub(super) fn cmd_args(dir: &str) -> String { format!("/V:OFF /k pushd \"{}\"", dir.replace('%', "\"^%\"")) }

/// PowerShell's command to go to `dir`: a single-quoted literal path, PowerShell's four single-quote characters doubled.
pub(super) fn ps_cd(dir: &str) -> String {
    let q: String = dir.chars().flat_map(|c| if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') { vec![c, c] } else { vec![c] }).collect();
    format!("Set-Location -LiteralPath '{q}'")
}

/// cmd or Windows PowerShell as administrator in `dir` (UAC asks), by full path from System32. An elevated System32
/// program starts in System32 whatever folder is asked for, so the folder goes in its arguments.
pub(super) fn open_admin(h: HWND, dir: &Path, ps: bool) {
    let mut sys = [0u16; 260];
    let n = unsafe { windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(sys.as_mut_ptr(), 260) } as usize;
    if n == 0 || n >= sys.len() { return; }
    let sys = PathBuf::from(String::from_utf16_lossy(&sys[..n]));
    let d = dir.to_string_lossy();
    let (exe, args) = if ps { (sys.join(r"WindowsPowerShell\v1.0\powershell.exe"), format!("-NoExit -Command \"{}\"", ps_cd(&d))) } else { (sys.join("cmd.exe"), cmd_args(&d)) };
    let (f, a, v, cwd) = (w(&exe.to_string_lossy()), w(&args), w("runas"), w(&d));
    let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    sei.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.hwnd = h;
    sei.lpVerb = v.as_ptr(); sei.lpFile = f.as_ptr(); sei.lpParameters = a.as_ptr(); sei.lpDirectory = cwd.as_ptr(); sei.nShow = SW_SHOWNORMAL;
    unsafe { ShellExecuteExW(&mut sei) }; // "No" in the prompt: nothing opens, nothing to report
}

pub(super) fn cmd_admin_label() -> &'static str { t!("Открыть cmd от имени администратора", "Open cmd as administrator", ja: "管理者としてコマンド プロンプトを開く", pt: "Abrir cmd como administrador", zh: "以管理员身份打开命令提示符", es: "Abrir cmd como administrador", de: "cmd als Administrator öffnen", fr: "Ouvrir l’invite de commandes en tant qu’administrateur", tr: "cmd'yi yönetici olarak aç", tw: "以系統管理員身分開啟命令提示字元") }

pub(super) fn ps_admin_label() -> &'static str { t!("Открыть PowerShell от имени администратора", "Open PowerShell as administrator", ja: "管理者として PowerShell を開く", pt: "Abrir PowerShell como administrador", zh: "以管理员身份打开 PowerShell", es: "Abrir PowerShell como administrador", de: "PowerShell als Administrator öffnen", fr: "Ouvrir PowerShell en tant qu’administrateur", tr: "PowerShell'i yönetici olarak aç", tw: "以系統管理員身分開啟 PowerShell") }

pub(super) fn wt() -> Option<PathBuf> {
    Some(PathBuf::from(env::var_os("LOCALAPPDATA")?).join(r"Microsoft\WindowsApps\wt.exe")).filter(|p| p.symlink_metadata().is_ok()) // an app alias: is_file() is false for it
}

/// Visual Studio Code, installed for this user or for everybody.
pub(super) fn code() -> Option<PathBuf> {
    [("LOCALAPPDATA", r"Programs\Microsoft VS Code\Code.exe"), ("ProgramFiles", r"Microsoft VS Code\Code.exe")]
        .into_iter()
        .find_map(|(v, sub)| Some(PathBuf::from(env::var_os(v)?).join(sub)).filter(|p| p.is_file()))
}

pub(super) fn term_label() -> &'static str { t!("Открыть в Терминале", "Open in Terminal", ja: "ターミナルで開く", pt: "Abrir no Terminal", zh: "在终端中打开", es: "Abrir en Terminal", de: "In Terminal öffnen", fr: "Ouvrir dans le terminal", tr: "Terminal'de aç", tw: "在終端機中開啟") }

pub(super) fn code_label() -> &'static str { t!("Открыть в VS Code", "Open in VS Code", ja: "VS Code で開く", pt: "Abrir no VS Code", zh: "在 VS Code 中打开", es: "Abrir en VS Code", de: "In VS Code öffnen", fr: "Ouvrir dans VS Code", tr: "VS Code'da aç", tw: "在 VS Code 中開啟") }

pub(super) fn open_term(dir: &Path) {
    // "-d ." and not the path: wt reads a ";" in it as the next command
    if let Some(exe) = wt() { let _ = std::process::Command::new(exe).args(["-d", "."]).current_dir(dir).spawn(); }
}

pub(super) fn open_code(what: &Path) {
    if let Some(exe) = code() { let _ = std::process::Command::new(exe).arg(what).spawn(); }
}

/// Where a shortcut points, when that still exists ("Open file location" on a .lnk).
pub(super) fn link_target(lnk: &Path) -> Option<PathBuf> {
    use windows::{core::{Interface, PCWSTR}, Win32::{System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ}, UI::Shell::{IShellLinkW, ShellLink}}};
    if !lnk.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) { return None; }
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        l.cast::<IPersistFile>().ok()?.Load(PCWSTR(w(&lnk.to_string_lossy()).as_ptr()), STGM_READ).ok()?;
        let mut b = [0u16; 1024];
        l.GetPath(&mut b, ptr::null_mut(), 0).ok()?; // no resolve: a dead link must not make the menu wait
        let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
        let t = PathBuf::from(String::from_utf16_lossy(&b[..n]));
        (n > 0 && t.exists()).then_some(t)
    }
}

/// Opens a folder window on `target`'s folder with it selected (the file manager's own `/select` command line).
pub(super) fn show_in_folder(target: &Path) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new(env::current_exe().unwrap_or_default()).raw_arg(format!("/select,\"{}\"", target.display())).spawn();
}

/// "Copy as path" as Explorer writes it: quoted, one per line.
pub(super) fn path_text(paths: &[PathBuf]) -> String {
    paths.iter().map(|p| format!("\"{}\"", p.display())).collect::<Vec<_>>().join("\r\n")
}

/// The short menu for the selection: WinRust's own, so it shows at once. `extra` = the items the long menu has on top,
/// their labels are reused here. Returns the picked id (0: none).
pub(super) fn quick_menu(h: HWND, paths: &[PathBuf], extra: &[(u32, &str)], at: Option<POINT>) -> u32 {
    let single = paths.len() == 1;
    unsafe {
        let m = CreatePopupMenu();
        let add = |id: u32, glyph: &'static str, label: &str| menu::item(m, id as usize, glyph, label, false);
        let reuse = |id: u32, glyph: &'static str| if let Some(&(_, label)) = extra.iter().find(|e| e.0 == id) { add(id, glyph, label) };
        if single || paths.iter().all(|p| p.is_file()) {
            add(MENU_OPEN, "\u{E8E5}", t!("Открыть", "Open", ja: "開く", pt: "Abrir", zh: "打开", es: "Abrir", de: "Öffnen", fr: "Ouvrir", tr: "Aç", tw: "開啟", ko: "열기"));
        }
        if single && paths[0].is_file() {
            add(MENU_OPEN_WITH, "\u{E7AC}", t!("Открыть с помощью…", "Open with…", pt: "Abrir com…", zh: "打开方式…", es: "Abrir con…", de: "Öffnen mit…", fr: "Ouvrir avec…"));
        }
        reuse(MENU_WALLPAPER, "\u{E7F4}");
        if single && link_target(&paths[0]).is_some() {
            add(MENU_LOCATION, "\u{E838}", t!("Открыть расположение файла", "Open file location", ja: "ファイルの場所を開く", pt: "Abrir local do arquivo", zh: "打开文件所在的位置", es: "Abrir ubicación del archivo", de: "Dateispeicherort öffnen", fr: "Ouvrir l’emplacement du fichier"));
        }
        menu::sep(m);
        add(MENU_CUT, "\u{E8C6}", t!("Вырезать", "Cut", ja: "切り取り", pt: "Recortar", zh: "剪切", es: "Cortar", de: "Ausschneiden", fr: "Couper"));
        add(MENU_COPY, "\u{E8C8}", t!("Копировать", "Copy", ja: "コピー", pt: "Copiar", zh: "复制", es: "Copiar", de: "Kopieren", fr: "Copier", tr: "Kopyala", tw: "複製"));
        add(MENU_COPY_PATH, "\u{E71B}", t!("Копировать как путь", "Copy as path", pt: "Copiar como caminho", zh: "复制文件地址", es: "Copiar como ruta", de: "Als Pfad kopieren", fr: "Copier en tant que chemin d’accès"));
        reuse(MENU_RENAME, "\u{E8AC}");
        add(MENU_DELETE, "\u{E74D}", t!("Удалить", "Delete", ja: "削除", pt: "Excluir", zh: "删除", es: "Eliminar", de: "Löschen", fr: "Supprimer", tr: "Sil", tw: "刪除"));
        menu::sep(m);
        reuse(MENU_EXTRACT, "\u{E896}");
        reuse(MENU_ZIP, "\u{E8B7}");
        reuse(if extra.iter().any(|e| e.0 == MENU_TERM) { MENU_TERM } else { MENU_CMD }, "\u{E756}");
        reuse(MENU_CODE, "\u{E943}");
        reuse(MENU_PIN, "\u{E718}");
        menu::sep(m);
        if single {
            add(MENU_PROPERTIES, "\u{E946}", t!("Свойства", "Properties", ja: "プロパティ", pt: "Propriedades", zh: "属性", es: "Propiedades", de: "Eigenschaften", fr: "Propriétés", tr: "Özellikler", tw: "內容"));
        }
        add(MENU_MORE, "\u{E712}", t!("Дополнительные параметры", "Show more options", pt: "Mostrar mais opções", zh: "显示更多选项", es: "Mostrar más opciones", de: "Weitere Optionen anzeigen", fr: "Afficher plus d’options"));
        menu::track_at(h, m, at) as u32
    }
}

/// The menu for the selection: the short one first, the shell's own behind "Show more options".
pub(super) fn item_menu(h: HWND, dir: &Path, paths: &[PathBuf], at: Option<POINT>) {
    if zipx::split_zip(dir).is_some() { return zip_menu(h, paths); }
    let mut extra = vec![
        (MENU_CMD, t!("Открыть командную строку здесь", "Open cmd here", ja: "ここでコマンド プロンプトを開く", pt: "Abrir cmd aqui", zh: "在此处打开命令提示符", es: "Abrir cmd aquí", de: "Eingabeaufforderung hier öffnen", fr: "Ouvrir l’invite de commandes ici", tr: "cmd'yi burada aç", tw: "在此處開啟命令提示字元")),
        (MENU_ZIP, t!("Сжать в ZIP", "Compress to ZIP", ja: "ZIP に圧縮", pt: "Compactar em ZIP", zh: "压缩为 ZIP", es: "Comprimir en ZIP", de: "In ZIP-Datei komprimieren", fr: "Compresser en ZIP", tr: "ZIP olarak sıkıştır", tw: "壓縮為 ZIP")),
    ];
    if code().is_some() && paths.len() == 1 { extra.insert(1, (MENU_CODE, code_label())); }
    if wt().is_some() { extra.insert(1, (MENU_TERM, term_label())); }
    let here = match paths { [p] if p.is_dir() => p.as_path(), _ => dir };
    if console_dir(here) { extra.splice(1..1, [(MENU_CMD_ADMIN, cmd_admin_label()), (MENU_PS_ADMIN, ps_admin_label())]); }
    if paths.iter().all(|p| p.is_file() && jobs::is_archive(p)) {
        extra.insert(0, (MENU_EXTRACT, t!("Извлечь сюда", "Extract here", ja: "ここに展開", pt: "Extrair aqui", zh: "解压到此处", es: "Extraer aquí", de: "Hier entpacken", fr: "Extraire ici", tr: "Buraya çıkar", tw: "解壓縮至此處")));
    }
    // the shell menu has no Rename here (it needs the shell's own folder view to answer it): the same edit box as F2
    if paths.len() == 1 { extra.push((MENU_RENAME, t!("Переименовать", "Rename", ja: "名前の変更", pt: "Renomear", zh: "重命名", es: "Cambiar nombre", de: "Umbenennen", fr: "Renommer", tr: "Yeniden adlandır", tw: "重新命名", ko: "이름 바꾸기"))); }
    // the shell's "Set as desktop background" needs Explorer's own verb handler (#571)
    if let [p] = paths { if is_wallpaper_image(p) { extra.push((MENU_WALLPAPER, t!("Сделать фоновым изображением рабочего стола", "Set as desktop background", ja: "デスクトップの背景に設定", pt: "Definir como plano de fundo da área de trabalho", zh: "设置为桌面背景", es: "Establecer como fondo de escritorio", de: "Als Desktophintergrund festlegen", fr: "Choisir comme arrière-plan du Bureau", tr: "Masaüstü arka planı olarak ayarla", tw: "設定為桌面背景"))); } }
    let pin = match paths { [path] => ui::pin_action(path), _ => None };
    if let Some(action) = pin { extra.push((MENU_PIN, action.label())); }
    let extra = if jobs::busy() || paths.iter().any(sh::is_portable) { &[][..] } else { &extra[..] };
    // where the click was: the long menu opens at the same spot as the short one
    let at = at.or_else(|| unsafe {
        let mut pt: POINT = std::mem::zeroed();
        GetCursorPos(&mut pt);
        Some(pt)
    });
    // Windows' menu waits for every extension before it shows. It comes first only when there is nothing of ours to offer
    // (a phone, a running job) or with Shift, which asks for its extended verbs.
    let picked = if extra.is_empty() || unsafe { GetKeyState(0x10) } < 0 {
        sh::show(h, paths, extra, at, true)
    } else {
        match quick_menu(h, paths, extra, at) {
            0 => return,
            MENU_MORE => sh::show(h, paths, extra, at, true),
            id => Ok(sh::MenuChoice::Custom(id)),
        }
    };
    match picked {
        Ok(sh::MenuChoice::Custom(MENU_OPEN)) => for p in paths { unsafe { activate(h, p.clone(), p.is_dir()) } },
        Ok(sh::MenuChoice::Custom(MENU_OPEN_WITH)) => openwith::open_with(h, &paths[0]),
        Ok(sh::MenuChoice::Custom(id @ (MENU_CUT | MENU_COPY))) => if let Err(e) = sh::clip_set(h, paths, id == MENU_CUT) { warn(h, &e.message()) },
        Ok(sh::MenuChoice::Custom(MENU_COPY_PATH)) => if let Err(e) = sh::clip_text(h, &path_text(paths)) { warn(h, &e.message()) },
        Ok(sh::MenuChoice::Custom(MENU_DELETE)) | Ok(sh::MenuChoice::Delete) => {
            delete_to_bin(h, paths, dir);
            reload(h);
        }
        Ok(sh::MenuChoice::Paste) => {
            let target = match paths { [p] if p.is_dir() => p.clone(), _ => dir.to_path_buf() };
            paste(h, &target);
            reload(h);
        }
        Ok(sh::MenuChoice::Shell { mutates }) => {
            if mutates { record_unsupported(); }
            reload(h);
        }
        Ok(sh::MenuChoice::Custom(MENU_LOCATION)) => if let Some(t) = link_target(&paths[0]) { show_in_folder(&t) },
        Ok(sh::MenuChoice::Custom(MENU_PROPERTIES)) => properties(&paths[0]),
        Ok(sh::MenuChoice::Custom(MENU_WALLPAPER)) => set_wallpaper(h, &paths[0]),
        Ok(sh::MenuChoice::Custom(MENU_CMD)) => open_cmd(here),
        Ok(sh::MenuChoice::Custom(MENU_TERM)) => open_term(here),
        Ok(sh::MenuChoice::Custom(MENU_CMD_ADMIN)) => open_admin(h, here, false),
        Ok(sh::MenuChoice::Custom(MENU_PS_ADMIN)) => open_admin(h, here, true),
        Ok(sh::MenuChoice::Custom(MENU_CODE)) => open_code(&paths[0]),
        Ok(sh::MenuChoice::Custom(MENU_PIN)) => { if let Some(action) = pin { edit_pin(h, &paths[0], action); } }
        Ok(sh::MenuChoice::Custom(MENU_RENAME)) | Ok(sh::MenuChoice::Rename) => unsafe {
            let (list, ..) = selected();
            let i = put(list, LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED as isize);
            if i >= 0 {
                SetFocus(list);
                put(list, LVM_EDITLABELW, i as usize, 0);
            }
        },
        Ok(sh::MenuChoice::Custom(MENU_ZIP)) => {
            let base = if paths.len() == 1 { paths[0].file_stem().unwrap_or_default().to_string_lossy().into_owned() } else { dir.file_name().map_or("Archive".into(), |n| n.to_string_lossy().into_owned()) };
            let dest = jobs::free_name(dir, &format!("{base}.zip"), false);
            jobs::zip(h as isize, paths.to_vec(), dest);
        }
        Ok(sh::MenuChoice::Custom(MENU_EXTRACT)) => _ = jobs::extract(h as isize, paths.to_vec(), dir.to_path_buf()),
        Ok(sh::MenuChoice::Dismissed) | Err(_) if desk() => {} // keep the desktop selection when no command ran
        _ => reload(h),
    }
}

pub(super) fn edit_pin(h: HWND, path: &Path, action: pins::Action) {
    pins_saved(h, ui::save_pin(path, action));
}

/// A Quick access pin dragged to place `to` of the list without it.
pub(super) fn move_pin(h: HWND, path: &Path, to: usize) {
    pins_saved(h, ui::save_pin_place(path, to));
}

/// After a change of the Quick access list: this pane and every other window show the new list, or the error.
fn pins_saved(h: HWND, saved: std::io::Result<()>) {
    if let Err(e) = saved {
        warn(h, &tf!("Не удалось сохранить быстрый доступ: {}", "Couldn't save Quick access: {}", ja: "クイック アクセスを保存できませんでした: {}", pt: "Não foi possível salvar o Acesso rápido: {}", zh: "无法保存快速访问：{}", e));
        return;
    }
    ui::nav_refresh_pins();
    let message = pins::changed_msg();
    if message != 0 { unsafe { PostMessageW(HWND_BROADCAST, message, h as usize, 0); } }
}

pub(super) fn nav_menu(h: HWND, path: PathBuf, pinned_row: bool, at: POINT) {
    if sh::is_portable(&path) { return; }
    let extra = [(MENU_PIN, pins::Action::Unpin.label())];
    match sh::show(h, std::slice::from_ref(&path), if pinned_row { &extra } else { &[] }, pinned_row.then_some(at), false) {
        Ok(sh::MenuChoice::Custom(MENU_PIN)) => edit_pin(h, &path, pins::Action::Unpin),
        Ok(_) => ui::nav_refresh(), // e.g. a drive was ejected
        Err(_) if pinned_row => unsafe {
            // The Shell may not have a menu for a disconnected folder. Its shortcut can still be removed.
            let menu = CreatePopupMenu();
            AppendMenuW(menu, MF_STRING, MENU_PIN as usize, w(pins::Action::Unpin.label()).as_ptr());
            let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, 0, h, ptr::null());
            DestroyMenu(menu);
            if picked == MENU_PIN as i32 { edit_pin(h, &path, pins::Action::Unpin); }
        },
        _ => {}
    }
}
