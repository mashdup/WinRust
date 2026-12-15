//! topbar: the Dynamic Island, a pill (or a notch hanging from the top edge) in the middle of the top of the
//! primary screen. Three sizes, animated with a spring between them:
//!   - slim:     a thin line, when "fold into a thin line" is on and nothing plays, or after a right click;
//!   - compact:  the clock, or a moving equalizer and the track's title while music plays;
//!   - expanded: time and date, the track with previous / play-pause / next, the battery.
//! It opens while the pointer is over it, a click keeps it open (a second click lets it go), a right click folds it.
//! A new track opens it for a few seconds. It hides while a fullscreen app runs.
//!
//! It is painted in the bar's colours and transparency (the style, custom colours, opacity), re-read every frame.
//! The window is layered with per-pixel alpha (UpdateLayeredWindow): GDI draws the content on an opaque canvas,
//! GDI+ draws the pill's anti-aliased outline as a mask, and the mask becomes the alpha, so the corners stay smooth at
//! any size (a window region would be jagged).
use super::*;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};

const CLASS: &str = "topbar_island";
const TIMER: usize = 1;
const FRAME_MS: u32 = 16;
const IDLE_MS: u32 = 1000; // the clock when nothing moves
const POLL_MS: u64 = 1500; // the media is read at least this often, whatever moves (the events below are faster)
const WM_MEDIA: u32 = WM_APP + 41; // a media event came in: show it now

// sizes in logical px (width, height)
const SLIM: (f32, f32) = (96.0, 6.0);
const COMPACT: (f32, f32) = (150.0, 32.0);
const COMPACT_MEDIA: (f32, f32) = (230.0, 32.0);
const EXPANDED: (f32, f32) = (380.0, 124.0); // with a player: track row + controls row
const EXPANDED_IDLE: (f32, f32) = (300.0, 84.0); // nothing playing: the time and date
const TOP_GAP: f32 = 8.0; // above a floating island
const NOTCH_EXTRA: f32 = 4.0; // a notch is a little taller: its top half sits under the screen edge

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Size {
    Slim,
    Compact,
    Expanded,
}

struct State {
    hwnd: HWND,
    // the animated shape: current and velocity of width and height, logical px
    w: f32,
    h: f32,
    vw: f32,
    vh: f32,
    alpha: f32, // fades in and out with the setting / fullscreen
    hover: bool,
    pinned: bool,      // a click keeps it open
    folded: bool,      // a right click folded it to the line until the next click / hover
    peek_until: u64,   // a new track opens it until this tick
    hot: i32,          // the media button under the pointer: 0 previous, 1 play / pause, 2 next, -1 none
    track: String,     // the last title seen, to notice a new one
    phase: f32,        // the equalizer's animation clock
    shown: bool,
    last_frame: u64, // the tick of the last animation step: the spring runs on real time
    last_poll: u64,
}

thread_local! {
    static ST: RefCell<State> = const { RefCell::new(State {
        hwnd: null_mut(), w: 0.0, h: 0.0, vw: 0.0, vh: 0.0, alpha: 0.0, hover: false, pinned: false, folded: false,
        peek_until: 0, hot: -1, track: String::new(), phase: 0.0, shown: false, last_frame: 0, last_poll: 0,
    }) };
}
static POLLING: AtomicBool = AtomicBool::new(false);
static HWND_ISL: AtomicIsize = AtomicIsize::new(0); // for the media events' threads

fn on() -> bool {
    crate::opt(Opt::Island) != 0
}
fn notch() -> bool {
    crate::opt(Opt::IslandNotch) != 0
}
fn slim_allowed() -> bool {
    crate::opt(Opt::IslandSlim) != 0
}
fn media() -> Option<crate::quick::Media> {
    crate::quick::MEDIA.lock().ok().and_then(|m| m.clone())
}
fn now() -> u64 {
    unsafe { GetTickCount64() }
}

