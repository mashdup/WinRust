//! rust-settings: the current values shown as text.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

pub(super) fn lang_text() -> String {
    lang!().name().to_string()
}

pub(super) fn is_on(val: Option<u32>, on_when: u32, default: u32) -> bool {
    val.unwrap_or(default) == on_when
}

pub(super) fn row_at(y: i32, top: i32, h: i32, n: usize) -> Option<usize> {
    if y < top {
        return None;
    }
    let i = ((y - top) / h) as usize;
    (i < n).then_some(i)
}

pub(super) fn os_name(product: &str, build: u32) -> String {
    // the registry still says "Windows 10" on Windows 11
    if build >= 22000 { product.replace("Windows 10", "Windows 11") } else { product.to_string() }
}

pub(super) fn gb(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / (1u64 << 30) as f64)
}

/// The page a name or an ms-settings: address points at; the first page when nothing matches.
pub(super) fn page_for(arg: &str) -> usize {
    let a = arg.to_ascii_lowercase();
    PAGE_KEYS.iter().position(|ks| ks.iter().any(|k| a.contains(k))).unwrap_or(0)
}

pub(super) fn res_text() -> String {
    display::current().map_or("?".into(), |m| format!("{} x {}", m.w, m.h))
}

pub(super) fn hz_text() -> String {
    display::current().map_or("?".into(), |m| format!("{} Hz", m.hz))
}

pub(super) fn monitor_text() -> String {
    match display::monitor_info() {
        Some((n, total, name, _)) if total > 1 => format!("{n}/{total} · {name}"),
        Some((_, _, name, _)) => name,
        None => "?".into(),
    }
}

pub(super) fn topo_text() -> String {
    if display::connected() < 2 {
        return t!("Один экран", "Single display", ja: "単一ディスプレイ", pt: "Tela única", zh: "单显示器", es: "Una sola pantalla", de: "Einzelner Bildschirm", fr: "Écran unique", tr: "Tek ekran", tw: "單一顯示器").into();
    }
    display::topology().map_or("?".into(), |t| topo_name(t).into())
}

pub(super) fn topo_name(t: display::Topo) -> &'static str {
    use display::Topo::*;
    match t {
        Extend => t!("Расширить", "Extend", ja: "拡張", pt: "Estender", zh: "扩展", es: "Extender", de: "Erweitern", fr: "Étendre", tr: "Genişlet", tw: "延伸"),
        Duplicate => t!("Повторять", "Duplicate", ja: "複製", pt: "Duplicar", zh: "复制", es: "Duplicar", de: "Duplizieren", fr: "Dupliquer", tr: "Çoğalt", tw: "同步顯示"),
        PcOnly => t!("Только этот ПК", "PC screen only", ja: "PC 画面のみ", pt: "Somente a tela do PC", zh: "仅电脑屏幕", es: "Solo la pantalla del PC", de: "Nur PC-Bildschirm", fr: "Écran du PC uniquement", tr: "Yalnızca bilgisayar ekranı", tw: "僅限電腦螢幕"),
        SecondOnly => t!("Только второй экран", "Second screen only", ja: "2 番目の画面のみ", pt: "Somente a segunda tela", zh: "仅第二屏幕", es: "Solo la segunda pantalla", de: "Nur zweiter Bildschirm", fr: "Second écran uniquement", tr: "Yalnızca ikinci ekran", tw: "僅限第二個螢幕"),
    }
}

pub(super) fn primary_text() -> String {
    match display::monitor_info() {
        Some((_, _, _, true)) => t!("Этот дисплей основной", "This is the main display", ja: "これがメイン ディスプレイです", pt: "Esta é a tela principal", zh: "这是主显示器", es: "Esta es la pantalla principal", de: "Das ist der Hauptbildschirm", fr: "Ceci est l’écran principal", tr: "Bu ana ekran", tw: "這是主顯示器").into(),
        Some(_) => t!("Сделать основным", "Make main", ja: "メインにする", pt: "Tornar principal", zh: "设为主显示器", es: "Convertir en principal", de: "Zum Hauptbildschirm machen", fr: "Définir comme écran principal", tr: "Ana ekran yap", tw: "設為主顯示器").into(),
        None => "?".into(),
    }
}

