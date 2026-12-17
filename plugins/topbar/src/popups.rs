//! topbar: the small flyout popup and the hover tooltips.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

thread_local! {
    pub(super) static TIPWND: Cell<HWND> = const { Cell::new(null_mut()) };
    pub(super) static TIP: RefCell<String> = const { RefCell::new(String::new()) };
    pub(super) static TRAY_MENU_OWNER: Cell<u32> = const { Cell::new(0) };
    pub(super) static TF_ANIM: Cell<(u64, i32, i32)> = const { Cell::new((0, 0, 0)) }; // tray flyout: when it opened, its final x, y
    pub(super) static FHOT: Cell<i32> = const { Cell::new(-1) };
}

pub(super) fn fly_hint(empty: bool) -> &'static str {
    if empty {
        t!("Больше значков нет", "No more icons", ja: "これ以上アイコンはありません", pt: "Não há mais ícones", zh: "没有更多图标", es: "No hay más iconos", de: "Keine weiteren Symbole", fr: "Plus d’icônes", tr: "Başka simge yok", tw: "沒有更多圖示")
    } else {
        t!("Средняя кнопка или Ctrl+клик: на панель", "Middle click or Ctrl+click: move to the bar", ja: "中クリックまたは Ctrl+クリック: バーに移動", pt: "Clique do meio ou Ctrl+clique: mover para a barra", zh: "中键或 Ctrl+单击：移到任务栏", es: "Clic central o Ctrl+clic: mover a la barra", fr: "Clic du milieu ou Ctrl+clic : déplacer vers la barre")
    }
}

pub(super) fn fly_cols(count: usize) -> usize {
    count.clamp(1, 6)
}

/// The flyout width for `cols` icon columns: the grid's own width, but at least three cells so a one-icon flyout is
/// not a sliver (#677). The footer hint wraps inside whatever width this gives instead of dictating it.
pub(super) fn fly_width(cols: usize, cell: i32, pad: i32) -> i32 {
    cell * cols.max(3) as i32 + 2 * pad
}

/// (columns, window width, window height) for `count` hidden icons and a footer hint band `hint_h` tall (already
/// measured wrapped at the width `fly_width` gives, so the hint stays fully readable on more lines (#677)).
/// Omits the empty icon row when no icons are hidden (#615).
pub(super) fn fly_dimensions(count: usize, hint_h: i32, cell: i32, pad: i32) -> (usize, i32, i32) {
    let cols = fly_cols(count);
    let w = fly_width(cols, cell, pad);
    if count == 0 {
        return (cols, w, hint_h + pad);
    }
    let rows = count.div_ceil(cols) as i32;
    (cols, w, cell * rows + 2 * pad + hint_h)
}

/// (columns, window width, window height) for the current number of icons.
pub(super) fn fly_size() -> (usize, i32, i32) {
    let count = over_idx().len();
    let (cell, pad) = (sc(FCELL), sc(8));
    let w = fly_width(fly_cols(count), cell, pad);
    let hint_h = unsafe {
        let dc = CreateCompatibleDC(null_mut());
        let f = tip_font();
        let of = SelectObject(dc, f);
        let mut r = RECT { left: 0, top: 0, right: w - 2 * sc(10), bottom: 0 };
        DrawTextW(dc, wide(fly_hint(count == 0)).as_ptr(), -1, &mut r, DT_LEFT | DT_NOPREFIX | DT_WORDBREAK | DT_CALCRECT);
        SelectObject(dc, of);
        DeleteObject(f);
        DeleteDC(dc);
        r.bottom + sc(4) // the wrapped hint plus the gap under the icon grid the painter leaves
    };
    fly_dimensions(count, hint_h, cell, pad)
}

/// Screen position of the tray overflow for its current size.
pub(super) unsafe fn fly_pos(fw: i32, fh: i32) -> (i32, i32) {
    let scr = GetSystemMetrics(SM_CXSCREEN);
    let (bx, bw) = bar_x_w();
    let cx = bx + layout(if vert() { axis_len() } else { bw }).apps.0 + sc(12); // above the chevron
    if vert() {
        (side_x(fw), (cx - fh / 2).min(GetSystemMetrics(SM_CYSCREEN) - fh - sc(8)).max(sc(8)))
    } else {
        ((cx - fw / 2).min(scr - fw - sc(8)).max(sc(8)), pop_y(fh))
    }
}