/// A fullscreen game, video or presentation, as Windows itself reports it (QUNS_BUSY / D3D fullscreen / presentation).
/// Not the bar's own rule: a maximized app must never hide the island.
/// Asked at most twice a second (it is not free, and every animation frame wants it).
unsafe fn fullscreen_app() -> bool {
    thread_local! { static FS: Cell<(u64, bool)> = const { Cell::new((0, false)) }; }
    let (at, v) = FS.get();
    if now().saturating_sub(at) < 500 {
        return v;
    }
    let mut q = 0;
    let v = windows_sys::Win32::UI::Shell::SHQueryUserNotificationState(&mut q) >= 0 && matches!(q, 2..=4);
    FS.set((now(), v));
    v
}

/// Which size the island wants now. Pure, so the rules have tests.
pub(crate) fn target(hover: bool, pinned: bool, folded: bool, peek: bool, slim_ok: bool, playing: bool) -> Size {
    if hover || pinned || peek {
        Size::Expanded
    } else if folded || (slim_ok && !playing) {
        Size::Slim
    } else {
        Size::Compact
    }
}

fn dims(s: Size, playing: bool, has_media: bool) -> (f32, f32) {
    let (w, h) = match s {
        Size::Slim => SLIM,
        Size::Compact if playing => COMPACT_MEDIA,
        Size::Compact => COMPACT,
        Size::Expanded if has_media => EXPANDED,
        Size::Expanded => EXPANDED_IDLE,
    };
    (w, h + if notch() { NOTCH_EXTRA } else { 0.0 })
}

/// One step of a critically-damped-ish spring toward `to` (Apple's island overshoots a touch: so does this).
pub(crate) fn spring(mut x: f32, mut v: f32, to: f32, dt: f32) -> (f32, f32) {
    const K: f32 = 700.0; // stiffness: open / close in about a quarter second
    const D: f32 = 48.0; // damping: a hint of overshoot
    // small fixed sub-steps: a late frame (50 ms) must not make the spring blow up
    let n = (dt / 0.004).ceil().max(1.0) as u32;
    let h = dt / n as f32;
    for _ in 0..n {
        v += (K * (to - x) - D * v) * h;
        x += v * h;
    }
    (x, v)
}

/// The window's top-left y in screen px: under a bar at the top, else at the screen edge (a notch touches it).
unsafe fn top_y() -> i32 {
    let base = if at_top() { bar_h() } else { 0 };
    base + if notch() { 0 } else { sc(TOP_GAP as i32) }
}

/// Media buttons in the expanded island (previous, play / pause, next), centred in the bottom row, in window px.
fn media_buttons(w: i32, h: i32) -> [RECT; 3] {
    let (cx, cy) = (w / 2, h - sc(38));
    let sq = |x: i32, d: i32| RECT { left: x - d / 2, top: cy - d / 2, right: x - d / 2 + d, bottom: cy - d / 2 + d };
    [sq(cx - sc(50), sc(32)), sq(cx, sc(40)), sq(cx + sc(50), sc(32))]
}

/// The expanded island is tall enough for its buttons (they appear once it has grown).
fn has_controls(h: i32) -> bool {
    h > sc(100)
}

fn hit(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// Creates the window once (on the bar's thread) and shows or hides it for the setting. Safe to call any time.
pub(crate) unsafe fn update() {
    if ST.with_borrow(|s| s.hwnd.is_null()) {
        if !on() {
            return; // nothing to make until it is switched on
        }
        let hi = GetModuleHandleW(null());
        let class = wide(CLASS);
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_HAND), lpszClassName: class.as_ptr(), ..zeroed() });
        let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED, class.as_ptr(), null(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), hi, null());
        if h.is_null() {
            return;
        }
        let m = media();
        let playing = m.as_ref().is_some_and(|m| m.playing);
        let (w0, h0) = dims(target(false, false, false, false, slim_allowed(), playing), playing, m.is_some());
        ST.with_borrow_mut(|s| {
            s.hwnd = h;
            HWND_ISL.store(h as isize, Relaxed);
            (s.w, s.h) = (w0 * 0.4, h0 * 0.6); // grows in from a smaller pill
        });
    }
    poll_media();
    watch_media();
    let h = ST.with_borrow(|s| s.hwnd);
    SetTimer(h, TIMER, FRAME_MS, None); // step() fades it in or out and slows the timer when it rests
}

