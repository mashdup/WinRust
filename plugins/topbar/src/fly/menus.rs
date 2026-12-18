//! topbar flyouts: context menus and the output device list.
//! (split out of fly.rs; shares its items through `super::*`).

use super::*;

/// The right-click menu's items for a network: (label, what it does: 0 connect, 1 disconnect, 2 forget, 3 known networks).
pub(super) fn ctx_items(ssid: &str) -> Vec<(&'static str, u8)> {
    NETS.with_borrow(|n| {
        let Some(n) = n.iter().find(|n| n.ssid == ssid) else { return vec![] };
        let mut v = vec![if n.connected { (t!("Отключиться", "Disconnect", ja: "切断", pt: "Desconectar", zh: "断开连接", es: "Desconectar", de: "Trennen", fr: "Déconnecter", tr: "Bağlantıyı kes", tw: "中斷連線"), 1) } else { (t!("Подключиться", "Connect", ja: "接続", pt: "Conectar", zh: "连接", es: "Conectar", de: "Verbinden", fr: "Connecter", tr: "Bağlan", tw: "連線"), 0) }];
        if n.profile.is_some() {
            v.push((t!("Забыть сеть", "Forget network", ja: "ネットワークを削除", pt: "Esquecer rede", zh: "忘记网络", es: "Olvidar red", de: "Netzwerk entfernen", fr: "Oublier le réseau", tr: "Ağı unut", tw: "忘記網路"), 2));
        }
        v.push((t!("Известные сети…", "Known networks…", ja: "既知のネットワーク…", pt: "Redes conhecidas…", zh: "已知网络…", es: "Redes conocidas…", de: "Bekannte Netzwerke …", fr: "Réseaux connus…", tr: "Bilinen ağlar…", tw: "已知網路…"), 3));
        v
    })
}

pub(super) fn ctx_rects() -> Vec<(RECT, Act)> {
    CTX.with_borrow(|c| match c {
        Some((ssid, x, y, _)) => (0..ctx_items(ssid).len() as i32).map(|j| (RECT { left: x + sc(6), top: y + sc(6 + CTX_ROW * j), right: x + sc(CTX_W - 6), bottom: y + sc(6 + CTX_ROW * (j + 1)) }, Act::Ctx(j as u8))).collect(),
        None => vec![],
    })
}

pub(super) fn r(l: i32, t: i32, rr: i32, b: i32) -> RECT {
    RECT { left: sc(l), top: sc(t), right: sc(rr), bottom: sc(b) }
}

/// The tile's corner button: Wi-Fi's network list, the settings pages of Bluetooth and the hotspot.
pub(super) fn more(tile: u8) -> Option<Act> {
    match tile {
        0 => Some(Act::WifiMore),
        1 => Some(Act::Settings("ms-settings:bluetooth")),
        6 => Some(Act::Settings("ms-settings:network-mobilehotspot")),
        _ => None,
    }
}

/// Start's power buttons, left to right: lock, sleep, hibernate (where the PC can), restart, shut down.
pub(super) fn power_order() -> &'static [u8] {
    static HIB: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *HIB.get_or_init(winrust_common::power::can_hibernate) { &[0, 1, 4, 2, 3] } else { &[0, 1, 2, 3] }
}

/// A power button's icon and what it is called.
pub(super) fn power_face(p: u8) -> (&'static str, &'static str) {
    match p {
        0 => ("\u{E72E}", t!("Заблокировать", "Lock", ja: "ロック", pt: "Bloquear", zh: "锁定")),
        1 => ("\u{E708}", t!("Сон", "Sleep", ja: "スリープ", pt: "Suspender", zh: "睡眠")),
        2 => ("\u{E777}", t!("Перезагрузка", "Restart", ja: "再起動", pt: "Reiniciar", zh: "重启")),
        3 => ("\u{E7E8}", t!("Завершение работы", "Shut down", ja: "シャットダウン", pt: "Desligar", zh: "关机")),
        // Segoe Fluent's half-drawn power ring; the older icon font has no such glyph, so a clock there
        _ => (if winrust_common::style::icon_face() == "Segoe Fluent Icons" { "\u{F83D}" } else { "\u{E823}" }, t!("Гибернация", "Hibernate", ja: "休止状態", pt: "Hibernar", zh: "休眠")),
    }
}

