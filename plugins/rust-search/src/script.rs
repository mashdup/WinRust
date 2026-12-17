//! Script mods (`*.rhai` in %APPDATA%\WinRust\mods\): the WinRust mod language, Rhai with a friendlier syntax on top and
//! a sandboxed API.
//!
//! ```text
//! // name: Battery guard
//! // author: someone
//! // description: warns when the battery runs low
//! // permissions: system
//! every 1.min {
//!     if battery() < 15 { say(`Battery ${battery()}%`) }
//! }
//! hotkey "Win+Shift+D" { copy(now()) }
//! ```
//!
//! Block statements (`hotkey`, `command`, `every`, `at`, `on`, `widget`, `search`, `expand`) are rewritten into plain Rhai
//! calls before compiling (`pre`), so line numbers stay the same. The script's top level runs once when it is loaded and
//! registers its blocks; the blocks run later on worker threads.
//!
//! The sandbox: no programs, no file access beyond the mod's own settings / data / log files, no imports, no eval, a cap
//! on operations. Anything that touches more needs a permission declared in the head comment, which the store shows
//! before installing: `clipboard`, `windows`, `system`, `keyboard`, `net:<host> <host>...`.
use rhai::{AST, Array, Dynamic, Engine, EvalAltResult, FnPtr, Map};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};
use winrust_common::{t, tf};

type Res<T> = Result<T, Box<EvalAltResult>>;

// ---------------------------------------------------------------- the host: what the sandbox may reach

/// A window as scripts see it.
#[derive(Clone, Debug, Default)]
pub struct Win {
    pub hwnd: i64,
    pub title: String,
    pub app: String,
    pub pid: i64,
}

/// The desktop side of the API. rs-launcher implements it on Win32; tests and `--check` use `NullHost`.
pub trait Host: Send + Sync {
    fn open(&self, target: &str);
    fn say(&self, title: &str, text: &str);
    fn copy(&self, text: &str);
    fn paste(&self) -> String;
    fn now(&self) -> String;
    fn windows(&self) -> Vec<Win>;
    fn active(&self) -> Option<Win>;
    /// focus, close, minimize, maximize, restore, snap (side in `arg`), move (`nums` = x, y, w, h)
    fn win_op(&self, hwnd: i64, op: &str, arg: &str, nums: [i64; 4]) -> bool;
    fn cpu(&self) -> f64;
    fn ram(&self) -> f64;
    fn battery(&self) -> i64;
    /// play_pause, next, previous, volume_up, volume_down, mute
    fn media(&self, op: &str);
    fn keys(&self, combo: &str) -> bool;
    fn type_text(&self, text: &str);
    fn fetch(&self, url: &str) -> Option<String>;
}

/// Does nothing: for `--check` and the store's check before installing.
pub struct NullHost;
impl Host for NullHost {
    fn open(&self, _: &str) {}
    fn say(&self, _: &str, _: &str) {}
    fn copy(&self, _: &str) {}
    fn paste(&self) -> String {
        String::new()
    }
    fn now(&self) -> String {
        "2026-01-01 00:00:00".into()
    }
    fn windows(&self) -> Vec<Win> {
        vec![]
    }
    fn active(&self) -> Option<Win> {
        None
    }
    fn win_op(&self, _: i64, _: &str, _: &str, _: [i64; 4]) -> bool {
        false
    }
    fn cpu(&self) -> f64 {
        0.0
    }
    fn ram(&self) -> f64 {
        0.0
    }
    fn battery(&self) -> i64 {
        -1
    }
    fn media(&self, _: &str) {}
    fn keys(&self, _: &str) -> bool {
        false
    }
    fn type_text(&self, _: &str) {}
    fn fetch(&self, _: &str) -> Option<String> {
        None
    }
}

/// What `open()` may open: web pages, Windows settings pages, shell folders, existing folders and documents. Never a
/// program or a script (an .exe, a shortcut, a .bat ...): a script mod must not be able to run code outside the sandbox.
pub fn may_open(t: &str) -> bool {
    let l = t.trim().to_ascii_lowercase();
    if l.starts_with("https://") || l.starts_with("http://") || l.starts_with("ms-settings:") || l.starts_with("shell:") {
        return true;
    }
    const RUNS: &[&str] = &[
        "exe", "com", "bat", "cmd", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "msi", "msp", "scr", "pif", "lnk", "url", "reg", "hta", "cpl", "msc", "jar", "appref-ms", "application", "settingcontent-ms", "library-ms", "search-ms",
    ];
    let p = std::path::Path::new(t.trim());
    p.is_absolute() && (p.is_dir() || (p.is_file() && p.extension().is_some_and(|e| !RUNS.contains(&e.to_string_lossy().to_ascii_lowercase().as_str()))))
}

// ---------------------------------------------------------------- permissions

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Perms {
    pub clipboard: bool,
    pub windows: bool,
    pub system: bool,
    pub keyboard: bool,
    pub net: Vec<String>, // hosts `fetch` may reach
}

/// `// permissions: clipboard, windows, net:api.example.com other.org` from the head comment.
pub fn perms_of(src: &str) -> Perms {
    let mut p = Perms::default();
    let Some(line) = header(src, "permissions") else { return p };
    let mut net = false;
    for w in line.split([',', ' ']).map(str::trim).filter(|w| !w.is_empty()) {
        let w = w.to_ascii_lowercase();
        match w.split_once(':') {
            Some(("net", h)) => {
                net = true;
                if !h.is_empty() {
                    p.net.push(h.to_string());
                }
            }
            _ if w == "clipboard" => p.clipboard = true,
            _ if w == "windows" => p.windows = true,
            _ if w == "system" => p.system = true,
            _ if w == "keyboard" => p.keyboard = true,
            _ if net && w.contains('.') => p.net.push(w), // further hosts after net:
            _ => net = false,
        }
    }
    p
}