/// Reads the media session on a worker thread (WinRT calls wait); one at a time.
fn poll_media() {
    if POLLING.swap(true, Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        crate::quick::read_media();
        POLLING.store(false, Relaxed);
    });
}

/// Windows' media events: a new track, play / pause, or another player taking over are read and shown at once
/// (the poll alone showed them up to a second and a half late). The handlers run on WinRT's threads.
fn watch_media() {
    static WATCHING: AtomicBool = AtomicBool::new(false);
    if WATCHING.swap(true, Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        use windows::Foundation::TypedEventHandler;
        use windows::Media::Control::{GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager};
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let Ok(mgr) = Manager::RequestAsync().and_then(|a| a.join()) else {
            WATCHING.store(false, Relaxed);
            return; // the poll still works
        };
        fn refresh() {
            crate::quick::read_media();
            let h = HWND_ISL.load(Relaxed) as HWND;
            if !h.is_null() {
                unsafe { PostMessageW(h, WM_MEDIA, 0, 0) };
            }
        }
        // the session whose events we hear, with its two tokens; swapped when another player becomes current
        static CUR: std::sync::Mutex<Option<(Session, i64, i64)>> = std::sync::Mutex::new(None);
        fn hook(m: &Manager) {
            let mut cur = CUR.lock().unwrap();
            if let Some((old, a, b)) = cur.take() {
                let _ = old.RemoveMediaPropertiesChanged(a);
                let _ = old.RemovePlaybackInfoChanged(b);
            }
            if let Ok(s) = m.GetCurrentSession() {
                let a = s.MediaPropertiesChanged(&TypedEventHandler::new(|_, _| {
                    refresh();
                    Ok(())
                }));
                let b = s.PlaybackInfoChanged(&TypedEventHandler::new(|_, _| {
                    refresh();
                    Ok(())
                }));
                *cur = Some((s, a.unwrap_or(0), b.unwrap_or(0)));
            }
        }
        hook(&mgr);
        let _ = mgr.CurrentSessionChanged(&TypedEventHandler::new(|m: windows::core::Ref<Manager>, _| {
            if let Some(m) = m.as_ref() {
                hook(m);
            }
            refresh();
            Ok(())
        }));
        loop {
            std::thread::park(); // keeps the manager, and with it the subscription, alive
            let _ = &mgr;
        }
    });
}

/// One frame: the spring, the fade, the window's place, the drawing; returns whether anything still moves.
unsafe fn step() -> bool {
    let fs = fullscreen_app();
    let want_on = on() && !fs;
    let m = media();
    let playing = m.as_ref().is_some_and(|m| m.playing);
    let t = now();
    let (hwnd, moving) = ST.with_borrow_mut(|s| {
        // a new track peeks for 3 s
        let title = m.as_ref().map(|m| m.title.clone()).unwrap_or_default();
        if !title.is_empty() && title != s.track && !s.track.is_empty() {
            s.peek_until = t + 3000;
        }
        s.track = title;
        let size = target(s.hover, s.pinned, s.folded, t < s.peek_until, slim_allowed(), playing);
        let (tw, th) = dims(size, playing, m.is_some());
        // real elapsed time: a late WM_TIMER must not slow the animation down (clamped after a rest)
        let dt = (t.saturating_sub(s.last_frame) as f32 / 1000.0).clamp(0.004, 0.05);
        s.last_frame = t;
        (s.w, s.vw) = spring(s.w, s.vw, tw, dt);
        (s.h, s.vh) = spring(s.h, s.vh, th, dt);
        let ta = if want_on { 1.0 } else { 0.0 };
        s.alpha += (ta - s.alpha) * 0.25;
        if (s.alpha - ta).abs() < 0.01 {
            s.alpha = ta;
        }
        if playing {
            s.phase += dt;
        }
        let settled = (s.w - tw).abs() < 0.3 && (s.h - th).abs() < 0.3 && s.vw.abs() < 1.0 && s.vh.abs() < 1.0 && s.alpha == ta;
        if settled {
            (s.w, s.h, s.vw, s.vh) = (tw, th, 0.0, 0.0);
        }
        // the equalizer moves while music plays in the compact size; an expanded island shows the play state instead
        let animating = !settled || (playing && size == Size::Compact && s.alpha > 0.0);
        (s.hwnd, animating)
    });
    let alpha = ST.with_borrow(|s| s.alpha);
    if alpha <= 0.0 {
        if ST.with_borrow(|s| s.shown) {
            ShowWindow(hwnd, SW_HIDE);
            ST.with_borrow_mut(|s| s.shown = false);
        }
        return moving;
    }
    render(hwnd, m.as_ref());
    moving
}

