//! Настройки, правила и история в %APPDATA%\rtaskmgr (обычные текстовые файлы).
use std::{collections::HashMap, fs, io::Write, path::PathBuf};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum RuleAct {
    Lower,  // понизить приоритет
    Notify, // только уведомить
    Priority(u32), // keep this CPU priority whenever the process is running
}

#[derive(Clone, PartialEq, Debug)]
pub struct Rule {
    pub proc: String, // имя процесса в нижнем регистре
    pub cpu: f32,     // порог, % от всех ядер
    pub secs: u32,    // сколько секунд подряд выше порога
    pub act: RuleAct,
    pub hits: u32,
    pub enabled: bool,
}

impl Rule {
    pub fn matches(&self, name: &str) -> bool {
        self.enabled && (self.proc == "*" || self.proc.to_lowercase() == name.to_lowercase())
    }
}

fn priority_action(text: &str) -> Option<RuleAct> {
    use winapi::um::winbase::{IDLE_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, ABOVE_NORMAL_PRIORITY_CLASS, HIGH_PRIORITY_CLASS};
    let class = text.strip_prefix("priority:")?.parse().ok()?;
    [IDLE_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, ABOVE_NORMAL_PRIORITY_CLASS, HIGH_PRIORITY_CLASS]
        .contains(&class).then_some(RuleAct::Priority(class))
}

/// One persistent priority per executable name; selecting another priority edits it.
pub fn set_priority_rule(rules: &mut Vec<Rule>, name: &str, class: u32) {
    let name = name.trim().to_lowercase();
    let Some(act) = priority_action(&format!("priority:{class}")) else { return };
    if name.is_empty() || name.contains(['|', '\n', '\r', '*']) {
        return;
    }
    if let Some(rule) = rules.iter_mut().find(|r| r.proc.to_lowercase() == name && matches!(r.act, RuleAct::Priority(_))) {
        rule.act = act;
        rule.enabled = true;
        rule.hits = 0;
    } else {
        rules.push(Rule { proc: name, cpu: 0.0, secs: 0, act, hits: 0, enabled: true });
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub view: usize,
    pub sort: usize,
    pub desc: bool,
    pub pos: (i32, i32),
    pub size: (u32, u32),
    pub to_tray: bool,
    pub tray_asked: bool, // the first close asked "tray or quit?"; until then closing quits, like the stock one
    pub theme: u8, // 0 светлая, 1 тёмная, 2 как в системе
    pub etw: bool, // сеть по процессам (нужен администратор), по умолчанию включено
    pub gpu_temp_always: bool, // читать температуру GPU и вне страницы GPU (может будить видеокарту ноутбука)
    /// Ширины колонок, заданные перетаскиванием: номер страницы → ширины по колонкам (логические px).
    /// Нет записи или 0 — ширина по умолчанию из `columns()`.
    pub colw: HashMap<usize, Vec<f64>>,
    pub rules: Vec<Rule>,
}

impl Default for Settings {
    fn default() -> Self {
        Self { view: 0, sort: 2, desc: true, pos: (150, 60), size: (1000, 740), to_tray: false, tray_asked: false, theme: 2, etw: true, gpu_temp_always: false, colw: HashMap::new(), rules: vec![] }
    }
}

pub fn dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("rtaskmgr")
}

pub fn render(s: &Settings) -> String {
    let mut t = format!(
        "view={}\npsort={}\ndesc={}\nx={}\ny={}\nw={}\nh={}\nto_tray={}\ntray_asked={}\ntheme={}\nnetproc={}\ngputemp={}\n",
        s.view, s.sort, s.desc as u8, s.pos.0, s.pos.1, s.size.0, s.size.1, s.to_tray as u8, s.tray_asked as u8, s.theme, s.etw as u8, s.gpu_temp_always as u8
    );
    for r in &s.rules {
        let act = match r.act {
            RuleAct::Lower => "lower".to_string(),
            RuleAct::Notify => "notify".to_string(),
            RuleAct::Priority(class) => format!("priority:{class}"),
        };
        // Preserve the old record for enabled legacy rules, so downgrading does
        // not discard them. Old versions ignore the extended records entirely.
        let state = if r.enabled && !matches!(r.act, RuleAct::Priority(_)) { String::new() } else { format!("|{}", r.enabled as u8) };
        t += &format!("rule={}|{}|{}|{}|{}{state}\n", r.proc, r.cpu, r.secs, act, r.hits);
    }
    let mut pages: Vec<usize> = s.colw.keys().copied().collect();
    pages.sort_unstable();
    for p in pages {
        let ws: Vec<String> = s.colw[&p].iter().map(|w| format!("{w:.0}")).collect();
        t += &format!("colw={p}:{}\n", ws.join(","));
    }
    t
}

