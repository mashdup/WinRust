//! Модель интерфейса: страницы, колонки, строки таблиц и их построение из данных.
use crate::{data::*, suspect, ui::*};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Page {
    Processes,
    Performance,
    History,
    Startup,
    Users,
    Details,
    Services,
    Insights,
    Rules,
    Settings,
    Boost,
}

/// Пункты боковой панели: страница, символ значка, подпись.
pub static NAV: std::sync::LazyLock<[(Page, char, &'static str); 11]> = std::sync::LazyLock::new(|| [
    (Page::Processes, '\u{E9D9}', t!("Процессы", "Processes", ja: "プロセス", pt: "Processos", zh: "进程", es: "Procesos", de: "Prozesse", fr: "Processus", tr: "İşlemler", tw: "處理程序")),
    (Page::Performance, '\u{E9D2}', t!("Производительность", "Performance", ja: "パフォーマンス", pt: "Desempenho", zh: "性能", es: "Rendimiento", de: "Leistung", fr: "Performances", tr: "Performans", tw: "效能")),
    (Page::History, '\u{E81C}', t!("Журнал приложений", "App history", ja: "アプリの履歴", pt: "Histórico de apps", zh: "应用历史记录", es: "Historial de aplicaciones", de: "App-Verlauf", fr: "Historique des applications", tr: "Uygulama geçmişi", tw: "應用程式歷程記錄")),
    (Page::Startup, '\u{EC4A}', t!("Автозагрузка", "Startup", ja: "スタートアップ", pt: "Inicialização", zh: "启动项", es: "Inicio", de: "Autostart", fr: "Démarrage", tr: "Başlangıç", tw: "開機啟動")),
    (Page::Users, '\u{E77B}', t!("Пользователи", "Users", ja: "ユーザー", pt: "Usuários", zh: "用户", es: "Usuarios", de: "Benutzer", fr: "Utilisateurs", tr: "Kullanıcılar", tw: "使用者")),
    (Page::Details, '\u{EA37}', t!("Подробности", "Details", ja: "詳細", pt: "Detalhes", zh: "详细信息", es: "Detalles", fr: "Détails", tr: "Ayrıntılar", tw: "詳細資料")),
    (Page::Services, '\u{E9F5}', t!("Службы", "Services", ja: "サービス", pt: "Serviços", zh: "服务", es: "Servicios", de: "Dienste", tr: "Hizmetler", tw: "服務")),
    (Page::Insights, '\u{E946}', t!("Что тормозит", "What's slow", ja: "遅い原因", pt: "O que está lento", zh: "什么在变慢", es: "Qué va lento", de: "Was bremst", fr: "Ce qui ralentit", tr: "Ne yavaşlatıyor?", tw: "變慢原因")),
    (Page::Rules, '\u{E7BA}', t!("Правила", "Rules", ja: "ルール", pt: "Regras", zh: "规则", es: "Reglas", de: "Regeln", fr: "Règles", tr: "Kurallar", tw: "規則")),
    (Page::Settings, '\u{E713}', t!("Параметры", "Settings", ja: "設定", pt: "Configurações", zh: "设置", es: "Configuración", de: "Einstellungen", fr: "Paramètres", tr: "Ayarlar", tw: "設定")),
    // последней: настройки хранят номер открытой страницы, вставка в середину сдвинула бы его
    (Page::Boost, '\u{E945}', t!("Ускорение", "Speed", ja: "速度", pt: "Velocidade", zh: "速度", es: "Velocidad", de: "Beschleunigung", fr: "Vitesse", tr: "Hız", tw: "速度")),
]);

pub fn page_title(p: Page) -> &'static str {
    NAV.iter().find(|n| n.0 == p).map_or("", |n| n.2)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Align {
    Left,
    Right,
}