pub(super) fn scale_text() -> String {
    display::scale().map_or("?".into(), |p| format!("{p}%"))
}

/// The HDR switch: None (drawn disabled) when the display cannot do HDR.
pub(super) fn hdr_on() -> Option<bool> {
    display::hdr()
}

thread_local! {
    // (read at, selected display, the switch): the row is painted on every hover frame, the display list need not be read each time
    static BAR_HERE: std::cell::Cell<Option<(std::time::Instant, usize, Option<bool>)>> = const { std::cell::Cell::new(None) };
}

/// The taskbar switch of the selected display: None (drawn disabled) on the main display, which always keeps its bar.
pub(super) fn bar_here_on() -> Option<bool> {
    let sel = display::selected_index();
    if let Some(c) = BAR_HERE.get().filter(|c| c.1 == sel && c.0.elapsed().as_millis() < 500) {
        return c.2;
    }
    let on = display::selected_key().map(|k| !winrust_common::bar_displays::listed(&winrust_common::bar_displays::list(), &k));
    BAR_HERE.set(Some((std::time::Instant::now(), sel, on)));
    on
}

/// The switch was flipped: read it again at the next paint.
pub(super) fn bar_here_changed() {
    BAR_HERE.set(None);
}

pub(super) fn orient_text() -> String {
    display::orientation().and_then(|o| orient_names().get(o as usize).copied()).unwrap_or("?").into()
}

pub(super) fn orient_names() -> [&'static str; 4] {
    [t!("Альбомная", "Landscape", ja: "横", pt: "Paisagem", zh: "横向", es: "Horizontal", de: "Querformat", fr: "Paysage", tr: "Yatay", tw: "橫向"), t!("Книжная", "Portrait", ja: "縦", pt: "Retrato", zh: "纵向", es: "Vertical", de: "Hochformat", tr: "Dikey", tw: "直向"), t!("Альбомная (перевёрнутая)", "Landscape (flipped)", ja: "横 (反転)", pt: "Paisagem (invertida)", zh: "横向（翻转）", es: "Horizontal (volteada)", de: "Querformat (umgedreht)", fr: "Paysage (retourné)", tr: "Yatay (ters)", tw: "橫向（翻轉）"), t!("Книжная (перевёрнутая)", "Portrait (flipped)", ja: "縦 (反転)", pt: "Retrato (invertido)", zh: "纵向（翻转）", es: "Vertical (volteada)", de: "Hochformat (umgedreht)", fr: "Portrait (retourné)", tr: "Dikey (ters)", tw: "直向（翻轉）")]
}

/// Rows whose value is picked from a list (the others act on a click). Screen modes need a second screen.
pub(super) fn listed(op: Op) -> bool {
    matches!(op, Op::Res | Op::Hz | Op::Orient | Op::Scale | Op::Monitor | Op::Plan | Op::Screen | Op::Sleep | Op::OutDev | Op::InDev | Op::Night | Op::UiLang)
        || (matches!(op, Op::Topology) && display::connected() > 1)
}