/// After an icon moves between the bar and the overflow: redraw both, and resize the open flyout.
pub(super) unsafe fn fly_refresh() {
    let bar = BAR.load(Relaxed) as HWND;
    InvalidateRect(bar, null(), 0);
    let w = TRAYFLY.get();
    if IsWindowVisible(w) == 0 {
        return;
    }
    if !tray::chevron_shown() {
        hide_tray_flyout(w); // the last hidden icon moved to the bar: the flyout and its chevron are gone
        return;
    }
    let (_, fw, fh) = fly_size();
    let (x, y) = fly_pos(fw, fh);
    TF_ANIM.set((TF_ANIM.get().0, x, y));
    SetWindowRgn(w, CreateRoundRectRgn(0, 0, fw + 1, fh + 1, rr(12), rr(12)), 1);
    SetWindowPos(w, null_mut(), x, y, fw, fh, SWP_NOZORDER | SWP_NOACTIVATE);
    InvalidateRect(w, null(), 0);
}

pub(super) unsafe fn fly_toggle() {
    let w = TRAYFLY.get();
    if IsWindowVisible(w) != 0 {
        hide_tray_flyout(w);
        return;
    }
    TRAY_MENU_OWNER.set(0);
    let (_, fw, fh) = fly_size();
    FHOT.set(-1);
    let (x, y) = fly_pos(fw, fh);
    TF_ANIM.set((now_ms(), x, y));
    SetWindowRgn(w, CreateRoundRectRgn(0, 0, fw + 1, fh + 1, rr(12), rr(12)), 1);
    SetLayeredWindowAttributes(w, 0, 0, LWA_ALPHA); // tf_step fades it in
    SetWindowPos(w, HWND_TOPMOST, x, y + tf_slide(0.0), fw, fh, SWP_SHOWWINDOW);
    InvalidateRect(BAR.load(Relaxed) as HWND, null(), 0); // the bar's chevron turns with it
    SetTimer(w, 1, 15, None);
    SetForegroundWindow(w); // Escape dismisses the panel while it has focus
}

pub(super) unsafe fn hide_tray_flyout(window: HWND) {
    TRAY_MENU_OWNER.set(0);
    KillTimer(window, 1);
    ShowWindow(window, SW_HIDE);
    let bar = BAR.load(Relaxed) as HWND;
    if !bar.is_null() {
        InvalidateRect(bar, null(), 0); // the bar's chevron turns with it
    }
}

pub(super) unsafe fn tray_foreground_changed(window: HWND, pid: u32) {
    let flyout = TRAYFLY.get();
    if !window.is_null() && window != flyout && IsWindowVisible(flyout) != 0
        && (pid == 0 || pid != TRAY_MENU_OWNER.get()) {
        hide_tray_flyout(flyout);
    }
}

/// Deduplicates tray menu entries by process key (`toggle_shown` acts on the exe key), keeping first-seen order and
/// preferring a non-empty tooltip if a later icon for the same process provides one (#615).
pub(super) fn dedup_tray_entries<I>(entries: I) -> Vec<(String, String)>
where
    I: IntoIterator<Item = (String, String)>,
{
    let mut out: Vec<(String, String)> = Vec::new();
    for (key, tip) in entries {
        if let Some(existing) = out.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(&key)) {
            if existing.1.is_empty() && !tip.is_empty() {
                existing.1 = tip;
            }
        } else {
            out.push((key, tip));
        }
    }
    out
}

