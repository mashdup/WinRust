//! Client of the rust-search service (rs.exe --serve): one named pipe per indexed drive. Shared by rs, rs-launcher and topbar,
//! so asking for files never needs a new process.
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    thread,
    time::Duration,
};
use windows_sys::Win32::Storage::FileSystem::GetLogicalDrives;

const ERROR_PIPE_BUSY: i32 = 231;
const PIPE_RETRY_ATTEMPTS: usize = 25;
const PIPE_RETRY_DELAY: Duration = Duration::from_millis(5);
const START_MENU: &str = "\\start menu\\programs\\";
const START_MENU_STARTUP: &str = "\\start menu\\programs\\startup\\";
const JUNK: [&str; 6] = [
    "\\winsxs\\",
    "\\windowsapps\\",
    "\\windows\\recent\\",
    "\\windows\\prefetch\\",
    "\\crashdumps\\",
    "\\wer\\reportarchive\\",
];

/// The most a service reads of one query. Exclusions that do not fit are applied to its reply only.
pub const REQUEST_MAX: usize = 4096;

pub fn pipe_name(d: char) -> String {
    format!("\\\\.\\pipe\\rs-search-{d}")
}

/// Letters of all mounted drives. Cheap: no volume is touched, so sleeping disks stay asleep.
pub fn drive_letters() -> Vec<char> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26).filter(|i| mask & (1 << i) != 0).map(|i| (b'A' + i as u8) as char).collect()
}

/// Asks drive `d`'s service. None = no service for that drive (pipe missing).
pub fn ask(d: char, q: &str) -> Option<io::Result<String>> {
    let name = pipe_name(d);
    let mut attempt = 0;
    let mut p = loop {
        match OpenOptions::new().read(true).write(true).open(&name) {
            Ok(p) => break p,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return None,
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) && attempt < PIPE_RETRY_ATTEMPTS => {
                attempt += 1;
                thread::sleep(PIPE_RETRY_DELAY);
            }
            Err(e) => return Some(Err(e)),
        }
    };
    Some((|| {
        p.write_all(q.as_bytes())?;
        let (mut out, mut chunk) = (Vec::new(), [0u8; 1 << 16]);
        loop {
            match p.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => out.extend_from_slice(&chunk[..n]),
                // the server ends its reply by hanging up: BROKEN_PIPE (109) / NOT_CONNECTED (233) is EOF
                Err(e) if matches!(e.raw_os_error(), Some(109 | 233)) => break,
                Err(e) => return Err(e),
            }
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    })())
}

fn has_word_start(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    haystack
        .match_indices(needle)
        .any(|(idx, _)| haystack[..idx].chars().next_back().is_none_or(|c| !c.is_alphanumeric()))
}

fn strip_app_ext(file: &str) -> &str {
    let without_lnk = file.strip_suffix(".lnk").unwrap_or(file);
    without_lnk.strip_suffix(".exe").unwrap_or(without_lnk)
}

fn rank_key(path: &str, full_q: &str, first: &str) -> (u8, u8, u8, usize, usize, String) {
    let l = path.to_lowercase();
    let file = l.rsplit('\\').next().unwrap_or(&l);
    let stem = strip_app_ext(file);

    let tier = if l.ends_with(".lnk") {
        if l.contains(START_MENU) && !l.contains(START_MENU_STARTUP) {
            0
        } else if !l.contains("\\windows\\recent\\") {
            1
        } else {
            3
        }
    } else if l.ends_with(".exe") {
        2
    } else {
        3
    };

    let junk = JUNK.iter().any(|j| l.contains(j)) as u8;

    let rank = if full_q.is_empty() {
        3
    } else if stem == full_q || file == full_q || stem == first || file == first {
        0
    } else if stem.starts_with(full_q) || stem.starts_with(first) {
        1
    } else if has_word_start(stem, full_q) || has_word_start(stem, first) {
        2
    } else {
        3
    };

    (tier, junk, rank, stem.len(), l.len(), l)
}

/// Re-ranks merged cross-drive paths with Start Menu apps and closer name matches first.
pub fn sort_paths(paths: &mut [String], q: &str) {
    let terms: Vec<String> = q.split_whitespace().map(|t| t.to_lowercase()).collect();
    let full_q = terms.join(" ");
    let first = terms.first().map(String::as_str).unwrap_or("");
    paths.sort_by_cached_key(|p| rank_key(p, &full_q, first));
}