pub fn parse(text: &str) -> Settings {
    let mut s = Settings::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        match k {
            "view" => s.view = v.parse().unwrap_or(s.view),
            "psort" => s.sort = v.parse().unwrap_or(s.sort), // «sort» из версии v1 имел другой смысл — не читаем
            "desc" => s.desc = v == "1",
            "x" => s.pos.0 = v.parse().unwrap_or(s.pos.0),
            "y" => s.pos.1 = v.parse().unwrap_or(s.pos.1),
            "w" => s.size.0 = v.parse().unwrap_or(s.size.0),
            "h" => s.size.1 = v.parse().unwrap_or(s.size.1),
            "to_tray" => s.to_tray = v == "1",
            "tray_asked" => s.tray_asked = v == "1",
            "theme" => s.theme = v.parse().unwrap_or(2).min(2),
            "netproc" => s.etw = v == "1",
            "gputemp" => s.gpu_temp_always = v == "1",
            "colw" => {
                // «страница:ширина,ширина,...»
                if let Some((p, ws)) = v.split_once(':')
                    && let Ok(p) = p.parse::<usize>() {
                        let w: Vec<f64> = ws.split(',').filter_map(|x| x.parse::<f64>().ok()).collect();
                        if w.iter().any(|w| *w > 0.0) {
                            s.colw.insert(p, w);
                        }
                    }
            }
            "rule" => {
                let p: Vec<&str> = v.split('|').collect();
                if let [name, cpu, secs, act, hits, ref rest @ ..] = p[..]
                    && rest.len() <= 1
                    && let (Ok(cpu), Ok(secs)) = (cpu.parse(), secs.parse()) {
                        let act = match act {
                            "lower" => RuleAct::Lower,
                            "notify" => RuleAct::Notify,
                            other => match priority_action(other) {
                                Some(act) => act,
                                None => continue,
                            },
                        };
                        if name.trim().is_empty() || rest.first().is_some_and(|v| !["0", "1"].contains(v)) {
                            continue;
                        }
                        s.rules.push(Rule {
                            proc: name.to_lowercase(),
                            cpu,
                            secs,
                            act,
                            hits: hits.parse().unwrap_or(0),
                            enabled: rest.first().is_none_or(|v| *v == "1"),
                        });
                    }
            }
            _ => {}
        }
    }
    // защита от мусора в файле: окно не должно быть крошечным или улетать за экран
    s.size = (s.size.0.clamp(640, 4000), s.size.1.clamp(480, 3000));
    s.pos = (s.pos.0.clamp(-200, 6000), s.pos.1.clamp(-50, 4000));
    s
}

pub fn load() -> Settings {
    fs::read_to_string(dir().join("settings.ini")).map(|t| parse(&t)).unwrap_or_default()
}

pub fn save(s: &Settings) {
    let _ = fs::create_dir_all(dir());
    let _ = fs::write(dir().join("settings.ini"), render(s));
}

// ---------- история: одна строка в минуту, поля через ';' ----------
fn hist_path() -> PathBuf {
    dir().join("history.csv")
}

pub fn append_history(line: &str) {
    let _ = fs::create_dir_all(dir());
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(hist_path()) {
        let _ = writeln!(f, "{line}");
    }
}

/// Оставляет в файле последние `max` строк (≈ 7 суток при max = 10080).
pub fn trim_history(max: usize) {
    let Ok(t) = fs::read_to_string(hist_path()) else { return };
    let lines: Vec<&str> = t.lines().collect();
    if lines.len() > max {
        let _ = fs::write(hist_path(), lines[lines.len() - max..].join("\n") + "\n");
    }
}