#[derive(Clone, Copy)]
pub struct Col {
    pub title: &'static str,
    pub w: f64, // логические px; 0 — всё оставшееся место
    pub align: Align,
    pub metric: Option<Metric>, // колонка с агрегатом в шапке и тепловой подсветкой
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Metric {
    Cpu,
    Mem,
    Disk,
    Net,
    Gpu,
}

const fn col(title: &'static str, w: f64, align: Align) -> Col {
    Col { title, w, align, metric: None }
}
const fn mcol(title: &'static str, m: Metric) -> Col {
    Col { title, w: 84.0, align: Align::Right, metric: Some(m) }
}

pub fn columns(p: Page) -> Vec<Col> {
    use Align::*;
    use Metric::*;
    match p {
        Page::Processes => vec![
            col(t!("Имя", "Name", ja: "名前", pt: "Nome", zh: "名称", es: "Nombre", fr: "Nom", tr: "Ad", tw: "名稱", ko: "이름"), 270.0, Left),
            col(t!("Состояние", "Status", ja: "状態", pt: "Status", zh: "状态", es: "Estado", fr: "État", tr: "Durum", tw: "狀態"), 112.0, Left),
            mcol(t!("ЦП", "CPU", ja: "CPU", pt: "CPU", zh: "CPU", fr: "Processeur"), Cpu),
            mcol(t!("Память", "Memory", ja: "メモリ", pt: "Memória", zh: "内存", es: "Memoria", de: "Arbeitsspeicher", fr: "Mémoire", tr: "Bellek", tw: "記憶體"), Mem),
            mcol(t!("Диск", "Disk", ja: "ディスク", pt: "Disco", zh: "磁盘", es: "Disco", de: "Datenträger", fr: "Disque", tw: "磁碟"), Disk),
            Col { w: 120.0, ..mcol(t!("Сеть", "Network", ja: "ネットワーク", pt: "Rede", zh: "网络", es: "Red", de: "Netzwerk", fr: "Réseau", tr: "Ağ", tw: "網路", ko: "네트워크"), Net) }, // the header holds a speed, not a percent
            mcol("GPU", Gpu),
            col(t!("Подозрительное", "Suspicious", ja: "不審", pt: "Suspeito", zh: "可疑", es: "Sospechoso", de: "Verdächtig", fr: "Suspect", tr: "Şüpheli", tw: "可疑"), 140.0, Left),
        ],
        Page::Users => vec![
            col(t!("Пользователь", "User", ja: "ユーザー", pt: "Usuário", zh: "用户", es: "Usuario", de: "Benutzer", fr: "Utilisateur", tr: "Kullanıcı", tw: "使用者"), 270.0, Left),
            col(t!("Процессов", "Processes", ja: "プロセス", pt: "Processos", zh: "进程", es: "Procesos", de: "Prozesse", fr: "Processus", tr: "İşlemler", tw: "處理程序"), 112.0, Right),
            mcol(t!("ЦП", "CPU", ja: "CPU", pt: "CPU", zh: "CPU", fr: "Processeur"), Cpu),
            mcol(t!("Память", "Memory", ja: "メモリ", pt: "Memória", zh: "内存", es: "Memoria", de: "Arbeitsspeicher", fr: "Mémoire", tr: "Bellek", tw: "記憶體"), Mem),
            mcol(t!("Диск", "Disk", ja: "ディスク", pt: "Disco", zh: "磁盘", es: "Disco", de: "Datenträger", fr: "Disque", tw: "磁碟"), Disk),
            Col { w: 120.0, ..mcol(t!("Сеть", "Network", ja: "ネットワーク", pt: "Rede", zh: "网络", es: "Red", de: "Netzwerk", fr: "Réseau", tr: "Ağ", tw: "網路", ko: "네트워크"), Net) }, // the header holds a speed, not a percent
            mcol("GPU", Gpu),
        ],
        Page::Details => vec![col(t!("Имя", "Name", ja: "名前", pt: "Nome", zh: "名称", es: "Nombre", fr: "Nom", tr: "Ad", tw: "名稱", ko: "이름"), 220.0, Left), col("PID", 70.0, Right), col(t!("Состояние", "Status", ja: "状態", pt: "Status", zh: "状态", es: "Estado", fr: "État", tr: "Durum", tw: "狀態"), 100.0, Left), col(t!("ЦП", "CPU", ja: "CPU", pt: "CPU", zh: "CPU", fr: "Processeur"), 70.0, Right), col(t!("Память", "Memory", ja: "メモリ", pt: "Memória", zh: "内存", es: "Memoria", de: "Arbeitsspeicher", fr: "Mémoire", tr: "Bellek", tw: "記憶體"), 110.0, Right), col(t!("Выделено", "Commit size", ja: "コミット サイズ", pt: "Tamanho da confirmação", zh: "提交大小", es: "Tamaño de confirmación", fr: "Taille de validation"), 110.0, Right), col(t!("Диск", "Disk", ja: "ディスク", pt: "Disco", zh: "磁盘", es: "Disco", de: "Datenträger", fr: "Disque", tw: "磁碟"), 100.0, Right), col(t!("Командная строка", "Command line", ja: "コマンド ライン", pt: "Linha de comando", zh: "命令行", es: "Línea de comandos", de: "Befehlszeile", fr: "Ligne de commande", tr: "Komut satırı", tw: "命令列"), 0.0, Left)],
        Page::Services => vec![col(t!("Имя", "Name", ja: "名前", pt: "Nome", zh: "名称", es: "Nombre", fr: "Nom", tr: "Ad", tw: "名稱", ko: "이름"), 200.0, Left), col("PID", 70.0, Right), col(t!("Описание", "Description", ja: "説明", pt: "Descrição", zh: "描述", es: "Descripción", de: "Beschreibung", tr: "Açıklama", tw: "描述"), 360.0, Left), col(t!("Состояние", "Status", ja: "状態", pt: "Status", zh: "状态", es: "Estado", fr: "État", tr: "Durum", tw: "狀態"), 110.0, Left)],
        Page::Startup => vec![col(t!("Имя", "Name", ja: "名前", pt: "Nome", zh: "名称", es: "Nombre", fr: "Nom", tr: "Ad", tw: "名稱", ko: "이름"), 240.0, Left), col(t!("Издатель", "Publisher", ja: "発行元", pt: "Editor", zh: "发布者", es: "Editor", de: "Herausgeber", fr: "Éditeur", tr: "Yayıncı", tw: "發行者"), 180.0, Left), col(t!("Состояние", "Status", ja: "状態", pt: "Status", zh: "状态", es: "Estado", fr: "État", tr: "Durum", tw: "狀態"), 100.0, Left), col(t!("Замедляет загрузку", "Slows boot by", ja: "起動を遅らせる時間", pt: "Atrasa a inicialização em", zh: "拖慢启动", es: "Retrasa el arranque", de: "Verlangsamt den Start um", fr: "Ralentit le démarrage de", tr: "Açılış gecikmesi", tw: "拖慢開機"), 150.0, Right), col(t!("Команда", "Command", ja: "コマンド", pt: "Comando", zh: "命令", es: "Comando", de: "Befehl", fr: "Commande", tr: "Komut", tw: "命令"), 0.0, Left)],
        Page::History => vec![col(t!("Время", "Time", ja: "時刻", pt: "Hora", zh: "时间", es: "Hora", de: "Zeit", fr: "Durée", tr: "Süre", tw: "時間"), 150.0, Left), col(t!("ЦП %", "CPU %", ja: "CPU %", pt: "CPU %", zh: "CPU %", fr: "Processeur %"), 80.0, Right), col(t!("Память %", "Memory %", ja: "メモリ %", pt: "Memória %", zh: "内存 %", es: "Memoria %", de: "Arbeitsspeicher %", fr: "Mémoire %", tr: "Bellek %", tw: "記憶體 %"), 90.0, Right), col(t!("Ввод-вывод КБ/с", "I/O KB/s", ja: "I/O KB/秒", pt: "E/S KB/s", zh: "I/O KB/s", es: "E/S KB/s", de: "E/A KB/s", fr: "E/S Ko/s", tr: "G/Ç KB/sn"), 130.0, Right), col(t!("Сеть КБ/с", "Network KB/s", ja: "ネットワーク KB/秒", pt: "Rede KB/s", zh: "网络 KB/s", es: "Red KB/s", de: "Netzwerk KB/s", fr: "Réseau Ko/s", tr: "Ağ KB/sn", tw: "網路 KB/s"), 110.0, Right), col(t!("Основной потребитель", "Top consumer", ja: "最大の使用元", pt: "Maior consumidor", zh: "占用最多", es: "Mayor consumidor", de: "Größter Verbraucher", fr: "Plus gros consommateur", tr: "En çok kullanan", tw: "耗用最多"), 0.0, Left)],
        Page::Boost => vec![col(t!("Что", "What", ja: "対象", pt: "O quê", zh: "项目", es: "Qué", de: "Was", fr: "Élément", tr: "Ne?", tw: "項目"), 320.0, Left), col(t!("Состояние", "Status", ja: "状態", pt: "Status", zh: "状态", es: "Estado", fr: "État", tr: "Durum", tw: "狀態"), 220.0, Left), col(t!("Что делает", "What it does", ja: "動作", pt: "O que faz", zh: "作用", es: "Qué hace", de: "Was es tut", fr: "Description", tr: "Ne yapıyor?", tw: "用途"), 0.0, Left)],
        Page::Rules => vec![col(t!("Процесс", "Process", ja: "プロセス", pt: "Processo", zh: "进程", es: "Proceso", de: "Prozess", fr: "Processus", tr: "İşlem", tw: "處理程序"), 220.0, Left), col(t!("Условие", "Condition", ja: "条件", pt: "Condição", zh: "条件", es: "Condición", de: "Bedingung", tr: "Koşul", tw: "條件"), 280.0, Left), col(t!("Действие", "Action", ja: "操作", pt: "Ação", zh: "操作", es: "Acción", de: "Aktion", tr: "Eylem", tw: "動作"), 200.0, Left), col(t!("Сработало, раз", "Times triggered", ja: "発動回数", pt: "Vezes acionada", zh: "触发次数", es: "Veces activada", de: "Ausgelöst (Anzahl)", fr: "Nombre de déclenchements", tr: "Tetiklenme sayısı", tw: "觸發次數"), 130.0, Right)],
        _ => vec![],
    }
}

/// Сортировка по умолчанию: (индекс колонки, по убыванию).
pub fn default_sort(p: Page) -> (usize, bool) {
    match p {
        Page::Processes | Page::Users => (2, true), // ЦП
        Page::Details => (3, true),
        Page::History => (0, true),
        _ => (0, false),
    }
}

#[derive(Clone, Default)]
pub struct Row {
    pub key: String,
    pub depth: u8,
    pub expandable: bool,
    pub expanded: bool,
    pub icon_path: Option<String>,
    pub cells: Vec<String>,
    pub heat: Vec<Option<(f64, f64)>>, // (значение, шкала) для колонок-метрик
    pub sortv: Vec<f64>,               // числовые ключи сортировки; NaN — сортировать как текст
    pub sev: u8,
    pub tip: String,
    pub pids: Vec<u32>,
    pub header: bool, // a heading of a section ("Current windows" / "Background processes", #680): not selectable, only cells[0] is shown
    pub aux: String, // служебное: имя службы, ключ автозагрузки и т.п.
}

pub fn dec(v: f64, digits: usize) -> String {
    let s = format!("{:.*}", digits, v);
    if dot!() { s } else { s.replace('.', ",") }
}

pub fn fmt_cpu(v: f32) -> String {
    if v < 0.05 { "0%".into() } else { format!("{}%", dec(v as f64, 1)) }
}

pub fn fmt_mem_ru(b: u64) -> String {
    let mb = b as f64 / 1_048_576.0;
    if mb >= 1000.0 { tf!("{} МБ", "{} MB", ja: "{} MB", pt: "{} MB", zh: "{} MB", fr: "{} Mo", { let g = group_thousands(mb as u64); if dot!() { g } else { g.replace(',', " ") } }) } else if mb >= 100.0 { tf!("{} МБ", "{} MB", ja: "{} MB", pt: "{} MB", zh: "{} MB", fr: "{} Mo", dec(mb, 0)) } else { tf!("{} МБ", "{} MB", ja: "{} MB", pt: "{} MB", zh: "{} MB", fr: "{} Mo", dec(mb, 1)) }
}

pub fn fmt_disk_ru(bps: f64) -> String {
    let mb = bps / 1_048_576.0;
    if mb < 0.05 { t!("0 МБ/с", "0 MB/s", ja: "0 MB/秒", pt: "0 MB/s", zh: "0 MB/s", fr: "0 Mo/s", tr: "0 MB/sn").into() } else { tf!("{} МБ/с", "{} MB/s", ja: "{} MB/秒", pt: "{} MB/s", zh: "{} MB/s", fr: "{} Mo/s", tr: "{} MB/sn", dec(mb, 1)) }
}

pub fn fmt_net_ru(bps: f64, known: bool) -> String {
    if !known {
        return "—".into();
    }
    let mbit = bps * 8.0 / 1e6;
    if mbit < 0.05 { t!("0 Мбит/с", "0 Mbps", ja: "0 Mbps", pt: "0 Mbps", zh: "0 Mbps", de: "0 Mbit/s", fr: "0 Mbit/s").into() } else { tf!("{} Мбит/с", "{} Mbps", ja: "{} Mbps", pt: "{} Mbps", zh: "{} Mbps", de: "{} Mbit/s", fr: "{} Mbit/s", dec(mbit, 1)) }
}

/// Описание/имя для отображения: описание файла, если известно, иначе имя без «.exe».
fn friendly(d: &Data, p: &Proc) -> String {
    if let Some(r) = p.exe.as_deref().and_then(|e| d.res.get(e))
        && !r.desc.is_empty() {
            return r.desc;
        }
    p.name.strip_suffix(".exe").or_else(|| p.name.strip_suffix(".EXE")).unwrap_or(&p.name).to_string()
}

fn svc_display(d: &Data, pid: u32) -> Option<String> {
    let name = d.svc_pids.get(&pid)?.first()?.clone();
    Some(d.svcs.iter().find(|s| s.name == name).map_or(name, |s| s.display.clone()))
}

fn child_name(d: &Data, p: &Proc) -> String {
    if p.name.eq_ignore_ascii_case("svchost.exe")
        && let Some(s) = svc_display(d, p.pid) {
            return tf!("Узел службы: {s}", "Service host: {s}", ja: "サービス ホスト: {s}", pt: "Host de serviço: {s}", zh: "服务主机：{s}", es: "Host de servicio: {s}", de: "Dienst-Host: {s}", fr: "Hôte de service : {s}", tr: "Hizmet ana bilgisayarı: {s}", tw: "服務主機：{s}");
        }
    if let Some(t) = &p.title {
        return t.clone();
    }
    friendly(d, p)
}

fn tip_for(procs: &[&Proc], group: bool) -> String {
    let mut by_text: Vec<(u8, String, Vec<u32>)> = vec![];
    for p in procs {
        for r in &p.reasons {
            match by_text.iter_mut().find(|e| e.1 == r.text) {
                Some(e) => e.2.push(p.pid),
                None => by_text.push((r.sev, r.text.clone(), vec![p.pid])),
            }
        }
    }
    if by_text.is_empty() {
        return String::new();
    }
    by_text.sort_by_key(|e| std::cmp::Reverse(e.0));
    let total = by_text.len();
    let mut s = String::from(t!("Почему помечено:", "Why flagged:", ja: "フラグが付いた理由:", pt: "Por que foi sinalizado:", zh: "标记原因：", es: "Por qué se marcó:", de: "Grund der Markierung:", fr: "Pourquoi signalé :", tr: "İşaretlenme nedeni:", tw: "標記原因："));
    for (sev, t, pids) in by_text.into_iter().take(6) {
        let who = if pids.len() > 1 { tf!(" (процессов: {})", " (processes: {})", ja: " (プロセス: {})", pt: " (processos: {})", zh: " （进程数：{}）", es: " (procesos: {})", de: " (Prozesse: {})", fr: " (processus : {})", tr: " (işlemler: {})", tw: " （處理程序數：{}）", pids.len()) } else if group && procs.len() > 1 { format!(" [PID {}]", pids[0]) } else { String::new() };
        s += &format!("\n{} — {t}{who}", suspect::sev_word(sev));
    }
    if total > 6 {
        s += &tf!("\n… и ещё причин: {}", "\n… and {} more reasons", ja: "\n… ほか {} 件の理由", pt: "\n… e mais {} motivos", zh: "\n…以及另外 {} 个原因", es: "\n… y {} motivos más", de: "\n… und {} weitere Gründe", fr: "\n… et {} autres raisons", tr: "\n· ve {} neden daha", tw: "\n…以及另外 {} 個原因", total - 6);
    }
    s
}

fn proc_row(d: &Data, key: String, depth: u8, name: String, members: &[&Proc], expandable: bool, expanded: bool) -> Row {
    let cpu: f32 = members.iter().map(|p| p.cpu).sum();
    let mem: u64 = members.iter().map(|p| p.mem).sum();
    let disk: f64 = members.iter().map(|p| p.disk).sum();
    let net: f64 = members.iter().map(|p| p.net).sum();
    let gpu: f32 = members.iter().map(|p| p.gpu).fold(0.0, f32::max);
    let sev = members.iter().flat_map(|p| p.reasons.iter()).map(|r| r.sev).max().unwrap_or(0);
    let status = if members.iter().all(|p| d.suspended.contains(&p.pid)) {
        t!("Приостановлен", "Suspended", ja: "中断中", pt: "Suspenso", zh: "已挂起", es: "Suspendido", de: "Angehalten", fr: "Suspendu", tr: "Askıya alınmış", tw: "已暫停")
    } else if members.iter().all(|p| d.efficiency.contains(&p.pid)) {
        t!("Эффективность", "Efficiency", ja: "効率", pt: "Eficiência", zh: "能效", es: "Eficiencia", de: "Effizienz", fr: "Efficacité", tr: "Verimlilik", tw: "效率")
    } else {
        ""
    };
    let etw = d.etw.is_some();
    Row {
        key,
        depth,
        expandable,
        expanded,
        icon_path: members.iter().find_map(|p| p.exe.clone()),
        cells: vec![name, status.into(), fmt_cpu(cpu), fmt_mem_ru(mem), fmt_disk_ru(disk), fmt_net_ru(net, etw), if gpu >= 0.05 { format!("{}%", dec(gpu as f64, 0)) } else { "0%".into() }, suspect::label(sev).to_string()],
        heat: vec![None, None, Some((cpu as f64, 40.0)), Some((mem as f64, 1.5e9)), Some((disk, 5e6)), Some((net, 5e6)), Some((gpu as f64, 40.0)), None],
        sortv: vec![f64::NAN, f64::NAN, cpu as f64, mem as f64, disk, net, gpu as f64, sev as f64],
        sev,
        tip: tip_for(members, members.len() > 1),
        pids: members.iter().map(|p| p.pid).collect(),
        header: false,
        aux: String::new(),
    }
}

pub struct BuildCtx<'a> {
    pub page: Page,
    pub search: &'a str,
    pub expanded: &'a HashSet<String>,
    pub sort: (usize, bool),
}

