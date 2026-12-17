//! The Security page: state read through the Security Center and the registry, scans through Defender's own command line
//! tool. Turning protection off stays in Windows' window: Tamper Protection refuses any other program.
use super::*;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering::SeqCst},
};

static BUSY: AtomicBool = AtomicBool::new(false);
/// The threat history; None until it is read (again).
static THREATS: Mutex<Option<Vec<Threat>>> = Mutex::new(None);
static READING: AtomicBool = AtomicBool::new(false);
const NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, PartialEq)]
struct Threat {
    name: String,
    date: String,
    action: String,
    quarantined: bool,
    path: String,
}

/// The newest detections out of `wevtutil ... /f:xml` (newest event first; one detection logs several events).
fn parse(xml: &str) -> Vec<Threat> {
    let (mut seen, mut out) = (vec![], vec![]);
    for event in xml.split("<Event ").skip(1) {
        let data = |name: &str| {
            let start = format!("<Data Name='{name}'>");
            let v = event.split_once(&start).and_then(|x| x.1.split_once("</Data>")).map_or("", |x| x.0);
            v.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
        };
        let id = data("Detection ID");
        if id.is_empty() || seen.contains(&id) || out.len() == 8 {
            continue;
        }
        seen.push(id);
        let date: String = data("Detection Time").chars().take(10).collect();
        let path = data("Path");
        // one detection may list several things ("file:_a; process:_..."): the first is the file
        let first = path.split("; ").next().unwrap_or("");
        out.push(Threat { name: data("Threat Name"), date, action: data("Action Name"), quarantined: data("Action ID") == "2", path: first.split_once(":_").map_or(first, |x| x.1).to_string() });
    }
    out
}

fn read_threats() {
    if READING.swap(true, SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        use std::os::windows::process::CommandExt;
        let exe = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default()).join(r"System32\wevtutil.exe");
        let args = ["qe", "Microsoft-Windows-Windows Defender/Operational", "/q:*[System[(EventID=1116 or EventID=1117)]]", "/c:100", "/rd:true", "/f:xml", "/uni:true"];
        let xml = std::process::Command::new(exe).args(args).creation_flags(NO_WINDOW).output().map_or_else(|_| vec![], |o| o.stdout);
        let wide: Vec<u16> = xml.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        *THREATS.lock().unwrap() = Some(parse(&String::from_utf16_lossy(&wide)));
        READING.store(false, SeqCst);
        ping();
    });
}

/// The next look at the page reads the history again.
pub(super) fn forget() {
    *THREATS.lock().unwrap() = None;
}

#[repr(C)]
#[derive(Default)]
struct TpmInfo {
    struct_version: u32,
    tpm_version: u32,
    interface: u32,
    revision: u32,
}

#[link(name = "tbs")]
unsafe extern "system" {
    fn Tbsi_GetDeviceInfo(size: u32, info: *mut TpmInfo) -> u32;
}

fn tpm() -> Option<&'static str> {
    let mut i = TpmInfo::default();
    (unsafe { Tbsi_GetDeviceInfo(size_of::<TpmInfo>() as u32, &mut i) } == 0).then_some(if i.tpm_version == 2 { "2.0" } else { "1.2" })
}

const DEFENDER: &str = r"SOFTWARE\Microsoft\Windows Defender";

#[link(name = "wscapi")]
unsafe extern "system" {
    fn WscGetSecurityProviderHealth(providers: u32, health: *mut i32) -> i32;
}

/// wscapi.dll exists (Windows Server has none). It is delay-loaded, so calling into a missing one would end the process.
fn security_center() -> bool {
    use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    static OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OK.get_or_init(|| !unsafe { LoadLibraryExW(windows_sys::w!("wscapi.dll"), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) }.is_null())
}

