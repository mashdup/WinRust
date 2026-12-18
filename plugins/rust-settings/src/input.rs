//! rust-settings: clicks, navigation and running commands.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

pub(super) static MAIN: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// The row under client y (device px), None above the rows or past the last one.
pub(super) fn row_at_scrolled(a: &App, y: i32) -> Option<usize> {
    let p = |v: i32| (v as f64 * (a.dpi as f64 / 96.0)) as i32;
    if y < p(ROWS_TOP - 8) {
        return None;
    }
    let rows = &a.pages.get(a.page)?.rows;
    row_at(y + p(a.scroll), p(ROWS_TOP), p(ROW_H), rows.len())
}

pub(super) fn click(x: i32, y: i32, cw: i32) -> Option<Act> {
    APP.with_borrow(|a| {
        let p = |v: i32| (v as f64 * (a.dpi as f64 / 96.0)) as i32;
        if x < p(SIDE) {
            return row_at(y, p(NAV_TOP), p(NAV_H), a.pages.len()).map(Act::Page);
        }
        let rows = &a.pages.get(a.page)?.rows;
        match rows.get(row_at_scrolled(a, y)?)? {
            Row::Cycle(_, _, op) if listed(*op) => Some(Act::Pick(*op, row_at_scrolled(a, y)?)),
            Row::Cycle(_, _, op) => Some(Act::Do(*op)),
            Row::Slider(_, src) => {
                let (l, r) = track(cw, a.dpi);
                (x >= l - p(12) && x <= r + p(12)).then(|| Act::Volume(slider_value(x, l, r), *src))
            }
            Row::Item(_, _, cmd) => Some(Act::Cmd(cmd.clone())),
            Row::Arrange(_) => Some(Act::Arr(x, y)),
            Row::Toggle { key, name, on_when, default, .. } => {
                let on = is_on(sys::dword(HKEY_CURRENT_USER, key, name), *on_when, *default);
                Some(Act::Flip(key, name, if on { 1 - on_when } else { *on_when }))
            }
            Row::Wifi(n, _) => Some(Act::Wifi(n.clone())),
            Row::Menu(e) => Some(Act::Menu(e.clsid.clone(), !e.on)),
            Row::Optional(id, ..) => Some(Act::Cmd(Cmd::PickUpdate(id.clone()))),
            Row::Adapter(ad, _) => Some(Act::Adapter(ad.name.clone())),
            Row::Switch(_, _, op) => Some(Act::Do(*op)),
            Row::Info(..) | Row::Header(_) => None,
        }
    })
}

/// Ends the confirmation of a display change: `keep` saves the mode, otherwise the saved one comes back.
pub(super) unsafe fn finish_confirm(hwnd: HWND, keep: bool) {
    unsafe {
        KillTimer(hwnd, 1);
        APP.with_borrow_mut(|a| a.pending = 0);
        match (keep, display::current()) {
            (true, Some(m)) => {
                display::apply(m, true);
            }
            _ => display::revert(),
        }
        InvalidateRect(hwnd, null(), 0);
    }
}

/// The rows that act on a click (the others open a list, see `choose`).
pub(super) unsafe fn display_or_mute(_hwnd: HWND, op: Op) {
    match op {
        Op::Mute => audio::set_mute(false, !audio::muted(false).unwrap_or(false)),
        Op::MicMute => audio::set_mute(true, !audio::muted(true).unwrap_or(false)),
        Op::Primary => drop(display::make_primary()),
        Op::BarHere => {
            // the topbar reads the list once a second
            if let (Some(key), Some(on)) = (display::selected_key(), bar_here_on()) {
                let _ = winrust_common::bar_displays::set_hidden(&key, on);
            }
            bar_here_changed();
        }
        Op::Hdr => {
            if let Some(on) = display::hdr() {
                display::set_hdr(!on);
            }
        }
        Op::Bt => {
            if let Some(on) = bt::state().bt {
                bt::set_bluetooth(!on, ping);
            }
        }
        Op::Air => {
            if let Some(on) = bt::state().air {
                bt::set_airplane(!on, ping);
            }
        }
        Op::Hot => {
            if let Some(on) = hotspot::state().on {
                hotspot::set(!on, ping);
            }
        }
        Op::HotName => unsafe { open_prompt(_hwnd, Prompt::HotName) },
        Op::HotPass => unsafe { open_prompt(_hwnd, Prompt::HotPass) },
        Op::Proxy => unsafe { open_prompt(_hwnd, Prompt::Proxy(false)) },
        Op::Pac => unsafe { open_prompt(_hwnd, Prompt::Proxy(true)) },
        Op::WinRustAutoUpdate => {
            if let Some(on) = winrust_autoupdate_on() {
                set_winrust_autoupdate(!on);
            }
        }
        _ => {}
    }
}