/// Draws the island into a 32-bit top-down DIB and hands it to the layered window.
unsafe fn render(hwnd: HWND, m: Option<&crate::quick::Media>) {
    let (lw, lh, alpha, phase, hot, expanded_ish) = ST.with_borrow(|s| (s.w, s.h, s.alpha, s.phase, s.hot, s.h > (COMPACT.1 + EXPANDED_IDLE.1) / 2.0));
    let (w, h) = (sc(lw.round() as i32).max(2), sc(lh.round() as i32).max(2));
    let sx = (GetSystemMetrics(SM_CXSCREEN) - w) / 2;
    let sy = top_y();

    let screen = GetDC(null_mut());
    let dc = CreateCompatibleDC(screen);
    let mut bi: BITMAPINFO = zeroed();
    bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB as u32, ..zeroed() };
    let mut bits: *mut std::ffi::c_void = null_mut();
    let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if bmp.is_null() || bits.is_null() {
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen);
        return;
    }
    let old = SelectObject(dc, bmp);
    let px = std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize);

    // 1. the mask: the pill (or the notch, its top corners square under the screen edge) in white, anti-aliased
    px.fill(0);
    let radius = (h as f32).min(sc(if notch() { 52 } else { 76 }) as f32); // corner diameter: a capsule while small, soft corners when open
    pill_mask(dc, w, h, radius, notch());
    let mask: Vec<u8> = px.iter().map(|p| (p >> 8 & 0xFF) as u8).collect(); // green channel = coverage

    // 2. the content: the island keeps its own look — its own background colour (default black) and its own opacity
    let p = pal();
    let dib = |c: u32| (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255); // COLORREF -> DIB pixel
    let bg = i18n::style::island_color().unwrap_or(0x00_00_00); // the user's pick, RRGGBB
    let island_bg = 0xFF00_0000u32 | dib(bg); // opaque DIB pixel
    px.fill(island_bg);
    let inset = sc(1).max(1) as f32;
    let (iy, ih) = if notch() { (0.0, h as f32 - inset) } else { (inset, h as f32 - 2.0 * inset) };
    gp_rounded(dc, inset, iy, w as f32 - 2.0 * inset, ih, (radius - 2.0 * inset).max(1.0), notch(), island_bg);
    SetBkMode(dc, TRANSPARENT as i32);
    let fonts = island_fonts();
    // On a light island background the text flips to dark so it stays readable
    let lum = (bg >> 16 & 255) as u32 * 299 + (bg >> 8 & 255) as u32 * 587 + (bg & 255) as u32 * 114;
    let (white, dim, accent) = if lum / 1000 > 128 { (0x1A_1A_1A, 0x5A_5A_5A, p.accent) } else { (p.text, p.dim, p.accent) };
    let top_pad = if notch() { sc(NOTCH_EXTRA as i32) } else { 0 };
    let (time, _) = clock_texts();
    if h > sc(14) {
        if expanded_ish {
            let y = |v: i32| top_pad + sc(v);
            let (pct, ac) = BAT.get();
            let bat_c = if ac { rgb(48, 209, 88) } else if pct <= 15 { rgb(255, 69, 58) } else { dim };
            match m {
                Some(m) => {
                    // top row: a tile in the accent's tint, title over artist, the equalizer while it plays
                    let art = RECT { left: sc(18), top: y(18), right: sc(66), bottom: y(66) };
                    round_fill(dc, art, mix(bg, accent, 0.28), sc(24) as f32);
                    SelectObject(dc, fonts.art);
                    text(dc, "\u{EC4F}", art, accent, DT_CENTER); // music note
                    let right = w - sc(if m.playing { 52 } else { 22 });
                    SelectObject(dc, fonts.title);
                    let title = if m.title.is_empty() { t!("Без названия", "Untitled", ja: "タイトルなし", pt: "Sem título", zh: "无标题", es: "Sin título", de: "Ohne Titel", fr: "Sans titre", tr: "Başlıksız", tw: "未命名") } else { m.title.as_str() };
                    text(dc, title, RECT { left: sc(78), top: y(18), right, bottom: y(42) }, white, DT_LEFT);
                    SelectObject(dc, fonts.small);
                    text(dc, &m.artist, RECT { left: sc(78), top: y(42), right, bottom: y(62) }, dim, DT_LEFT);
                    if m.playing {
                        equalizer(dc, w - sc(40), y(42), phase, accent);
                    }
                    // bottom row: time | previous, play / pause, next | battery
                    let cy = h - sc(38);
                    text(dc, &time, RECT { left: sc(22), top: cy - sc(10), right: w / 2 - sc(70), bottom: cy + sc(10) }, dim, DT_LEFT);
                    let btn = media_buttons(w, h);
                    if has_controls(h) {
                        SelectObject(dc, fonts.glyph);
                        for (i, r) in btn.iter().enumerate() {
                            let d = (r.bottom - r.top) as f32;
                            if i == 1 {
                                round_fill(dc, *r, if hot == 1 { mix(accent, white, 0.15) } else { accent }, d);
                                text(dc, if m.playing { "\u{E769}" } else { "\u{E768}" }, *r, on_accent(), DT_CENTER);
                            } else {
                                if hot == i as i32 {
                                    round_fill(dc, *r, p.hover, d);
                                }
                                text(dc, if i == 0 { "\u{E892}" } else { "\u{E893}" }, *r, white, DT_CENTER);
                            }
                        }
                    }
                    if pct >= 0 {
                        let r = RECT { left: w / 2 + sc(70), top: cy - sc(10), right: w - sc(22), bottom: cy + sc(10) };
                        battery(dc, r, pct, ac, bat_c, dim, &fonts);
                    }
                }
                None => {
                    // nothing playing: a big clock and the date, the battery at the right
                    SelectObject(dc, fonts.big);
                    text(dc, &time, RECT { left: sc(24), top: y(12), right: w - sc(90), bottom: y(48) }, white, DT_LEFT);
                    SelectObject(dc, fonts.small);
                    text(dc, &long_date(), RECT { left: sc(25), top: y(48), right: w - sc(90), bottom: y(68) }, dim, DT_LEFT);
                    if pct >= 0 {
                        let cy = top_pad + (h - top_pad) / 2;
                        battery(dc, RECT { left: w - sc(110), top: cy - sc(10), right: w - sc(24), bottom: cy + sc(10) }, pct, ac, bat_c, dim, &fonts);
                    }
                }
            }
        } else if let Some(m) = m.filter(|m| m.playing) {
            // compact with music: the equalizer on the left, the title on the right
            let mid = top_pad + (h - top_pad) / 2;
            equalizer(dc, sc(16), mid, phase, accent);
            SelectObject(dc, fonts.small);
            text(dc, &m.title, RECT { left: sc(44), top: top_pad, right: w - sc(16), bottom: h }, white, DT_LEFT);
        } else {
            // compact: the clock
            SelectObject(dc, fonts.semi);
            text(dc, &time, RECT { left: 0, top: top_pad, right: w, bottom: h }, white, DT_CENTER);
        }
    }

    // 3. coverage -> premultiplied alpha; GDI left alpha 0 everywhere, so it is set from the mask alone
    let a_all = (alpha.clamp(0.0, 1.0) * 255.0 * i18n::style::island_opacity() as f32 / 100.0) as u32; // the island's own transparency
    for (p, &c) in px.iter_mut().zip(mask.iter()) {
        let a = c as u32 * a_all / 255;
        let (r, g, b) = ((*p >> 16 & 255) * a / 255, (*p >> 8 & 255) * a / 255, (*p & 255) * a / 255);
        *p = a << 24 | r << 16 | g << 8 | b;
    }

    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    let (dst, size, src) = (POINT { x: sx, y: sy }, SIZE { cx: w, cy: h }, POINT { x: 0, y: 0 });
    UpdateLayeredWindow(hwnd, screen, &dst, &size, dc, &src, 0, &blend, ULW_ALPHA);
    if !ST.with_borrow(|s| s.shown) {
        SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        ST.with_borrow_mut(|s| s.shown = true);
    }
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    ReleaseDC(null_mut(), screen);
}