/// 1 = firewall, 4 = antivirus; the Security Center counts third-party products too.
fn health(provider: u32) -> String {
    let mut h = -1;
    let result = if security_center() { unsafe { WscGetSecurityProviderHealth(provider, &mut h) } } else { -1 };
    match (result, h) {
        (0, 0) => t!("в порядке", "OK", ja: "正常", pt: "OK", zh: "正常", es: "correcto", de: "in Ordnung", fr: "OK", tr: "sorun yok", tw: "正常", ko: "정상").into(),
        (0, _) => t!("требует внимания", "needs attention", ja: "要確認", pt: "requer atenção", zh: "需要注意", es: "requiere atención", de: "Aufmerksamkeit erforderlich", fr: "attention requise", tr: "dikkat gerekiyor", tw: "需要注意", ko: "확인 필요").into(),
        _ => t!("неизвестно", "unknown", ja: "不明", pt: "desconhecido", zh: "未知", es: "desconocido", de: "unbekannt", fr: "inconnu", tr: "bilinmiyor", tw: "未知", ko: "알 수 없음").into(),
    }
}

pub(super) fn rows() -> Vec<Row> {
    let realtime_off = sys::dword(HKEY_LOCAL_MACHINE, &format!(r"{DEFENDER}\Real-Time Protection"), "DisableRealtimeMonitoring") == Some(1);
    let version = sys::string(HKEY_LOCAL_MACHINE, &format!(r"{DEFENDER}\Signature Updates"), "AVSignatureVersion").unwrap_or_else(|| t!("неизвестно", "unknown", ja: "不明", pt: "desconhecido", zh: "未知", es: "desconocido", de: "unbekannt", fr: "inconnu", tr: "bilinmiyor", tw: "未知", ko: "알 수 없음").into());
    let busy = |idle: &str| if BUSY.load(SeqCst) { t!("выполняется…", "working…", ja: "実行中…", pt: "em andamento…", zh: "正在进行…", es: "en curso…", de: "läuft …", fr: "en cours…", tr: "sürüyor…", tw: "進行中…", ko: "진행 중…").to_string() } else { idle.to_string() };
    let on = |x: bool| -> String { if x { t!("включена", "on", ja: "オン", pt: "ativada", zh: "已开启", es: "activada", de: "ein", fr: "activée", tr: "açık", tw: "開啟", ko: "켜짐") } else { t!("выключена", "off", ja: "オフ", pt: "desativada", zh: "已关闭", es: "desactivada", de: "aus", fr: "désactivée", tr: "kapalı", tw: "關閉", ko: "꺼짐") }.into() };
    let hklm = |key: &str, name: &str| sys::dword(HKEY_LOCAL_MACHINE, key, name);
    // absent means on; "Off" or the policy turn it off
    let smartscreen = sys::string(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer", "SmartScreenEnabled").is_none_or(|v| v != "Off") && hklm(r"SOFTWARE\Policies\Microsoft\Windows\System", "EnableSmartScreen") != Some(0);
    let mut rows = vec![
        Row::Header(t!("Защита", "Protection", ja: "保護", pt: "Proteção", zh: "保护", es: "Protección", de: "Schutz", fr: "Protection", tr: "Koruma", tw: "保護", ko: "보호").into()),
        Row::Info(t!("Антивирус", "Antivirus", ja: "ウイルス対策", pt: "Antivírus", zh: "防病毒", es: "Antivirus", de: "Virenschutz", fr: "Antivirus", tr: "Virüsten koruma", tw: "防毒", ko: "바이러스 백신").into(), health(4)),
        Row::Info(t!("Брандмауэр", "Firewall", ja: "ファイアウォール", pt: "Firewall", zh: "防火墙", es: "Firewall", de: "Firewall", fr: "Pare-feu", tr: "Güvenlik duvarı", tw: "防火牆", ko: "방화벽").into(), health(1)),
        Row::Info(t!("Защита в реальном времени", "Real-time protection", ja: "リアルタイム保護", pt: "Proteção em tempo real", zh: "实时保护", es: "Protección en tiempo real", de: "Echtzeitschutz", fr: "Protection en temps réel", tr: "Gerçek zamanlı koruma", tw: "即時保護", ko: "실시간 보호").into(), on(!realtime_off)),
        Row::Info(t!("Версия вирусных баз", "Virus definitions", ja: "ウイルス定義", pt: "Definições de vírus", zh: "病毒定义版本", es: "Definiciones de virus", de: "Virendefinitionen", fr: "Définitions de virus", tr: "Virüs tanımları", tw: "病毒定義", ko: "바이러스 정의").into(), version),
        Row::Header(t!("Действия", "Actions", ja: "操作", pt: "Ações", zh: "操作", es: "Acciones", de: "Aktionen", fr: "Actions", tr: "İşlemler", tw: "動作", ko: "작업").into()),
        Row::Item(t!("Быстрая проверка", "Quick scan", ja: "クイック スキャン", pt: "Verificação rápida", zh: "快速扫描", es: "Examen rápido", de: "Schnellüberprüfung", fr: "Analyse rapide", tr: "Hızlı tarama", tw: "快速掃描", ko: "빠른 검사").into(), busy(""), Cmd::Defender(&["-Scan", "-ScanType", "1"])),
        Row::Item(t!("Полная проверка", "Full scan", ja: "フル スキャン", pt: "Verificação completa", zh: "全面扫描", es: "Examen completo", de: "Vollständige Überprüfung", fr: "Analyse complète", tr: "Tam tarama", tw: "完整掃描", ko: "전체 검사").into(), busy(t!("может идти часами", "can take hours", ja: "数時間かかることがあります", pt: "pode levar horas", zh: "可能需要数小时", es: "puede tardar horas", de: "kann Stunden dauern", fr: "peut durer des heures", tr: "saatler sürebilir", tw: "可能需要數小時", ko: "몇 시간이 걸릴 수 있음")), Cmd::Defender(&["-Scan", "-ScanType", "2"])),
        Row::Item(t!("Проверить папку…", "Scan a folder…", ja: "フォルダーをスキャン…", pt: "Verificar uma pasta…", zh: "扫描文件夹…", es: "Examinar una carpeta…", de: "Ordner überprüfen …", fr: "Analyser un dossier…", tr: "Klasör tara…", tw: "掃描資料夾…", ko: "폴더 검사…").into(), busy(""), Cmd::ScanFolder),
        Row::Item(t!("Обновить вирусные базы", "Update virus definitions", ja: "ウイルス定義を更新", pt: "Atualizar definições de vírus", zh: "更新病毒定义", es: "Actualizar definiciones de virus", de: "Virendefinitionen aktualisieren", fr: "Mettre à jour les définitions", tr: "Virüs tanımlarını güncelle", tw: "更新病毒定義", ko: "바이러스 정의 업데이트").into(), busy(""), Cmd::Defender(&["-SignatureUpdate"])),
        Row::Item(t!("Включить или выключить защиту…", "Turn protection on or off…", ja: "保護のオン/オフを切り替える…", pt: "Ativar ou desativar a proteção…", zh: "开启或关闭保护…", es: "Activar o desactivar la protección…", de: "Schutz ein- oder ausschalten …", fr: "Activer ou désactiver la protection…", tr: "Korumayı aç veya kapat…", tw: "開啟或關閉保護…", ko: "보호 켜기/끄기…").into(), t!("только в окне Windows", "only in the Windows window", ja: "Windows の画面でのみ", pt: "somente na janela do Windows", zh: "只能在 Windows 窗口中", es: "solo en la ventana de Windows", de: "nur im Windows-Fenster", fr: "uniquement dans la fenêtre Windows", tr: "yalnızca Windows penceresinde", tw: "只能在 Windows 視窗中", ko: "Windows 창에서만 가능").into(), Cmd::Protection),
        Row::Header(t!("Защита устройства", "Device protection", ja: "デバイスの保護", pt: "Proteção do dispositivo", zh: "设备保护", es: "Protección del dispositivo", de: "Geräteschutz", fr: "Protection de l’appareil", tr: "Aygıt koruması", tw: "裝置防護", ko: "장치 보호").into()),
        Row::Info("SmartScreen".into(), on(smartscreen)),
        Row::Info(t!("Целостность памяти", "Memory integrity", ja: "メモリ整合性", pt: "Integridade da memória", zh: "内存完整性", es: "Integridad de memoria", de: "Speicherintegrität", fr: "Intégrité de la mémoire", tr: "Bellek bütünlüğü", tw: "記憶體完整性", ko: "메모리 무결성").into(), on(hklm(r"SYSTEM\CurrentControlSet\Control\DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity", "Enabled") == Some(1))),
        Row::Info(t!("Безопасная загрузка", "Secure Boot", ja: "セキュア ブート", pt: "Inicialização segura", zh: "安全启动", es: "Arranque seguro", de: "Sicherer Start", fr: "Démarrage sécurisé", tr: "Güvenli Önyükleme", tw: "安全開機", ko: "보안 부팅").into(), on(hklm(r"SYSTEM\CurrentControlSet\Control\SecureBoot\State", "UEFISecureBootEnabled") == Some(1))),
        Row::Info("TPM".into(), tpm().map_or_else(|| t!("нет", "none", ja: "なし", pt: "ausente", zh: "无", es: "no hay", de: "keins", fr: "absent", tr: "yok", tw: "無", ko: "없음").into(), String::from)),
        Row::Header(t!("Журнал угроз", "Threat history", ja: "脅威の履歴", pt: "Histórico de ameaças", zh: "威胁历史记录", es: "Historial de amenazas", de: "Bedrohungsverlauf", fr: "Historique des menaces", tr: "Tehdit geçmişi", tw: "威脅記錄", ko: "위협 기록").into()),
    ];
    match &*THREATS.lock().unwrap() {
        Some(list) if list.is_empty() => rows.push(Row::Info(t!("Угроз не было", "No threats found", ja: "脅威はありません", pt: "Nenhuma ameaça", zh: "没有发现威胁", es: "Sin amenazas", de: "Keine Bedrohungen", fr: "Aucune menace", tr: "Tehdit yok", tw: "沒有發現威脅", ko: "위협 없음").into(), String::new())),
        Some(list) => {
            for t in list {
                let value = format!("{}  ·  {}", t.date, t.action);
                rows.push(if t.quarantined {
                    // the file name in the label: the second click is armed by label
                    let file = t.path.rsplit('\\').next().unwrap_or("");
                    Row::Item(format!("{}  ·  {file}", t.name), value, Cmd::Restore(t.path.clone()))
                } else {
                    Row::Info(t.name.clone(), value)
                });
                // the end of a long path says the most
                let skip = t.path.chars().count().saturating_sub(70);
                let tail: String = t.path.chars().skip(skip).collect();
                rows.push(Row::Info(String::new(), if skip > 0 { format!("…{tail}") } else { tail }));
            }
        }
        None => {
            read_threats();
            rows.push(Row::Info(t!("Читаю журнал…", "Reading the log…", ja: "ログを読み込み中…", pt: "Lendo o registro…", zh: "正在读取日志…", es: "Leyendo el registro…", de: "Protokoll wird gelesen …", fr: "Lecture du journal…", tr: "Günlük okunuyor…", tw: "正在讀取記錄…", ko: "로그를 읽는 중…").into(), String::new()));
        }
    }
    rows
}

/// Puts a quarantined file back. Defender allows that to an administrator only, so this asks through UAC.
pub(super) fn restore(path: String) {
    std::thread::spawn(move || {
        use windows_sys::Win32::{
            Foundation::CloseHandle,
            System::Threading::{INFINITE, WaitForSingleObject},
            UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
        };
        let exe = std::path::PathBuf::from(std::env::var_os("ProgramFiles").unwrap_or_default()).join(r"Windows Defender\MpCmdRun.exe");
        // a Windows path holds no quote, so quoting is all it needs
        let (verb, exe, args) = (wide("runas"), wide(&exe.to_string_lossy()), wide(&format!("-Restore -FilePath \"{path}\"")));
        let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
        info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        (info.lpVerb, info.lpFile, info.lpParameters) = (verb.as_ptr(), exe.as_ptr(), args.as_ptr());
        unsafe {
            if ShellExecuteExW(&mut info) != 0 && !info.hProcess.is_null() {
                WaitForSingleObject(info.hProcess, INFINITE);
                CloseHandle(info.hProcess);
            }
        }
        forget();
        note(if std::path::Path::new(&path).is_file() { t!("Файл восстановлен", "File restored", ja: "ファイルを復元しました", pt: "Arquivo restaurado", zh: "文件已还原", es: "Archivo restaurado", de: "Datei wiederhergestellt", fr: "Fichier restauré", tr: "Dosya geri yüklendi", tw: "檔案已還原", ko: "파일을 복원했습니다") } else { t!("Не восстановлено: отменено или файла уже нет в карантине", "Not restored: cancelled, or the file is no longer in quarantine", ja: "復元できませんでした: キャンセルされたか、検疫にありません", pt: "Não restaurado: cancelado ou o arquivo não está mais na quarentena", zh: "未还原：已取消，或文件已不在隔离区", es: "No restaurado: cancelado o el archivo ya no está en cuarentena", de: "Nicht wiederhergestellt: abgebrochen oder nicht mehr in Quarantäne", fr: "Non restauré : annulé ou fichier absent de la quarantaine", tr: "Geri yüklenmedi: iptal edildi veya dosya artık karantinada değil", tw: "未還原：已取消，或檔案已不在隔離區", ko: "복원하지 못했습니다: 취소했거나 격리 저장소에 없습니다") }.into());
    });
}

/// Runs MpCmdRun in the background, one at a time, and says in the bottom bar how it ended.
pub(super) fn defender(args: Vec<String>) {
    if BUSY.swap(true, SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        use std::os::windows::process::CommandExt;
        let exe = std::path::PathBuf::from(std::env::var_os("ProgramFiles").unwrap_or_default()).join(r"Windows Defender\MpCmdRun.exe");
        let ok = std::process::Command::new(exe).args(&args).creation_flags(NO_WINDOW).status().is_ok_and(|s| s.success());
        BUSY.store(false, SeqCst);
        forget();
        note(match (ok, args[0].as_str()) {
            (true, "-Scan") => t!("Готово: угроз не найдено", "Done: no threats found", ja: "完了: 脅威は見つかりませんでした", pt: "Concluído: nenhuma ameaça encontrada", zh: "完成：未发现威胁", es: "Listo: no se encontraron amenazas", de: "Fertig: keine Bedrohungen gefunden", fr: "Terminé : aucune menace détectée", tr: "Tamamlandı: tehdit bulunamadı", tw: "完成：未發現威脅", ko: "완료: 위협이 없습니다"),
            (true, _) => t!("Вирусные базы обновлены", "Virus definitions updated", ja: "ウイルス定義を更新しました", pt: "Definições de vírus atualizadas", zh: "病毒定义已更新", es: "Definiciones de virus actualizadas", de: "Virendefinitionen aktualisiert", fr: "Définitions de virus à jour", tr: "Virüs tanımları güncellendi", tw: "病毒定義已更新", ko: "바이러스 정의를 업데이트했습니다"),
            (false, _) => t!("Не получилось или найдены угрозы: откройте окно защиты", "Failed or threats found: open the protection window", ja: "失敗したか脅威が見つかりました: 保護の画面を開いてください", pt: "Falhou ou há ameaças: abra a janela de proteção", zh: "失败或发现威胁：请打开保护窗口", es: "Error o amenazas: abre la ventana de protección", de: "Fehlgeschlagen oder Bedrohungen gefunden: Schutzfenster öffnen", fr: "Échec ou menaces détectées : ouvrez la fenêtre de protection", tr: "Başarısız ya da tehdit bulundu: koruma penceresini açın", tw: "失敗或發現威脅：請開啟保護視窗", ko: "실패했거나 위협이 있습니다: 보호 창을 여세요"),
        }
        .into());
    });
    ping();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_row_per_detection_with_its_latest_action() {
        let event = |id: &str, action: &str| format!("<Event xmlns='x'><EventData><Data Name='Detection ID'>{id}</Data><Data Name='Detection Time'>2026-12-10T13:31:22Z</Data><Data Name='Threat Name'>Trojan:A&amp;B</Data><Data Name='Path'>file:_C:\\x.dll</Data><Data Name='Action Name'>{action}</Data><Data Name='Action ID'>2</Data></EventData></Event>");
        let got = parse(&(event("1", "Quarantine") + &event("1", "Not Applicable") + &event("2", "Remove")));
        assert_eq!(got.len(), 2);
        assert_eq!(got[0], Threat { name: "Trojan:A&B".into(), date: "2026-12-10".into(), action: "Quarantine".into(), quarantined: true, path: r"C:\x.dll".into() });
        assert!(parse("").is_empty());
    }
}
