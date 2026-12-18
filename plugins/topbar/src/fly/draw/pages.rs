//! topbar flyouts: what each kind of flyout draws
//! (one function per arm of `paint`; shares the parent's items through `super::*`).
#![allow(unsafe_op_in_unsafe_fn)] // the arms sat inside an unsafe block

use super::*;

pub(super) unsafe fn paint_quick(dc: HDC, k: Kind, w: i32, h: i32, f_txt: HFONT, f_small: HFONT, f_glyph: HFONT, f_semi: HFONT, f_gs: HFONT, f_tiny: HFONT) {
    let card = card();
    let over = OVER.get();
    let hot = |a: Act| over == Some(a);
    let g = |a: Act, rc: RECT, from: u32, to: u32, rad: i32| glow(dc, rc.top * 4096 + rc.left + 1_000_000, hot(a), rc, from, to, rad);
    let (vol, muted) = VOL.get();
        let rs = rects(k);
        let (q, states, tiles) = tile_faces();
        let vis = visible_tiles();
        let drawn = tiles_drawn();
        let lifted = TILE_GRAB.get().filter(|&g| dragging(g) && vis.contains(&g.0)).map(|g| g.0 as usize);
        // the dragged tile last, so it passes over the others
        let mut ids: Vec<usize> = vis.into_iter().map(|i| i as usize).filter(|&i| Some(i) != lifted).collect();
        ids.extend(lifted);
        for i in ids {
            let (glyph, label, sub) = &tiles[i];
            let (tl, tt) = drawn[i];
            let full = r(tl, tt, tl + TILE_W, tt + TILE_H);
            if lifted == Some(i) {
                // lifted off the grid: a soft shadow under it
                fill(dc, RECT { left: full.left - sc(2), top: full.top + sc(4), right: full.right + sc(2), bottom: full.bottom + sc(8) }, mix(pal().bg, 0, if style().light() { 0.12 } else { 0.5 }), sc(20));
            }
            let on = states[i];
            // the whole tile takes a hint of the accent when the switch is on, and its edge follows suit
            let base = if on { mix(card, pal().accent, 0.2) } else { card };
            panel(dc, full, base, if on { mix(base, pal().accent, 0.6) } else { edge(base) }, sc(20));
            g(Act::Tile(i as u8), inset(full, 2), base, mix(base, pal().text, 0.05), sc(18));
            // the round icon badge: lit in the accent when on
            let badge = r(tl + 10, tt + 10, tl + 44, tt + 44);
            fill(dc, badge, if on { pal().accent } else { mix(base, pal().text, 0.12) }, sc(34));
            let ink = if on { on_accent() } else { pal().text };
            if i == 0 {
                // the same arcs as the bar: lit by the signal, a cross when not connected
                wifi_glyph(dc, (badge.left + badge.right) / 2, (badge.top + badge.bottom) / 2 - sc(1), sc(16), if q >= 0 { arcs_lit(q) } else { 0 }, ink, mix(ink, if on { pal().accent } else { card }, 0.55), if q < 0 { 1 } else { 0 });
            } else {
                SelectObject(dc, f_glyph);
                text(dc, glyph, badge, ink, DT_CENTER);
            }
            if let Some(m) = more(i as u8) {
                // the corner button is quiet until the pointer is on it
                let mr = r(tl + 66, tt + 8, tl + 96, tt + 38);
                if over == Some(m) {
                    g(m, mr, base, mix(base, pal().text, 0.12), sc(28));
                }
                SelectObject(dc, f_gs);
                text(dc, "\u{E76C}", mr, if over == Some(m) { pal().text } else { mix(pal().text, base, 0.45) }, DT_CENTER);
            }
            SelectObject(dc, f_semi);
            text(dc, label.as_str(), r(tl + 12, tt + 47, tl + 100, tt + 63), pal().text, DT_LEFT);
            if !sub.is_empty() {
                SelectObject(dc, f_tiny);
                text(dc, sub, r(tl + 12, tt + 62, tl + 100, tt + 76), pal().dim, DT_LEFT);
            }
        }
        // sliders sit together on one card
        let n = sliders();
        let sl = sl_top();
        panel(dc, r(16, sl - 4, w - 16, sl + 4 + 44 * n + OUTPUT_H), card, edge(card), sc(24));
        let mut y = sl;
        let b = BRIGHT.get();
        if b >= 0 {
            SelectObject(dc, f_glyph);
            text(dc, "\u{E706}", r(24, y, 60, y + 40), mix(pal().dim, pal().text, 0.5), DT_CENTER);
            let brc = rs.iter().find(|(_, a)| *a == Act::BrightSlide).unwrap().0;
            track(dc, brc, b as f32 / 100.0);
            SelectObject(dc, f_semi);
            text(dc, &format!("{}%", b.clamp(0, 100)), RECT { left: brc.right - sc(SL_PCT_W), right: brc.right - sc(4), ..brc }, pal().dim, DT_RIGHT);
            y += 44;
        }
        g(Act::Mute, r(24, y + 2, 60, y + 38), card, mix(card, pal().text, 0.08), sc(36));
        SelectObject(dc, f_glyph);
        text(dc, if muted || vol == 0 { "\u{E74F}" } else { "\u{E767}" }, r(24, y, 60, y + 40), if muted { BAD } else { mix(pal().dim, pal().text, 0.5) }, DT_CENTER);
        let vrc = rs.iter().find(|(_, a)| *a == Act::VolSlide).unwrap().0;
        let vpct = if muted { 0 } else { vol.max(0) };
        track(dc, vrc, vpct as f32 / 100.0);
        SelectObject(dc, f_semi);
        text(dc, &format!("{}%", vpct.clamp(0, 100)), RECT { left: vrc.right - sc(SL_PCT_W), right: vrc.right - sc(4), ..vrc }, pal().dim, DT_RIGHT);
        let row = rs.iter().find(|(_, a)| *a == Act::Outputs).unwrap().0;
        g(Act::Outputs, row, card, mix(card, pal().text, 0.08), sc(12));
        SelectObject(dc, f_txt);
        OUTPUT_NAME.with_borrow(|name| {
            let label = if name.is_empty() { output_title() } else { name.as_str() };
            text(dc, label, RECT { left: row.left + sc(10), right: row.right - sc(36), ..row }, pal().text, DT_LEFT | DT_END_ELLIPSIS);
        });
        SelectObject(dc, f_glyph);
        text(dc, "\u{E76C}", RECT { left: row.right - sc(36), ..row }, pal().dim, DT_CENTER);
        // the player: what plays now, previous / play-pause / next
        let mc = media_card(w);
        panel(dc, mc, card, edge(card), sc(24));
        let m = crate::quick::MEDIA.lock().unwrap().clone();
        let tr = RECT { left: mc.left + sc(16), top: mc.top + sc(9), right: mc.right - sc(16 + 40 * 3 + 4), bottom: mc.top + sc(29) };
        SelectObject(dc, f_semi);
        match &m {
            Some(m) => {
                text(dc, if m.title.is_empty() { t!("Без названия", "Untitled", ja: "タイトルなし", pt: "Sem título", zh: "无标题", es: "Sin título", de: "Ohne Titel", fr: "Sans titre", tr: "Başlıksız", tw: "未命名") } else { m.title.as_str() }, tr, pal().text, DT_LEFT | DT_END_ELLIPSIS);
                SelectObject(dc, f_small);
                text(dc, &m.artist, RECT { top: tr.bottom, bottom: tr.bottom + sc(18), ..tr }, pal().dim, DT_LEFT | DT_END_ELLIPSIS);
            }
            None => text(dc, t!("Ничего не воспроизводится", "Nothing playing", ja: "再生中のメディアはありません", pt: "Nada em reprodução", zh: "没有正在播放的内容", es: "Nada en reproducción", de: "Keine Wiedergabe", fr: "Aucune lecture en cours", tr: "Bir şey çalmıyor", tw: "目前沒有播放任何內容"), RECT { bottom: mc.bottom - sc(9), ..tr }, pal().dim, DT_LEFT | DT_VCENTER | DT_SINGLELINE),
        }
        SelectObject(dc, f_glyph);
        let playing = m.as_ref().is_some_and(|m| m.playing);
        // with a track playing, the play / pause button is the one lit control of the card
        if let Some((rc, _)) = rs.iter().find(|(_, a)| *a == Act::Media(1)) {
            if playing {
                let (cx, cy) = ((rc.left + rc.right) / 2, (rc.top + rc.bottom) / 2);
                let d = sc(15);
                fill(dc, RECT { left: cx - d, top: cy - d, right: cx + d, bottom: cy + d }, pal().accent, 2 * d);
            }
        }
        for (rc, a) in rs.iter().filter(|(_, a)| matches!(a, Act::Media(_))) {
            let Act::Media(j) = *a else { continue };
            if m.is_some() && !(playing && j == 1) {
                g(*a, *rc, card, mix(card, pal().text, 0.08), sc(36));
            }
            let glyph = match j { 0 => "\u{E892}", 2 => "\u{E893}", _ if playing => "\u{E769}", _ => "\u{E768}" };
            let ink = match (m.is_some(), playing && j == 1) {
                (false, _) => pal().dim,
                (true, true) => on_accent(),
                (true, false) => pal().text,
            };
            text(dc, glyph, *rc, ink, DT_CENTER);
        }
        // footer: the battery in a pill, the settings gear in a circle
        let (pct, ac) = BAT.get();
        if pct >= 0 {
            let pill = r(16, h - 48, 102, h - 12);
            panel(dc, pill, card, edge(card), sc(36));
            SelectObject(dc, f_glyph);
            text(dc, if ac { "\u{E83E}" } else { "\u{E83F}" }, r(26, h - 48, 50, h - 12), if ac { GOOD } else if pct <= 15 { BAD } else { pal().text }, DT_CENTER);
            SelectObject(dc, f_semi);
            text(dc, &format!("{pct}%"), r(54, h - 48, 98, h - 12), pal().text, DT_LEFT);
        }
        let gear = r(w - 54, h - 50, w - 14, h - 10);
        let hg = over == Some(Act::Settings("ms-settings:"));
        panel(dc, gear, card, edge(card), sc(40));
        g(Act::Settings("ms-settings:"), inset(gear, 1), card, if hg { mix(card, pal().accent, 0.18) } else { mix(card, pal().text, 0.08) }, sc(38));
        SelectObject(dc, f_glyph);
        text(dc, "\u{E713}", gear, if hg { pal().accent } else { pal().text }, DT_CENTER);
}