/// One line of `%APPDATA%\WinRust\search-exclude.txt`. `D:\Builds` hides that folder and everything in it, `W:` the whole
/// drive; a line without a drive (`node_modules`, `AppData\Local\Temp`) hides files or folders with that name wherever
/// they are. Whole names, no wildcards, any case. Empty lines and lines starting with `#` are skipped.
#[derive(Clone, Debug, PartialEq)]
pub struct Exclude {
    pub drive: Option<char>,
    pub parts: Vec<String>, // lowercase folder names
}

impl Exclude {
    /// `comps`: a path's names below the drive's root, outermost first, as stored (any case).
    pub fn hides(&self, drive: char, comps: &[&str]) -> bool {
        let same = |c: &&str, p: &String| c.eq_ignore_ascii_case(p) || (!c.is_ascii() && c.to_lowercase() == *p);
        match self.drive {
            Some(d) => d == drive.to_ascii_uppercase() && comps.len() >= self.parts.len() && comps.iter().zip(&self.parts).all(|(c, p)| same(c, p)),
            None => comps.windows(self.parts.len()).any(|w| w.iter().zip(&self.parts).all(|(c, p)| same(c, p))),
        }
    }

    /// The whole drive `d`.
    pub fn hides_drive(&self, d: char) -> bool {
        self.drive == Some(d.to_ascii_uppercase()) && self.parts.is_empty()
    }

    /// As it travels in a query: always with a `:` or a leading `\`, which no file name contains.
    fn line(&self) -> String {
        let rest = self.parts.join("\\");
        self.drive.map_or_else(|| format!("\\{rest}"), |d| format!("{d}:\\{rest}"))
    }
}

pub fn parse_excludes(text: &str) -> Vec<Exclude> {
    text.trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|l| {
            let l = l.trim().replace('/', "\\");
            if l.is_empty() || l.starts_with('#') {
                return None;
            }
            let b = l.as_bytes();
            let (drive, rest) = if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' { (Some(b[0].to_ascii_uppercase() as char), &l[2..]) } else { (None, &l[..]) };
            let parts: Vec<String> = rest.split('\\').map(str::trim).filter(|p| !p.is_empty()).map(str::to_lowercase).collect();
            (drive.is_some() || !parts.is_empty()).then_some(Exclude { drive, parts })
        })
        .collect()
}

pub fn exclude_file() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(r"WinRust\search-exclude.txt"))
}

/// The user's exclusions, read on every search: a few lines, and an edit applies at once.
pub fn excludes() -> Vec<Exclude> {
    exclude_file().and_then(|f| fs::read_to_string(f).ok()).map_or_else(Vec::new, |t| parse_excludes(&t))
}

/// A result path (`D:\a\b.txt`) one of the rules hides. Other lines (`... 5 more`) are never hidden.
pub fn hidden(rules: &[Exclude], path: &str) -> bool {
    let mut it = path.split('\\');
    let Some(d) = it.next().and_then(|r| r.strip_suffix(':')).filter(|r| r.len() == 1).and_then(|r| r.chars().next()) else { return false };
    let comps: Vec<&str> = it.filter(|c| !c.is_empty()).collect();
    rules.iter().any(|r| r.hides(d, &comps))
}

/// The query as sent to a service: the typed text, then one exclusion per line (those that fit in `REQUEST_MAX`).
pub fn request(q: &str, rules: &[&Exclude]) -> String {
    let mut out = q.lines().next().unwrap_or("").to_string();
    for r in rules {
        let l = r.line();
        if out.len() + 1 + l.len() > REQUEST_MAX {
            break;
        }
        out.push('\n');
        out.push_str(&l);
    }
    out
}

/// `ask` with the user's exclusions. The service drops excluded paths before it cuts its reply to 100, so a big excluded
/// folder cannot crowd out the rest. A service from before exclusions finds nothing for such a query (a path in the query
/// matches no file name): it is then asked the plain query. Either way the reply is filtered here too. None also for a
/// drive that is excluded as a whole.
pub fn ask_excluding(d: char, q: &str, rules: &[Exclude]) -> Option<io::Result<String>> {
    let mine: Vec<&Exclude> = rules.iter().filter(|r| r.drive.is_none_or(|x| x == d)).collect();
    if mine.is_empty() {
        return ask(d, q);
    }
    if mine.iter().any(|r| r.hides_drive(d)) {
        return None;
    }
    let reply = match ask(d, &request(q, &mine))? {
        Ok(s) if s.is_empty() => ask(d, q)?,
        r => r,
    };
    Some(reply.map(|s| s.lines().filter(|l| !hidden(rules, l)).map(|l| format!("{l}\n")).collect()))
}