impl Perms {
    /// One line per permission, in words, for the store's install dialog.
    pub fn describe(&self) -> Vec<String> {
        let mut v = vec![];
        if self.clipboard {
            v.push(t!("буфер обмена: читать и менять", "clipboard: read and change", ja: "クリップボード: 読み取りと変更", pt: "área de transferência: ler e alterar", zh: "剪贴板：读取和修改", es: "portapapeles: leer y cambiar", de: "Zwischenablage: lesen und ändern", fr: "presse-papiers : lire et modifier", tr: "pano: oku ve değiştir", tw: "剪貼簿：讀取與修改").to_string());
        }
        if self.windows {
            v.push(t!("окна: видеть, переключать, двигать и закрывать", "windows: see, switch, move and close", ja: "ウィンドウ: 表示、切り替え、移動、閉じる", pt: "janelas: ver, alternar, mover e fechar", zh: "窗口：查看、切换、移动和关闭", es: "ventanas: ver, cambiar, mover y cerrar", de: "Fenster: ansehen, wechseln, verschieben und schließen", fr: "fenêtres : afficher, basculer, déplacer et fermer", tr: "pencereler: gör, değiştir, taşı ve kapat", tw: "視窗：檢視、切換、移動與關閉").to_string());
        }
        if self.system {
            v.push(t!("система: процессор, память, батарея, громкость и музыка", "system: CPU, memory, battery, volume and media", ja: "システム: CPU、メモリ、バッテリー、音量、メディア", pt: "sistema: CPU, memória, bateria, volume e mídia", zh: "系统：CPU、内存、电池、音量和媒体", es: "sistema: CPU, memoria, batería, volumen y multimedia", de: "System: CPU, Arbeitsspeicher, Akku, Lautstärke und Medien", fr: "système : processeur, mémoire, batterie, volume et médias", tr: "sistem: CPU, bellek, pil, ses ve medya", tw: "系統：CPU、記憶體、電池、音量與媒體").to_string());
        }
        if self.keyboard {
            v.push(t!("клавиатура: нажимать клавиши и печатать текст, сокращения", "keyboard: press keys and type text, text expansions", ja: "キーボード: キー入力と文字入力、テキスト展開", pt: "teclado: pressionar teclas e digitar texto, expansões", zh: "键盘：按键和输入文字、文本扩展", es: "teclado: pulsar teclas, escribir texto y expansiones de texto", de: "Tastatur: Tasten drücken und Text eingeben, Textkürzel", fr: "clavier : appuyer sur des touches, saisir du texte et développer du texte", tr: "klavye: tuşlara bas, yazı yaz, metin genişlet", tw: "鍵盤：按鍵與輸入文字、文字擴展").to_string());
        }
        if !self.net.is_empty() {
            v.push(tf!("сеть: только {}", "network: only {}", ja: "ネットワーク: {} のみ", pt: "rede: apenas {}", zh: "网络：仅 {}", es: "red: solo {}", de: "Netzwerk: nur {}", fr: "réseau : uniquement {}", tr: "ağ: yalnızca {}", tw: "網路：僅限 {}", self.net.join(", ")));
        }
        v
    }
}

fn need(ok: bool, perm: &str) -> Res<()> {
    if ok {
        Ok(())
    } else {
        Err(tf!("нужно разрешение «{perm}»: добавьте в шапку мода строку // permissions: {perm}", "the permission \"{perm}\" is needed: add // permissions: {perm} to the mod's head comment", ja: "権限「{perm}」が必要です: MOD の先頭コメントに // permissions: {perm} を追加してください", pt: "é preciso a permissão \"{perm}\": adicione // permissions: {perm} ao comentário inicial do mod", zh: "需要权限“{perm}”：在模组开头注释里加上 // permissions: {perm}", es: "hace falta el permiso \"{perm}\": añade // permissions: {perm} al comentario inicial del mod", de: "Die Berechtigung „{perm}“ ist erforderlich: Fügen Sie // permissions: {perm} zum Kopfkommentar des Mods hinzu", fr: "l’autorisation « {perm} » est requise : ajoutez // permissions : {perm} au commentaire d’en-tête du mod", tr: "\"{perm}\" izni gerekiyor: modun başındaki yoruma // permissions: {perm} ekle", tw: "需要「{perm}」權限：請在模組開頭註解加入 // permissions: {perm}").into())
    }
}

/// The host of an https URL, lower case.
fn url_host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit('@').next()?.split(':').next()?;
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

// ---------------------------------------------------------------- the friendlier syntax

const BLOCKS: &[&str] = &["hotkey", "command", "every", "at", "on", "widget", "search", "expand"];

/// Rewrites the block statements into Rhai calls, keeping every newline (so errors point at the right line):
///
///   hotkey "Win+D" { ... }        →  hotkey("Win+D", || { ... });
///   every 5.min { ... }           →  every(5.min, || { ... });
///   on window_opened(w) { ... }   →  on("window_opened", |w| { ... });
///   widget "CPU" 2.sec { ... }    →  widget("CPU", 2.sec, || { ... });
///   search q { ... }              →  search(|q| { ... });
///
/// The plain call form keeps working: a keyword followed by `(` is left alone. Line ends get the `;` Rhai wants between
/// statements (`semicolons`), so a block reads like a list of commands.
pub fn pre(src: &str) -> String {
    rewrite(&semicolons(src))
}

/// Puts `;` at the end of a line that finishes a statement: it ends in a name, a number, `)`, `]` or a string, it is
/// not inside ( ) or [ ], and the next line does not carry on (`.x`, an operator, `else`, `{` ...).
fn semicolons(src: &str) -> String {
    let c: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len() + 32);
    let (mut i, mut depth, mut last) = (0, 0i32, ' ');
    while i < c.len() {
        if let Some(end) = skip_literal(&c, i) {
            out.extend(&c[i..end]);
            if c[i] != '/' {
                last = '"';
            }
            i = end;
            continue;
        }
        let ch = c[i];
        match ch {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            _ => {}
        }
        if ch == '\n' && depth <= 0 && (last.is_alphanumeric() || matches!(last, '_' | ')' | ']' | '"')) {
            // the next thing that is not blank or a comment
            let mut k = i + 1;
            loop {
                k = skip_ws(&c, k);
                match skip_literal(&c, k) {
                    Some(e) if c[k] == '/' => k = e,
                    _ => break,
                }
            }
            let rest: String = c[k..c.len().min(k + 5)].iter().collect();
            let goes_on = k >= c.len() || ".)]}{,+-*/%=<>&|?:".contains(c[k]) || (rest.starts_with("else") && !rest[4..].starts_with(|x: char| x.is_alphanumeric() || x == '_'));
            if !goes_on {
                out.push(';');
            }
        }
        if !ch.is_whitespace() {
            last = ch;
        }
        out.push(ch);
        i += 1;
    }
    out
}

fn rewrite(src: &str) -> String {
    let c: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len() + 64);
    let mut i = 0;
    let mut stmt_start = true;
    while i < c.len() {
        let ch = c[i];
        if let Some(end) = skip_literal(&c, i) {
            out.extend(&c[i..end]);
            stmt_start &= c[i] == '/'; // a comment does not end or start a statement, a string does start an expression
            i = end;
            continue;
        }
        if ch.is_whitespace() {
            out.push(ch);
            i += 1;
            continue;
        }
        if ch.is_alphabetic() || ch == '_' {
            let mut j = i;
            while j < c.len() && (c[j].is_alphanumeric() || c[j] == '_') {
                j += 1;
            }
            let word: String = c[i..j].iter().collect();
            if stmt_start && BLOCKS.contains(&word.as_str()) {
                if let Some((text, next)) = block(&c, &word, j) {
                    out.push_str(&text);
                    i = next;
                    stmt_start = true;
                    continue;
                }
            }
            out.push_str(&word);
            i = j;
            stmt_start = false;
            continue;
        }
        out.push(ch);
        stmt_start = matches!(ch, ';' | '{' | '}');
        i += 1;
    }
    out
}

/// End of a string, character or comment starting at `i`, if one does.
fn skip_literal(c: &[char], i: usize) -> Option<usize> {
    if i >= c.len() {
        return None;
    }
    let at = |k: usize| c.get(k).copied();
    match (c[i], at(i + 1)) {
        ('/', Some('/')) => Some((i..c.len()).find(|&k| c[k] == '\n').unwrap_or(c.len())),
        ('/', Some('*')) => Some((i + 2..c.len().saturating_sub(1)).find(|&k| c[k] == '*' && c[k + 1] == '/').map_or(c.len(), |k| k + 2)),
        (q @ ('"' | '`' | '\''), _) => {
            let mut k = i + 1;
            while k < c.len() && c[k] != q {
                k += if c[k] == '\\' { 2 } else { 1 };
            }
            Some((k + 1).min(c.len()))
        }
        _ => None,
    }
}

