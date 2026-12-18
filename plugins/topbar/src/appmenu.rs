//! topbar: the right click menu of a button and moving the bar between monitors.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

/// Starts the disk cleaner (rs-du, installed next to the task manager) elevated: it reads the raw volume.
/// Right-click menu of an app button, like the Windows taskbar's jump list: pin / unpin, close, end process.
pub(super) fn wstr_of(w: &[u16]) -> String {
    String::from_utf16_lossy(&w[..w.iter().position(|&c| c == 0).unwrap_or(w.len())])
}

/// "1 окно", "3 окна", "5 окон"; "1 window", "2 windows"; "3 个窗口" (no plural in Chinese).
pub(super) fn windows_ru(n: usize) -> String {
    use i18n::Lang;
    let w = match lang!() {
        Lang::En | Lang::Cs => if n == 1 { "window" } else { "windows" },
        Lang::Pt => if n == 1 { "janela" } else { "janelas" },
        Lang::Ja => "ウィンドウ",
        Lang::Zh => "个窗口",
        Lang::ZhTw => "個視窗",
        Lang::Tr => "pencere",
        Lang::Ko => "개 창",
        Lang::Fr => if n == 1 { "fenêtre" } else { "fenêtres" },
        Lang::De => "Fenster",
        Lang::Es => if n == 1 { "ventana" } else { "ventanas" },
        Lang::Ru => match (n % 10, n % 100) {
            (1, x) if x != 11 => "окно",
            (2..=4, x) if !(12..=14).contains(&x) => "окна",
            _ => "окон",
        },
    };
    format!("{n} {w}")
}

/// Right-click menu of the clock: the date and time and the notification settings (#126), opening at screen x `cx`.
pub(super) unsafe fn clock_menu(cx: i32) {
    let mut items = vec![
        fly::MItem::new(t!("Настройка даты и времени", "Adjust date and time", ja: "日付と時刻を調整する", pt: "Ajustar data e hora", es: "Ajustar fecha y hora", de: "Datum und Uhrzeit anpassen", fr: "Régler la date et l’heure", tr: "Tarih ve saati ayarla", tw: "調整日期和時間")),
        fly::MItem::new(t!("Параметры уведомлений", "Notification settings", ja: "通知の設定", pt: "Configurações de notificação", es: "Configuración de notificaciones", de: "Benachrichtigungseinstellungen", fr: "Paramètres des notifications", tr: "Bildirim ayarları", tw: "通知設定")),
    ];
    if !mac() {
        items.push(fly::MItem::new(t!("Показывать секунды", "Show seconds", ja: "秒を表示", pt: "Mostrar segundos", zh: "显示秒数", es: "Mostrar segundos", de: "Sekunden anzeigen", fr: "Afficher les secondes", tr: "Saniyeleri göster", tw: "顯示秒數", ko: "초 표시")).on(SHOW_SECONDS.get()));
    }
    fly::menu(cx, None, items, |i| {
        if i == 0 {
            // the classic applet opens at once with or without Explorer; the Settings page needs Explorer started first
            let _ = Command::new("control.exe").arg("timedate.cpl").creation_flags(NO_WINDOW).spawn();
        } else if i == 2 {
            toggle_seconds();
        } else {
            open(&wide("ms-settings:notifications"));
        }
    });
}

/// Right-click menu of an app button, like the Windows 11 jump list: the app on top, its windows (when there are several),
/// open / pin / Start, then close and end process in red.
pub(super) unsafe fn app_menu(hwnd: HWND, h: i32) {
    app_menu_on(hwnd, h, None);
}

