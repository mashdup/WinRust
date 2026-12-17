//! Instant rows of the search card, shown above the file results: a calculator, Windows tools and settings by name, the
//! commands of the user's mods, `kill <name>` for running programs. A row is one string
//! "\u{1}title\u{1}subtitle\u{1}glyph\u{1}action" so it travels in the same list as the file paths.
use winrust_common::{mods::{self, Mod}, t, tf};

pub const TAG: char = '\u{1}';
/// The command of a script mod's hotkey or search command: "rhai:<script>:<h|c><index>" (rs-launcher calls the closure).
pub const SCRIPT: &str = "rhai:";

pub fn row(title: &str, sub: &str, glyph: &str, act: &str) -> String {
    format!("{TAG}{title}{TAG}{sub}{TAG}{glyph}{TAG}{act}")
}

/// (title, subtitle, glyph, action) of an instant row; None for a file path.
pub fn split(r: &str) -> Option<(&str, &str, &str, &str)> {
    let mut it = r.strip_prefix(TAG)?.splitn(4, TAG);
    Some((it.next()?, it.next()?, it.next()?, it.next()?))
}

pub fn answers(q: &str, mods: &[Mod], procs: impl FnOnce() -> Vec<(u32, String)>) -> Vec<String> {
    let q = q.trim();
    let ql = q.to_lowercase();
    let mut v = vec![];
    // the mod store: "mods", "мод", "store", "магазин"
    let first = ql.split(' ').next().unwrap_or("");
    if ["mod", "mods", "мод", "моды", "модов", "store", "магазин"].contains(&first) {
        store_rows(&mut v);
        return v;
    }
    if let Some(x) = calc(q) {
        let s = num(x);
        v.push(row(&format!("= {s}"), t!("Калькулятор  ·  ↵ копировать", "Calculator  ·  ↵ copy", ja: "電卓  ·  ↵ コピー", pt: "Calculadora  ·  ↵ copiar", zh: "计算器  ·  ↵ 复制", es: "Calculadora  ·  ↵ copiar", de: "Rechner  ·  ↵ kopieren", fr: "Calculatrice  ·  ↵ copier", tr: "Hesap makinesi · kopyalamak için Enter", tw: "小算盤  ·  ↵ 複製"), "\u{E8EF}", &format!("copy:{s}")));
    }
    if let Some(name) = ql.strip_prefix("kill ").map(str::trim).filter(|n| !n.is_empty()) {
        let mut p: Vec<(u32, String)> = procs().into_iter().filter(|(pid, n)| *pid > 4 && n.to_lowercase().contains(name)).collect();
        p.sort_by_key(|a| a.1.to_lowercase());
        for (pid, n) in p.into_iter().take(6) {
            v.push(row(&tf!("Завершить {n}", "End {n}", ja: "{n} を終了", pt: "Encerrar {n}", zh: "结束 {n}", es: "Finalizar {n}", de: "{n} beenden", fr: "Fin {n}", tr: "{n} işlemini sonlandır", tw: "結束 {n}"), &format!("PID {pid}"), "\u{E711}", &format!("kill:{pid}")));
        }
        return v;
    }
    if ql.chars().count() < 3 {
        return v;
    }
    for m in mods {
        if let Mod::Command { name, cmd } = m {
            if name.to_lowercase().contains(&ql) {
                let shown = if cmd.starts_with(SCRIPT) { "" } else { cmd.as_str() }; // a script mod's command is its own name
                v.push(row(name, &tf!("Мод  ·  {shown}", "Mod  ·  {shown}", ja: "MOD  ·  {shown}", pt: "Mod  ·  {shown}", zh: "模组  ·  {shown}", tr: "Mod · {shown}", tw: "模組  ·  {shown}"), "\u{EA86}", &format!("run:{cmd}")));
            }
        }
    }
    // wintools has its own Start Menu entry for these: keep Windows' row only when the command itself is typed
    let ours = !cfg!(test) && std::env::var_os("ProgramFiles").is_some_and(|p| std::path::Path::new(&p).join(r"wintools\wintools.exe").is_file());
    let replaced = |c: &str| ["notepad", "calc", "regedit", "devmgmt.msc", "diskmgmt.msc", "eventvwr.msc"].contains(&c);
    let known = crate::run::KNOWN.iter().filter(|k| !(ours && replaced(k.0) && !k.0.starts_with(&ql))).filter(|k| {
        let d = t!(k.1, k.2, ja: k.3, pt: k.4, zh: k.5).to_lowercase();
        d.contains(&ql) || k.2.to_lowercase().contains(&ql) || k.0.to_lowercase().starts_with(&ql)
    });
    for k in known.take(3) {
        v.push(row(t!(k.1, k.2, ja: k.3, pt: k.4, zh: k.5), k.0, "\u{E756}", &format!("run:{}", k.0)));
    }
    v
}

