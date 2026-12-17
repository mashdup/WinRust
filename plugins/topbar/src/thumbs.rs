//! topbar: window cards with live DWM previews: the Alt+Tab grid and the previews above an app button (#92).
//! (split out of main.rs; shares its items through `super::*`)
use super::*;
use windows_sys::Win32::{
    Foundation::SIZE,
    Graphics::Dwm::{DWM_THUMBNAIL_PROPERTIES, DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE, DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties},
};

/// Card size and spacing before scaling (sc()).
pub(crate) const CARD_W: i32 = 220;
pub(crate) const CARD_H: i32 = 160;
pub(crate) const GAP: i32 = 10;
const TITLE: i32 = 28;
const MEDIA_H: i32 = 34; // bottom transport strip for media-playing apps (#572)
const PV_MEDIA_REFRESH: u32 = WM_APP + 52; // background SMTC read finished while preview is open

/// `n` cards of `cw` x `ch` in rows that fit `aw` x `ah`: the rows are balanced, a short last row is centered, and the
/// cards shrink (down to a third) when there are too many. Returns the card rects from (0,0) and the total width / height.
pub(crate) fn grid(n: usize, aw: i32, ah: i32, cw: i32, ch: i32, gap: i32) -> (Vec<RECT>, i32, i32) {
    if n == 0 {
        return (vec![], 0, 0);
    }
    let mut s = 1.0f32;
    let (w, h, rows, cols) = loop {
        let (w, h) = ((cw as f32 * s) as i32, (ch as f32 * s) as i32);
        let fit = ((aw + gap) / (w + gap)).max(1) as usize;
        let rows = n.div_ceil(fit);
        if rows as i32 * (h + gap) - gap <= ah || s < 0.35 {
            break (w, h, rows, n.div_ceil(rows));
        }
        s *= 0.9;
    };
    let (tw, th) = (cols as i32 * (w + gap) - gap, rows as i32 * (h + gap) - gap);
    let mut out = Vec::with_capacity(n);
    for r in 0..rows {
        let count = cols.min(n - r * cols);
        let x0 = (tw - (count as i32 * (w + gap) - gap)) / 2;
        for c in 0..count {
            let (x, y) = (x0 + c as i32 * (w + gap), r as i32 * (h + gap));
            out.push(RECT { left: x, top: y, right: x + w, bottom: y + h });
        }
    }
    (out, tw, th)
}

/// The little × in a card's top right corner.
pub(crate) fn close_rect(r: &RECT) -> RECT {
    let s = sc(TITLE) - sc(8);
    RECT { left: r.right - s - sc(4), top: r.top + sc(4), right: r.right - sc(4), bottom: r.top + sc(4) + s }
}

/// The pointer is on the close box of card `c`.
unsafe fn close_hot(host: HWND, c: &RECT) -> bool {
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    windows_sys::Win32::Graphics::Gdi::ScreenToClient(host, &mut pt);
    let x = close_rect(c);
    pt.x >= x.left && pt.x < x.right && pt.y >= x.top && pt.y < x.bottom
}

/// Where the preview goes inside a card: under the title row (and above the media strip when present).
fn preview_area_with(r: &RECT, media: bool) -> RECT {
    let bottom_pad = sc(8) + if media { sc(MEDIA_H) } else { 0 };
    RECT { left: r.left + sc(8), top: r.top + sc(TITLE), right: r.right - sc(8), bottom: r.bottom - bottom_pad }
}

/// Previous / Play-Pause / Next button rects in the bottom `MEDIA_H` strip of card `r`.
fn media_rects(r: &RECT) -> [RECT; 3] {
    let mh = sc(MEDIA_H);
    let cy = r.bottom - mh / 2;
    let cx = (r.left + r.right) / 2;
    let bh = sc(24);
    let bw = sc(30);
    let mid_w = sc(34);
    let step = sc(40);
    let mk = |x: i32, w: i32| RECT { left: x - w / 2, top: cy - bh / 2, right: x - w / 2 + w, bottom: cy - bh / 2 + bh };
    [mk(cx - step, bw), mk(cx, mid_w), mk(cx + step, bw)]
}