/// The same menu for another monitor's bar: `on` is `(screen x, bar, bar at the top)`, and the menu opens there, over
/// that bar, instead of above the primary bar's button.
pub(super) unsafe fn app_menu_on(hwnd: HWND, h: i32, on: Option<(i32, RECT, bool)>) {
    #[derive(Clone, Copy)]
    enum A {
        Win(HWND),
        Open,
        CopyPath,
        Pin,
        Left,
        Right,
        Start,
        Monitor,
        Close,
        Kill,
        Color,
        NoColor,
    }
    let (wins, pin, bicon) = BTNS.with_borrow(|b| b.get(h as usize).map(|b| (b.wins.clone(), b.pin, b.icon)).unwrap_or((vec![], None, null_mut())));
    let exe = wins.first().map(|&w| exe_of(w)).unwrap_or_default();
    let (lnk, picon, manager_pin) = pin.and_then(|p| PINS.with_borrow(|p2| p2.get(p).map(|x| (wstr_of(&x.lnk), x.icon, x.file_manager)))).unwrap_or_default();
    let manager = file_manager::replacement().filter(|_| manager_pin || (pin.is_none() && wins.first().is_some_and(|&w| file_manager::window(w, &exe))));
    let launch = if let Some(rx) = &manager { rx.to_string_lossy().into_owned() } else if lnk.is_empty() { exe.clone() } else { lnk.clone() };
    let stem = std::path::Path::new(&launch).file_stem().unwrap_or_default().to_string_lossy().to_string();
    let name: String = if manager.is_some() { file_manager::NAME.into() } else { stem.chars().take(1).flat_map(char::to_uppercase).chain(stem.chars().skip(1)).collect() };
    let sub = match (wins.len(), pin.is_some()) {
        (0, _) => t!("Закреплено · не запущено", "Pinned · not running", ja: "固定済み · 未起動", pt: "Fixado · não está em execução", zh: "已固定 · 未运行", es: "Anclado · sin ejecutar", de: "Angeheftet · nicht gestartet", fr: "Épinglé · inactif", tr: "Sabitlenmiş · çalışmıyor", tw: "已釘選 · 未執行").to_string(),
        (n, true) => tf!("Закреплено · {}", "Pinned · {}", ja: "固定済み · {}", pt: "Fixado · {}", zh: "已固定 · {}", es: "Anclado · {}", de: "Angeheftet · {}", fr: "Épinglé · {}", tr: "Sabitlenmiş · {}", tw: "已釘選 · {}", windows_ru(n)),
        (n, false) => tf!("Запущено · {}", "Running · {}", ja: "実行中 · {}", pt: "Em execução · {}", zh: "运行中 · {}", es: "En ejecución · {}", de: "Aktiv · {}", fr: "En cours · {}", tr: "Çalışıyor · {}", tw: "執行中 · {}", windows_ru(n)),
    };
    let icon = if picon.is_null() { bicon } else { picon };
    // the app's path as the user expects to read it: the target a pin points at, the file manager that stands in for
    // it, or the exe of the running window, keeping the case the file system reports
    let copy_target = if !lnk.is_empty() {
        lnk_path(&wide(&lnk))
    } else if manager.is_some() {
        launch.clone()
    } else {
        wins.first().map(|&w| exe_raw(w)).unwrap_or_default()
    };
    let mut items: Vec<(fly::MItem, A)> = Vec::new();
    if wins.len() > 1 {
        for &w in wins.iter().take(6) {
            items.push((fly::MItem { icon: icon_of(w), ..fly::MItem::new(win_title(w)).closable() }, A::Win(w)));
        }
    }
    if !launch.is_empty() {
        let it = fly::MItem::new(if wins.is_empty() { t!("Открыть", "Open", ja: "開く", pt: "Abrir", zh: "打开", es: "Abrir", de: "Öffnen", fr: "Ouvrir", tr: "Aç", tw: "開啟", ko: "열기") } else { t!("Новое окно", "New window", ja: "新しいウィンドウ", pt: "Nova janela", zh: "新建窗口", es: "Nueva ventana", de: "Neues Fenster", fr: "Nouvelle fenêtre", tr: "Yeni pencere", tw: "開啟新視窗") });
        items.push((if items.is_empty() { it } else { it.sep() }, A::Open));
    }
    if !copy_target.is_empty() {
        items.push((fly::MItem::new(t!("Копировать путь", "Copy path", ja: "パスをコピー", pt: "Copiar caminho", zh: "复制路径", es: "Copiar ruta", de: "Pfad kopieren", fr: "Copier le chemin", tr: "Yolu kopyala", tw: "複製路徑", ko: "경로 복사")), A::CopyPath));
    }
    if pin.is_some() {
        items.push((fly::MItem::new(t!("Открепить от панели", "Unpin from the bar", ja: "バーから固定を外す", pt: "Desafixar da barra", zh: "从任务栏取消固定", es: "Desanclar de la barra", de: "Von Leiste lösen", fr: "Désépingler de la barre", tr: "Çubuktan kaldır", tw: "從工作列取消釘選")), A::Pin));
    } else if !exe.is_empty() {
        items.push((fly::MItem::new(t!("Закрепить на панели", "Pin to the bar", ja: "バーに固定する", pt: "Fixar na barra", zh: "固定到任务栏", es: "Anclar a la barra", de: "An Leiste anheften", fr: "Épingler à la barre", tr: "Çubuğa sabitle", tw: "釘選到工作列")), A::Pin));
    }
    if let Some(p) = pin.filter(|_| !lnk.is_empty()) {
        let n = PINS.with_borrow(|p| p.len());
        if p > 0 {
            items.push((fly::MItem::new(if vert() { t!("Выше", "Move up", ja: "上へ移動", pt: "Mover para cima", zh: "上移", es: "Mover arriba", de: "Nach oben", fr: "Déplacer vers le haut", tr: "Yukarı taşı", tw: "上移") } else { t!("Сдвинуть влево", "Move left", ja: "左へ移動", pt: "Mover para a esquerda", zh: "左移", es: "Mover a la izquierda", de: "Nach links verschieben", fr: "Déplacer vers la gauche", tr: "Sola taşı", tw: "左移") }), A::Left));
        }
        if p + 1 < n {
            items.push((fly::MItem::new(if vert() { t!("Ниже", "Move down", ja: "下へ移動", pt: "Mover para baixo", zh: "下移", es: "Mover abajo", de: "Nach unten", fr: "Déplacer vers le bas", tr: "Aşağı taşı", tw: "下移") } else { t!("Сдвинуть вправо", "Move right", ja: "右へ移動", pt: "Mover para a direita", zh: "右移", es: "Mover a la derecha", de: "Nach rechts verschieben", fr: "Déplacer vers la droite", tr: "Sağa taşı", tw: "右移") }), A::Right));
        }
    }
    if !launch.is_empty() {
        let s = fly::start_pinned(&launch);
        items.push((fly::MItem::new(if s { t!("Убрать из Пуска", "Remove from Start", ja: "スタートから削除", pt: "Remover do Iniciar", zh: "从开始菜单移除", es: "Quitar de Inicio", de: "Aus Start entfernen", fr: "Retirer de Démarrer", tr: "Başlat'tan kaldır", tw: "從開始功能表移除") } else { t!("Добавить в Пуск", "Add to Start", ja: "スタートに追加", pt: "Adicionar ao Iniciar", zh: "添加到开始菜单", es: "Agregar a Inicio", de: "Zu Start hinzufügen", fr: "Ajouter à Démarrer", tr: "Başlat'a ekle", tw: "新增至開始功能表", ko: "시작 메뉴에 추가") }), A::Start));
    }
    if !exe.is_empty() && opt(Opt::IndicatorStyle) < 3 {
        items.push((fly::MItem::new(t!("Цвет метки…", "Mark colour…", ja: "印の色…", pt: "Cor da marca…", zh: "标记颜色…")), A::Color));
        if mark_colors(|m| m.contains_key(&exe)) {
            items.push((fly::MItem::new(t!("Обычный цвет метки", "Default mark colour", ja: "印の色を既定に戻す", pt: "Cor padrão da marca", zh: "默认标记颜色")), A::NoColor));
        }
    }
    if !wins.is_empty() {
        if GetSystemMetrics(SM_CMONITORS) > 1 {
            items.push((fly::MItem::new(t!("На следующий монитор", "Move to the next monitor", ja: "次のモニターへ移動", pt: "Mover para o próximo monitor", zh: "移到下一个显示器", es: "Mover al siguiente monitor", de: "Auf den nächsten Monitor", fr: "Déplacer vers l’écran suivant", tr: "Sonraki ekrana taşı", tw: "移至下一個顯示器")), A::Monitor));
        }
        items.push((fly::MItem::new(if wins.len() > 1 { t!("Закрыть все окна", "Close all windows", ja: "すべてのウィンドウを閉じる", pt: "Fechar todas as janelas", zh: "关闭所有窗口", es: "Cerrar todas las ventanas", de: "Alle Fenster schließen", fr: "Fermer toutes les fenêtres", tr: "Tüm pencereleri kapat", tw: "關閉所有視窗") } else { t!("Закрыть окно", "Close window", ja: "ウィンドウを閉じる", pt: "Fechar janela", zh: "关闭窗口", es: "Cerrar ventana", de: "Fenster schließen", fr: "Fermer la fenêtre", tr: "Pencereyi kapat", tw: "關閉視窗") }).hint("Alt+F4").sep(), A::Close));
        if opt(Opt::NoKill) == 0 {
            items.push((fly::MItem::new(t!("Завершить процесс", "End process", ja: "プロセスを終了", pt: "Finalizar processo", zh: "结束进程", es: "Finalizar proceso", de: "Prozess beenden", fr: "Terminer le processus", tr: "İşlemi sonlandır", tw: "結束處理程序")).danger(), A::Kill));
        }
    }
    let acts: Vec<A> = items.iter().map(|x| x.1).collect();
    let rows: Vec<Option<HWND>> = acts.iter().map(|a| if let A::Win(w) = *a { Some(w) } else { None }).collect();
    let items = items.into_iter().map(|x| x.0).collect();
    let first_pid = wins.first().map_or(0, |&w| { let mut pid = 0; GetWindowThreadProcessId(w, &mut pid); pid });
    let preview_wins = wins.clone();
    thumbs::hide_preview();
    let cx = match on {
        Some((cx, ..)) => cx,
        None => tip_cx(&bar_layout(hwnd), h),
    };
    fly::menu(cx, Some((icon, "", name, sub)), items, move |i| {
        match acts.get(i).copied() {
            Some(A::Win(w)) => {
                bring(w);
            }
            Some(A::Open) => {
                if let Some(rx) = &manager { open_file_manager(rx, !wins.is_empty()); } else { open(&wide(&launch)); }
            }
            Some(A::CopyPath) => {
                // another app may hold the clipboard for a moment: retry briefly instead of failing silently
                for _ in 0..5 {
                    if hist::set_text(hwnd, &copy_target) {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            }
            Some(A::Pin) => {
                // by path, not by the index seen when the menu opened: PINS may have changed meanwhile
                match PINS.with_borrow(|p| p.iter().position(|x| !lnk.is_empty() && wstr_of(&x.lnk) == lnk)) {
                    Some(p) => unpin(p),
                    None if lnk.is_empty() && manager.is_some() => pin_exe(&launch, ""),
                    None if lnk.is_empty() => pin_exe(&exe, &proc_args(first_pid)),
                    None => {}
                }
                refresh_buttons(); // the buttons hold indices into PINS: a stale one would index past the end on the next paint
            }
            Some(a @ (A::Left | A::Right)) => {
                // by path again; the new order is saved and load_pins takes it
                if let Some(p) = PINS.with_borrow(|p| p.iter().position(|x| wstr_of(&x.lnk) == lnk)) {
                    let to = if matches!(a, A::Left) { p.wrapping_sub(1) } else { p + 1 };
                    if PINS.with_borrow_mut(|v| (to < v.len()).then(|| v.swap(p, to))).is_some() {
                        let pins: Vec<DragButton> = PINS.with_borrow(|v| v.iter().map(|p| DragButton::Pin(p.lnk.clone())).collect());
                        BUTTON_ORDER.with_borrow_mut(|order| {
                            let mut pins = pins.into_iter();
                            for entry in order.iter_mut() { if matches!(entry, DragButton::Pin(_)) { if let Some(pin) = pins.next() { *entry = pin; } } }
                        });
                        save_pin_order();
                        refresh_buttons();
                    }
                }
            }
            Some(A::Start) => fly::start_toggle(&launch),
            Some(A::Monitor) => wins.iter().for_each(|&w| next_monitor(w)),
            Some(A::Color) => if let Some(c) = settings::ask_color(hwnd, mark_colors(|m| m.get(&exe).copied()).unwrap_or(pal().accent)) { set_mark_color(&exe, Some(c)) },
            Some(A::NoColor) => set_mark_color(&exe, None),
            Some(A::Close) => wins.iter().for_each(|&w| close_window(w)),
            Some(A::Kill) => end_app(&wins, false),
            None => {}
        }
        InvalidateRect(BAR.load(Relaxed) as HWND, null(), 0);
        second::invalidate(); // another monitor's bar shows the same pins and marks
    });
    if let Some((cx, bar, top)) = on {
        fly::move_menu(cx, bar, top);
    }
    // the × on a window's row closes just that one: a window gone black hides its own close box (#401)
    fly::menu_closer(move |i| {
        if let Some(&Some(w)) = rows.get(i) {
            close_window(w);
        }
    });
    // the window preview header belongs to the primary bar: another monitor's bar has no previews
    if on.is_none() && !preview_wins.is_empty() {
        fly::menu_header(move || {
            // look up by window handle rather than the old index: BTNS may have shifted while the menu was open (#713)
            let btn = BTNS.with_borrow(|b| b.iter().enumerate().skip(1).find(|(_, x)| preview_wins.iter().any(|w| x.wins.contains(w))).map(|(i, _)| i as i32));
            if let Some(btn) = btn {
                let bar = BAR.load(Relaxed) as HWND;
                unsafe { thumbs::show_preview_pinned(btn, tip_cx(&bar_layout(bar), btn)) };
            }
        });
    }
}

/// Where a window goes on monitor `to`: the same place as on `from`, pulled in if it would hang over the edge.
pub(super) fn same_spot(r: RECT, from: [i32; 4], to: [i32; 4]) -> (i32, i32) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let at = |off: i32, len: i32, lo: i32, hi: i32| (lo + off).min(hi - len).max(lo);
    (at(r.left - from[0], w, to[0], to[2]), at(r.top - from[1], h, to[1], to[3]))
}

/// Every monitor (l, t, r, b), left to right.
pub(super) unsafe fn monitors() -> Vec<[i32; 4]> {
    let mut v = second::others();
    v.push([0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)]);
    v.sort_unstable();
    v
}

