//! rust-explorer: Ctrl+Z — the stack of file operations made through this window that can be undone
//! (rename, new folder / file, delete to the Recycle Bin, and paste when the destination is known).
//! (split out of main.rs; shares its items through `super::*`).

use super::*;
use std::cell::Cell;

const MAX: usize = 64;

#[derive(Clone)]
pub(super) enum UndoAction {
    Rename { from: PathBuf, to: PathBuf }, // undo: to -> from
    Recycle(Vec<recycle::Item>), // undo: put the $R files back where they came from
    Created(PathBuf), // undo: remove a folder / empty file just made
    Move(Vec<(PathBuf, PathBuf)>), // (original, now): undo moves each back
    Copy(Vec<PathBuf>), // top-level items made by paste: undo deletes them
}

struct UndoStack<T> {
    items: Vec<T>,
    blocked: bool,
    generation: u64,
}

enum Take<T> {
    Empty,
    Unsupported,
    Action { index: usize, generation: u64, action: T },
}

impl<T> UndoStack<T> {
    const fn new() -> Self {
        Self { items: Vec::new(), blocked: false, generation: 0 }
    }

    fn record(&mut self, action: T) {
        self.items.push(action);
        if self.items.len() > MAX {
            self.items.remove(0);
        }
    }

    fn record_unsupported(&mut self) {
        self.items.clear();
        self.blocked = true;
        self.generation = self.generation.wrapping_add(1);
    }

    fn take(&mut self) -> Take<T> {
        if let Some(action) = self.items.pop() {
            return Take::Action { index: self.items.len(), generation: self.generation, action };
        }
        if self.blocked {
            self.blocked = false;
            self.items.clear();
            return Take::Unsupported;
        }
        Take::Empty
    }

    fn restore(&mut self, index: usize, generation: u64, action: T) {
        // An unsupported operation finished while this one was executing: it cleared everything, including us.
        if generation != self.generation {
            return;
        }
        self.items.insert(index.min(self.items.len()), action);
        while self.items.len() > MAX {
            self.items.remove(0);
        }
    }
}