fn media_hit(r: &RECT, x: i32, y: i32) -> Option<u8> {
    media_rects(r).iter().position(|b| x >= b.left && x < b.right && y >= b.top && y < b.bottom).map(|i| i as u8)
}

pub(crate) fn card_at(rects: &[RECT], x: i32, y: i32) -> Option<usize> {
    rects.iter().position(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
}

thread_local! {
    // Each popup owns copies of its icons until it is relaid out or closed.
    static CARD_ICONS: RefCell<HashMap<usize, Vec<HICON>>> = RefCell::new(HashMap::new());
}

unsafe fn load_card_icon(w: HWND) -> HICON {
    let exe = exe_of(w);
    // Generic hosts represent many unrelated applications; preserve the window's icon.
    let shell_icon = if exe.is_empty() || is_host(&exe) { null_mut() } else { item_icon(&exe, sc(48)) };
    if !shell_icon.is_null() { return shell_icon; }
    let window_icon = icon_of(w);
    if window_icon.is_null() { null_mut() } else { CopyIcon(window_icon) }
}

pub(crate) struct Thumbnail {
    id: isize,
    destination: RECT,
}

fn fit_thumbnail(area: RECT, src: SIZE) -> Option<RECT> {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    if w <= 0 || h <= 0 || src.cx <= 0 || src.cy <= 0 { return None; }
    let k = (w as f32 / src.cx as f32).min(h as f32 / src.cy as f32).min(1.0);
    let (dw, dh) = (((src.cx as f32 * k) as i32).max(1), ((src.cy as f32 * k) as i32).max(1));
    let (x, y) = (area.left + (w - dw) / 2, area.top + (h - dh) / 2);
    Some(RECT { left: x, top: y, right: x + dw, bottom: y + dh })
}

/// DWM may draw a live or retained frame over a card. A successful registration alone does not mean a frame exists.
pub(crate) unsafe fn register(host: HWND, wins: &[HWND], rects: &[RECT]) -> Vec<Option<Thumbnail>> {
    register_cards(host, wins, rects, false)
}

unsafe fn register_cards(host: HWND, wins: &[HWND], rects: &[RECT], media: bool) -> Vec<Option<Thumbnail>> {
    let icons = wins.iter().map(|&w| load_card_icon(w)).collect();
    CARD_ICONS.with_borrow_mut(|all| { all.insert(host as usize, icons); });
    wins.iter().zip(rects).map(|(&w, r)| {
        let mut affinity = WDA_NONE;
        if GetWindowDisplayAffinity(w, &mut affinity) != 0 && affinity != WDA_NONE { return None; }
        let mut id = 0isize;
        if DwmRegisterThumbnail(host, w, &mut id) != 0 { return None; }
        let mut src = SIZE { cx: 0, cy: 0 };
        let destination = (DwmQueryThumbnailSourceSize(id, &mut src) >= 0).then(|| fit_thumbnail(preview_area_with(r, media), src)).flatten();
        let Some(destination) = destination else {
            DwmUnregisterThumbnail(id);
            return None;
        };
        let p = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: destination,
            rcSource: zeroed(),
            opacity: 255,
            fVisible: 1,
            fSourceClientAreaOnly: 0,
        };
        if DwmUpdateThumbnailProperties(id, &p) < 0 {
            DwmUnregisterThumbnail(id);
            None
        } else {
            Some(Thumbnail { id, destination })
        }
    }).collect()
}

pub(crate) unsafe fn unregister(host: HWND, ids: &mut Vec<Option<Thumbnail>>) {
    if let Some(icons) = CARD_ICONS.with_borrow_mut(|all| all.remove(&(host as usize))) {
        for icon in icons { if !icon.is_null() { DestroyIcon(icon); } }
    }
    ids.drain(..).flatten().for_each(|thumb| {
        DwmUnregisterThumbnail(thumb.id);
    });
}

