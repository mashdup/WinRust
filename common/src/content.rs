//! Search inside files without an index: `text:<phrase> [*.ext ...] [C:\folder]`. The rust-search service names the
//! candidate files from its MFT index; this process reads them itself, with the user's own rights (the service runs as
//! SYSTEM and must never read a file on a user's behalf).
use crate::{
    extract,
    search::{self, Exclude, parse_excludes},
};
use std::{
    collections::HashMap,
    fs,
    os::windows::fs::MetadataExt,
    path::PathBuf,
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
};

pub const PREFIX: &str = "text:";
/// First byte of a "list the files" request to the service, and of its reply's first line.
pub const LIST: char = '\u{2}';
const LIMIT: usize = 100;
// shortcut: bigger files are skipped (logs, dumps); stream them if that ever matters.
const MAX_SIZE: u64 = 16 << 20;
// OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS: reading a cloud placeholder would download it
const IN_CLOUD: u32 = 0x1000 | 0x40000 | 0x400000;
const EXTS: &str = "txt,md,log,csv,tsv,json,xml,yaml,yml,toml,ini,cfg,conf,env,html,htm,css,scss,js,mjs,ts,jsx,tsx,vue,svelte,rs,c,h,cpp,hpp,cc,cs,java,kt,py,go,rb,php,swift,lua,sql,sh,ps1,psm1,bat,cmd,reg,rhai,tex,srt,gradle,properties,pdf,doc,docx,xls,xlsx,ppt,pptx";

#[derive(Debug, PartialEq)]
pub struct Query {
    pub phrase: String, // lowercase
    pub exts: String,   // lowercase, comma separated
    pub folder: Option<String>,
}

/// None: not a content search, or no phrase yet. A folder (`C:\...`) takes the rest of the line, so it may hold spaces.
pub fn parse(q: &str) -> Option<Query> {
    let mut rest = q.trim().strip_prefix(PREFIX)?.trim();
    let mut folder = None;
    if let Some(i) = rest.match_indices(":\\").map(|(i, _)| i).find_map(|i| {
        let start = i.checked_sub(1)?;
        (rest.as_bytes()[start].is_ascii_alphabetic() && (start == 0 || rest.as_bytes()[start - 1] == b' ')).then_some(start)
    }) {
        folder = Some(rest[i..].trim_end_matches('\\').to_string());
        rest = rest[..i].trim_end();
    }
    let mut exts = vec![];
    while let Some(e) = rest.rsplit(' ').next().and_then(|w| w.strip_prefix("*.")) {
        exts.push(e.to_lowercase());
        rest = rest[..rest.len() - e.len() - 2].trim_end();
    }
    (!rest.is_empty()).then(|| Query { phrase: rest.to_lowercase(), exts: if exts.is_empty() { EXTS.into() } else { exts.join(",") }, folder })
}

/// One copy for the process: loaded by the first search, written by one thread at a time, dropped by `release`.
static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);

/// Saves what was learned and frees the memory (the search card closed). In a thread: the file is large.
pub fn release() {
    std::thread::spawn(|| {
        let mut c = CACHE.lock().unwrap();
        c.save();
        *c = Cache::default();
    });
}

/// Up to 100 files holding the phrase, recently changed files first (the list only grows while it runs). None: there is no service to list files (or it is too old).
/// `alive` turning false (the user typed on) stops the reading; `found` gets the hits so far after each new one.
pub fn search(query: &Query, alive: impl Fn() -> bool + Sync, found: impl Fn(&[String]) + Sync) -> Option<Vec<String>> {
    let folder = query.folder.clone().or_else(|| std::env::var("USERPROFILE").ok())?;
    let drive = folder.chars().next()?.to_ascii_uppercase();
    let mut rules = search::excludes();
    // the profile's AppData is caches; a folder the user names is searched as asked
    rules.extend(parse_excludes(if query.folder.is_some() { ".git\nnode_modules" } else { ".git\nnode_modules\nAppData" }));
    let mine: Vec<&Exclude> = rules.iter().filter(|r| r.drive.is_none_or(|d| d == drive)).collect();
    if mine.iter().any(|r| r.hides_drive(drive)) {
        return Some(vec![]);
    }
    let head = format!("{LIST}{folder}{LIST}{}", query.exts);
    let reply = search::ask(drive, &search::request(&head, &mine))?.ok()?;
    let mut lines = reply.lines();
    if lines.next() != Some("\u{2}ok") {
        return None;
    }
    let files: Vec<&str> = lines.filter(|p| !search::hidden(&rules, p)).collect();
    let files = newest_first(&files, &alive);
    if !alive() {
        return Some(vec![]); // typed past: do not load the cache for nothing
    }
    {
        let mut c = CACHE.lock().unwrap();
        if !c.loaded {
            *c = Cache::load();
        }
    }
    let hits = grep(&files, &query.phrase, &CACHE, &alive, found);
    if alive() {
        CACHE.lock().unwrap().save(); // a search that was typed past leaves it to the next one, or to `release`
    }
    Some(hits)
}

