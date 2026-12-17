//! Search history: the files opened from the search results, shown while the search box is empty.
//! One entry per line in %LOCALAPPDATA%\WinRust\search-history.tsv: unix seconds, a TAB, the full path.
//! The file is newest first; entries whose file no longer exists are skipped on read.
use std::{
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub const MAX: usize = 30;

type Entry = (u64, String);

fn history_file() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("WinRust").join("search-history.tsv"))
}

fn read_file(f: &Path) -> Vec<Entry> {
    let Ok(text) = std::fs::read_to_string(f) else { return vec![] };
    let mut out: Vec<Entry> = vec![];
    for line in text.lines() {
        let Some((secs, path)) = line.split_once('\t') else { continue };
        if path.is_empty() || out.iter().any(|(_, p)| p.eq_ignore_ascii_case(path)) {
            continue;
        }
        out.push((secs.parse().unwrap_or(0), path.to_string()));
    }
    out
}

/// Temp file + rename, so a crash never leaves a torn history behind.
fn write_file(f: &Path, list: &[Entry]) {
    let Some(dir) = f.parent() else { return };
    let _ = std::fs::create_dir_all(dir);
    let tmp = f.with_extension("tmp");
    let body: String = list.iter().map(|(t, p)| format!("{t}\t{p}\n")).collect();
    if std::fs::write(&tmp, body).is_ok() {
        let _ = std::fs::rename(&tmp, f);
    }
}

fn remember_in(f: &Path, path: &str) {
    if path.is_empty() {
        return;
    }
    let mut list = read_file(f);
    list.retain(|(_, p)| !p.eq_ignore_ascii_case(path) && Path::new(p).exists());
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    list.insert(0, (now, path.to_string()));
    list.truncate(MAX);
    write_file(f, &list);
}

fn forget_in(f: &Path, path: &str) {
    let mut list = read_file(f);
    let before = list.len();
    list.retain(|(_, p)| !p.eq_ignore_ascii_case(path));
    if list.len() != before {
        write_file(f, &list);
    }
}

fn rename_in(f: &Path, old: &str, new: &str) {
    let mut list = read_file(f);
    let mut changed = false;
    for (_, p) in list.iter_mut().filter(|(_, p)| p.eq_ignore_ascii_case(old)) {
        *p = new.to_string();
        changed = true;
    }
    if changed {
        let mut seen: Vec<String> = Vec::new();
        list.retain(|(_, p)| {
            let dup = seen.iter().any(|s| s.eq_ignore_ascii_case(p));
            if !dup {
                seen.push(p.clone());
            }
            !dup
        });
        write_file(f, &list);
    }
}

/// Paths of recently opened files, newest first; vanished files are left out.
pub fn paths() -> Vec<String> {
    let Some(f) = history_file() else { return vec![] };
    read_file(&f).into_iter().filter(|(_, p)| Path::new(p).exists()).map(|(_, p)| p).take(MAX).collect()
}

/// Moves `path` to the top of the history (no duplicates, any case), at most MAX kept.
pub fn remember(path: &str) {
    if let Some(f) = history_file() {
        remember_in(&f, path);
    }
}

/// Drops a path from the history (its file is gone).
pub fn forget(path: &str) {
    if let Some(f) = history_file() {
        forget_in(&f, path);
    }
}

/// A file renamed inside the card keeps its place in the history under the new name.
pub fn rename(old: &str, new: &str) {
    if let Some(f) = history_file() {
        rename_in(&f, old, new);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rs-recent-test-{name}"));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn reads_newest_first_and_skips_bad_and_duplicate_lines() {
        let d = scratch("read");
        let f = d.join("h.tsv");
        std::fs::write(&f, "100\tC:\\a.txt\n200\tC:\\b.txt\nnot a line\n300\tC:\\A.TXT\n\n400\t\n").unwrap();
        assert_eq!(read_file(&f), vec![(100, r"C:\a.txt".into()), (200, r"C:\b.txt".into())]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn remember_moves_to_top_drops_vanished_and_caps() {
        let d = scratch("remember");
        let f = d.join("h.tsv");
        let (a, b) = (d.join("a.txt"), d.join("b.txt"));
        std::fs::write(&a, "").unwrap();
        std::fs::write(&b, "").unwrap();
        let (sa, sb) = (a.display().to_string(), b.display().to_string());
        remember_in(&f, &sa);
        remember_in(&f, &sb);
        assert_eq!(read_file(&f).iter().map(|e| e.1.clone()).collect::<Vec<_>>(), vec![sb.clone(), sa.clone()]);
        remember_in(&f, &sa);
        assert_eq!(read_file(&f).iter().map(|e| e.1.clone()).collect::<Vec<_>>(), vec![sa.clone(), sb.clone()]);
        std::fs::remove_file(&b).unwrap();
        remember_in(&f, &sa);
        assert_eq!(read_file(&f).iter().map(|e| e.1.clone()).collect::<Vec<_>>(), vec![sa.clone()]);
        for i in 0..60 {
            let p = d.join(format!("x{i}.txt"));
            std::fs::write(&p, "").unwrap();
            remember_in(&f, &p.display().to_string());
        }
        let list = read_file(&f);
        assert_eq!(list.len(), MAX);
        assert!(list[0].1.ends_with("x59.txt"));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn rename_and_forget_update_entries_in_place() {
        let d = scratch("rename");
        let f = d.join("h.tsv");
        write_file(&f, &[(1, r"C:\old.txt".into()), (2, r"C:\keep.txt".into())]);
        rename_in(&f, r"C:\OLD.txt", r"C:\new.txt");
        assert_eq!(read_file(&f), vec![(1, r"C:\new.txt".into()), (2, r"C:\keep.txt".into())]);
        forget_in(&f, r"C:\keep.txt");
        assert_eq!(read_file(&f), vec![(1, r"C:\new.txt".into())]);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
