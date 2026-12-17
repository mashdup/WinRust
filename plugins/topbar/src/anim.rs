//! topbar: easing, hover and press animation, the bar sliding in and out.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

thread_local! {
    pub(super) static BAR_T: Cell<u64> = const { Cell::new(0) };
    pub(super) static PRESS: Cell<(i32, u64)> = const { Cell::new((i32::MIN, 0)) }; // last clicked element and when
}

pub(super) fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 255) as f32, ((b >> s) & 255) as f32);
        (x + (y - x) * t) as u32
    };
    ch(0) | ch(8) << 8 | ch(16) << 16
}

pub(super) fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

pub(super) unsafe fn now_ms() -> u64 {
    GetTickCount64()
}

/// Eased 0..1 hover value of one element: glides toward `on` (1) / off (0) instead of jumping. Sets BUSY while it moves,
/// the painter then schedules another frame.
pub(super) unsafe fn hv(key: i32, on: bool) -> f32 {
    let now = now_ms();
    let target = if on { 1.0 } else { 0.0 };
    let v = HV.with_borrow_mut(|m| {
        let e = m.entry(key).or_insert((0.0, now));
        let dt = now.saturating_sub(e.1).min(50) as f32; // a long pause must not make the first frame jump
        e.1 = now;
        let (up, down) = if mac() { (85.0, 150.0) } else { (130.0, 180.0) };
        e.0 = if e.0 < target { (e.0 + dt / up).min(target) } else { (e.0 - dt / down).max(target) };
        e.0
    });
    if v != target {
        BUSY.set(true);
    }
    ease(v)
}

/// Rounded highlight that fades in and out; `from` is the colour it sits on. A click also flashes it in the accent colour.
pub(super) unsafe fn glow(dc: HDC, key: i32, on: bool, r: RECT, from: u32, to: u32, rad: i32) {
    // The notification area is a single selection. Never retain a trail across cells.
    let tray = (TAPP..TAPP + 100).contains(&key);
    let t = if tray { on as u8 as f32 } else { hv(key, on) };
    let p = if tray && !on { 0.0 } else { press_t(key) };
    if t > 0.01 || p > 0.0 {
        fill(dc, r, mix(mix(from, to, t), pal().accent, 0.5 * p), rad);
    }
}

/// Marks `key` as just clicked / dropped on: its highlight flashes and its icon squeezes for a moment.
pub(super) unsafe fn press(key: i32) {
    PRESS.set((key, now_ms()));
}

/// 1.0 right after the click, easing to 0 over 320 ms (keeps the painter running meanwhile).
pub(super) unsafe fn press_t(key: i32) -> f32 {
    let (k, t0) = PRESS.get();
    let t = now_ms().saturating_sub(t0) as f32 / 320.0;
    if k != key || t >= 1.0 {
        return 0.0;
    }
    BUSY.set(true);
    (1.0 - t) * (1.0 - t)
}

/// How far the bar sits below its place: it rises in at start and drops out of the way (and back) when a fullscreen
/// window takes the screen.
pub(super) fn bar_off() -> i32 {
    // the dock decelerates into place and accelerates away (a pointer at the edge sees it move at once)
    if leans() {
        return 0; // it lies down where it stands
    }
    let p = BAR_P.get();
    let e = if mac_dock() { 1.0 - (1.0 - p) * (1.0 - p) * (1.0 - p) } else { ease(p) };
    ((1.0 - e) * (bar_h() + dock_gap()) as f32) as i32
}

/// The dock gets out of an app's way by lying down into its notch instead of sliding off the screen (the setting).
/// A fullscreen game or video still makes it slide: nothing of it is to be left there.
fn leans() -> bool {
    shelf::on() && !FULLSCREEN.load(Relaxed)
}

/// How far the dock lies down (0 it stands, 1 flat) when its way out or in is `p` done.
pub(crate) fn lie(p: f32) -> f32 {
    (1.0 - p) * (1.0 - p)
}

/// 0 below `a`, 1 above `b`, smooth between.
pub(crate) fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

thread_local! {
    static SLID_ONCE: Cell<bool> = const { Cell::new(false) }; // the dock has slid in before (it has a frame to show)
    pub(super) static EDGE: Cell<(bool, u64)> = const { Cell::new((false, 0)) }; // (the dock hides where it is now, after this many ms): for edge_watch
}