struct File<'a> {
    path: &'a str,
    stamp: (u64, u64), // last write, size
}

/// The files worth reading (there, not huge, not only in the cloud), most recently changed first.
fn newest_first<'a>(paths: &[&'a str], alive: &(impl Fn() -> bool + Sync)) -> Vec<File<'a>> {
    let (next, out) = (AtomicUsize::new(0), Mutex::new(Vec::with_capacity(paths.len())));
    each_thread(|| {
        while alive() {
            let Some(&path) = paths.get(next.fetch_add(1, Relaxed)) else { break };
            let Ok(m) = fs::metadata(path) else { continue };
            let office = [".pdf", ".docx", ".xlsx", ".pptx"].iter().any(|e| path.len() > e.len() && path.as_bytes()[path.len() - e.len()..].eq_ignore_ascii_case(e.as_bytes()));
            if m.is_file() && m.len() <= MAX_SIZE * if office { 4 } else { 1 } && m.file_attributes() & IN_CLOUD == 0 {
                out.lock().unwrap().push(File { path, stamp: (m.last_write_time(), m.len()) });
            }
        }
    });
    let mut out = out.into_inner().unwrap();
    out.sort_unstable_by(|a, b| b.stamp.0.cmp(&a.stamp.0).then(a.path.cmp(b.path)));
    out
}

fn each_thread(f: impl Fn() + Sync) {
    // more threads than cores: they mostly wait for the disk
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get() * 2).min(32);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(&f);
        }
    });
}

/// A file the cache rules out is not even opened.
fn grep(files: &[File], phrase: &str, cache: &Mutex<Cache>, alive: impl Fn() -> bool + Sync, found: impl Fn(&[String]) + Sync) -> Vec<String> {
    let (next, hits) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    each_thread(|| {
        while alive() && hits.lock().unwrap().len() < LIMIT {
            let Some(f) = files.get(next.fetch_add(1, Relaxed)) else { break };
            let known = cache.lock().unwrap().may_hold(f.path, f.stamp, phrase);
            if known == Some(false) {
                continue;
            }
            let Some(text) = extract::text(f.path) else { continue };
            if known.is_none() {
                let bloom = bloom(&text);
                cache.lock().unwrap().put(f.path, f.stamp, bloom);
            }
            if text.contains(phrase) {
                let mut h = hits.lock().unwrap();
                h.push(f.path.to_string());
                found(&h);
            }
        }
    });
    let mut out = hits.into_inner().unwrap();
    out.truncate(LIMIT);
    out
}

/// Which three-byte sequences a text holds, one bit each: about 4 bits per different sequence, so some false yes and
/// never a false no.
fn bloom(text: &str) -> Vec<u8> {
    if text.len() < 3 {
        return vec![];
    }
    let mut b = vec![0u8; BLOOM_MAX];
    for t in text.as_bytes().windows(3) {
        let (byte, bit) = slot(t, b.len());
        b[byte] |= bit;
    }
    // the set bits count the different sequences; OR-ing the halves together keeps every bit where slot() looks for it
    let used: u32 = b.iter().map(|x| x.count_ones()).sum();
    let len = (used as usize / 2).next_power_of_two().clamp(16, BLOOM_MAX);
    let mut small = vec![0u8; len];
    for (i, x) in b.iter().enumerate() {
        small[i % len] |= x;
    }
    small
}

fn slot(t: &[u8], len: usize) -> (usize, u8) {
    let h = (u32::from_le_bytes([t[0], t[1], t[2], 0]).wrapping_mul(0x9E37_79B1) >> 8) as usize & (len * 8 - 1);
    (h / 8, 1 << (h % 8))
}

const BLOOM_MAX: usize = 4 << 10;
const MAGIC: &[u8; 8] = b"RSTXT001";
// shortcut: entries of deleted files stay; the whole cache starts over past this size.
const CACHE_MAX: u64 = 512 << 20;

/// What earlier searches learned about each file, so a file that cannot hold the phrase is not opened again.
/// %LOCALAPPDATA%\rs-search\content.bin, written only after a search: nothing runs in the background.
#[derive(Default)]
struct Cache {
    files: HashMap<String, ((u64, u64), Vec<u8>)>,
    dirty: bool,
    loaded: bool, // holds what is on disk: only then may it be written back
}