/// Menu flyout above the bar, centered on screen x `cx`. `pick` gets the index of the chosen item (not called on cancel).
/// A right click while a menu is open replaces it.
pub fn menu(cx: i32, head: Option<(HICON, &'static str, String, String)>, items: Vec<MItem>, pick: impl FnOnce(usize) + 'static) {
    MENU_ADD.set((0, MENU_ADD.get().0));
    if is_open(Kind::Menu) {
        close_now();
    }
    MITEMS.set(items);
    MHEAD.set(head);
    MHEAD_ACT.set(None);
    MPICK.set(Some(Box::new(pick)));
    MCLOSE.set(None);
    MKEYS.set((String::new(), Vec::new()));
    MENU_X.set(if vert() { cx } else { cx - sc(mw()) / 2 }); // along a side bar it holds the anchor y
    toggle(Kind::Menu);
}

/// What the × of a closable row of the menu just opened does: gets that row's index. The menu closes, nothing is picked.
pub fn menu_closer(close: impl FnOnce(usize) + 'static) {
    MCLOSE.set(Some(Box::new(close)));
}

/// What clicking the header of the menu just opened does (nothing unless set). The menu closes immediately, nothing is picked.
pub fn menu_header(act: impl FnOnce() + 'static) {
    MHEAD_ACT.set(Some(Box::new(act)));
}

pub(super) fn menu_head_rect(w: i32) -> RECT {
    r(6, 6, w - 6, MHEAD_H)
}

/// The × of a closable menu row, at its right end (logical px; the row runs from `t` to `b`).
pub(super) fn close_box(w: i32, t: i32, b: i32) -> RECT {
    let s = (b - t - 8).clamp(14, 28);
    r(w - 12 - s, (t + b - s) / 2, w - 12, (t + b + s) / 2)
}

/// Letters that pick an item of the menu just opened, by its index ("" = none, two letters = typed one after the other).
pub fn menu_keys(keys: Vec<&'static str>) {
    // shown after the name: the letters were there but nothing told which (#321)
    MITEMS.with_borrow_mut(|items| {
        for (it, k) in items.iter_mut().zip(&keys).filter(|(_, k)| !k.is_empty()) {
            it.label += &format!(" ({})", k.to_uppercase());
        }
    });
    MKEYS.set((String::new(), keys));
}

/// (top, bottom) of each menu item in logical px, and the panel height.
pub(super) fn menu_rows() -> (Vec<(i32, i32)>, i32) {
    let mut y = if MHEAD.with_borrow(|h| h.is_some()) { mhead_h() + 9 } else { 6 };
    // a long menu on a small or scaled screen gets lower rows instead of running off it
    let row = MITEMS.with_borrow(|m| {
        let seps = m.iter().filter(|i| i.sep).count() as i32;
        let room = (unsafe { GetSystemMetrics(SM_CYSCREEN) } - bar_h() - sc(24)) * 100 / sc(100).max(1);
        ((room - y - 6 - 9 * seps) / (m.len() as i32).max(1)).clamp(22, mrow())
    });
    let rows = MITEMS.with_borrow(|m| {
        m.iter()
            .map(|it| {
                if it.sep {
                    y += 9;
                }
                y += row;
                (y - row, y)
            })
            .collect()
    });
    (rows, y + 6)
}

/// Right-click menu of an empty spot of the bar.
pub fn context_menu(x: i32) {
    let pu = crate::purge_installed();
    let mut items = vec![
        MItem::new(t!("Параметры Windows", "Windows Settings", ja: "Windows の設定", pt: "Configurações do Windows", zh: "Windows 设置", es: "Configuración de Windows", de: "Windows-Einstellungen", fr: "Paramètres Windows", tr: "Windows Ayarları", tw: "Windows 設定")).hint("Win+I"),
        MItem::new(t!("Персонализация", "Personalization", ja: "個人用設定", pt: "Personalização", zh: "个性化", es: "Personalización", de: "Personalisierung", fr: "Personnalisation", tr: "Kişiselleştirme", tw: "個人化", ko: "개인 설정")),
        MItem::new(t!("Диспетчер задач", "Task Manager", ja: "タスク マネージャー", pt: "Gerenciador de Tarefas", zh: "任务管理器", es: "Administrador de tareas", de: "Task-Manager", fr: "Gestionnaire des tâches", tr: "Görev Yöneticisi", tw: "工作管理員")).hint("Ctrl+Shift+Esc").sep(),
        MItem::new(t!("Чистильщик диска", "Disk Cleaner", ja: "ディスク クリーナー", pt: "Limpador de Disco", zh: "磁盘清理", es: "Limpiador de disco", de: "Datenträgerbereinigung", fr: "Nettoyage de disque", tr: "Disk Temizleyici", tw: "磁碟清理工具")),
        MItem::new(t!("Безопасное извлечение устройств", "Safely remove hardware", ja: "ハードウェアの安全な取り外し", pt: "Remover hardware com segurança", zh: "安全删除硬件", es: "Quitar hardware de forma segura", de: "Hardware sicher entfernen", fr: "Retirer le périphérique en toute sécurité", tr: "Donanımı güvenle kaldır", tw: "安全地移除硬體")),
        MItem::new(t!("Настройки панели", "Bar settings", ja: "バーの設定", pt: "Configurações da barra", zh: "任务栏设置", es: "Configuración de la barra", de: "Leisteneinstellungen", fr: "Paramètres de la barre", tr: "Çubuk ayarları", tw: "工作列設定", ko: "작업 표시줄 설정")),
        MItem::new(t!("Закрыть панель", "Close the bar", ja: "バーを閉じる", pt: "Fechar a barra", zh: "关闭任务栏", es: "Cerrar la barra", de: "Leiste schließen", fr: "Fermer la barre", tr: "Çubuğu kapat", tw: "關閉工作列")).danger().sep(),
    ];
    // What each row does, by its place: the numbers the match below knows (the last row closes the bar).
    let mut ids: Vec<usize> = (0..items.len()).collect();
    // Oxid's own settings (a program next to the bar), above the bar's
    let glass = if crate::mac() { std::env::current_exe().ok().map(|p| p.with_file_name("oxid-settings.exe")).filter(|p| p.exists()) } else { None };
    let op = i18n::style::bar_opacity();
    if !crate::mac() {
        // one click steps the bar through 100 / 85 / 70 / 55 / 40 %, no need to open the settings (the glass has its own)
        items.insert(items.len() - 1, MItem::new(tf!("Прозрачность панели: {} % (сменить)", "Bar opacity: {} % (next)", ja: "バーの不透明度: {} % (次へ)", pt: "Opacidade da barra: {} % (próxima)", zh: "任务栏不透明度：{} %（切换）", op)));
        ids.insert(ids.len() - 1, 6);
    }
    if glass.is_some() {
        items.insert(5, MItem::new(t!("Настройки Oxid", "Oxid settings", ja: "Oxid の設定", pt: "Configurações do Oxid", zh: "Oxid 设置")));
        ids.insert(5, 50);
    }
    if pu {
        items.insert(items.len() - 1, MItem::new(t!("Удалить мусор Windows (необратимо)", "Remove Windows junk (irreversible)", ja: "Windows の不要なものを削除 (元に戻せません)", pt: "Remover lixo do Windows (irreversível)", zh: "删除 Windows 垃圾文件（不可恢复）", es: "Quitar la basura de Windows (irreversible)", de: "Windows-Ballast entfernen (nicht umkehrbar)", fr: "Supprimer les éléments superflus de Windows (irréversible)", tr: "Windows kalıntılarını sil (geri alınamaz)", tw: "清除 Windows 垃圾檔案（無法復原）")).danger());
        ids.insert(ids.len() - 1, 99);
    }
    menu(x, None, items, move |i| unsafe {
        let i = ids.get(i).copied().unwrap_or(usize::MAX);
        match i {
            6 => {
                let steps = [100u8, 85, 70, 55, 40];
                let next = steps.iter().position(|&v| v == op).map_or(0, |k| (k + 1) % steps.len());
                i18n::style::set_bar_opacity(steps[next]);
                crate::settings::relook(false);
            }
            0 => open(&wide("ms-settings:")),
            1 => open(&wide("ms-settings:personalization")),
            // with rtaskmgr-win32 installed this is our task manager; a full path because explorer.exe does not search PATH
            2 => open(&wide(&format!(r"{}\System32\taskmgr.exe", std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())))),
            3 => open_cleaner(),
            99 => crate::open_purge(),
            50 => _ = glass.as_ref().map(|exe| Command::new(exe).spawn()),
            // Explorer's tray icon is gone with its taskbar; this is the dialog behind it (#303)
            4 => _ = Command::new("rundll32.exe").args(["shell32.dll,Control_RunDLL", "hotplug.dll"]).spawn(),
            5 => crate::bar_settings(),
            _ => crate::close_bar(), // quits the bar, brings the Windows taskbar back
        }
    });
}

