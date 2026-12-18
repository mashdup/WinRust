//! rust-settings: drawing the window.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

/// `a` -> `b` by `t` (0..1), per channel.
pub(super) fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| ((a >> s & 255) as f32 * (1.0 - t) + (b >> s & 255) as f32 * t) as u32;
    ch(0) | ch(8) << 8 | ch(16) << 16
}

pub(super) fn theme() -> Theme {
    let p = winrust_common::style::pal();
    let up = |t: f32| mix(p.bg, p.text, t);
    let card = winrust_common::style::card();
    Theme { bg: p.bg, side: up(0.03), card, sep: up(0.1), hover: mix(card, p.text, 0.045), sel: up(0.1), accent: p.accent, fg: p.text, dim: p.dim, off: up(0.2), square: winrust_common::style::style().square() }
}

/// Fills `r`; `d` is the corner diameter (0 = square corners). Rounded shapes go through GDI+ for smooth edges;
/// a GDI+ graphics per call keeps the order with the GDI text in between and follows the DC's clip.
pub(super) unsafe fn shape(dc: HDC, r: RECT, color: u32, d: i32) {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    unsafe {
        if r.right <= r.left || r.bottom <= r.top {
            return;
        }
        if d <= 0 {
            let b = CreateSolidBrush(color);
            FillRect(dc, &r, b);
            DeleteObject(b as _);
            return;
        }
        let mut g = null_mut();
        if GdipCreateFromHDC(dc, &mut g) != Ok {
            return;
        }
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
        let (x, y, w, h) = (r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32);
        let d = (d as f32).min(w).min(h);
        let mut path = null_mut();
        GdipCreatePath(FillModeAlternate, &mut path);
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
        let mut br = null_mut();
        GdipCreateSolidFill(0xFF00_0000 | (color & 255) << 16 | (color >> 8 & 255) << 8 | (color >> 16 & 255), &mut br);
        GdipFillPath(g, br as *mut GpBrush, path);
        GdipDeleteBrush(br as *mut GpBrush);
        GdipDeletePath(path);
        GdipDeleteGraphics(g);
    }
}