/// Paints the cards (background, title row with icon and close box, big icon where DWM shows no preview) of `host`.
/// `sel` gets the accent ring; a separately hovered Alt+Tab card also shows its close box.
pub(crate) unsafe fn paint(host: HWND, wins: &[HWND], rects: &[RECT], ids: &[Option<Thumbnail>], sel: Option<usize>, hover: Option<usize>) {
    paint_cards(host, wins, rects, ids, sel, hover, false, None);
}

unsafe fn paint_cards(host: HWND, wins: &[HWND], rects: &[RECT], ids: &[Option<Thumbnail>], sel: Option<usize>, hover: Option<usize>, media: bool, media_hot: Option<(usize, u8)>) {
    let mut ps: PAINTSTRUCT = zeroed();
    let dc = BeginPaint(host, &mut ps);
    let mut r: RECT = zeroed();
    GetClientRect(host, &mut r);
    let Some(frame) = preview_material::Frame::new(host, dc, r, opt(Opt::PreviewGlass) != 0) else {
        EndPaint(host, &ps);
        return;
    };
    let mem = frame.dc();
    fill(mem, r, pal().line, sc(18));
    fill(mem, RECT { left: 1, top: 1, right: r.right - 1, bottom: r.bottom - 1 }, pal().bg, sc(18));
    let f = CreateFontW(-sc(12), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(ui_face()).as_ptr());
    let of = SelectObject(mem, f);
    SetBkMode(mem, TRANSPARENT as i32);
    for (k, (&w, c)) in wins.iter().zip(rects).enumerate() {
        let on = sel == Some(k);
        let pointed = hover == Some(k);
        let inner = RECT { left: c.left + sc(2), top: c.top + sc(2), right: c.right - sc(2), bottom: c.bottom - sc(2) };
        if on {
            fill(mem, *c, pal().accent, sc(12));
        } else if pointed {
            fill(mem, *c, mix(pal().hover, pal().text, 0.25), sc(12));
            frame.opaque(*c, sc(12));
        } else {
            frame.opaque(inner, sc(10));
        }
        fill(mem, inner, if on { pal().active } else { pal().hover }, sc(10));
        let ic = CARD_ICONS.with_borrow(|all| all.get(&(host as usize)).and_then(|icons| icons.get(k)).copied().unwrap_or(null_mut()));
        let ic = if ic.is_null() { LoadIconW(null_mut(), IDI_APPLICATION) } else { ic };
        let t = sc(TITLE);
        DrawIconEx(mem, c.left + sc(8), c.top + (t - sc(16)) / 2, ic, sc(16), sc(16), 0, null_mut(), DI_NORMAL);
        let x = close_rect(c);
        text(mem, &win_title(w), RECT { left: c.left + sc(30), top: c.top, right: x.left - sc(4), bottom: c.top + t }, pal().text, 0);
        if on || pointed {
            // red under the pointer, like every Windows close box (#610)
            let hot = close_hot(host, c);
            if hot {
                fill(mem, x, 0x001C_2BC4, sc(4));
                frame.opaque(x, sc(4));
            }
            text(mem, "\u{2715}", x, if hot { 0x00FF_FFFF } else { pal().text }, DT_CENTER);
        }
        // Some windows register a thumbnail without supplying pixels. Paint the large icon anyway,
        // entirely under the destination so a frame, when available, covers it without a second icon showing.
        let a = ids.get(k).and_then(Option::as_ref).map_or_else(|| preview_area_with(c, media), |thumb| thumb.destination);
        let s = sc(48).min(a.right - a.left).min(a.bottom - a.top);
        if s > 0 {
            DrawIconEx(mem, (a.left + a.right - s) / 2, (a.top + a.bottom - s) / 2, ic, s, s, 0, null_mut(), DI_NORMAL);
        }
        if media {
            let playing = crate::quick::MEDIA.lock().unwrap().as_ref().is_some_and(|m| m.playing);
            let sep_y = c.bottom - sc(MEDIA_H);
            fill(mem, RECT { left: c.left + sc(8), top: sep_y, right: c.right - sc(8), bottom: sep_y + 1 }, pal().line, 0);
            let fg = CreateFontW(-sc(13), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(winrust_common::style::icon_face()).as_ptr());
            SelectObject(mem, fg);
            for (j, br) in media_rects(c).into_iter().enumerate() {
                let hot_btn = media_hot == Some((k, j as u8));
                let bg = if hot_btn && j == 1 {
                    Some(pal().accent)
                } else if hot_btn {
                    Some(mix(pal().hover, pal().text, 0.14))
                } else if j == 1 {
                    Some(mix(pal().hover, pal().text, 0.07))
                } else {
                    None
                };
                if let Some(bg) = bg {
                    fill(mem, br, bg, sc(6));
                }
                let glyph = match j { 0 => "\u{E892}", 2 => "\u{E893}", _ if playing => "\u{E769}", _ => "\u{E768}" };
                let ink = if hot_btn && j == 1 { on_accent() } else { pal().text };
                text(mem, glyph, br, ink, DT_CENTER);
            }
            SelectObject(mem, f);
            DeleteObject(fg);
        }
    }
    SelectObject(mem, of);
    DeleteObject(f);
    frame.present(dc);
    EndPaint(host, &ps);
}