/// Right-click on the chevron: checked list of which tray icons stay on the bar (touchpad-friendly: two-finger tap).
pub(super) unsafe fn choose_shown() {
    let shown = SHOWN.with_borrow(|s| s.clone()).unwrap_or_default();
    let all: Vec<(String, String)> = TAPPS.with_borrow(|t| {
        dedup_tray_entries(t.iter().filter(|x| !x.hidden).map(|x| (x.key.clone(), x.tip.lines().next().unwrap_or("").trim().to_string())))
    });
    let items = all.iter().map(|(key, tip)| fly::MItem::new(if tip.is_empty() { key.clone() } else { tip.clone() }).on(shown.contains(key))).collect();
    let head = (
        null_mut(),
        "\u{E7F4}",
        t!("Значки на панели", "Icons on the bar", ja: "バー上のアイコン", pt: "Ícones na barra", zh: "任务栏上的图标", es: "Iconos en la barra", fr: "Icônes de la barre").to_string(),
        t!("Нажмите, чтобы показать или убрать", "Click to show or hide", ja: "クリックで表示 / 非表示", pt: "Clique para mostrar ou ocultar", zh: "点击显示或隐藏", es: "Haz clic para mostrar u ocultar", de: "Klicken zum Ein- oder Ausblenden", fr: "Cliquez pour afficher ou masquer", tr: "Göstermek veya gizlemek için tıkla", tw: "按一下以顯示或隱藏").to_string(),
    );
    let bar = BAR.load(Relaxed) as HWND;
    fly::menu(tip_cx(&bar_layout(bar), TAPP), Some(head), items, move |i| {
        if let Some((key, _)) = all.get(i) {
            toggle_shown(key);
            unsafe { fly_refresh() };
        }
    });
}

/// How far the tray flyout still is from its place at opening progress `e` (0..1): it rises toward the bar's far side.
pub(super) unsafe fn tf_slide(e: f32) -> i32 {
    let d = ((1.0 - e) * sc(14) as f32) as i32;
    if at_top() { -d } else { d }
}

/// Opening progress 0..1 of the tray flyout, eased, and of its icon `n` (each one starts 25 ms after the previous).
pub(super) unsafe fn tf_progress(n: i32) -> f32 {
    let age = now_ms().saturating_sub(TF_ANIM.get().0) as f32;
    ease(((age - 25.0 * n as f32) / 200.0).clamp(0.0, 1.0))
}