/// The same spot, as a share of the monitor, on the monitor after the one holding (x, y). None with a single monitor.
pub(super) fn next_spot((x, y): (i32, i32), mons: &[[i32; 4]]) -> Option<(i32, i32)> {
    let i = mons.iter().position(|m| x >= m[0] && x < m[2] && y >= m[1] && y < m[3])?;
    let (a, b) = (mons[i], *mons.get((i + 1) % mons.len()).filter(|_| mons.len() > 1)?);
    let part = |v: i32, a0: i32, a1: i32, b0: i32, b1: i32| b0 + ((v - a0) as i64 * (b1 - b0) as i64 / (a1 - a0).max(1) as i64) as i32;
    Some((part(x, a[0], a[2], b[0], b[2]), part(y, a[1], a[3], b[1], b[3])))
}

/// Only while a window is being dragged (#314): a middle click carries the pointer, and the window with it, to the next monitor.
pub(super) unsafe extern "system" fn drag_hook(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if n >= 0 && (w == WM_MBUTTONDOWN as usize || w == WM_MBUTTONUP as usize) {
        let p = (*(l as *const MSLLHOOKSTRUCT)).pt;
        if let Some((x, y)) = next_spot((p.x, p.y), &monitors()) {
            if w == WM_MBUTTONDOWN as usize {
                SetCursorPos(x, y);
            }
            return 1; // the window under the pointer never sees the click
        }
    }
    CallNextHookEx(null_mut(), n, w, l)
}