fn skip_ws(c: &[char], mut i: usize) -> usize {
    while i < c.len() && c[i].is_whitespace() {
        i += 1;
    }
    i
}

/// The `{` that opens the block (depth 0, outside literals) from `i`, and the `}` that closes it.
fn braces(c: &[char], i: usize) -> Option<(usize, usize)> {
    let mut k = i;
    let mut depth = 0i32;
    let mut open = None;
    while k < c.len() {
        if let Some(end) = skip_literal(c, k) {
            k = end;
            continue;
        }
        match c[k] {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            '{' if open.is_none() && depth == 0 => {
                open = Some(k);
                depth = 1;
                k += 1;
                continue;
            }
            '{' => depth += 1,
            '}' if open.is_some() => {
                depth -= 1;
                if depth == 0 {
                    return Some((open?, k));
                }
            }
            ';' if open.is_none() && depth == 0 => return None,
            _ => {}
        }
        k += 1;
    }
    None
}

fn ident(c: &[char], i: usize) -> Option<(String, usize)> {
    let mut j = i;
    while j < c.len() && (c[j].is_alphanumeric() || c[j] == '_') {
        j += 1;
    }
    (j > i && !c[i].is_ascii_digit()).then(|| (c[i..j].iter().collect(), j))
}

/// One block statement from just after its keyword at `j`: (the rewritten text, where to go on).
fn block(c: &[char], kw: &str, j: usize) -> Option<(String, usize)> {
    let h = skip_ws(c, j);
    if h >= c.len() || matches!(c[h], '(' | '=' | '.' | ';' | ',' | ')') {
        return None; // a call or a variable: not ours
    }
    let (open, close) = braces(c, h)?;
    let head: String = c[h..open].iter().collect();
    let head = head.trim_end();
    let string_first = |head: &str| -> Option<(String, String)> {
        let hc: Vec<char> = head.chars().collect();
        if !matches!(hc.first(), Some('"' | '`')) {
            return None;
        }
        let end = skip_literal(&hc, 0)?;
        Some((hc[..end].iter().collect(), hc[end..].iter().collect::<String>().trim().to_string()))
    };
    let (args, param) = match kw {
        "hotkey" | "command" | "at" | "expand" => {
            let (s, rest) = string_first(head)?;
            rest.is_empty().then_some(())?;
            (s, String::new())
        }
        "every" => (head.to_string(), String::new()),
        "widget" => {
            let (s, rest) = string_first(head)?;
            (if rest.is_empty() { format!("{s}, 5") } else { format!("{s}, {rest}") }, String::new())
        }
        "search" => {
            let hc: Vec<char> = head.chars().collect();
            let (p, end) = ident(&hc, 0)?;
            (end == hc.len()).then_some(())?;
            (String::new(), p)
        }
        "on" => {
            let hc: Vec<char> = head.chars().collect();
            let (ev, e) = ident(&hc, 0)?;
            let e = skip_ws(&hc, e);
            let param = if hc.get(e) == Some(&'(') {
                let inner: String = hc[e + 1..].iter().collect();
                let inner = inner.strip_suffix(')')?.trim().to_string();
                if !inner.is_empty() && ident(&inner.chars().collect::<Vec<_>>(), 0).map(|x| x.1) != Some(inner.chars().count()) {
                    return None;
                }
                inner
            } else if e == hc.len() {
                String::new()
            } else {
                return None;
            };
            (format!("\"{ev}\""), param)
        }
        _ => return None,
    };
    if args.trim().is_empty() && kw != "search" {
        return None;
    }
    let body = rewrite(&c[open + 1..close].iter().collect::<String>());
    let sep = if args.is_empty() { String::new() } else { format!("{args}, ") };
    // the head's own newlines go after the call's opening, so the block's lines keep their numbers
    let nl: String = head.chars().filter(|&x| x == '\n').collect();
    Some((format!("{kw}({sep}|{param}| {{{nl}{body}}});"), close + 1))
}

// ---------------------------------------------------------------- the registry a script fills when it loads

#[derive(Default)]
struct Reg {
    hotkeys: Vec<(String, FnPtr)>,
    commands: Vec<(String, FnPtr)>,
    every: Vec<(f64, FnPtr)>,
    at: Vec<(String, FnPtr)>,
    on: Vec<(String, FnPtr)>,
    widgets: Vec<(String, f64, FnPtr)>,
    search: Vec<FnPtr>,
    expand: Vec<(String, FnPtr)>,
}

/// The events `on` knows, with the permission each needs.
pub const EVENTS: &[(&str, &str)] = &[("window_opened", "windows"), ("window_focused", "windows"), ("battery", "system"), ("clipboard", "clipboard")];

pub struct Script {
    engine: Engine,
    ast: AST,
    pub ctx: Ctx,
    pub name: String,
    pub perms: Perms,
    pub hotkeys: Vec<(String, FnPtr)>,
    pub commands: Vec<(String, FnPtr)>,
    pub every: Vec<(f64, FnPtr)>,
    pub at: Vec<(String, FnPtr)>,
    pub on: Vec<(String, FnPtr)>,
    pub widgets: Vec<(String, f64, FnPtr)>,
    pub search: Vec<FnPtr>,
    pub expand: Vec<(String, FnPtr)>,
}

/// Where a mod keeps its own files: `<dir>\settings\<name>.ini`, `<dir>\data\<name>.txt`, `<dir>\logs\<name>.log`.
#[derive(Clone)]
pub struct Ctx {
    pub name: String,
    pub dir: PathBuf,
}

impl Ctx {
    fn file(&self, kind: &str, ext: &str) -> PathBuf {
        self.dir.join(kind).join(format!("{}.{ext}", self.name))
    }
    pub fn log_file(&self) -> PathBuf {
        self.file("logs", "log")
    }
    pub fn settings_file(&self) -> PathBuf {
        self.file("settings", "ini")
    }
    /// Appends a line to the mod's log (kept under 256 KB: an old half is dropped).
    pub fn log(&self, line: &str) {
        let f = self.log_file();
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let mut old = std::fs::read_to_string(&f).unwrap_or_default();
        if old.len() > 256 * 1024 {
            old = old[old.len() / 2..].to_string();
            if let Some(n) = old.find('\n') {
                old = old[n + 1..].to_string();
            }
        }
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let _ = std::fs::write(&f, format!("{old}[{stamp}] {line}\n"));
    }
}

fn kv_read(f: &std::path::Path) -> Vec<(String, String)> {
    std::fs::read_to_string(f).unwrap_or_default().lines().filter(|l| !l.trim_start().starts_with(['#', ';'])).filter_map(|l| l.split_once('=').map(|(k, v)| (k.trim().to_string(), v.trim().replace("\\n", "\n")))).collect()
}

fn kv_write(f: &std::path::Path, kv: &[(String, String)], head: &str) {
    let _ = std::fs::create_dir_all(f.parent().unwrap());
    let body: String = kv.iter().map(|(k, v)| format!("{k} = {}\n", v.replace('\n', "\\n"))).collect();
    let _ = std::fs::write(f, format!("{head}{body}"));
}

/// `5.min` and friends: seconds.
fn secs(x: &Dynamic) -> Option<f64> {
    x.as_int().map(|i| i as f64).or_else(|_| x.as_float()).ok()
}

