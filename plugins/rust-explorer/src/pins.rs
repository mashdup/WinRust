//! Rust Explorer's ordered Quick access list, independent of the Windows Shell's pins.
use std::{env, fs, io::{self, Write}, os::windows::ffi::OsStrExt, path::{Path, PathBuf}, ptr, sync::OnceLock};
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Videos};
use windows_sys::Win32::{Foundation::*, Globalization::{CSTR_EQUAL, CompareStringOrdinal}, System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject}, UI::WindowsAndMessaging::RegisterWindowMessageW};
use winrust_common::t;

const HEADER: &str = "# WinRust Quick access v1";

pub struct KnownFolder { pub path: PathBuf, pub label: &'static str, pub glyph: &'static str }

pub fn known_folders() -> Vec<KnownFolder> {
    [
        (&FOLDERID_Desktop, t!("Рабочий стол", "Desktop", ja: "デスクトップ", pt: "Área de Trabalho", zh: "桌面", es: "Escritorio", fr: "Bureau", tr: "Masaüstü", tw: "桌面", ko: "바탕 화면"), "\u{E7F4}"),
        (&FOLDERID_Downloads, t!("Загрузки", "Downloads", ja: "ダウンロード", pt: "Downloads", zh: "下载", es: "Descargas", fr: "Téléchargements", tr: "İndirilenler", tw: "下載", ko: "다운로드"), "\u{E896}"),
        (&FOLDERID_Documents, t!("Документы", "Documents", ja: "ドキュメント", pt: "Documentos", zh: "文档", es: "Documentos", de: "Dokumente", tr: "Belgeler", tw: "文件", ko: "문서"), "\u{E8A5}"),
        (&FOLDERID_Pictures, t!("Изображения", "Pictures", ja: "ピクチャ", pt: "Imagens", zh: "图片", es: "Imágenes", de: "Bilder", fr: "Images", tr: "Resimler", tw: "圖片", ko: "사진"), "\u{E91B}"),
        (&FOLDERID_Music, t!("Музыка", "Music", ja: "ミュージック", pt: "Música", zh: "音乐", es: "Música", de: "Musik", fr: "Musique", tr: "Müzik", tw: "音樂", ko: "음악"), "\u{E8D6}"),
        (&FOLDERID_Videos, t!("Видео", "Videos", ja: "ビデオ", pt: "Vídeos", zh: "视频", fr: "Vidéos", tr: "Videolar", tw: "影片", ko: "동영상"), "\u{E714}"),
    ].into_iter().filter_map(|(id, label, glyph)| {
        let path = crate::sh::known_dir(id).and_then(|p| normalize(&p))?;
        path.is_dir().then_some(KnownFolder { path, label, glyph })
    }).collect()
}

fn file() -> io::Result<PathBuf> {
    env::var_os("APPDATA").map(|a| PathBuf::from(a).join(r"WinRust\rust-explorer-pins.txt"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "APPDATA is not available"))
}

fn normalize(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() || path.to_str()?.contains(['\r', '\n', '\0']) { return None; }
    // Normalize without resolving the target, which may be a disconnected share.
    Some(std::path::absolute(path).ok()?.components().collect())
}

/// Compare paths that have already been normalized at input.
pub fn same_path(a: &Path, b: &Path) -> bool {
    let (a, b): (Vec<u16>, Vec<u16>) = (a.as_os_str().encode_wide().collect(), b.as_os_str().encode_wide().collect());
    unsafe { CompareStringOrdinal(a.as_ptr(), a.len() as i32, b.as_ptr(), b.len() as i32, 1) == CSTR_EQUAL }
}

fn defaults(folders: &[KnownFolder]) -> Vec<PathBuf> {
    let mut paths = Vec::<PathBuf>::new();
    for folder in folders {
        if !paths.iter().any(|p| same_path(p, &folder.path)) { paths.push(folder.path.clone()); }
    }
    paths
}