/// Right-click menu of a Start app: open, open as administrator, show the shortcut's folder.
pub(super) unsafe fn app_menu(hw: HWND, i: usize, x: i32, y: i32) {
    if let Some(&ai) = filtered().get(i) {
        app_menu_of(hw, ai, x, y);
    }
}

/// The same menu for the app `ai` of APPS: a row of the list, or a tile of the favourites over it (macOS style).
pub(super) unsafe fn app_menu_of(hw: HWND, ai: usize, x: i32, y: i32) {
    let Some(lnk) = APPS.lock().unwrap().get(ai).map(|a| a.path.clone()) else { return };
    let m = CreatePopupMenu();
    let path = wstr(&lnk);
    if path.starts_with(GROUP) {
        DestroyMenu(m);
        return;
    }
    let file = !path.starts_with("shell:");
    let admin = admin::Launcher::for_app(&lnk, &path);
    let pin_label = if start_pinned(&path) { t!("Убрать из Пуска", "Remove from Start", ja: "スタートから削除", pt: "Remover do Iniciar", zh: "从开始菜单移除", es: "Quitar de Inicio", de: "Aus Start entfernen", fr: "Retirer de Démarrer", tr: "Başlat'tan kaldır", tw: "從開始功能表移除") } else { t!("Добавить в Пуск", "Add to Start", ja: "スタートに追加", pt: "Adicionar ao Iniciar", zh: "添加到开始菜单", es: "Agregar a Inicio", de: "Zu Start hinzufügen", fr: "Ajouter à Démarrer", tr: "Başlat'a ekle", tw: "新增至開始功能表", ko: "시작 메뉴에 추가") };
    let menu = [
        (1, t!("Открыть", "Open", ja: "開く", pt: "Abrir", zh: "打开", es: "Abrir", de: "Öffnen", fr: "Ouvrir", tr: "Aç", tw: "開啟", ko: "열기")),
        (2, t!("Запуск от имени администратора", "Run as administrator", ja: "管理者として実行", pt: "Executar como administrador", zh: "以管理员身份运行", es: "Ejecutar como administrador", de: "Als Administrator ausführen", fr: "Exécuter en tant qu’administrateur", tr: "Yönetici olarak çalıştır", tw: "以系統管理員身分執行", ko: "관리자 권한으로 실행")),
        (3, t!("Расположение файла", "Open file location", ja: "ファイルの場所を開く", pt: "Abrir local do arquivo", zh: "打开文件所在位置", es: "Abrir ubicación del archivo", de: "Dateispeicherort öffnen", fr: "Ouvrir l’emplacement du fichier", tr: "Dosya konumunu aç", tw: "開啟檔案位置")),
        (4, pin_label),
    ];
    for (id, label) in menu {
        if file || id != 3 {
            let flags = if id == 2 && admin.is_none() { MF_GRAYED } else { MF_STRING };
            AppendMenuW(m, flags, id, wide(label).as_ptr());
        }
    }
    let mut pt = POINT { x, y };
    ClientToScreen(hw, &mut pt);
    let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hw, null());
    DestroyMenu(m);
    match cmd {
        1 => {
            run_act(Act::Fav(ai), zeroed(), 0); // opens it and closes Start
            return;
        }
        2 => {
            if let Some(admin) = admin { admin.launch(); }
            return;
        }
        3 => {
            let p = String::from_utf16_lossy(&lnk[..lnk.len().saturating_sub(1)]);
            winrust_common::reveal(&p);
        }
        4 => {
            start_toggle(&path);
            return; // stay open, the list just changed
        }
        _ => return,
    }
    close();
}