// ---------- previews above an app button ----------

#[derive(Default)]
struct PvState {
    wins: Vec<HWND>,
    rects: Vec<RECT>,
    ids: Vec<Option<Thumbnail>>,
    sel: Option<usize>,
    media: bool,
    media_hot: Option<(usize, u8)>,
    cx: i32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PreviewHold {
    Hover, // hides 300 ms after the pointer leaves both the preview and its button
    WaitingRelease, // opened from a menu header: ignore releasing the click that opened it
    Pinned(isize), // stays up until hovered, Escape, another flyout, focus change, or an outside click
}

#[derive(Clone, Copy)]
struct HoldInput {
    inside: bool,
    on_btn: bool,
    down: bool,
    esc: bool,
    fly_open: bool,
    fg: isize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum HoldStep {
    Keep(PreviewHold, u64),
    Hide,
}

fn step_hold(hold: PreviewHold, away: u64, now: u64, i: HoldInput) -> HoldStep {
    if i.fly_open {
        return HoldStep::Hide; // never leave a preview sitting behind an open menu or flyout
    }
    match hold {
        PreviewHold::Hover => {
            if i.inside || i.on_btn {
                HoldStep::Keep(PreviewHold::Hover, 0)
            } else if away == 0 {
                HoldStep::Keep(PreviewHold::Hover, now)
            } else if now.saturating_sub(away) > 300 {
                HoldStep::Hide // a short grace period: the pointer crosses the gap between the button and the previews
            } else {
                HoldStep::Keep(PreviewHold::Hover, away)
            }
        }
        PreviewHold::WaitingRelease => {
            if i.esc {
                HoldStep::Hide
            } else if i.down {
                HoldStep::Keep(PreviewHold::WaitingRelease, 0)
            } else if i.inside || i.on_btn {
                HoldStep::Keep(PreviewHold::Hover, 0)
            } else {
                HoldStep::Keep(PreviewHold::Pinned(i.fg), 0)
            }
        }
        PreviewHold::Pinned(saved_fg) => {
            if i.esc || (!i.inside && (i.down || i.fg != saved_fg)) {
                HoldStep::Hide
            } else if i.inside || i.on_btn {
                HoldStep::Keep(PreviewHold::Hover, 0)
            } else {
                HoldStep::Keep(PreviewHold::Pinned(saved_fg), 0)
            }
        }
    }
}

unsafe fn mouse_down() -> bool {
    (GetAsyncKeyState(VK_LBUTTON as i32) | GetAsyncKeyState(VK_RBUTTON as i32) | GetAsyncKeyState(VK_MBUTTON as i32)) < 0
}

thread_local! {
    pub(crate) static PVWND: Cell<HWND> = const { Cell::new(null_mut()) };
    static PV: RefCell<PvState> = RefCell::new(PvState::default());
    static PV_BTN: Cell<i32> = const { Cell::new(NONE) };
    static PV_AWAY: Cell<u64> = const { Cell::new(0) };
    static PV_HOLD: Cell<PreviewHold> = const { Cell::new(PreviewHold::Hover) };
}

/// True when any window in `wins` belongs to the active SMTC media session.
unsafe fn has_media_for(wins: &[HWND]) -> bool {
    let Some(app_id) = crate::quick::MEDIA.lock().unwrap().as_ref().map(|m| m.app_id.clone()) else {
        return false;
    };
    wins.iter().any(|&w| crate::quick::media_matches_app(&app_id, &exe_of(w), &win_aumid(w)))
}

/// Shows the windows of app button `btn` as live previews above it. False when it has no windows (the caller shows the tip).
pub(crate) unsafe fn show_preview(btn: i32, cx: i32) -> bool {
    show_preview_inner(btn, cx, false)
}

/// Same as `show_preview`, but waits for the pointer to reach it (instead of hiding after 300 ms) so triggering from a tall menu header works (#713).
pub(crate) unsafe fn show_preview_pinned(btn: i32, cx: i32) -> bool {
    show_preview_inner(btn, cx, true)
}

unsafe fn show_preview_inner(btn: i32, cx: i32, pinned: bool) -> bool {
    let wins: Vec<HWND> = BTNS.with_borrow(|b| b.get(btn as usize).map(|b| b.wins.clone()).unwrap_or_default()).into_iter().filter(|&w| IsWindow(w) != 0).collect();
    let pv = PVWND.get();
    if wins.is_empty() || pv.is_null() || btn <= 0 {
        return false;
    }
    let hold = if pinned {
        if mouse_down() { PreviewHold::WaitingRelease } else { PreviewHold::Pinned(GetForegroundWindow() as isize) }
    } else {
        PreviewHold::Hover
    };
    PV_BTN.set(btn);
    PV_AWAY.set(0);
    PV_HOLD.set(hold);
    layout(pv, wins, cx);
    SetTimer(pv, 1, if pinned { 50 } else { 150 }, None); // hides it once the pointer has left (or the user clicks away when pinned)
    // Refresh SMTC in the background so media controls work even when Dynamic Island / Quick Settings haven't polled yet.
    let pv_raw = pv as usize;
    std::thread::spawn(move || {
        crate::quick::read_media();
        unsafe { PostMessageW(pv_raw as HWND, PV_MEDIA_REFRESH, 0, 0); }
    });
    true
}

unsafe fn layout(pv: HWND, wins: Vec<HWND>, cx: i32) {
    let media = has_media_for(&wins);
    let pad = sc(GAP);
    let (scw, sch) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
    let card_h = sc(CARD_H + if media { MEDIA_H } else { 0 });
    let (mut rects, tw, th) = grid(wins.len(), scw - sc(16) - 2 * pad, sch / 2, sc(CARD_W), card_h, sc(GAP));
    rects.iter_mut().for_each(|r| *r = RECT { left: r.left + pad, top: r.top + pad, right: r.right + pad, bottom: r.bottom + pad });
    let (w, h) = (tw + 2 * pad, th + 2 * pad);
    let mut old = PV.take();
    unregister(pv, &mut old.ids);
    SetWindowRgn(pv, CreateRoundRectRgn(0, 0, w + 1, h + 1, rr(18), rr(18)), 1);
    if vert() {
        let y = (cx - h / 2).min(sch - h - sc(4)).max(sc(4));
        SetWindowPos(pv, HWND_TOPMOST, side_x(w), y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    } else {
        let x = (cx - w / 2).min(scw - w - sc(4)).max(sc(4));
        SetWindowPos(pv, HWND_TOPMOST, x, if at_top() { bar_h() - bar_off() + sc(6) } else { bar_top() + bar_off() - h - sc(6) }, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
    let ids = register_cards(pv, &wins, &rects, media);
    PV.set(PvState { wins, rects, ids, sel: None, media, media_hot: None, cx });
    InvalidateRect(pv, null(), 0);
}

/// The app button whose previews are open (NONE: none are).
pub(crate) fn preview_of() -> i32 {
    PV_BTN.get()
}

pub(crate) unsafe fn hide_preview() {
    let pv = PVWND.get();
    if pv.is_null() || IsWindowVisible(pv) == 0 {
        return;
    }
    KillTimer(pv, 1);
    ShowWindow(pv, SW_HIDE);
    let mut old = PV.take();
    unregister(pv, &mut old.ids);
    PV_BTN.set(NONE);
    PV_AWAY.set(0);
    PV_HOLD.set(PreviewHold::Hover);
}

pub(crate) unsafe extern "system" fn pv_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = ((lp & 0xffff) as i16 as i32, (lp >> 16) as i16 as i32);
    match msg {
        WM_PAINT => PV.with_borrow(|p| paint_cards(hwnd, &p.wins, &p.rects, &p.ids, p.sel, None, p.media, p.media_hot)),
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
        PV_MEDIA_REFRESH => {
            if IsWindowVisible(hwnd) == 0 { return 0; }
            let (wins, had_media, cx) = PV.with_borrow(|p| (p.wins.clone(), p.media, p.cx));
            if wins.is_empty() { return 0; }
            if has_media_for(&wins) != had_media {
                layout(hwnd, wins, cx);
            } else if had_media {
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_MOUSEMOVE => {
            let changed = PV.with_borrow_mut(|p| {
                let k = card_at(&p.rects, x, y);
                let mh = k.filter(|_| p.media).and_then(|idx| media_hit(&p.rects[idx], x, y).map(|b| (idx, b)));
                let c = p.sel != k || p.media_hot != mh;
                p.sel = k;
                p.media_hot = mh;
                c
            });
            thread_local!(static ON_X: Cell<bool> = const { Cell::new(false) });
            let on_x = PV.with_borrow(|p| card_at(&p.rects, x, y).is_some_and(|k| close_hot(hwnd, &p.rects[k])));
            if ON_X.replace(on_x) != on_x || changed {
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_LBUTTONUP | WM_MBUTTONUP => {
            if msg == WM_LBUTTONUP && PV_HOLD.get() == PreviewHold::WaitingRelease {
                // a header click released over a card (e.g. top bar or multi-row grid) must not pick or close that window
                PV_HOLD.set(PreviewHold::Hover);
                PV_AWAY.set(0);
                SetTimer(hwnd, 1, 150, None);
                return 0;
            }
            let Some((k, w, r, media)) = PV.with_borrow(|p| card_at(&p.rects, x, y).map(|k| (k, p.wins[k], p.rects[k], p.media))) else { return 0 };
            if msg == WM_LBUTTONUP && media {
                if let Some(j) = media_hit(&r, x, y) {
                    crate::quick::media(j);
                    InvalidateRect(hwnd, null(), 0);
                    return 0;
                }
            }
            let c = close_rect(&r);
            if msg == WM_MBUTTONUP || (x >= c.left && x < c.right && y >= c.top && y < c.bottom) {
                PostMessageW(w, WM_CLOSE, 0, 0);
                let mut rest = PV.with_borrow(|p| p.wins.clone());
                rest.remove(k);
                if rest.is_empty() {
                    hide_preview();
                } else {
                    let mut wr: RECT = zeroed();
                    GetWindowRect(hwnd, &mut wr);
                    layout(hwnd, rest, if vert() { (wr.top + wr.bottom) / 2 } else { (wr.left + wr.right) / 2 });
                }
            } else {
                hide_preview();
                bring(w);
            }
        }
        WM_TIMER if wp == 1 => {
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            let mut wr: RECT = zeroed();
            GetWindowRect(hwnd, &mut wr);
            let inside = pt.x >= wr.left && pt.x < wr.right && pt.y >= wr.top && pt.y < wr.bottom;
            let hold = PV_HOLD.get();
            let input = HoldInput {
                inside,
                on_btn: HOT.get() == PV_BTN.get(),
                down: hold != PreviewHold::Hover && mouse_down(),
                esc: hold != PreviewHold::Hover && GetAsyncKeyState(VK_ESCAPE as i32) < 0,
                fly_open: fly::any_open(),
                fg: if hold != PreviewHold::Hover { GetForegroundWindow() as isize } else { 0 },
            };
            match step_hold(hold, PV_AWAY.get(), now_ms(), input) {
                HoldStep::Keep(next, away) => {
                    PV_HOLD.set(next);
                    PV_AWAY.set(away);
                    if hold != PreviewHold::Hover && next == PreviewHold::Hover {
                        SetTimer(hwnd, 1, 150, None);
                    }
                }
                HoldStep::Hide => hide_preview(),
            }
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::{RECT, SIZE, fit_thumbnail, grid};

    #[test]
    fn native_frame_is_centered_and_can_hide_the_icon_underneath() {
        let area = RECT { left: 10, top: 28, right: 210, bottom: 128 };
        let skinny = fit_thumbnail(area, SIZE { cx: 30, cy: 300 }).unwrap();
        assert_eq!((skinny.left, skinny.top, skinny.right, skinny.bottom), (105, 28, 115, 128));
        assert!(fit_thumbnail(area, SIZE { cx: 0, cy: 0 }).is_none());
        let small = fit_thumbnail(area, SIZE { cx: 20, cy: 20 }).unwrap();
        assert_eq!((small.left, small.top, small.right, small.bottom), (100, 68, 120, 88));
    }

    #[test]
    fn closing_a_popup_releases_its_icon_copies() {
        unsafe {
            use super::*;
            let host = 1usize as HWND;
            let icon = CopyIcon(LoadIconW(null_mut(), IDI_APPLICATION));
            assert!(!icon.is_null());
            CARD_ICONS.with_borrow_mut(|all| { all.insert(host as usize, vec![icon]); });
            unregister(host, &mut Vec::new());
            assert!(CARD_ICONS.with_borrow(|all| !all.contains_key(&(host as usize))));
            let mut info: ICONINFO = zeroed();
            assert_eq!(GetIconInfo(icon, &mut info), 0);
        }
    }

    #[test]
    fn grid_balances_rows_and_centers_the_last_one() {
        // 5 cards of 100 in 350 px: at most 3 fit per row -> 2 rows of 3 + 2, the 2 centered under the 3
        let (r, tw, th) = grid(5, 350, 1000, 100, 50, 10);
        assert_eq!((tw, th), (320, 110));
        assert_eq!(r[0].left, 0);
        assert_eq!(r[3].left, 55);
        assert_eq!(r[4].top, 60);
    }

    #[test]
    fn grid_shrinks_cards_when_they_do_not_fit() {
        let (r, _, th) = grid(40, 500, 200, 100, 50, 10);
        assert_eq!(r.len(), 40);
        assert!(th <= 200, "{th}");
        assert!(r[0].right < 100);
    }

    #[test]
    fn media_strip_sits_below_preview_area_without_overlap() {
        use super::{CARD_H, CARD_W, MEDIA_H, media_hit, media_rects, preview_area_with};
        let card = RECT { left: 10, top: 10, right: 10 + CARD_W, bottom: 10 + CARD_H + MEDIA_H };
        let pv = preview_area_with(&card, true);
        let btns = media_rects(&card);
        assert!(btns[0].right <= btns[1].left && btns[1].right <= btns[2].left);
        for (i, b) in btns.iter().enumerate() {
            assert!(b.top >= pv.bottom, "button {i} overlaps preview area");
            assert!(b.bottom <= card.bottom && b.left >= card.left && b.right <= card.right);
            assert_eq!(media_hit(&card, (b.left + b.right) / 2, (b.top + b.bottom) / 2), Some(i as u8));
        }
        assert_eq!(media_hit(&card, card.left + 2, card.top + 2), None);
    }

    #[test]
    fn grid_of_nothing_is_empty() {
        assert_eq!(grid(0, 100, 100, 10, 10, 1).0.len(), 0);
    }

    #[test]
    fn pinned_preview_waits_for_release_then_dismisses_cleanly() {
        use super::{HoldInput, HoldStep, PreviewHold, step_hold};
        let idle = HoldInput { inside: false, on_btn: false, down: false, esc: false, fly_open: false, fg: 42 };
        // while the opening click is still held, wait without hiding even outside the popup
        assert_eq!(step_hold(PreviewHold::WaitingRelease, 0, 100, HoldInput { down: true, ..idle }), HoldStep::Keep(PreviewHold::WaitingRelease, 0));
        // released inside hands straight off to normal hover; released outside pins with the current foreground window
        assert_eq!(step_hold(PreviewHold::WaitingRelease, 0, 120, HoldInput { inside: true, ..idle }), HoldStep::Keep(PreviewHold::Hover, 0));
        assert_eq!(step_hold(PreviewHold::WaitingRelease, 0, 120, idle), HoldStep::Keep(PreviewHold::Pinned(42), 0));
        // pinned stays visible well past the 300 ms hover grace period until the pointer enters or the user dismisses it
        assert_eq!(step_hold(PreviewHold::Pinned(42), 0, 5_000, idle), HoldStep::Keep(PreviewHold::Pinned(42), 0));
        assert_eq!(step_hold(PreviewHold::Pinned(42), 0, 5_100, HoldInput { down: true, ..idle }), HoldStep::Hide);
        assert_eq!(step_hold(PreviewHold::Pinned(42), 0, 5_100, HoldInput { fg: 99, ..idle }), HoldStep::Hide);
        assert_eq!(step_hold(PreviewHold::Pinned(42), 0, 5_100, HoldInput { esc: true, ..idle }), HoldStep::Hide);
        assert_eq!(step_hold(PreviewHold::Pinned(42), 0, 5_100, HoldInput { fly_open: true, ..idle }), HoldStep::Hide);
        // clicking or hovering inside (or back on the bar button) switches to hover instead of hiding
        assert_eq!(step_hold(PreviewHold::Pinned(42), 0, 5_100, HoldInput { inside: true, down: true, ..idle }), HoldStep::Keep(PreviewHold::Hover, 0));
        assert_eq!(step_hold(PreviewHold::Pinned(42), 0, 5_100, HoldInput { on_btn: true, ..idle }), HoldStep::Keep(PreviewHold::Hover, 0));
        // once in hover mode, the 300 ms grace period hides it after leaving, and any open flyout hides it at once
        assert_eq!(step_hold(PreviewHold::Hover, 0, 5_200, idle), HoldStep::Keep(PreviewHold::Hover, 5_200));
        assert_eq!(step_hold(PreviewHold::Hover, 5_200, 5_500, idle), HoldStep::Keep(PreviewHold::Hover, 5_200));
        assert_eq!(step_hold(PreviewHold::Hover, 5_200, 5_501, idle), HoldStep::Hide);
        assert_eq!(step_hold(PreviewHold::Hover, 0, 5_200, HoldInput { inside: true, fly_open: true, ..idle }), HoldStep::Hide);
    }
}