fn engine(host: Arc<dyn Host>, ctx: Ctx, perms: Perms, reg: Option<Arc<Mutex<Reg>>>) -> Engine {
    let mut e = Engine::new();
    e.set_max_operations(2_000_000);
    e.set_max_call_levels(48);
    e.set_max_expr_depths(64, 32);
    e.set_max_string_size(1 << 20);
    e.set_max_array_size(100_000);
    e.set_max_map_size(100_000);
    e.disable_symbol("eval");
    {
        let c = ctx.clone();
        e.on_print(move |s| c.log(s));
        let c = ctx.clone();
        e.on_debug(move |s, _, _| c.log(s));
    }
    let p = Arc::new(perms);

    // time units: 5.min, 30.sec, 2.hours
    for (n, m) in [("sec", 1i64), ("secs", 1), ("min", 60), ("mins", 60), ("hour", 3600), ("hours", 3600)] {
        e.register_get(n, move |x: &mut i64| *x * m);
        e.register_get(n, move |x: &mut f64| *x * m as f64);
    }

    // always allowed
    let h = host.clone();
    e.register_fn("open", move |t: &str| -> bool {
        let ok = may_open(t);
        if ok {
            h.open(t);
        }
        ok
    });
    let h = host.clone();
    e.register_fn("say", move |text: &str| h.say("WinRust", text));
    let h = host.clone();
    e.register_fn("say", move |title: &str, text: &str| h.say(title, text));
    let h = host.clone();
    e.register_fn("now", move || h.now());
    let h = host.clone();
    e.register_fn("time", move || h.now().get(11..16).unwrap_or("").to_string());
    let h = host.clone();
    e.register_fn("today", move || h.now().get(..10).unwrap_or("").to_string());
    // settings the user edits (the store's gear opens the file) and the mod's own memory
    {
        let c = ctx.clone();
        e.register_fn("setting", move |key: &str, default: Dynamic| -> String {
            let f = c.settings_file();
            let mut kv = kv_read(&f);
            match kv.iter().find(|(k, _)| k == key) {
                Some((_, v)) => v.clone(),
                None => {
                    let d = default.to_string();
                    kv.push((key.to_string(), d.clone()));
                    kv_write(&f, &kv, &format!("# {}: change the values, the mod reads them the next time it uses them\n", c.name));
                    d
                }
            }
        });
        let c = ctx.clone();
        e.register_fn("save", move |key: &str, value: Dynamic| {
            let f = c.file("data", "txt");
            let mut kv = kv_read(&f);
            kv.retain(|(k, _)| k != key);
            kv.push((key.to_string(), value.to_string()));
            kv_write(&f, &kv, "");
        });
        let c = ctx.clone();
        e.register_fn("load", move |key: &str, default: Dynamic| -> Dynamic {
            kv_read(&c.file("data", "txt")).into_iter().find(|(k, _)| k == key).map_or(default, |(_, v)| v.into())
        });
    }

    // clipboard
    let (h, pp) = (host.clone(), p.clone());
    e.register_fn("copy", move |t: &str| -> Res<()> {
        need(pp.clipboard, "clipboard")?;
        h.copy(t);
        Ok(())
    });
    let (h, pp) = (host.clone(), p.clone());
    e.register_fn("paste", move || -> Res<String> {
        need(pp.clipboard, "clipboard")?;
        Ok(h.paste())
    });

    // windows
    e.register_type_with_name::<Win>("Window");
    e.register_get("title", |w: &mut Win| w.title.clone());
    e.register_get("app", |w: &mut Win| w.app.clone());
    e.register_get("pid", |w: &mut Win| w.pid);
    e.register_fn("to_string", |w: &mut Win| format!("{} ({})", w.title, w.app));
    let (h, pp) = (host.clone(), p.clone());
    e.register_fn("windows", move || -> Res<Array> {
        need(pp.windows, "windows")?;
        Ok(h.windows().into_iter().map(Dynamic::from).collect())
    });
    let (h, pp) = (host.clone(), p.clone());
    e.register_fn("active", move || -> Res<Dynamic> {
        need(pp.windows, "windows")?;
        Ok(h.active().map_or(Dynamic::UNIT, Dynamic::from))
    });
    for op in ["focus", "close", "minimize", "maximize", "restore"] {
        let (h, pp) = (host.clone(), p.clone());
        e.register_fn(op, move |w: &mut Win| -> Res<bool> {
            need(pp.windows, "windows")?;
            Ok(h.win_op(w.hwnd, op, "", [0; 4]))
        });
    }
    let (h, pp) = (host.clone(), p.clone());
    e.register_fn("snap", move |w: &mut Win, side: &str| -> Res<bool> {
        need(pp.windows, "windows")?;
        if !["left", "right", "top", "bottom", "full"].contains(&side) {
            return Err(tf!("snap: неизвестная сторона «{side}» (left, right, top, bottom, full)", "snap: unknown side \"{side}\" (left, right, top, bottom, full)", ja: "snap: 不明な位置「{side}」(left, right, top, bottom, full)", pt: "snap: lado desconhecido \"{side}\" (left, right, top, bottom, full)", zh: "snap：未知位置“{side}”（left、right、top、bottom、full）", es: "snap: lado desconocido \"{side}\" (left, right, top, bottom, full)", de: "snap: unbekannte Seite „{side}“ (left, right, top, bottom, full)", fr: "snap : côté « {side} » inconnu (left, right, top, bottom, full)", tr: "snap: \"{side}\" yönü bilinmiyor (left, right, top, bottom, full)", tw: "snap：未知位置「{side}」（left、right、top、bottom、full）").into());
        }
        Ok(h.win_op(w.hwnd, "snap", side, [0; 4]))
    });
    let (h, pp) = (host.clone(), p.clone());
    e.register_fn("move", move |w: &mut Win, x: i64, y: i64, wd: i64, ht: i64| -> Res<bool> {
        need(pp.windows, "windows")?;
        Ok(h.win_op(w.hwnd, "move", "", [x, y, wd, ht]))
    });

    // system
    for (name, f) in [("cpu", 0u8), ("ram", 1)] {
        let (h, pp) = (host.clone(), p.clone());
        e.register_fn(name, move || -> Res<i64> {
            need(pp.system, "system")?;
            Ok((if f == 0 { h.cpu() } else { h.ram() }).round() as i64)
        });
    }
    let (h, pp) = (host.clone(), p.clone());
    e.register_fn("battery", move || -> Res<i64> {
        need(pp.system, "system")?;
        Ok(h.battery())
    });
    for op in ["play_pause", "next_track", "previous_track", "volume_up", "volume_down", "mute"] {
        let (h, pp) = (host.clone(), p.clone());
        e.register_fn(op, move || -> Res<()> {
            need(pp.system, "system")?;
            h.media(op);
            Ok(())
        });
    }

    // keyboard
    let (h, pp) = (host.clone(), p.clone());
    e.register_fn("keys", move |combo: &str| -> Res<bool> {
        need(pp.keyboard, "keyboard")?;
        Ok(h.keys(combo))
    });
    let (h, pp) = (host.clone(), p.clone());
    e.register_fn("type", move |text: &str| -> Res<()> {
        need(pp.keyboard, "keyboard")?;
        h.type_text(text);
        Ok(())
    });

    // network: only the declared hosts, only https
    let (h, pp) = (host.clone(), p.clone());
    e.register_fn("fetch", move |url: &str| -> Res<String> {
        let host_ok = url_host(url).is_some_and(|u| pp.net.iter().any(|n| n == &u));
        if !host_ok {
            return Err(tf!("fetch: адрес {url} не разрешён: нужен https и хост из строки // permissions: net:...", "fetch: {url} is not allowed: it must be https and its host listed in // permissions: net:...", ja: "fetch: {url} は許可されていません: https で、ホストが // permissions: net:... にある必要があります", pt: "fetch: {url} não é permitido: precisa ser https e o host estar em // permissions: net:...", zh: "fetch：不允许访问 {url}：必须是 https，且主机列在 // permissions: net:... 里", es: "fetch: {url} no está permitida: debe ser https y su host debe figurar en // permissions: net:...", de: "fetch: {url} ist nicht erlaubt: Es muss https sein und der Host in // permissions: net:... aufgeführt sein", fr: "fetch : {url} n’est pas autorisé ; l’URL doit utiliser https et son hôte doit figurer dans // permissions : net :...", tr: "fetch: {url} adresine izin verilmiyor: https olmalı ve sunucusu // permissions: net:... listesinde bulunmalı", tw: "fetch：不允許存取 {url}：必須為 https，且主機列於 // permissions: net:... 中").into());
        }
        h.fetch(url).ok_or_else(|| tf!("fetch: нет ответа от {url}", "fetch: no answer from {url}", ja: "fetch: {url} から応答がありません", pt: "fetch: sem resposta de {url}", zh: "fetch：{url} 没有响应", es: "fetch: sin respuesta de {url}", de: "fetch: keine Antwort von {url}", fr: "fetch : aucune réponse de {url}", tr: "fetch: {url} yanıt vermedi", tw: "fetch：{url} 無回應").into())
    });

    // the blocks register only while loading; called later from a block they do nothing
    let p2 = p.clone();
    let reg2 = reg.clone();
    let add = move |f: &dyn Fn(&mut Reg)| {
        if let Some(r) = &reg2 {
            f(&mut r.lock().unwrap());
        }
    };
    let add = Arc::new(add);
    let a = add.clone();
    e.register_fn("hotkey", move |combo: &str, f: FnPtr| -> Res<()> {
        winrust_common::mods::combo(combo).ok_or_else(|| -> Box<EvalAltResult> { tf!("hotkey: не понимаю сочетание «{combo}» (пример: \"Win+Shift+D\")", "hotkey: cannot read the combo \"{combo}\" (example: \"Win+Shift+D\")", ja: "hotkey: 組み合わせ「{combo}」を解釈できません (例: \"Win+Shift+D\")", pt: "hotkey: não entendi a combinação \"{combo}\" (exemplo: \"Win+Shift+D\")", zh: "hotkey：无法识别组合键“{combo}”（例如 \"Win+Shift+D\"）", es: "hotkey: no se puede leer la combinación \"{combo}\" (ejemplo: \"Win+Shift+D\")", de: "hotkey: Die Tastenkombination „{combo}“ ist nicht lesbar (Beispiel: „Win+Shift+D“)", fr: "hotkey : impossible de lire la combinaison « {combo} » (exemple : « Win+Shift+D »)", tr: "hotkey: \"{combo}\" kısayolu okunamadı (örnek: \"Win+Shift+D\")", tw: "hotkey：無法辨識快速鍵組合「{combo}」（範例：\"Win+Shift+D\"）").into() })?;
        a(&|r| r.hotkeys.push((combo.to_string(), f.clone())));
        Ok(())
    });
    let a = add.clone();
    e.register_fn("command", move |name: &str, f: FnPtr| a(&|r| r.commands.push((name.to_string(), f.clone()))));
    let a = add.clone();
    e.register_fn("every", move |s: Dynamic, f: FnPtr| -> Res<()> {
        let s = secs(&s).filter(|s| *s >= 1.0).ok_or_else(|| -> Box<EvalAltResult> { t!("every: интервал не меньше 1 секунды (пример: every 5.min { ... })", "every: the interval is at least 1 second (example: every 5.min { ... })", ja: "every: 間隔は 1 秒以上です (例: every 5.min { ... })", pt: "every: o intervalo é de pelo menos 1 segundo (exemplo: every 5.min { ... })", zh: "every：间隔至少 1 秒（例如 every 5.min { ... }）", es: "every: el intervalo es de al menos 1 segundo (ejemplo: every 5.min { ... })", de: "every: Das Intervall beträgt mindestens 1 Sekunde (Beispiel: every 5.min { ... })", fr: "every : l’intervalle doit être d’au moins 1 seconde (exemple : every 5.min { ... })", tr: "every: aralık en az 1 saniye olmalı (örnek: every 5.min { ... })", tw: "every：間隔至少需 1 秒（範例：every 5.min { ... }）").into() })?;
        a(&|r| r.every.push((s, f.clone())));
        Ok(())
    });
    let a = add.clone();
    e.register_fn("at", move |hm: &str, f: FnPtr| -> Res<()> {
        let ok = hm.len() == 5 && hm.as_bytes()[2] == b':' && hm[..2].parse::<u8>().is_ok_and(|h| h < 24) && hm[3..].parse::<u8>().is_ok_and(|m| m < 60);
        if !ok {
            return Err(tf!("at: время в виде \"ЧЧ:ММ\", а не «{hm}»", "at: the time is \"HH:MM\", not \"{hm}\"", ja: "at: 時刻は「{hm}」ではなく \"HH:MM\" 形式です", pt: "at: a hora é \"HH:MM\", não \"{hm}\"", zh: "at：时间格式是 \"HH:MM\"，不是“{hm}”", es: "at: la hora va como \"HH:MM\", no \"{hm}\"", de: "at: Die Zeit hat das Format „HH:MM“, nicht „{hm}“", fr: "at : l’heure doit être au format « HH :MM », et non « {hm} »", tr: "at: saat \"HH:MM\" biçiminde olmalı; \"{hm}\" değil", tw: "at：時間格式為 \"HH:MM\"，而非「{hm}」").into());
        }
        a(&|r| r.at.push((hm.to_string(), f.clone())));
        Ok(())
    });
    let (a, pp) = (add.clone(), p2.clone());
    e.register_fn("on", move |ev: &str, f: FnPtr| -> Res<()> {
        let Some((_, perm)) = EVENTS.iter().find(|(n, _)| *n == ev) else {
            let names: Vec<&str> = EVENTS.iter().map(|e| e.0).collect();
            return Err(tf!("on: неизвестное событие «{ev}» (есть: {})", "on: unknown event \"{ev}\" (there are: {})", ja: "on: 不明なイベント「{ev}」(使えるもの: {})", pt: "on: evento desconhecido \"{ev}\" (existem: {})", zh: "on：未知事件“{ev}”（可用：{}）", es: "on: evento desconocido \"{ev}\" (existen: {})", de: "on: unbekanntes Ereignis „{ev}“ (verfügbar: {})", fr: "on : événement « {ev} » inconnu (événements disponibles : {})", tr: "on: \"{ev}\" olayı bilinmiyor (mevcutlar: {})", tw: "on：未知事件「{ev}」（可用事件：{}）", names.join(", ")).into());
        };
        need(match *perm { "windows" => pp.windows, "system" => pp.system, _ => pp.clipboard }, perm)?;
        a(&|r| r.on.push((ev.to_string(), f.clone())));
        Ok(())
    });
    let a = add.clone();
    e.register_fn("widget", move |name: &str, s: Dynamic, f: FnPtr| -> Res<()> {
        let s = secs(&s).filter(|s| *s >= 1.0).unwrap_or(5.0);
        a(&|r| r.widgets.push((name.to_string(), s, f.clone())));
        Ok(())
    });
    let a = add.clone();
    e.register_fn("search", move |f: FnPtr| a(&|r| r.search.push(f.clone())));
    let (a, pp) = (add.clone(), p2.clone());
    e.register_fn("expand", move |trigger: &str, f: FnPtr| -> Res<()> {
        need(pp.keyboard, "keyboard")?;
        if trigger.chars().count() < 2 {
            return Err(t!("expand: сокращение не короче 2 символов", "expand: the trigger is at least 2 characters", ja: "expand: 短縮形は 2 文字以上です", pt: "expand: o gatilho tem pelo menos 2 caracteres", zh: "expand：触发词至少 2 个字符", es: "expand: el disparador tiene al menos 2 caracteres", de: "expand: Das Kürzel hat mindestens 2 Zeichen", fr: "expand : le déclencheur doit comporter au moins 2 caractères", tr: "expand: tetikleyici en az 2 karakter olmalı", tw: "expand：觸發詞至少需 2 個字元").into());
        }
        a(&|r| r.expand.push((trigger.to_string(), f.clone())));
        Ok(())
    });
    e
}