/// The pointer at the screen's edge brings a hidden dock back, and a pointer gone from it sends it away: looked at
/// 50 times a second while either can happen. fs_update's own look, four times a second, made the dock answer up to a
/// quarter of a second late. It only reads the pointer; what lies under the dock is fs_update's to find out.
pub(super) unsafe fn edge_watch(hwnd: HWND) {
    let (hides, delay) = EDGE.get();
    if !hides || FULLSCREEN.load(Relaxed) {
        KillTimer(hwnd, 44);
        EDGE.set((false, delay)); // fs_update starts it again
        return;
    }
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    let (sw, sh, now) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), now_ms());
    let on_primary = pt.x >= 0 && pt.x < sw && pt.y >= 0 && pt.y < sh;
    // hidden: the last rows of the screen; shown: anywhere over the dock's strip
    let over = (on_primary && (pt.y >= sh - sc(2).max(1) || (pt.y >= sh - bar_h() - dock_gap() && BAR_P.get() > 0.0))) || shelf::under(pt);
    if over || fly::any_open() || tray_in_use() || thumbs::preview_of() != NONE {
        DESK_T.set(now); // (previews close by themselves once the pointer has left them)
    }
    let desk = now.saturating_sub(DESK_T.get()) >= delay;
    if DESK_HIDE.swap(desk, Relaxed) != desk {
        bar_anim(hwnd);
        bar_step(hwnd); // the first step now, not a timer tick later
    }
}

pub(super) unsafe fn bar_anim(hwnd: HWND) {
    BAR_T.set(now_ms());
    SetTimer(hwnd, 5, 15, None);
}

pub(super) unsafe fn bar_step(hwnd: HWND) {
    // hides for a fullscreen game or video, and with "auto-hide" on while the pointer is away (never otherwise: not over the desktop, not in any style)
    // (and the macOS dock while it lies over an app that fills the screen: mac::covered)
    let target = if FULLSCREEN.load(Relaxed) || ((i18n::style::autohide() || mac_dock()) && DESK_HIDE.load(Relaxed)) { 0.0 } else { 1.0 };
    let now = now_ms();
    let dt = now.saturating_sub(BAR_T.replace(now)).min(50) as f32;
    let p = BAR_P.get();
    // the dock answers the pointer: in in a fifth of a second, out in a seventh (WinRust's bar keeps its calmer pace)
    let (rise, fall) = if mac_dock() { (200.0, 150.0) } else { (380.0, 240.0) };
    let p = if p < target { (p + dt / rise).min(target) } else { (p - dt / fall).max(target) };
    BAR_P.set(p);
    if mac_dock() {
        // lying down or standing up, as far as it has come (before anything is painted: the first frame leans too)
        liquid::tilt(hwnd, if leans() { lie(p) } else { 0.0 });
    }
    let shown = p > 0.0 && IsWindowVisible(hwnd) == 0;
    if shown {
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    let (px, py) = bar_pos();
    // on top of the other topmost windows only when it comes back; sliding away must not raise it over a fullscreen game
    SetWindowPos(hwnd, HWND_TOPMOST, px, py, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | if shown { 0 } else { SWP_NOZORDER });
    if shown && mac_dock() && !SLID_ONCE.replace(true) {
        // the first time it has no frame to slide in with: drawn before it moves
        liquid::refresh(hwnd);
        RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_UPDATENOW);
    }
    shelf::update(); // the notch comes as the dock goes
    if mac_dock() && (shown || p == target) {
        mac::corner_place(hwnd); // the desktop corner comes and goes with the dock, not a second later
    }
    if p == target {
        KillTimer(hwnd, 5);
        if p == 1.0 && mac_dock() {
            // It came back over something else than it left: the glass looks at what is behind it again. Only now:
            // looking and bending take 50 ms, which the slide used to wait for before its first step.
            liquid::refresh(hwnd);
        }
        InvalidateRect(hwnd, null(), 0); // a bar first painted off screen got no WM_PAINT: per-pixel it would stay blank
        if p == 0.0 {
            ShowWindow(hwnd, SW_HIDE); // not just moved away: a hidden bar cannot cover a game
            mac::corner_hide();
        }
    }
}