/// Asks the window (from any thread) to read the page again.
pub(super) fn ping() {
    unsafe { PostMessageW(MAIN.load(std::sync::atomic::Ordering::Relaxed) as HWND, WM_REFRESH, 0, 0) };
}

/// Shows `s` in the bottom bar and reads the page again (from any thread).
pub(super) fn note(s: String) {
    let b = Box::into_raw(Box::new(s));
    if unsafe { PostMessageW(MAIN.load(std::sync::atomic::Ordering::Relaxed) as HWND, WM_NOTE, 0, b as isize) } == 0 {
        drop(unsafe { Box::from_raw(b) });
    }
}

/// Reads the rows of the page on screen again (not while a list is open or something is being dragged). The rows are read
/// outside the borrow of the state: the Win32/COM calls that read them can run the window procedure (STA message pumping).
pub(super) unsafe fn refresh_page(hwnd: HWND) {
    unsafe {
        let (page, busy, mut apps) = APP.with_borrow_mut(|a| (a.page, a.pick.is_some() || a.drag.is_some() || a.arr.is_some(), a.apps.take()));
        let (rows, layout) = if busy { (None, None) } else { (dynamic(page, &mut apps), (page == 0).then(display::layout)) };
        APP.with_borrow_mut(|a| {
            a.apps = apps;
            if let Some(l) = layout {
                a.layout = l;
            }
            if let Some(rows) = rows {
                if let Some(p) = a.pages.get_mut(page) {
                    p.rows = rows;
                }
                a.hover = a.hover.filter(|&i| a.pages.get(a.page).is_some_and(|p| i < p.rows.len()));
            }
        });
        clamp_scroll(hwnd, 0);
        InvalidateRect(hwnd, null(), 0);
    }
}

/// Opens page `i` (the pages that change by themselves are read fresh).
pub(super) unsafe fn goto(hwnd: HWND, i: usize) {
    unsafe {
        close_prompt(hwnd);
        let search = GetDlgItem(hwnd, APP_SEARCH);
        if !search.is_null() {
            SetFocus(hwnd);
            DestroyWindow(search);
        }
        APP.with_borrow_mut(|a| {
            (a.pick, a.armed) = (None, None);
            (a.page, a.scroll, a.hover) = (i, 0, None);
            a.app_query.clear();
            if i == APPS_PAGE {
                a.apps = None; // read the programs again
            }
            if i == SECURITY_PAGE {
                security::forget();
            }
        });
        match i {
            APPS_PAGE => open_app_search(hwnd),
            NET_PAGE => {
                wifi::scan();
                hotspot::refresh(ping);
            }
            BT_PAGE => bt::refresh(ping),
            2 => {
                if ext::TEMP_BYTES.load(std::sync::atomic::Ordering::Relaxed) == u64::MAX {
                    ext::measure_temp(ping);
                }
                ext::measure_bin(ping);
            }
            _ => {}
        }
        refresh_page(hwnd);
    }
}

pub(super) fn once_more(label: &str) -> bool {
    APP.with_borrow_mut(|a| {
        let again = a.armed.as_deref() == Some(label);
        a.armed = if again { None } else { Some(label.to_string()) };
        again
    })
}