thread_local! {
    static STACK: RefCell<UndoStack<UndoAction>> = const { RefCell::new(UndoStack::new()) };
    static UNDOING: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn record(action: UndoAction) {
    STACK.with_borrow_mut(|s| s.record(action));
}

/// An operation we cannot reverse: clear the older history immediately and remember that the next Ctrl+Z
/// should explain why nothing older can be undone.
pub(super) fn record_unsupported() {
    STACK.with_borrow_mut(|s| s.record_unsupported());
}

pub(super) fn record_created(path: &Path) {
    record(UndoAction::Created(path.to_path_buf()));
}

fn rename_action(from: &Path, new: &str) -> Option<UndoAction> {
    from.file_name().is_some_and(|n| n != std::ffi::OsStr::new(new)).then(|| UndoAction::Rename { from: from.to_path_buf(), to: from.with_file_name(new) })
}

pub(super) fn record_rename(from: &Path, new: &str) {
    if let Some(action) = rename_action(from, new) {
        record(action);
    }
}

/// `paths` moved / copied into `dir` by the shell; remembers the destinations when the result is unambiguous
/// (local paths, no name clash: the shell asks about those, so the new name is not known here).
pub(super) fn shell_paste(h: HWND, cut: bool, paths: &[PathBuf], dir: &Path) {
    let plan: Vec<(PathBuf, PathBuf)> = if jobs::clashes(paths, dir) {
        Vec::new()
    } else {
        paths.iter().filter_map(|p| p.file_name().map(|n| (p.clone(), dir.join(n)))).collect()
    };
    match sh::fileop(h, if cut { sh::Op::Move } else { sh::Op::Copy }, paths, &dir.to_path_buf()) {
        sh::Outcome::Done => {
            if plan.len() == paths.len() && plan.iter().all(|(src, dst)| !pins::same_path(src, dst) && fs::symlink_metadata(dst).is_ok()) {
                if cut { record(UndoAction::Move(plan)); }
                else { record(UndoAction::Copy(plan.into_iter().map(|(_, dst)| dst).collect())); }
            } else {
                record_unsupported();
            }
        }
        sh::Outcome::Cancelled => {} // the user cancelled the shell prompt: nothing happened, nothing to record
        sh::Outcome::Failed(_) => {
            // The shell reports its own failure, but it may have completed part of the batch before failing.
            if plan.iter().any(|(src, dst)| fs::symlink_metadata(dst).is_ok() || (cut && fs::symlink_metadata(src).is_err())) {
                record_unsupported();
            }
        }
    }
}

/// Moves items into a folder through the shell and records the undo (drag onto a folder icon, a tab, ...).
pub(super) fn move_to(h: HWND, paths: &[PathBuf], dir: &Path) {
    shell_paste(h, true, paths, dir);
}

/// Delete to the Recycle Bin through the shell. The progress sink reports the recycle-bin items created by this
/// operation, so there is no full "scan every drive before and after" on the UI thread.
pub(super) fn delete_to_bin(h: HWND, paths: &[PathBuf], _dir: &Path) {
    let r = sh::delete_recycle(h, paths);
    if matches!(r.outcome, sh::Outcome::Cancelled) {
        return;
    }
    let mut fresh: Vec<recycle::Item> = r.new_paths.iter().filter_map(|p| recycle::item_for_data(p)).collect();
    if fresh.is_empty() && !r.deleted.is_empty() {
        // Some shell versions do not expose the new recycle-bin item to the sink: look only on the involved volumes.
        fresh = recycle::list_for(&r.deleted);
    }
    if !fresh.is_empty() {
        record(UndoAction::Recycle(fresh));
    } else if !r.deleted.is_empty() || (matches!(r.outcome, sh::Outcome::Done) && paths.iter().any(|p| fs::symlink_metadata(p).is_err())) {
        record_unsupported(); // went somewhere we cannot put back (a phone, a permanent delete)
    }
}

/// Removes a folder / empty file made by New folder / New text document, never anything that has been filled in
/// or replaced by a link since.
fn remove_created(path: &Path) -> Result<(), String> {
    let md = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let kind = md.file_type();
    if kind.is_symlink() {
        return Err(tf!("Объект {} теперь является ссылкой и не был удалён", "The item {} is now a link and was not removed", ja: "項目 {} はリンクになったため削除されませんでした", pt: "O item {} agora é um link e não foi removido", zh: "项目 {} 现在是一个链接，因此未删除", es: "El elemento {} ahora es un vínculo y no se eliminó", de: "Das Element {} ist jetzt eine Verknüpfung und wurde nicht entfernt", fr: "L’élément {} est maintenant un lien et n’a pas été supprimé", tr: "{} artık bir bağlantı olduğu için kaldırılmadı", tw: "項目 {} 現在是連結，因此未刪除", ko: "항목 {}이(가) 이제 링크이므로 삭제하지 않았습니다", path.display()));
    }
    if kind.is_dir() {
        let empty = fs::read_dir(path).map_err(|e| format!("{}: {e}", path.display()))?.next().is_none();
        if !empty { return Err(tf!("Папка {} не пуста", "The folder {} is not empty", ja: "フォルダー {} は空ではありません", pt: "A pasta {} não está vazia", zh: "文件夹 {} 不为空", es: "La carpeta {} no está vacía", de: "Der Ordner {} ist nicht leer", fr: "Le dossier {} n’est pas vide", tr: "{} klasörü boş değil", tw: "資料夾 {} 不是空的", ko: "{} 폴더가 비어 있지 않습니다", path.display())); }
        fs::remove_dir(path).map_err(|e| format!("{}: {e}", path.display()))
    } else if kind.is_file() {
        if md.len() != 0 { return Err(tf!("Файл {} был изменён", "The file {} has been changed", ja: "ファイル {} は変更されています", pt: "O arquivo {} foi alterado", zh: "文件 {} 已被修改", es: "El archivo {} ha cambiado", de: "Die Datei {} wurde geändert", fr: "Le fichier {} a été modifié", tr: "{} dosyası değiştirildi", tw: "檔案 {} 已被修改", ko: "{} 파일이 변경되었습니다", path.display())); }
        fs::remove_file(path).map_err(|e| format!("{}: {e}", path.display()))
    } else {
        Err(tf!("Объект {} больше не является обычным файлом или папкой", "The item {} is no longer a regular file or folder", ja: "項目 {} は通常のファイルまたはフォルダーではなくなりました", pt: "O item {} não é mais um arquivo ou pasta comum", zh: "项目 {} 不再是普通文件或文件夹", es: "El elemento {} ya no es un archivo o carpeta normal", de: "Das Element {} ist kein normaler Datei- oder Ordner mehr", fr: "L’élément {} n’est plus un fichier ou dossier ordinaire", tr: "{} artık normal bir dosya veya klasör değil", tw: "項目 {} 不再是普通檔案或資料夾", ko: "항목 {}이(가) 더 이상 일반 파일이나 폴더가 아닙니다", path.display()))
    }
}

/// Same-volume undo move without MOVEFILE_REPLACE_EXISTING: a file that appeared at the destination must never be overwritten.
fn move_no_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    let ok = unsafe { MoveFileExW(wide(from).as_ptr(), wide(to).as_ptr(), 0) };
    if ok != 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

enum MoveOne {
    Done,
    Cancelled,
    Failed(String),
}

fn move_back_one(h: HWND, orig: &Path, cur: &Path) -> MoveOne {
    if fs::symlink_metadata(orig).is_ok() {
        return MoveOne::Failed(tf!("Уже существует: {}", "Already exists: {}", ja: "既に存在します: {}", pt: "Já existe: {}", zh: "已存在：{}", es: "Ya existe: {}", de: "Bereits vorhanden: {}", fr: "Existe déjà : {}", tr: "Zaten var: {}", tw: "已存在：{}", ko: "이미 있습니다: {}", orig.display()));
    }
    if fs::symlink_metadata(cur).is_err() {
        return MoveOne::Failed(tf!("Перемещённый объект не найден: {}", "The moved item is no longer there: {}", ja: "移動した項目はもうありません: {}", pt: "O item movido não está mais lá: {}", zh: "找不到被移动的项目：{}", es: "El elemento movido ya no está ahí: {}", de: "Das verschobene Element ist nicht mehr vorhanden: {}", fr: "L’élément déplacé n’est plus là : {}", tr: "Taşınan öğe artık orada değil: {}", tw: "找不到被移動的項目：{}", ko: "이동한 항목이 더 이상 없습니다: {}", cur.display()));
    }
    let Some(parent) = orig.parent() else { return MoveOne::Failed(orig.display().to_string()); };
    if let Err(e) = fs::create_dir_all(parent) {
        return MoveOne::Failed(format!("{}: {e}", parent.display()));
    }
    if jobs::same_volume(cur, orig) {
        match move_no_replace(cur, orig) {
            Ok(()) => MoveOne::Done,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => MoveOne::Failed(tf!("Уже существует: {}", "Already exists: {}", ja: "既に存在します: {}", pt: "Já existe: {}", zh: "已存在：{}", es: "Ya existe: {}", de: "Bereits vorhanden: {}", fr: "Existe déjà : {}", tr: "Zaten var: {}", tw: "已存在：{}", ko: "이미 있습니다: {}", orig.display())),
            Err(e) => MoveOne::Failed(format!("{}: {e}", orig.display())),
        }
    } else {
        // Shell move with the exact destination name: no intermediate "cur_name" that could collide in `parent`.
        match sh::move_as(h, cur, orig) {
            sh::Outcome::Done => MoveOne::Done,
            sh::Outcome::Cancelled => MoveOne::Cancelled,
            sh::Outcome::Failed(e) => MoveOne::Failed(e),
        }
    }
}

fn move_back(h: HWND, pairs: &[(PathBuf, PathBuf)]) -> UndoOutcome {
    let mut remaining = Vec::new();
    let mut errors = Vec::new();
    for (i, (orig, cur)) in pairs.iter().enumerate() {
        match move_back_one(h, orig, cur) {
            MoveOne::Done => {}
            MoveOne::Cancelled => {
                remaining.extend_from_slice(&pairs[i..]);
                return UndoOutcome { remaining: Some(UndoAction::Move(remaining)), error: None };
            }
            MoveOne::Failed(e) => {
                errors.push(e);
                remaining.push((orig.clone(), cur.clone()));
            }
        }
    }
    if remaining.is_empty() {
        UndoOutcome { remaining: None, error: None }
    } else {
        UndoOutcome { remaining: Some(UndoAction::Move(remaining)), error: Some(tf!("Не удалось переместить обратно:\n{}", "Couldn't move back:\n{}", ja: "元に戻せませんでした:\n{}", pt: "Não foi possível mover de volta:\n{}", zh: "无法移回：\n{}", es: "No se pudo mover de vuelta:\n{}", de: "Konnte nicht zurückverschoben werden:\n{}", fr: "Impossible de remettre en place :\n{}", tr: "Geri taşınamadı:\n{}", tw: "無法移回：\n{}", ko: "다시 이동할 수 없습니다:\n{}", errors.join("\n"))) }
    }
}

struct UndoOutcome {
    remaining: Option<UndoAction>,
    error: Option<String>,
}

fn done() -> UndoOutcome { UndoOutcome { remaining: None, error: None } }
fn failed(remaining: UndoAction, error: String) -> UndoOutcome { UndoOutcome { remaining: Some(remaining), error: Some(error) } }

fn perform(h: HWND, action: &UndoAction) -> UndoOutcome {
    match action {
        UndoAction::Rename { from, to } => {
            let name = match from.file_name() {
                Some(n) => n.to_string_lossy().into_owned(),
                None => return failed(action.clone(), from.display().to_string()),
            };
            if fs::symlink_metadata(to).is_err() {
                return failed(action.clone(), tf!("Не найдено: {}", "Not found: {}", ja: "見つかりません: {}", pt: "Não encontrado: {}", zh: "找不到：{}", es: "No encontrado: {}", de: "Nicht gefunden: {}", fr: "Introuvable : {}", tr: "Bulunamadı: {}", tw: "找不到：{}", ko: "찾을 수 없습니다: {}", to.display()));
            }
            match sh::rename(h, to, &name) {
                sh::Outcome::Done => done(),
                sh::Outcome::Cancelled => UndoOutcome { remaining: Some(action.clone()), error: None },
                sh::Outcome::Failed(e) => failed(action.clone(), e),
            }
        }
        UndoAction::Recycle(items) => {
            let mut remaining = Vec::new();
            let mut failed_text = Vec::new();
            for it in items {
                if let Err(e) = recycle::restore(it) {
                    failed_text.push(format!("{}: {e}", it.orig.display()));
                    remaining.push(it.clone());
                }
            }
            if remaining.is_empty() {
                done()
            } else {
                failed(UndoAction::Recycle(remaining), tf!("Не удалось восстановить:\n{}", "Couldn't restore:\n{}", ja: "元に戻せませんでした:\n{}", pt: "Não foi possível restaurar:\n{}", zh: "无法还原：\n{}", es: "No se pudo restaurar:\n{}", de: "Konnte nicht wiederhergestellt werden:\n{}", fr: "Impossible de restaurer :\n{}", tr: "Geri yüklenemedi:\n{}", tw: "無法還原：\n{}", ko: "복원할 수 없습니다:\n{}", failed_text.join("\n")))
            }
        }
        UndoAction::Created(path) => match remove_created(path) {
            Ok(()) => done(),
            Err(e) => failed(action.clone(), e),
        },
        UndoAction::Move(pairs) => move_back(h, pairs),
        UndoAction::Copy(created) => {
            let existing: Vec<PathBuf> = created.iter().filter(|p| fs::symlink_metadata(p).is_ok()).cloned().collect();
            if existing.is_empty() { return done(); }
            let unused = PathBuf::new();
            let outcome = sh::fileop(h, sh::Op::Delete, &existing, &unused);
            let still: Vec<PathBuf> = existing.into_iter().filter(|p| fs::symlink_metadata(p).is_ok()).collect();
            if still.is_empty() {
                done()
            } else {
                let error = match outcome { sh::Outcome::Done => None, sh::Outcome::Cancelled => None, sh::Outcome::Failed(e) => Some(e) };
                UndoOutcome { remaining: Some(UndoAction::Copy(still)), error }
            }
        }
    }
}

fn unsupported_text() -> &'static str {
    t!("Это действие нельзя отменить", "This action can't be undone", ja: "この操作は元に戻せません", pt: "Esta ação não pode ser desfeita", zh: "此操作无法撤销", es: "Esta acción no se puede deshacer", de: "Diese Aktion kann nicht rückgängig gemacht werden", fr: "Cette action ne peut pas être annulée", tr: "Bu işlem geri alınamaz", tw: "此操作無法復原", ko: "이 작업은 실행 취소할 수 없습니다")
}