pub(super) unsafe fn text(dc: HDC, font: isize, s: &str, mut r: RECT, color: u32, flags: u32) {
    unsafe {
        SelectObject(dc, font as _);
        SetBkMode(dc, TRANSPARENT as _);
        SetTextColor(dc, color);
        DrawTextW(dc, wide(s).as_ptr(), -1, &mut r, flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
    }
}

/// Width of one line of `s` in `font` (device px).
pub(super) unsafe fn text_width(dc: HDC, font: isize, s: &str) -> i32 {
    unsafe {
        SelectObject(dc, font as _);
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        DrawTextW(dc, wide(s).as_ptr(), -1, &mut r, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
        r.right
    }
}

/// Left and right edge of the content column (device px): at most `COL_MAX` wide, centred in the space beside the sidebar.
pub(super) fn col(cw: i32, dpi: i32) -> (i32, i32) {
    let p = |v: i32| v * dpi / 96;
    let avail = cw - p(SIDE);
    let w = (avail - p(64)).min(p(COL_MAX)).max(p(200));
    let l = p(SIDE) + ((avail - w) / 2).max(p(16));
    (l, l + w)
}

/// Left and right end of the volume slider's bar for a client width `cw`.
pub(super) fn track(cw: i32, dpi: i32) -> (i32, i32) {
    let p = |v: i32| v * dpi / 96;
    let (_, r) = col(cw, dpi);
    (r - p(18 + 220), r - p(18))
}

/// The volume (0..=1) a click or drag at `x` means.
pub(super) fn slider_value(x: i32, l: i32, r: i32) -> f32 {
    (((x - l) as f32 / (r - l).max(1) as f32).clamp(0.0, 1.0) * 100.0).round() / 100.0
}

/// Fits the displays into `bx`, with room around them to drag a display to the other side.
pub(super) fn arr_map(mons: &[display::Mon], bx: RECT) -> Map {
    let l = mons.iter().map(|m| m.x).min().unwrap_or(0);
    let t = mons.iter().map(|m| m.y).min().unwrap_or(0);
    let r = mons.iter().map(|m| m.x + m.w).max().unwrap_or(1);
    let b = mons.iter().map(|m| m.y + m.h).max().unwrap_or(1);
    let (w, h) = (((r - l) as f32 * 1.8).max(1.0), ((b - t) as f32 * 1.8).max(1.0));
    let s = ((bx.right - bx.left) as f32 / w).min((bx.bottom - bx.top) as f32 / h).max(0.0001);
    Map { s, cx: (l + r) as f32 / 2.0, cy: (t + b) as f32 / 2.0, ox: (bx.left + bx.right) as f32 / 2.0, oy: (bx.top + bx.bottom) as f32 / 2.0 }
}

/// The picture's rectangle on screen (device px), from the page's first arrangement slot.
pub(super) fn arr_box(a: &App, cw: i32) -> Option<RECT> {
    let p = |v: i32| (v as f64 * (a.dpi as f64 / 96.0)) as i32;
    let i = a.pages.get(a.page)?.rows.iter().position(|r| matches!(r, Row::Arrange(0)))?;
    let (cl, cr) = col(cw, a.dpi);
    let top = p(ROWS_TOP + ROW_H * i as i32 - a.scroll);
    Some(RECT { left: cl + p(16), top: top + p(10), right: cr - p(16), bottom: top + p(ROW_H * 4) - p(10) })
}

/// The most the rows of `rows` rows can be scrolled in a client area `ch` px high (logical px).
pub(super) fn max_scroll(rows: usize, ch: i32) -> i32 {
    (ROWS_TOP + ROW_H * rows as i32 + 24 - ch).max(0)
}

/// Paints the title bar and border in the style's colours (Windows 11; older Windows ignores the calls and keeps its own).
pub(super) unsafe fn frame(hwnd: HWND) {
    let t = theme();
    let set = |attr: u32, v: u32| unsafe { windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(hwnd, attr, &v as *const u32 as _, 4) };
    set(20, !winrust_common::style::style().light() as u32); // dark caption buttons, except on the light style
    set(35, t.side); // caption colour: one surface with the sidebar
    set(36, t.fg); // caption text
    set(34, t.sep); // border
    set(33, if t.square { 1 } else { 2 }); // corners: square / round
}

/// (Re)creates the fonts when the style's face (Segoe UI Variable / Consolas) differs from the one in use.
/// 0 body, 1 page title, 2 icons, 3 small text, 4 section headers, 5 small icons.
pub(super) fn refresh_fonts() {
    let mono = winrust_common::style::style().mono();
    APP.with_borrow_mut(|a| {
        if a.fonts[0] != 0 && a.mono == mono {
            return;
        }
        let font = |h: f32, w: i32, face: &str| unsafe { CreateFontW(-((h * a.dpi as f32 / 96.0).round() as i32), 0, 0, 0, w, 0, 0, 0, 1, 0, 0, 5, 0, wide(face).as_ptr()) as isize };
        let (face, icons) = (winrust_common::style::ui_face(), winrust_common::style::icon_face());
        let new = [font(14.5, 400, face), font(28.0, 600, face), font(16.0, 400, icons), font(12.0, 400, face), font(12.5, 600, face), font(13.0, 400, icons)];
        for f in a.fonts.into_iter().filter(|&f| f != 0) {
            unsafe { DeleteObject(f as _) };
        }
        (a.fonts, a.mono) = (new, mono);
    });
}

thread_local! {
    /// Program icons of the Apps page by (file, index, size): loaded when a row is first drawn, then kept for the
    /// process (null: the file has no such icon).
    static PROGRAM_ICONS: RefCell<std::collections::HashMap<(String, i32, i32), HICON>> = RefCell::new(std::collections::HashMap::new());
}

/// The icon of an installed program at `px` pixels, or the generic program icon.
unsafe fn program_icon(src: &Option<(String, i32)>, px: i32) -> HICON {
    unsafe {
        let ic = src.as_ref().map_or(null_mut(), |(file, index)| {
            PROGRAM_ICONS.with_borrow_mut(|m| {
                *m.entry((file.clone(), *index, px)).or_insert_with(|| {
                    let mut ic: HICON = null_mut();
                    let w = wide(file);
                    let ok = windows_sys::Win32::UI::Shell::SHDefExtractIconW(w.as_ptr(), *index, 0, &mut ic, null_mut(), px as u32 & 0xFFFF) == 0;
                    if ok { ic } else { null_mut() }
                })
            })
        });
        if ic.is_null() { LoadIconW(null_mut(), IDI_APPLICATION) } else { ic }
    }
}

pub(super) unsafe fn paint(hwnd: HWND) {
    unsafe {
        refresh_fonts();
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        let (cw, ch) = (rc.right, rc.bottom);
        let (mem, bmp) = (CreateCompatibleDC(dc), CreateCompatibleBitmap(dc, cw, ch));
        let old = SelectObject(mem, bmp);
        let t = theme();
        APP.with_borrow(|a| {
            let p = |v: i32| (v as f64 * (a.dpi as f64 / 96.0)) as i32;
            let rd = |v: i32| if t.square { 0 } else { p(v) };
            let inset = |r: RECT, n: i32| RECT { left: r.left + n, top: r.top + n, right: r.right - n, bottom: r.bottom - n };
            let [body, title, icon, small, section, icon_s] = a.fonts;
            // a switch at the right end of `inner`: None is drawn disabled
            let switch = |inner: RECT, r: RECT, on: Option<bool>| {
                let (w, h) = (p(42), p(24));
                let (l, tp) = (inner.right - w, r.top + (r.bottom - r.top - h) / 2);
                let lit = on == Some(true);
                let track = if lit { t.accent } else if on.is_none() { mix(t.card, t.off, 0.5) } else { t.off };
                shape(mem, RECT { left: l, top: tp, right: l + w, bottom: tp + h }, track, rd(h));
                let k = h - p(4);
                let kx = if lit { l + w - k - p(2) } else { l + p(2) };
                shape(mem, RECT { left: kx, top: tp + p(2), right: kx + k, bottom: tp + p(2) + k }, if on.is_none() { mix(t.fg, t.card, 0.5) } else { rgb(255, 255, 255) }, rd(k));
            };
            shape(mem, rc, t.bg, 0);
            // sidebar: one surface with the title bar, a hairline to the content
            winrust_common::style::backdrop(mem, RECT { left: p(SIDE), ..rc }, a.dpi as f32 / 96.0);
            shape(mem, RECT { left: 0, top: 0, right: p(SIDE), bottom: ch }, t.side, 0);
            shape(mem, RECT { left: p(SIDE), top: 0, right: p(SIDE) + 1, bottom: ch }, t.sep, 0);
            for (i, pg) in a.pages.iter().enumerate() {
                let r = RECT { left: p(10), top: p(NAV_TOP + NAV_H * i as i32), right: p(SIDE - 10), bottom: p(NAV_TOP + NAV_H * (i as i32 + 1) - 2) };
                let sel = i == a.page;
                if sel {
                    shape(mem, r, t.sel, rd(8));
                }
                let (glyph, tile) = ICONS.get(i).copied().unwrap_or(("", t.dim));
                let s = p(26);
                let tr = RECT { left: r.left + p(8), top: (r.top + r.bottom - s) / 2, right: r.left + p(8) + s, bottom: (r.top + r.bottom + s) / 2 };
                if t.square {
                    text(mem, icon_s, glyph, tr, if sel { t.accent } else { t.dim }, DT_CENTER);
                } else {
                    shape(mem, tr, tile, p(14));
                    text(mem, icon_s, glyph, tr, rgb(255, 255, 255), DT_CENTER);
                }
                text(mem, body, &pg.title, RECT { left: tr.right + p(12), ..r }, if sel { t.fg } else { mix(t.dim, t.fg, 0.55) }, DT_LEFT);
            }
            let Some(pg) = a.pages.get(a.page) else { return };
            let (cl, cr) = col(cw, a.dpi);
            let mut title_right = cr;
            if a.page == APPS_PAGE && !GetDlgItem(hwnd, APP_SEARCH).is_null() {
                let (box_r, ed) = search_rect(cw, a.dpi);
                title_right = box_r.left - p(12);
                shape(mem, box_r, t.card, rd(12));
                text(mem, icon, "\u{E721}", RECT { right: box_r.left + p(36), ..box_r }, t.dim, DT_CENTER);
                if ed.left - box_r.left > p(40) {
                    let label = t!("Поиск", "Search", ja: "検索", pt: "Buscar", zh: "搜索", es: "Buscar", de: "Suche", fr: "Rechercher", tr: "Ara", tw: "搜尋", ko: "검색");
                    text(mem, small, label, RECT { left: box_r.left + p(34), right: ed.left - p(3), ..box_r }, t.dim, DT_LEFT);
                }
                shape(mem, RECT { left: box_r.left + p(6), top: box_r.bottom - p(2), right: box_r.right - p(6), ..box_r }, t.accent, 0);
            }
            text(mem, title, &pg.title, RECT { left: cl + p(4), top: p(18), right: title_right, bottom: p(70) }, t.fg, DT_LEFT);
            // rows scroll under the title: nothing is drawn above their top edge
            let saved = SaveDC(mem);
            IntersectClipRect(mem, p(SIDE) + 1, p(ROWS_TOP - 8), cw, ch);
            let scroll = a.scroll.min(max_scroll(pg.rows.len(), ch * 96 / a.dpi.max(1)));
            let n = pg.rows.len();
            let is_head = |i: usize| matches!(pg.rows.get(i), Some(Row::Header(_)));
            for (i, row) in pg.rows.iter().enumerate().skip(((scroll - 8) / ROW_H).max(0) as usize) {
                let y = p(ROWS_TOP + ROW_H * i as i32 - scroll);
                let r = RECT { left: cl, top: y, right: cr, bottom: y + p(ROW_H) };
                if r.top > ch {
                    break;
                }
                if let Row::Header(s) = row {
                    text(mem, section, s, RECT { left: cl + p(16), top: r.bottom - p(30), right: cr, bottom: r.bottom - p(8) }, t.dim, DT_LEFT);
                    continue;
                }
                // grouped card: rounded at the top of a group and at its bottom, hairlines between its rows
                let (first, last) = (i == 0 || is_head(i - 1), i + 1 == n || is_head(i + 1));
                // each row paints only its own slot: a rounded half where the group starts or ends, a square half elsewhere
                let (rad, mid) = (rd(12), (r.top + r.bottom) / 2);
                shape(mem, RECT { bottom: mid + 1, ..r }, t.card, if first { rad * 2 } else { 0 });
                shape(mem, RECT { top: mid, ..r }, t.card, if last { rad * 2 } else { 0 });
                if first {
                    shape(mem, RECT { top: r.top + rad, bottom: mid + 1, ..r }, t.card, 0); // squares the bottom corners of the top half
                }
                if last {
                    shape(mem, RECT { top: mid, bottom: r.bottom - rad, ..r }, t.card, 0);
                }
                if !first {
                    shape(mem, RECT { left: r.left + p(16), top: r.top, right: r.right - p(16), bottom: r.top + 1 }, t.sep, 0);
                }
                if a.hover == Some(i) {
                    shape(mem, inset(r, p(4)), t.hover, rd(9) * 2);
                }
                let inner = RECT { left: r.left + p(16), right: r.right - p(16), ..r };
                match row {
                    Row::Header(_) => {}
                    Row::Menu(e) => {
                        text(mem, body, &e.name, RECT { right: inner.right - p(60), ..inner }, t.fg, DT_LEFT);
                        switch(inner, r, Some(e.on));
                    }
                    Row::Optional(_, title, on) => {
                        text(mem, body, title, RECT { right: inner.right - p(60), ..inner }, t.fg, DT_LEFT);
                        switch(inner, r, Some(*on));
                    }
                    Row::Toggle { label, key, name, on_when, default } => {
                        text(mem, body, label, inner, t.fg, DT_LEFT);
                        switch(inner, r, Some(is_on(sys::dword(HKEY_CURRENT_USER, key, name), *on_when, *default)));
                    }
                    Row::Switch(label, value, _) => {
                        let v = value();
                        text(mem, body, label, inner, if v.is_some() { t.fg } else { t.dim }, DT_LEFT);
                        switch(inner, r, v);
                    }
                    Row::Info(label, value) => {
                        // the label keeps what it needs (up to half the row), the value gets the rest
                        let lw = text_width(mem, body, label).min((inner.right - inner.left) / 2);
                        text(mem, body, label, RECT { right: inner.left + lw, ..inner }, t.fg, DT_LEFT);
                        text(mem, body, value, RECT { left: inner.left + lw + p(16), ..inner }, t.dim, DT_RIGHT);
                    }
                    Row::Cycle(label, value, op) => {
                        text(mem, body, label, inner, if matches!(op, Op::Hidden) { t.accent } else { t.fg }, DT_LEFT);
                        let chev = !matches!(op, Op::Nop | Op::Hidden) && (listed(*op) || !matches!(op, Op::Topology));
                        let vr = RECT { right: inner.right - if chev { p(22) } else { 0 }, ..inner };
                        let open = a.pick.as_ref().is_some_and(|pk| pk.row == i);
                        text(mem, body, &value(), vr, if open { t.accent } else { t.dim }, DT_RIGHT);
                        if chev {
                            // a list opens (chevron down, up while open); other rows act on a click
                            let g = if !listed(*op) { "\u{E76C}" } else if open { "\u{E70E}" } else { "\u{E70D}" };
                            text(mem, icon_s, g, inner, if open { t.accent } else { t.dim }, DT_RIGHT);
                        }
                    }
                    Row::Adapter(ad, open) => {
                        let lit = ad.up && ad.internet != Some(false);
                        let glyph = if ad.wifi { "\u{E701}" } else { "\u{E839}" };
                        text(mem, icon, glyph, RECT { right: inner.left + p(22), ..inner }, if lit { t.accent } else { t.dim }, DT_CENTER);
                        let tl = inner.left + p(34);
                        let st = ad.status();
                        let sw = text_width(mem, small, &st);
                        let right = inner.right - p(22) - sw - p(18);
                        text(mem, body, &ad.name, RECT { left: tl, top: r.top + p(7), right, bottom: r.top + p(29) }, t.fg, DT_LEFT);
                        text(mem, small, &ad.summary(), RECT { left: tl, top: r.top + p(27), right, bottom: r.bottom - p(7) }, t.dim, DT_LEFT);
                        let sr = RECT { right: inner.right - p(22), ..inner };
                        text(mem, small, &st, sr, t.dim, DT_RIGHT);
                        let dot = p(7);
                        let (dx, cy) = (sr.right - sw - p(8) - dot, (r.top + r.bottom) / 2);
                        let dc = match (ad.up, ad.internet) {
                            (false, _) => t.off,
                            (_, Some(true)) => winrust_common::style::GOOD,
                            (_, Some(false)) => winrust_common::style::WARN,
                            _ => t.accent,
                        };
                        shape(mem, RECT { left: dx, top: cy - dot / 2, right: dx + dot, bottom: cy - dot / 2 + dot }, dc, rd(dot));
                        text(mem, icon_s, if *open { "\u{E70D}" } else { "\u{E76C}" }, inner, t.dim, DT_RIGHT);
                    }
                    Row::Wifi(nw, note) => {
                        let busy = a.connecting.as_ref().is_some_and(|c| c.0 == nw.ssid);
                        // signal: four rising bars, the lit ones in the text colour (accent when connected)
                        let (bw, gap, bh) = (p(3), p(2), p(14));
                        let (bx, by) = (inner.left + p(2), (r.top + r.bottom + bh) / 2);
                        for k in 0..4 {
                            let h = bh * (k + 1) / 4;
                            let lit = (k as u32) < bars(nw.quality);
                            let c = if !lit { t.off } else if nw.connected { t.accent } else { t.fg };
                            let x = bx + k * (bw + gap);
                            shape(mem, RECT { left: x, top: by - h, right: x + bw, bottom: by }, c, rd(2));
                        }
                        let tl = inner.left + p(34);
                        text(mem, body, &nw.ssid, RECT { left: tl, top: r.top + p(7), right: inner.right - p(52), bottom: r.top + p(29) }, t.fg, DT_LEFT);
                        let sub = if busy { t!("Подключение…", "Connecting…", ja: "接続中…", pt: "Conectando…", zh: "正在连接…", es: "Conectando…", de: "Verbindung wird hergestellt …", fr: "Connexion…", tr: "Bağlanıyor…", tw: "正在連線…").into() } else { note.clone() };
                        text(mem, small, &sub, RECT { left: tl, top: r.top + p(27), right: inner.right - p(52), bottom: r.bottom - p(7) }, if busy || nw.connected { t.accent } else { t.dim }, DT_LEFT);
                        if nw.connected {
                            text(mem, icon_s, "\u{E73E}", inner, t.accent, DT_RIGHT);
                        } else if nw.sec.is_none_or(|s| s.needs_key()) && nw.profile.is_none() {
                            text(mem, icon_s, "\u{E72E}", inner, t.dim, DT_RIGHT);
                        }
                    }
                    Row::Item(label, value, cmd) => {
                        let mut inner = inner;
                        if let Cmd::Uninstall(_, src) = cmd {
                            // the program's icon on the left, as in Windows' list
                            let sz = p(24);
                            let ic = program_icon(src, sz);
                            DrawIconEx(mem, inner.left, (inner.top + inner.bottom - sz) / 2, ic, sz, sz, 0, null_mut(), DI_NORMAL);
                            inner.left += sz + p(12);
                        }
                        let armed = a.armed.as_deref() == Some(label.as_str());
                        let lw = text_width(mem, body, label).min((inner.right - inner.left) * 3 / 5);
                        text(mem, body, label, RECT { right: inner.left + lw, ..inner }, if armed { winrust_common::style::BAD } else { t.fg }, DT_LEFT);
                        let value = if armed { t!("Нажмите ещё раз", "Click again", ja: "もう一度クリック", pt: "Clique de novo", zh: "再次点击", es: "Haz clic de nuevo", de: "Erneut klicken", fr: "Cliquez à nouveau", tr: "Tekrar tıkla", tw: "再按一下").to_string() } else { value.clone() };
                        let ink = if armed { winrust_common::style::BAD } else if matches!(cmd, Cmd::Vpn(v) if v.on) || value == t!("Подключено", "Connected", ja: "接続済み", pt: "Conectado", zh: "已连接", es: "Conectado", de: "Verbunden", fr: "Connecté", tr: "Bağlı", tw: "已連線") { t.accent } else { t.dim };
                        text(mem, body, &value, RECT { left: inner.left + lw + p(16), right: inner.right - p(22), ..inner }, ink, DT_RIGHT);
                        text(mem, icon_s, "\u{E76C}", inner, t.dim, DT_RIGHT);
                    }
                    Row::Arrange(k) => {
                        // the whole picture is drawn in every slot, clipped to it: scrolling shows the right part of it
                        let top = r.top - p(ROW_H * *k as i32);
                        let bx = RECT { left: r.left + p(16), top: top + p(10), right: r.right - p(16), bottom: top + p(ROW_H * 4) - p(10) };
                        let sv = SaveDC(mem);
                        IntersectClipRect(mem, r.left, r.top, r.right, r.bottom);
                        shape(mem, RECT { left: r.left, top, right: r.right, bottom: top + p(ROW_H * 4) }, t.card, 0);
                        let map = arr_map(&a.layout, bx);
                        let sel = display::selected_index();
                        for (j, m) in a.layout.iter().enumerate() {
                            let (x, y) = match &a.arr {
                                Some(d) if d.idx == j => d.cur,
                                _ => (m.x, m.y),
                            };
                            let (x0, y0) = map.dev(x, y);
                            let (x1, y1) = map.dev(x + m.w, y + m.h);
                            let mr = RECT { left: x0, top: y0, right: x1, bottom: y1 };
                            let dragging = a.arr.as_ref().is_some_and(|d| d.idx == j);
                            shape(mem, mr, if j == sel { t.accent } else { t.off }, rd(6));
                            shape(mem, inset(mr, p(2)), if j == sel { mix(t.accent, t.bg, if dragging { 0.0 } else { 0.25 }) } else { mix(t.card, t.fg, 0.1) }, rd(5));
                            text(mem, title, &(j + 1).to_string(), mr, if j == sel { rgb(255, 255, 255) } else { t.fg }, DT_CENTER);
                            if m.primary {
                                shape(mem, RECT { left: x0 + (x1 - x0) / 2 - p(14), top: y1 - p(10), right: x0 + (x1 - x0) / 2 + p(14), bottom: y1 - p(6) }, if j == sel { rgb(255, 255, 255) } else { t.dim }, rd(4));
                            }
                        }
                        RestoreDC(mem, sv);
                    }
                    Row::Slider(label, src) => {
                        text(mem, body, label, inner, t.fg, DT_LEFT);
                        let (l, rt) = track(cw, a.dpi);
                        let v = audio::volume(*src);
                        let (cy, h) = ((r.top + r.bottom) / 2, p(4));
                        shape(mem, RECT { left: l, top: cy - h / 2, right: rt, bottom: cy + h / 2 }, t.off, rd(h));
                        let x = l + ((rt - l) as f32 * v.unwrap_or(0.0)) as i32;
                        shape(mem, RECT { left: l, top: cy - h / 2, right: x, bottom: cy + h / 2 }, t.accent, rd(h));
                        if v.is_some() {
                            shape(mem, RECT { left: x - p(11), top: cy - p(11), right: x + p(11), bottom: cy + p(11) }, t.sep, rd(22));
                            shape(mem, RECT { left: x - p(10), top: cy - p(10), right: x + p(10), bottom: cy + p(10) }, rgb(255, 255, 255), rd(20));
                        }
                        let pct = v.map_or("—".into(), |v| format!("{}%", (v * 100.0).round() as u32));
                        text(mem, body, &pct, RECT { right: l - p(16), ..inner }, t.dim, DT_RIGHT);
                    }
                }
            }
            RestoreDC(mem, saved);
            // the floating bar at the bottom: a display change to confirm, a prompt, or a Wi-Fi message
            let (r, e) = bar(cw, ch, a.dpi);
            let rad = rd(14) * 2;
            if a.pending > 0 {
                shape(mem, r, t.accent, rad);
                let msg = tf!("Оставить этот режим? Enter: оставить, Esc или {} с: вернуть", "Keep this mode? Enter keeps it, Esc or {} s goes back", ja: "このモードを維持しますか? Enter で維持、Esc または {} 秒後に元に戻ります", pt: "Manter este modo? Enter mantém, Esc ou {} s volta ao anterior", zh: "保留此模式？按 Enter 保留，按 Esc 或 {} s 后还原", es: "¿Mantener este modo? Enter lo mantiene; Esc o {} s lo revierten", de: "Diesen Modus beibehalten? Enter behält ihn, Esc oder {} s kehrt zurück", fr: "Conserver ce mode ? Entrée pour le garder, Échap ou {} s pour revenir en arrière", tr: "Bu mod kalsın mı? Enter ile onayla; Esc veya {} sn sonra geri döner", tw: "要保留此模式嗎？按 Enter 保留，按 Esc 或等待 {} 秒後還原", a.pending);
                text(mem, body, &msg, RECT { left: r.left + p(18), right: r.right - p(18), ..r }, rgb(255, 255, 255), DT_LEFT);
            } else if let Some(pr) = &a.prompt {
                shape(mem, r, t.sep, rad);
                shape(mem, inset(r, 1), t.card, rad);
                shape(mem, inset(e, -p(2)), t.accent, rd(8) * 2);
                shape(mem, e, t.bg, rd(6) * 2);
                let ask = match pr {
                    Prompt::HotName => t!("Имя сети точки доступа (до 32 байт)", "Hotspot network name (up to 32 bytes)", ja: "ホットスポットのネットワーク名 (32 バイトまで)", pt: "Nome da rede do hotspot (até 32 bytes)", zh: "热点网络名称（最多 32 字节）", es: "Nombre de red del punto de acceso (hasta 32 bytes)", de: "Netzwerkname des Hotspots (bis zu 32 Byte)", fr: "Nom du réseau du point d’accès (32 octets maximum)", tr: "Erişim noktası ağ adı (en fazla 32 bayt)", tw: "熱點網路名稱（最多 32 位元組）").into(),
                    Prompt::HotPass => t!("Новый пароль точки доступа (8–63 символа, латиница)", "New hotspot password (8–63 ASCII characters)", ja: "ホットスポットの新しいパスワード (ASCII 8 ～ 63 文字)", pt: "Nova senha do hotspot (8–63 caracteres ASCII)", zh: "新的热点密码（8–63 个 ASCII 字符）", es: "Nueva contraseña del punto de acceso (8–63 caracteres ASCII)", de: "Neues Hotspot-Kennwort (8–63 ASCII-Zeichen)", fr: "Nouveau mot de passe du point d’accès (8 à 63 caractères ASCII)", tr: "Yeni erişim noktası parolası (8-63 ASCII karakter)", tw: "新熱點密碼（8–63 個 ASCII 字元）").into(),
                    Prompt::Ssid => t!("Имя скрытой сети", "Hidden network name", ja: "非表示のネットワーク名", pt: "Nome da rede oculta", zh: "隐藏网络名称", es: "Nombre de la red oculta", de: "Name des ausgeblendeten Netzwerks", fr: "Nom du réseau masqué", tr: "Gizli ağ adı", tw: "隱藏網路名稱").into(),
                    Prompt::Proxy(false) => t!("Прокси: адрес:порт (пусто: убрать)", "Proxy: host:port (empty: remove)", ja: "プロキシ: ホスト:ポート (空欄で削除)", pt: "Proxy: host:porta (vazio: remover)", zh: "代理：主机:端口（留空：移除）", es: "Proxy: host:puerto (vacío: quitar)", de: "Proxy: Host:Port (leer: entfernen)", fr: "Proxy : hôte :port (vide : supprimer)", tr: "Proxy: sunucu:port (boş bırak: kaldır)", tw: "Proxy：主機:連接埠（留空：移除）").into(),
                    Prompt::Proxy(true) => t!("Адрес скрипта PAC (пусто: убрать)", "PAC script address (empty: remove)", ja: "PAC スクリプトのアドレス (空欄で削除)", pt: "Endereço do script PAC (vazio: remover)", zh: "PAC 脚本地址（留空：移除）", es: "Dirección del script PAC (vacío: quitar)", de: "Adresse des PAC-Skripts (leer: entfernen)", fr: "Adresse du script PAC (vide : supprimer)", tr: "PAC betiği adresi (boş bırak: kaldır)", tw: "PAC 指令碼位址（留空：移除）").into(),
                    Prompt::EapUser(n) => tf!("Имя пользователя для «{}» (домен\\имя)", "User name for \"{}\" (domain\\name)", ja: "「{}」のユーザー名 (ドメイン\\名前)", pt: "Nome de usuário para \"{}\" (domínio\\nome)", zh: "“{}”的用户名（域\\用户名）", es: "Nombre de usuario para «{}» (dominio\\nombre)", de: "Benutzername für „{}“ (Domäne\\Name)", fr: "Nom d’utilisateur pour « {} » (domain\\name)", tr: "\"{}\" için kullanıcı adı (etki alanı\\ad)", tw: "「{}」的使用者名稱（網域\\名稱）", n.ssid),
                    Prompt::EapPass(n, _) => tf!("Пароль «{}»", "Password for \"{}\"", ja: "「{}」のパスワード", pt: "Senha de \"{}\"", zh: "“{}”的密码", es: "Contraseña para «{}»", de: "Kennwort für „{}“", fr: "Mot de passe pour « {} »", tr: "\"{}\" için parola", tw: "「{}」的密碼", n.ssid),
                    Prompt::Key(n, true) => tf!("Пароль «{}» (пусто: открытая)", "Password for \"{}\" (empty: open)", ja: "「{}」のパスワード (空欄: オープン)", pt: "Senha de \"{}\" (vazio: aberta)", zh: "“{}”的密码（留空：开放网络）", es: "Contraseña para «{}» (vacía: red abierta)", de: "Kennwort für „{}“ (leer: offen)", fr: "Mot de passe pour « {} » (vide : réseau ouvert)", tr: "\"{}\" için parola (boş bırak: açık ağ)", tw: "「{}」的密碼（留空：開放式網路）", n.ssid),
                    Prompt::Key(n, false) => tf!("Пароль «{}»", "Password for \"{}\"", ja: "「{}」のパスワード", pt: "Senha de \"{}\"", zh: "“{}”的密码", es: "Contraseña para «{}»", de: "Kennwort für „{}“", fr: "Mot de passe pour « {} »", tr: "\"{}\" için parola", tw: "「{}」的密碼", n.ssid),
                };
                let label = a.msg.clone().unwrap_or(ask);
                text(mem, body, &label, RECT { left: r.left + p(18), right: e.left - p(14), ..r }, if a.msg.is_some() { winrust_common::style::BAD } else { t.fg }, DT_LEFT);
            } else if let Some(m) = &a.msg {
                shape(mem, r, t.sep, rad);
                shape(mem, inset(r, 1), t.card, rad);
                let dot = p(8);
                let cy = (r.top + r.bottom) / 2;
                shape(mem, RECT { left: r.left + p(18), top: cy - dot / 2, right: r.left + p(18) + dot, bottom: cy + dot / 2 }, if a.connecting.is_some() { t.accent } else { t.dim }, rd(dot));
                text(mem, body, m, RECT { left: r.left + p(36), right: r.right - p(18), ..r }, t.fg, DT_LEFT);
            }
            // the open drop-down list: unfolds away from its row, items fade in, the current value has a check mark
            if let (Some((pr, n, down)), Some(pk)) = (pick_geom(a, cw, ch), a.pick.as_ref()) {
                let k = (pk.t0.elapsed().as_secs_f32() / 0.18).min(1.0);
                let k = k * k * (3.0 - 2.0 * k);
                let hh = ((pr.bottom - pr.top) as f32 * (0.35 + 0.65 * k)) as i32;
                let r = if down { RECT { bottom: pr.top + hh, ..pr } } else { RECT { top: pr.bottom - hh, ..pr } };
                let rad = rd(12) * 2;
                let light = winrust_common::style::style().light();
                shape(mem, RECT { left: r.left - p(2), top: r.top + p(4), right: r.right + p(2), bottom: r.bottom + p(10) }, mix(t.bg, 0, if light { 0.08 } else { 0.35 }), rad + p(8));
                shape(mem, r, t.sep, rad);
                shape(mem, inset(r, 1), t.card, rad);
                let saved = SaveDC(mem);
                IntersectClipRect(mem, r.left, r.top + p(2), r.right, r.bottom - p(2));
                let off = if down { 0 } else { r.top - pr.top }; // unfolding upward: the items ride with the top edge
                for j in 0..n {
                    let idx = pk.top + j;
                    let ir = RECT { left: pr.left + p(6), top: pr.top + off + p(6 + PICK_ROW * j as i32), right: pr.right - p(6), bottom: pr.top + off + p(6 + PICK_ROW * (j as i32 + 1)) };
                    let ink = |c: u32| mix(t.card, c, k);
                    if pk.hover == Some(idx) {
                        shape(mem, ir, ink(t.hover), rd(8) * 2);
                    }
                    let sel = pk.cur == Some(idx);
                    text(mem, body, &pk.items[idx], RECT { left: ir.left + p(12), right: ir.right - p(36), ..ir }, ink(if sel { t.accent } else { t.fg }), DT_LEFT);
                    if sel {
                        text(mem, icon_s, "\u{E73E}", RECT { right: ir.right - p(12), ..ir }, ink(t.accent), DT_RIGHT);
                    }
                }
                // a thin scroll thumb when not everything fits
                let total = pk.items.len();
                if total > n {
                    let (th, tt) = (r.bottom - r.top - p(16), r.top + p(8));
                    let (a0, a1) = (tt + th * pk.top as i32 / total as i32, tt + th * (pk.top + n) as i32 / total as i32);
                    shape(mem, RECT { left: r.right - p(6), top: a0, right: r.right - p(3), bottom: a1 }, mix(t.card, t.dim, 0.6 * k), rd(3) * 2);
                }
                RestoreDC(mem, saved);
            }
        });
        BitBlt(dc, 0, 0, cw, ch, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old);
        DeleteObject(bmp as _);
        DeleteDC(mem);
        EndPaint(hwnd, &ps);
    }
}

/// The floating bar at the bottom of the content column and, inside it, the text field of a prompt (device px).
pub(super) fn bar(cw: i32, ch: i32, dpi: i32) -> (RECT, RECT) {
    let p = |v: i32| v * dpi / 96;
    let (cl, cr) = col(cw, dpi);
    let w = (cr - cl).min(p(620));
    let l = cl + (cr - cl - w) / 2;
    let r = RECT { left: l, top: ch - p(78), right: l + w, bottom: ch - p(24) };
    let e = RECT { left: r.left + w * 11 / 20, top: r.top + p(12), right: r.right - p(12), bottom: r.bottom - p(12) };
    (r, e)
}
