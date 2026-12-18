//! topbar flyouts: the quick settings tiles, sliders and the media card.
//! (split out of fly.rs; shares its items through `super::*`).

use super::*;

pub(super) fn size(k: Kind) -> (i32, i32) {
    match k {
        Kind::Quick if crate::mac() => (QW, sl_top() + 44 * sliders() + Q_OUT + 6 + 60 + 10 + 36 + QM),
        Kind::Quick => (360, sl_top() + 44 * sliders() + OUTPUT_H + 12 + (MEDIA_H - 8) + 12 + 48),
        Kind::Cal => (330, CAL_H + REM_H + NOTES_H),
        Kind::Wifi => (360, wifi_rows().2),
        Kind::Start => (start_w(), start_h()),
        Kind::Menu => (mw(), menu_rows().1),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct TileCaps {
    pub wifi: bool,
    pub bluetooth: bool,
    pub airplane: bool,
    pub hotspot: bool,
}

pub(super) fn tile_caps() -> TileCaps {
    TileCaps {
        wifi: crate::quick::has_wifi(),
        bluetooth: crate::quick::has_bluetooth(),
        airplane: crate::quick::has_airplane(),
        hotspot: crate::quick::has_hotspot(),
    }
}

/// Filters the saved 9-tile order down to the tiles supported by this PC's hardware.
pub(super) fn visible_order(order: [u8; TILES as usize], caps: TileCaps) -> Vec<u8> {
    order.into_iter().filter(|&id| match id {
        0 => caps.wifi,
        1 => caps.bluetooth,
        2 => caps.airplane,
        6 => caps.hotspot,
        _ => true,
    }).collect()
}

pub(super) fn visible_tiles() -> Vec<u8> {
    visible_order(order(), tile_caps())
}

pub(super) fn tile_rows_for(visible_count: usize) -> i32 {
    visible_count.div_ceil(3).max(1) as i32
}

/// Three quarters of a ring, starting at `angle` degrees, in the middle of `b`.
pub(super) unsafe fn spinner(dc: HDC, b: RECT, color: u32, angle: f32) {
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let mut pen: *mut GpPen = null_mut();
    GdipCreatePen1(0xFF00_0000 | (color & 255) << 16 | (color & 0xFF00) | (color >> 16 & 255), sc(2) as f32, UnitPixel, &mut pen);
    GdipSetPenStartCap(pen, LineCapRound);
    GdipSetPenEndCap(pen, LineCapRound);
    let d = sc(16) as f32;
    GdipDrawArc(g, pen, (b.left + b.right) as f32 / 2.0 - d / 2.0, (b.top + b.bottom) as f32 / 2.0 - d / 2.0, d, d, angle, 270.0);
    GdipDeletePen(pen);
    GdipDeleteGraphics(g);
}

pub(super) fn order_file() -> std::path::PathBuf {
    // the glass style's panel has places of two kinds, so its order is its own
    std::path::PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(if crate::mac() { r"WinRust\tiles-oxid.txt" } else { r"WinRust\tiles.txt" })
}

// ---------- the Control Center of the glass style ----------
//
// Nine switches in two kinds of places. The first four are wide: an icon, the name and what it is set to (the Wi-Fi
// network), and an arrow to its list where it has one. The other five are round buttons with the name under them.
// Under them one slider a row, the player, and the battery beside the gear. Everything is a lighter patch of the
// same glass, never a solid slab. Any switch can be dragged to any place and takes that place's shape.
const QW: i32 = 408; // the panel's width
pub(super) const QM: i32 = 14; // its margin
const Q_WIDE: (i32, i32) = (186, 60); // room for "Mobile hotspot" beside the icon and the arrow
const Q_ROUND: (i32, i32) = (76, 80);
const Q_ROUND_Y: i32 = QM + 2 * (60 + 8) + 2;
const Q_OUT: i32 = 40; // the sound output's row under the volume slider
/// The order when nothing was moved: Wi-Fi, Bluetooth, the hotspot and airplane mode wide; then energy saver, night
/// light, accessibility, live captions and projecting.
const Q_ORDER: [u8; TILES as usize] = [0, 1, 6, 2, 4, 7, 3, 5, 8];

/// The sound output's capsule in the glass panel: `y` is the top of its row, right under the volume slider.
pub(super) fn out_row(w: i32, y: i32) -> RECT {
    r(QM, y + 2, w - QM, y + 2 + 32)
}

/// The first slider's row.
pub(super) fn sl_top() -> i32 {
    if crate::mac() { Q_ROUND_Y + Q_ROUND.1 + 6 } else { 16 + TILE_DY * tile_rows_for(visible_tiles().len()) + 4 }
}

/// Width and height of the tile in grid place `p`, unscaled.
pub(super) fn slot_size(p: usize) -> (i32, i32) {
    if !crate::mac() { (TILE_W, TILE_H) } else if p < 4 { Q_WIDE } else { Q_ROUND }
}

/// The grid place of a visible tile.
pub(super) fn place_of(id: u8) -> usize {
    visible_tiles().iter().position(|&x| x == id).unwrap_or(0)
}

/// The tile as it lies in the grid, scaled; `None` when hidden on this PC.
pub(super) fn tile_rect(id: u8) -> Option<RECT> {
    let p = visible_tiles().iter().position(|&x| x == id)?;
    let ((l, t), (w, h)) = (slot(p), slot_size(p));
    Some(r(l, t, l + w, t + h))
}

/// Where the arrow to a tile's list or settings page is, if it has one in this place.
pub(super) fn more_rect(id: u8) -> Option<(RECT, Act)> {
    let a = more(id)?;
    let p = visible_tiles().iter().position(|&x| x == id)?;
    let (l, t) = slot(p);
    if !crate::mac() {
        return Some((r(l + 66, t + 8, l + 96, t + 38), a));
    }
    (p < 4).then(|| (r(l + Q_WIDE.0 - 36, t + 15, l + Q_WIDE.0 - 6, t + 45), a))
}

/// The saved order; unknown and repeated ids are skipped and tiles it does not name follow in their usual order.
pub(super) fn parse_order(s: &str) -> [u8; TILES as usize] {
    order_from(s, std::array::from_fn(|i| i as u8))
}

/// As parse_order, the tiles the text does not name following in the order `rest`.
fn order_from(s: &str, rest: [u8; TILES as usize]) -> [u8; TILES as usize] {
    let mut v: Vec<u8> = vec![];
    for id in s.split_whitespace().filter_map(|w| w.parse().ok()).chain(rest) {
        if id < TILES && !v.contains(&id) {
            v.push(id);
        }
    }
    std::array::from_fn(|i| v[i])
}

/// The dragged tile takes the target's place; the ones in between move up.
pub(super) fn moved(mut o: [u8; TILES as usize], tile: u8, onto: u8) -> [u8; TILES as usize] {
    let at = |id: u8| o.iter().position(|&x| x == id);
    if let (Some(a), Some(b)) = (at(tile), at(onto)) {
        if a < b { o[a..=b].rotate_left(1) } else { o[b..=a].rotate_right(1) }
    }
    o
}

pub(super) fn order() -> [u8; TILES as usize] {
    ORDER.get().unwrap_or_else(|| {
        let saved = std::fs::read_to_string(order_file()).unwrap_or_default();
        let o = if crate::mac() { order_from(&saved, Q_ORDER) } else { parse_order(&saved) };
        ORDER.set(Some(o));
        o
    })
}

pub(super) fn set_order(o: [u8; TILES as usize]) {
    ORDER.set(Some(o));
    let f = order_file();
    let _ = f.parent().map(std::fs::create_dir_all);
    let _ = std::fs::write(f, o.map(|i| i.to_string()).join(" "));
}

/// Top left of grid place `p`, in unscaled pixels.
pub(super) fn slot(p: usize) -> (i32, i32) {
    if !crate::mac() {
        (16 + TILE_DX * (p % 3) as i32, 16 + TILE_DY * (p / 3) as i32)
    } else if p < 4 {
        (QM + (Q_WIDE.0 + 8) * (p % 2) as i32, QM + (Q_WIDE.1 + 8) * (p / 2) as i32)
    } else {
        (QM + Q_ROUND.0 * (p as i32 - 4), Q_ROUND_Y)
    }
}

/// Top left of a visible tile, in unscaled pixels; `None` when hidden on this PC.
pub(super) fn tile_at(id: u8) -> Option<(i32, i32)> {
    visible_tiles().iter().position(|&x| x == id).map(slot)
}

/// The visible tile whose place is under client point `x, y`.
pub(super) fn tile_under(x: i32, y: i32) -> Option<u8> {
    visible_tiles().into_iter().find(|&i| {
        let Some(rc) = tile_rect(i) else { return false };
        x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom
    })
}

/// The pointer went far enough from where the button went down for a drag, not a click.
pub(super) fn dragging(g: (u8, (i32, i32), (i32, i32))) -> bool {
    let (_, (dx, dy), (x, y)) = g;
    (x - dx).abs().max((y - dy).abs()) > sc(4)
}

/// One step of a glide toward `to`: frame-rate independent, about 90% of the way in 160 ms.
pub(super) fn glide(from: f32, to: f32, dt: f32) -> f32 {
    if dt > 100.0 { to } else { to + (from - to) * (-dt / 70.0).exp() }
}

/// Where each tile is drawn this frame, unscaled: the dragged one under the pointer, the others gliding to the places
/// they would take if it were dropped now; after the drop it glides into its new place.
pub(super) unsafe fn tiles_drawn() -> [(i32, i32); TILES as usize] {
    let now = now_ms();
    let dt = now.saturating_sub(TILE_T.replace(now)) as f32; // a long gap (the panel just opened) snaps them in place
    let caps = tile_caps();
    let grab = TILE_GRAB.get().filter(|&g| dragging(g) && tile_at(g.0).is_some());
    let o = match grab {
        Some((t, _, (x, y))) => tile_under(x, y).map_or(order(), |u| moved(order(), t, u)),
        None => order(),
    };
    let vis = visible_order(o, caps);
    let mut pos = TILE_POS.get();
    for (id, p) in pos.iter_mut().enumerate() {
        let Some(vis_pos) = vis.iter().position(|&x| x as usize == id) else {
            continue;
        };
        let to = match grab {
            Some((t, (dx, dy), (x, y))) if t as usize == id => {
                let (l, tp) = tile_at(t).unwrap_or_else(|| slot(vis_pos));
                let s = sc(100) as f32 / 100.0;
                (l as f32 + (x - dx) as f32 / s, tp as f32 + (y - dy) as f32 / s)
            }
            _ => {
                let (l, tp) = slot(vis_pos);
                (l as f32, tp as f32)
            }
        };
        if grab.is_some_and(|g| g.0 as usize == id) {
            *p = to;
        } else {
            *p = (glide(p.0, to.0, dt), glide(p.1, to.1, dt));
            if (p.0 - to.0).abs() > 0.3 || (p.1 - to.1).abs() > 0.3 {
                BUSY.set(true);
            } else {
                *p = to;
            }
        }
    }
    TILE_POS.set(pos);
    pos.map(|(x, y)| (x.round() as i32, y.round() as i32))
}

/// The player card: under the sliders, above the footer.
pub(super) fn media_card(w: i32) -> RECT {
    if crate::mac() {
        let t = sl_top() + 44 * sliders() + Q_OUT + 6;
        return r(QM, t, w - QM, t + 60);
    }
    let t = sl_top() + 44 * sliders() + OUTPUT_H + 12;
    r(16, t, w - 16, t + MEDIA_H - 8)
}

pub(super) fn sliders() -> i32 {
    if BRIGHT.get() >= 0 { 2 } else { 1 }
}
