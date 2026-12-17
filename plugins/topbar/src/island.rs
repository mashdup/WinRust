//! topbar: the island, a small black pill in the middle of the top of the primary screen that stays out of the way.
//! At rest it is a tiny dim line (or nothing, or a pill with the clock: the setting), and clicks go through it.
//! It grows by itself only to say that something changed, for a second or two and still click-through:
//! the volume, the brightness, Caps Lock, the sound output, the charger, a new track, a reminder, a timer that ran out.
//! It opens when the pointer rests on the top edge of the screen over it: the track with its position and
//! previous / play-pause / next, or the time and date, and four buttons (mute, next sound output, screenshot, timer).
//! A click keeps it open (a second click lets it go), a right click closes it. It hides while a fullscreen app runs.
//!
//! The window is layered with per-pixel alpha (UpdateLayeredWindow): GDI draws the content on an opaque canvas,
//! GDI+ draws the pill's anti-aliased outline as a mask, and the mask becomes the alpha, so the corners stay smooth at
//! any size (a window region would be jagged).
use super::*;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetKeyState};

const CLASS: &str = "topbar_island";
const TIMER: usize = 1;
const SNIP_TIMER: usize = 2; // the screenshot starts once the island is off the screen
const FRAME_MS: u32 = 16;
const WATCH_MS: u32 = 100; // at rest: the pointer, the volume and the timer are looked at this often; nothing is drawn
const POLL_MS: u64 = 1500; // an open island reads the media at least this often, whatever moves (the events below are faster)
const POLL_REST_MS: u64 = 6000; // a closed one only as a net under those events: each read costs some 10 ms of processor
const DWELL_MS: u64 = 240; // the pointer rests on the edge this long before the island opens: passing by does nothing
const GRACE_MS: u64 = 220; // and may leave an open island this long without closing it
const IDLE_MS: u64 = 5000; // a pointer that lies still on the open island this long closes it: a player hides the pointer where it was left
const PIN_MS: u64 = 10_000; // a click keeps it open this long after the pointer last moved on it, or left
const WM_MEDIA: u32 = WM_APP + 41; // a media event came in: show it now
const WM_KEYS: u32 = WM_APP + 42; // from the keyboard hook: wp 0 = a volume key, 1 = Caps Lock went down
const WM_CAPS: u32 = WM_APP + 43; // Caps Lock after that key: wp 1 = on

// sizes in logical px (width, height)
const NUB: (f32, f32) = (36.0, 4.0); // at rest
const COMPACT: (f32, f32) = (92.0, 24.0); // the clock (when asked for), a running timer
const COMPACT_WIDE: (f32, f32) = (172.0, 24.0); // the clock pill while music plays: the equalizer and the title
const HUD: (f32, f32) = (196.0, 28.0); // a change, shown for a moment
const EXPANDED: (f32, f32) = (304.0, 106.0); // with a player: track, position, controls
const EXPANDED_IDLE: (f32, f32) = (288.0, 82.0); // nothing playing: the time, the buttons, the date
const TOP_GAP: f32 = 5.0; // above a floating island
const NOTCH_EXTRA: f32 = 4.0; // a notch is a little taller: its top half sits under the screen edge
const NUB_ALPHA: f32 = 0.5;

const G_NOTE: &str = "\u{EC4F}";
const G_BELL: &str = "\u{EA8F}";
const G_KEYS: &str = "\u{E765}";
const G_SUN: &str = "\u{E706}";
const G_MUTE: &str = "\u{E74F}";
const G_OUTPUT: &str = "\u{E7F5}";
const G_SHOT: &str = "\u{E722}";
const G_TIMER: &str = "\u{E916}";

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Size {
    Hidden,
    Nub,
    Compact,
    Hud,
    Expanded,
}

/// What the open island's buttons do.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Btn {
    Seek,
    Prev,
    Play,
    Next,
    Mute,
    Output,
    Shot,
    Timer,
}

/// A change the island shows for a moment: an icon with a level (0..100) or, when the level is -1, a line of text.
struct Hud {
    glyph: &'static str,
    text: String,
    level: i32,
    until: u64,
}

struct State {
    hwnd: HWND,
    // the animated shape: current and velocity of width and height, logical px
    w: f32,
    h: f32,
    vw: f32,
    vh: f32,
    alpha: f32,       // the line at rest is dim, the rest opaque; 0 = off, hidden, or a fullscreen app
    hover: bool,      // the pointer opened it (after resting on the edge) and is still there
    pinned: bool,     // a click keeps it open, for PIN_MS
    block: bool,      // a right click or a still pointer closed it: it stays closed until the pointer has left
    enter: u64,       // when the pointer came into the island's zone (0: it is not there)
    left: u64,        // when it left
    pt: (i32, i32),   // where the pointer was last seen on the island
    moved: u64,       // and when it last moved there
    hot: Option<Btn>, // the button under the pointer
    hud: Option<Hud>,
    track: String, // the last title seen, to notice a new one
    phase: f32,    // the equalizer's animation clock
    shown: bool,
    through: bool,   // clicks go through the window (always, unless it is open)
    dirty: bool,     // something it shows changed: draw at the next step
    last_frame: u64, // the tick of the last animation step: the spring runs on real time
    last_draw: u64,
    last_poll: u64,
    last_watch: u64,
    last_top: u64,
    burst: u64,     // a volume key was pressed: look often until this tick
    timer_end: u64, // the tick the timer runs out at, 0 = no timer
    // what watch() saw last, to notice a change
    vol: Option<(i32, bool)>,
    out: String,
    ac: Option<bool>,
    bright: Option<i32>,
    no_lcd: bool,
    last_bright: u64,
}