/// Results the user pinned from the search card's right-click menu: %APPDATA%\WinRust\search-pins.txt, one path per line.
pub fn pins_file() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(r"WinRust\search-pins.txt"))
}

pub fn pins() -> Vec<String> {
    pins_file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .map(|s| s.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect())
        .unwrap_or_default()
}

pub fn is_pinned(pins: &[String], path: &str) -> bool {
    pins.iter().any(|x| x.eq_ignore_ascii_case(path))
}

/// Pins `path` or, when it is pinned already, unpins it. Returns whether it is pinned now.
pub fn toggle_pin(path: &str) -> io::Result<bool> {
    let f = pins_file().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no APPDATA"))?;
    let mut v = pins();
    let now = match v.iter().position(|x| x.eq_ignore_ascii_case(path)) {
        Some(i) => {
            v.remove(i);
            false
        }
        None => {
            v.push(path.to_string());
            true
        }
    };
    if let Some(dir) = f.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(f, v.join("\n"))?;
    Ok(now)
}

/// Moves the pins whose file name holds every query term (the service's own match rule) to the front of `paths`, best
/// match first, and returns how many there are. A matching pin the services did not return (cut by their 100-row limit,
/// or no service running) is added if `exists` says it is still there. An empty query pins nothing.
pub fn pin_first(paths: &mut Vec<String>, q: &str, pins: &[String], exists: impl Fn(&str) -> bool) -> usize {
    let terms: Vec<String> = q.split_whitespace().map(|t| t.to_lowercase()).collect();
    if terms.is_empty() || pins.is_empty() {
        return 0;
    }
    let mut front: Vec<String> = vec![];
    for pin in pins {
        let l = pin.to_lowercase();
        let file = l.rsplit('\\').next().unwrap_or(&l);
        if !terms.iter().all(|t| file.contains(t.as_str())) || front.iter().any(|f| f.eq_ignore_ascii_case(pin)) {
            continue;
        }
        match paths.iter().position(|p| p.eq_ignore_ascii_case(pin)) {
            Some(i) => front.push(paths.remove(i)),
            None if exists(pin) => front.push(pin.clone()),
            None => {}
        }
    }
    sort_paths(&mut front, q);
    let n = front.len();
    front.append(paths);
    *paths = front;
    n
}

