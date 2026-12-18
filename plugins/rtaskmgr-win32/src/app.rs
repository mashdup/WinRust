//! Окно приложения: состояние интерфейса, раскладка, события, меню и действия.
use crate::{data::*, draw::*, model::*, startup, store, sys, typeahead, ui::*};
use native_windows_gui as nwg;
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use winapi::shared::windef::{HMENU, HWND};
use winapi::um::winuser::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Btn {
    RunTask,
    EndTask,
    Efficiency,
    More,
    SvcStart,
    SvcStop,
    StartEnable,
    StartDisable,
    RuleDelete,
    BoostOn,
    BoostOff,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit {
    None,
    NavToggle,
    Nav(usize),
    Button(Btn),
    Header(usize),
    /// Граница колонки i (между i-1 и i) — тянется мышью.
    ColResize(usize),
    /// Кнопки окна «Запустить новую задачу».
    RunOk,
    RunCancel,
    RunBrowse,
    RunPanel,
    Row(usize),
    Chevron(usize),
    VBar,
    PerfItem(usize),
    Setting(usize),
}

#[derive(Clone)]
pub struct Lay {
    pub client: R,
    pub nav: R,
    pub nav_toggle: R,
    pub nav_items: Vec<R>,
    pub band: R,
    pub title: R,
    pub search: R,
    pub buttons: Vec<(R, Btn, &'static str, char)>,
    pub body: R,
    pub header: R,
    pub rows_area: R,
    pub col_x: Vec<i32>,
    pub vbar: R,
    pub perf_list: R,
    pub perf_items: Vec<R>,
    pub perf_main: R,
    pub setting_cards: Vec<(R, SettingId)>,
    /// Окно «Запустить новую задачу»: панель, поле ввода (настоящий контрол поверх), кнопки.
    pub run_panel: R,
    pub run_label: R,
    pub run_input: R,
    pub run_ok: R,
    pub run_cancel: R,
    pub run_browse: R,
}

pub struct Ui {
    pub page: Page,
    pub nav_open: bool,
    pub th: Theme,
    pub rows: Vec<Row>,
    pub sel: Option<String>,
    /// Row order held while the pointer is over the list or a row is selected (see `keep_order`).
    pub hold: Option<Vec<String>>,
    pub hover_list: bool,
    pub expanded: HashSet<String>,
    pub sorts: HashMap<Page, (usize, bool)>,
    pub search: String,
    pub hit: Hit,
    pub mouse: (i32, i32),
    pub scroll: f64,
    pub drag: Option<(i32, f64)>,
    pub perf_sel: PerfKind,
    pub toast: Option<(String, Instant)>,
    pub tip: Option<(String, (i32, i32))>,
    pub lay: Option<Lay>,
    pub last_click: Option<(Instant, String)>,
    /// Перетаскивание границы колонки: (граница i, x нажатия, ширина колонки i-1 в начале).
    pub col_drag: Option<(usize, i32, f64)>,
    /// Открыто ли окно «Запустить новую задачу» (текст живёт в настоящем поле ввода).
    pub run: bool,
}

impl Ui {
    pub fn sort_of(&self, p: Page) -> (usize, bool) {
        self.sorts.get(&p).copied().unwrap_or_else(|| default_sort(p))
    }
    pub fn page_has_search(&self) -> bool {
        matches!(self.page, Page::Processes | Page::Users | Page::Details | Page::Services | Page::Startup | Page::History | Page::Rules)
    }
    pub fn has_table(&self) -> bool {
        self.page_has_search() || self.page == Page::Boost
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    RunTask,
    EndTask,
    EndTree,
    Efficiency,
    Suspend(bool),
    Prio(u32),
    Affinity(bool),
    OpenDir,
    CopyCmd,
    RuleLower,
    RuleNotify,
    RulePriority(u32),
    RuleToggle,
    RuleDelete,
    SvcStart,
    SvcStop,
    StartEnable,
    StartDisable,
    BoostOn,
    BoostOff,
    Export,
    SetTheme(u8),
    ToggleTray,
    ToggleAutostart,
    ToggleEtw,
    ToggleGpuTemp,
    ShowWindow,
    RelaunchAdmin,
    Exit,
    Toggle,
    Go(Page),
}

pub enum MI {
    Item(&'static str, Act),
    Check(&'static str, Act, bool),
    Sep,
    Sub(&'static str, Vec<MI>),
}

pub struct App {
    pub win: nwg::Window,
    pub search: nwg::TextInput,
    /// Поле ввода окна «Запустить новую задачу»: настоящий контрол, виден только пока окно открыто.
    pub run_input: nwg::TextInput,
    #[allow(dead_code, deprecated)] // owned only to stay alive: dropping it stops the 1 s refresh
    pub timer: nwg::Timer,
    pub tray: nwg::TrayNotification,
    #[allow(dead_code)] // the tray and the window keep using these handles: they must outlive them
    pub tray_icon: nwg::Icon,
    #[allow(dead_code)]
    pub icon_big: nwg::Icon,
    pub data: RefCell<Data>,
    pub ui: RefCell<Ui>,
    pub fonts: Fonts,
    pub scale: f64,
    pub edit_brush: Cell<isize>,
    pub search_rect: Cell<R>,
    pub run_rect: Cell<R>,
    pub last_tick: Cell<Instant>,
}

fn layout_log_path() -> Option<&'static std::ffi::OsString> {
    static P: std::sync::OnceLock<Option<std::ffi::OsString>> = std::sync::OnceLock::new();
    P.get_or_init(|| std::env::var_os("RTASKMGR_LAYOUT_LOG")).as_ref()
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Ширина колонки: заданная перетаскиванием границы или по умолчанию (0 — «всё оставшееся место»).
pub fn col_width(cfg: &store::Settings, page: Page, i: usize, default: f64) -> f64 {
    if default == 0.0 {
        return 0.0; // гибкая колонка всегда занимает остаток — её ширину не запоминаем
    }
    cfg.colw.get(&(page as usize)).and_then(|v| v.get(i)).copied().filter(|w| *w > 0.0).map_or(default, |w| w.clamp(COL_MIN, COL_MAX))
}

fn page_buttons(p: Page) -> Vec<(Btn, &'static str, char)> {
    match p {
        Page::Processes => vec![(Btn::RunTask, t!("Запустить новую задачу", "Run new task", ja: "新しいタスクの実行", pt: "Executar nova tarefa", zh: "运行新任务", es: "Ejecutar nueva tarea", de: "Neuen Task ausführen", fr: "Exécuter une nouvelle tâche", tr: "Yeni görev çalıştır", tw: "執行新工作"), '\u{E710}'), (Btn::EndTask, t!("Снять задачу", "End task", ja: "タスクの終了", pt: "Finalizar tarefa", zh: "结束任务", es: "Finalizar tarea", de: "Task beenden", fr: "Terminer la tâche", tr: "Görevi sonlandır", tw: "結束工作"), '\u{E711}'), (Btn::Efficiency, t!("Режим эффективности", "Efficiency mode", ja: "効率モード", pt: "Modo de eficiência", zh: "能效模式", es: "Modo de eficiencia", de: "Effizienzmodus", fr: "Mode d’efficacité", tr: "Verimlilik modu", tw: "效率模式"), '\u{E945}'), (Btn::More, "", '\u{E712}')],
        Page::Users => vec![(Btn::EndTask, t!("Снять задачу", "End task", ja: "タスクの終了", pt: "Finalizar tarefa", zh: "结束任务", es: "Finalizar tarea", de: "Task beenden", fr: "Terminer la tâche", tr: "Görevi sonlandır", tw: "結束工作"), '\u{E711}'), (Btn::More, "", '\u{E712}')],
        Page::Details => vec![(Btn::RunTask, t!("Запустить новую задачу", "Run new task", ja: "新しいタスクの実行", pt: "Executar nova tarefa", zh: "运行新任务", es: "Ejecutar nueva tarea", de: "Neuen Task ausführen", fr: "Exécuter une nouvelle tâche", tr: "Yeni görev çalıştır", tw: "執行新工作"), '\u{E710}'), (Btn::EndTask, t!("Снять задачу", "End task", ja: "タスクの終了", pt: "Finalizar tarefa", zh: "结束任务", es: "Finalizar tarea", de: "Task beenden", fr: "Terminer la tâche", tr: "Görevi sonlandır", tw: "結束工作"), '\u{E711}'), (Btn::More, "", '\u{E712}')],
        Page::Services => vec![(Btn::SvcStart, t!("Запустить", "Start", ja: "開始", pt: "Iniciar", zh: "启动", es: "Iniciar", de: "Starten", fr: "Démarrer", tr: "Başlat", tw: "啟動"), '\u{E768}'), (Btn::SvcStop, t!("Остановить", "Stop", ja: "停止", pt: "Parar", zh: "停止", es: "Detener", de: "Beenden", fr: "Arrêter", tr: "Durdur", tw: "停止"), '\u{E71A}'), (Btn::More, "", '\u{E712}')],
        Page::Startup => vec![(Btn::StartEnable, t!("Включить", "Enable", ja: "有効にする", pt: "Ativar", zh: "启用", es: "Habilitar", de: "Aktivieren", fr: "Activer", tr: "Etkinleştir", tw: "啟用"), '\u{E73E}'), (Btn::StartDisable, t!("Отключить", "Disable", ja: "無効にする", pt: "Desativar", zh: "禁用", es: "Deshabilitar", de: "Deaktivieren", fr: "Désactiver", tr: "Devre dışı bırak", tw: "停用"), '\u{E711}'), (Btn::More, "", '\u{E712}')],
        Page::Rules => vec![(Btn::RuleDelete, t!("Удалить правило", "Delete rule", ja: "ルールを削除", pt: "Excluir regra", zh: "删除规则", es: "Eliminar regla", de: "Regel löschen", fr: "Supprimer la règle", tr: "Kuralı sil", tw: "刪除規則"), '\u{E74D}'), (Btn::More, "", '\u{E712}')],
        Page::History => vec![(Btn::More, "", '\u{E712}')],
        Page::Boost => vec![(Btn::BoostOn, t!("Включить", "Enable", ja: "有効にする", pt: "Ativar", zh: "启用", es: "Habilitar", de: "Aktivieren", fr: "Activer", tr: "Etkinleştir", tw: "啟用"), '\u{E73E}'), (Btn::BoostOff, t!("Выключить", "Disable", ja: "無効にする", pt: "Desativar", zh: "禁用", es: "Deshabilitar", de: "Deaktivieren", fr: "Désactiver", tr: "Devre dışı bırak", tw: "停用"), '\u{E711}')],
        _ => vec![],
    }
}

impl App {
    // ================= раскладка =================
    pub fn compute_layout(&self, g: &G, ui: &Ui, d: &Data, w: i32, h: i32) -> Lay {
        let s = g.s;
        let px = |v: f64| (v * s).round() as i32;
        let nav_w = px(if ui.nav_open { NAV_W_OPEN } else { NAV_W });
        let nav = R::new(0, 0, nav_w, h);
        let nav_toggle = R::new(0, px(6.0), px(NAV_W), px(6.0 + 44.0));
        let nav_items: Vec<R> = (0..NAV.len()).map(|i| R::new(0, px(56.0 + i as f64 * 44.0), nav_w, px(56.0 + i as f64 * 44.0 + 44.0))).collect();
        let band = R::new(nav_w, 0, w, px(BAND_H));
        let title = R::new(band.l + px(20.0), 0, band.l + px(320.0), band.b);
        // кнопки справа налево
        let mut buttons = vec![];
        let mut right = band.r - px(12.0);
        for (btn, label, glyph) in page_buttons(ui.page).into_iter().rev() {
            let bw = if label.is_empty() { px(36.0) } else { g.text_w(label, Font::Ui) + px(48.0) };
            let r = R::new(right - bw, px(10.0), right, px(10.0 + 32.0));
            buttons.push((r, btn, label, glyph));
            right -= bw + px(4.0);
        }
        buttons.reverse();
        let btn_left = buttons.first().map_or(band.r, |b| b.0.l);
        let sw = px(440.0).min((btn_left - title.l - px(220.0)).max(px(160.0)));
        let sx = (band.l + btn_left) / 2 - sw / 2 + px(60.0);
        let search = R::new(sx.max(title.l + px(190.0)), px(10.0), (sx.max(title.l + px(190.0))) + sw, px(10.0 + 32.0));
        let body = R::new(nav_w, band.b, w, h);
        let mut lay = Lay {
            client: R::new(0, 0, w, h),
            nav,
            nav_toggle,
            nav_items,
            band,
            title,
            search,
            buttons,
            body,
            header: R::new(0, 0, 0, 0),
            rows_area: R::new(0, 0, 0, 0),
            col_x: vec![],
            vbar: R::new(0, 0, 0, 0),
            perf_list: R::new(0, 0, 0, 0),
            perf_items: vec![],
            perf_main: R::new(0, 0, 0, 0),
            setting_cards: vec![],
            run_panel: R::new(0, 0, 0, 0),
            run_label: R::new(0, 0, 0, 0),
            run_input: R::new(0, 0, 0, 0),
            run_ok: R::new(0, 0, 0, 0),
            run_cancel: R::new(0, 0, 0, 0),
            run_browse: R::new(0, 0, 0, 0),
        };
        if ui.has_table() {
            let cols = columns(ui.page);
            let hh = px(if ui.page == Page::Processes { 56.0 } else { 36.0 });
            lay.header = R::new(body.l, body.t, body.r, body.t + hh);
            lay.rows_area = R::new(body.l, body.t + hh, body.r, body.b);
            let fixed: f64 = (0..cols.len()).map(|i| col_width(&d.cfg, ui.page, i, cols[i].w)).sum();
            let rest = (body.w() as f64 - fixed * s).max(px(140.0) as f64);
            let mut x = body.l;
            lay.col_x.push(x);
            for (i, c) in cols.iter().enumerate() {
                let w = col_width(&d.cfg, ui.page, i, c.w);
                x += if c.w == 0.0 { rest as i32 } else { px(w) };
                lay.col_x.push(x);
            }
            lay.vbar = lay.rows_area;
        }
        match ui.page {
            Page::Performance => {
                lay.perf_list = R::new(body.l, body.t, body.l + px(268.0), body.b);
                let n = perf_kinds(d).len().max(1) as i32;
                let item_h = px(76.0).min((body.h() - px(16.0)) / n); // при множестве устройств пункты сжимаются
                lay.perf_items = (0..n).map(|i| R::new(lay.perf_list.l + px(6.0), body.t + px(8.0) + i * item_h, lay.perf_list.r - px(6.0), body.t + px(8.0) + (i + 1) * item_h)).collect();
                lay.perf_main = R::new(lay.perf_list.r + px(24.0), body.t + px(16.0), body.r - px(24.0), body.b - px(12.0));
            }
            Page::Settings => {
                let ids = [SettingId::Theme, SettingId::Tray, SettingId::Autostart, SettingId::Etw, SettingId::GpuTemp];
                let cw = (body.w() - px(48.0)).min(px(900.0));
                lay.setting_cards = ids.iter().enumerate().map(|(i, id)| (R::new(body.l + px(24.0), body.t + px(16.0) + i as i32 * px(76.0), body.l + px(24.0) + cw, body.t + px(16.0) + i as i32 * px(76.0) + px(66.0)), *id)).collect();
            }
            _ => {}
        }
        // окно «Запустить новую задачу» — по центру рабочей области
        if ui.run {
            let w = px(560.0).min(body.w() - px(40.0));
            let h = px(196.0);
            let x = body.l + (body.w() - w) / 2;
            let y = body.t + ((body.h() - h) / 2 - px(56.0)).max(px(16.0));
            lay.run_panel = R::new(x, y, x + w, y + h);
            lay.run_label = R::new(x + px(24.0), y + px(56.0), x + px(24.0) + px(58.0), y + px(56.0) + px(30.0));
            lay.run_input = R::new(x + px(24.0) + px(66.0), y + px(56.0), x + w - px(24.0), y + px(56.0) + px(30.0));
            // кнопки справа налево: «Обзор…», «Отмена», «ОК» (как в «Выполнить»)
            let bw = px(96.0);
            let (bt, bb) = (y + h - px(26.0) - px(30.0), y + h - px(26.0));
            lay.run_browse = R::new(x + w - px(24.0) - bw, bt, x + w - px(24.0), bb);
            lay.run_cancel = R::new(lay.run_browse.l - px(12.0) - bw, bt, lay.run_browse.l - px(12.0), bb);
            lay.run_ok = R::new(lay.run_cancel.l - px(12.0) - bw, bt, lay.run_cancel.l - px(12.0), bb);
        }
        lay
    }

    fn content_height(&self, g: &G, ui: &Ui, lay: &Lay, d: &Data) -> f64 {
        match ui.page {
            Page::Insights => {
                let w = (lay.body.w() - g.px(48.0)).min(g.px(900.0));
                d.hints().iter().map(|h| (g.wrap_h(h, Font::Ui, w - g.px(32.0)) + g.px(34.0)) as f64).sum::<f64>() + g.px(32.0) as f64
            }
            _ => ui.rows.len() as f64 * g.px(ROW_H) as f64,
        }
    }

    // ================= рисование =================
    pub fn paint(&self, hwnd: HWND) {
        let (Ok(d), Ok(mut ui)) = (self.data.try_borrow(), self.ui.try_borrow_mut()) else {
            unsafe { InvalidateRect(hwnd, null(), 0) };
            return;
        };
        unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let (w, h) = (rc.right, rc.bottom);
            if w > 0 && h > 0 {
                let mem = winapi::um::wingdi::CreateCompatibleDC(hdc);
                let bmp = winapi::um::wingdi::CreateCompatibleBitmap(hdc, w, h);
                let old = winapi::um::wingdi::SelectObject(mem, bmp as *mut _);
                let g = G { dc: mem, s: self.scale, th: ui.th, fonts: &self.fonts };
                let lay = self.compute_layout(&g, &ui, &d, w, h);
                // прокрутка не должна выходить за содержимое
                let area_h = if ui.has_table() { lay.rows_area.h() } else { lay.body.h() } as f64;
                let max_scroll = (self.content_height(&g, &ui, &lay, &d) - area_h).max(0.0);
                ui.scroll = ui.scroll.clamp(0.0, max_scroll);
                g.fill(lay.client, ui.th.bg);
                match ui.page {
                    Page::Performance => self.draw_performance(&g, &ui, &d, &lay),
                    Page::Insights => self.draw_insights(&g, &ui, &d, &lay),
                    Page::Settings => self.draw_settings(&g, &ui, &d, &lay),
                    _ => self.draw_table(&g, &ui, &d, &lay),
                }
                self.draw_band(&g, &ui, &d, &lay);
                self.draw_nav(&g, &ui, &lay);
                self.draw_overlay(&g, &ui, lay.client);
                self.draw_run_dialog(&g, &ui, &lay);
                winapi::um::wingdi::BitBlt(hdc, 0, 0, w, h, mem, 0, 0, winapi::um::wingdi::SRCCOPY);
                winapi::um::wingdi::SelectObject(mem, old);
                winapi::um::wingdi::DeleteObject(bmp as *mut _);
                winapi::um::wingdi::DeleteDC(mem);
                if let Some(path) = layout_log_path() {
                    // только для автотестов: где лежат кнопки, шапка и первая строка (физические пиксели клиентской области)
                    let mut t = format!("scale={}\nrow0={:?}\nheader={:?}\n", self.scale, (lay.rows_area.l, lay.rows_area.t, lay.rows_area.r, lay.rows_area.b), (lay.header.l, lay.header.t, lay.header.r, lay.header.b));
                    for (r, b, _, _) in &lay.buttons {
                        t += &format!("{:?}={},{},{},{}\n", b, r.l, r.t, r.r, r.b);
                    }
                    for (i, r) in lay.nav_items.iter().enumerate() {
                        t += &format!("nav{i}={},{},{},{}\n", r.l, r.t, r.r, r.b);
                    }
                    t += &format!("toggle={},{},{},{}\ncols={:?}\n", lay.nav_toggle.l, lay.nav_toggle.t, lay.nav_toggle.r, lay.nav_toggle.b, lay.col_x);
                    t += &format!("run={},{},{},{}\nrunok={},{},{},{}\n", lay.run_panel.l, lay.run_panel.t, lay.run_panel.r, lay.run_panel.b, lay.run_ok.l, lay.run_ok.t, lay.run_ok.r, lay.run_ok.b);
                    let _ = std::fs::write(path, t);
                }
                ui.lay = Some(lay);
            }
            EndPaint(hwnd, &ps);
        }
        drop(ui);
        self.place_search();
        self.place_run_input();
    }

    /// Ставит поле поиска в шапку (оно настоящее, а рамка вокруг нарисована).
    pub fn place_search(&self) {
        let ui = self.ui.borrow();
        let Some(lay) = &ui.lay else { return };
        let show = ui.page_has_search() && !ui.run; // окно «Запустить новую задачу» убирает поиск
        let s = self.scale;
        let r = lay.search;
        if self.search_rect.get() != r || self.search.visible() != show {
            self.search_rect.set(r);
            let lg = |v: i32| (v as f64 / s).round() as i32;
            self.search.set_position(lg(r.l) + 10, lg(r.t) + 7);
            self.search.set_size((lg(r.w()) - 44).max(40) as u32, 20);
            self.search.set_visible(show);
        }
    }

    pub fn invalidate(&self) {
        if let Some(h) = self.win.handle.hwnd() {
            unsafe { InvalidateRect(h, null(), 0) };
        }
    }

    // ================= окно «Запустить новую задачу» =================

    /// Открывает своё окно ввода вместо диалога «Выполнить» проводника: тот живёт в отдельном
    /// COM-процессе explorer.exe и висит ещё десятки секунд после закрытия.
    pub fn open_run_dialog(&self) {
        self.search.set_visible(false);
        {
            let mut ui = self.ui.borrow_mut();
            ui.run = true;
            ui.tip = None;
        }
        self.run_input.set_text("");
        self.invalidate();
        self.place_run_input();
        self.run_input.set_focus();
    }

    pub fn close_run_dialog(&self) {
        if !self.ui.borrow().run {
            return;
        }
        self.ui.borrow_mut().run = false;
        self.run_input.set_visible(false);
        // фокус возвращаем окну: иначе он остаётся на скрытом поле ввода
        if let Some(h) = self.win.handle.hwnd() {
            unsafe { SetFocus(h) };
        }
        self.invalidate();
    }

    /// «Обзор…»: обычный диалог открытия файла, путь подставляется в поле ввода.
    fn browse_file(&self) {
        let Some(path) = self.win.handle.hwnd().and_then(|h| sys::pick_file(h, &self.run_input.text())) else { return };
        // путь с пробелами — в кавычках, как это делает «Выполнить»
        let text = if path.contains(' ') { format!("\"{path}\"") } else { path };
        self.run_input.set_text(&text);
        self.run_input.set_focus();
    }

    pub fn run_command(&self) {
        if !self.ui.borrow().run {
            return;
        }
        let cmd = self.run_input.text();
        self.close_run_dialog();
        if cmd.trim().is_empty() {
            return;
        }
        if !sys::run_task(&cmd) {
            self.toast(&tf!("Не удалось запустить: {cmd}", "Could not start: {cmd}", ja: "起動できませんでした: {cmd}", pt: "Não foi possível iniciar: {cmd}", zh: "无法启动：{cmd}"));
        }
    }

    /// Ставит поле ввода поверх нарисованной рамки (как `place_search` для панели поиска).
    pub fn place_run_input(&self) {
        let ui = self.ui.borrow();
        let Some(lay) = &ui.lay else { return };
        let show = ui.run;
        let s = self.scale;
        let r = lay.run_input;
        if self.run_rect.get() != r || self.run_input.visible() != show {
            self.run_rect.set(r);
            let lg = |v: i32| (v as f64 / s).round() as i32;
            self.run_input.set_position(lg(r.l) + 2, lg(r.t) + 4);
            self.run_input.set_size((lg(r.w()) - 4).max(40) as u32, 22);
            self.run_input.set_visible(show);
        }
    }

    // ================= проверка попаданий =================
    fn hit_test(&self, ui: &Ui, x: i32, y: i32) -> Hit {
        let Some(lay) = &ui.lay else { return Hit::None };
        // открытое окно «Запустить новую задачу» забирает ввод целиком
        if ui.run {
            return if lay.run_ok.contains(x, y) {
                Hit::RunOk
            } else if lay.run_cancel.contains(x, y) {
                Hit::RunCancel
            } else if lay.run_browse.contains(x, y) {
                Hit::RunBrowse
            } else if lay.run_panel.contains(x, y) || lay.run_input.contains(x, y) {
                Hit::RunPanel
            } else {
                Hit::RunCancel // клик мимо панели закрывает, как у модального окна
            };
        }
        if lay.nav_toggle.contains(x, y) {
            return Hit::NavToggle;
        }
        if let Some(i) = lay.nav_items.iter().position(|r| r.contains(x, y)) {
            return Hit::Nav(i);
        }
        if lay.band.contains(x, y) {
            return lay.buttons.iter().find(|b| b.0.contains(x, y)).map_or(Hit::None, |b| Hit::Button(b.1));
        }
        match ui.page {
            Page::Performance => lay.perf_items.iter().position(|r| r.contains(x, y)).map_or(Hit::None, Hit::PerfItem),
            Page::Settings => lay.setting_cards.iter().position(|c| c.0.contains(x, y)).map_or(Hit::None, Hit::Setting),
            _ if ui.has_table() => {
                if lay.header.contains(x, y) {
                    let cols = columns(ui.page);
                    // сначала границы колонок: попасть в них должно быть проще, чем в заголовок (сортировку)
                    let tol = (5.0 * self.scale) as i32;
                    for i in 1..lay.col_x.len() {
                        if cols[i - 1].w == 0.0 {
                            continue; // гибкая колонка занимает остаток — тянуть её границу нечего
                        }
                        if (x - lay.col_x[i]).abs() <= tol {
                            return Hit::ColResize(i);
                        }
                    }
                    return (0..cols.len()).find(|&i| x >= lay.col_x[i] && x < lay.col_x[i + 1]).map_or(Hit::None, Hit::Header);
                }
                if lay.rows_area.contains(x, y) {
                    let content = ui.rows.len() as f64 * (ROW_H * self.scale).round();
                    if content > lay.rows_area.h() as f64 && x >= lay.rows_area.r - (10.0 * self.scale) as i32 {
                        return Hit::VBar;
                    }
                    let i = ((y - lay.rows_area.t) as f64 + ui.scroll) / (ROW_H * self.scale).round();
                    let i = i.floor() as usize;
                    if i < ui.rows.len() {
                        let r = &ui.rows[i];
                        if r.header {
                            return Hit::None; // a section heading is no row to select
                        }
                        let chev_x = lay.col_x[0] + (12.0 * self.scale) as i32 + r.depth as i32 * (22.0 * self.scale) as i32;
                        if matches!(ui.page, Page::Processes | Page::Users) && r.expandable && x >= chev_x - (4.0 * self.scale) as i32 && x < chev_x + (22.0 * self.scale) as i32 {
                            return Hit::Chevron(i);
                        }
                        return Hit::Row(i);
                    }
                }
                Hit::None
            }
            _ => Hit::None,
        }
    }

    pub fn btn_enabled(&self, ui: &Ui, d: &Data, b: Btn) -> bool {
        let has_sel = ui.sel.is_some();
        match b {
            Btn::RunTask | Btn::More => true,
            Btn::EndTask | Btn::Efficiency | Btn::SvcStart | Btn::SvcStop | Btn::StartEnable | Btn::StartDisable | Btn::RuleDelete | Btn::BoostOn | Btn::BoostOff => {
                let _ = d;
                has_sel
            }
        }
    }

    // ================= события мыши/клавиатуры =================
    pub fn on_mouse_move(&self, hwnd: HWND, x: i32, y: i32) {
        let mut ui = self.ui.borrow_mut();
        ui.mouse = (x, y);
        ui.hover_list = !ui.run && ui.has_table() && ui.lay.as_ref().is_some_and(|l| l.rows_area.contains(x, y));
        // тянем границу колонки: ширина = начальная + сдвиг мыши
        if let Some((i, x0, w0)) = ui.col_drag
            && let Some(lay) = ui.lay.clone() {
                let s = self.scale;
                let j = i - 1;
                // не даём колонке уехать за правый край таблицы
                let max_w = (((lay.body.r - lay.col_x[j]) as f64) / s - 8.0).clamp(COL_MIN, COL_MAX);
                let w = (w0 + (x - x0) as f64 / s).clamp(COL_MIN, max_w);
                ui.hit = Hit::ColResize(i);
                let page = ui.page;
                drop(ui);
                {
                    let mut d = self.data.borrow_mut();
                    let v = d.cfg.colw.entry(page as usize).or_insert_with(|| columns(page).iter().map(|c| c.w).collect());
                    if v.len() < j + 1 {
                        v.resize(j + 1, 0.0);
                    }
                    v[j] = w;
                }
                self.invalidate();
                return;
            }
        let hit = self.hit_test(&ui, x, y);
        let mut redraw = hit != ui.hit;
        ui.hit = hit;
        if let Some((sy, s0)) = ui.drag
            && let Some(lay) = ui.lay.clone() {
                let content = ui.rows.len() as f64 * (ROW_H * self.scale).round();
                let area = lay.rows_area.h() as f64;
                if content > area {
                    let thumb = ((area / content) * area).max(24.0 * self.scale);
                    ui.scroll = (s0 + (y - sy) as f64 * (content - area) / (area - thumb)).clamp(0.0, content - area);
                    redraw = true;
                }
            }
        // подсказка над ячейкой «Подозрительное»: появляется после короткой паузы
        let mut want_tip: Option<(String, (i32, i32))> = None;
        if let (Hit::Row(i), Some(lay)) = (hit, &ui.lay)
            && ui.page == Page::Processes {
                let last = lay.col_x.len() - 2;
                if x >= lay.col_x[last] && x < lay.col_x[last + 1]
                    && let Some(r) = ui.rows.get(i)
                        && !r.tip.is_empty() {
                            want_tip = Some((r.tip.clone(), (x, y)));
                        }
            }
        if want_tip.is_none() && ui.tip.is_some() {
            ui.tip = None;
            redraw = true;
        }
        let pending = want_tip.is_some();
        drop(ui);
        unsafe {
            if pending {
                *self.pending_tip().borrow_mut() = want_tip;
                SetTimer(hwnd, 77, 350, None);
            } else {
                KillTimer(hwnd, 77);
            }
            let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            TrackMouseEvent(&mut t);
        }
        if redraw {
            self.invalidate();
        }
    }

    fn pending_tip(&self) -> &'static RefCell<Option<(String, (i32, i32))>> {
        thread_local! { static P: &'static RefCell<Option<(String, (i32, i32))>> = Box::leak(Box::new(RefCell::new(None))); }
        P.with(|p| *p)
    }

    pub fn on_tip_timer(&self, hwnd: HWND) {
        unsafe { KillTimer(hwnd, 77) };
        let Some(tip) = self.pending_tip().borrow_mut().take() else { return };
        if let Some(log) = std::env::var_os("RTASKMGR_TIP_LOG") {
            let _ = std::fs::write(log, &tip.0); // только для автотестов: какой текст показала бы подсказка
        }
        self.ui.borrow_mut().tip = Some(tip);
        self.invalidate();
    }

    pub fn on_mouse_leave(&self) {
        let mut ui = self.ui.borrow_mut();
        ui.hit = Hit::None;
        ui.hover_list = false;
        ui.tip = None;
        drop(ui);
        self.invalidate();
    }

    pub fn on_lbutton_down(&self, hwnd: HWND, x: i32, y: i32) {
        unsafe { SetFocus(hwnd) };
        let hit = {
            let mut ui = self.ui.borrow_mut();
            ui.tip = None;
            self.hit_test(&ui, x, y)
        };
        match hit {
            Hit::RunOk => self.run_command(),
            Hit::RunCancel => self.close_run_dialog(),
            Hit::RunBrowse => self.browse_file(),
            Hit::RunPanel => self.run_input.set_focus(), // клик по панели не должен отбирать ввод у поля
            Hit::NavToggle => {
                let mut ui = self.ui.borrow_mut();
                ui.nav_open = !ui.nav_open;
            }
            Hit::Nav(i) => self.go_page(NAV[i].0),
            Hit::Button(b) => self.on_button(hwnd, b),
            Hit::ColResize(i) => {
                {
                    let mut ui = self.ui.borrow_mut();
                    if let Some(lay) = &ui.lay {
                        let w0 = (lay.col_x[i] - lay.col_x[i - 1]) as f64 / self.scale;
                        ui.col_drag = Some((i, x, w0));
                    }
                }
                unsafe { SetCapture(hwnd) };
            }
            Hit::Header(i) => {
                {
                    let mut ui = self.ui.borrow_mut();
                    let cols = columns(ui.page);
                    let cur = ui.sort_of(ui.page);
                    let numeric = cols[i].align == Align::Right || cols[i].metric.is_some();
                    let ns = if cur.0 == i { (i, !cur.1) } else { (i, numeric) };
                    let p = ui.page;
                    ui.sorts.insert(p, ns);
                    // an explicit sort click must apply at once, even though the pointer is in the header
                    ui.hold = None;
                    ui.rows.clear();
                }
                self.rebuild();
            }
            Hit::Chevron(i) => {
                let key = self.ui.borrow().rows.get(i).map(|r| r.key.clone());
                if let Some(k) = key {
                    self.toggle_expand(&k);
                }
            }
            Hit::Row(i) => {
                let mut dbl: Option<String> = None;
                {
                    let mut ui = self.ui.borrow_mut();
                    if let Some(r) = ui.rows.get(i) {
                        let key = r.key.clone();
                        let now = Instant::now();
                        if let Some((t, k)) = &ui.last_click
                            && *k == key && now.duration_since(*t) < Duration::from_millis(450) {
                                dbl = Some(key.clone());
                            }
                        ui.last_click = Some((now, key.clone()));
                        ui.sel = Some(key);
                    }
                }
                if let Some(k) = dbl {
                    self.toggle_expand(&k);
                }
            }
            Hit::VBar => {
                let mut ui = self.ui.borrow_mut();
                ui.drag = Some((y, ui.scroll));
                unsafe { SetCapture(hwnd) };
            }
            Hit::PerfItem(i) => {
                let kind = perf_kinds(&self.data.borrow()).get(i).copied();
                if let Some(k) = kind {
                    self.ui.borrow_mut().perf_sel = k;
                    self.data.borrow_mut().want_gpu_temp = matches!(k, PerfKind::Gpu(_)); // температура сразу, не ждать следующего такта
                }
            }
            Hit::Setting(i) => self.on_setting(i, x),
            Hit::None => {
                // clicking an empty spot in the list drops the selection and lets the auto-sort resume
                let mut ui = self.ui.borrow_mut();
                let in_rows = ui.lay.as_ref().is_some_and(|l| l.rows_area.contains(x, y));
                if in_rows {
                    ui.sel = None;
                    ui.hold = None;
                }
            }
        }
        self.invalidate();
    }

    pub fn on_lbutton_up(&self) {
        let mut ui = self.ui.borrow_mut();
        let resized = ui.col_drag.take().is_some();
        if ui.drag.take().is_some() || resized {
            unsafe { ReleaseCapture() };
        }
        drop(ui);
        if resized {
            self.save_settings(); // ширины колонок переживают перезапуск
        }
    }

    pub fn on_wheel(&self, delta: i16) {
        let mut ui = self.ui.borrow_mut();
        ui.scroll -= delta as f64 / 120.0 * 3.0 * (ROW_H * self.scale).round();
        ui.tip = None;
        drop(ui);
        self.invalidate();
    }

    pub fn on_rbutton_up(&self, hwnd: HWND, x: i32, y: i32) {
        let hit = {
            let ui = self.ui.borrow();
            self.hit_test(&ui, x, y)
        };
        if let Hit::Row(i) | Hit::Chevron(i) = hit {
            {
                let mut ui = self.ui.borrow_mut();
                if let Some(r) = ui.rows.get(i) {
                    ui.sel = Some(r.key.clone());
                }
            }
            self.invalidate();
            let items = self.row_menu();
            let (px, py) = self.to_screen(hwnd, x, y);
            if let Some(a) = self.show_menu(hwnd, &items, px, py) {
                self.do_act(a);
            }
        }
    }

    fn to_screen(&self, hwnd: HWND, x: i32, y: i32) -> (i32, i32) {
        let mut p = winapi::shared::windef::POINT { x, y };
        unsafe { ClientToScreen(hwnd, &mut p) };
        (p.x, p.y)
    }

    pub fn on_key(&self, hwnd: HWND, vk: u32) {
        let ctrl = unsafe { GetKeyState(VK_CONTROL) } < 0;
        let (page, n) = {
            let ui = self.ui.borrow();
            (ui.page, ui.rows.len())
        };
        if ctrl && vk == 'F' as u32 && self.ui.borrow().page_has_search() {
            unsafe { SetFocus(self.search.handle.hwnd().unwrap_or(hwnd)) };
            return;
        }
        // type-ahead: a letter typed over the list narrows the search, as in the Windows Task Manager (#563)
        if !ctrl && self.ui.borrow().page_has_search()
            && let Some(ch) = typeahead::key_char(vk, unsafe { GetKeyState(VK_SHIFT) } < 0)
            && let Some(text) = typeahead::typed(&self.search.text(), ch)
        {
            self.search.set_text(&text);
            self.on_search_changed();
            return;
        }
        if !self.ui.borrow().has_table() || n == 0 {
            return;
        }
        let cur = {
            let ui = self.ui.borrow();
            ui.sel.as_ref().and_then(|k| ui.rows.iter().position(|r| &r.key == k))
        };
        let step = ((self.ui.borrow().lay.as_ref().map_or(10, |l| l.rows_area.h()) as f64 / (ROW_H * self.scale).round()) as usize).max(1);
        let target = match vk as i32 {
            VK_DOWN => Some(cur.map_or(0, |c| (c + 1).min(n - 1))),
            VK_UP => Some(cur.map_or(0, |c| c.saturating_sub(1))),
            VK_NEXT => Some(cur.map_or(0, |c| (c + step).min(n - 1))),
            VK_PRIOR => Some(cur.map_or(0, |c| c.saturating_sub(step))),
            VK_HOME => Some(0),
            VK_END => Some(n - 1),
            VK_RIGHT | VK_LEFT => {
                let key = self.ui.borrow().sel.clone();
                if let Some(k) = key {
                    let want_open = vk as i32 == VK_RIGHT;
                    let open = self.ui.borrow().expanded.contains(&k);
                    if want_open != open && matches!(page, Page::Processes | Page::Users) {
                        self.toggle_expand(&k);
                    }
                }
                None
            }
            VK_DELETE => {
                self.do_act(Act::EndTask);
                None
            }
            VK_F5 => {
                {
                    let mut ui = self.ui.borrow_mut();
                    ui.hold = None;
                    ui.rows.clear();
                }
                self.tick();
                None
            }
            _ => None,
        };
        if let Some(t) = target {
            let mut ui = self.ui.borrow_mut();
            let t = skip_header(&ui.rows, t, !matches!(vk as i32, VK_UP | VK_PRIOR)); // the section headings are no rows to land on
            ui.sel = Some(ui.rows[t].key.clone());
            // держим выбранную строку в видимой области
            if let Some(lay) = ui.lay.clone() {
                let rh = (ROW_H * self.scale).round();
                let (top, bot) = (t as f64 * rh, (t as f64 + 1.0) * rh);
                if top < ui.scroll {
                    ui.scroll = top;
                } else if bot > ui.scroll + lay.rows_area.h() as f64 {
                    ui.scroll = bot - lay.rows_area.h() as f64;
                }
            }
        }
        self.invalidate();
    }

    // ================= страницы, строки =================
    pub fn go_page(&self, p: Page) {
        {
            let mut ui = self.ui.borrow_mut();
            if ui.page == p {
                return;
            }
            ui.page = p;
            ui.scroll = 0.0;
            ui.sel = None;
            ui.search.clear();
            ui.rows.clear();
            ui.hold = None;
            ui.tip = None;
        }
        self.search.set_text("");
        {
            let mut d = self.data.borrow_mut();
            match p {
                Page::Startup => d.load_startup(),
                Page::History => d.load_history(),
                _ => {}
            }
        }
        self.rebuild();
        self.save_settings();
    }

    pub fn rebuild(&self) {
        let d = self.data.borrow();
        let mut ui = self.ui.borrow_mut();
        if !ui.has_table() {
            return;
        }
        let mut rows = {
            let ctx = BuildCtx { page: ui.page, search: &ui.search, expanded: &ui.expanded, sort: ui.sort_of(ui.page) };
            build_rows(&d, &ctx)
        };
        // While the pointer is over the list or a row is selected the order stays put; the numbers keep
        // refreshing in place, so a process cannot move away right as it is clicked.
        if ui.hover_list || ui.sel.is_some() {
            let prev = ui.hold.take().unwrap_or_else(|| ui.rows.iter().map(|r| r.key.clone()).collect());
            rows = keep_order(rows, &prev);
            ui.hold = Some(rows.iter().map(|r| r.key.clone()).collect());
        } else {
            ui.hold = None;
        }
        if let Some(k) = ui.sel.clone()
            && !rows.iter().any(|r| r.key == k) {
                ui.sel = None;
            }
        ui.rows = rows;
    }

    fn toggle_expand(&self, key: &str) {
        {
            let mut ui = self.ui.borrow_mut();
            if !ui.expanded.remove(key) {
                ui.expanded.insert(key.to_string());
            }
        }
        self.rebuild();
    }

    /// Из таймера: Windows-таймер может тикать чаще заданного, поэтому режем частоту.
    /// Hidden in the tray or minimized: nothing is drawn, so a look every 5 s (rules, history, notices) is enough.
    fn hidden(&self) -> bool {
        self.win.handle.hwnd().is_none_or(|h| unsafe { IsWindowVisible(h) == 0 || IsIconic(h) != 0 })
    }

    pub fn on_timer(&self) {
        // Elevated windows can miss appearance broadcasts from unelevated settings apps.
        self.refresh_system_theme();
        let every = if self.hidden() { 4900 } else { 900 };
        if self.last_tick.get().elapsed() >= Duration::from_millis(every) {
            self.last_tick.set(Instant::now());
            self.tick();
        }
    }

    pub fn tick(&self) {
        {
            let ui = self.ui.borrow();
            self.data.borrow_mut().want_gpu_temp = ui.page == Page::Performance && matches!(ui.perf_sel, PerfKind::Gpu(_));
        }
        let mut notes = self.data.borrow_mut().refresh();
        notes.extend(crate::boost::take_done()); // фоновые действия страницы «Ускорение»
        if !notes.is_empty() {
            let msg = notes.join("; ");
            self.toast(&msg);
            self.tray.show(&msg, Some(t!("Диспетчер задач", "Task Manager", ja: "タスク マネージャー", pt: "Gerenciador de Tarefas", zh: "任务管理器", es: "Administrador de tareas", de: "Task-Manager", fr: "Gestionnaire des tâches", tr: "Görev Yöneticisi", tw: "工作管理員")), None, None);
        }
        if self.hidden() {
            return; // the table, the page lists and the repaint wait until the window is shown
        }
        {
            let (page, ticks) = (self.ui.borrow().page, self.data.borrow().ticks);
            let mut d = self.data.borrow_mut();
            if page == Page::Startup && ticks % 10 == 0 {
                d.load_startup();
            }
            if page == Page::History && ticks % 30 == 0 {
                d.load_history();
            }
        }
        self.rebuild();
        {
            let mut ui = self.ui.borrow_mut();
            if ui.toast.as_ref().is_some_and(|t| t.1.elapsed() > Duration::from_secs(4)) {
                ui.toast = None;
            }
        }
        self.invalidate();
    }

    pub fn toast(&self, msg: &str) {
        self.ui.borrow_mut().toast = Some((msg.to_string(), Instant::now()));
        self.invalidate();
    }

    pub fn on_search_changed(&self) {
        let t = self.search.text();
        {
            let mut ui = self.ui.borrow_mut();
            ui.search = t;
            ui.scroll = 0.0;
            ui.hold = None;
            ui.rows.clear();
        }
        self.rebuild();
        self.invalidate();
    }

    // ================= кнопки, настройки =================
    fn on_button(&self, hwnd: HWND, b: Btn) {
        match b {
            Btn::RunTask => self.do_act(Act::RunTask),
            Btn::EndTask => self.do_act(Act::EndTask),
            Btn::Efficiency => self.do_act(Act::Efficiency),
            Btn::SvcStart => self.do_act(Act::SvcStart),
            Btn::SvcStop => self.do_act(Act::SvcStop),
            Btn::StartEnable => self.do_act(Act::StartEnable),
            Btn::StartDisable => self.do_act(Act::StartDisable),
            Btn::RuleDelete => self.do_act(Act::RuleDelete),
            Btn::BoostOn => self.do_act(Act::BoostOn),
            Btn::BoostOff => self.do_act(Act::BoostOff),
            Btn::More => {
                let items = self.more_menu();
                let r = self.ui.borrow().lay.as_ref().and_then(|l| l.buttons.iter().find(|x| x.1 == Btn::More).map(|x| x.0));
                if let Some(r) = r {
                    let (x, y) = self.to_screen(hwnd, r.r - 220, r.b + 2);
                    if let Some(a) = self.show_menu(hwnd, &items, x, y) {
                        self.do_act(a);
                    }
                }
            }
        }
    }

    fn on_setting(&self, i: usize, x: i32) {
        let id = self.ui.borrow().lay.as_ref().and_then(|l| l.setting_cards.get(i).map(|c| (c.1, c.0)));
        let Some((id, r)) = id else { return };
        match id {
            SettingId::Theme => {
                let ctl_l = r.r - (200.0 * self.scale) as i32;
                let seg = ((x - ctl_l) / (((200.0 * self.scale) as i32 - (16.0 * self.scale) as i32) / 3).max(1)).clamp(0, 2);
                self.do_act(Act::SetTheme(seg as u8));
            }
            SettingId::Tray => self.do_act(Act::ToggleTray),
            SettingId::Autostart => self.do_act(Act::ToggleAutostart),
            SettingId::Etw => self.do_act(Act::ToggleEtw),
            SettingId::GpuTemp => self.do_act(Act::ToggleGpuTemp),
        }
    }

    // ================= меню =================
    fn selected_row(&self) -> Option<Row> {
        let ui = self.ui.borrow();
        ui.sel.as_ref().and_then(|k| ui.rows.iter().find(|r| &r.key == k).cloned())
    }

    fn row_menu(&self) -> Vec<MI> {
        let page = self.ui.borrow().page;
        match page {
            Page::Processes | Page::Users | Page::Details => {
                let mut v = vec![];
                if let Some(r) = self.selected_row()
                    && r.expandable {
                        v.push(MI::Item(if r.expanded { t!("Свернуть", "Collapse", ja: "折りたたむ", pt: "Recolher", zh: "折叠", es: "Contraer", de: "Zuklappen", fr: "Réduire", tr: "Daralt", tw: "摺疊") } else { t!("Развернуть", "Expand", ja: "展開", pt: "Expandir", zh: "展开", es: "Expandir", de: "Aufklappen", fr: "Développer", tr: "Genişlet", tw: "展開") }, Act::Toggle));
                        v.push(MI::Sep);
                    }
                v.extend([
                    MI::Item(t!("Снять задачу", "End task", ja: "タスクの終了", pt: "Finalizar tarefa", zh: "结束任务", es: "Finalizar tarea", de: "Task beenden", fr: "Terminer la tâche", tr: "Görevi sonlandır", tw: "結束工作"), Act::EndTask),
                    MI::Item(t!("Завершить дерево процессов", "End process tree", ja: "プロセス ツリーの終了", pt: "Finalizar árvore de processos", zh: "结束进程树", es: "Finalizar árbol de procesos", de: "Prozessstruktur beenden", fr: "Terminer l’arborescence des processus", tr: "İşlem ağacını sonlandır", tw: "結束處理程序樹狀目錄"), Act::EndTree),
                    MI::Item(t!("Режим эффективности", "Efficiency mode", ja: "効率モード", pt: "Modo de eficiência", zh: "能效模式", es: "Modo de eficiencia", de: "Effizienzmodus", fr: "Mode d’efficacité", tr: "Verimlilik modu", tw: "效率模式"), Act::Efficiency),
                    MI::Item(t!("Приостановить", "Suspend", ja: "中断", pt: "Suspender", zh: "挂起", es: "Suspender", de: "Anhalten", fr: "Suspendre", tr: "Askıya al", tw: "暫停"), Act::Suspend(true)),
                    MI::Item(t!("Возобновить", "Resume", ja: "再開", pt: "Retomar", zh: "继续", es: "Reanudar", de: "Fortsetzen", fr: "Reprendre", tr: "Devam ettir", tw: "繼續"), Act::Suspend(false)),
                    MI::Sep,
                    MI::Sub(t!("Приоритет", "Priority", ja: "優先度", pt: "Prioridade", zh: "优先级", es: "Prioridad", de: "Priorität", fr: "Priorité", tr: "Öncelik", tw: "優先順序"), sys::PRIORITIES.iter().map(|p| MI::Item(p.0, Act::Prio(p.1))).collect()),
                    MI::Sub(t!("Ядра процессора", "CPU cores", ja: "CPU コア", pt: "Núcleos da CPU", zh: "CPU 核心", es: "Núcleos de CPU", de: "CPU-Kerne", fr: "Cœurs du processeur", tr: "CPU çekirdekleri", tw: "CPU 核心"), vec![MI::Item(t!("Все ядра", "All cores", ja: "すべてのコア", pt: "Todos os núcleos", zh: "所有核心", es: "Todos los núcleos", de: "Alle Kerne", fr: "Tous les cœurs", tr: "Tüm çekirdekler", tw: "所有核心"), Act::Affinity(false)), MI::Item(t!("Только половина ядер", "Half of the cores only", ja: "コアの半分のみ", pt: "Apenas metade dos núcleos", zh: "仅一半核心", es: "Solo la mitad de los núcleos", de: "Nur die Hälfte der Kerne", fr: "La moitié des cœurs uniquement", tr: "Çekirdeklerin yalnızca yarısı", tw: "僅使用一半核心"), Act::Affinity(true))]),
                    MI::Sep,
                    MI::Item(t!("Открыть расположение файла", "Open file location", ja: "ファイルの場所を開く", pt: "Abrir local do arquivo", zh: "打开文件所在位置", es: "Abrir ubicación del archivo", de: "Dateispeicherort öffnen", fr: "Ouvrir l’emplacement du fichier", tr: "Dosya konumunu aç", tw: "開啟檔案位置"), Act::OpenDir),
                    MI::Item(t!("Копировать командную строку", "Copy command line", ja: "コマンド ラインをコピー", pt: "Copiar linha de comando", zh: "复制命令行", es: "Copiar línea de comandos", de: "Befehlszeile kopieren", fr: "Copier la ligne de commande", tr: "Komut satırını kopyala", tw: "複製命令列"), Act::CopyCmd),
                    MI::Sep,
                    MI::Item(t!("Правило: понижать приоритет при ЦП > 25% дольше 60 с", "Rule: lower priority when CPU > 25% for over 60 s", ja: "ルール: CPU が 60 秒を超えて 25% を超えたら優先度を下げる", pt: "Regra: reduzir a prioridade quando a CPU > 25% por mais de 60 s", zh: "规则：CPU 超过 25% 持续 60 秒以上时降低优先级", es: "Regla: bajar la prioridad si la CPU supera el 25% durante más de 60 s", de: "Regel: Priorität senken, wenn CPU > 25 % länger als 60 s", fr: "Règle : réduire la priorité si le processeur dépasse 25 % pendant plus de 60 s", tr: "Kural: CPU 60 saniyeden uzun süre %25'i aşarsa önceliği düşür", tw: "規則：當 CPU > 25% 持續超過 60 秒時降低優先順序"), Act::RuleLower),
                    MI::Item(t!("Правило: уведомлять при ЦП > 25% дольше 60 с", "Rule: notify when CPU > 25% for over 60 s", ja: "ルール: CPU が 60 秒を超えて 25% を超えたら通知する", pt: "Regra: avisar quando a CPU > 25% por mais de 60 s", zh: "规则：CPU 超过 25% 持续 60 秒以上时通知", es: "Regla: avisar si la CPU supera el 25% durante más de 60 s", de: "Regel: benachrichtigen, wenn CPU > 25 % länger als 60 s", fr: "Règle : avertir si le processeur dépasse 25 % pendant plus de 60 s", tr: "Kural: CPU 60 saniyeden uzun süre %25'i aşarsa bildir", tw: "規則：當 CPU > 25% 持續超過 60 秒時通知"), Act::RuleNotify),
                ]);
                if self.selected_row().is_some_and(|r| priority_rule_name(&self.data.borrow().procs, &r.pids).is_some()) {
                    v.push(priority_rule_menu());
                }
                v
            }
            Page::Services => vec![MI::Item(t!("Запустить службу", "Start service", ja: "サービスを開始", pt: "Iniciar serviço", zh: "启动服务", es: "Iniciar servicio", de: "Dienst starten", fr: "Démarrer le service", tr: "Hizmeti başlat", tw: "啟動服務"), Act::SvcStart), MI::Item(t!("Остановить службу", "Stop service", ja: "サービスを停止", pt: "Parar serviço", zh: "停止服务", es: "Detener servicio", de: "Dienst beenden", fr: "Arrêter le service", tr: "Hizmeti durdur", tw: "停止服務"), Act::SvcStop)],
            Page::Startup => vec![MI::Item(t!("Включить", "Enable", ja: "有効にする", pt: "Ativar", zh: "启用", es: "Habilitar", de: "Aktivieren", fr: "Activer", tr: "Etkinleştir", tw: "啟用"), Act::StartEnable), MI::Item(t!("Отключить", "Disable", ja: "無効にする", pt: "Desativar", zh: "禁用", es: "Deshabilitar", de: "Deaktivieren", fr: "Désactiver", tr: "Devre dışı bırak", tw: "停用"), Act::StartDisable), MI::Sep, MI::Item(t!("Открыть расположение файла", "Open file location", ja: "ファイルの場所を開く", pt: "Abrir local do arquivo", zh: "打开文件所在位置", es: "Abrir ubicación del archivo", de: "Dateispeicherort öffnen", fr: "Ouvrir l’emplacement du fichier", tr: "Dosya konumunu aç", tw: "開啟檔案位置"), Act::OpenDir)],
            Page::Rules => {
                let rule = self.selected_row().and_then(|r| r.key.parse::<usize>().ok())
                    .and_then(|i| self.data.borrow().rules.get(i).cloned());
                let enabled = rule.as_ref().is_some_and(|r| r.enabled);
                let mut items = vec![
                    MI::Check(t!("Включено", "Enabled", ja: "有効", pt: "Ativada", zh: "已启用", es: "Activada", de: "Aktiviert", fr: "Activée", tr: "Etkin", tw: "已啟用", ko: "사용"), Act::RuleToggle, enabled),
                    MI::Item(t!("Удалить правило", "Delete rule", ja: "ルールを削除", pt: "Excluir regra", zh: "删除规则", es: "Eliminar regla", de: "Regel löschen", fr: "Supprimer la règle", tr: "Kuralı sil", tw: "刪除規則"), Act::RuleDelete),
                ];
                if rule.is_some_and(|r| matches!(r.act, store::RuleAct::Priority(_))) {
                    items.insert(0, priority_rule_menu());
                }
                items
            }
            Page::Boost => vec![MI::Item(t!("Включить", "Enable", ja: "有効にする", pt: "Ativar", zh: "启用", es: "Habilitar", de: "Aktivieren", fr: "Activer", tr: "Etkinleştir", tw: "啟用"), Act::BoostOn), MI::Item(t!("Выключить", "Disable", ja: "無効にする", pt: "Desativar", zh: "禁用", es: "Deshabilitar", de: "Deaktivieren", fr: "Désactiver", tr: "Devre dışı bırak", tw: "停用"), Act::BoostOff)],
            _ => vec![],
        }
    }

    fn more_menu(&self) -> Vec<MI> {
        let d = self.data.borrow();
        vec![
            MI::Item(t!("Запустить новую задачу", "Run new task", ja: "新しいタスクの実行", pt: "Executar nova tarefa", zh: "运行新任务", es: "Ejecutar nueva tarea", de: "Neuen Task ausführen", fr: "Exécuter une nouvelle tâche", tr: "Yeni görev çalıştır", tw: "執行新工作"), Act::RunTask),
            MI::Item(t!("Экспорт в CSV", "Export to CSV", ja: "CSV にエクスポート", pt: "Exportar para CSV", zh: "导出为 CSV", es: "Exportar a CSV", de: "Als CSV exportieren", fr: "Exporter au format CSV", tr: "CSV'ye aktar", tw: "匯出為 CSV"), Act::Export),
            MI::Sep,
            MI::Sub(t!("Тема", "Theme", ja: "テーマ", pt: "Tema", zh: "主题", es: "Tema", de: "Design", fr: "Thème", tr: "Tema", tw: "佈景主題", ko: "테마"), vec![MI::Check(t!("Светлая", "Light", ja: "ライト", pt: "Claro", zh: "浅色", es: "Claro", de: "Hell", fr: "Clair", tr: "Açık", tw: "淺色"), Act::SetTheme(0), d.cfg.theme == 0), MI::Check(t!("Тёмная", "Dark", ja: "ダーク", pt: "Escuro", zh: "深色", es: "Oscuro", de: "Dunkel", fr: "Sombre", tr: "Koyu", tw: "深色"), Act::SetTheme(1), d.cfg.theme == 1), MI::Check(t!("Системная", "System", ja: "システム", pt: "Sistema", zh: "系统", es: "Sistema", fr: "Système", tr: "Sistem", tw: "系統"), Act::SetTheme(2), d.cfg.theme == 2)]),
            MI::Item(t!("Параметры", "Settings", ja: "設定", pt: "Configurações", zh: "设置", es: "Configuración", de: "Einstellungen", fr: "Paramètres", tr: "Ayarlar", tw: "設定"), Act::Go(Page::Settings)),
        ]
        .into_iter()
        .chain((!d.is_admin).then_some([MI::Sep, MI::Item(t!("Перезапустить от имени администратора", "Restart as administrator", ja: "管理者として再起動", pt: "Reiniciar como administrador", zh: "以管理员身份重启", es: "Reiniciar como administrador", de: "Als Administrator neu starten", fr: "Redémarrer en tant qu’administrateur", tr: "Yönetici olarak yeniden başlat", tw: "以系統管理員身分重新啟動"), Act::RelaunchAdmin)]).into_iter().flatten())
        .collect()
    }

    pub fn tray_menu(&self) -> Vec<MI> {
        let d = self.data.borrow();
        vec![
            MI::Item(t!("Показать окно", "Show window", ja: "ウィンドウを表示", pt: "Mostrar janela", zh: "显示窗口", es: "Mostrar ventana", de: "Fenster anzeigen", fr: "Afficher la fenêtre", tr: "Pencereyi göster", tw: "顯示視窗"), Act::ShowWindow),
            MI::Sep,
            MI::Check(t!("Закрытие окна сворачивает в трей", "Closing the window minimizes to tray", ja: "ウィンドウを閉じるとトレイに最小化", pt: "Fechar a janela minimiza para a bandeja", zh: "关闭窗口时最小化到托盘", es: "Cerrar la ventana la minimiza a la bandeja", de: "Beim Schließen des Fensters in den Infobereich minimieren", fr: "La fermeture de la fenêtre réduit l’application dans la zone de notification", tr: "Pencereyi kapatınca tepsiye küçült", tw: "關閉視窗時最小化至系統匣"), Act::ToggleTray, d.cfg.to_tray),
            MI::Check(t!("Запускать при входе в Windows", "Start with Windows", ja: "Windows と同時に起動", pt: "Iniciar com o Windows", zh: "随 Windows 启动", es: "Iniciar con Windows", de: "Mit Windows starten", fr: "Démarrer avec Windows", tr: "Windows ile başlat", tw: "隨 Windows 啟動"), Act::ToggleAutostart, startup::self_autostart()),
            MI::Check(t!("Сеть по процессам (ETW, администратор)", "Per-process network (ETW, administrator)", ja: "プロセスごとのネットワーク (ETW、管理者)", pt: "Rede por processo (ETW, administrador)", zh: "按进程统计网络（ETW，管理员）", es: "Red por proceso (ETW, administrador)", de: "Netzwerk pro Prozess (ETW, Administrator)", fr: "Réseau par processus (ETW, administrateur)", tr: "İşlem başına ağ (ETW, yönetici)", tw: "個別處理程序網路流量（ETW，系統管理員）"), Act::ToggleEtw, d.etw.is_some()),
            MI::Sep,
        ]
        .into_iter()
        .chain((!d.is_admin).then_some(MI::Item(t!("Перезапустить от имени администратора", "Restart as administrator", ja: "管理者として再起動", pt: "Reiniciar como administrador", zh: "以管理员身份重启", es: "Reiniciar como administrador", de: "Als Administrator neu starten", fr: "Redémarrer en tant qu’administrateur", tr: "Yönetici olarak yeniden başlat", tw: "以系統管理員身分重新啟動"), Act::RelaunchAdmin)))
        .chain([MI::Item(t!("Выход", "Exit", ja: "終了", pt: "Sair", zh: "退出", es: "Salir", de: "Beenden", fr: "Quitter", tr: "Çıkış", tw: "結束"), Act::Exit)])
        .collect()
    }

    pub fn show_menu(&self, hwnd: HWND, items: &[MI], x: i32, y: i32) -> Option<Act> {
        if items.is_empty() {
            return None;
        }
        set_menu_theme(self.ui.borrow().th.dark);
        let mut acts: Vec<Act> = vec![];
        let menu = build_menu(items, &mut acts);
        let id = unsafe {
            SetForegroundWindow(hwnd);
            TrackPopupMenuEx(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, x, y, hwnd, null_mut())
        };
        unsafe { DestroyMenu(menu) };
        (id > 0).then(|| acts[id as usize - 1])
    }

    // ================= действия =================
    pub fn do_act(&self, act: Act) {
        match act {
            Act::ShowWindow => return self.show_window(),
            Act::Exit => return self.quit(),
            Act::RelaunchAdmin => {
                self.save_settings(); // the new instance reads them at start: same page, same columns
                if sys::relaunch_as_admin("") {
                    return self.quit();
                }
                return self.toast(t!("Запуск от имени администратора отменён", "Running as administrator was cancelled", ja: "管理者としての実行がキャンセルされました", pt: "A execução como administrador foi cancelada", zh: "已取消以管理员身份运行", es: "Se canceló la ejecución como administrador", de: "Das Ausführen als Administrator wurde abgebrochen", fr: "Le lancement en tant qu’administrateur a été annulé", tr: "Yönetici olarak çalıştırma iptal edildi", tw: "已取消以系統管理員身分執行"));
            }
            Act::Go(p) => return self.go_page(p),
            Act::RunTask => {
                // своё окно ввода: «Выполнить» проводника тянет за собой процесс explorer.exe,
                // который после закрытия диалога живёт ещё десятки секунд (время жизни COM-сервера)
                self.open_run_dialog();
                return;
            }
            Act::SetTheme(t) => {
                self.data.borrow_mut().cfg.theme = t;
                self.apply_theme();
                self.save_settings();
                return;
            }
            Act::ToggleTray => {
                let on = {
                    let mut d = self.data.borrow_mut();
                    d.cfg.to_tray = !d.cfg.to_tray;
                    d.cfg.tray_asked = true;
                    d.cfg.to_tray
                };
                self.toast(if on { t!("Закрытие окна будет сворачивать в трей", "Closing the window will minimize to tray", ja: "ウィンドウを閉じるとトレイに最小化されます", pt: "Fechar a janela vai minimizar para a bandeja", zh: "关闭窗口将最小化到托盘", es: "Cerrar la ventana la minimizará a la bandeja", de: "Beim Schließen wird das Fenster in den Infobereich minimiert", fr: "La fermeture de la fenêtre réduira l’application dans la zone de notification", tr: "Pencereyi kapatınca tepsiye küçülecek", tw: "關閉視窗時將最小化至系統匣") } else { t!("Закрытие окна завершит программу", "Closing the window will quit the program", ja: "ウィンドウを閉じるとプログラムが終了します", pt: "Fechar a janela vai encerrar o programa", zh: "关闭窗口将退出程序", es: "Cerrar la ventana cerrará el programa", de: "Beim Schließen des Fensters wird das Programm beendet", fr: "La fermeture de la fenêtre quittera le programme", tr: "Pencereyi kapatınca programdan çıkılacak", tw: "關閉視窗時將結束程式") });
                self.save_settings();
                return;
            }
            Act::ToggleAutostart => {
                let want = !startup::self_autostart();
                let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
                let ok = startup::set_self_autostart(want, &exe);
                self.toast(match (ok, startup::self_autostart()) {
                    (true, true) => t!("Программа будет запускаться при входе в Windows (сразу в трей)", "The program will start with Windows (straight to the tray)", ja: "プログラムは Windows と同時に起動します (トレイに直接)", pt: "O programa vai iniciar com o Windows (direto na bandeja)", zh: "程序将随 Windows 启动（直接进托盘）", es: "El programa se iniciará con Windows (directo a la bandeja)", de: "Das Programm startet mit Windows (direkt im Infobereich)", fr: "Le programme démarrera avec Windows (directement dans la zone de notification)", tr: "Program Windows ile başlayacak (doğrudan tepsiye)", tw: "程式將隨 Windows 啟動（直接進入系統匣）"),
                    (true, false) => t!("Автозапуск программы отключён", "Autostart is disabled", ja: "自動起動は無効です", pt: "A inicialização automática está desativada", zh: "已禁用自动启动", es: "El inicio automático está desactivado", de: "Autostart ist deaktiviert", fr: "Le démarrage automatique est désactivé", tr: "Otomatik başlatma kapalı", tw: "已停用自動啟動"),
                    _ => t!("Не удалось изменить автозапуск", "Could not change autostart", ja: "自動起動を変更できませんでした", pt: "Não foi possível alterar a inicialização automática", zh: "无法更改自动启动", es: "No se pudo cambiar el inicio automático", de: "Autostart konnte nicht geändert werden", fr: "Impossible de modifier le démarrage automatique", tr: "Otomatik başlatma değiştirilemedi", tw: "無法變更自動啟動設定"),
                });
                return;
            }
            Act::ToggleEtw => {
                let msg = {
                    let mut d = self.data.borrow_mut();
                    if !d.is_admin {
                        t!("Сеть по процессам требует прав администратора — запустите программу от имени администратора", "Per-process network needs administrator rights - run the program as administrator", ja: "プロセスごとのネットワークには管理者権限が必要です。管理者として実行してください", pt: "A rede por processo exige direitos de administrador - execute o programa como administrador", zh: "按进程统计网络需要管理员权限——请以管理员身份运行程序", es: "La red por proceso necesita permisos de administrador: ejecuta el programa como administrador", de: "Netzwerk pro Prozess erfordert Administratorrechte - Programm als Administrator ausführen", fr: "Le réseau par processus nécessite les droits d’administrateur : exécutez le programme en tant qu’administrateur", tr: "İşlem başına ağ için yönetici izni gerekiyor; programı yönetici olarak aç", tw: "個別處理程序網路流量需要系統管理員權限——請以系統管理員身分執行程式").to_string()
                    } else if let Some(s) = d.etw.take() {
                        crate::net::stop(s);
                        d.net.clear();
                        d.cfg.etw = false;
                        t!("Сеть по процессам выключена", "Per-process network is off", ja: "プロセスごとのネットワークはオフです", pt: "A rede por processo está desligada", zh: "按进程统计网络已关闭", es: "La red por proceso está desactivada", de: "Netzwerk pro Prozess ist aus", fr: "Le réseau par processus est désactivé", tr: "İşlem başına ağ kapalı", tw: "已關閉個別處理程序網路流量").into()
                    } else {
                        d.etw = crate::net::start();
                        d.cfg.etw = d.etw.is_some();
                        if d.etw.is_some() { t!("Сеть по процессам включена (колонка «Сеть»)", "Per-process network is on ('Network' column)", ja: "プロセスごとのネットワークはオンです (「ネットワーク」列)", pt: "A rede por processo está ligada (coluna 'Rede')", zh: "按进程统计网络已开启（「网络」列）", es: "La red por proceso está activada (columna «Red»)", de: "Netzwerk pro Prozess ist an (Spalte „Netzwerk“)", fr: "Le réseau par processus est activé (colonne « Réseau »)", tr: "İşlem başına ağ açık ('Ağ' sütunu)", tw: "已開啟個別處理程序網路流量（「網路」欄）").into() } else { t!("Не удалось запустить ETW", "Could not start ETW", ja: "ETW を開始できませんでした", pt: "Não foi possível iniciar o ETW", zh: "无法启动 ETW", es: "No se pudo iniciar ETW", de: "ETW konnte nicht gestartet werden", fr: "Impossible de démarrer ETW", tr: "ETW başlatılamadı", tw: "無法啟動 ETW").into() }
                    }
                };
                self.toast(&msg);
                self.save_settings();
                return;
            }
            Act::ToggleGpuTemp => {
                let on = {
                    let mut d = self.data.borrow_mut();
                    d.cfg.gpu_temp_always = !d.cfg.gpu_temp_always;
                    d.cfg.gpu_temp_always
                };
                self.toast(if on { t!("Температура GPU читается постоянно", "GPU temperature is read continuously", ja: "GPU 温度を常時読み取ります", pt: "A temperatura da GPU é lida continuamente", zh: "正在持续读取 GPU 温度", es: "La temperatura de la GPU se lee todo el tiempo", de: "Die GPU-Temperatur wird fortlaufend gelesen", fr: "La température du GPU est lue en continu", tr: "GPU sıcaklığı sürekli okunuyor", tw: "正在持續讀取 GPU 溫度") } else { t!("Температура GPU читается только на странице GPU", "GPU temperature is read only on the GPU page", ja: "GPU 温度は GPU ページでのみ読み取ります", pt: "A temperatura da GPU é lida só na página da GPU", zh: "仅在 GPU 页面读取 GPU 温度", es: "La temperatura de la GPU solo se lee en la página de la GPU", de: "Die GPU-Temperatur wird nur auf der GPU-Seite gelesen", fr: "La température du GPU est lue uniquement dans la page GPU", tr: "GPU sıcaklığı yalnızca GPU sayfasında okunuyor", tw: "僅在 GPU 頁面讀取 GPU 溫度") });
                self.save_settings();
                return;
            }
            Act::Export => return self.export(),
            _ => {}
        }
        let page = self.ui.borrow().page;
        let Some(row) = self.selected_row() else {
            self.toast(t!("Сначала выберите строку в списке", "Select a row in the list first", ja: "先にリストで行を選択してください", pt: "Selecione primeiro uma linha na lista", zh: "请先在列表中选择一行", es: "Primero selecciona una fila de la lista", de: "Wählen Sie zuerst eine Zeile in der Liste aus", fr: "Sélectionnez d’abord une ligne dans la liste", tr: "Önce listeden bir satır seç", tw: "請先在清單中選取一列"));
            return;
        };
        if act == Act::Toggle {
            return self.toggle_expand(&row.key);
        }
        match page {
            Page::Services => return self.act_service(&row, act),
            Page::Startup => return self.act_startup(&row, act),
            Page::Boost => return self.act_boost(&row, act),
            Page::Rules => {
                if let Ok(i) = row.key.parse::<usize>() {
                    let mut d = self.data.borrow_mut();
                    if i < d.rules.len() {
                        match act {
                            Act::RuleDelete => { d.rules.remove(i); }
                            Act::RuleToggle => { d.rules[i].enabled = !d.rules[i].enabled; }
                            Act::RulePriority(class) => {
                                let name = d.rules[i].proc.clone();
                                if !matches!(d.rules[i].act, store::RuleAct::Priority(_)) { return; }
                                let enabled = d.rules[i].enabled;
                                store::set_priority_rule(&mut d.rules, &name, class);
                                d.rules[i].enabled = enabled;
                            }
                            _ => return,
                        }
                        d.reset_rule_timers();
                    }
                }
                self.save_settings();
                self.rebuild();
                return;
            }
            _ => {}
        }
        self.act_process(&row, act);
    }

    fn act_process(&self, row: &Row, act: Act) {
        let mut pids: Vec<u32> = row.pids.iter().copied().filter(|&p| p != 0).collect();
        if pids.is_empty() {
            return;
        }
        if matches!(act, Act::EndTask | Act::EndTree | Act::Suspend(true)) {
            let d = self.data.borrow();
            let total = pids.len();
            pids.retain(|&p| d.sys.process(sysinfo::Pid::from_u32(p)).is_none_or(|x| !CRITICAL.contains(&x.name().to_string_lossy().to_lowercase().as_str())));
            if pids.len() < total {
                drop(d);
                self.toast(t!("Критичные системные процессы (csrss, lsass, smss и т.п.) защищены и пропущены", "Critical system processes (csrss, lsass, smss, etc.) are protected and skipped", ja: "重要なシステム プロセス (csrss、lsass、smss など) は保護されているためスキップされます", pt: "Processos críticos do sistema (csrss, lsass, smss etc.) são protegidos e ignorados", zh: "关键系统进程（csrss、lsass、smss 等）受保护，将被跳过", es: "Los procesos críticos del sistema (csrss, lsass, smss, etc.) están protegidos y se omiten", de: "Kritische Systemprozesse (csrss, lsass, smss usw.) sind geschützt und werden übersprungen", fr: "Les processus système critiques (csrss, lsass, smss, etc.) sont protégés et ignorés", tr: "Kritik sistem işlemleri (csrss, lsass, smss vb.) korunur ve atlanır", tw: "關鍵系統處理程序（csrss、lsass、smss 等）受到保護，已予略過"));
                if pids.is_empty() {
                    return;
                }
            }
        }
        if (act == Act::EndTask && pids.len() > 1 || act == Act::EndTree) && !self.confirm(&tf!("Завершить процессов: {} (для дерева — вместе с потомками)?", "End {} processes (for a tree, together with their children)?", ja: "{} 個のプロセスを終了しますか (ツリーの場合は子プロセスも含む)?", pt: "Finalizar {} processos (no caso de árvore, junto com os filhos)?", zh: "结束 {} 个进程（若是进程树，将连同子进程一起结束）？", es: "¿Finalizar {} procesos (en un árbol, junto con sus procesos hijos)?", de: "{} Prozesse beenden (bei einer Struktur zusammen mit ihren untergeordneten Prozessen)?", fr: "Terminer {} processus (avec leurs enfants pour une arborescence) ?", tr: "{} işlem sonlandırılsın mı (ağaçsa alt işlemleriyle birlikte)?", tw: "確定要結束 {} 個處理程序（若為樹狀目錄，將連同子處理程序一併結束）？", pids.len())) {
            return;
        }
        let report = |what: &str, ok: usize| {
            self.toast(&if ok == pids.len() { tf!("{what}: готово ({ok})", "{what}: done ({ok})", ja: "{what}: 完了 ({ok})", pt: "{what}: concluído ({ok})", zh: "{what}：完成（{ok}）", es: "{what}: listo ({ok})", de: "{what}: erledigt ({ok})", fr: "{what} : terminé ({ok})", tr: "{what}: tamamlandı ({ok})", tw: "{what}：已完成（{ok}）") } else { tf!("{what}: удалось {ok} из {} — для остальных нужны права администратора{}", "{what}: {ok} of {} succeeded - the rest need administrator rights{}", ja: "{what}: {} 件中 {ok} 件が成功しました。残りは管理者権限が必要です{}", pt: "{what}: {ok} de {} concluídos - o restante exige direitos de administrador{}", zh: "{what}：{ok} 个成功，共 {} 个——其余需要管理员权限{}", es: "{what}: {ok} de {} correctos; el resto necesita permisos de administrador{}", de: "{what}: {ok} von {} erfolgreich - für den Rest sind Administratorrechte nötig{}", fr: "{what} : {ok} sur {} ont réussi ; les autres nécessitent les droits d’administrateur{}", tr: "{what}: {ok} / {} başarılı; kalanlar için yönetici izni gerekiyor{}", tw: "{what}：已完成 {ok}/{} 個——其餘需要系統管理員權限{}", pids.len(), if self.data.borrow().is_admin { "" } else { t!(" (меню «…» → «Перезапустить от имени администратора»)", " (menu '…' → 'Restart as administrator')", ja: " (メニュー「…」→「管理者として再起動」)", pt: " (menu '…' → 'Reiniciar como administrador')", zh: " （菜单「…」→「以管理员身份重启」）", es: " (menú «…» → «Reiniciar como administrador»)", de: " (Menü „…“ → „Als Administrator neu starten“)", fr: " (menu « … » → « Redémarrer en tant qu’administrateur »)", tr: " (menü '…' → 'Yönetici olarak yeniden başlat')", tw: " （選單「…」→「以系統管理員身分重新啟動」）") }) });
        };
        match act {
            Act::EndTask => {
                let d = self.data.borrow();
                let ok = pids.iter().filter(|&&p| d.sys.process(sysinfo::Pid::from_u32(p)).is_some_and(|x| x.kill())).count();
                drop(d);
                report(t!("Завершение", "Ending", ja: "終了中", pt: "Finalizando", zh: "正在结束", es: "Finalizando", de: "Beenden", fr: "Arrêt en cours", tr: "Sonlandırılıyor", tw: "正在結束"), ok);
            }
            Act::EndTree => {
                let d = self.data.borrow();
                let parents: HashMap<u32, u32> = d.procs.iter().map(|p| (p.pid, p.ppid)).collect();
                let all = descendants(&parents, &pids);
                let ok = all.iter().filter(|&&p| d.sys.process(sysinfo::Pid::from_u32(p)).is_some_and(|x| x.kill())).count();
                drop(d);
                self.toast(&tf!("Завершено {ok} из {} (с потомками)", "Ended {ok} of {} (with children)", ja: "{} 件中 {ok} 件を終了しました (子プロセス含む)", pt: "Finalizados {ok} de {} (com os filhos)", zh: "已结束 {ok} 个，共 {} 个（含子进程）", es: "Finalizados {ok} de {} (con sus hijos)", de: "{ok} von {} beendet (mit untergeordneten Prozessen)", fr: "{ok} sur {} terminés (avec les enfants)", tr: "{ok} / {} işlem sonlandırıldı (alt işlemleriyle)", tw: "已結束 {ok}/{} 個（含子處理程序）", all.len()));
            }
            Act::Prio(c) => report(t!("Приоритет", "Priority", ja: "優先度", pt: "Prioridade", zh: "优先级", es: "Prioridad", de: "Priorität", fr: "Priorité", tr: "Öncelik", tw: "優先順序"), pids.iter().filter(|&&p| sys::set_priority(p, c)).count()),
            Act::Suspend(on) => {
                let ok: Vec<u32> = pids.iter().copied().filter(|&p| sys::suspend(p, on)).collect();
                {
                    let mut d = self.data.borrow_mut();
                    for p in &ok {
                        if on { d.suspended.insert(*p) } else { d.suspended.remove(p) };
                    }
                }
                report(if on { t!("Приостановка", "Suspending", ja: "中断中", pt: "Suspendendo", zh: "正在挂起", es: "Suspendiendo", de: "Anhalten", fr: "Suspension en cours", tr: "Askıya alınıyor", tw: "正在暫停") } else { t!("Возобновление", "Resuming", ja: "再開中", pt: "Retomando", zh: "正在继续", es: "Reanudando", de: "Fortsetzen", fr: "Reprise en cours", tr: "Devam ettiriliyor", tw: "正在繼續") }, ok.len());
            }
            Act::Efficiency => {
                let on = !pids.iter().all(|p| self.data.borrow().efficiency.contains(p));
                let ok: Vec<u32> = pids.iter().copied().filter(|&p| sys::set_efficiency(p, on)).collect();
                {
                    let mut d = self.data.borrow_mut();
                    for p in &ok {
                        if on { d.efficiency.insert(*p) } else { d.efficiency.remove(p) };
                    }
                }
                report(if on { t!("Режим эффективности включён", "Efficiency mode on", ja: "効率モードをオンにしました", pt: "Modo de eficiência ligado", zh: "能效模式已开启", es: "Modo de eficiencia activado", de: "Effizienzmodus an", fr: "Mode d’efficacité activé", tr: "Verimlilik modu açık", tw: "已開啟效率模式") } else { t!("Режим эффективности выключен", "Efficiency mode off", ja: "効率モードをオフにしました", pt: "Modo de eficiência desligado", zh: "能效模式已关闭", es: "Modo de eficiencia desactivado", de: "Effizienzmodus aus", fr: "Mode d’efficacité désactivé", tr: "Verimlilik modu kapalı", tw: "已關閉效率模式") }, ok.len());
            }
            Act::Affinity(half) => report(t!("Привязка к ядрам", "Core affinity", ja: "コア アフィニティ", pt: "Afinidade de núcleos", zh: "CPU 相关性", es: "Afinidad de núcleos", de: "Kernaffinität", fr: "Affinité des cœurs", tr: "Çekirdek ataması", tw: "核心親和性"), pids.iter().filter(|&&p| sys::set_affinity(p, half)).count()),
            Act::OpenDir => {
                let d = self.data.borrow();
                let path = pids.iter().find_map(|&p| d.procs.iter().find(|x| x.pid == p).and_then(|x| x.exe.clone()));
                drop(d);
                match path {
                    Some(p) => winrust_common::reveal(&p.replace("\\..\\", "\\")),
                    None => self.toast(t!("Путь к файлу недоступен (системный или защищённый процесс)", "File path unavailable (system or protected process)", ja: "ファイルのパスを取得できません (システムまたは保護されたプロセス)", pt: "Caminho do arquivo indisponível (processo do sistema ou protegido)", zh: "无法获取文件路径（系统进程或受保护进程）", es: "Ruta del archivo no disponible (proceso del sistema o protegido)", de: "Dateipfad nicht verfügbar (System- oder geschützter Prozess)", fr: "Chemin du fichier indisponible (processus système ou protégé)", tr: "Dosya yolu yok (sistem veya korumalı işlem)", tw: "無法取得檔案路徑（系統或受保護的處理程序）")),
                }
            }
            Act::CopyCmd => {
                let d = self.data.borrow();
                let cmd = process_cmd(&d, pids[0]);
                drop(d);
                if cmd.is_empty() {
                    self.toast(t!("Командная строка недоступна для этого процесса", "Command line unavailable for this process", ja: "このプロセスのコマンド ラインを取得できません", pt: "Linha de comando indisponível para este processo", zh: "此进程无法获取命令行", es: "Línea de comandos no disponible para este proceso", de: "Befehlszeile für diesen Prozess nicht verfügbar", fr: "Ligne de commande indisponible pour ce processus", tr: "Bu işlemin komut satırı alınamıyor", tw: "無法取得此處理程序的命令列"));
                } else {
                    nwg::Clipboard::set_data_text(&self.win, &cmd);
                    self.toast(t!("Командная строка скопирована", "Command line copied", ja: "コマンド ラインをコピーしました", pt: "Linha de comando copiada", zh: "已复制命令行", es: "Línea de comandos copiada", de: "Befehlszeile kopiert", fr: "Ligne de commande copiée", tr: "Komut satırı kopyalandı", tw: "已複製命令列"));
                }
            }
            Act::RulePriority(class) => {
                let mut d = self.data.borrow_mut();
                let Some(name) = priority_rule_name(&d.procs, &pids) else { return };
                store::set_priority_rule(&mut d.rules, &name, class);
                d.reset_rule_timers();
                drop(d);
                self.save_settings();
                self.toast(t!("Всегда использовать приоритет", "Always use priority", ja: "常に使用する優先度", pt: "Sempre usar prioridade", zh: "始终使用优先级", es: "Usar siempre la prioridad", de: "Priorität immer verwenden", fr: "Toujours utiliser la priorité", tr: "Her zaman bu önceliği kullan", tw: "一律使用優先順序", ko: "항상 우선순위 사용"));
            }
            Act::RuleLower | Act::RuleNotify => {
                let name = {
                    let d = self.data.borrow();
                    d.procs.iter().find(|p| p.pid == pids[0]).map(|p| p.name.to_lowercase())
                };
                let Some(name) = name else { return };
                let act = if act == Act::RuleLower { store::RuleAct::Lower } else { store::RuleAct::Notify };
                let msg = {
                    let mut d = self.data.borrow_mut();
                    if d.rules.iter().any(|r| r.proc == name && r.act == act) {
                        t!("Такое правило уже есть (страница «Правила»)", "This rule already exists ('Rules' page)", ja: "このルールはすでに存在します (「ルール」ページ)", pt: "Esta regra já existe (página 'Regras')", zh: "该规则已存在（「规则」页面）", es: "Esta regla ya existe (página «Reglas»)", de: "Diese Regel gibt es bereits (Seite „Regeln“)", fr: "Cette règle existe déjà (page « Règles »)", tr: "Bu kural zaten var ('Kurallar' sayfası)", tw: "此規則已存在（「規則」頁面）").to_string()
                    } else {
                        d.rules.push(store::Rule { proc: name.clone(), cpu: 25.0, secs: 60, act, hits: 0, enabled: true });
                        tf!("Правило добавлено: «{name}» — ЦП > 25% дольше 60 с", "Rule added: '{name}' - CPU > 25% for over 60 s", ja: "ルールを追加しました: '{name}' - CPU が 60 秒を超えて 25% 超", pt: "Regra adicionada: '{name}' - CPU > 25% por mais de 60 s", zh: "已添加规则：「{name}」——CPU 超过 25% 持续 60 秒以上", es: "Regla añadida: «{name}»: CPU > 25% durante más de 60 s", de: "Regel hinzugefügt: „{name}“ - CPU > 25 % länger als 60 s", fr: "Règle ajoutée : « {name} » — processeur > 25 % pendant plus de 60 s", tr: "Kural eklendi: '{name}' - CPU 60 saniyeden uzun süre %25'i aştı", tw: "已新增規則：「{name}」——CPU > 25% 持續超過 60 秒")
                    }
                };
                self.save_settings();
                self.toast(&msg);
            }
            _ => {}
        }
    }

    fn act_service(&self, row: &Row, act: Act) {
        let start = match act {
            Act::SvcStart => true,
            Act::SvcStop => false,
            _ => return,
        };
        let n = row.aux.clone();
        self.toast(&match sys::service_ctl(&n, start) {
            Ok(()) => tf!("Служба {n}: команда отправлена", "Service {n}: command sent", ja: "サービス {n}: コマンドを送信しました", pt: "Serviço {n}: comando enviado", zh: "服务 {n}：命令已发送", es: "Servicio {n}: orden enviada", de: "Dienst {n}: Befehl gesendet", fr: "Service {n} : commande envoyée", tr: "Hizmet {n}: komut gönderildi", tw: "服務 {n}：已傳送命令"),
            Err(5) => tf!("Служба {n}: отказано в доступе — запустите от администратора", "Service {n}: access denied - run as administrator", ja: "サービス {n}: アクセスが拒否されました。管理者として実行してください", pt: "Serviço {n}: acesso negado - execute como administrador", zh: "服务 {n}：拒绝访问——请以管理员身份运行", es: "Servicio {n}: acceso denegado; ejecuta como administrador", de: "Dienst {n}: Zugriff verweigert - als Administrator ausführen", fr: "Service {n} : accès refusé — exécutez en tant qu’administrateur", tr: "Hizmet {n}: erişim reddedildi; yönetici olarak aç", tw: "服務 {n}：存取被拒——請以系統管理員身分執行"),
            Err(e) => tf!("Служба {n}: ошибка Win32 {e}", "Service {n}: Win32 error {e}", ja: "サービス {n}: Win32 エラー {e}", pt: "Serviço {n}: erro Win32 {e}", zh: "服务 {n}：Win32 错误 {e}", es: "Servicio {n}: error de Win32 {e}", de: "Dienst {n}: Win32-Fehler {e}", fr: "Service {n} : erreur Win32 {e}", tr: "Hizmet {n}: Win32 hatası {e}", tw: "服務 {n}：Win32 錯誤 {e}"),
        });
    }

    fn act_startup(&self, row: &Row, act: Act) {
        let on = match act {
            Act::StartEnable => true,
            Act::StartDisable => false,
            Act::OpenDir => {
                if let Some(p) = &row.icon_path { winrust_common::reveal(p); }
                return;
            }
            _ => return,
        };
        let msg = {
            let d = self.data.borrow();
            match d.startup.iter().find(|s| s.key() == row.key) {
                Some(it) => match startup::set_enabled(it, on) {
                    Ok(()) => format!("«{}»: {}", it.name, if on { t!("включено", "enabled", ja: "有効", pt: "ativado", zh: "已启用", es: "habilitado", de: "aktiviert", fr: "activé", tr: "etkin", tw: "已啟用") } else { t!("отключено — не будет запускаться при входе в Windows", "disabled - will not start with Windows", ja: "無効 - Windows と同時に起動しません", pt: "desativado - não vai iniciar com o Windows", zh: "已禁用——不会随 Windows 启动", es: "deshabilitado: no se iniciará con Windows", de: "deaktiviert - startet nicht mit Windows", fr: "désactivé — ne démarrera pas avec Windows", tr: "devre dışı; Windows ile başlamayacak", tw: "已停用——不會隨 Windows 啟動") }),
                    Err(5) => tf!("«{}»: нужны права администратора", "'{}': administrator rights needed", ja: "'{}': 管理者権限が必要です", pt: "'{}': direitos de administrador necessários", zh: "「{}」：需要管理员权限", es: "«{}»: se necesitan permisos de administrador", de: "„{}“: Administratorrechte erforderlich", fr: "« {} » : droits d’administrateur requis", tr: "'{}': yönetici izni gerekiyor", tw: "「{}」：需要系統管理員權限", it.name),
                    Err(e) => tf!("«{}»: ошибка Win32 {e}", "'{}': Win32 error {e}", ja: "'{}': Win32 エラー {e}", pt: "'{}': erro Win32 {e}", zh: "「{}」：Win32 错误 {e}", es: "«{}»: error de Win32 {e}", de: "„{}“: Win32-Fehler {e}", fr: "« {} » : erreur Win32 {e}", tr: "'{}': Win32 hatası {e}", tw: "「{}」：Win32 錯誤 {e}", it.name),
                },
                None => return,
            }
        };
        self.data.borrow_mut().load_startup();
        self.rebuild();
        self.toast(&msg);
    }

    fn act_boost(&self, row: &Row, act: Act) {
        let on = match act {
            Act::BoostOn => true,
            Act::BoostOff => false,
            _ => return,
        };
        let Some(id) = crate::boost::Id::from_key(&row.key) else { return };
        if on && id == crate::boost::Id::Defender && !self.confirm(t!("Defender перестанет проверять кэши сборки и библиотеки игр (cargo, npm, pip, Steam, Epic…). Вредоносный файл в этих папках не будет найден при открытии. Включить?", "Defender will stop scanning build caches and game libraries (cargo, npm, pip, Steam, Epic…). A malicious file in those folders will not be caught when opened. Enable?", ja: "Defender はビルド キャッシュとゲーム ライブラリ (cargo、npm、pip、Steam、Epic…) のスキャンを停止します。これらのフォルダー内の悪意のあるファイルは、開いても検出されません。有効にしますか?", pt: "O Defender vai deixar de verificar caches de compilação e bibliotecas de jogos (cargo, npm, pip, Steam, Epic…). Um arquivo malicioso nessas pastas não será detectado ao ser aberto. Ativar?", zh: "Defender 将不再扫描编译缓存和游戏库（cargo、npm、pip、Steam、Epic…）。这些文件夹中的恶意文件在被打开时不会被拦截。要启用吗？", es: "Defender dejará de analizar las cachés de compilación y las bibliotecas de juegos (cargo, npm, pip, Steam, Epic…). Un archivo malicioso en esas carpetas no se detectará al abrirlo. ¿Activar?", de: "Defender prüft die Caches von Builds und Spielebibliotheken (cargo, npm, pip, Steam, Epic …) nicht mehr. Eine schädliche Datei in diesen Ordnern wird beim Öffnen nicht erkannt. Aktivieren?", fr: "Defender cessera d’analyser les caches de compilation et les bibliothèques de jeux (cargo, npm, pip, Steam, Epic…). Les fichiers malveillants présents dans ces dossiers ne seront pas détectés à leur ouverture. Activer ?", tr: "Defender derleme önbelleklerini ve oyun kitaplıklarını (cargo, npm, pip, Steam, Epic…) taramayı bırakacak. Bu klasörlerdeki kötü amaçlı dosyalar açıldığında yakalanmayabilir. Etkinleştirilsin mi?", tw: "Defender 將停止掃描建置快取與遊戲庫（cargo、npm、pip、Steam、Epic…）。開啟這些資料夾中的惡意檔案時將不會被攔截。確定要啟用嗎？")) {
            return;
        }
        if on && id == crate::boost::Id::Vbs && !self.confirm(t!("Безопасность на основе виртуализации и целостность памяти выключатся после перезагрузки: вредоносному драйверу будет проще попасть в ядро. Включить?", "Virtualization-based security and memory integrity turn off after a reboot: a malicious driver gets into the kernel more easily. Turn on?", ja: "再起動後に仮想化ベースのセキュリティとメモリ整合性がオフになり、悪意のあるドライバーがカーネルに入り込みやすくなります。有効にしますか?", pt: "A segurança baseada em virtualização e a integridade de memória serão desligadas após reiniciar: um driver malicioso entra no kernel com mais facilidade. Ativar?", zh: "重启后将关闭基于虚拟化的安全性和内存完整性：恶意驱动更容易进入内核。要开启吗？", es: "La seguridad basada en virtualización y la integridad de memoria se desactivan tras reiniciar: un controlador malicioso entra en el kernel con más facilidad. ¿Activar?", de: "Die virtualisierungsbasierte Sicherheit und die Speicherintegrität werden nach einem Neustart ausgeschaltet: Ein schädlicher Treiber gelangt leichter in den Kernel. Einschalten?", fr: "La sécurité basée sur la virtualisation et l’intégrité de la mémoire seront désactivées après un redémarrage : un pilote malveillant pourra plus facilement accéder au noyau. Activer ?", tr: "Sanallaştırma tabanlı güvenlik ve bellek bütünlüğü yeniden başlatınca kapanır; kötü amaçlı sürücülerin çekirdeğe erişmesi kolaylaşır. Etkinleştirilsin mi?", tw: "重新啟動後將關閉虛擬化型安全性與記憶體完整性：惡意驅動程式將更容易進入核心。確定要開啟嗎？")) {
            return;
        }
        // донор токена для программ, которые профиль запустит обратно: sihost.exe работает в каждом сеансе без повышения
        let donors: Vec<u32> = self.data.borrow().procs.iter().filter(|p| p.name.eq_ignore_ascii_case("sihost.exe")).map(|p| p.pid).collect();
        match crate::boost::start(id, on, donors) {
            Ok(()) => self.toast(&tf!("{}: выполняется…", "{}: running…", ja: "{}: 実行中…", pt: "{}: executando…", zh: "{}：正在运行…", es: "{}: en curso…", de: "{}: wird ausgeführt …", fr: "{} : en cours d’exécution…", tr: "{}: çalışıyor…", tw: "{}：正在執行…", id.title())),
            Err(e) => self.toast(&format!("{}: {e}", id.title())),
        }
        self.rebuild();
    }

    fn confirm(&self, text: &str) -> bool {
        let p = nwg::MessageParams { title: t!("Подтверждение", "Confirmation", ja: "確認", pt: "Confirmação", zh: "确认", es: "Confirmación", de: "Bestätigung", tr: "Onay", tw: "確認"), content: text, buttons: nwg::MessageButtons::YesNo, icons: nwg::MessageIcons::Warning };
        nwg::modal_message(&self.win, &p) == nwg::MessageChoice::Yes
    }

    fn export(&self) {
        let ui = self.ui.borrow();
        if !ui.has_table() {
            drop(ui);
            return self.toast(t!("На этой странице нечего экспортировать", "Nothing to export on this page", ja: "このページにはエクスポートするものがありません", pt: "Nada para exportar nesta página", zh: "此页面没有可导出的内容", es: "No hay nada que exportar en esta página", de: "Auf dieser Seite gibt es nichts zu exportieren", fr: "Rien à exporter sur cette page", tr: "Bu sayfada dışa aktarılacak bir şey yok", tw: "此頁面沒有可匯出的內容"));
        }
        let esc = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
        let mut out = String::from("\u{feff}");
        out += &columns(ui.page).iter().map(|c| esc(c.title)).collect::<Vec<_>>().join(";");
        for r in ui.rows.iter().filter(|r| !r.header) {
            out += "\r\n";
            out += &r.cells.iter().map(|c| esc(c)).collect::<Vec<_>>().join(";");
        }
        let (y, mo, d, h, mi, s) = sys::local_time();
        let dir = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from).unwrap_or_default().join("Desktop");
        let path = dir.join(format!("rtaskmgr-{}-{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}.csv", page_title(ui.page)));
        drop(ui);
        match std::fs::write(&path, out) {
            Ok(()) => self.toast(&tf!("Сохранено: {}", "Saved: {}", ja: "保存しました: {}", pt: "Salvo: {}", zh: "已保存：{}", es: "Guardado: {}", de: "Gespeichert: {}", fr: "Enregistré : {}", tr: "Kaydedildi: {}", tw: "已儲存：{}", path.display())),
            Err(e) => self.toast(&tf!("Не удалось сохранить CSV: {e}", "Could not save CSV: {e}", ja: "CSV を保存できませんでした: {e}", pt: "Não foi possível salvar o CSV: {e}", zh: "无法保存 CSV：{e}", es: "No se pudo guardar el CSV: {e}", de: "CSV konnte nicht gespeichert werden: {e}", fr: "Impossible d’enregistrer le CSV : {e}", tr: "CSV kaydedilemedi: {e}", tw: "無法儲存 CSV：{e}")),
        }
    }

    // ================= окно, тема, настройки =================
    pub fn refresh_system_theme(&self) {
        // Setting changes can arrive synchronously during another UI operation.
        let (Ok(data), Ok(ui)) = (self.data.try_borrow(), self.ui.try_borrow_mut()) else { return };
        let changed = follows_changed_theme(data.cfg.theme, ui.th.dark, sys::system_dark);
        drop(ui);
        drop(data);
        if changed {
            self.apply_theme();
        }
    }

    pub fn apply_theme(&self) {
        let dark = {
            let d = self.data.borrow();
            match d.cfg.theme {
                0 => false,
                1 => true,
                _ => sys::system_dark(),
            }
        };
        let th = theme(dark);
        self.ui.borrow_mut().th = th;
        if let Some(h) = self.win.handle.hwnd() {
            sys::set_titlebar(h, th);
        }
        unsafe {
            let old = self.edit_brush.replace(winapi::um::wingdi::CreateSolidBrush(th.panel.c()) as isize);
            if old != 0 {
                winapi::um::wingdi::DeleteObject(old as _);
            }
        }
        set_menu_theme(dark);
        self.invalidate();
        for h in [self.search.handle.hwnd(), self.run_input.handle.hwnd()].into_iter().flatten() {
            unsafe { InvalidateRect(h, null(), 1) };
        }
    }

    pub fn save_settings(&self) {
        let ui = self.ui.borrow();
        let mut d = self.data.borrow_mut();
        d.cfg.view = NAV.iter().position(|n| n.0 == ui.page).unwrap_or(0);
        let (sc, sd) = ui.sort_of(Page::Processes);
        d.cfg.sort = sc;
        d.cfg.desc = sd;
        d.cfg.rules = d.rules.clone();
        let (p, s) = (self.win.position(), self.win.size());
        if p.0 > -10000 && s.0 > 100 {
            d.cfg.pos = p;
            d.cfg.size = s;
        }
        store::save(&d.cfg);
    }

    pub fn show_window(&self) {
        self.refresh_system_theme();
        self.win.set_visible(true);
        if let Some(h) = self.win.handle.hwnd() {
            unsafe {
                ShowWindow(h, SW_RESTORE);
                winrust_common::fg::force(h as _);
            }
        }
        // up to 5 s old from the tray: fresh numbers right away
        self.last_tick.set(Instant::now());
        self.tick();
    }

    /// The first close: keep running in the tray, or quit? `None` = cancelled, the window stays.
    pub fn ask_tray(&self) -> Option<bool> {
        let text = t!(
            "Оставить диспетчер задач работать в трее при закрытии окна?\n\nВ трее он продолжает собирать историю и применять правила. Изменить это можно в настройках или в меню значка в трее.",
            "Keep Task Manager running in the tray when you close the window?\n\nIn the tray it keeps collecting history and applying rules. You can change this later in Settings or in the tray icon's menu.",
            ja: "ウィンドウを閉じたときにタスク マネージャーをトレイで動作させたままにしますか?\n\nトレイでは履歴の収集とルールの適用を続けます。この設定は後で [設定] またはトレイ アイコンのメニューで変更できます。",
            pt: "Manter o Gerenciador de Tarefas em execução na bandeja ao fechar a janela?\n\nNa bandeja ele continua coletando o histórico e aplicando as regras. Você pode mudar isso depois em Configurações ou no menu do ícone da bandeja.",
            zh: "关闭窗口时让任务管理器继续在托盘中运行吗？\n\n在托盘中它会继续收集历史记录并执行规则。以后可以在设置或托盘图标的菜单中更改。", es: "¿Mantener el Administrador de tareas en la bandeja al cerrar la ventana?\n\nEn la bandeja sigue guardando el historial y aplicando las reglas. Puedes cambiarlo después en Configuración o en el menú del icono de la bandeja.", de: "Task-Manager im Infobereich weiterlaufen lassen, wenn Sie das Fenster schließen?\n\nIm Infobereich sammelt er weiter den Verlauf und wendet Regeln an. Sie können das später in den Einstellungen oder im Menü des Symbols im Infobereich ändern.", fr: "Garder le Gestionnaire des tâches actif dans la zone de notification après la fermeture de la fenêtre ?\n\nDans la zone de notification, il continue à collecter l’historique et à appliquer les règles. Vous pourrez modifier ce choix plus tard dans Paramètres ou dans le menu de l’icône de notification.", tr: "Pencereyi kapattığında Görev Yöneticisi tepside çalışmaya devam etsin mi?\n\nTepside geçmiş toplamayı ve kuralları uygulamayı sürdürür. Bunu sonra Ayarlar'dan veya tepsi simgesinin menüsünden değiştirebilirsin.", tw: "關閉視窗時，讓工作管理員繼續在系統匣中執行嗎？\n\n在系統匣中它會持續收集歷程記錄並套用規則。您之後可於「設定」或系統匣圖示的右鍵選單中變更此選項。"
        );
        let title = t!("Диспетчер задач", "Task Manager", ja: "タスク マネージャー", pt: "Gerenciador de Tarefas", zh: "任务管理器", es: "Administrador de tareas", de: "Task-Manager", fr: "Gestionnaire des tâches", tr: "Görev Yöneticisi", tw: "工作管理員");
        let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let h = self.win.handle.hwnd().unwrap_or(std::ptr::null_mut());
        let to_tray = match unsafe { MessageBoxW(h, w(text).as_ptr(), w(title).as_ptr(), MB_YESNOCANCEL | MB_ICONQUESTION) } {
            IDYES => true,
            IDNO => false,
            _ => return None,
        };
        {
            let mut d = self.data.borrow_mut();
            d.cfg.to_tray = to_tray;
            d.cfg.tray_asked = true;
        }
        Some(to_tray)
    }

    pub fn quit(&self) {
        self.save_settings();
        if let Some(s) = self.data.borrow_mut().etw.take() {
            crate::net::stop(s);
        }
        self.tray.set_visibility(false);
        nwg::stop_thread_dispatch();
    }
}

/// pid + все его потомки (по таблице pid -> родитель).
pub fn descendants(parent_of: &HashMap<u32, u32>, roots: &[u32]) -> Vec<u32> {
    let mut out: Vec<u32> = roots.to_vec();
    let mut i = 0;
    while i < out.len() {
        let cur = out[i];
        for (&pid, &par) in parent_of {
            if par == cur && !out.contains(&pid) {
                out.push(pid);
            }
        }
        i += 1;
    }
    out
}

fn build_menu(items: &[MI], acts: &mut Vec<Act>) -> HMENU {
    unsafe {
        let m = CreatePopupMenu();
        for it in items {
            match it {
                MI::Item(t, a) => {
                    acts.push(*a);
                    AppendMenuW(m, MF_STRING, acts.len(), wide(t).as_ptr());
                }
                MI::Check(t, a, on) => {
                    acts.push(*a);
                    AppendMenuW(m, MF_STRING | if *on { MF_CHECKED } else { 0 }, acts.len(), wide(t).as_ptr());
                }
                MI::Sep => {
                    AppendMenuW(m, MF_SEPARATOR, 0, null());
                }
                MI::Sub(t, sub) => {
                    let h = build_menu(sub, acts);
                    AppendMenuW(m, MF_POPUP, h as usize, wide(t).as_ptr());
                }
            }
        }
        m
    }
}

/// Тёмные/светлые системные меню (недокументированные функции uxtheme: 135 — SetPreferredAppMode, 136 — FlushMenuThemes).
pub fn set_menu_theme(dark: bool) {
    use winapi::um::libloaderapi::{GetProcAddress, LoadLibraryW};
    unsafe {
        let lib = LoadLibraryW(wide("uxtheme.dll").as_ptr());
        if lib.is_null() {
            return;
        }
        let set = GetProcAddress(lib, 135 as *const i8);
        let flush = GetProcAddress(lib, 136 as *const i8);
        if !set.is_null() {
            let f: extern "system" fn(i32) -> i32 = std::mem::transmute(set);
            f(if dark { 2 } else { 3 }); // ForceDark / ForceLight
        }
        if !flush.is_null() {
            let f: extern "system" fn() = std::mem::transmute(flush);
            f();
        }
    }
}

fn follows_changed_theme(mode: u8, dark: bool, system_dark: impl FnOnce() -> bool) -> bool {
    mode == 2 && dark != system_dark()
}

// A process tree or user group can contain different executables. Such a
// selection must not silently create a rule for just its first process.
fn priority_rule_name(procs: &[Proc], pids: &[u32]) -> Option<String> {
    let names: HashSet<String> = pids.iter().map(|pid|
        procs.iter().find(|p| p.pid == *pid).map(|p| p.name.to_lowercase())
    ).collect::<Option<_>>()?;
    if names.len() != 1 { return None; }
    let name = names.into_iter().next()?;
    (!CRITICAL.contains(&name.as_str())).then_some(name)
}

fn priority_rule_menu() -> MI {
    MI::Sub(t!("Всегда использовать приоритет", "Always use priority", ja: "常に使用する優先度", pt: "Sempre usar prioridade", zh: "始终使用优先级", es: "Usar siempre la prioridad", de: "Priorität immer verwenden", fr: "Toujours utiliser la priorité", tr: "Her zaman bu önceliği kullan", tw: "一律使用優先順序", ko: "항상 우선순위 사용"), sys::PRIORITIES.iter().map(|p| MI::Item(p.0, Act::RulePriority(p.1))).collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn theme_changes_only_in_system_mode() {
        for dark in [true, false] {
            assert!(super::follows_changed_theme(2, dark, || !dark));
            assert!(!super::follows_changed_theme(2, dark, || dark));
            for manual in [0, 1] {
                assert!(!super::follows_changed_theme(manual, dark, || unreachable!()));
            }
        }
    }

    use super::*;

    #[test]
    fn priority_rule_selection_requires_one_noncritical_executable() {
        let proc = |pid, name: &str| Proc {
            pid, ppid: 0, name: name.into(), exe: None, cpu: 0.0, avg: 0.0,
            mem: 0, commit: 0, disk: 0.0, net: 0.0, gpu: 0.0,
            reasons: vec![], title: None, user: String::new(),
        };
        let procs = vec![proc(1, "App.EXE"), proc(2, "app.exe"), proc(3, "other.exe"), proc(4, "LSASS.EXE")];
        assert_eq!(priority_rule_name(&procs, &[1, 2]).as_deref(), Some("app.exe"));
        assert_eq!(priority_rule_name(&procs, &[1, 3]), None);
        assert_eq!(priority_rule_name(&procs, &[1, 99]), None);
        assert_eq!(priority_rule_name(&procs, &[4]), None);
        assert_eq!(priority_rule_name(&procs, &[]), None);
    }

    #[test]
    fn descendants_collects_all_once() {
        let parents = HashMap::from([(2, 1), (3, 2), (4, 1), (9, 8)]);
        let mut got = descendants(&parents, &[1]);
        got.sort();
        assert_eq!(got, vec![1, 2, 3, 4]);
        assert_eq!(descendants(&parents, &[9]), vec![9]);
    }
}