pub(super) unsafe fn drag_watch(on: bool) {
    let old = DRAG_HOOK.replace(null_mut());
    if !old.is_null() {
        UnhookWindowsHookEx(old);
    }
    if on && GetSystemMetrics(SM_CMONITORS) > 1 {
        DRAG_HOOK.set(SetWindowsHookExW(WH_MOUSE_LL, Some(drag_hook), GetModuleHandleW(null()), 0));
    }
}

/// Moves a window to the next monitor, left to right and round again (#314); a maximized one stays maximized.
pub(super) unsafe fn next_monitor(w: HWND) {
    let mons = monitors();
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut mi);
    let i = mons.iter().position(|m| (m[0], m[1]) == (mi.rcMonitor.left, mi.rcMonitor.top)).unwrap_or(0);
    let (from, to) = (mons[i], mons[(i + 1) % mons.len()]);
    let (zoomed, iconic) = (IsZoomed(w) != 0, IsIconic(w) != 0);
    if zoomed || iconic {
        ShowWindow(w, SW_RESTORE);
    }
    let zoomed = zoomed || IsZoomed(w) != 0; // minimized while maximized
    if iconic && zoomed {
        ShowWindow(w, SW_RESTORE);
    }
    let mut r: RECT = zeroed();
    GetWindowRect(w, &mut r);
    let (x, y) = same_spot(r, from, to);
    SetWindowPos(w, null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    if zoomed {
        ShowWindow(w, SW_MAXIMIZE);
    }
    bring(w);
}