fn matches(d: &Data, p: &Proc, q: &str) -> bool {
    p.name.to_lowercase().contains(q)
        || p.pid.to_string() == q
        || friendly(d, p).to_lowercase().contains(q)
        || p.exe.as_deref().and_then(|e| d.res.get(e)).is_some_and(|r| r.company.to_lowercase().contains(q))
        || p.title.as_deref().is_some_and(|t| t.to_lowercase().contains(q))
}

fn is_webview(p: &Proc) -> bool {
    p.name.eq_ignore_ascii_case("msedgewebview2.exe")
}

/// WebView2 processes are counted with the app that embeds them, not in one "msedgewebview2" pile: the parent chain
/// up to the first other program. Without a living parent the process stays on its own.
fn host_of<'a>(by_pid: &HashMap<u32, &'a Proc>, mut p: &'a Proc) -> &'a Proc {
    // shortcut: a reused parent PID is believed; compare start times if a wrong group is ever seen
    for _ in 0..8 {
        match by_pid.get(&p.ppid) {
            Some(&parent) if is_webview(p) => p = parent,
            _ => break,
        }
    }
    p
}

pub fn build_rows(d: &Data, c: &BuildCtx) -> Vec<Row> {
    let q = c.search.trim().to_lowercase();
    let mut rows: Vec<Row> = match c.page {
        Page::Processes => {
            let mut groups: HashMap<String, Vec<&Proc>> = HashMap::new();
            let by_pid: HashMap<u32, &Proc> = d.procs.iter().map(|p| (p.pid, p)).collect();
            for p in &d.procs {
                groups.entry(group_key(&host_of(&by_pid, p).name)).or_default().push(p);
            }
            let mut out: Vec<(Row, Vec<Row>)> = vec![];
            for (key, mut members) in groups {
                if !q.is_empty() && !members.iter().any(|p| matches(d, p, &q) || suspect::label(p.reasons.iter().map(|r| r.sev).max().unwrap_or(0)).to_lowercase().contains(&q)) {
                    continue;
                }
                members.sort_by(|a, b| is_webview(a).cmp(&is_webview(b)).then(b.cpu.total_cmp(&a.cpu))); // the app names the group
                let multi = members.len() > 1;
                let base = if members[0].name.eq_ignore_ascii_case("svchost.exe") { t!("Узел службы", "Service host", ja: "サービス ホスト", pt: "Host de serviço", zh: "服务主机", es: "Host de servicio", de: "Dienst-Host", fr: "Hôte de service", tr: "Hizmet ana bilgisayarı", tw: "服務主機").to_string() } else { friendly(d, members[0]) };
                let name = if multi { format!("{base} ({})", members.len()) } else if members[0].name.eq_ignore_ascii_case("svchost.exe") { child_name(d, members[0]) } else { members[0].title.clone().filter(|_| false).unwrap_or(base) };
                let expanded = multi && c.expanded.contains(&key);
                let head = proc_row(d, key.clone(), 0, name, &members, multi, expanded);
                let kids: Vec<Row> = if expanded {
                    members.iter().map(|p| proc_row(d, format!("{key}#{}", p.pid), 1, child_name(d, p), &[p], false, false)).collect()
                } else {
                    vec![]
                };
                out.push((head, kids));
            }
            // processes with a visible top-level window (what the search already reads the title of) go first, like Apps in Windows 11
            let titled: HashSet<u32> = d.procs.iter().filter(|p| p.title.is_some()).map(|p| p.pid).collect();
            let (mut windows, mut background): (Vec<_>, Vec<_>) = out.into_iter().partition(|(h, _)| h.pids.iter().any(|pid| titled.contains(pid)));
            sort_pairs(&mut windows, c.sort);
            sort_pairs(&mut background, c.sort);
            let flat = |v: Vec<(Row, Vec<Row>)>| -> Vec<Row> { v.into_iter().flat_map(|(h, k)| std::iter::once(h).chain(k)).collect() };
            let (windows, background) = (section(t!("Текущие окна", "Current windows", ja: "現在のウィンドウ", pt: "Janelas atuais", zh: "当前窗口", es: "Ventanas actuales", de: "Aktuelle Fenster", fr: "Fenêtres actuelles", tr: "Geçerli pencereler", tw: "目前視窗"), "section:windows", windows.len(), flat(windows)), section(t!("Фоновые процессы", "Background processes", ja: "バックグラウンド プロセス", pt: "Processos em segundo plano", zh: "后台进程", es: "Procesos en segundo plano", de: "Hintergrundprozesse", fr: "Processus en arrière-plan", tr: "Arka plan işlemleri", tw: "背景處理程序"), "section:background", background.len(), flat(background)));
            windows.into_iter().chain(background).collect()
        }
        Page::Users => {
            let mut groups: HashMap<String, Vec<&Proc>> = HashMap::new();
            for p in &d.procs {
                groups.entry(p.user.clone()).or_default().push(p);
            }
            let mut out: Vec<(Row, Vec<Row>)> = vec![];
            for (user, mut members) in groups {
                if !q.is_empty() && !user.to_lowercase().contains(&q) && !members.iter().any(|p| matches(d, p, &q)) {
                    continue;
                }
                members.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
                let key = format!("user:{user}");
                let expanded = c.expanded.contains(&key);
                let mut head = proc_row(d, key.clone(), 0, user.clone(), &members, true, expanded);
                head.cells[1] = members.len().to_string();
                head.sortv[1] = members.len() as f64;
                head.icon_path = None;
                head.tip = String::new();
                let kids: Vec<Row> = if expanded { members.iter().map(|p| proc_row(d, format!("{key}#{}", p.pid), 1, child_name(d, p), &[p], false, false)).collect() } else { vec![] };
                out.push((head, kids));
            }
            sort_pairs(&mut out, c.sort);
            out.into_iter().flat_map(|(h, k)| std::iter::once(h).chain(k)).collect()
        }
        Page::Details => d
            .procs
            .iter()
            .filter(|p| q.is_empty() || matches(d, p, &q))
            .map(|p| Row {
                key: p.pid.to_string(),
                icon_path: p.exe.clone(),
                cells: vec![p.name.clone(), p.pid.to_string(), (if d.suspended.contains(&p.pid) { t!("Приостановлен", "Suspended", ja: "中断中", pt: "Suspenso", zh: "已挂起", es: "Suspendido", de: "Angehalten", fr: "Suspendu", tr: "Askıya alınmış", tw: "已暫停") } else { t!("Выполняется", "Running", ja: "実行中", pt: "Em execução", zh: "正在运行", es: "En ejecución", de: "Wird ausgeführt", fr: "En cours d’exécution", tr: "Çalışıyor", tw: "執行中") }).into(), fmt_cpu(p.cpu), fmt_mem_ru(p.mem), fmt_mem_ru(p.commit), fmt_disk_ru(p.disk), process_cmd(d, p.pid)],
                sortv: vec![f64::NAN, p.pid as f64, f64::NAN, p.cpu as f64, p.mem as f64, p.commit as f64, p.disk, f64::NAN],
                pids: vec![p.pid],
                heat: vec![None; 8],
                ..Default::default()
            })
            .collect(),
        Page::Services => d
            .svcs
            .iter()
            .filter(|s| q.is_empty() || s.name.to_lowercase().contains(&q) || s.display.to_lowercase().contains(&q))
            .map(|s| Row {
                key: s.name.clone(),
                cells: vec![s.name.clone(), if s.pid != 0 { s.pid.to_string() } else { String::new() }, s.display.clone(), (if s.running { t!("Выполняется", "Running", ja: "実行中", pt: "Em execução", zh: "正在运行", es: "En ejecución", de: "Wird ausgeführt", fr: "En cours d’exécution", tr: "Çalışıyor", tw: "執行中") } else { t!("Остановлена", "Stopped", ja: "停止", pt: "Parado", zh: "已停止", es: "Detenido", de: "Beendet", fr: "Arrêté", tr: "Durmuş", tw: "已停止") }).into()],
                sortv: vec![f64::NAN, s.pid as f64, f64::NAN, f64::NAN],
                pids: vec![s.pid],
                heat: vec![None; 4],
                aux: s.name.clone(),
                ..Default::default()
            })
            .collect(),
        Page::Startup => d
            .startup
            .iter()
            .filter(|s| q.is_empty() || s.name.to_lowercase().contains(&q) || s.command.to_lowercase().contains(&q))
            .map(|s| {
                let exe = exe_from_command(&s.command);
                let company = exe.as_deref().and_then(|e| d.res.get(e)).map(|r| r.company).unwrap_or_default();
                // без администратора журнал загрузки не читается: «нет данных», а не «не замедляет»
                let impact = if d.is_admin { crate::startup::boot_impact(s, crate::startup::boot_log()) } else { None };
                let impact_txt = match impact {
                    Some(ms) => tf!("+{} с", "+{} s", ja: "+{} 秒", pt: "+{} s", zh: "+{} 秒", tr: "+{} sn", tw: "+{} 秒", dec(ms as f64 / 1000.0, 1)),
                    None if d.is_admin => "—".into(),
                    None => t!("нужен администратор", "administrator needed", ja: "管理者権限が必要です", pt: "requer administrador", zh: "需要管理员权限", es: "se necesita administrador", de: "Administrator erforderlich", fr: "droits d’administrateur requis", tr: "yönetici izni gerekiyor", tw: "需要系統管理員權限").into(),
                };
                Row {
                    key: s.key(),
                    icon_path: exe,
                    cells: vec![s.name.clone(), company, (if s.enabled { t!("Включено", "Enabled", ja: "有効", pt: "Ativada", zh: "已启用", es: "Habilitada", de: "Aktiviert", fr: "Activé", tr: "Etkin", tw: "已啟用") } else { t!("Отключено", "Disabled", ja: "無効", pt: "Desativada", zh: "已禁用", es: "Deshabilitada", de: "Deaktiviert", fr: "Désactivé", tr: "Devre dışı", tw: "已停用") }).into(), impact_txt, s.command.clone()],
                    sortv: vec![f64::NAN, f64::NAN, f64::NAN, impact.unwrap_or(0) as f64, f64::NAN],
                    heat: vec![None; 5],
                    tip: tf!("Источник: {}.{}", "Source: {}.{}", ja: "ソース: {}.{}", pt: "Fonte: {}.{}", zh: "来源：{}.{}", es: "Origen: {}.{}", de: "Quelle: {}.{}", fr: "Source : {}.{}", tr: "Kaynak: {}.{}", tw: "來源：{}.{}", s.source_label(), if s.needs_admin() && !d.is_admin { t!(" Для изменения нужны права администратора.", " Administrator rights are needed to change it.", ja: " 変更するには管理者権限が必要です。", pt: " São necessários direitos de administrador para alterar isso.", zh: " 更改此项需要管理员权限。", es: " Se necesitan permisos de administrador para cambiarlo.", de: " Zum Ändern sind Administratorrechte erforderlich.", fr: " Les droits d’administrateur sont requis pour le modifier.", tr: " Değiştirmek için yönetici izni gerekiyor.", tw: " 變更此項目需要系統管理員權限。") } else { "" }),
                    ..Default::default()
                }
            })
            .collect(),
        Page::Boost => crate::boost::ALL
            .iter()
            .map(|&id| {
                use crate::boost::State;
                let st = crate::boost::state(id, d.is_admin);
                let text = match &st {
                    State::On => t!("Включено", "On", ja: "オン", pt: "Ligado", zh: "开", es: "Activado", de: "Ein", fr: "Activé", tr: "Açık", tw: "開啟").to_string(),
                    State::Off => t!("Выключено", "Off", ja: "オフ", pt: "Desligado", zh: "关", es: "Desactivado", de: "Aus", fr: "Désactivé", tr: "Kapalı", tw: "關閉").to_string(),
                    State::Busy => t!("Выполняется…", "Running…", ja: "実行中…", pt: "Executando…", zh: "正在运行…", es: "En ejecución…", de: "Wird ausgeführt …", fr: "En cours d’exécution…", tr: "Çalışıyor…", tw: "執行中…").to_string(),
                    State::Info(s) => s.clone(),
                    State::Unavailable(s) => tf!("Недоступно: {s}", "Unavailable: {s}", ja: "利用できません: {s}", pt: "Indisponível: {s}", zh: "不可用：{s}", es: "No disponible: {s}", de: "Nicht verfügbar: {s}", fr: "Indisponible : {s}", tr: "Kullanılamıyor: {s}", tw: "無法使用：{s}"),
                };
                Row {
                    key: id.key().into(),
                    cells: vec![id.title().into(), text, id.desc().into()],
                    sortv: vec![f64::NAN; 3],
                    heat: vec![None; 3],
                    tip: id.desc().into(),
                    ..Default::default()
                }
            })
            .collect(),
        Page::History => d
            .hist
            .iter()
            .filter(|h| q.is_empty() || h.iter().any(|c| c.to_lowercase().contains(&q)))
            .map(|h| Row {
                key: h[0].clone(),
                cells: h.clone(),
                sortv: vec![f64::NAN, h[1].parse().unwrap_or(0.0), h[2].parse().unwrap_or(0.0), h[3].parse().unwrap_or(0.0), h[4].parse().unwrap_or(0.0), f64::NAN],
                heat: vec![None; 6],
                ..Default::default()
            })
            .collect(),
        Page::Rules => d
            .rules
            .iter()
            .enumerate()
            .map(|(i, r)| Row {
                key: i.to_string(),
                cells: vec![
                    if r.proc == "*" { t!("любой", "any", ja: "任意", pt: "qualquer", zh: "任意", es: "cualquiera", de: "beliebig", fr: "toute", tr: "herhangi biri", tw: "任意").into() } else { r.proc.clone() },
                    if !r.enabled { t!("Отключено", "Disabled", ja: "無効", pt: "Desativada", zh: "已禁用", es: "Desactivada", de: "Deaktiviert", fr: "Désactivée", tr: "Devre dışı", tw: "已停用", ko: "사용 안 함").into() } else if matches!(r.act, crate::store::RuleAct::Priority(_)) { t!("Пока процесс запущен", "While the process is running", ja: "プロセスの実行中", pt: "Enquanto o processo estiver em execução", zh: "进程运行时", es: "Mientras se ejecuta el proceso", de: "Solange der Prozess läuft", fr: "Pendant l’exécution du processus", tr: "İşlem çalışırken", tw: "處理程序執行時", ko: "프로세스 실행 중").into() } else { tf!("ЦП > {:.0}% дольше {} с", "CPU > {:.0}% for over {} s", ja: "CPU {:.0}% 超が {} 秒を超えて継続", pt: "CPU > {:.0}% por mais de {} s", zh: "CPU 超过 {:.0}% 持续 {} 秒以上", es: "CPU > {:.0}% durante más de {} s", de: "CPU > {:.0} % länger als {} s", fr: "Processeur > { :.0} % pendant plus de {} s", tr: "CPU %{:.0} düzeyini {} sn boyunca aştı", tw: "CPU 超過 {:.0}% 持續 {} 秒以上", r.cpu, r.secs) },
                    if let crate::store::RuleAct::Priority(class) = r.act { crate::sys::PRIORITIES.iter().find(|p| p.1 == class).map_or("—", |p| p.0).into() } else { (if r.act == crate::store::RuleAct::Lower { t!("Понизить приоритет", "Lower priority", ja: "優先度を下げる", pt: "Reduzir a prioridade", zh: "降低优先级", es: "Bajar prioridad", de: "Priorität senken", fr: "Réduire la priorité", tr: "Önceliği düşür", tw: "降低優先順序") } else { t!("Уведомить", "Notify", ja: "通知", pt: "Avisar", zh: "通知", es: "Avisar", de: "Benachrichtigen", fr: "Avertir", tr: "Bildir", tw: "通知") }).into() },
                    r.hits.to_string(),
                ],
                sortv: vec![f64::NAN, f64::NAN, f64::NAN, r.hits as f64],
                heat: vec![None; 4],
                ..Default::default()
            })
            .collect(),
        _ => vec![],
    };
    if !matches!(c.page, Page::Processes | Page::Users | Page::Boost) {
        let (ci, desc) = c.sort;
        rows.sort_by(|a, b| {
            let o = cmp_cells(a, b, ci);
            if desc { o.reverse() } else { o }
        });
    }
    rows
}