impl Cache {
    /// None: unknown or changed since. An empty bloom is a file without text.
    fn may_hold(&self, path: &str, stamp: (u64, u64), phrase: &str) -> Option<bool> {
        let (at, b) = self.files.get(path)?;
        (*at == stamp).then(|| !b.is_empty() && phrase.as_bytes().windows(3).all(|t| {
            let (byte, bit) = slot(t, b.len());
            b[byte] & bit != 0
        }))
    }

    fn put(&mut self, path: &str, stamp: (u64, u64), bloom: Vec<u8>) {
        self.files.insert(path.to_string(), (stamp, bloom));
        self.dirty = true;
    }

    fn to_bytes(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        for (path, ((time, size), b)) in &self.files {
            out.extend((path.len() as u32).to_le_bytes());
            out.extend((b.len() as u32).to_le_bytes());
            out.extend(time.to_le_bytes());
            out.extend(size.to_le_bytes());
            out.extend(path.as_bytes());
            out.extend(b);
        }
        out
    }

    /// A damaged file only loses what follows the damage.
    fn from_bytes(data: &[u8]) -> Cache {
        let mut c = Cache::default();
        let Some(mut d) = data.strip_prefix(MAGIC) else { return c };
        while let Some((head, rest)) = d.split_at_checked(24) {
            let num = |at: usize, n: usize| head[at..at + n].iter().rev().fold(0u64, |v, &b| v << 8 | b as u64);
            let (path, blen) = (num(0, 4) as usize, num(4, 4) as usize);
            let Some((path, rest)) = rest.split_at_checked(path) else { break };
            let Some((b, rest)) = rest.split_at_checked(blen) else { break };
            // slot() needs a power of two
            if !(b.is_empty() || b.len().is_power_of_two()) {
                break;
            }
            c.files.insert(String::from_utf8_lossy(path).into_owned(), ((num(8, 8), num(16, 8)), b.to_vec()));
            d = rest;
        }
        c
    }

    fn file() -> Option<PathBuf> {
        Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"rs-search\content.bin"))
    }

    fn load() -> Cache {
        Cache { loaded: true, ..Self::read() }
    }

    fn read() -> Cache {
        let read = |f: PathBuf| fs::metadata(&f).is_ok_and(|m| m.len() <= CACHE_MAX).then(|| fs::read(f).ok()).flatten();
        Self::file().and_then(read).map_or_else(Cache::default, |d| Self::from_bytes(&d))
    }

    /// Temp file and rename: a crash never leaves a torn cache.
    fn save(&mut self) {
        let (true, Some(f)) = (self.dirty && self.loaded, Self::file()) else { return };
        let tmp = f.with_extension(format!("tmp{}", std::process::id()));
        let _ = f.parent().map(fs::create_dir_all);
        if fs::write(&tmp, self.to_bytes()).is_err() || fs::rename(&tmp, &f).is_err() {
            let _ = fs::remove_file(tmp);
        } else {
            self.dirty = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_splits_phrase_extensions_and_folder() {
        let q = parse(r"text:Hello World *.RS *.md C:\My Projects\").unwrap();
        assert_eq!(q, Query { phrase: "hello world".into(), exts: "md,rs".into(), folder: Some(r"C:\My Projects".into()) });
        assert_eq!(parse("text: todo").unwrap().exts, EXTS);
        assert_eq!(parse("text:"), None);
        assert_eq!(parse("text: *.rs"), None);
        assert_eq!(parse("notes"), None);
    }

    #[test]
    fn grep_reads_newest_first_and_the_cache_skips_the_rest() {
        let dir = std::env::temp_dir().join(format!("winrust-grep-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.txt"), dir.join("b.txt"));
        fs::write(&a, "NEEDLE").unwrap();
        fs::write(&b, "haystack").unwrap();
        let (a, b) = (a.to_str().unwrap(), b.to_str().unwrap());
        let files = newest_first(&[b, a, "C:\\no such file"], &|| true);
        assert_eq!(files.len(), 2);
        let cache = Mutex::new(Cache::default());
        assert_eq!(grep(&files, "needle", &cache, || true, |_| ()), [a]);
        assert!(grep(&files, "needle", &cache, || false, |_| ()).is_empty());
        let c = cache.into_inner().unwrap();
        let stamp = |p: &str| files.iter().find(|f| f.path == p).unwrap().stamp;
        assert_eq!(c.may_hold(a, stamp(a), "needle"), Some(true));
        assert_eq!(c.may_hold(b, stamp(b), "needle"), Some(false));
        assert_eq!(c.may_hold(b, (0, 0), "needle"), None, "a changed file is read again");
        let back = Cache::from_bytes(&c.to_bytes());
        assert_eq!(back.may_hold(b, stamp(b), "hay"), Some(true));
        assert!(Cache::from_bytes(&c.to_bytes()[..20]).files.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }
}