/// Result paths from every drive's service (the "... N more" line dropped), minus what the user excluded, pinned
/// matches first. Empty when no service runs and nothing pinned matches.
pub fn ask_all(q: &str) -> Vec<String> {
    let rules = excludes();
    let mut out: Vec<String> = drive_letters()
        .into_iter()
        .filter_map(|d| ask_excluding(d, q, &rules)?.ok())
        .flat_map(|s| s.lines().filter(|l| !l.is_empty() && !l.starts_with("... ")).map(String::from).collect::<Vec<_>>())
        .collect();
    sort_paths(&mut out, q);
    pin_first(&mut out, q, &pins(), |p| Path::new(p).exists());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_menu_app_on_c_beats_a_drive_results() {
        let mut paths = vec![
            r"A:\Games\wallpaper_engine\bin\edgewallpaper64.exe".to_string(),
            r"A:\Tools\selenium\webdriver\edge".to_string(),
            r"C:\Users\Alice\AppData\Roaming\Microsoft\Windows\Recent\knowledge-notes.pdf.lnk".to_string(),
            r"C:\Users\Alice\Desktop\Microsoft Edge.lnk".to_string(),
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Microsoft Edge.lnk".to_string(),
        ];
        sort_paths(&mut paths, "edge");
        assert_eq!(paths[0], r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Microsoft Edge.lnk");
        assert_eq!(paths[1], r"C:\Users\Alice\Desktop\Microsoft Edge.lnk");
        assert_eq!(paths[2], r"A:\Games\wallpaper_engine\bin\edgewallpaper64.exe");
        assert_eq!(paths[3], r"A:\Tools\selenium\webdriver\edge");
        assert_eq!(paths[4], r"C:\Users\Alice\AppData\Roaming\Microsoft\Windows\Recent\knowledge-notes.pdf.lnk");
    }

    #[test]
    fn startup_and_recent_shortcuts_rank_below_start_menu_apps() {
        let mut paths = vec![
            r"C:\Users\Alice\AppData\Roaming\Microsoft\Windows\Recent\my code.lnk".to_string(),
            r"C:\Users\Alice\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup\Code Helper Auto Start.lnk".to_string(),
            r"D:\Tools\code.exe".to_string(),
            r"C:\Users\Alice\Desktop\Code.lnk".to_string(),
            r"C:\Users\Alice\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Visual Studio Code.lnk".to_string(),
        ];
        sort_paths(&mut paths, "code");
        assert_eq!(paths[0], r"C:\Users\Alice\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Visual Studio Code.lnk");
        assert_eq!(paths[1], r"C:\Users\Alice\Desktop\Code.lnk");
        assert_eq!(paths[2], r"C:\Users\Alice\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup\Code Helper Auto Start.lnk");
        assert_eq!(paths[3], r"D:\Tools\code.exe");
        assert_eq!(paths[4], r"C:\Users\Alice\AppData\Roaming\Microsoft\Windows\Recent\my code.lnk");
    }

    #[test]
    fn word_boundary_beats_midword_substring() {
        let mut code_paths = vec![
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\MySQL\MySQL Command Line Client - Unicode.lnk".to_string(),
            r"C:\Users\Alice\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Visual Studio Code.lnk".to_string(),
        ];
        sort_paths(&mut code_paths, "code");
        assert_eq!(code_paths[0], r"C:\Users\Alice\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Visual Studio Code.lnk");

        let mut edge_paths = vec![
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Knowledge Base.lnk".to_string(),
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Microsoft Edge.lnk".to_string(),
        ];
        sort_paths(&mut edge_paths, "edge");
        assert_eq!(edge_paths[0], r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Microsoft Edge.lnk");
    }

    #[test]
    fn junk_paths_rank_last_within_tier() {
        let mut exes = vec![
            r"C:\Windows\WinSxS\amd64_microsoft-windows-notepad_31bf3856ad364e35\notepad.exe".to_string(),
            r"C:\Windows\System32\notepad.exe".to_string(),
        ];
        sort_paths(&mut exes, "notepad");
        assert_eq!(exes[0], r"C:\Windows\System32\notepad.exe");

        let mut others = vec![
            r"C:\Windows\Prefetch\NOTEPAD.EXE-12345678.pf".to_string(),
            r"D:\notes\notepad.txt".to_string(),
        ];
        sort_paths(&mut others, "notepad");
        assert_eq!(others[0], r"D:\notes\notepad.txt");

        let mut steam_paths = vec![
            r"C:\Users\Alice\Desktop\Steam Launcher.lnk".to_string(),
            r"A:\Games\Steam\steam.exe".to_string(),
            r"C:\Users\Alice\Desktop\steam.exe.lnk".to_string(),
        ];
        sort_paths(&mut steam_paths, "steam");
        assert_eq!(steam_paths[0], r"C:\Users\Alice\Desktop\steam.exe.lnk");
        assert_eq!(steam_paths[1], r"C:\Users\Alice\Desktop\Steam Launcher.lnk");
        assert_eq!(steam_paths[2], r"A:\Games\Steam\steam.exe");
    }

    #[test]
    fn pinned_match_comes_first_and_others_keep_their_order() {
        let pins = vec![r"C:\Program Files\WindowsApps\Microsoft.GamingApp\XboxPcApp.exe".to_string(), r"D:\Tools\notes.exe".to_string()];
        let mut paths = vec![
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Xbox.lnk".to_string(),
            r"C:\Users\Alice\Desktop\Xbox Accessories.lnk".to_string(),
            r"C:\Program Files\WindowsApps\Microsoft.GamingApp\xboxpcapp.exe".to_string(),
        ];
        let n = pin_first(&mut paths, "xbox", &pins, |_| false);
        assert_eq!(n, 1);
        assert_eq!(paths[0], r"C:\Program Files\WindowsApps\Microsoft.GamingApp\xboxpcapp.exe"); // the service's spelling is kept
        assert_eq!(paths[1], r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Xbox.lnk");
        assert_eq!(paths[2], r"C:\Users\Alice\Desktop\Xbox Accessories.lnk");
    }

    #[test]
    fn pin_missing_from_results_is_added_only_if_it_exists() {
        let pins = vec![r"A:\Games\XboxPcApp.exe".to_string()];
        let mut paths = vec![r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Xbox.lnk".to_string()];
        assert_eq!(pin_first(&mut paths, "xbox", &pins, |_| false), 0);
        assert_eq!(paths.len(), 1);
        assert_eq!(pin_first(&mut paths, "xbox", &pins, |_| true), 1);
        assert_eq!(paths[0], r"A:\Games\XboxPcApp.exe");
    }

    #[test]
    fn pin_needs_every_term_in_its_file_name() {
        let pins = vec![r"C:\Xbox\Tools\PcApp.exe".to_string(), r"C:\Games\XboxPcApp.exe".to_string()];
        let mut paths = vec![];
        assert_eq!(pin_first(&mut paths, "xbox", &pins, |_| true), 1); // the folder name does not count
        assert_eq!(paths, vec![r"C:\Games\XboxPcApp.exe".to_string()]);
        let mut paths = vec![];
        assert_eq!(pin_first(&mut paths, "xbox steam", &pins, |_| true), 0);
        assert_eq!(pin_first(&mut paths, "   ", &pins, |_| true), 0);
    }

    #[test]
    fn multi_term_and_unicode_safe() {
        let mut paths = vec![
            r"C:\Users\Alice\Desktop\文档 edge 笔记.txt".to_string(),
            r"C:\Users\Alice\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\测试应用.lnk".to_string(),
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Microsoft Edge Beta.lnk".to_string(),
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Microsoft Edge.lnk".to_string(),
        ];
        sort_paths(&mut paths, "  Microsoft   Edge ");
        assert_eq!(paths[0], r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Microsoft Edge.lnk");
        assert_eq!(paths[1], r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Microsoft Edge Beta.lnk");

        let mut cn = vec![
            r"D:\docs\关于文档edge说明.txt".to_string(),
            r"D:\docs\文档 edge.txt".to_string(),
        ];
        sort_paths(&mut cn, "edge");
        assert_eq!(cn[0], r"D:\docs\文档 edge.txt");
    }

    fn rules(t: &str) -> Vec<Exclude> {
        parse_excludes(t)
    }

    #[test]
    fn exclude_lines_parse() {
        let r = rules("\u{feff}# build output\r\nD:\\Builds\\\r\n\r\n  node_modules \nw:\nAppData/Local/Temp\n\\.git\\\n");
        assert_eq!(r, vec![
            Exclude { drive: Some('D'), parts: vec!["builds".into()] },
            Exclude { drive: None, parts: vec!["node_modules".into()] },
            Exclude { drive: Some('W'), parts: vec![] },
            Exclude { drive: None, parts: vec!["appdata".into(), "local".into(), "temp".into()] },
            Exclude { drive: None, parts: vec![".git".into()] },
        ]);
    }

    #[test]
    fn excluded_folders_hide_what_is_inside_and_nothing_else() {
        let r = rules("D:\\Builds\nnode_modules\nAppData\\Local\\Temp\nW:");
        assert!(hidden(&r, r"D:\Builds\a\package.json"));
        assert!(hidden(&r, r"d:\builds"), "the folder itself");
        assert!(!hidden(&r, r"D:\Builds2\package.json"), "whole names only");
        assert!(!hidden(&r, r"C:\Builds\package.json"), "another drive");
        assert!(hidden(&r, r"C:\src\app\node_modules\x\package.json"));
        assert!(!hidden(&r, r"C:\src\app\node_modules.txt"));
        assert!(hidden(&rules(".env"), r"C:\src\app\.env"), "a file with that name too");
        assert!(hidden(&r, r"C:\Users\Alice\AppData\Local\Temp\x.json"));
        assert!(!hidden(&r, r"C:\Users\Alice\AppData\Local\Programs\x.json"));
        assert!(hidden(&r, r"W:\anything.json"));
        assert!(r[3].hides_drive('w') && !r[0].hides_drive('D'));
        assert!(!hidden(&r, "... 12 more"));
        assert!(hidden(&rules("Ärger"), r"C:\äRGER\x"), "non-ASCII names ignore case too");
    }

    #[test]
    fn exclusions_travel_after_the_query_and_never_match_a_name() {
        let r = rules("D:\\Builds\nnode_modules\nW:");
        let mine: Vec<&Exclude> = r.iter().collect();
        let q = request("report final\nsecond line", &mine);
        assert_eq!(q, "report final\nD:\\builds\n\\node_modules\nW:\\");
        // what a service reads back
        let (terms, rest) = q.split_once('\n').unwrap();
        assert_eq!(terms, "report final");
        assert_eq!(parse_excludes(rest), r);
        // every line has a ':' or a '\\': a service from before exclusions finds no file name with all the words
        assert!(q.lines().skip(1).all(|l| l.contains(':') || l.starts_with('\\')));
        let long: Vec<Exclude> = (0..1000).map(|i| Exclude { drive: None, parts: vec![format!("folder{i}")] }).collect();
        assert!(request("x", &long.iter().collect::<Vec<_>>()).len() <= REQUEST_MAX);
    }
}