/// A section of the Processes page: its heading (with the number of processes) and then its rows; nothing when the section is empty.
fn section(title: &str, key: &str, n: usize, rows: Vec<Row>) -> Vec<Row> {
    if rows.is_empty() {
        return vec![];
    }
    let head = Row { key: key.into(), header: true, cells: vec![format!("{title} ({n})")], ..Default::default() };
    std::iter::once(head).chain(rows).collect()
}

/// The row to land on when the keys point at `t`: `t` itself, or the nearest one that is not a heading (in the direction
/// of travel, else the other way). `t` stays when every row is a heading.
pub fn skip_header(rows: &[Row], t: usize, down: bool) -> usize {
    let ahead = if down { (t..rows.len()).find(|&i| !rows[i].header) } else { (0..=t.min(rows.len().saturating_sub(1))).rev().find(|&i| !rows[i].header) };
    ahead.or_else(|| if down { (0..t).rev().find(|&i| !rows[i].header) } else { (t + 1..rows.len()).find(|&i| !rows[i].header) }).unwrap_or(t)
}

fn cmp_cells(a: &Row, b: &Row, ci: usize) -> std::cmp::Ordering {
    let (x, y) = (a.sortv.get(ci).copied().unwrap_or(f64::NAN), b.sortv.get(ci).copied().unwrap_or(f64::NAN));
    if x.is_nan() || y.is_nan() {
        a.cells.get(ci).map(|s| s.to_lowercase()).cmp(&b.cells.get(ci).map(|s| s.to_lowercase()))
    } else {
        x.total_cmp(&y)
    }
}