pub(super) unsafe extern "system" fn fly_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let cell_at = |lp: LPARAM| -> i32 {
        let (x, y) = ((lp & 0xffff) as i16 as i32 - sc(8), ((lp >> 16) & 0xffff) as i16 as i32 - sc(8));
        let n = over_idx().len();
        let cols = fly_cols(n);
        if x < 0 || y < 0 || x >= sc(FCELL) * cols as i32 {
            return -1;
        }
        let i = (y / sc(FCELL)) * cols as i32 + x / sc(FCELL);
        if i < n as i32 { i } else { -1 }
    };
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let wdc = BeginPaint(hwnd, &mut ps);
            let mut r: RECT = zeroed();
            GetClientRect(hwnd, &mut r);
            // drawn off screen first: painting every animation frame straight to the window flickered (#199)
            let (dc, bmp) = (CreateCompatibleDC(wdc), CreateCompatibleBitmap(wdc, r.right, r.bottom));
            let screen_bmp = SelectObject(dc, bmp);
            fill(dc, r, pal().line, sc(12));
            fill(dc, RECT { left: 1, top: 1, right: r.right - 1, bottom: r.bottom - 1 }, pal().bg, sc(12));
            let over = over_idx();
            let cols = fly_cols(over.len());
            let f = tip_font();
            let of = SelectObject(dc, f);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, pal().dim);
            let mut tip = String::new();
            TAPPS.with_borrow(|t| {
                for (n, ti) in over.iter().map(|&i| &t[i]).enumerate() {
                    let (x, y) = (sc(8) + (n % cols) as i32 * sc(FCELL), sc(8) + (n / cols) as i32 * sc(FCELL));
                    if FHOT.get() == n as i32 {
                        fill(dc, RECT { left: x, top: y, right: x + sc(FCELL), bottom: y + sc(FCELL) }, pal().hover, sc(6));
                        tip = ti.tip.clone();
                    }
                    if !ti.icon.is_null() {
                        // 16 logical px, the small-icon size apps make theirs for: any other size gets resampled and blurs
                        let r = tray::overflow_icon_bounds(n, cols);
                        let size = r.right - r.left;
                        icon_contrast::draw(dc, r.left, r.top, ti.icon, size);
                    }
                }
            });
            if tip.is_empty() {
                tip = fly_hint(over.is_empty()).into();
            }
            // the same footer band fly_size measured the hint wrapped into: below the icon grid (plus its pad gap), above the bottom pad (#677)
            let mut tr = if over.is_empty() {
                RECT { left: sc(10), top: sc(4), right: r.right - sc(10), bottom: r.bottom - sc(4) }
            } else {
                RECT { left: sc(10), top: sc(8) + over.len().div_ceil(cols) as i32 * sc(FCELL) + sc(8), right: r.right - sc(10), bottom: r.bottom - sc(4) }
            };
            DrawTextW(dc, wide(&tip).as_ptr(), -1, &mut tr, DT_LEFT | DT_NOPREFIX | DT_WORDBREAK);
            SelectObject(dc, of);
            DeleteObject(f);
            BitBlt(wdc, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
            SelectObject(dc, screen_bmp);
            DeleteObject(bmp);
            DeleteDC(dc);
            EndPaint(hwnd, &ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_MOUSEMOVE => {
            let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            TrackMouseEvent(&mut tme);
            if FHOT.replace(cell_at(lp)) != cell_at(lp) {
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_MOUSELEAVE => {
            FHOT.set(-1);
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            let i = cell_at(lp);
            let ti = over_idx().get(i.max(0) as usize).and_then(|&k| TAPPS.with_borrow(|t| t.get(k).map(|x| ((x.hwnd, x.uid, x.cb, x.ver), x.key.clone()))));
            if let (true, Some((t, key))) = (i >= 0, ti) {
                // middle-click, or Ctrl+left for touchpads without a middle button
                let move_to_bar = msg == WM_MBUTTONDOWN || (msg == WM_LBUTTONDOWN && GetAsyncKeyState(VK_CONTROL as i32) < 0);
                if move_to_bar {
                    toggle_shown(&key);
                    fly_refresh();
                } else {
                    let mut pid = 0;
                    GetWindowThreadProcessId(t.0, &mut pid);
                    // The app may bring up its own menu as soon as it receives the click.
                    TRAY_MENU_OWNER.set(pid);
                    tray_click(t, msg == WM_LBUTTONDOWN);
                }
            }
            0
        }
        WM_KEYDOWN if wp == VK_ESCAPE as usize => {
            hide_tray_flyout(hwnd);
            0
        }
        WM_TIMER => {
            let (_, x, y) = TF_ANIM.get();
            let e = tf_progress(0);
            SetLayeredWindowAttributes(hwnd, 0, (255.0 * e) as u8, LWA_ALPHA);
            SetWindowPos(hwnd, null_mut(), x, y + tf_slide(e), 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            InvalidateRect(hwnd, null(), 0);
            if e >= 1.0 {
                KillTimer(hwnd, 1);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

pub(super) unsafe fn tip_font() -> HFONT {
    CreateFontW(-sc(12), 0, 0, 0, if mac() { 500 } else { 400 }, 0, 0, 0, 1, 0, 0, 5, 0, wide(ui_face()).as_ptr())
}

pub(super) unsafe extern "system" fn tip_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if shot::notice_on() {
        // the notice of a screenshot: a click opens the picture for editing
        match msg {
            WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
            WM_SETCURSOR => {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                return 1;
            }
            WM_LBUTTONUP => {
                shot::notice_click(BAR.load(Relaxed) as HWND);
                return 0;
            }
            _ => {}
        }
    }
    if msg != WM_PAINT {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let mut ps: PAINTSTRUCT = zeroed();
    let wdc = BeginPaint(hwnd, &mut ps);
    let mut r: RECT = zeroed();
    GetClientRect(hwnd, &mut r);
    if mac() {
        // a label of glass over the dock (liquid.rs)
        let (bmp, bits) = mac::dib(wdc, r.right, r.bottom);
        let dc = CreateCompatibleDC(wdc);
        let old = SelectObject(dc, bmp);
        liquid::base(hwnd, bits, r.right, r.bottom, sc(9), liquid::Mat::Label, false);
        let f = tip_font();
        let of = SelectObject(dc, f);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, pal().text);
        let mut tr = RECT { left: sc(8), top: sc(5), right: r.right - sc(8), bottom: r.bottom - sc(5) };
        TIP.with_borrow(|s| DrawTextW(dc, wide(s).as_ptr(), -1, &mut tr, DT_CENTER | DT_NOPREFIX | DT_WORDBREAK));
        SelectObject(dc, of);
        DeleteObject(f);
        liquid::present(hwnd, dc, bits, r.right, r.bottom);
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        EndPaint(hwnd, &ps);
        return 0;
    }
    let dc = wdc;
    {
        fill(dc, r, pal().line, sc(8));
        fill(dc, RECT { left: 1, top: 1, right: r.right - 1, bottom: r.bottom - 1 }, pal().bg, sc(8));
    }
    let f = tip_font();
    let of = SelectObject(dc, f);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, pal().text);
    let mut tr = RECT { left: sc(8), top: sc(5), right: r.right - sc(8), bottom: r.bottom - sc(5) };
    TIP.with_borrow(|s| DrawTextW(dc, wide(s).as_ptr(), -1, &mut tr, DT_LEFT | DT_NOPREFIX | DT_WORDBREAK));
    SelectObject(dc, of);
    DeleteObject(f);
    EndPaint(hwnd, &ps);
    0
}

/// Tooltip text of a bar element ("" = none).
pub(super) unsafe fn tip_text(h: i32) -> String {
    match h {
        SEARCH => "Search".into(),
        TASKVIEW => t!("Представление задач", "Task View", ja: "タスク ビュー", pt: "Visão de Tarefas", es: "Vista de tareas", de: "Aufgabenansicht", fr: "Affichage des tâches", tr: "Görev Görünümü", tw: "工作檢視", ko: "작업 보기").into(),
        BELL => t!("Уведомления", "Notifications", ja: "通知", pt: "Notificações", zh: "通知").into(),
        POW_R => t!("Перезагрузка", "Restart", ja: "再起動", pt: "Reiniciar", zh: "重启", es: "Reiniciar", de: "Neu starten", fr: "Redémarrer", tr: "Yeniden başlat", tw: "重新啟動").into(),
        POW_S => t!("Завершение работы", "Shut down", ja: "シャットダウン", pt: "Desligar", zh: "关机", es: "Apagar", de: "Herunterfahren", fr: "Arrêter", tr: "Bilgisayarı kapat", tw: "關機").into(),
        KEYB => t!("Сенсорная клавиатура", "Touch keyboard", ja: "タッチ キーボード", pt: "Teclado virtual", zh: "触摸键盘", es: "Teclado táctil", de: "Touchtastatur", fr: "Clavier tactile", tr: "Dokunmatik klavye", tw: "觸控式鍵盤", ko: "터치 키보드").into(),
        0 => "Start".into(),
        TAPP => "Hidden icons".into(),
        GEAR => t!("Настройки панели", "Bar settings", ja: "バーの設定", pt: "Configurações da barra", zh: "任务栏设置", es: "Configuración de la barra", de: "Leisteneinstellungen", fr: "Paramètres de la barre", tr: "Çubuk ayarları", tw: "工作列設定", ko: "작업 표시줄 설정").into(),
        SHOWDESK => t!("Показать рабочий стол", "Show desktop", ja: "デスクトップを表示", pt: "Mostrar a área de trabalho", zh: "显示桌面", es: "Mostrar escritorio", de: "Desktop anzeigen", fr: "Afficher le bureau", tr: "Masaüstünü göster", tw: "顯示桌面").into(),
        CLOCK => {
            let mut t: SYSTEMTIME = zeroed();
            GetLocalTime(&mut t);
            let mut b = [0u16; 80];
            let n = GetDateFormatW(0x0400, 2, &t, null(), b.as_mut_ptr(), 80).max(1) as usize - 1; // DATE_LONGDATE
            String::from_utf16_lossy(&b[..n])
        }
        LANG => tf!("Язык ввода: {}", "Input language: {}", ja: "入力言語: {}", pt: "Idioma de entrada: {}", zh: "输入语言：{}", es: "Idioma de entrada: {}", de: "Eingabesprache: {}", fr: "Langue de saisie : {}", tr: "Giriş dili: {}", tw: "輸入語言：{}", layout_names(layouts().1).0),
        WIFI_I => match net() {
            Link::Wifi(q) => tf!("Wi‑Fi · сигнал {q}%", "Wi‑Fi · signal {q}%", ja: "Wi‑Fi · 信号 {q}%", pt: "Wi‑Fi · sinal {q}%", zh: "Wi‑Fi · 信号 {q}%", es: "Wi‑Fi · señal {q}%", de: "Wi‑Fi · Signal {q} %", fr: "Wi‑Fi · signal {q} %", tr: "Wi-Fi · sinyal %{q}", tw: "Wi‑Fi · 訊號 {q}%"),
            Link::NoInternet(_) => t!("Wi‑Fi подключён, но интернета нет", "Wi‑Fi connected, no internet", ja: "Wi‑Fi 接続済み、インターネットなし", pt: "Wi‑Fi conectado, sem internet", zh: "Wi‑Fi 已连接，无 Internet", es: "Wi‑Fi conectado, sin internet", de: "Wi‑Fi verbunden, kein Internet", fr: "Wi‑Fi connecté, sans accès à Internet", tr: "Wi-Fi bağlı, internet yok", tw: "Wi‑Fi 已連線，沒有網際網路").into(),
            Link::Cable => t!("Интернет по кабелю", "Internet over a cable", ja: "有線のインターネット", pt: "Internet por cabo", zh: "有线网络", es: "Internet por cable", de: "Internet über Kabel", fr: "Internet par câble", tr: "Kablolu internet", tw: "有線網路").into(),
            Link::Offline => t!("Нет подключения к сети", "Not connected", ja: "未接続", pt: "Não conectado", zh: "未连接", es: "No conectado", de: "Nicht verbunden", fr: "Non connecté", tr: "Bağlı değil", tw: "未連線").into(),
        },
        CPU_METER => widgets::cpu_tip(),
        VOL_I => vol_tip(),
        BAT_I => match BAT.get() {
            (p, ac) if p >= 0 => format!("Battery {p}%{}", if ac { " · plugged in" } else { "" }),
            _ => String::new(),
        },
        t if t > TAPP && t < TAPP + 100 => bar_idx().get((t - TAPP - 1) as usize).and_then(|&i| TAPPS.with_borrow(|t| t.get(i).map(|i| i.tip.clone()))).unwrap_or_default(),
        i if i >= 1 => {
            let (wins, pin) = BTNS.with_borrow(|b| b.get(i as usize).map(|b| (b.wins.clone(), b.pin))).unwrap_or_default();
            match wins.first() {
                Some(&w) if wins.len() > 1 => format!("{}  (+{})", win_title(w), wins.len() - 1),
                Some(&w) => win_title(w),
                None => PINS.with_borrow(|pins| pin.and_then(|i| pins.get(i)).map(|p| {
                    if p.file_manager { file_manager::NAME.into() } else {
                        std::path::Path::new(&wstr_of(&p.lnk)).file_stem().unwrap_or_default().to_string_lossy().into()
                    }
                }).unwrap_or_default()),
            }
        }
        _ => String::new(),
    }
}

pub(super) fn vol_tip() -> String {
    match VOL.get() {
        (v, false) if v >= 0 => format!("Volume {v}%"),
        (_, true) => "Muted".into(),
        _ => "Volume".into(),
    }
}

/// Where a readout's top goes while the dock is down: right above the notch, or above the screen's bottom edge when
/// there is no notch either. None while the dock is up: the readout stands over its own symbol.
pub(crate) fn tip_resting_y(dock_up: bool, notch_top: Option<i32>, screen_h: i32, h: i32, gap: i32) -> Option<i32> {
    (!dock_up).then(|| notch_top.unwrap_or(screen_h) - h - gap)
}

/// Fullscreen / presentation states where raising a desktop-band TOPMOST tooltip would knock an exclusive-fullscreen game out (#723).
unsafe fn tip_suppressed() -> bool {
    if FULLSCREEN.load(Relaxed) {
        return true;
    }
    let bar = BAR.load(Relaxed) as HWND;
    (!bar.is_null() && fullscreen_now(bar)) || quns_fullscreen()
}

/// Shows `s` in a small rounded popup above the bar, centered on screen x `cx`. Returns false when suppressed or empty.
pub(super) unsafe fn show_tip(s: String, cx: i32) -> bool {
    let tw = TIPWND.get();
    if s.is_empty() || tw.is_null() || tip_suppressed() {
        return false;
    }
    shot::forget_notice(); // whatever is said now takes a screenshot's notice's place
    let (dc, f) = (GetDC(tw), tip_font());
    let of = SelectObject(dc, f);
    let mut r = RECT { left: 0, top: 0, right: sc(280), bottom: 0 };
    DrawTextW(dc, wide(&s).as_ptr(), -1, &mut r, DT_CALCRECT | DT_NOPREFIX | DT_WORDBREAK);
    SelectObject(dc, of);
    DeleteObject(f);
    ReleaseDC(tw, dc);
    let (w, h) = (r.right + sc(16), r.bottom + sc(10));
    TIP.set(s);
    if mac() {
        SetWindowRgn(tw, null_mut(), 1);
    } else {
        SetWindowRgn(tw, CreateRoundRectRgn(0, 0, w + 1, h + 1, rr(8), rr(8)), 1);
    }
    mac_glass(tw);
    if vert() {
        let y = (cx - h / 2).min(GetSystemMetrics(SM_CYSCREEN) - h - sc(4)).max(sc(4));
        SetWindowPos(tw, HWND_TOPMOST, side_x(w), y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        InvalidateRect(tw, null(), 1);
        return true;
    }
    // The dock is down (over an app that fills the screen, or a film): a readout over where its symbol would be hangs
    // in mid-air. It keeps to what is on screen then: the notch, or the screen's edge.
    let bar = BAR.load(Relaxed) as HWND;
    let up = !mac_dock() || (IsWindowVisible(bar) != 0 && BAR_P.get() > 0.0);
    if let Some(y) = tip_resting_y(up, shelf::top(), GetSystemMetrics(SM_CYSCREEN), h, sc(6)) {
        SetWindowPos(tw, HWND_TOPMOST, (GetSystemMetrics(SM_CXSCREEN) - w) / 2, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        InvalidateRect(tw, null(), 1);
        return true;
    }
    let x = (cx - w / 2).min(GetSystemMetrics(SM_CXSCREEN) - w - sc(4)).max(sc(4));
    SetWindowPos(tw, HWND_TOPMOST, x, if at_top() { bar_h() - bar_off() + sc(6) } else { bar_top() + bar_off() - h - sc(6) }, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    InvalidateRect(tw, null(), 1);
    true
}

/// The pointer is still about where the switcher found it: a hand resting on the mouse while typing Alt+Tab nudges it a
/// few px, and that must not take the pick away from the keyboard (#389). Only a real move hands it to the pointer.
pub(super) fn nudged(at: (i32, i32), now: (i32, i32), slack: i32) -> bool {
    (at.0 - now.0).abs() <= slack && (at.1 - now.1).abs() <= slack
}

pub(super) unsafe fn cursor() -> (i32, i32) {
    let mut p: POINT = zeroed();
    GetCursorPos(&mut p);
    (p.x, p.y)
}

/// A clip smaller than the whole virtual desktop: a game (or another app) has confined the pointer.
pub(super) unsafe fn clipped(c: &RECT) -> bool {
    c.left > GetSystemMetrics(SM_XVIRTUALSCREEN)
        || c.top > GetSystemMetrics(SM_YVIRTUALSCREEN)
        || c.right < GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN)
        || c.bottom < GetSystemMetrics(SM_YVIRTUALSCREEN) + GetSystemMetrics(SM_CYVIRTUALSCREEN)
}

pub(super) unsafe fn hide_tip(bar: HWND) {
    KillTimer(bar, 2);
    if shot::notice_on() {
        return; // a screenshot's notice stays its time: the pointer may cross the dock on its way to it
    }
    KillTimer(bar, 6);
    let tw = TIPWND.get();
    if !tw.is_null() && IsWindowVisible(tw) != 0 {
        ShowWindow(tw, SW_HIDE);
    }
}