fn decode(text: &str, folders: &[KnownFolder]) -> io::Result<Vec<PathBuf>> {
    let mut lines = text.trim_start_matches('\u{feff}').lines().peekable();
    let explicit = lines.peek() == Some(&HEADER);
    let mut paths = if explicit {
        lines.next();
        Vec::new()
    } else if lines.peek().is_some_and(|line| line.starts_with("# WinRust Quick access")) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Unsupported Quick access file version"));
    } else {
        defaults(folders)
    };
    for line in lines {
        let Some(path) = normalize(Path::new(if explicit { line } else { line.trim() })) else { continue };
        if !paths.iter().any(|p| same_path(p, &path)) { paths.push(path); }
    }
    Ok(paths)
}

fn read(file: &Path, folders: &[KnownFolder]) -> io::Result<Vec<PathBuf>> {
    match fs::read_to_string(file) {
        Ok(text) => decode(&text, folders),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(defaults(folders)),
        Err(e) => Err(e),
    }
}

pub fn load(folders: &[KnownFolder]) -> Vec<PathBuf> {
    file().and_then(|f| read(&f, folders)).unwrap_or_else(|_| defaults(folders))
}

#[derive(Clone, Copy, PartialEq)]
pub enum Action { Pin, Unpin }

impl Action {
    pub fn for_path(path: &Path, pins: &[PathBuf]) -> Option<Self> {
        let path = normalize(path)?;
        if pins.iter().any(|p| same_path(p, &path)) { Some(Self::Unpin) }
        else { path.is_dir().then_some(Self::Pin) }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Pin => t!("Закрепить в быстром доступе", "Pin to Quick access", ja: "クイック アクセスにピン留め", pt: "Fixar no Acesso rápido", zh: "固定到快速访问", es: "Anclar a Acceso rápido", de: "An Schnellzugriff anheften", fr: "Épingler à l’accès rapide", tr: "Hızlı erişime sabitle", tw: "釘選到快速存取"),
            Self::Unpin => t!("Открепить от быстрого доступа", "Unpin from Quick access", ja: "クイック アクセスからピン留めを解除", pt: "Desafixar do Acesso rápido", zh: "从快速访问取消固定", es: "Desanclar de Acceso rápido", de: "Von Schnellzugriff lösen", fr: "Désépingler de l’accès rapide", tr: "Hızlı erişimden kaldır", tw: "從快速存取取消釘選"),
        }
    }
}

struct EditLock(HANDLE);

impl EditLock {
    fn acquire() -> io::Result<Self> {
        let name = crate::w(r"Local\WinRust.RustExplorer.QuickAccessEdit");
        let handle = unsafe { CreateMutexW(ptr::null(), 0, name.as_ptr()) };
        if handle.is_null() { return Err(io::Error::last_os_error()); }
        match unsafe { WaitForSingleObject(handle, 2_000) } {
            WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Self(handle)),
            result => {
                let error = if result == WAIT_TIMEOUT { io::ErrorKind::TimedOut.into() } else { io::Error::last_os_error() };
                unsafe { CloseHandle(handle) };
                Err(error)
            }
        }
    }
}

impl Drop for EditLock {
    fn drop(&mut self) { unsafe { ReleaseMutex(self.0); CloseHandle(self.0); } }
}

pub fn edit(path: &Path, action: Action, folders: &[KnownFolder]) -> io::Result<()> {
    let path = normalize(path).ok_or(io::ErrorKind::InvalidInput)?;
    update(folders, |paths| match (action, paths.iter().position(|p| same_path(p, &path))) {
        (Action::Pin, None) => { paths.push(path); true }
        (Action::Unpin, Some(i)) => { paths.remove(i); true }
        _ => false, // another window has already made this edit
    })
}

/// Moves the pinned folder `path` to place `to` of the list without it (dragged in the left pane).
pub fn move_to(path: &Path, to: usize, folders: &[KnownFolder]) -> io::Result<()> {
    let path = normalize(path).ok_or(io::ErrorKind::InvalidInput)?;
    update(folders, |paths| match paths.iter().position(|p| same_path(p, &path)) {
        Some(from) => reorder(paths, from, to),
        None => false, // another window has unpinned it meanwhile
    })
}

/// `paths` with the entry at `from` moved to place `to` of the list without it; false when nothing moved.
fn reorder(paths: &mut Vec<PathBuf>, from: usize, to: usize) -> bool {
    if from >= paths.len() { return false; }
    let p = paths.remove(from);
    let to = to.min(paths.len());
    paths.insert(to, p);
    to != from
}