/// The battery glyph and its percent, right-aligned in `r`.
unsafe fn battery(dc: HDC, r: RECT, pct: i32, ac: bool, glyph_c: u32, text_c: u32, fonts: &Fonts) {
    SelectObject(dc, fonts.small);
    let pr = RECT { left: r.right - sc(40), ..r };
    text(dc, &format!("{pct}%"), pr, text_c, DT_RIGHT);
    SelectObject(dc, fonts.glyph);
    text(dc, if ac { "\u{E83E}" } else { "\u{E83F}" }, RECT { left: pr.left - sc(28), right: pr.left - sc(4), ..r }, glyph_c, DT_CENTER);
}

/// "Sun, 13 Dec" in the user's language.
unsafe fn long_date() -> String {
    let mut t: SYSTEMTIME = zeroed();
    GetLocalTime(&mut t);
    let mut b = [0u16; 64];
    let n = GetDateFormatW(0x0400, 0, &t, wide("ddd, d MMM").as_ptr(), b.as_mut_ptr(), 64).max(1) as usize - 1;
    String::from_utf16_lossy(&b[..n])
}

/// Four bars that bounce out of step, centred on `mid`, starting at `x`.
unsafe fn equalizer(dc: HDC, x: i32, mid: i32, phase: f32, c: u32) {
    let (bw, gap, maxh) = (sc(3).max(2), sc(2).max(1), sc(14) as f32);
    for i in 0..4 {
        let k = (phase * (5.0 + i as f32 * 1.7) + i as f32 * 1.3).sin() * 0.5 + 0.5;
        let bh = (maxh * (0.3 + 0.7 * k)).round() as i32;
        let bx = x + i * (bw + gap);
        round_fill(dc, RECT { left: bx, top: mid - bh / 2, right: bx + bw, bottom: mid - bh / 2 + bh }, c, bw as f32);
    }
}