thread_local! {
    static ST: RefCell<State> = const { RefCell::new(State {
        hwnd: null_mut(), w: 0.0, h: 0.0, vw: 0.0, vh: 0.0, alpha: 0.0, hover: false, pinned: false, block: false, enter: 0, left: 0, pt: (0, 0), moved: 0,
        hot: None, hud: None, track: String::new(), phase: 0.0, shown: false, through: true, dirty: false, last_frame: 0, last_draw: 0,
        last_poll: 0, last_watch: 0, last_top: 0, burst: 0, timer_end: 0, vol: None, out: String::new(), ac: None, bright: None,
        no_lcd: false, last_bright: 0,
    }) };
}
static POLLING: AtomicBool = AtomicBool::new(false);
static HWND_ISL: AtomicIsize = AtomicIsize::new(0); // for the media events' threads and the keyboard hook

impl State {
    fn flash(&mut self, glyph: &'static str, text: String, level: i32, ms: u64) {
        self.hud = Some(Hud { glyph, text, level, until: now() + ms });
        self.dirty = true;
    }
}

fn on() -> bool {
    crate::opt(Opt::Island) != 0
}
fn notch() -> bool {
    crate::opt(Opt::IslandNotch) != 0
}
/// What is left at rest: 0 the line, 1 nothing, 2 a pill with the clock.
fn rest_mode() -> u32 {
    crate::opt(Opt::IslandRest).min(2)
}
/// It shows changes by itself.
fn hud_on() -> bool {
    on() && crate::opt(Opt::IslandQuiet) == 0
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
    // the bar's own look at the window in front comes first: Windows' answer below needs Explorer's taskbar, which is
    // not there under WinRust (it then says nothing at all, and the island stood over videos and games)
    if FULLSCREEN.load(Relaxed) {
        return true;
    }
    thread_local! { static FS: Cell<(u64, bool)> = const { Cell::new((0, false)) }; }
    let (at, v) = FS.get();
    if now().saturating_sub(at) < 500 {
        return v;
    }
    let v = crate::quns_fullscreen();
    FS.set((now(), v));
    v
}

/// Does the open island stay open? `over`: the pointer is on it; `quiet`: ms since the pointer last moved there, or
/// since it left; `pinned`: a click asked to keep it. Nothing keeps it open for good.
pub(crate) fn stays_open(over: bool, quiet: u64, pinned: bool) -> bool {
    quiet < if pinned { PIN_MS } else if over { IDLE_MS } else { GRACE_MS }
}

/// Which size the island wants now. Pure, so the rules have tests. `open`: the pointer opened it or a click keeps it
/// open; `hud`: it has a change to show; `rest`: the setting (rest_mode); `covered`: a maximized window is under it.
pub(crate) fn target(open: bool, hud: bool, rest: u32, timer: bool, covered: bool) -> Size {
    if open {
        Size::Expanded
    } else if hud {
        Size::Hud
    } else if timer {
        Size::Compact // its countdown: the user asked for it
    } else {
        match rest {
            1 => Size::Hidden,
            2 if !covered => Size::Compact,
            _ => Size::Nub, // also the clock pill over a maximized window: it would sit on the title bar or the tabs
        }
    }
}

fn dims(s: Size, wide: bool, has_media: bool) -> (f32, f32) {
    let (w, h) = match s {
        Size::Hidden => (NUB.0, 2.0),
        Size::Nub => NUB,
        Size::Compact if wide => COMPACT_WIDE,
        Size::Compact => COMPACT,
        Size::Hud => HUD,
        Size::Expanded if has_media => EXPANDED,
        Size::Expanded => EXPANDED_IDLE,
    };
    // the notch's extra height is for what it shows; the line at rest stays as thin as it is
    (w, h + if notch() && !matches!(s, Size::Hidden | Size::Nub) { NOTCH_EXTRA } else { 0.0 })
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
    edge_y() + if notch() { 0 } else { sc(TOP_GAP as i32) }
}

/// The y the island's zone starts at: the screen's top edge, or the lower edge of a bar that is there.
unsafe fn edge_y() -> i32 {
    if at_top() { bar_h() } else { 0 }
}

/// The open island's buttons, in window px. With a player: its position line and previous, play / pause, next at the
/// left of the bottom row. Always: mute, the next sound output, a screenshot and the timer (wider while it runs: it
/// shows the time left) at the right, in the bottom row with a player and beside the clock without one.
pub(crate) fn buttons(w: i32, h: i32, has_media: bool, timer: bool) -> Vec<(RECT, Btn)> {
    let mut v = Vec::with_capacity(8);
    let cy = h - sc(if has_media { 22 } else { 57 });
    let sq = |x: i32, d: i32| RECT { left: x, top: cy - d / 2, right: x + d, bottom: cy - d / 2 + d };
    if has_media {
        v.push((RECT { left: sc(14), top: h - sc(53), right: w - sc(14), bottom: h - sc(39) }, Btn::Seek));
        v.push((sq(sc(14), sc(26)), Btn::Prev));
        v.push((sq(sc(46), sc(30)), Btn::Play));
        v.push((sq(sc(82), sc(26)), Btn::Next));
    }
    let tw = sc(if timer { 54 } else { 26 });
    let mut x = w - sc(14) - tw;
    v.push((RECT { left: x, top: cy - sc(13), right: x + tw, bottom: cy - sc(13) + sc(26) }, Btn::Timer));
    for b in [Btn::Shot, Btn::Output, Btn::Mute] {
        x -= sc(32);
        v.push((sq(x, sc(26)), b));
    }
    v
}

/// The open island is tall enough for its buttons (they appear once it has grown).
fn has_controls(h: i32) -> bool {
    h > sc(68)
}