fn sort_pairs(v: &mut [(Row, Vec<Row>)], sort: (usize, bool)) {
    let (ci, desc) = sort;
    let ord = |a: &Row, b: &Row| {
        let o = cmp_cells(a, b, ci);
        if desc { o.reverse() } else { o }
    };
    v.sort_by(|a, b| ord(&a.0, &b.0));
    for (_, kids) in v.iter_mut() {
        kids.sort_by(|a, b| ord(a, b));
    }
}

/// Keeps the rows in the order the user is looking at (and pointing at / selecting) while the numbers keep
/// refreshing, so the list does not jump under the cursor every tick. Rows that appeared meanwhile go right
/// after their group head (keys are `group#pid`) or, for brand-new groups, at the end.
pub fn keep_order(rows: Vec<Row>, order: &[String]) -> Vec<Row> {
    let pos: HashMap<&str, usize> = order.iter().enumerate().map(|(i, k)| (k.as_str(), i)).collect();
    let tail = (order.len() * 2) as f64 + 2.0;
    let mut ranked: Vec<(f64, usize, Row)> = rows
        .into_iter()
        .enumerate()
        .map(|(i, r)| {
            let rank = if let Some(&p) = pos.get(r.key.as_str()) {
                p as f64 * 2.0
            } else if let Some((parent, _)) = r.key.split_once('#')
                && let Some(&p) = pos.get(parent)
            {
                p as f64 * 2.0 + 1.0
            } else {
                tail
            };
            (rank, i, r)
        })
        .collect();
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    ranked.into_iter().map(|(_, _, r)| r).collect()
}