/// An anti-aliased rounded rectangle in `c` (GDI+), whatever the style: the island is always round.
unsafe fn round_fill(dc: HDC, r: RECT, c: u32, d: f32) {
    let argb = 0xFF00_0000 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255);
    gp_rounded(dc, r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32, d, false, argb);
}

/// The pill's shape in white on black: `d` is the corner diameter; a notch keeps square top corners.
unsafe fn pill_mask(dc: HDC, w: i32, h: i32, d: f32, square_top: bool) {
    gp_rounded(dc, 0.0, 0.0, w as f32, h as f32, d, square_top, 0xFFFF_FFFF);
}

unsafe fn gp_rounded(dc: HDC, x: f32, y: f32, w: f32, h: f32, d: f32, square_top: bool, argb: u32) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        // no GDI+: a plain GDI round rect (jagged, but there)
        let b = CreateSolidBrush((argb >> 16 & 255) | (argb & 0xFF00) | (argb & 255) << 16);
        let (ob, op) = (SelectObject(dc, b), SelectObject(dc, GetStockObject(NULL_PEN)));
        RoundRect(dc, x as i32, y as i32, (x + w) as i32 + 1, (y + h) as i32 + 1, d as i32, d as i32);
        SelectObject(dc, ob);
        SelectObject(dc, op);
        DeleteObject(b);
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    let d = d.min(w).min(h).max(0.5);
    let mut path: *mut GpPath = null_mut();
    GdipCreatePath(FillModeAlternate, &mut path);
    if square_top {
        // straight across the top edge, round at the bottom
        windows_sys::Win32::Graphics::GdiPlus::GdipAddPathLine(path, x, y, x + w, y);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    } else {
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    }
    GdipClosePathFigure(path);
    let mut br: *mut GpSolidFill = null_mut();
    GdipCreateSolidFill(argb, &mut br);
    GdipFillPath(g, br as *mut GpBrush, path);
    GdipDeleteBrush(br as *mut GpBrush);
    GdipDeletePath(path);
    GdipDeleteGraphics(g);
}