/// The values a list offers and the index of the current one. None when there is nothing to choose.
pub(super) fn choices(op: Op) -> Option<(Vec<String>, Option<usize>)> {
    let list = match op {
        Op::UiLang => (LANGS.iter().map(|l| l.name().to_string()).collect(), LANGS.iter().position(|l| *l == lang!())),
        Op::Res => {
            let (modes, c) = (display::modes(), display::current()?);
            let r = display::resolutions(&modes);
            (r.iter().map(|(w, h)| format!("{w} x {h}")).collect(), r.iter().position(|&x| x == (c.w, c.h)))
        }
        Op::Hz => {
            let (modes, c) = (display::modes(), display::current()?);
            let r = display::rates_at(&modes, c);
            (r.iter().map(|h| format!("{h} Hz")).collect(), r.iter().position(|&h| h == c.hz))
        }
        Op::Orient => (orient_names().iter().map(|s| s.to_string()).collect(), display::orientation().map(|o| o as usize)),
        Op::Scale => {
            let (v, i) = display::scales()?;
            (v.iter().map(|p| format!("{p}%")).collect(), Some(i))
        }
        Op::Monitor => (display::monitor_names(), Some(display::selected_index())),
        Op::Topology if display::connected() > 1 => {
            let cur = display::topology();
            (display::Topo::ALL.iter().map(|&t| topo_name(t).to_string()).collect(), display::Topo::ALL.iter().position(|&t| Some(t) == cur))
        }
        Op::OutDev | Op::InDev => {
            let d = audio::devices(matches!(op, Op::InDev));
            (d.iter().map(|d| d.name.clone()).collect(), d.iter().position(|d| d.default))
        }
        Op::Night => (night_labels(), ext::NIGHT_STEPS.iter().position(|&k| k == ext::night_kelvin())),
        Op::Plan => power::plans(),
        Op::Screen => power::timeouts(power::Timeout::Screen),
        Op::Sleep => power::timeouts(power::Timeout::Sleep),
        _ => return None,
    };
    (!list.0.is_empty()).then_some(list)
}