fn hit(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn mmss(ms: i64) -> String {
    let s = (ms / 1000).max(0);
    format!("{}:{:02}", s / 60, s % 60)
}

/// Where the track is now: a playing one has moved on since its position was read.
fn pos_now(m: &crate::quick::Media) -> i64 {
    let on = if m.playing { crate::quick::wall_ms().saturating_sub(m.at) as i64 } else { 0 };
    (m.pos + on).clamp(0, m.len.max(0))
}

/// Creates the window once (on the bar's thread) and shows or hides it for the setting. Safe to call any time.
pub(crate) unsafe fn update() {
    if ST.with_borrow(|s| s.hwnd.is_null()) {
        if !on() {
            return; // nothing to make until it is switched on
        }
        let hi = GetModuleHandleW(null());
        let class = wide(CLASS);
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..zeroed() });
        // click-through until it is opened: at rest and while it shows a change it must never take a click
        let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
        let h = CreateWindowExW(ex, class.as_ptr(), null(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), hi, null());
        if h.is_null() {
            return;
        }
        ST.with_borrow_mut(|s| {
            s.hwnd = h;
            HWND_ISL.store(h as isize, Relaxed);
            (s.w, s.h) = (NUB.0 * 0.5, 2.0); // grows in from a dot
        });
    }
    poll_media();
    watch_media();
    let h = ST.with_borrow_mut(|s| {
        s.dirty = true;
        s.hwnd
    });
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
            if let Some(s) = crate::quick::preferred_session(m) {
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

/// A maximized window is under the island (on this screen, in front). Our own menus and the bar do not count:
/// the answer stays what it was while one of them has the focus.
unsafe fn covered() -> bool {
    thread_local! { static LAST: Cell<bool> = const { Cell::new(false) }; }
    let fg = GetForegroundWindow();
    let mut pid = 0;
    GetWindowThreadProcessId(fg, &mut pid);
    if fg.is_null() || pid == std::process::id() {
        return LAST.get();
    }
    let mut r: RECT = zeroed();
    GetWindowRect(fg, &mut r);
    let cx = GetSystemMetrics(SM_CXSCREEN) / 2;
    let v = IsZoomed(fg) != 0 && r.left <= cx && r.right > cx && r.top <= top_y() && r.bottom > top_y() + sc(16);
    LAST.set(v);
    v
}

/// A line the island shows for a few seconds. Does nothing while the island, or its showing of changes, is off,
/// and on any thread but the bar's.
fn announce(glyph: &'static str, text: &str, ms: u64) {
    if !hud_on() {
        return;
    }
    let h = ST.with_borrow_mut(|s| {
        if !s.hwnd.is_null() {
            s.flash(glyph, text.to_string(), -1, ms);
        }
        s.hwnd
    });
    if !h.is_null() {
        unsafe { SetTimer(h, TIMER, FRAME_MS, None) };
    }
}

/// A reminder fell due.
pub(crate) fn remind(text: &str) {
    announce(G_BELL, text, 6000);
}

/// A notification came in (the bar shows them itself when Explorer is not there to).
pub(crate) fn note(app: &str, text: &str) {
    let line = if text.is_empty() { app.to_string() } else { format!("{app}: {}", text.lines().next().unwrap_or("")) };
    announce(G_BELL, &line, 4000);
}

/// From the keyboard hook's thread: a volume key (0) or Caps Lock (1) went down.
pub(crate) fn keys(kind: usize) {
    let h = HWND_ISL.load(Relaxed) as HWND;
    if !h.is_null() {
        unsafe { PostMessageW(h, WM_KEYS, kind, 0) };
    }
}

fn vol_glyph(pct: i32) -> &'static str {
    match pct {
        0 => "\u{E992}",
        1..=33 => "\u{E993}",
        34..=66 => "\u{E994}",
        _ => "\u{E995}",
    }
}

/// Looks for what the island shows by itself: the volume, the sound output, the charger, the brightness, the timer.
/// Cheap (no drawing, nothing asked of another process but the screen's brightness twice a second), called about
/// ten times a second.
unsafe fn watch(t: u64) {
    let rang = ST.with_borrow_mut(|s| {
        let rang = s.timer_end != 0 && t >= s.timer_end;
        if rang {
            s.timer_end = 0;
            s.flash(G_TIMER, t!("Таймер закончился", "Timer finished").to_string(), -1, 6000);
        }
        rang
    });
    if rang {
        windows_sys::Win32::System::Diagnostics::Debug::MessageBeep(0x40);
    }
    if !hud_on() {
        return;
    }
    // The bar reads the volume once a second and whenever it changes it itself: that copy costs nothing. Asking the
    // sound device takes 5 ms, so it is asked only in the half second after a volume key, when the answer is news.
    if ST.with_borrow(|s| t < s.burst) {
        read_volume();
    }
    let vol = Some(VOL.get()).filter(|v| v.0 >= 0);
    let name = OUTPUT_NAME.with_borrow(Clone::clone);
    let (pct, ac) = BAT.get();
    let bright = ST.with_borrow(|s| !s.no_lcd && t.saturating_sub(s.last_bright) >= 500).then(crate::fly::brightness_fast);
    ST.with_borrow_mut(|s| {
        let open = s.hover || s.pinned; // an open island shows these in its own buttons
        if let Some(v) = vol {
            if s.out != name {
                if !s.out.is_empty() && !name.is_empty() && !open {
                    s.flash(G_OUTPUT, name.clone(), -1, 2400);
                }
                s.out = name;
            } else if s.vol.is_some_and(|old| old != v) && !open {
                if v.1 {
                    s.flash(G_MUTE, t!("Без звука", "Muted").to_string(), -1, 1600);
                } else {
                    s.flash(vol_glyph(v.0), String::new(), v.0, 1600);
                }
            }
            s.vol = Some(v);
        }
        let plugged = pct >= 0 && s.ac.is_some_and(|a| a != ac);
        if plugged && !open {
            let what = if ac { t!("Заряжается", "Charging") } else { t!("От батареи", "On battery") };
            s.flash(if ac { "\u{E83E}" } else { "\u{E83F}" }, format!("{what} {pct}%"), -1, 2400);
        }
        if pct >= 0 {
            s.ac = Some(ac);
        }
        if let Some(b) = bright {
            s.last_bright = t;
            match b {
                // the panel has one brightness on the charger and one on the battery: plugging in is not a change of it
                Some(b) => {
                    if s.bright.is_some_and(|old| old != b) && !open && !plugged {
                        s.flash(G_SUN, String::new(), b, 1600);
                    }
                    s.bright = Some(b);
                }
                None => s.no_lcd = true, // no such panel: do not ask again
            }
        }
    });
}