fn wait_text() -> &'static str {
    t!("Дождитесь окончания текущей операции", "Wait for the current file operation to finish", ja: "現在のファイル操作が終わるまでお待ちください", pt: "Aguarde o término da operação de arquivo atual", zh: "请等待当前文件操作完成", es: "Espere a que termine la operación de archivo actual", de: "Warten Sie, bis der aktuelle Dateivorgang beendet ist", fr: "Attendez la fin de l’opération de fichier en cours", tr: "Mevcut dosya işleminin bitmesini bekleyin", tw: "請等待目前的檔案操作完成", ko: "현재 파일 작업이 끝날 때까지 기다리세요")
}

/// Ctrl+Z: undo the last operation recorded by this window.
pub(super) fn undo_last(h: HWND) {
    if jobs::busy() {
        warn(h, wait_text());
        return;
    }
    if UNDOING.replace(true) {
        return;
    }
    match STACK.with_borrow_mut(|s| s.take()) {
        Take::Empty => {}
        Take::Unsupported => {
            STACK.with_borrow_mut(|s| s.items.clear()); // an unsupported operation cleared the history already
            warn(h, unsupported_text());
        }
        Take::Action { index, generation, action } => {
            let outcome = perform(h, &action);
            if let Some(remaining) = outcome.remaining {
                // Newer jobs may have finished while the Shell pumped messages: keep it at its old position, not on top.
                STACK.with_borrow_mut(|s| s.restore(index, generation, remaining));
            }
            if let Some(text) = outcome.error {
                warn(h, &text);
            }
            reload(h);
        }
    }
    UNDOING.set(false);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack_of(values: &[i32]) -> UndoStack<i32> {
        let mut stack = UndoStack::new();
        for &v in values { stack.record(v); }
        stack
    }

    #[test]
    fn stack_keeps_the_newest_64_entries() {
        let stack = stack_of(&(0..65).collect::<Vec<_>>());
        assert_eq!(stack.items.len(), MAX);
        assert_eq!(stack.items[0], 1);
        assert_eq!(*stack.items.last().unwrap(), 64);
    }

    #[test]
    fn unsupported_clears_older_history_and_prompts_once() {
        let mut stack = stack_of(&[1, 2]);
        stack.record_unsupported();
        assert!(stack.items.is_empty() && stack.blocked);

        // Supported work done after the barrier is still undoable.
        stack.record(3);
        assert!(matches!(stack.take(), Take::Action { action: 3, .. }));
        assert!(matches!(stack.take(), Take::Unsupported));
        assert!(matches!(stack.take(), Take::Empty));
        assert!(stack.items.is_empty() && !stack.blocked);
    }

    #[test]
    fn a_failed_undo_is_put_back_below_a_newer_action() {
        let mut stack = stack_of(&[1, 2]);
        let Take::Action { index, generation, action } = stack.take() else { panic!("expected action") };
        assert_eq!((index, action), (1, 2));
        stack.record(3); // finished while the Shell pumped messages
        stack.restore(index, generation, 22);
        assert_eq!(stack.items, [1, 22, 3]);

        let mut popped = Vec::new();
        while let Take::Action { action, .. } = stack.take() { popped.push(action); }
        assert_eq!(popped, [3, 22, 1]);
    }

    #[test]
    fn an_unsupported_operation_during_undo_discards_the_failed_action() {
        let mut stack = stack_of(&[1, 2]);
        let Take::Action { index, generation, .. } = stack.take() else { panic!("expected action") };
        stack.record_unsupported();
        stack.restore(index, generation, 2);
        assert!(stack.items.is_empty() && stack.blocked);
        assert!(matches!(stack.take(), Take::Unsupported));
    }

    #[test]
    fn rename_to_the_same_name_is_not_recorded() {
        assert!(rename_action(Path::new(r"C:\a\b.txt"), "b.txt").is_none());
        assert!(rename_action(Path::new(r"C:\a\b.txt"), "c.txt").is_some());
    }

    #[test]
    fn paths_compare_with_unicode_case_folding() {
        assert!(pins::same_path(Path::new(r"C:\A\файл"), Path::new(r"c:\a\ФАЙЛ")));
        assert!(!pins::same_path(Path::new(r"C:\a"), Path::new(r"C:\b")));
    }

    #[test]
    fn created_is_removed_only_while_empty() {
        let d = std::env::temp_dir().join(format!("rx-undo-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let dir = d.join("new folder");
        fs::create_dir(&dir).unwrap();
        assert!(remove_created(&dir).is_ok() && !dir.exists());
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("kept.txt"), "x").unwrap();
        assert!(remove_created(&dir).is_err() && dir.exists());
        let file = d.join("new.txt");
        fs::write(&file, "").unwrap();
        assert!(remove_created(&file).is_ok() && !file.exists());
        fs::write(&file, "text").unwrap();
        assert!(remove_created(&file).is_err() && file.exists());
        let target = d.join("target.txt");
        fs::write(&target, "").unwrap();
        let link = d.join("new-link.txt");
        let linked = std::os::windows::fs::symlink_file(&target, &link).is_ok();
        if linked {
            assert!(remove_created(&link).is_err() && fs::symlink_metadata(&link).is_ok());
        }
        let _ = fs::remove_dir_all(&d);
    }
}