/// Последние `limit` записей, новые сверху.
pub fn read_history(limit: usize) -> Vec<Vec<String>> {
    let t = fs::read_to_string(hist_path()).unwrap_or_default();
    t.lines().rev().take(limit).map(|l| l.split(';').map(str::to_string).collect()).filter(|r: &Vec<String>| r.len() >= 6).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_rules_load_enabled_and_match_names_case_insensitively() {
        let s = parse("rule=Chrome.EXE|25|60|lower|3\nrule=*|50|10|notify|1");
        assert_eq!(s.rules.len(), 2);
        assert!(s.rules[0].enabled && s.rules[0].matches("CHROME.exe"));
        assert_eq!(s.rules[0].act, RuleAct::Lower);
        assert_eq!(s.rules[0].hits, 3);
        assert!(s.rules[1].matches("any.exe"));
        assert!(render(&s).contains("rule=chrome.exe|25|60|lower|3\n"));
    }

    #[test]
    fn every_supported_priority_survives_persistence() {
        let mut s = Settings::default();
        for (name, class) in crate::sys::PRIORITIES.iter() {
            set_priority_rule(&mut s.rules, &format!("{name}.exe"), *class);
        }
        assert_eq!(s.rules.len(), 5);
        assert_eq!(parse(&render(&s)), s);
    }

    #[test]
    fn priority_rule_edits_roundtrip_without_changing_legacy_rules() {
        use winapi::um::winbase::{BELOW_NORMAL_PRIORITY_CLASS, HIGH_PRIORITY_CLASS};
        let mut s = parse("rule=chrome.exe|25|60|lower|3");
        let original = s.rules[0].clone();
        set_priority_rule(&mut s.rules, "Chrome.EXE", HIGH_PRIORITY_CLASS);
        set_priority_rule(&mut s.rules, "chrome.exe", BELOW_NORMAL_PRIORITY_CLASS);
        assert_eq!(s.rules.len(), 2);
        assert_eq!(s.rules[0], original);
        assert_eq!(s.rules[1].act, RuleAct::Priority(BELOW_NORMAL_PRIORITY_CLASS));
        s.rules[1].enabled = false;
        assert!(!s.rules[1].matches("chrome.exe"));
        assert_eq!(parse(&render(&s)), s);
        set_priority_rule(&mut s.rules, "CHROME.EXE", HIGH_PRIORITY_CLASS);
        assert!(s.rules[1].enabled);
    }

    #[test]
    fn invalid_priority_rules_are_ignored_instead_of_becoming_notifications() {
        let s = parse("rule=app.exe|0|0|priority:256|0|1\nrule=app.exe|0|0|priority:garbage|0\nrule=app.exe|0|0|unknown|0\nrule=app.exe|0|0|priority:32|0|invalid");
        assert!(s.rules.is_empty());
        let mut rules = vec![];
        set_priority_rule(&mut rules, "app.exe", 256); // realtime is deliberately unsupported
        set_priority_rule(&mut rules, "*", 32);
        set_priority_rule(&mut rules, "bad|name.exe", 32);
        assert!(rules.is_empty());
    }

    #[test]
    fn settings_roundtrip() {
        let mut s = Settings::default();
        s.view = 3;
        s.sort = 5;
        s.theme = 1;
        s.etw = false;
        s.gpu_temp_always = true;
        s.desc = false;
        s.to_tray = true;
        s.tray_asked = true;
        s.rules.push(Rule { proc: "chrome.exe".into(), cpu: 50.0, secs: 60, act: RuleAct::Lower, hits: 2, enabled: true });
        s.colw.insert(0, vec![300.0, 120.0, 0.0]);
        s.colw.insert(3, vec![90.0]);
        assert_eq!(parse(&render(&s)), s);
    }

    #[test]
    fn garbage_is_clamped_and_ignored() {
        let s = parse("w=1\nh=99999\nx=-99999\nrule=bad\nnonsense\nview=abc");
        assert_eq!(s.size, (640, 3000));
        assert_eq!(s.pos.0, -200);
        assert!(s.rules.is_empty());
        assert_eq!(s.view, 0);
    }
}