/// Путь к исполняемому файлу из команды автозагрузки (в кавычках или до первого пробела после «.exe»).
pub fn exe_from_command(cmd: &str) -> Option<String> {
    let c = cmd.trim();
    let path = if let Some(rest) = c.strip_prefix('"') {
        rest.split('"').next()?.to_string()
    } else {
        let l = c.to_lowercase();
        let end = l.find(".exe").map(|i| i + 4).unwrap_or(c.len());
        c[..end].to_string()
    };
    let path = path.replace("%windir%", &std::env::var("WINDIR").unwrap_or_default());
    (!path.is_empty() && path.contains('\\')).then_some(path)
}

#[cfg(test)]
mod tests {
    #[test]
    fn webview_processes_belong_to_their_app() {
        let proc = |pid, ppid, name: &str| super::Proc {
            pid, ppid, name: name.into(), exe: None, cpu: 0.0, avg: 0.0,
            mem: 0, commit: 0, disk: 0.0, net: 0.0, gpu: 0.0,
            reasons: vec![], title: None, user: String::new(),
        };
        let wv = "msedgewebview2.exe";
        let procs = [proc(1, 0, "app.exe"), proc(2, 1, wv), proc(3, 2, wv), proc(4, 99, wv), proc(5, 1, "child.exe")];
        let by_pid = procs.iter().map(|p| (p.pid, p)).collect();
        let host = |i: usize| super::host_of(&by_pid, &procs[i]).pid;
        assert_eq!((host(2), host(3), host(4)), (1, 4, 5));
    }