/// What a click on an `Item` row does.
pub(super) unsafe fn run_cmd(hwnd: HWND, label: &str, cmd: Cmd) {
    unsafe {
        let say = |m: String| APP.with_borrow_mut(|a| a.msg = Some(m));
        match cmd {
            // destructive ones need a second click on the same row
            Cmd::Uninstall(c, _) => {
                if once_more(label) {
                    say(if ext::uninstall(&c) { tf!("Запущено удаление «{}»", "Uninstalling \"{}\"", ja: "「{}」をアンインストールしています", pt: "Desinstalando \"{}\"", zh: "正在卸载“{}”", es: "Desinstalando «{}»", de: "„{}“ wird deinstalliert", fr: "Désinstallation de « {} »", tr: "\"{}\" kaldırılıyor", tw: "正在解除安裝「{}」", label) } else { tf!("Не удалось запустить удаление «{}»", "Could not start uninstalling \"{}\"", ja: "「{}」のアンインストールを開始できませんでした", pt: "Não foi possível iniciar a desinstalação de \"{}\"", zh: "无法开始卸载“{}”", es: "No se pudo iniciar la desinstalación de «{}»", de: "Deinstallation von „{}“ konnte nicht gestartet werden", fr: "Impossible de démarrer la désinstallation de « {} »", tr: "\"{}\" kaldırma işlemi başlatılamadı", tw: "無法開始解除安裝「{}」", label) });
                }
            }
            Cmd::Restore(path) => {
                if once_more(label) {
                    security::restore(path);
                }
            }
            // never removes: a second click used to unpair the headset someone was trying to connect (#768)
            Cmd::BtDevice(_) => bt::connect(label.to_string(), ping),
            c => {
                APP.with_borrow_mut(|a| a.armed = None);
                match c {
                    Cmd::Vpn(v) => {
                        let name = v.name.clone();
                        if v.on {
                            std::thread::spawn(move || {
                                ext::hang_up(&name);
                                note(tf!("VPN «{}» отключён", "VPN \"{}\" disconnected", ja: "VPN「{}」を切断しました", pt: "VPN \"{}\" desconectada", zh: "VPN“{}”已断开", es: "VPN «{}» desconectada", de: "VPN „{}“ getrennt", fr: "VPN « {} » déconnecté", tr: "VPN \"{}\" bağlantısı kesildi", tw: "VPN「{}」已中斷連線", name));
                            });
                        } else {
                            say(tf!("Подключение к «{}»…", "Connecting to \"{}\"…", ja: "「{}」に接続中…", pt: "Conectando a \"{}\"…", zh: "正在连接“{}”…", es: "Conectando a «{}»…", de: "Verbindung mit „{}“ wird hergestellt …", fr: "Connexion à « {} »…", tr: "\"{}\" ağına bağlanılıyor…", tw: "正在連線至「{}”…", name));
                            std::thread::spawn(move || note(ext::dial(&name, v.pbk.as_deref()).map_or_else(|e| e, |_| tf!("VPN «{}» подключён", "VPN \"{}\" connected", ja: "VPN「{}」に接続しました", pt: "VPN \"{}\" conectada", zh: "VPN“{}”已连接", es: "VPN «{}» conectada", de: "VPN „{}“ verbunden", fr: "VPN « {} » connecté", tr: "VPN \"{}\" bağlandı", tw: "VPN「{}」已連線", name))));
                        }
                    }
                    Cmd::CleanTemp => {
                        say(t!("Очистка…", "Cleaning…", ja: "クリーンアップ中…", pt: "Limpando…", zh: "正在清理…", es: "Limpiando…", de: "Bereinigung läuft …", fr: "Nettoyage…", tr: "Temizleniyor…", tw: "正在清理…").into());
                        ext::clean_temp(note);
                    }
                    Cmd::Wallpaper => {
                        if sys::pick_wallpaper(hwnd).is_ok() {
                            say(t!("Обои изменены", "Wallpaper changed", ja: "壁紙を変更しました", pt: "Plano de fundo alterado", es: "Fondo de pantalla cambiado", de: "Hintergrundbild geändert", fr: "Fond d’écran modifié", tr: "Duvar kâğıdı değiştirildi", tw: "桌布已變更").into());
                        }
                    }
                    Cmd::Defender(args) => security::defender(args.iter().map(|a| a.to_string()).collect()),
                    Cmd::ScanFolder => {
                        if let Some(folder) = sys::pick_folder(hwnd) {
                            security::defender(["-Scan", "-ScanType", "3", "-File"].iter().map(|a| a.to_string()).chain([folder]).collect());
                        }
                    }
                    Cmd::Protection => {
                        use windows_sys::Win32::UI::Shell::ShellExecuteW;
                        ShellExecuteW(hwnd, wide("open").as_ptr(), wide("windowsdefender://threatsettings").as_ptr(), null(), null(), SW_SHOWNORMAL);
                    }
                    Cmd::DefaultApps => {
                        use windows_sys::Win32::UI::Shell::ShellExecuteW;
                        let (op, page) = (wide("open"), wide("ms-settings:defaultapps"));
                        ShellExecuteW(null_mut(), op.as_ptr(), page.as_ptr(), null(), null(), SW_SHOWNORMAL);
                    }
                    Cmd::EmptyBin => {
                        if ext::empty_bin(hwnd) {
                            say(t!("Корзина очищена", "Recycle Bin emptied", ja: "ごみ箱を空にしました", pt: "Lixeira esvaziada", zh: "回收站已清空", es: "Papelera de reciclaje vaciada", de: "Papierkorb geleert", fr: "Corbeille vidée", tr: "Geri Dönüşüm Kutusu boşaltıldı", tw: "資源回收筒已清空").into());
                        }
                    }
                    Cmd::BtPair(id) => {
                        say(t!("Сопряжение…", "Pairing…", ja: "ペアリング中…", pt: "Pareando…", zh: "正在配对…", es: "Emparejando…", de: "Koppeln …", fr: "Association…", tr: "Eşleştiriliyor…", tw: "正在配對…").into());
                        bt::pair(id, ping);
                    }
                    Cmd::BtScan => {
                        bt::scan(ping);
                        ping();
                    }
                    Cmd::BtFiles(arg) => {
                        if std::process::Command::new("fsquirt.exe").arg(arg).spawn().is_err() {
                            say(t!("Мастер передачи файлов Bluetooth (fsquirt.exe) не найден", "The Bluetooth file transfer wizard (fsquirt.exe) was not found", ja: "Bluetooth ファイル転送ウィザード (fsquirt.exe) が見つかりません", pt: "O assistente de transferência de arquivos Bluetooth (fsquirt.exe) não foi encontrado", zh: "找不到蓝牙文件传输向导（fsquirt.exe）", es: "No se encontró el asistente de transferencia de archivos Bluetooth (fsquirt.exe)", de: "Der Bluetooth-Dateiübertragungs-Assistent (fsquirt.exe) wurde nicht gefunden", fr: "L’assistant de transfert de fichiers Bluetooth (fsquirt.exe) est introuvable", tr: "Bluetooth dosya aktarım sihirbazı (fsquirt.exe) bulunamadı", tw: "找不到藍牙檔案傳輸精靈（fsquirt.exe）").into());
                        }
                    }
                    Cmd::Check => {
                        wu::check(ping);
                        ping();
                    }
                    Cmd::AppsSort => {
                        BY_DATE.fetch_xor(true, std::sync::atomic::Ordering::Relaxed);
                        ping();
                    }
                    Cmd::Install | Cmd::InstallPicked => {
                        wu::install(matches!(c, Cmd::InstallPicked), ping);
                        ping();
                    }
                    Cmd::PickUpdate(id) => wu::pick(&id),
                    Cmd::Uninstall(..) | Cmd::BtDevice(_) | Cmd::Restore(_) => {}
                }
            }
        }
        refresh_page(hwnd);
    }
}

/// Scrolls the rows by `by` logical px, keeping them inside their range (also after a resize).
pub(super) unsafe fn clamp_scroll(hwnd: HWND, by: i32) {
    unsafe {
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        APP.with_borrow_mut(|a| {
            let n = a.pages.get(a.page).map_or(0, |p| p.rows.len());
            a.scroll = (a.scroll + by).clamp(0, max_scroll(n, rc.bottom * 96 / a.dpi.max(1)));
        });
    }
}