/// A store action: (install?, checked by a moderator?, file) from "modadd:v:file" / "moddel:u:file" (the store window).
pub fn store_act(act: &str) -> Option<(bool, bool, &str)> {
    let (add, rest) = act.strip_prefix("modadd:").map(|r| (true, r)).or_else(|| act.strip_prefix("moddel:").map(|r| (false, r)))?;
    let (v, file) = rest.split_once(':')?;
    Some((add, v == "v", file))
}

/// "mods" in the search card: the store opens in its own window; the folder and the how-to are one Enter away too.
fn store_rows(v: &mut Vec<String>) {
    v.push(row(t!("Открыть магазин модов", "Open the mod store", ja: "MOD ストアを開く", pt: "Abrir a loja de mods", zh: "打开模组商店", es: "Abrir la tienda de mods", de: "Mod-Store öffnen", fr: "Ouvrir la boutique de mods", tr: "Mod mağazasını aç", tw: "開啟模組商店"), t!("Фишки от сообщества, проверенные модератором", "Features from the community, checked by a moderator", ja: "コミュニティ製の機能、モデレーター確認済み", pt: "Recursos da comunidade, verificados por um moderador", zh: "社区制作的功能，经审核员审核", es: "Funciones de la comunidad, revisadas por un moderador", de: "Funktionen aus der Community, von einem Moderator geprüft", fr: "Fonctionnalités proposées par la communauté et vérifiées par un modérateur", tr: "Topluluk özellikleri, moderatör kontrolünden geçmiş", tw: "社群製作的功能，經審核員審查"), "\u{E719}", "store"));
    v.push(row(t!("Папка модов", "Mods folder", ja: "MOD フォルダー", pt: "Pasta de mods", zh: "模组文件夹", es: "Carpeta de mods", de: "Mods-Ordner", fr: "Dossier des mods", tr: "Mod klasörü", tw: "模組資料夾"), r"%APPDATA%\WinRust\mods", "\u{E838}", "mods"));
    v.push(row(t!("Сделать свой мод", "Make your own mod", ja: "自分の MOD を作る", pt: "Criar seu próprio mod", zh: "制作自己的模组", es: "Crea tu propio mod", de: "Eigenen Mod erstellen", fr: "Créez votre propre mod", tr: "Kendi modunu yap", tw: "製作自己的模組"), t!("Формат и как добавить его в магазин", "The format and how to add it to the store", ja: "形式とストアへの追加方法", pt: "O formato e como adicioná-lo à loja", zh: "格式以及如何加入商店", es: "El formato y cómo añadirlo a la tienda", de: "Das Format und wie man ihn zum Store hinzufügt", fr: "Le format et la procédure pour l’ajouter à la boutique", tr: "Biçim ve mağazaya ekleme rehberi", tw: "格式與如何新增至商店"), "\u{E70F}", &format!("run:{}", mods::HOWTO)));
}

/// The text as arithmetic (+ - * / % ^, parentheses, decimal point or comma), when it has at least one operator.
pub fn calc(s: &str) -> Option<f64> {
    let t: Vec<char> = s.chars().filter(|c| !c.is_whitespace()).map(|c| match c { ',' => '.', '×' | 'x' => '*', '÷' => '/', c => c }).collect();
    let ops = t.iter().skip(1).any(|c| "+-*/%^".contains(*c));
    if !ops || !t.iter().any(char::is_ascii_digit) || !t.iter().all(|c| c.is_ascii_digit() || "+-*/%^().".contains(*c)) {
        return None;
    }
    let mut p = Parser { t: &t, i: 0 };
    let v = p.sum()?;
    (p.i == t.len() && v.is_finite()).then_some(v)
}