/// Applies entry `i` of `choices(op)`. Display modes are temporary until confirmed (the 15 s countdown in the bottom bar).
pub(super) unsafe fn choose(hwnd: HWND, op: Op, i: usize) {
    let confirm = || unsafe {
        APP.with_borrow_mut(|a| a.pending = CONFIRM_SECS);
        SetTimer(hwnd, 1, 1000, None);
    };
    let (modes, cur) = (display::modes(), display::current());
    match (op, cur) {
        (Op::Res, Some(c)) => {
            if let Some(&(w, h)) = display::resolutions(&modes).get(i) {
                let m = display::with_res(&modes, c, w, h);
                if m != c && display::apply(m, false) {
                    confirm();
                }
            }
        }
        (Op::Hz, Some(c)) => {
            if let Some(&hz) = display::rates_at(&modes, c).get(i) {
                if hz != c.hz && display::apply(display::Mode { hz, ..c }, false) {
                    confirm();
                }
            }
        }
        (Op::Orient, _) if display::orientation() != Some(i as u32) && display::set_orientation(i as u32, false) => confirm(),
        (Op::Scale, _) => drop(display::set_scale_index(i)),
        (Op::Monitor, _) => display::select_monitor(i),
        (Op::UiLang, _) => {
            if let Some(&l) = LANGS.get(i) {
                if l != lang!() {
                    let written = winrust_common::set_lang(l);
                    // the titles and rows of this window are read again right away; the other programs follow the broadcast
                    APP.with_borrow_mut(|a| a.pages = pages());
                    unsafe { refresh_page(hwnd) };
                    note(if written {
                        t!(
                            "Язык изменён во всех программах WinRust.",
                            "Language changed in every WinRust program.",
                            ja: "すべての WinRust プログラムの言語を変更しました。",
                            pt: "Idioma alterado em todos os programas da WinRust.",
                            zh: "所有 WinRust 程序的语言都已切换。", es: "Idioma cambiado en todos los programas de WinRust.", de: "Die Sprache wurde in allen WinRust-Programmen geändert.", fr: "La langue a été changée dans tous les programmes WinRust.", tr: "Dil bütün WinRust programlarında değiştirildi.", tw: "所有 WinRust 程式的語言均已切換。", ko: "모든 WinRust 프로그램의 언어가 변경되었습니다."
                        )
                    } else {
                        t!(
                            "Язык переключён только в этом окне: %ProgramData%\\WinRust\\lang.txt защищён от записи. Запустите установщик от имени администратора, чтобы он применился везде.",
                            "Only this window switched: %ProgramData%\\WinRust\\lang.txt could not be written. Run the installer as administrator to apply the language everywhere.",
                            ja: "このウィンドウだけが切り替わりました: %ProgramData%\\WinRust\\lang.txt に書き込めません。すべてに反映するにはインストーラーを管理者として実行してください。",
                            pt: "Somente esta janela mudou: não foi possível gravar %ProgramData%\\WinRust\\lang.txt. Execute o instalador como administrador para aplicar o idioma em todos.",
                            zh: "只有这个窗口切换了：无法写入 %ProgramData%\\WinRust\\lang.txt。请以管理员身份运行安装程序，才能让所有程序都生效。", es: "Solo cambió esta ventana: no se pudo escribir %ProgramData%\\WinRust\\lang.txt. Ejecuta el instalador como administrador para aplicar el idioma en todas.", de: "Nur dieses Fenster wurde umgestellt: %ProgramData%\\WinRust\\lang.txt konnte nicht geschrieben werden. Führen Sie das Setup als Administrator aus, um die Sprache überall zu übernehmen.", fr: "La langue n’a changé que dans cette fenêtre : impossible d’écrire %ProgramData%\\WinRust\\lang.txt. Relancez l’installeur en tant qu’administrateur pour appliquer la langue partout.", tr: "Yalnızca bu pencerenin dili değişti: %ProgramData%\\WinRust\\lang.txt yazılamadı. Her yerde uygulamak için kurucuyu yönetici olarak aç.", tw: "僅切換此視窗：無法寫入 %ProgramData%\\WinRust\\lang.txt。請以系統管理員身分執行安裝程式，以套用至所有程式。", ko: "이 창에만 언어가 적용되었습니다. %ProgramData%\\WinRust\\lang.txt에 쓸 수 없습니다. 모든 프로그램에 적용하려면 설치 프로그램을 관리자 권한으로 실행하세요."
                        )
                    }.to_string());
                }
            }
        }
        (Op::Topology, _) => {
            if display::Topo::ALL.get(i).is_some_and(|&t| display::set_topology_to(t)) {
                confirm();
            }
        }
        (Op::OutDev | Op::InDev, _) => {
            if let Some(d) = audio::devices(matches!(op, Op::InDev)).get(i) {
                audio::set_default(&d.id);
            }
        }
        (Op::Night, _) => ext::set_night(ext::NIGHT_STEPS.get(i).copied().unwrap_or(0)),
        (Op::Plan, _) => power::set_plan(i),
        (Op::Screen, _) => power::set_timeout(power::Timeout::Screen, i),
        (Op::Sleep, _) => power::set_timeout(power::Timeout::Sleep, i),
        _ => {}
    }
}

pub(super) unsafe fn open_pick(hwnd: HWND, op: Op, row: usize) {
    let Some((items, cur)) = choices(op) else { return };
    let top = cur.unwrap_or(0).saturating_sub(PICK_MAX / 2).min(items.len().saturating_sub(PICK_MAX));
    APP.with_borrow_mut(|a| a.pick = Some(Pick { op, row, items, cur, hover: cur, top, t0: std::time::Instant::now() }));
    unsafe { SetTimer(hwnd, 4, 15, None) }; // animation frames
}

/// Where the open list sits (device px), how many items show, and whether it opens downward from its row.
pub(super) fn pick_geom(a: &App, cw: i32, ch: i32) -> Option<(RECT, usize, bool)> {
    let pk = a.pick.as_ref()?;
    let p = |v: i32| (v as f64 * (a.dpi as f64 / 96.0)) as i32;
    let (cl, cr) = col(cw, a.dpi);
    let scroll = a.scroll.min(max_scroll(a.pages.get(a.page).map_or(0, |pg| pg.rows.len()), ch * 96 / a.dpi.max(1)));
    let row_top = p(ROWS_TOP + ROW_H * pk.row as i32 - scroll);
    let n = pk.items.len().min(PICK_MAX);
    let (w, h) = (p(280).min(cr - cl), p(12 + PICK_ROW * n as i32));
    let left = cr - w - p(6);
    let down = row_top + p(ROW_H) + h + p(12) <= ch || row_top - h < p(12);
    let top = if down { row_top + p(ROW_H) - p(2) } else { row_top - h + p(2) };
    Some((RECT { left, top, right: left + w, bottom: top + h }, n, down))
}