/// One frame: the spring, the fade, the window's place, the drawing; returns whether anything still moves.
unsafe fn step(fs: bool) -> bool {
    let m = media();
    let playing = m.as_ref().is_some_and(|m| m.playing);
    let t = now();
    let cov = covered();
    let show = hud_on();
    let (hwnd, moving, draw) = ST.with_borrow_mut(|s| {
        // a new track is named for a moment
        let title = m.as_ref().map(|m| m.title.clone()).unwrap_or_default();
        if !title.is_empty() && title != s.track && !s.track.is_empty() && show && !(s.hover || s.pinned) {
            s.flash(G_NOTE, title.clone(), -1, 2600);
        }
        s.track = title;
        if s.hud.as_ref().is_some_and(|h| t >= h.until) {
            s.hud = None;
            s.dirty = true;
        }
        let timer = s.timer_end != 0;
        let size = target(s.hover || s.pinned, s.hud.is_some(), rest_mode(), timer, cov);
        let wide = playing && !timer;
        let (tw, th) = dims(size, wide, m.is_some());
        // real elapsed time: a late WM_TIMER must not slow the animation down (clamped after a rest)
        let dt = (t.saturating_sub(s.last_frame) as f32 / 1000.0).clamp(0.004, 0.05);
        s.last_frame = t;
        (s.w, s.vw) = spring(s.w, s.vw, tw, dt);
        (s.h, s.vh) = spring(s.h, s.vh, th, dt);
        let ta = match size {
            _ if !on() || fs => 0.0,
            Size::Hidden => 0.0,
            Size::Nub => NUB_ALPHA,
            _ => 1.0,
        };
        s.alpha += (ta - s.alpha) * 0.3;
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
        // the equalizer moves in the clock pill while music plays; an open island is drawn while the pointer is on it anyway
        let animating = !settled || (wide && size == Size::Compact && s.alpha > 0.0);
        // at rest the clock and the countdown are drawn once a second; the line never changes (drawn again now and
        // then all the same: the colours or the screen's scale may have)
        let every = if matches!(size, Size::Nub | Size::Hidden) { 10_000 } else { 1000 };
        let draw = animating || s.dirty || s.hover || t.saturating_sub(s.last_draw) >= every;
        if draw {
            s.last_draw = t;
            s.dirty = false;
        }
        (s.hwnd, animating, draw)
    });
    let alpha = ST.with_borrow(|s| s.alpha);
    if alpha <= 0.0 {
        if ST.with_borrow(|s| s.shown) {
            ShowWindow(hwnd, SW_HIDE);
            ST.with_borrow_mut(|s| s.shown = false);
        }
        return moving;
    }
    if draw {
        render(hwnd, m.as_ref());
    }
    moving
}

/// Today's next reminder, as "18:00 call mum".
fn next_reminder() -> Option<String> {
    let n = crate::rem::now();
    crate::rem::on_day((n.0, n.1, n.2)).into_iter().filter(|r| r.at > n).min_by_key(|r| r.at).map(|r| format!("{:02}:{:02} {}", r.at.3, r.at.4, r.text))
}