pub(super) unsafe fn paint_cal(dc: HDC, w: i32, f_txt: HFONT, f_small: HFONT, f_glyph: HFONT, f_title: HFONT, f_semi: HFONT, f_gs: HFONT, f_label: HFONT) {
    let card = card();
    let over = OVER.get();
    let hot = |a: Act| over == Some(a);
    let g = |a: Act, rc: RECT, from: u32, to: u32, rad: i32| glow(dc, rc.top * 4096 + rc.left + 1_000_000, hot(a), rc, from, to, rad);
        let (y, m) = CAL.get();
        SelectObject(dc, f_title);
        text(dc, &month_title(y, m), r(16, 10, w - 100, 42), pal().text, DT_LEFT);
        SelectObject(dc, f_glyph);
        text(dc, "\u{E70E}", r(w - 84, 10, w - 52, 42), pal().text, DT_CENTER);
        text(dc, "\u{E70D}", r(w - 48, 10, w - 16, 42), pal().text, DT_CENTER);
        SelectObject(dc, f_small);
        for (i, d) in weekday_initials().iter().enumerate() {
            text(dc, d, r(18 + 42 * i as i32, 54, 60 + 42 * i as i32, 78), pal().dim, DT_CENTER);
        }
        let (first, dim) = cal_grid(y, m);
        let n = crate::rem::now();
        let picked = pick_day();
        SelectObject(dc, f_txt);
        for d in 1..=dim {
            let (col, row) = ((first + d - 1) % 7, (first + d - 1) / 7);
            let cell = r(18 + 42 * col, 84 + 40 * row, 60 + 42 * col, 120 + 40 * row);
            let today = (n.0, n.1, n.2) == (y, m, d);
            if today {
                fill(dc, cell, pal().accent, sc(18));
            } else if picked == (y, m, d) {
                fill(dc, cell, mix(pal().bg, pal().text, 0.14), sc(18)); // the day the reminders below are for
            } else {
                g(Act::CalDay(d), cell, pal().bg, mix(pal().bg, pal().text, 0.07), sc(18));
            }
            text(dc, &d.to_string(), cell, if today { pal().bg } else { pal().text }, DT_CENTER);
            if !crate::rem::on_day((y, m, d)).is_empty() {
                let (cx, by) = ((cell.left + cell.right) / 2, cell.bottom - sc(7)); // a dot: something is set for this day
                fill(dc, RECT { left: cx - sc(2), top: by, right: cx + sc(2), bottom: by + sc(4) }, if today { pal().bg } else { pal().accent }, sc(4));
            }
        }
        // reminders for the picked day
        fill(dc, r(16, CAL_H - 2, w - 16, CAL_H - 1), pal().line, 0);
        SelectObject(dc, f_semi);
        let rems = crate::rem::on_day(picked);
        text(dc, &format!("{} · {} {}", t!("Напоминания", "Reminders", ja: "リマインダー", pt: "Lembretes", zh: "提醒"), picked.2, month_title(picked.0, picked.1)), r(20, CAL_H + 6, w - 20, CAL_H + 34), pal().text, DT_LEFT);
        let (inp, add) = (rem_input(w), rem_add(w));
        fill(dc, inp, mix(card, pal().text, 0.06), sc(10));
        SelectObject(dc, f_small);
        let typed = REM_TEXT.with_borrow(|t| t.clone());
        let inner = RECT { left: inp.left + sc(10), right: inp.right - sc(8), ..inp };
        if typed.is_empty() {
            text(dc, t!("Напр. 15:30 позвонить — Enter", "e.g. 15:30 call mum, then Enter", ja: "例: 15:30 電話 — Enter", pt: "ex.: 15:30 ligar — Enter", zh: "例如 15:30 打电话，回车"), inner, pal().dim, DT_LEFT);
        } else {
            text(dc, &format!("{typed}|"), inner, pal().text, DT_LEFT);
        }
        fill(dc, add, pal().accent, sc(10)); // g() only paints while hovered, so the button itself is drawn first
        g(Act::RemAdd, add, pal().accent, mix(pal().accent, pal().text, 0.25), sc(10));
        text(dc, t!("Добавить", "Add", ja: "追加", pt: "Add", zh: "添加"), add, pal().bg, DT_CENTER);
        if REM_PAST.get() {
            text(dc, t!("Это время уже прошло: выберите другое", "That time has already passed: pick a later one", ja: "その時刻は過ぎています: 後の時刻を指定してください", pt: "Esse horário já passou: escolha um mais tarde", zh: "该时间已过：请选择之后的时间"), r(20, CAL_H + 74, w - 20, CAL_H + 100), WARN, DT_LEFT);
        }
        for (i, rm) in rems.iter().take(REM_ROWS).enumerate() {
            let top = CAL_H + 74 + 30 * i as i32;
            fill(dc, rem_del(w, i as i32), mix(card, pal().text, 0.08), sc(13)); // the delete button, visible without hover
            text(dc, &format!("{:02}:{:02}", rm.at.3, rm.at.4), r(20, top, 64, top + 26), pal().accent, DT_LEFT);
            text(dc, &rm.text, r(66, top, w - 48, top + 26), pal().text, DT_LEFT);
            let x = rem_del(w, i as i32);
            g(Act::RemDel(i), x, pal().bg, mix(pal().bg, pal().text, 0.12), sc(13));
            SelectObject(dc, f_gs);
            text(dc, "\u{E711}", x, pal().dim, DT_CENTER);
            SelectObject(dc, f_small);
        }
        if rems.len() > REM_ROWS {
            text(dc, &format!("+{}", rems.len() - REM_ROWS), r(20, CAL_H + 74 + 30 * REM_ROWS as i32 - 4, w - 20, CAL_H + REM_H), pal().dim, DT_RIGHT);
        }
        // notifications
        fill(dc, r(16, NOTE_Y - 2, w - 16, NOTE_Y - 1), pal().line, 0);
        SelectObject(dc, f_semi);
        text(dc, t!("Уведомления", "Notifications", ja: "通知", pt: "Notificações", zh: "通知", es: "Notificaciones", de: "Benachrichtigungen", tr: "Bildirimler", tw: "通知", ko: "알림"), r(20, NOTE_Y + 6, w - 120, NOTE_Y + 34), pal().text, DT_LEFT);
        let list = crate::notif::LIST.lock().unwrap().clone();
        match list.as_deref() {
            Some([_, ..]) => {
                let clear = r(w - 110, NOTE_Y + 6, w - 16, NOTE_Y + 34);
                g(Act::NoteClear, clear, pal().bg, pal().hover, sc(8));
                SelectObject(dc, f_small);
                text(dc, t!("Очистить", "Clear all", ja: "すべて消去", pt: "Limpar tudo", zh: "全部清除", es: "Borrar todo", de: "Alle löschen", fr: "Tout effacer", tr: "Hepsini temizle", tw: "全部清除"), clear, pal().dim, DT_CENTER);
                for (i, n) in list.iter().flatten().take(crate::notif::ROWS).enumerate() {
                    let top = NOTE_Y + 40 + 56 * i as i32;
                    g(Act::NoteOpen(n.id), r(14, top, w - 14, top + 50), card, mix(card, pal().text, 0.06), sc(10));
                    SelectObject(dc, f_label);
                    text(dc, &n.app, r(24, top + 6, w - 56, top + 24), pal().text, DT_LEFT);
                    SelectObject(dc, f_small);
                    text(dc, &n.text, r(24, top + 26, w - 56, top + 44), pal().dim, DT_LEFT);
                    let x = note_x(w, i as i32);
                    g(Act::Note(n.id), x, card, mix(card, pal().text, 0.12), sc(14));
                    SelectObject(dc, f_gs);
                    text(dc, "\u{E711}", x, pal().dim, DT_CENTER);
                }
            }
            other => {
                SelectObject(dc, f_small);
                let msg = if other.is_some() { t!("Новых уведомлений нет", "No new notifications", ja: "新しい通知はありません", pt: "Nenhuma notificação nova", zh: "没有新通知", es: "No hay notificaciones nuevas", de: "Keine neuen Benachrichtigungen", fr: "Aucune nouvelle notification", tr: "Yeni bildirim yok", tw: "沒有新通知") } else { t!("Windows не отдаёт уведомления", "Windows does not share notifications", ja: "Windows が通知を共有していません", pt: "O Windows não compartilha as notificações", zh: "Windows 未提供通知", es: "Windows no comparte las notificaciones", de: "Windows gibt keine Benachrichtigungen weiter", fr: "Windows ne partage pas les notifications", tr: "Windows bildirimleri paylaşmıyor", tw: "Windows 未提供通知") };
                text(dc, msg, r(16, NOTE_Y + 72, w - 16, NOTE_Y + 100), pal().dim, DT_CENTER);
            }
        }
}