struct Fonts {
    big: HFONT,
    semi: HFONT,
    title: HFONT,
    small: HFONT,
    glyph: HFONT,
    art: HFONT,
}

thread_local! {
    static FONTS: RefCell<Option<(Fonts, u32)>> = const { RefCell::new(None) };
}

/// The island's fonts, made again when the scale changes.
unsafe fn island_fonts() -> Fonts {
    let key = SCALE.get().to_bits();
    FONTS.with_borrow_mut(|f| {
        if f.as_ref().is_none_or(|(_, k)| *k != key) {
            if let Some((old, _)) = f.take() {
                for h in [old.big, old.semi, old.title, old.small, old.glyph, old.art] {
                    DeleteObject(h);
                }
            }
            // always the system sans (Segoe UI Variable / Segoe UI): the island looks modern in every style, colours still follow it
            let (face, gface) = (wide(winrust_common::style::sans_face()), wide(winrust_common::style::icon_face()));
            let font = |f: &[u16], px: i32, wt: i32| CreateFontW(-sc(px), 0, 0, 0, wt, 0, 0, 0, 1, 0, 0, 5, 0, f.as_ptr());
            *f = Some((Fonts { big: font(&face, 30, 600), semi: font(&face, 14, 600), title: font(&face, 15, 600), small: font(&face, 13, 400), glyph: font(&gface, 16, 400), art: font(&gface, 22, 400) }, key));
        }
        let (x, _) = f.as_ref().unwrap();
        Fonts { big: x.big, semi: x.semi, title: x.title, small: x.small, glyph: x.glyph, art: x.art }
    })
}