    use super::*;

    #[test]
    fn priority_rules_show_the_action_and_disabled_state() {
        let mut d = Data::new(crate::store::Settings::default());
        crate::store::set_priority_rule(&mut d.rules, "app.exe", crate::sys::PRIORITIES[1].1);
        let expanded = HashSet::new();
        let ctx = BuildCtx { page: Page::Rules, search: "", expanded: &expanded, sort: default_sort(Page::Rules) };
        let enabled = build_rows(&d, &ctx);
        assert_eq!(enabled[0].cells[0], "app.exe");
        assert_eq!(enabled[0].cells[2], crate::sys::PRIORITIES[1].0);
        assert!(!enabled[0].cells[1].contains("CPU"));
        d.rules[0].enabled = false;
        let disabled = build_rows(&d, &ctx);
        assert_ne!(enabled[0].cells[1], disabled[0].cells[1]);
        assert_eq!(enabled[0].cells[2], disabled[0].cells[2]);
    }

    fn plain(key: &str) -> Row {
        Row { key: key.into(), ..Default::default() }
    }

    #[test]
    fn sections_have_a_heading_only_when_they_have_rows() {
        assert!(section("S", "s", 0, vec![]).is_empty());
        let rows = section("Current windows", "section:windows", 2, vec![plain("a"), plain("b")]);
        assert_eq!(rows.len(), 3);
        assert!(rows[0].header && !rows[1].header && !rows[2].header);
        assert_eq!(rows[0].cells[0], "Current windows (2)");
    }

    #[test]
    fn keys_skip_the_section_headings() {
        let head = |k: &str| Row { key: k.into(), header: true, ..Default::default() };
        // 0 heading, 1 a, 2 b, 3 heading, 4 c
        let rows = vec![head("h1"), plain("a"), plain("b"), head("h2"), plain("c")];
        assert_eq!(skip_header(&rows, 0, true), 1, "Home lands on the first process");
        assert_eq!(skip_header(&rows, 0, false), 1, "Up from the first process stays on it");
        assert_eq!(skip_header(&rows, 3, true), 4, "Down over the second heading");
        assert_eq!(skip_header(&rows, 3, false), 2, "Up over the second heading");
        assert_eq!(skip_header(&rows, 2, true), 2);
        assert_eq!(skip_header(&rows, 4, true), 4);
        assert_eq!(skip_header(&[head("h")], 0, true), 0);
    }