pub(super) unsafe fn paint_wifi(dc: HDC, k: Kind, w: i32, f_txt: HFONT, f_small: HFONT, f_glyph: HFONT, f_title: HFONT, f_semi: HFONT, f_gs: HFONT) {
    let card = card();
    let over = OVER.get();
    let hot = |a: Act| over == Some(a);
    let g = |a: Act, rc: RECT, from: u32, to: u32, rad: i32| glow(dc, rc.top * 4096 + rc.left + 1_000_000, hot(a), rc, from, to, rad);
        let on = NETS.with_borrow(|n| !n.is_empty()) || WIFI.get() >= 0;
        let state = net();
        // header: the title, and a status line only when it says something the list does not
        let note = NOTE.with_borrow(|n| n.clone());
        let sub = if !note.is_empty() {
            Some((note, pal().dim))
        } else if !NET_READY.get() {
            None
        } else if NO_ACCESS.get() {
            Some((t!("Список сетей: включите геолокацию в Windows", "Turn on Windows location to see networks", ja: "一覧には Windows の位置情報が必要です", pt: "Ative a localização para ver as redes", zh: "请开启 Windows 定位以查看网络", es: "Activa la ubicación de Windows para ver las redes", de: "Standort in Windows aktivieren, um Netzwerke zu sehen", fr: "Activez la localisation Windows pour voir les réseaux", tr: "Ağları görmek için Windows konum hizmetini aç", tw: "請開啟 Windows 定位以檢視網路").into(), pal().dim))
        } else {
            match state {
                Link::Wifi(_) => None,
                Link::NoInternet(_) => Some((t!("Подключено, но интернета нет", "Connected, no internet", ja: "接続済み、インターネットなし", pt: "Conectado, sem internet", zh: "已连接，无 Internet", es: "Conectado, sin internet", de: "Verbunden, kein Internet", fr: "Connecté, sans accès à Internet", tr: "Bağlı, internet yok", tw: "已連線，沒有網際網路").to_string(), WARN)),
                Link::Cable => Some((t!("Интернет по кабелю", "Online over a cable", ja: "有線でオンライン", pt: "Online por cabo", zh: "有线联网", es: "En línea por cable", de: "Online über Kabel", fr: "Connecté par câble", tr: "Kablolu bağlantı çevrimiçi", tw: "有線網路連線").into(), pal().dim)),
                Link::Offline if on => Some((t!("Не подключено", "Not connected", ja: "未接続", pt: "Não conectado", zh: "未连接", es: "No conectado", de: "Nicht verbunden", fr: "Non connecté", tr: "Bağlı değil", tw: "未連線").into(), pal().dim)),
                Link::Offline => Some((t!("Выключен", "Turned off", ja: "オフ", pt: "Desligado", zh: "已关闭", es: "Apagado", de: "Ausgeschaltet", fr: "Désactivé", tr: "Kapatıldı", tw: "已關閉").into(), pal().dim)),
            }
        };
        SelectObject(dc, f_title);
        match &sub {
            Some((s, c)) => {
                text(dc, "Wi‑Fi", r(18, 13, w - 100, 33), pal().text, DT_LEFT);
                SelectObject(dc, f_small);
                text(dc, s, r(18, 33, w - 100, 51), *c, DT_LEFT);
            }
            None => text(dc, "Wi‑Fi", r(18, 18, w - 100, 42), pal().text, DT_LEFT),
        }
        // refresh: the arrow turns while Windows looks for networks
        if on {
            let b = r(w - 96, 14, w - 64, 46);
            g(Act::WifiScan, b, card, mix(card, pal().text, 0.1), sc(32));
            let since = now_ms().saturating_sub(SCAN_SPIN.get());
            if since < SCAN_MS {
                spinner(dc, b, pal().accent, (since % 900) as f32 * 0.4);
                BUSY.set(true);
            } else {
                SelectObject(dc, f_glyph);
                text(dc, "\u{E72C}", b, pal().text, DT_CENTER);
            }
        }
        // switch: the track fades to the accent, a white knob glides across
        let sw = r(w - 58, 18, w - 16, 42);
        let ts = ease(hv(1_500_000, on));
        let swh = sw.bottom - sw.top;
        fill(dc, sw, mix(mix(card, pal().text, 0.18), pal().accent, ts), swh);
        let kr = swh / 2 - sc(2);
        let kx = sw.left + swh / 2 + ((sw.right - sw.left - swh) as f32 * ts) as i32;
        let ky = (sw.top + sw.bottom) / 2;
        fill(dc, RECT { left: kx - kr, top: ky - kr, right: kx + kr, bottom: ky + kr }, rgb(255, 255, 255), 2 * kr);
        let rs = rects(k);
        let pass = PASS.with_borrow(|p| p.clone());
        if let Some((i, p)) = pass {
            let name = NETS.with_borrow(|n| n.get(i).map(|n| n.ssid.clone()).unwrap_or_default());
            SelectObject(dc, f_txt);
            text(dc, &tf!("Пароль для «{name}»", "Password for “{name}”", ja: "「{name}」のパスワード", pt: "Senha de “{name}”", zh: "“{name}”的密码", es: "Contraseña para «{name}»", de: "Kennwort für „{name}“", fr: "Mot de passe de « {name} »", tr: "\"{name}\" parolası", tw: "「{name}」的密碼"), r(18, 62, w - 18, 84), pal().text, DT_LEFT);
            fill(dc, r(16, 90, w - 16, 128), pal().accent, sc(10));
            fill(dc, r(18, 92, w - 18, 126), card, sc(8));
            let dots = "•".repeat(p.chars().count());
            text(dc, &dots, r(30, 90, w - 30, 128), pal().text, DT_LEFT);
            // a blinking caret after the dots
            if (now_ms() / 530).is_multiple_of(2) {
                let mut tr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                let wd = wide(&dots);
                DrawTextW(dc, wd.as_ptr(), -1, &mut tr, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
                let cx = sc(30) + tr.right - tr.left + sc(2);
                fill(dc, RECT { left: cx, top: sc(100), right: cx + sc(2), bottom: sc(118) }, pal().accent, 0);
            }
            BUSY.set(true);
            SelectObject(dc, f_small);
            text(dc, t!("Enter — подключиться · Esc — отмена", "Enter — connect · Esc — cancel", ja: "Enter — 接続 · Esc — キャンセル", pt: "Enter — conectar · Esc — cancelar", zh: "Enter — 连接 · Esc — 取消", es: "Enter — conectar · Esc — cancelar", de: "Enter — verbinden · Esc — abbrechen", fr: "Entrée — connecter · Échap — annuler", tr: "Enter - bağlan · Esc - iptal", tw: "Enter — 連線 · Esc — 取消"), r(18, 136, w - 18, 156), pal().dim, DT_LEFT);
        } else {
            let (rows, label, _) = wifi_rows();
            let conn = CONN.with_borrow(|c| c.as_ref().map(|c| (c.q, c.phy, c.rx, c.tx)));
            let joining = CONNECTING.with_borrow(|c| c.as_ref().map(|c| c.0.clone()));
            let age = now_ms().saturating_sub(T0.get()) as f32;
            let now = now_ms();
            NETS.with_borrow(|nets| {
                if nets.is_empty() {
                    SelectObject(dc, f_txt);
                    let label = if !NET_READY.get() {
                        t!("Поиск сетей…", "Looking for networks…", ja: "ネットワークを検索中…", pt: "Procurando redes…", zh: "正在查找网络…")
                    } else if on {
                        t!("Рядом нет сетей", "No networks nearby", ja: "近くにネットワークがありません", pt: "Nenhuma rede por perto", zh: "附近没有网络", es: "No hay redes cerca", de: "Keine Netzwerke in der Nähe", fr: "Aucun réseau à proximité", tr: "Yakında ağ yok", tw: "附近沒有網路")
                    } else {
                        t!("Включите Wi‑Fi, чтобы увидеть сети", "Turn Wi‑Fi on to see networks", ja: "ネットワークを表示するには Wi‑Fi をオンにしてください", pt: "Ative o Wi‑Fi para ver as redes", zh: "开启 Wi‑Fi 以查看网络", es: "Activa el Wi‑Fi para ver las redes", de: "Wi‑Fi einschalten, um Netzwerke zu sehen", fr: "Activez le Wi‑Fi pour voir les réseaux", tr: "Ağları görmek için Wi-Fi'yi aç", tw: "開啟 Wi‑Fi 以檢視網路")
                    };
                    text(dc, label, r(18, 70, w - 18, 110), pal().dim, DT_LEFT);
                }
                if let Some(ly) = label {
                    SelectObject(dc, f_small);
                    text(dc, t!("Другие сети", "Other networks", ja: "その他のネットワーク", pt: "Outras redes", zh: "其他网络", es: "Otras redes", de: "Weitere Netzwerke", fr: "Autres réseaux", tr: "Diğer ağlar", tw: "其他網路"), r(20, ly + 2, w - 16, ly + 22), pal().dim, DT_LEFT);
                }
                // the connected network on its own card, the others together on one, split by hairlines
                let others: Vec<usize> = (0..nets.len()).filter(|&i| !nets[i].connected).collect();
                if let (Some(&a), Some(&b)) = (others.first(), others.last()) {
                    surface(dc, r(12, rows[a].0, w - 12, rows[b].1), card, sc(14));
                }
                for (i, n) in nets.iter().enumerate() {
                    let rc = rs[i].0;
                    // rows fade in one after another when the panel opens
                    let t = ease(((age - 40.0 * i as f32) / 220.0).clamp(0.0, 1.0));
                    if t < 1.0 {
                        BUSY.set(true);
                    }
                    let ink = |c: u32| mix(card, c, t);
                    let busy = joining.as_deref() == Some(n.ssid.as_str());
                    if n.connected {
                        surface(dc, rc, card, sc(14));
                    } else if others.last() != Some(&i) {
                        fill(dc, RECT { left: rc.left + sc(48), top: rc.bottom - 1, right: rc.right - sc(14), bottom: rc.bottom }, mix(card, pal().text, 0.08), 0);
                    }
                    let open = hot(Act::Net(i)) || (n.connected && hot(Act::NetOff));
                    g(Act::Net(i), RECT { left: rc.left + sc(4), top: rc.top + sc(4), right: rc.right - sc(4), bottom: rc.bottom - sc(4) }, card, mix(card, pal().text, 0.045), sc(10));
                    // signal arcs; while joining they sweep up one after another
                    let lit = if busy { BUSY.set(true); (now / 230 % 4) as i32 } else { arcs_lit(n.q) };
                    let online = !matches!(state, Link::NoInternet(_));
                    let cy = (rc.top + rc.bottom) / 2;
                    let arc = if n.connected || busy { pal().accent } else { pal().text };
                    wifi_glyph(dc, rc.left + sc(26), cy - sc(1), sc(16), lit, ink(arc), ink(mix(pal().dim, card, 0.55)), if n.connected && !online { 2 } else { 0 });
                    let saved = n.profile.is_some();
                    let (sub, sub_c) = if busy {
                        (format!("{}{}", t!("Подключение", "Connecting", ja: "接続中", pt: "Conectando", zh: "正在连接", es: "Conectando", de: "Verbindung wird hergestellt", fr: "Connexion en cours", tr: "Bağlanıyor", tw: "正在連線"), &"...."[..(now / 400 % 4) as usize]), pal().accent)
                    } else if n.connected {
                        let q = conn.map(|c| c.0).unwrap_or(n.q);
                        match conn {
                            _ if !online => (t!("Подключено, без интернета", "Connected, no internet", ja: "接続済み、インターネットなし", pt: "Conectado, sem internet", zh: "已连接，无 Internet", es: "Conectado, sin internet", de: "Verbunden, kein Internet", fr: "Connecté, sans accès à Internet", tr: "Bağlı, internet yok", tw: "已連線，沒有網際網路").into(), WARN),
                            // under the pointer the line shows the link details instead
                            Some((_, _, rx, tx)) if open => (format!("↓{rx} ↑{tx} {} · {}", t!("Мбит/с", "Mbps", ja: "Mbps", pt: "Mbps", zh: "Mbps", de: "Mbit/s", fr: "Mbit/s"), auth_name(n.auth)), pal().dim),
                            Some((_, phy, ..)) => (format!("{} · {phy} · {q}%", t!("Подключено", "Connected", ja: "接続済み", pt: "Conectado", zh: "已连接", es: "Conectado", de: "Verbunden", fr: "Connecté", tr: "Bağlı", tw: "已連線")), pal().dim),
                            None => (format!("{} · {q}%", t!("Подключено", "Connected", ja: "接続済み", pt: "Conectado", zh: "已连接", es: "Conectado", de: "Verbunden", fr: "Connecté", tr: "Bağlı", tw: "已連線")), pal().dim),
                        }
                    } else if !n.secure {
                        (t!("Открытая сеть", "Open network", ja: "オープン ネットワーク", pt: "Rede aberta", zh: "开放网络", es: "Red abierta", de: "Offenes Netzwerk", fr: "Réseau ouvert", tr: "Açık ağ", tw: "開放式網路").into(), WARN)
                    } else if saved {
                        (t!("Сохранена", "Saved", ja: "保存済み", pt: "Salva", zh: "已保存", es: "Guardada", de: "Gespeichert", fr: "Enregistré", tr: "Kaydedildi", tw: "已儲存").into(), pal().dim)
                    } else {
                        (String::new(), pal().dim)
                    };
                    let right = rc.right - sc(118);
                    SelectObject(dc, if n.connected { f_semi } else { f_txt });
                    if sub.is_empty() {
                        text(dc, &n.ssid, RECT { left: rc.left + sc(48), right, ..rc }, ink(pal().text), DT_LEFT);
                    } else {
                        text(dc, &n.ssid, RECT { left: rc.left + sc(48), top: cy - sc(19), right, bottom: cy + sc(1) }, ink(pal().text), DT_LEFT);
                        SelectObject(dc, f_small);
                        text(dc, &sub, RECT { left: rc.left + sc(48), top: cy, right, bottom: cy + sc(18) }, ink(sub_c), DT_LEFT);
                    }
                    if busy {
                        // an indeterminate bar sliding along the row's bottom edge
                        let (l, rr) = (rc.left + sc(48), rc.right - sc(16));
                        let span = rr - l;
                        let p = (now % 1300) as f32 / 1300.0;
                        let a = l + ((span as f32) * (ease(p) * 1.3 - 0.3)) as i32;
                        let b = a + span * 3 / 10;
                        fill(dc, RECT { left: l, top: rc.bottom - sc(5), right: rr, bottom: rc.bottom - sc(3) }, mix(card, pal().accent, 0.18), sc(2));
                        fill(dc, RECT { left: a.max(l), top: rc.bottom - sc(5), right: b.min(rr), bottom: rc.bottom - sc(3) }, pal().accent, sc(2));
                    }
                    if n.connected {
                        if open {
                            if let Some(&(ob, _)) = rs.iter().find(|(_, a)| *a == Act::NetOff) {
                                g(Act::NetOff, ob, card, mix(card, BAD, 0.14), ob.bottom - ob.top);
                                SelectObject(dc, f_semi);
                                text(dc, t!("Отключиться", "Disconnect", ja: "切断", pt: "Desconectar", zh: "断开连接", es: "Desconectar", de: "Trennen", fr: "Déconnecter", tr: "Bağlantıyı kes", tw: "中斷連線"), ob, if hot(Act::NetOff) { BAD } else { pal().dim }, DT_CENTER);
                            }
                        } else {
                            SelectObject(dc, f_glyph);
                            text(dc, "\u{E73E}", RECT { left: rc.right - sc(44), right: rc.right - sc(14), ..rc }, ink(pal().accent), DT_CENTER); // check mark
                        }
                    } else if open && !busy {
                        SelectObject(dc, f_semi);
                        let action = if saved || !n.secure { t!("Подключить", "Connect", ja: "接続", pt: "Conectar", zh: "连接", es: "Conectar", de: "Verbinden", fr: "Connecter", tr: "Bağlan", tw: "連線") } else { t!("Ввести пароль", "Enter password", ja: "パスワードを入力", pt: "Digite a senha", zh: "输入密码", es: "Escribe la contraseña", de: "Kennwort eingeben", fr: "Saisissez le mot de passe", tr: "Parolayı gir", tw: "輸入密碼") };
                        text(dc, action, RECT { left: rc.right - sc(130), right: rc.right - sc(16), ..rc }, pal().accent, DT_RIGHT);
                    } else if n.secure && !busy {
                        SelectObject(dc, f_gs);
                        text(dc, "\u{E72E}", RECT { left: rc.right - sc(42), right: rc.right - sc(14), ..rc }, ink(mix(pal().dim, card, 0.35)), DT_CENTER); // lock
                    }
                }
            });
        }
        if let Some(&(lr, la)) = rs.iter().find(|(_, a)| matches!(a, Act::Settings(_))) {
            g(la, lr, pal().bg, mix(pal().bg, pal().text, 0.05), sc(10));
            SelectObject(dc, f_txt);
            text(dc, t!("Параметры сети", "Network settings", ja: "ネットワーク設定", pt: "Configurações de rede", zh: "网络设置", es: "Configuración de red", de: "Netzwerkeinstellungen", fr: "Paramètres réseau", tr: "Ağ ayarları", tw: "網路設定"), RECT { left: lr.left + sc(8), ..lr }, pal().accent, DT_LEFT);
            SelectObject(dc, f_gs);
            text(dc, "\u{E76C}", RECT { left: lr.right - sc(34), ..lr }, pal().dim, DT_CENTER); // chevron right
        }
        if let Some(&(vr, va)) = rs.iter().find(|(_, a)| matches!(a, Act::Settings("ms-settings:network-vpn"))) {
            g(va, vr, pal().bg, mix(pal().bg, pal().text, 0.05), sc(10));
            SelectObject(dc, f_txt);
            text(dc, "VPN", vr, pal().accent, DT_CENTER);
        }
        // the right-click menu unfolds downward from where it was opened
        if let Some((ssid, mx, my, t0)) = CTX.with_borrow(|c| c.clone()) {
            let items = ctx_items(&ssid);
            let t = ease((now_ms().saturating_sub(t0) as f32 / 150.0).min(1.0));
            if t < 1.0 {
                BUSY.set(true);
            }
            let full = sc(12 + CTX_ROW * items.len() as i32);
            let mr = RECT { left: mx, top: my, right: mx + sc(CTX_W), bottom: my + (full as f32 * (0.4 + 0.6 * t)) as i32 };
            fill(dc, RECT { left: mr.left - 1, top: mr.top + sc(2), right: mr.right + 1, bottom: mr.bottom + sc(4) }, mix(pal().bg, 0, if style().light() { 0.12 } else { 0.5 }), sc(14));
            surface(dc, mr, card, sc(12));
            for ((ir, a), (label, what)) in ctx_rects().iter().zip(&items) {
                if ir.bottom > mr.bottom - sc(4) {
                    break; // still unfolding
                }
                g(*a, *ir, card, if *what == 2 { mix(card, BAD, 0.12) } else { mix(card, pal().text, 0.06) }, sc(8));
                SelectObject(dc, f_txt);
                text(dc, label, RECT { left: ir.left + sc(12), ..*ir }, if *what == 2 { BAD } else { pal().text }, DT_LEFT);
            }
        }
}

pub(super) unsafe fn paint_menu(dc: HDC, k: Kind, w: i32, f_txt: HFONT, f_small: HFONT, f_glyph: HFONT, f_title: HFONT, f_semi: HFONT, f_gs: HFONT) {
    let over = OVER.get();
    let hot = |a: Act| over == Some(a);
    let g = |a: Act, rc: RECT, from: u32, to: u32, rad: i32| glow(dc, rc.top * 4096 + rc.left + 1_000_000, hot(a), rc, from, to, rad);
        // header: the app's icon on an accent-tinted tile, its name, and what is open
        MHEAD.with_borrow(|hd| {
            if let Some((ic, glyph, title, sub)) = hd.as_ref().filter(|_| crate::mac()) {
                if MHEAD_ACT.with_borrow(|a| a.is_some()) {
                    g(Act::MenuHead, menu_head_rect(w), pal().bg, pal().hover, sc(8));
                }
                // the app's icon on the glass, its name and what is open; a hairline under them
                if !ic.is_null() {
                    crate::mac::draw_icon(dc, *ic, sc(14) as f32, sc(9) as f32, sc(32) as f32, 0.0);
                } else {
                    SelectObject(dc, f_glyph);
                    text(dc, glyph, r(14, 9, 46, 41), pal().accent, DT_CENTER);
                }
                SelectObject(dc, f_semi);
                text(dc, title, r(56, 8, w - 14, 27), pal().text, DT_LEFT);
                SelectObject(dc, f_small);
                text(dc, sub, r(56, 26, w - 14, 43), pal().dim, DT_LEFT);
                fill(dc, r(12, mhead_h() + 4, w - 12, mhead_h() + 5), crate::mac::hair(), 0);
            } else if let Some((ic, glyph, title, sub)) = hd {
                if MHEAD_ACT.with_borrow(|a| a.is_some()) {
                    g(Act::MenuHead, menu_head_rect(w), pal().bg, pal().hover, sc(8));
                }
                let tile = r(14, 12, 48, 46);
                fill(dc, tile, mix(pal().bg, pal().accent, 0.16), sc(10));
                if !ic.is_null() {
                    DrawIconEx(dc, tile.left + sc(5), tile.top + sc(5), *ic, sc(24), sc(24), 0, null_mut(), DI_NORMAL);
                } else {
                    SelectObject(dc, f_glyph); // no app icon (Style, Language): the menu's own symbol
                    text(dc, glyph, tile, pal().accent, DT_CENTER);
                }
                SelectObject(dc, f_title);
                text(dc, title, r(60, 10, w - 14, 32), pal().text, DT_LEFT);
                SelectObject(dc, f_small);
                text(dc, sub, r(60, 30, w - 14, 48), pal().dim, DT_LEFT);
                fill(dc, r(12, mhead_h() + 4, w - 12, mhead_h() + 5), pal().line, 0);
            }
        });
        let rs = rects(k);
        if crate::mac() {
            mac_menu_rows(dc, &rs, &hot, [f_txt, f_small, f_gs]);
        }
        MITEMS.with_borrow(|items| {
            for (rc, a) in rs.iter().filter(|_| !crate::mac()) {
                let Act::Menu(i) = *a else { continue };
                let it = &items[i as usize];
                if it.sep {
                    fill(dc, RECT { left: rc.left + sc(6), top: rc.top - sc(5), right: rc.right - sc(6), bottom: rc.top - sc(5) + 1 }, pal().line, 0);
                }
                let col = if it.danger { BAD } else { pal().text };
                // the row stays lit while the pointer is on its ×
                let lit = hot(*a) || hot(Act::MenuClose(i));
                glow(dc, rc.top * 4096 + rc.left + 1_000_000, lit, *rc, pal().bg, if it.danger { mix(pal().bg, BAD, 0.22) } else { pal().hover }, sc(8));
                // plain text rows: a window's own icon is the only picture; the current choice gets an accent dot
                let mut lx = rc.left + sc(14);
                if !it.icon.is_null() {
                    DrawIconEx(dc, lx, (rc.top + rc.bottom) / 2 - sc(8), it.icon, sc(16), sc(16), 0, null_mut(), DI_NORMAL);
                    lx += sc(26);
                }
                let mut rx = rc.right - sc(14);
                if let Some(&(xr, xa)) = rs.iter().find(|(_, b)| *b == Act::MenuClose(i)) {
                    if lit {
                        g(xa, xr, pal().hover, mix(pal().hover, BAD, 0.3), sc(6));
                        SelectObject(dc, f_gs);
                        text(dc, "\u{E711}", xr, if hot(xa) { BAD } else { pal().dim }, DT_CENTER);
                    }
                    rx = xr.left - sc(6);
                }
                if it.on {
                    let (cy, d) = ((rc.top + rc.bottom) / 2, sc(4));
                    fill(dc, RECT { left: rx - 2 * d, top: cy - d, right: rx, bottom: cy + d }, pal().accent, 2 * d);
                    rx -= sc(18);
                }
                SelectObject(dc, f_small);
                if !it.hint.is_empty() {
                    text(dc, &it.hint, RECT { left: lx, right: rx, ..*rc }, mix(pal().dim, pal().bg, 0.25), DT_RIGHT);
                }
                SelectObject(dc, f_txt);
                text(dc, &it.label, RECT { left: lx, right: rx - match it.hint.chars().count() { 0 => 0, 1..=2 => sc(20), _ => sc(96) }, ..*rc }, if it.on { pal().accent } else { col }, DT_LEFT);
            }
        });
}

pub(super) unsafe fn paint_start(dc: HDC, k: Kind, w: i32, h: i32, f_txt: HFONT, f_small: HFONT, f_glyph: HFONT) {
    let card = card();
    let over = OVER.get();
    let hot = |a: Act| over == Some(a);
    let g = |a: Act, rc: RECT, from: u32, to: u32, rad: i32| glow(dc, rc.top * 4096 + rc.left + 1_000_000, hot(a), rc, from, to, rad);
        surface(dc, r(20, 20, w - 20, 56), card, sc(36));
        SelectObject(dc, f_glyph);
        text(dc, "\u{E721}", r(28, 20, 56, 56), pal().dim, DT_CENTER);
        SelectObject(dc, f_txt);
        let q = QUERY.with_borrow(|q| q.clone());
        if q.is_empty() {
            text(dc, t!("Введите для поиска", "Type to search apps", ja: "アプリを検索", pt: "Digite para pesquisar apps", zh: "输入以搜索应用", es: "Escribe para buscar aplicaciones", de: "Zum Suchen nach Apps tippen", fr: "Saisissez du texte pour rechercher des applications", tr: "Uygulama aramak için yaz", tw: "輸入以搜尋應用程式"), r(64, 20, w - 64, 56), pal().dim, DT_LEFT);
        } else {
            text(dc, &q, r(64, 20, w - 64, 56), if SELALL.get() { pal().accent } else { pal().text }, DT_LEFT);
        }
        // a still caret: shows where the typing goes (#235)
        let mut tr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        if !q.is_empty() {
            DrawTextW(dc, wide(&q).as_ptr(), -1, &mut tr, DT_SINGLELINE | DT_NOPREFIX | DT_CALCRECT);
        }
        let cx = (sc(64) + tr.right).min(sc(w - 64)) + sc(1);
        fill(dc, RECT { left: cx, top: sc(28), right: cx + sc(1).max(1), bottom: sc(48) }, pal().accent, 0);
        if let Some((kr, ka)) = rects(k).into_iter().find(|(_, a)| *a == Act::Keyboard) {
            g(ka, kr, card, mix(card, pal().text, 0.1), sc(14));
            SelectObject(dc, f_glyph);
            text(dc, "\u{E765}", kr, if hot(ka) { pal().text } else { pal().dim }, DT_CENTER); // keyboard
            SelectObject(dc, f_txt);
        }
        if let Some((sr, sa)) = rects(k).into_iter().find(|(_, a)| *a == Act::Store) {
            let tint = mix(card, pal().accent, 0.16);
            g(sa, sr, tint, mix(tint, pal().accent, 0.12), sc(12));
            fill(dc, RECT { left: sr.left, top: sr.top + sc(12), right: sr.left + sc(3), bottom: sr.bottom - sc(12) }, pal().accent, sc(3));
            SelectObject(dc, f_glyph);
            text(dc, "\u{E719}", RECT { left: sr.left + sc(14), right: sr.left + sc(46), ..sr }, pal().accent, DT_CENTER); // shopping bag
            SelectObject(dc, f_txt);
            text(dc, t!("Магазин модов", "Mod store", ja: "MOD ストア", pt: "Loja de mods", zh: "模组商店", es: "Tienda de mods", de: "Mod-Store", fr: "Boutique de mods", tr: "Mod mağazası", tw: "模組商店"), RECT { left: sr.left + sc(56), top: sr.top + sc(6), right: sr.right - sc(40), bottom: sr.top + sc(28) }, pal().text, DT_LEFT);
            SelectObject(dc, f_small);
            text(dc, t!("Фишки от сообщества, проверенные модератором", "Features from the community, checked by a moderator", ja: "コミュニティ製の機能、モデレーター確認済み", pt: "Recursos da comunidade, verificados por um moderador", zh: "社区制作的功能，经审核员审核", es: "Funciones de la comunidad, revisadas por un moderador", de: "Funktionen aus der Community, von einem Moderator geprüft", fr: "Fonctionnalités proposées par la communauté et vérifiées par un modérateur", tr: "Topluluk özellikleri, moderatör kontrolünden geçmiş", tw: "社群製作的功能，經審核員審查"), RECT { left: sr.left + sc(56), top: sr.top + sc(27), right: sr.right - sc(40), bottom: sr.bottom - sc(6) }, pal().dim, DT_LEFT);
            SelectObject(dc, f_txt);
            text(dc, "›", RECT { left: sr.right - sc(36), right: sr.right - sc(12), ..sr }, pal().dim, DT_CENTER);
        }
        let f = filtered();
        if f.is_empty() {
            if q.is_empty() {
                text(dc, t!("Здесь пока пусто", "Nothing here yet", ja: "まだ何もありません", pt: "Nada aqui ainda", zh: "这里还什么都没有", es: "Todavía no hay nada aquí", de: "Hier ist noch nichts", fr: "Rien pour le moment", tr: "Şimdilik burada bir şey yok", tw: "這裡還沒有任何項目"), r(24, list_y(), w - 24, list_y() + 30), pal().text, DT_LEFT);
                text(dc, t!("Перетащите приложение или файл на кнопку «Пуск», чтобы добавить", "Drag an app or file onto the Start button to add it", ja: "スタート ボタンにアプリやファイルをドラッグして追加します", pt: "Arraste um app ou arquivo para o botão Iniciar para adicionar", zh: "把应用或文件拖到“开始”按钮即可添加", es: "Arrastra una aplicación o un archivo al botón Inicio para agregarlo", de: "Ziehen Sie eine App oder Datei auf die Start-Schaltfläche, um sie hinzuzufügen", fr: "Faites glisser une application ou un fichier sur le bouton Démarrer pour l’ajouter", tr: "Eklemek için bir uygulamayı veya dosyayı Başlat düğmesine sürükle", tw: "將應用程式或檔案拖曳到「開始」按鈕即可新增"), r(24, list_y() + 30, w - 24, list_y() + 58), pal().dim, DT_LEFT);
                text(dc, t!("Или найдите приложение и добавьте его из меню по правой кнопке", "Or search an app and right-click it → Add to Start", ja: "またはアプリを検索し、右クリックして「スタートに追加」を選びます", pt: "Ou pesquise um app e use o menu do botão direito → Adicionar ao Iniciar", zh: "或者搜索应用，右键点击 → 添加到开始菜单", es: "O busca una aplicación y haz clic derecho → Agregar a Inicio", de: "Oder suchen Sie eine App und klicken Sie mit der rechten Maustaste darauf → Zu Start hinzufügen", fr: "Ou recherchez une application et faites un clic droit dessus → Ajouter à Démarrer", tr: "Ya da uygulamayı ara ve sağ tıkla → Başlat'a ekle", tw: "或搜尋應用程式並按一下右鍵 → 新增至「開始」"), r(24, list_y() + 58, w - 24, list_y() + 86), pal().dim, DT_LEFT);
            } else {
                text(dc, t!("Приложения не найдены", "No apps found", ja: "アプリが見つかりません", pt: "Nenhum app encontrado", zh: "未找到应用", es: "No se encontraron aplicaciones", de: "Keine Apps gefunden", fr: "Aucune application trouvée", tr: "Uygulama bulunamadı", tw: "找不到應用程式"), r(24, list_y(), w - 24, list_y() + 40), pal().dim, DT_LEFT);
            }
        }
        let rs = rects(k);
        let apps = APPS.lock().unwrap();
        for (rc, a) in &rs {
            match *a {
                Act::App(i) => {
                    // the list is reloaded on a background thread: an index from a moment ago may be gone
                    let Some(app) = f.get(i).and_then(|&ai| apps.get(ai)) else { continue };
                    // the row that was just pinned pulses in the accent colour for a moment
                    let pulse = JUST.with_borrow(|j| {
                        let age = now_ms().saturating_sub(j.1) as f32 / 1200.0;
                        if age < 1.0 && !j.0.is_empty() && app.path == wide(&j.0) { (1.0 - age) * (1.0 - age) } else { 0.0 }
                    });
                    let sel = i == SEL.get(); // what Enter opens
                    if pulse > 0.0 || sel {
                        BUSY.set(BUSY.get() || pulse > 0.0);
                        fill(dc, *rc, mix(if sel { mix(pal().bg, pal().accent, 0.14) } else { pal().bg }, pal().accent, 0.45 * pulse), sc(8));
                    }
                    g(*a, *rc, if sel { mix(pal().bg, pal().accent, 0.14) } else { pal().bg }, if sel { mix(pal().hover, pal().accent, 0.18) } else { pal().hover }, sc(8));
                    let tile = grid(); // icon on top, the name under it
                    if sel && !tile {
                        fill(dc, RECT { left: rc.left, top: rc.top + sc(10), right: rc.left + sc(3), bottom: rc.bottom - sc(10) }, pal().accent, sc(3));
                    }
                    let px = icon_px();
                    let folder = app.path_str.strip_prefix(GROUP);
                    if folder.is_some() {
                        SelectObject(dc, f_glyph);
                        let at = if tile { RECT { top: rc.top + sc(8), bottom: rc.top + sc(16) + px, ..*rc } } else { RECT { left: rc.left + sc(8), right: rc.left + sc(44), ..*rc } };
                        text(dc, if folder == Some(OPEN_GROUP.lock().unwrap().as_str()) { "\u{E70D}" } else { "\u{E8B7}" }, at, pal().accent, DT_CENTER);
                        SelectObject(dc, f_txt);
                    } else {
                        // Never extract icons synchronously in WM_PAINT: queue missing ones to the background worker.
                        let ic = ICONS.with_borrow_mut(|m| {
                            if let Some(&ic) = m.get(&app.path) {
                                // a load that came back empty is retried once (a transient shell failure must not
                                // leave the row blank for the rest of the session)
                                if ic.is_null() && ICON_RETRY.with_borrow_mut(|r| r.insert(app.path.clone())) {
                                    enqueue_icon(app.path.clone(), px);
                                }
                                ic
                            } else {
                                m.insert(app.path.clone(), null_mut());
                                enqueue_icon(app.path.clone(), px);
                                null_mut()
                            }
                        });
                        if !ic.is_null() {
                            let (ix, iy) = if tile { ((rc.left + rc.right - px) / 2, rc.top + sc(12)) } else { (rc.left + sc(13), (rc.top + rc.bottom - px) / 2) };
                            DrawIconEx(dc, ix, iy, ic, px, px, 0, null_mut(), DI_NORMAL); // at its loaded size: no stretching
                        }
                    }
                    if tile {
                        SelectObject(dc, f_small);
                        text(dc, &app.name, RECT { left: rc.left + sc(4), top: rc.top + sc(16) + px, right: rc.right - sc(4), bottom: rc.bottom - sc(4) }, pal().text, DT_CENTER);
                        SelectObject(dc, f_txt);
                        continue;
                    }
                    text(dc, &app.name, RECT { left: rc.left + sc(52), top: rc.top, right: rc.right - sc(110), bottom: rc.bottom }, pal().text, DT_LEFT);
                    SelectObject(dc, f_small);
                    let kind = if sel && !q.is_empty() { "Enter ↵" } else if app.is_store { t!("Приложение", "App", ja: "アプリ", pt: "App", zh: "应用", es: "Aplicación", fr: "Application", tr: "Uygulama", tw: "應用程式") } else { "" };
                    text(dc, kind, RECT { left: rc.right - sc(110), top: rc.top, right: rc.right - sc(14), bottom: rc.bottom }, pal().dim, DT_RIGHT);
                    SelectObject(dc, f_txt);
                }
                Act::Power(p) => {
                    let armed = CONFIRM.get() == p as i32;
                    glow(dc, rc.top * 4096 + rc.left + 1_000_000, armed || hot(*a), *rc, pal().bg, if armed { BAD } else { pal().hover }, sc(8));
                    SelectObject(dc, f_glyph);
                    text(dc, power_face(p).0, *rc, pal().text, DT_CENTER);
                }
                _ => {}
            }
        }
        SelectObject(dc, f_small);
        let note = NOTE.with_borrow(|n| n.clone());
        let hint = if let Some(Act::Power(p)) = over {
            match p {
                0 => t!("Блокировка", "Lock", ja: "ロック", pt: "Bloquear", zh: "锁屏", es: "Bloquear", de: "Sperren", fr: "Verrouiller", tr: "Kilitle", tw: "鎖定"),
                1 => t!("Сон", "Sleep", ja: "スリープ", pt: "Suspender", zh: "睡眠", es: "Suspender", de: "Energie sparen", fr: "Veille", tr: "Uyku", tw: "睡眠"),
                2 => t!("Перезагрузка", "Restart", ja: "再起動", pt: "Reiniciar", zh: "重启", es: "Reiniciar", de: "Neu starten", fr: "Redémarrer", tr: "Yeniden başlat", tw: "重新啟動"),
                _ => t!("Завершение работы", "Shut down", ja: "シャットダウン", pt: "Desligar", zh: "关机", es: "Apagar", de: "Herunterfahren", fr: "Arrêter", tr: "Kapat", tw: "關機"),
            }.to_string()
        } else { match CONFIRM.get() {
            2 => t!("Нажмите ещё раз для перезагрузки", "Click again to restart", ja: "もう一度クリックで再起動", pt: "Clique de novo para reiniciar", zh: "再次点击以重启", es: "Haz clic de nuevo para reiniciar", de: "Zum Neustart erneut klicken", fr: "Cliquez à nouveau pour redémarrer", tr: "Yeniden başlatmak için tekrar tıkla", tw: "再按一下以重新啟動").to_string(),
            3 => t!("Нажмите ещё раз для выключения", "Click again to shut down", ja: "もう一度クリックでシャットダウン", pt: "Clique de novo para desligar", zh: "再次点击以关机", es: "Haz clic de nuevo para apagar", de: "Zum Herunterfahren erneut klicken", fr: "Cliquez à nouveau pour arrêter l’ordinateur", tr: "Kapatmak için tekrar tıkla", tw: "再按一下以關機").to_string(),
            _ if !note.is_empty() => note,
            _ => std::env::var("USERNAME").unwrap_or_default(),
        } };
        text(dc, &hint, r(24, h - 52, w - 16 - 44 * power_order().len() as i32 - 8, h - 12), pal().dim, DT_LEFT);
}