/// The pointer in window px, if it is over the island's rectangle.
unsafe fn pointer_in(hwnd: HWND) -> Option<(i32, i32)> {
    let mut p: POINT = zeroed();
    let mut r: RECT = zeroed();
    GetCursorPos(&mut p);
    GetWindowRect(hwnd, &mut r);
    (p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom).then(|| (p.x - r.left, p.y - r.top))
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if wp == TIMER => {
            // the hover follows the pointer itself: WM_MOUSELEAVE misses a pointer that leaves while the window shrinks
            let over = pointer_in(h);
            let (w, hh) = ST.with_borrow(|s| (sc(s.w as i32), sc(s.h as i32)));
            let hot = over.filter(|_| has_controls(hh)).and_then(|(x, y)| media_buttons(w, hh).iter().position(|r| hit(r, x, y))).map_or(-1, |i| i as i32);
            let changed = ST.with_borrow_mut(|s| {
                let hover = over.is_some() && s.alpha > 0.5;
                let c = s.hover != hover || s.hot != hot;
                if hover && !s.hover {
                    s.folded = false; // hovering a folded line opens it again
                }
                (s.hover, s.hot) = (hover, hot);
                c
            });
            let moving = step() || changed;
            // full frame rate only while the shape moves; the equalizer alone gets 20 fps; at rest once a second
            let (hover, alpha) = ST.with_borrow(|s| (s.hover, s.alpha));
            let shape_moves = ST.with_borrow(|s| s.vw.abs() > 1.0 || s.vh.abs() > 1.0 || (s.alpha > 0.0 && s.alpha < 1.0));
            let ms = if shape_moves || changed {
                FRAME_MS
            } else if moving {
                50 // only the equalizer moves
            } else if hover {
                FRAME_MS * 4 // watching the pointer over the buttons
            } else {
                retop(h);
                IDLE_MS
            };
            // the media is read on time whatever moves: the equalizer's 50 ms ticks used to skip the poll for good
            let t = now();
            if ST.with_borrow(|s| t.saturating_sub(s.last_poll) >= POLL_MS) {
                ST.with_borrow_mut(|s| s.last_poll = t);
                poll_media();
            }
            if !on() && alpha == 0.0 {
                KillTimer(h, TIMER); // switched off: nothing runs until update() is called again
            } else {
                SetTimer(h, TIMER, ms, None);
            }
            0
        }
        WM_MEDIA => {
            SetTimer(h, TIMER, FRAME_MS, None); // the new track (and its 3 s peek) at once
            0
        }
        WM_MOUSEMOVE => {
            SetTimer(h, TIMER, FRAME_MS, None); // react at once
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16 & 0xFFFF) as i16 as i32);
            let (w, hh) = ST.with_borrow(|s| (sc(s.w as i32), sc(s.h as i32)));
            let button = (has_controls(hh) && media().is_some()).then(|| media_buttons(w, hh).iter().position(|r| hit(r, x, y))).flatten();
            match button {
                Some(i) => crate::quick::media(i as u8),
                None => ST.with_borrow_mut(|s| {
                    s.pinned = !s.pinned;
                    s.folded = false;
                }),
            }
            SetTimer(h, TIMER, FRAME_MS, None);
            0
        }
        WM_RBUTTONUP => {
            ST.with_borrow_mut(|s| {
                s.folded = true;
                s.pinned = false;
                s.peek_until = 0;
                s.hover = false;
            });
            SetTimer(h, TIMER, FRAME_MS, None);
            0
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(null_mut(), IDC_HAND));
            1
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

/// Wakes the island for a change it should show at once (fullscreen came or went); does nothing while it is off.
pub(crate) unsafe fn wake() {
    let h = ST.with_borrow(|s| s.hwnd);
    if !h.is_null() {
        retop(h);
        SetTimer(h, TIMER, FRAME_MS, None);
    }
}

/// Another app may have put itself in the top band: take the top again (no move, no size, no activation).
unsafe fn retop(h: HWND) {
    if ST.with_borrow(|s| s.shown) {
        SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_pin_and_peek_open_it() {
        for (hover, pinned, peek) in [(true, false, false), (false, true, false), (false, false, true)] {
            assert_eq!(target(hover, pinned, false, peek, true, false), Size::Expanded);
        }
        // a hover wins over a fold (the proc clears the fold on hover anyway)
        assert_eq!(target(true, false, true, false, false, true), Size::Expanded);
    }

    #[test]
    fn folds_when_asked_or_idle_with_slim_on() {
        assert_eq!(target(false, false, true, false, false, true), Size::Slim);
        assert_eq!(target(false, false, false, false, true, false), Size::Slim);
        // music keeps it compact even with slim on
        assert_eq!(target(false, false, false, false, true, true), Size::Compact);
        assert_eq!(target(false, false, false, false, false, false), Size::Compact);
    }

    #[test]
    fn spring_settles_on_the_target() {
        let (mut x, mut v) = (0.0f32, 0.0f32);
        let mut peak = 0.0f32;
        for _ in 0..120 {
            (x, v) = spring(x, v, 100.0, 1.0 / 60.0);
            peak = peak.max(x);
        }
        assert!((x - 100.0).abs() < 0.5, "x = {x}");
        assert!(peak < 110.0, "overshoots too much: {peak}");
    }

    #[test]
    fn media_buttons_sit_inside_the_expanded_island() {
        let (w, h) = (380, 124);
        let b = media_buttons(w, h);
        assert!(b[0].right <= b[1].left && b[1].right <= b[2].left);
        assert!(b.iter().all(|r| r.left >= 0 && r.right <= w && r.top >= 0 && r.bottom <= h));
    }
}