/// Draws the island into a 32-bit top-down DIB and hands it to the layered window.
unsafe fn render(hwnd: HWND, m: Option<&crate::quick::Media>) {
    let (lw, lh, alpha, phase, hot, timer_end) = ST.with_borrow(|s| (s.w, s.h, s.alpha, s.phase, s.hot, s.timer_end));
    let hud = ST.with_borrow(|s| s.hud.as_ref().map(|h| (h.glyph, h.text.clone(), h.level)));
    let (w, h) = (sc(lw.round() as i32).max(2), sc(lh.round() as i32).max(2));
    let sx = (GetSystemMetrics(SM_CXSCREEN) - w) / 2;
    let sy = top_y();

    let screen = GetDC(null_mut());
    let dc = CreateCompatibleDC(screen);
    let mut bi: BITMAPINFO = zeroed();
    bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..zeroed() };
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
    let radius = (h as f32).min(sc(if notch() { 40 } else { 52 }) as f32); // corner diameter: a capsule while small, soft corners when open
    pill_mask(dc, w, h, radius, notch());
    let mask: Vec<u8> = px.iter().map(|p| (p >> 8 & 0xFF) as u8).collect(); // green channel = coverage

    // 2. the content: the island keeps its own look — its own background colour (default black) and its own opacity
    let p = pal();
    let (_, _, pwhite, pdim, paccent) = if crate::mac() { (rgb(6, 6, 8), rgb(46, 46, 50), rgb(255, 255, 255), rgb(152, 152, 160), p.accent) } else { (p.bg, p.line, p.text, p.dim, p.accent) };
    let dib = |c: u32| (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255); // COLORREF -> DIB pixel
    let bg = i18n::style::island_color().unwrap_or(0x00_00_00); // the user's pick, RRGGBB
    let lum = (bg >> 16 & 255) as u32 * 299 + (bg >> 8 & 255) as u32 * 587 + (bg & 255) as u32 * 114;
    let (white, dim, accent) = if lum / 1000 > 128 { (rgb(0x1A, 0x1A, 0x1A), rgb(0x5A, 0x5A, 0x5A), paccent) } else { (pwhite, pdim, paccent) };
    let wash = |k: f32| mix(bg, white, k);
    let island_bg = 0xFF00_0000u32 | dib(bg); // opaque DIB pixel
    px.fill(island_bg);
    let inset = sc(1).max(1) as f32;
    let (iy, ih) = if notch() { (0.0, h as f32 - inset) } else { (inset, h as f32 - 2.0 * inset) };
    gp_rounded(dc, inset, iy, w as f32 - 2.0 * inset, ih, (radius - 2.0 * inset).max(1.0), notch(), island_bg);
    SetBkMode(dc, TRANSPARENT as i32);
    let fonts = island_fonts();
    let top_pad = if notch() { sc(NOTCH_EXTRA as i32) } else { 0 };
    let mid = top_pad + (h - top_pad) / 2;
    let (time, _) = clock_texts();
    let timer = timer_end != 0;
    let left_ms = timer_end.saturating_sub(now()) as i64 + 999;
    if lh > (COMPACT.1 + EXPANDED_IDLE.1) / 2.0 {
        // open
        let y = |v: i32| top_pad + sc(v);
        let btns = buttons(w, h, m.is_some(), timer);
        let muted = VOL.get().1;
        // what the button under the pointer does, in the place of the second line
        let label: Option<String> = match hot {
            Some(Btn::Seek) => m.filter(|m| m.len > 0).map(|m| format!("{} / {}", mmss(pos_now(m)), mmss(m.len))),
            Some(Btn::Mute) => Some(if muted { t!("Включить звук", "Unmute") } else { t!("Выключить звук", "Mute") }.to_string()),
            Some(Btn::Output) => Some(OUTPUT_NAME.with_borrow(|n| if n.is_empty() { t!("Устройство звука", "Sound output").to_string() } else { n.clone() })),
            Some(Btn::Shot) => Some(t!("Снимок экрана", "Screenshot").to_string()),
            Some(Btn::Timer) if timer => Some(t!("+5 мин, правый клик — стоп", "+5 min, right click stops").to_string()),
            Some(Btn::Timer) => Some(t!("Таймер: 5 мин", "Timer: 5 min").to_string()),
            _ => None,
        };
        match m {
            Some(m) => {
                // top row: a tile in the accent's tint, title over artist, the equalizer while it plays
                let art = RECT { left: sc(14), top: y(12), right: sc(50), bottom: y(48) };
                round_fill(dc, art, mix(bg, accent, 0.28), sc(18) as f32);
                SelectObject(dc, fonts.art);
                text(dc, G_NOTE, art, accent, DT_CENTER);
                let right = w - sc(if m.playing { 44 } else { 16 });
                SelectObject(dc, fonts.title);
                let title = if m.title.is_empty() { t!("Без названия", "Untitled", ja: "タイトルなし", pt: "Sem título", zh: "无标题", es: "Sin título", de: "Ohne Titel", fr: "Sans titre", tr: "Başlıksız", tw: "未命名") } else { &m.title };
                text(dc, title, RECT { left: sc(60), top: y(12), right, bottom: y(31) }, white, DT_LEFT);
                SelectObject(dc, fonts.small);
                text(dc, label.as_deref().unwrap_or(&m.artist), RECT { left: sc(60), top: y(31), right, bottom: y(47) }, dim, DT_LEFT);
                if m.playing {
                    equalizer(dc, w - sc(36), y(30), phase, accent);
                }
            }
            None => {
                // nothing playing: a big clock beside the buttons
                let end = btns.iter().map(|(r, _)| r.left).min().unwrap_or(w) - sc(6);
                SelectObject(dc, fonts.big);
                text(dc, &time, RECT { left: sc(16), top: y(8), right: end, bottom: y(42) }, white, DT_LEFT);
                // under them: the date and today's next reminder, the battery at the right
                let cy = h - sc(19);
                SelectObject(dc, fonts.small);
                match label {
                    Some(l) => text(dc, &l, RECT { left: sc(17), top: cy - sc(10), right: w - sc(16), bottom: cy + sc(10) }, dim, DT_LEFT),
                    None => {
                        let (pct, ac) = BAT.get();
                        let line2 = match next_reminder() {
                            Some(r) => format!("{}   {r}", long_date()),
                            None => long_date(),
                        };
                        text(dc, &line2, RECT { left: sc(17), top: cy - sc(10), right: w - sc(if pct >= 0 { 92 } else { 16 }), bottom: cy + sc(10) }, dim, DT_LEFT);
                        if pct >= 0 {
                            let bat_c = if ac { rgb(48, 209, 88) } else if pct <= 15 { rgb(255, 69, 58) } else { dim };
                            battery(dc, RECT { left: w - sc(100), top: cy - sc(10), right: w - sc(16), bottom: cy + sc(10) }, pct, ac, bat_c, dim, &fonts);
                        }
                    }
                }
            }
        }
        if has_controls(h) {
            for (r, b) in &btns {
                let d = (r.bottom - r.top) as f32;
                let is_hot = hot == Some(*b);
                SelectObject(dc, fonts.glyph);
                match b {
                    Btn::Seek => {
                        let Some(m) = m.filter(|m| m.len > 0) else { continue };
                        let (cy, th) = ((r.top + r.bottom) / 2, sc(if is_hot { 5 } else { 3 }).max(2));
                        let bar = RECT { left: r.left, top: cy - th / 2, right: r.right, bottom: cy - th / 2 + th };
                        round_fill(dc, bar, wash(0.18), th as f32);
                        let x = r.left + ((r.right - r.left) as i64 * pos_now(m) / m.len) as i32;
                        round_fill(dc, RECT { right: x.max(r.left + th), ..bar }, if is_hot { accent } else { wash(0.85) }, th as f32);
                    }
                    Btn::Play => {
                        round_fill(dc, *r, if is_hot { mix(accent, white, 0.15) } else { accent }, d);
                        text(dc, if m.is_some_and(|m| m.playing) { "\u{E769}" } else { "\u{E768}" }, *r, on_accent(), DT_CENTER);
                    }
                    Btn::Prev | Btn::Next => {
                        if is_hot {
                            round_fill(dc, *r, wash(0.16), d);
                        }
                        text(dc, if *b == Btn::Prev { "\u{E892}" } else { "\u{E893}" }, *r, white, DT_CENTER);
                    }
                    Btn::Timer if timer => {
                        round_fill(dc, *r, mix(bg, accent, if is_hot { 0.6 } else { 0.45 }), d);
                        SelectObject(dc, fonts.semi);
                        text(dc, &mmss(left_ms), *r, white, DT_CENTER);
                    }
                    _ => {
                        let lit = *b == Btn::Mute && muted;
                        round_fill(dc, *r, if lit { mix(bg, accent, if is_hot { 0.6 } else { 0.45 }) } else { wash(if is_hot { 0.22 } else { 0.11 }) }, d);
                        let g = match b {
                            Btn::Mute if muted => G_MUTE,
                            Btn::Mute => "\u{E767}",
                            Btn::Output => G_OUTPUT,
                            Btn::Shot => G_SHOT,
                            _ => G_TIMER,
                        };
                        text(dc, g, *r, white, DT_CENTER);
                    }
                }
            }
        }
    } else if h > sc(16) {
        if let Some((glyph, line1, level)) = hud {
            // a change: its icon, then a level or a line of text
            SelectObject(dc, fonts.glyph);
            text(dc, glyph, RECT { left: sc(9), top: top_pad, right: sc(33), bottom: h }, white, DT_CENTER);
            if level >= 0 {
                let (x0, x1, th) = (sc(38), w - sc(48), sc(4).max(2));
                let bar = RECT { left: x0, top: mid - th / 2, right: x1, bottom: mid - th / 2 + th };
                round_fill(dc, bar, wash(0.2), th as f32);
                if level > 0 {
                    round_fill(dc, RECT { right: (x0 + (x1 - x0) * level.min(100) / 100).max(x0 + th), ..bar }, white, th as f32);
                }
                SelectObject(dc, fonts.small);
                text(dc, &format!("{level}%"), RECT { left: w - sc(46), top: top_pad, right: w - sc(12), bottom: h }, dim, DT_RIGHT);
            } else {
                SelectObject(dc, fonts.semi);
                text(dc, &line1, RECT { left: sc(38), top: top_pad, right: w - sc(14), bottom: h }, white, DT_LEFT);
            }
        } else if timer {
            SelectObject(dc, fonts.glyph);
            text(dc, G_TIMER, RECT { left: sc(8), top: top_pad, right: sc(32), bottom: h }, accent, DT_CENTER);
            SelectObject(dc, fonts.semi);
            text(dc, &mmss(left_ms), RECT { left: sc(30), top: top_pad, right: w - sc(10), bottom: h }, white, DT_CENTER);
        } else if let Some(m) = m.filter(|m| m.playing) {
            // the clock pill with music: the equalizer on the left, the title on the right
            equalizer(dc, sc(12), mid, phase, accent);
            SelectObject(dc, fonts.small);
            text(dc, &m.title, RECT { left: sc(38), top: top_pad, right: w - sc(12), bottom: h }, white, DT_LEFT);
        } else {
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
    let t = display_now();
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
            *f = Some((Fonts { big: font(&face, 24, 600), semi: font(&face, 12, 600), title: font(&face, 13, 600), small: font(&face, 11, 400), glyph: font(&gface, 13, 400), art: font(&gface, 17, 400) }, key));
        }
        let (x, _) = f.as_ref().unwrap();
        Fonts { big: x.big, semi: x.semi, title: x.title, small: x.small, glyph: x.glyph, art: x.art }
    })
}