/// Every name a script can call: for "did you mean" in errors.
const API: &[&str] = &[
    "open", "say", "now", "time", "today", "setting", "save", "load", "copy", "paste", "windows", "active", "focus", "close", "minimize", "maximize", "restore", "snap", "move", "cpu", "ram", "battery", "play_pause", "next_track", "previous_track", "volume_up", "volume_down", "mute", "keys", "type", "fetch", "hotkey", "command", "every", "at", "on", "widget", "search", "expand", "print", "parse_json", "to_json",
];

fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            cur.push((prev[j] + usize::from(ca != cb)).min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

/// An error in words: "line 4: unknown function `cpy` — did you mean `copy`?".
pub fn friendly(e: &EvalAltResult) -> String {
    let pos = e.position();
    let line = pos.line().map(|l| tf!("строка {l}: ", "line {l}: ", ja: "{l} 行目: ", pt: "linha {l}: ", zh: "第 {l} 行：", es: "línea {l}:", de: "Zeile {l}: ", fr: "ligne {l} : ", tr: "satır {l}: ", tw: "第 {l} 行：")).unwrap_or_default();
    let msg = match e {
        EvalAltResult::ErrorFunctionNotFound(sig, _) => {
            let name = sig.split([' ', '(']).next().unwrap_or(sig).to_string();
            let near = API.iter().map(|a| (distance(a, &name), *a)).min().filter(|(d, _)| *d <= 2 && *d > 0).map(|(_, a)| a);
            match near {
                Some(a) => tf!("неизвестная функция `{name}` — может быть, `{a}`?", "unknown function `{name}` — did you mean `{a}`?", ja: "不明な関数 `{name}` — `{a}` のことですか?", pt: "função desconhecida `{name}` — você quis dizer `{a}`?", zh: "未知函数 `{name}`——是不是 `{a}`？", es: "función desconocida `{name}`: ¿quisiste decir `{a}`?", de: "unbekannte Funktion `{name}` — meinten Sie `{a}`?", fr: "fonction inconnue `{name}` — vouliez-vous dire `{a}` ?", tr: "`{name}` işlevi bilinmiyor; `{a}` demek istemiş olabilir misin?", tw: "未知函式 `{name}`——您是指 `{a}` 嗎？"),
                None if API.contains(&name.as_str()) => tf!("`{name}` вызвана с неподходящими аргументами", "`{name}` was called with the wrong arguments", ja: "`{name}` の引数が正しくありません", pt: "`{name}` foi chamada com argumentos errados", zh: "`{name}` 的参数不对", es: "`{name}` se llamó con argumentos incorrectos", de: "`{name}` wurde mit falschen Argumenten aufgerufen", fr: "`{name}` a été appelée avec des arguments incorrects", tr: "`{name}` yanlış parametrelerle çağrıldı", tw: "呼叫 `{name}` 的參數錯誤"),
                None => tf!("неизвестная функция `{name}`", "unknown function `{name}`", ja: "不明な関数 `{name}`", pt: "função desconhecida `{name}`", zh: "未知函数 `{name}`", es: "función desconocida `{name}`", de: "unbekannte Funktion `{name}`", fr: "fonction inconnue `{name}`", tr: "`{name}` işlevi bilinmiyor", tw: "未知函式 `{name}`"),
            }
        }
        EvalAltResult::ErrorVariableNotFound(v, _) => tf!("неизвестная переменная `{v}`", "unknown variable `{v}`", ja: "不明な変数 `{v}`", pt: "variável desconhecida `{v}`", zh: "未知变量 `{v}`", es: "variable desconocida `{v}`", de: "unbekannte Variable `{v}`", fr: "variable inconnue `{v}`", tr: "`{v}` değişkeni bilinmiyor", tw: "未知變數 `{v}`"),
        EvalAltResult::ErrorTooManyOperations(_) => t!("мод работает слишком долго (бесконечный цикл?) и остановлен", "the mod ran too long (an endless loop?) and was stopped", ja: "MOD の実行が長すぎるため停止しました (無限ループ?)", pt: "o mod rodou tempo demais (um loop infinito?) e foi parado", zh: "模组运行太久（死循环？），已停止", es: "el mod tardó demasiado (¿un bucle infinito?) y se detuvo", de: "Der Mod lief zu lange (Endlosschleife?) und wurde angehalten", fr: "le mod a pris trop de temps (boucle infinie ?) et a été interrompu", tr: "Mod çok uzun çalıştı (sonsuz döngü mü?) ve durduruldu", tw: "模組執行過久（無窮迴圈？），已停止執行").to_string(),
        EvalAltResult::ErrorRuntime(v, _) => v.to_string(),
        EvalAltResult::ErrorInFunctionCall(_, _, inner, _) => return friendly(inner),
        EvalAltResult::ErrorParsing(p, _) => tf!("ошибка в записи: {p}", "syntax error: {p}", ja: "構文エラー: {p}", pt: "erro de sintaxe: {p}", zh: "语法错误：{p}", es: "error de sintaxis: {p}", de: "Syntaxfehler: {p}", fr: "erreur de syntaxe : {p}", tr: "Sözdizimi hatası: {p}", tw: "語法錯誤：{p}"),
        other => {
            let s = other.to_string();
            s.split(" (line ").next().unwrap_or(&s).to_string()
        }
    };
    format!("{line}{msg}")
}

/// Compiles (after `pre`) and runs the top level once, which registers the blocks.
pub fn load(src: &str, host: Arc<dyn Host>, ctx: Ctx) -> Result<Script, String> {
    let src = src.trim_start_matches('\u{FEFF}'); // Notepad and PowerShell may save UTF-8 with a BOM
    let perms = perms_of(src);
    let reg = Arc::new(Mutex::new(Reg::default()));
    let loader = engine(host.clone(), ctx.clone(), perms.clone(), Some(reg.clone()));
    let ast = loader.compile(pre(src)).map_err(|e| friendly(&EvalAltResult::ErrorParsing(*e.0, e.1)))?;
    loader.run_ast(&ast).map_err(|e| friendly(&e))?;
    drop(loader);
    let r = std::mem::take(&mut *reg.lock().unwrap());
    Ok(Script {
        engine: engine(host, ctx.clone(), perms.clone(), None),
        ast,
        name: ctx.name.clone(),
        ctx,
        perms,
        hotkeys: r.hotkeys,
        commands: r.commands,
        every: r.every,
        at: r.at,
        on: r.on,
        widgets: r.widgets,
        search: r.search,
        expand: r.expand,
    })
}

/// Loads with a host that does nothing and a scratch folder: the store's check before saving and `rs-launcher --check`.
pub fn check(src: &str) -> Result<Script, String> {
    let dir = std::env::temp_dir().join(format!("winrust-mod-check-{}", std::process::id()));
    let r = load(src, Arc::new(NullHost), Ctx { name: "check".into(), dir: dir.clone() });
    let _ = std::fs::remove_dir_all(dir);
    r
}

impl Script {
    /// Runs a block; an error goes to the mod's log and comes back in words.
    pub fn call(&self, f: &FnPtr, args: impl rhai::FuncArgs) -> Result<Dynamic, String> {
        f.call::<Dynamic>(&self.engine, &self.ast, args).map_err(|e| {
            let m = friendly(&e);
            self.ctx.log(&format!("error: {m}"));
            m
        })
    }

    /// A widget's or search block's result as text rows: a string, an array of strings, or maps with `title`
    /// (and `subtitle`, `copy` / `open`).
    pub fn rows(v: Dynamic) -> Vec<(String, String, String)> {
        let one = |d: Dynamic| -> Option<(String, String, String)> {
            if let Some(m) = d.clone().try_cast::<Map>() {
                let get = |k: &str| m.get(k).map(|v| v.to_string()).unwrap_or_default();
                let title = get("title");
                let act = if m.contains_key("open") { format!("open:{}", get("open")) } else { format!("copy:{}", if m.contains_key("copy") { get("copy") } else { title.clone() }) };
                return (!title.is_empty()).then_some((title, get("subtitle"), act));
            }
            if d.is_unit() {
                return None;
            }
            let s = d.to_string();
            (!s.is_empty()).then(|| (s.clone(), String::new(), format!("copy:{s}")))
        };
        match v.clone().try_cast::<Array>() {
            Some(a) => a.into_iter().filter_map(one).take(8).collect(),
            None => one(v).into_iter().collect(),
        }
    }
}

/// `// name: ...`, `// author: ...`, `// description: ...`, `// permissions: ...` from the head comment.
pub fn header<'a>(src: &'a str, key: &str) -> Option<&'a str> {
    src.trim_start_matches('\u{FEFF}').lines().take_while(|l| l.trim_start().starts_with("//") || l.trim().is_empty()).find_map(|l| {
        let (k, v) = l.trim_start().trim_start_matches('/').split_once(':')?;
        k.trim().eq_ignore_ascii_case(key).then(|| v.trim())
    })
}