/// Where a pin dragged from place `from` lands when dropped at gap `gap` (0 = above the first pin, n = below the last):
/// its place in the list without it.
pub fn drop_place(from: usize, gap: usize) -> usize {
    if gap > from { gap - 1 } else { gap }
}

/// Reads the list, lets `change` edit it and writes it back when it says it changed.
fn update(folders: &[KnownFolder], change: impl FnOnce(&mut Vec<PathBuf>) -> bool) -> io::Result<()> {
    let file = file()?;
    // Two windows must not read the same old list and each overwrite the other's edit.
    let _guard = EditLock::acquire()?;
    let mut paths = read(&file, folders)?;
    if !change(&mut paths) { return Ok(()); }
    fs::create_dir_all(file.parent().expect("settings directory"))?;
    let temp = file.with_extension(format!("{}.tmp", std::process::id()));
    let result = (|| {
        let mut out = fs::File::create(&temp)?;
        writeln!(out, "{HEADER}")?;
        for path in paths { writeln!(out, "{}", path.display())?; }
        drop(out);
        fs::rename(&temp, &file) // readers see either the complete old list or the complete new one
    })();
    if result.is_err() { let _ = fs::remove_file(temp); }
    result
}

pub fn changed_msg() -> u32 {
    static MSG: OnceLock<u32> = OnceLock::new();
    *MSG.get_or_init(|| unsafe { RegisterWindowMessageW(crate::w("WinRustQuickAccessChanged").as_ptr()) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folders() -> [KnownFolder; 2] {
        [KnownFolder { path: r"C:\Users\ex\Desktop".into(), label: "Desktop", glyph: "" },
            KnownFolder { path: r"D:\My Pictures".into(), label: "Pictures", glyph: "" }]
    }

    #[test]
    fn legacy_pins_keep_defaults_and_skip_duplicate_spellings() {
        let paths = decode("d:/MY PICTURES/\r\nE:\\目录\r\nE:\\目录\\.\\\r\n", &folders()).unwrap();
        assert_eq!(paths, [PathBuf::from(r"C:\Users\ex\Desktop"), r"D:\My Pictures".into(), r"E:\目录".into()]);
    }

    #[test]
    fn an_explicit_list_preserves_order_and_can_remove_all_defaults() {
        let paths = decode(&format!("\u{feff}{HEADER}\r\n\\\\server\\share\\文件夹\r\nD:\\My Pictures\r\n"), &folders()).unwrap();
        assert_eq!(paths, [PathBuf::from(r"\\server\share\文件夹"), r"D:\My Pictures".into()]);
        assert!(decode(&format!("{HEADER}\n"), &folders()).unwrap().is_empty());
        assert!(decode("# WinRust Quick access v2\n", &folders()).is_err());
    }

    #[test]
    fn a_dragged_pin_lands_in_the_gap_it_was_dropped_in() {
        let list = || -> Vec<PathBuf> { ["a", "b", "c", "d"].map(PathBuf::from).into() };
        let dropped = |from: usize, gap: usize| {
            let mut v = list();
            let moved = reorder(&mut v, from, drop_place(from, gap));
            (v.iter().map(|p| p.to_string_lossy().into_owned()).collect::<String>(), moved)
        };
        assert_eq!(dropped(0, 4), ("bcda".into(), true)); // the first one below the last
        assert_eq!(dropped(3, 0), ("dabc".into(), true)); // the last one above the first
        assert_eq!(dropped(1, 3), ("acbd".into(), true)); // down past one
        assert_eq!(dropped(2, 1), ("acbd".into(), true)); // up past one
        assert_eq!(dropped(1, 1), ("abcd".into(), false)); // the gap above itself
        assert_eq!(dropped(1, 2), ("abcd".into(), false)); // the gap below itself
        let mut v = list();
        assert!(!reorder(&mut v, 9, 0)); // gone meanwhile
        assert!(reorder(&mut v, 0, 99) && v.last() == Some(&PathBuf::from("a"))); // past the end: last
    }
}