/// The pointer over the island, in window px. An open island keeps a margin around it and the strip up to the screen
/// edge. A closed one that shows something (a change, the clock, a countdown) takes its own rectangle and that strip;
/// the line at rest, or nothing at all, takes a short stretch of the very edge of the screen: the place a pointer
/// thrown at the top of the screen lands in, and nothing else is there.
unsafe fn pointer_in(hwnd: HWND, open: bool) -> Option<(i32, i32)> {
    let mut p: POINT = zeroed();
    GetCursorPos(&mut p);
    let edge = edge_y();
    let (shown, tall) = ST.with_borrow(|s| (s.shown, s.h >= 16.0));
    let mut r: RECT = zeroed();
    if shown {
        GetWindowRect(hwnd, &mut r);
    }
    if shown && (open || tall) {
        let m = if open { sc(8) } else { 0 };
        return (p.x >= r.left - m && p.x < r.right + m && p.y >= edge && p.y < r.bottom + m).then(|| (p.x - r.left, p.y - r.top));
    }
    let cx = GetSystemMetrics(SM_CXSCREEN) / 2;
    ((p.x - cx).abs() <= sc(28) && p.y >= edge && p.y < edge + sc(3).max(2)).then_some((-1, -1))
}

/// Clicks go through the island (on) or reach it (off).
unsafe fn set_through(h: HWND, on: bool) {
    if ST.with_borrow_mut(|s| std::mem::replace(&mut s.through, on)) != on {
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        SetWindowLongW(h, GWL_EXSTYLE, (if on { ex | WS_EX_TRANSPARENT } else { ex & !WS_EX_TRANSPARENT }) as i32);
    }
}