/// The list item under (x, y), as an index into its items.
pub(super) fn pick_item(a: &App, cw: i32, ch: i32, x: i32, y: i32) -> Option<usize> {
    let (r, n, _) = pick_geom(a, cw, ch)?;
    let row = a.dpi * PICK_ROW / 96;
    let pad = a.dpi * 6 / 96;
    (x >= r.left && x < r.right && y >= r.top + pad && y < r.top + pad + row * n as i32).then(|| a.pick.as_ref().unwrap().top + ((y - r.top - pad) / row) as usize)
}

pub(super) fn night_labels() -> Vec<String> {
    ext::NIGHT_STEPS
        .iter()
        .map(|&k| match k {
            0 => t!("Выкл.", "Off", ja: "オフ", pt: "Desligado", zh: "关", es: "Desactivado", de: "Aus", fr: "Désactivé", tr: "Kapalı", tw: "關閉").to_string(),
            5500 => tf!("Слабый · {} K", "Low · {} K", ja: "弱 · {} K", pt: "Fraco · {} K", zh: "弱 · {} K", es: "Baja · {} K", de: "Schwach · {} K", fr: "Faible · {} K", tr: "Düşük · {} K", tw: "低 · {} K", k),
            4800 => tf!("Средний · {} K", "Medium · {} K", ja: "中 · {} K", pt: "Médio · {} K", zh: "中 · {} K", es: "Media · {} K", de: "Mittel · {} K", fr: "Moyen · {} K", tr: "Orta · {} K", tw: "中 · {} K", k),
            4200 => tf!("Сильный · {} K", "Strong · {} K", ja: "強 · {} K", pt: "Forte · {} K", zh: "强 · {} K", es: "Fuerte · {} K", de: "Stark · {} K", fr: "Fort · {} K", tr: "Güçlü · {} K", tw: "強 · {} K", k),
            _ => tf!("Максимальный · {} K", "Maximum · {} K", ja: "最大 · {} K", pt: "Máximo · {} K", zh: "最高 · {} K", es: "Máxima · {} K", de: "Maximal · {} K", fr: "Maximal · {} K", tr: "En yüksek · {} K", tw: "最高 · {} K", k),
        })
        .collect()
}

pub(super) fn out_dev_text() -> String {
    audio::default_name(false)
}

pub(super) fn in_dev_text() -> String {
    audio::default_name(true)
}

pub(super) fn bt_on() -> Option<bool> {
    bt::state().bt
}

pub(super) fn air_on() -> Option<bool> {
    bt::state().air
}

pub(super) fn hot_on() -> Option<bool> {
    hotspot::state().on
}

pub(super) fn hot_name() -> String {
    hotspot::state().ssid
}

pub(super) fn hot_pass() -> String {
    hotspot::state().pass
}

pub(super) fn screen_text() -> String {
    power::timeout_text(power::Timeout::Screen)
}

pub(super) fn sleep_text() -> String {
    power::timeout_text(power::Timeout::Sleep)
}

/// The Wi-Fi switch: None (drawn disabled) without an adapter or with the hardware switch off.
pub(super) fn radio_on() -> Option<bool> {
    RADIO.get().filter(|r| r.1).map(|r| r.0)
}

pub(super) fn sound_muted() -> Option<bool> {
    audio::muted(false)
}

pub(super) fn mic_muted() -> Option<bool> {
    audio::muted(true)
}