    #[test]
    fn processes_page_puts_windows_first_and_sorts_each_section() {
        let mut d = Data::new(crate::store::Settings::default());
        d.refresh();
        // a fake window on the first two processes, so both sections exist whatever the machine runs
        for p in d.procs.iter_mut().take(2) {
            p.title = Some("w".into());
        }
        let exp = HashSet::new();
        let rows = build_rows(&d, &BuildCtx { page: Page::Processes, search: "", expanded: &exp, sort: default_sort(Page::Processes) });
        let heads: Vec<usize> = rows.iter().enumerate().filter(|(_, r)| r.header).map(|(i, _)| i).collect();
        assert_eq!(heads.len(), 2);
        assert_eq!(rows[heads[0]].key, "section:windows");
        assert_eq!(rows[heads[1]].key, "section:background");
        for sec in [&rows[heads[0] + 1..heads[1]], &rows[heads[1] + 1..]] {
            assert!(sec.iter().all(|r| !r.header));
            let cpu: Vec<f64> = sec.iter().filter(|r| r.depth == 0).map(|r| r.sortv[2]).collect();
            assert!(cpu.windows(2).all(|w| w[0] >= w[1]), "each section is sorted by CPU");
        }
        // the processes with a window are in the first section
        let first: HashSet<u32> = rows[heads[0] + 1..heads[1]].iter().flat_map(|r| r.pids.iter().copied()).collect();
        assert!(d.procs.iter().take(2).all(|p| first.contains(&p.pid)));
        // a search that only matches a background process leaves just that section
        let pid = d.procs.iter().find(|p| !first.contains(&p.pid)).map(|p| p.pid.to_string()).expect("a process without a window");
        let found = build_rows(&d, &BuildCtx { page: Page::Processes, search: &pid, expanded: &exp, sort: default_sort(Page::Processes) });
        let at = found.iter().position(|r| !r.header && r.pids.iter().any(|p| p.to_string() == pid)).expect("the searched process is listed");
        assert_eq!(found[..at].iter().rev().find(|r| r.header).map(|r| r.key.as_str()), Some("section:background"));
    }

    #[test]
    fn exe_extraction() {
        assert_eq!(exe_from_command(r#""C:\Program Files\X\x.exe" --silent"#).as_deref(), Some(r"C:\Program Files\X\x.exe"));
        assert_eq!(exe_from_command(r"C:\Tools\a.exe -k b").as_deref(), Some(r"C:\Tools\a.exe"));
        assert_eq!(exe_from_command("cmd /c foo"), None);
    }

    #[test]
    fn number_formats_use_comma() {
        assert_eq!(fmt_cpu(2.04), "2,0%");
        assert_eq!(fmt_cpu(0.01), "0%");
        assert_eq!(fmt_mem_ru(3_746_000_000), "3 572 МБ");
        assert_eq!(fmt_mem_ru(73 * 1_048_576 + 100_000), "73,1 МБ");
        assert_eq!(fmt_disk_ru(0.0), "0 МБ/с");
        assert_eq!(fmt_net_ru(1.0, false), "—");
    }

    #[test]
    fn every_page_with_table_has_valid_default_sort() {
        for p in [Page::Processes, Page::Users, Page::Details, Page::Services, Page::Startup, Page::History, Page::Rules] {
            assert!(default_sort(p).0 < columns(p).len(), "{p:?}");
        }
    }

    #[test]
    fn details_show_the_commit_size() {
        let mut d = Data::new(crate::store::Settings::default());
        d.refresh();
        let me = d.procs.iter().find(|p| p.pid == std::process::id()).expect("свой процесс");
        assert!(me.commit > 0, "a running process holds some commit charge");
        let cols = columns(Page::Details);
        let at = cols.iter().position(|c| c.title == "Выделено").expect("the Commit size column");
        let rows = build_rows(&d, &BuildCtx { page: Page::Details, search: "", expanded: &HashSet::new(), sort: default_sort(Page::Details) });
        assert!(rows.iter().all(|r| r.cells.len() == cols.len() && r.sortv.len() == cols.len() && r.heat.len() == cols.len()));
        let row = rows.iter().find(|r| r.pids == [std::process::id()]).expect("своя строка");
        assert_eq!(row.cells[at], fmt_mem_ru(me.commit));
    }

    #[test]
    fn users_page_groups_processes_by_account() {
        let mut d = Data::new(crate::store::Settings::default());
        d.refresh();
        let me = d.procs.iter().find(|p| p.pid == std::process::id()).expect("свой процесс").user.clone();
        assert!(!me.is_empty() && me != "СИСТЕМА", "свой токен должен читаться: {me}");
        let mut exp = HashSet::new();
        let rows = build_rows(&d, &BuildCtx { page: Page::Users, search: "", expanded: &exp, sort: default_sort(Page::Users) });
        assert!(rows.iter().all(|r| r.depth == 0 && r.expandable));
        let mine = rows.iter().find(|r| r.cells[0] == me).expect("строка текущего пользователя");
        assert!(mine.pids.contains(&std::process::id()));
        exp.insert(mine.key.clone());
        let rows2 = build_rows(&d, &BuildCtx { page: Page::Users, search: "", expanded: &exp, sort: default_sort(Page::Users) });
        assert!(rows2.iter().filter(|r| r.depth == 1).count() == mine.pids.len());
    }

    fn r(key: &str, depth: u8) -> Row {
        Row { key: key.into(), depth, ..Default::default() }
    }

    #[test]
    fn keep_order_stabilises_rows_while_the_list_refreshes() {
        let old: Vec<String> = ["b", "a", "c"].iter().map(|s| s.to_string()).collect();
        let rows = vec![r("a", 0), r("c", 0), r("b", 0)];
        let keys = |v: Vec<Row>| v.into_iter().map(|r| r.key).collect::<Vec<_>>();
        assert_eq!(keys(keep_order(rows, &old)), ["b", "a", "c"]);
        // an expanded group inserts its new child right under the head, not at the bottom
        let old: Vec<String> = ["b", "a", "c"].iter().map(|s| s.to_string()).collect();
        let rows = vec![r("a", 0), r("a#2", 1), r("c", 0), r("b", 0), r("new", 0), r("new2", 0)];
        assert_eq!(keys(keep_order(rows, &old)), ["b", "a", "a#2", "c", "new", "new2"]);
    }

    #[test]
    fn processes_rows_group_and_expand() {
        let mut d = Data::new(crate::store::Settings::default());
        d.refresh();
        let exp: HashSet<String> = HashSet::new();
        let ctx = BuildCtx { page: Page::Processes, search: "", expanded: &exp, sort: default_sort(Page::Processes) };
        let rows = build_rows(&d, &ctx);
        assert!(!rows.is_empty() && rows.iter().all(|r| r.depth == 0));
        let multi = rows.iter().find(|r| r.expandable).expect("есть группа из нескольких процессов");
        let mut exp2 = HashSet::new();
        exp2.insert(multi.key.clone());
        let ctx2 = BuildCtx { page: Page::Processes, search: "", expanded: &exp2, sort: default_sort(Page::Processes) };
        let rows2 = build_rows(&d, &ctx2);
        assert!(rows2.len() > rows.len());
        assert!(rows2.iter().any(|r| r.depth == 1));
        // поиск по PID находит нужную группу
        let pid = std::process::id().to_string();
        let ctx3 = BuildCtx { page: Page::Processes, search: &pid, expanded: &exp, sort: default_sort(Page::Processes) };
        assert!(build_rows(&d, &ctx3).iter().any(|r| r.pids.contains(&std::process::id())));
    }
}