/// The sound goes to the next output in the list (with two of them: to the other one).
fn next_output() {
    let d = winrust_common::audio::devices(false);
    if d.len() > 1 {
        let cur = d.iter().position(|x| x.default).unwrap_or(0);
        winrust_common::audio::set_default(&d[(cur + 1) % d.len()].id);
    }
}

/// The button of the open island at this window point.
unsafe fn button_at(x: i32, y: i32) -> Option<(RECT, Btn)> {
    let (w, hh, timer) = ST.with_borrow(|s| (sc(s.w as i32), sc(s.h as i32), s.timer_end != 0));
    if !has_controls(hh) {
        return None;
    }
    buttons(w, hh, media().is_some(), timer).into_iter().find(|(r, _)| hit(r, x, y))
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if wp == TIMER => {
            let t = now();
            let fs = fullscreen_app();
            // The pointer is asked for, not waited for: the window takes no mouse messages while clicks go through it.
            let was_open = ST.with_borrow(|s| s.hover || s.pinned);
            let over = if on() && !fs { pointer_in(h, was_open) } else { None };
            let hot = over.filter(|_| was_open).and_then(|(x, y)| button_at(x, y)).map(|(_, b)| b);
            // a pressed button is a drag (a window carried to the top edge) or a click meant for what is under the line
            // (a click on the open island never gets here as one: it is open already)
            let pressed = GetAsyncKeyState(1) < 0 || GetAsyncKeyState(2) < 0;
            let mut pt: POINT = zeroed();
            GetCursorPos(&mut pt);
            let (changed, waiting, open) = ST.with_borrow_mut(|s| {
                if fs {
                    // a game or a video has the screen: shut, and not open again when it ends
                    (s.hover, s.pinned, s.hud) = (false, false, None);
                }
                match over {
                    Some(_) => {
                        s.left = 0;
                        if s.enter == 0 {
                            s.enter = t; // the rest starts
                            s.moved = t;
                        }
                        if s.pt != (pt.x, pt.y) {
                            (s.pt, s.moved) = ((pt.x, pt.y), t);
                        }
                        if pressed && !s.hover && !s.pinned {
                            s.block = true; // that click was for the tab or title bar under the line: not until the pointer has left
                        }
                    }
                    None => {
                        (s.enter, s.block) = (0, false);
                        if s.left == 0 {
                            s.left = t;
                        }
                    }
                }
                let quiet = t.saturating_sub(if over.is_some() { s.moved } else { s.left });
                if s.pinned && !stays_open(over.is_some(), quiet, true) {
                    s.pinned = false;
                }
                let hover = if s.hover {
                    let stays = !s.block && stays_open(over.is_some(), quiet, s.pinned && over.is_some());
                    if !stays && over.is_some() {
                        s.block = true; // closed under a pointer that lies there: not again until it has left
                    }
                    stays
                } else {
                    over.is_some() && !s.block && !pressed && t.saturating_sub(s.enter) >= DWELL_MS
                };
                let c = s.hover != hover || s.hot != hot;
                (s.hover, s.hot) = (hover, hot);
                (c, over.is_some() && !hover && !s.block, hover || s.pinned)
            });
            set_through(h, !open);
            if ST.with_borrow(|s| t.saturating_sub(s.last_watch) >= 80) {
                ST.with_borrow_mut(|s| s.last_watch = t);
                watch(t);
            }
            let moving = step(fs) || changed;
            // full frame rate only while the shape moves; the equalizer alone gets 20 fps; at rest ten looks a second
            let (hover, alpha, burst) = ST.with_borrow(|s| (s.hover, s.alpha, t < s.burst));
            let shape_moves = ST.with_borrow(|s| s.vw.abs() > 1.0 || s.vh.abs() > 1.0 || (s.alpha > 0.0 && s.alpha < 1.0 && s.alpha != NUB_ALPHA));
            let ms = if shape_moves || changed {
                FRAME_MS
            } else if waiting || burst {
                FRAME_MS * 2 // the pointer rests on the edge, or the volume is about to change
            } else if moving {
                50 // only the equalizer moves
            } else if hover {
                FRAME_MS * 4 // watching the pointer over the buttons
            } else {
                if ST.with_borrow_mut(|s| {
                    let due = t.saturating_sub(s.last_top) >= 1000;
                    if due {
                        s.last_top = t;
                    }
                    due
                }) {
                    retop(h);
                }
                WATCH_MS
            };
            // the media is read on time whatever moves: the equalizer's 50 ms ticks used to skip the poll for good
            if ST.with_borrow(|s| t.saturating_sub(s.last_poll) >= if s.hover || s.pinned { POLL_MS } else { POLL_REST_MS }) {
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
        WM_TIMER if wp == SNIP_TIMER => {
            KillTimer(h, SNIP_TIMER);
            PostMessageW(BAR.load(Relaxed) as HWND, SNIP, 1, 0); // follow the PrtSc capture preference
            0
        }
        WM_MEDIA => {
            ST.with_borrow_mut(|s| s.dirty = true);
            SetTimer(h, TIMER, FRAME_MS, None); // the new track at once
            0
        }
        WM_KEYS => {
            if hud_on() {
                if wp == 1 {
                    // Caps Lock switches after the hook has let the key through. A thread's own picture of the keys is
                    // taken when its queue is made, so a fresh thread reads the new state for certain.
                    let hw = h as isize;
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(40));
                        PostMessageW(hw as HWND, WM_CAPS, (GetKeyState(0x14) & 1) as usize, 0);
                    });
                } else {
                    ST.with_borrow_mut(|s| s.burst = now() + 500);
                    SetTimer(h, TIMER, FRAME_MS * 2, None);
                }
            }
            0
        }
        WM_CAPS => {
            if hud_on() {
                ST.with_borrow_mut(|s| s.flash(G_KEYS, if wp == 1 { t!("Caps Lock включён", "Caps Lock on") } else { t!("Caps Lock выключен", "Caps Lock off") }.to_string(), -1, 1500));
                SetTimer(h, TIMER, FRAME_MS, None);
            }
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16 & 0xFFFF) as i16 as i32);
            match button_at(x, y) {
                Some((_, Btn::Prev)) => crate::quick::media(0),
                Some((_, Btn::Play)) => crate::quick::media(1),
                Some((_, Btn::Next)) => crate::quick::media(2),
                Some((r, Btn::Seek)) => crate::quick::seek(((x - r.left) as f32 / (r.right - r.left).max(1) as f32).clamp(0.0, 1.0)),
                Some((_, Btn::Mute)) => {
                    toggle_mute();
                    ST.with_borrow_mut(|s| s.vol = None); // its own doing: nothing to announce
                }
                Some((_, Btn::Output)) => next_output(),
                Some((_, Btn::Shot)) => {
                    // out of the picture first: the screen is copied as it is
                    ST.with_borrow_mut(|s| {
                        (s.hover, s.pinned, s.block, s.alpha, s.shown) = (false, false, true, 0.0, false);
                        s.hud = None;
                    });
                    ShowWindow(h, SW_HIDE);
                    SetTimer(h, SNIP_TIMER, 120, None);
                }
                Some((_, Btn::Timer)) => ST.with_borrow_mut(|s| {
                    let t = now();
                    s.timer_end = if s.timer_end == 0 { t + 300_000 } else { (s.timer_end + 300_000).min(t + 7_200_000) };
                }),
                None => ST.with_borrow_mut(|s| s.pinned = !s.pinned),
            }
            ST.with_borrow_mut(|s| (s.dirty, s.moved) = (true, now())); // a click is the pointer at work, like a move
            SetTimer(h, TIMER, FRAME_MS, None);
            0
        }
        WM_RBUTTONUP => {
            ST.with_borrow_mut(|s| {
                if s.hot == Some(Btn::Timer) && s.timer_end != 0 {
                    s.timer_end = 0; // on the running timer: stop it
                } else {
                    (s.hover, s.pinned, s.block) = (false, false, true); // anywhere else: close
                    s.hud = None;
                }
                s.dirty = true;
            });
            SetTimer(h, TIMER, FRAME_MS, None);
            0
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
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
    fn opens_only_when_asked_and_shows_changes_small() {
        for rest in 0..3 {
            assert_eq!(target(true, false, rest, false, false), Size::Expanded);
            assert_eq!(target(true, true, rest, true, true), Size::Expanded);
            assert_eq!(target(false, true, rest, false, true), Size::Hud);
            assert_eq!(target(false, false, rest, true, true), Size::Compact); // a running timer shows its countdown
        }
    }

    #[test]
    fn at_rest_it_is_a_line_nothing_or_the_clock() {
        assert_eq!(target(false, false, 0, false, false), Size::Nub);
        assert_eq!(target(false, false, 1, false, false), Size::Hidden);
        assert_eq!(target(false, false, 2, false, false), Size::Compact);
        // the clock gets out of a maximized window's way
        assert_eq!(target(false, false, 2, false, true), Size::Nub);
        assert_eq!(target(false, false, 1, false, true), Size::Hidden);
    }

    #[test]
    fn nothing_keeps_it_open_for_good() {
        assert!(stays_open(true, 1000, false)); // the pointer is at work on it
        assert!(!stays_open(true, IDLE_MS, false)); // the pointer was left lying on it
        assert!(stays_open(false, 100, false) && !stays_open(false, GRACE_MS, false)); // the pointer left
        for over in [false, true] {
            assert!(stays_open(over, IDLE_MS, true)); // a click keeps it longer
            assert!(!stays_open(over, PIN_MS, true)); // but not for good
        }
    }

    #[test]
    fn the_line_at_rest_is_tiny() {
        assert!(NUB.0 <= 40.0 && NUB.1 <= 4.0 && NUB_ALPHA <= 0.5);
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
    fn buttons_sit_inside_the_open_island_and_apart() {
        for (size, has_media) in [(EXPANDED, true), (EXPANDED_IDLE, false)] {
            for timer in [false, true] {
                let (w, h) = (sc(size.0 as i32), sc(size.1 as i32));
                let b = buttons(w, h, has_media, timer);
                assert_eq!(b.len(), if has_media { 8 } else { 4 });
                assert!(b.iter().all(|(r, _)| r.left >= 0 && r.right <= w && r.top >= 0 && r.bottom <= h && r.left < r.right));
                for (i, (a, _)) in b.iter().enumerate() {
                    for (c, _) in &b[i + 1..] {
                        assert!(a.right <= c.left || c.right <= a.left || a.bottom <= c.top || c.bottom <= a.top, "{timer} {has_media}");
                    }
                }
            }
        }
    }

    #[test]
    fn minutes_and_seconds() {
        assert_eq!((mmss(0), mmss(59_999), mmss(600_000), mmss(-5)), ("0:00".into(), "0:59".into(), "10:00".into(), "0:00".into()));
    }
}