/// What "New mod" in the store writes: a working mod that shows every kind of block, ready to edit.
pub const TEMPLATE: &str = r#"// name: My mod
// author: your-github-name
// description: what it does, in one short line
// permissions: clipboard
//
// Permissions you can add: clipboard, windows, system, keyboard, net:api.example.com
// Docs: https://github.com/Lemxy/WinRust/blob/main/mods/README.md
// Save the file and open the search card (Alt+Space): the mod reloads. print(...) goes to the mod's log.

hotkey "Win+Shift+D" {
    copy(now())
    say(`Copied ${now()}`)
}

command "Hello from my mod" {
    say("It works!")
}

// every 30.min {
//     say("Time to stretch")
// }

// at "09:00" { open("https://calendar.google.com") }

// widget "Clock" 1.min { time() }

// search q {
//     if q.starts_with("hi ") { [`Hello, ${q.sub_string(3)}!`] }
// }

// on window_opened(w) {          // needs: windows
//     if w.app == "Telegram" { w.snap("right") }
// }

// expand ";mail" { "me@example.com" }   // needs: keyboard
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex as M;

    #[derive(Default)]
    struct Rec(M<Vec<String>>);
    impl Rec {
        fn log(&self) -> Vec<String> {
            self.0.lock().unwrap().clone()
        }
        fn push(&self, s: String) {
            self.0.lock().unwrap().push(s)
        }
    }
    impl Host for Rec {
        fn open(&self, t: &str) {
            self.push(format!("open {t}"))
        }
        fn say(&self, a: &str, b: &str) {
            self.push(format!("say {a}: {b}"))
        }
        fn copy(&self, t: &str) {
            self.push(format!("copy {t}"))
        }
        fn paste(&self) -> String {
            "clip".into()
        }
        fn now(&self) -> String {
            "2026-11-29 12:34:56".into()
        }
        fn windows(&self) -> Vec<Win> {
            vec![Win { hwnd: 7, title: "Chat".into(), app: "Telegram".into(), pid: 1 }]
        }
        fn active(&self) -> Option<Win> {
            self.windows().pop()
        }
        fn win_op(&self, h: i64, op: &str, arg: &str, n: [i64; 4]) -> bool {
            self.push(format!("win {h} {op} {arg} {n:?}"));
            true
        }
        fn cpu(&self) -> f64 {
            42.4
        }
        fn ram(&self) -> f64 {
            61.0
        }
        fn battery(&self) -> i64 {
            80
        }
        fn media(&self, op: &str) {
            self.push(format!("media {op}"))
        }
        fn keys(&self, c: &str) -> bool {
            self.push(format!("keys {c}"));
            true
        }
        fn type_text(&self, t: &str) {
            self.push(format!("type {t}"))
        }
        fn fetch(&self, u: &str) -> Option<String> {
            Some(format!("{{\"url\":\"{u}\"}}"))
        }
    }

    fn dir() -> PathBuf {
        std::env::temp_dir().join(format!("winrust-script-test-{}", std::process::id()))
    }
    fn run(src: &str) -> (Result<Script, String>, Arc<Rec>) {
        let h = Arc::new(Rec::default());
        let ctx = Ctx { name: format!("t{}", src.len()), dir: dir() };
        (load(src, h.clone(), ctx), h)
    }

    #[test]
    fn rewrites_blocks_keeping_lines() {
        let src = "hotkey \"Win+D\" {\n  copy(\"{\")\n}\nevery 5.min { x() }\non window_opened(w) { w.focus() }\nwidget \"CPU\" { cpu() }\nsearch q { [q] }\nhotkey(\"A+B\", || 1);\nlet command = 3;";
        let out = pre(src);
        assert_eq!(out.lines().count(), src.lines().count(), "{out}");
        assert!(out.contains("hotkey(\"Win+D\", || {\n  copy(\"{\")\n});"), "{out}");
        assert!(out.contains("every(5.min, || { x() });"));
        assert!(out.contains("on(\"window_opened\", |w| { w.focus() });"));
        assert!(out.contains("widget(\"CPU\", 5, || { cpu() });"));
        assert!(out.contains("search(|q| { [q] });"));
        assert!(out.contains("hotkey(\"A+B\", || 1);"), "the call form stays");
        assert!(out.contains("let command = 3;"), "a variable named like a block stays");
        assert_eq!(pre("// hotkey \"x\" { }\nlet s = \"every 1 { }\";"), "// hotkey \"x\" { }\nlet s = \"every 1 { }\";");
        // the `;` Rhai wants between statements
        assert_eq!(pre("let a = 1\nsay(a)\nlet b = a\n  .len()\nif a {\n} else {\n}\nlet m = [\n 1,\n 2\n]\n"), "let a = 1;\nsay(a);\nlet b = a\n  .len();\nif a {\n} else {\n}\nlet m = [\n 1,\n 2\n]\n", "the end of the script needs none");
    }

    #[test]
    fn registers_every_kind_and_calls() {
        let (s, h) = run("// permissions: clipboard, windows, system, keyboard\nlet x = 2;\nhotkey \"Win+Shift+D\" { copy(now()) }\ncommand \"Say\" { say(`hi ${x} ${paste()}`) }\nevery 2.min { 1 }\nat \"09:30\" { 1 }\non window_opened(w) { w.snap(\"left\") }\nwidget \"CPU\" 2.sec { `${cpu()}%` }\nsearch q { if q == \"a\" { [\"one\", #{title: \"two\", open: \"https://x.org\"}] } }\nexpand \";d\" { today() }");
        let s = s.unwrap();
        assert_eq!((s.hotkeys.len(), s.commands.len(), s.every[0].0, s.at[0].0.as_str(), s.on[0].0.as_str()), (1, 1, 120.0, "09:30", "window_opened"));
        assert_eq!((s.widgets[0].0.as_str(), s.widgets[0].1), ("CPU", 2.0));
        let _ = s.call(&s.hotkeys[0].1, ()).unwrap();
        let _ = s.call(&s.commands[0].1, ()).unwrap();
        let _ = s.call(&s.on[0].1, (Win { hwnd: 9, ..Default::default() },)).unwrap();
        assert_eq!(s.call(&s.widgets[0].2, ()).unwrap().to_string(), "42%");
        assert_eq!(s.call(&s.expand[0].1, ()).unwrap().to_string(), "2026-11-29");
        let rows = Script::rows(s.call(&s.search[0], ("a".to_string(),)).unwrap());
        assert_eq!(rows, vec![("one".into(), "".into(), "copy:one".into()), ("two".into(), "".into(), "open:https://x.org".into())]);
        assert!(Script::rows(s.call(&s.search[0], ("b".to_string(),)).unwrap()).is_empty());
        let log = h.log();
        assert!(log.contains(&"copy 2026-11-29 12:34:56".to_string()));
        assert!(log.contains(&"say WinRust: hi 2 clip".to_string()), "{log:?}");
        assert!(log.contains(&"win 9 snap left [0, 0, 0, 0]".to_string()));
    }

    #[test]
    fn permissions_are_enforced() {
        let (s, h) = run("command \"x\" { copy(\"a\") }");
        let s = s.unwrap();
        let e = s.call(&s.commands[0].1, ()).unwrap_err();
        assert!(e.contains("clipboard"), "{e}");
        assert!(h.log().is_empty());
        assert!(run("on window_opened(w) { }").0.err().unwrap().contains("windows"));
        assert!(run("expand \";x\" { \"y\" }").0.err().unwrap().contains("keyboard"));
        let (s, _) = run("// permissions: net:api.example.com\ncommand \"a\" { fetch(\"https://api.example.com/v1\") }\ncommand \"b\" { fetch(\"https://evil.org/\") }\ncommand \"c\" { fetch(\"http://api.example.com/\") }");
        let s = s.unwrap();
        assert!(s.call(&s.commands[0].1, ()).is_ok());
        assert!(s.call(&s.commands[1].1, ()).is_err(), "an undeclared host");
        assert!(s.call(&s.commands[2].1, ()).is_err(), "plain http");
        let p = perms_of("// permissions: windows, net:a.com b.org, keyboard");
        assert_eq!(p, Perms { windows: true, keyboard: true, net: vec!["a.com".into(), "b.org".into()], ..Default::default() });
        assert_eq!(p.describe().len(), 3);
    }

    #[test]
    fn sandbox_holds() {
        assert!(run("loop {}").0.err().unwrap().contains("долго"), "a runaway loop stops");
        assert!(run("eval(\"1\")").0.is_err(), "no eval");
        assert!(run("import \"x\" as y;").0.is_err(), "no modules");
        let (s, h) = run("command \"x\" { open(\"C:\\\\Windows\\\\System32\\\\cmd.exe\") }");
        let s = s.unwrap();
        let _ = s.call(&s.commands[0].1, ()).unwrap();
        assert!(h.log().is_empty(), "programs are refused");
        assert!(may_open("https://github.com") && may_open("ms-settings:display"));
        assert!(!may_open("C:\\Windows\\System32\\cmd.exe") && !may_open("notepad") && !may_open("file.lnk"));
        assert!(may_open("C:\\Windows"), "an existing folder");
    }

    #[test]
    fn friendly_errors() {
        let s = run("command \"x\" {\n  cpy(\"a\")\n}").0.unwrap();
        let e = s.call(&s.commands[0].1, ()).unwrap_err();
        assert!(e.starts_with("строка 2:") && e.contains("`copy`"), "{e}");
        assert!(run("at \"9am\" { }").0.err().unwrap().contains("ЧЧ:ММ"));
        assert!(run("hotkey \"Q\" { }").0.err().unwrap().contains("Win+Shift+D"));
        assert!(run("on whatever(x) { }").0.err().unwrap().contains("window_opened"));
        assert!(run("let = ;").0.err().unwrap().starts_with("строка 1:"));
    }

    #[test]
    fn settings_storage_and_log() {
        let (s, _) = run("command \"x\" { let c = setting(\"city\", \"Moscow\"); save(\"n\", 41 + 1); print(`city ${c} n ${load(\"n\", 0)}`); }");
        let s = s.unwrap();
        let _ = s.call(&s.commands[0].1, ()).unwrap();
        let ctx = Ctx { name: s.name.clone(), dir: dir() };
        assert!(std::fs::read_to_string(ctx.settings_file()).unwrap().contains("city = Moscow"));
        assert!(std::fs::read_to_string(ctx.log_file()).unwrap().contains("city Moscow n 42"));
    }

    #[test]
    fn json_and_functions() {
        let (s, _) = run("// permissions: net:api.example.com
fn twice(x) { x * 2 }
command \"j\" { let m = parse_json(fetch(\"https://api.example.com/x\")); `${m.url.len()} ${twice(21)}` }");
        let s = s.unwrap();
        assert_eq!(s.call(&s.commands[0].1, ()).unwrap().to_string(), "25 42");
    }

    #[test]
    fn template_loads() {
        let s = check(TEMPLATE).unwrap();
        assert_eq!((s.hotkeys.len(), s.commands.len()), (1, 1));
        assert_eq!(header(TEMPLATE, "name"), Some("My mod"));
        assert_eq!(header("\u{FEFF}// name: X", "name"), Some("X"), "a BOM");
        assert!(check("\u{FEFF}// name: X\ncommand \"a\" { 1 }").is_ok());
    }

    /// Every script mod in the repository's store folder loads (checked on every PR).
    #[test]
    fn repo_scripts_load() {
        let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods");
        for e in std::fs::read_dir(d).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "rhai")) {
            let src = std::fs::read_to_string(e.path()).unwrap();
            check(&src).unwrap_or_else(|err| panic!("{}: {err}", e.path().display()));
            assert!(header(&src, "name").is_some(), "{}: no // name: line", e.path().display());
        }
    }
}