pub(super) fn output_title() -> &'static str {
    t!("Вывод звука", "Audio output", ja: "音声出力", pt: "Saída de áudio", zh: "音频输出")
}

pub(super) fn output_items(devices: &[winrust_common::audio::Dev]) -> Vec<MItem> {
    devices.iter().enumerate().map(|(i, dev)| {
        // Prefix duplicates so the number survives truncation on a narrow menu.
        let same = |d: &&winrust_common::audio::Dev| d.name == dev.name;
        let label = if devices.iter().filter(same).nth(1).is_some() {
            format!("{}. {}", devices[..i].iter().filter(same).count() + 1, dev.name)
        } else {
            dev.name.clone()
        };
        MItem::new(label).on(dev.default)
    }).collect()
}

/// The sound outputs to pick from. `back`: opened from the quick settings, which return once a device is picked.
pub(crate) unsafe fn output_menu(back: bool) {
    use winrust_common::audio;
    let devices = audio::devices(false);
    if devices.is_empty() {
        let msg = t!("Нет доступных устройств вывода", "No audio outputs available", ja: "使用可能な出力デバイスがありません", pt: "Nenhuma saída disponível", zh: "没有可用的音频输出设备");
        MessageBoxW(FH.get(), wide(msg).as_ptr(), wide(output_title()).as_ptr(), MB_OK | MB_ICONINFORMATION);
        return;
    }
    let mut pt: POINT = zeroed();
    GetCursorPos(&mut pt);
    MENU_ADD.set((if devices.iter().any(|d| d.name.chars().count() > 26) { 80 } else { 0 }, 0));
    let head = (null_mut(), "\u{E767}", output_title().into(), String::new());
    // Keep the original IDs even if a headset disconnects while the menu is open.
    menu(if vert() { pt.y } else { pt.x }, Some(head), output_items(&devices), move |i| {
        let Some(dev) = devices.get(i) else { return };
        let current = audio::default_device(false).and_then(|d| audio::dev_id(&d));
        if current.as_ref() != Some(&dev.id) && !audio::set_default(&dev.id) {
            let msg = t!("Не удалось сменить устройство вывода", "Could not switch audio output", ja: "音声出力を切り替えられませんでした", pt: "Não foi possível trocar a saída de áudio", zh: "切换音频输出失败，请检查设备连接");
            MessageBoxW(null_mut(), wide(msg).as_ptr(), wide(output_title()).as_ptr(), MB_OK | MB_ICONWARNING);
        }
        if back {
            toggle(Kind::Quick);
        }
    });
}