struct Parser<'a> {
    t: &'a [char],
    i: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.t.get(self.i).copied()
    }
    fn sum(&mut self) -> Option<f64> {
        let mut v = self.product()?;
        while let Some(c @ ('+' | '-')) = self.peek() {
            self.i += 1;
            let r = self.product()?;
            v = if c == '+' { v + r } else { v - r };
        }
        Some(v)
    }
    fn product(&mut self) -> Option<f64> {
        let mut v = self.power()?;
        while let Some(c @ ('*' | '/' | '%')) = self.peek() {
            self.i += 1;
            let r = self.power()?;
            v = match c { '*' => v * r, '/' => v / r, _ => v % r };
        }
        Some(v)
    }
    fn power(&mut self) -> Option<f64> {
        let b = self.unary()?;
        if self.peek() == Some('^') {
            self.i += 1;
            return Some(b.powf(self.power()?)); // right-associative
        }
        Some(b)
    }
    fn unary(&mut self) -> Option<f64> {
        match self.peek()? {
            '-' => { self.i += 1; Some(-self.unary()?) }
            '+' => { self.i += 1; self.unary() }
            '(' => {
                self.i += 1;
                let v = self.sum()?;
                (self.peek() == Some(')')).then(|| self.i += 1)?;
                Some(v)
            }
            _ => {
                let st = self.i;
                while self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.') {
                    self.i += 1;
                }
                self.t[st..self.i].iter().collect::<String>().parse().ok()
            }
        }
    }
}

/// 4 → "4", 0.1+0.2 → "0.3": at most 10 decimals, trailing zeros dropped.
fn num(x: f64) -> String {
    let s = format!("{x:.10}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculates() {
        assert_eq!(calc("2+2*2"), Some(6.0));
        assert_eq!(calc("(1+2)^2^1"), Some(9.0));
        assert_eq!(calc("10 / 4"), Some(2.5));
        assert_eq!(calc("1,5*2"), Some(3.0));
        assert_eq!(calc("-3+1"), Some(-2.0));
        assert_eq!(calc("2024"), None, "a plain number is a search, not a sum");
        assert_eq!(calc("report-2024"), None);
        assert_eq!(calc("1/0"), None);
        assert_eq!(calc("(1+2"), None);
        assert_eq!(num(0.1 + 0.2), "0.3");
        assert_eq!(num(-0.0), "0");
    }

    #[test]
    fn rows() {
        let r = answers("2+2", &[], Vec::new);
        assert_eq!(split(&r[0]).map(|x| x.3), Some("copy:4"));
        let k = answers("kill note", &[], || vec![(10, "notepad.exe".into()), (11, "chrome.exe".into())]);
        assert_eq!(k.len(), 1);
        assert_eq!(split(&k[0]).map(|x| x.3), Some("kill:10"));
        let m = answers("wifi", &[Mod::Command { name: "Restart Wi-Fi".into(), cmd: "x".into() }], Vec::new);
        assert!(m.is_empty(), "\"wifi\" is not in \"restart wi-fi\"");
        let m = answers("wi-fi", &[Mod::Command { name: "Restart Wi-Fi".into(), cmd: "x".into() }], Vec::new);
        assert_eq!(split(&m[0]).map(|x| x.3), Some("run:x"));
        assert!(answers("редактор реестра", &[], Vec::new).iter().any(|r| split(r).is_some_and(|x| x.3 == "run:regedit")));
        assert_eq!(split(r"C:\a.txt"), None);
    }

    #[test]
    fn store() {
        let acts = |q: &str| answers(q, &[], Vec::new).iter().filter_map(|r| split(r).map(|x| x.3.to_string())).collect::<Vec<_>>();
        assert_eq!(acts("mods")[0], "store");
        assert_eq!(acts("магазин")[0], "store");
        assert!(!acts("modem").contains(&"store".to_string()), "only the whole word opens the store");
        assert_eq!(store_act("moddel:v:a.rhai"), Some((false, true, "a.rhai")));
        assert_eq!(store_act("run:x"), None);
    }
}
