// Own flyouts instead of the stock Windows ones: Start (search + all apps + power), Wi-Fi, volume, battery
// (+ brightness), calendar. One popup window; what it shows depends on `Kind`.
mod appicons;
mod start;
mod radio;
mod calendar;
mod tiles;
mod menus;
mod admin;
pub(super) use admin::start_admin_key;
mod draw;
pub(crate) use appicons::*;
pub(crate) use start::*;
use radio::*;
pub(crate) use radio::brightness_fast; // the island reads it for its readout
use calendar::*;
use tiles::*;
pub(crate) use menus::*;
use menus::app_menu; // ours, not the bar's of the same name
use draw::paint; // ours, not the bar's of the same name
use super::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{
    Condvar, Mutex, OnceLock, mpsc,
    atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering::{Acquire, Relaxed, Release}},
};

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Quick,
    Wifi,
    Cal,
    Start,
    Menu, // right-click menu of the bar
}

#[derive(Clone, Copy, PartialEq)]
enum Act {
    VolSlide,
    Outputs,
    BrightSlide,
    Mute,
    WifiSwitch,
    WifiScan, // look for networks again
    Tile(u8),
    WifiMore,
    Net(usize),
    NetOff, // the connected network's Disconnect button (shown on hover)
    Ctx(u8), // an item of the Wi-Fi panel's right-click menu
    Settings(&'static str),
    Menu(u8),
    MenuClose(u8), // the × of a closable menu row
    MenuHead, // the menu's header when the caller gave it an action (#713)
    CalPrev,
    CalNext,
    CalToday,
    CalDay(i32), // a day of the shown month: the reminders below are for it
    RemAdd,
    RemDel(usize), // the picked day's reminder, by row
    Note(u32), // dismiss this notification
    NoteOpen(u32), // read it in full (#339)
    NoteClear,
    App(usize), // index into the filtered list
    Power(u8),  // 0 lock, 1 sleep, 2 restart, 3 shut down, 4 hibernate
    Media(u8),  // quick settings' player: 0 previous, 1 play / pause, 2 next
    Keyboard,   // the on-screen keyboard button in the Start search field
    Store,      // the mod store banner, always at the top of Start
    Fav(usize), // a favourite of Start's quick access row (macOS style): index into APPS
    Link(u8),   // a place or a tool at the right of Start (macOS style): index into START_LINKS
}

struct Net {
    ssid: String,
    q: i32,
    secure: bool,
    profile: Option<String>,
    connected: bool,
    auth: i32,
    g: windows_sys::core::GUID, // the adapter that sees it
}

struct Conn {
    ssid: String,
    auth: i32,
    q: i32,
    rx: u32, // Mbps
    tx: u32,
    phy: &'static str,
}

#[derive(Clone)]
struct AppEntry {
    name: String,
    lower: String,
    initials: String,
    path: Vec<u16>,
    path_str: String,
    is_store: bool,
    is_group: bool,
    loose: bool,
    group: Option<String>, // the folder row it is listed under: its Start menu folder, or Windows Tools
}

impl AppEntry {
    fn new(name: String, path: Vec<u16>, loose: bool) -> Self {
        let lower = name.to_lowercase();
        let initials: String = lower.split(|c: char| !c.is_alphanumeric()).filter_map(|w| w.chars().next()).collect();
        let path_str = wstr(&path);
        let is_store = path_str.starts_with("shell:");
        let is_group = path_str.starts_with(GROUP);
        let group = group_of(&path_str).map(str::to_string);
        Self { name, lower, initials, path, path_str, is_store, is_group, loose, group }
    }
}

static APPS: Mutex<Vec<AppEntry>> = Mutex::new(Vec::new()); // Start menu shortcuts + precomputed search keys
static APPS_GEN: AtomicU64 = AtomicU64::new(0);
static LAST_APPS_LOAD: AtomicU64 = AtomicU64::new(0);
static APPS_LOADING: AtomicBool = AtomicBool::new(false);
static START_HW: AtomicIsize = AtomicIsize::new(0); // current open Start HWND for background worker notifications
pub static PREVIEW: AtomicBool = AtomicBool::new(false); // `--preview`: stays open without focus
const READS_READY: u32 = WM_APP + 1;
const WIFI_CHANGED: u32 = WM_APP + 2;
const BRIGHTNESS_CHANGED: u32 = WM_APP + 3;
const RADIOS_CHANGED: u32 = WM_APP + 4;
static READ_TARGET: AtomicIsize = AtomicIsize::new(0);
/// The names apps go by in the Start menu, once load_apps has read it: by exe path and by store app id (both lower case).
pub(crate) static APP_NAMES: Mutex<Option<(std::collections::HashMap<String, String>, std::collections::HashMap<String, String>)>> = Mutex::new(None);
/// Shortcuts already opened for APP_NAMES: (target exe, has arguments), by .lnk path.
static LNK_SEEN: Mutex<Option<std::collections::HashMap<Vec<u16>, (String, bool)>>> = Mutex::new(None);
const ROWS: usize = 10;
const WM_APP_ICON: u32 = WM_APP + 20;
const ICON_TIMER: usize = 7; // icons that finished loading are shown together, not with a repaint each
const WM_APP_APPS: u32 = WM_APP + 21;
const ICON_CACHE_CAP: usize = 1024; // every Start entry is pre-warmed now: the cache must hold the whole list

struct IconQueue {
    fifo: VecDeque<(Vec<u16>, i32)>,
    queued: HashSet<Vec<u16>>,
}

static ICON_WORK: OnceLock<(Mutex<IconQueue>, Condvar)> = OnceLock::new();
static ICON_DONE: Mutex<Vec<(Vec<u16>, isize)>> = Mutex::new(Vec::new());

/// Start's height below its app list: the gap and the power buttons.
const START_FOOT: i32 = 112;
const GRID_COLS: usize = 6;
const GRID_H: i32 = 82;

thread_local! {
    static FLY: Cell<Option<Kind>> = const { Cell::new(None) };
    static FH: Cell<HWND> = const { Cell::new(null_mut()) };
    static DEACT: Cell<(Option<Kind>, u64)> = const { Cell::new((None, 0)) }; // panel closed by losing focus, and when
    static CAL: Cell<(i32, i32)> = const { Cell::new((2026, 1)) };
    static SELDAY: Cell<(i32, i32, i32)> = const { Cell::new((0, 0, 0)) }; // the day clicked in the month; 0 = today
    static REM_TEXT: RefCell<String> = const { RefCell::new(String::new()) }; // the reminder being typed
    static REM_PAST: Cell<bool> = const { Cell::new(false) }; // the last Add was refused: that time has passed
    static NETS: RefCell<Vec<Net>> = const { RefCell::new(Vec::new()) };
    static CONN: RefCell<Option<Conn>> = const { RefCell::new(None) };
    static NO_ACCESS: Cell<bool> = const { Cell::new(false) };
    static NET_READY: Cell<bool> = const { Cell::new(false) };
    static BRIGHT: Cell<i32> = const { Cell::new(-1) }; // -1 = no controllable display
    static PASS: RefCell<Option<(usize, String)>> = const { RefCell::new(None) };
    static NOTE: RefCell<String> = const { RefCell::new(String::new()) };
    static CONNECTING: RefCell<Option<(String, u64)>> = const { RefCell::new(None) }; // the network being joined and since when: its row animates
    static CTX: RefCell<Option<(String, i32, i32, u64)>> = const { RefCell::new(None) }; // Wi-Fi right-click menu: network (by name: the list reorders), x, y (px), opened at
    static QUERY: RefCell<String> = const { RefCell::new(String::new()) };
    static QUERY_GEN: Cell<u64> = const { Cell::new(0) };
    static PINNED_GEN: Cell<u64> = const { Cell::new(0) };
    static OPEN_GROUP_GEN: Cell<u64> = const { Cell::new(0) };
    static FILTER_CACHE: RefCell<Option<((u64, u64, u64, u64, u64), Vec<usize>, Seg)>> = const { RefCell::new(None) };
    static SEG: Cell<Seg> = const { Cell::new(Seg { at: 0, n: 0, new: 0 }) }; // the recent apps in the list as it is shown
    static SCROLL: Cell<usize> = const { Cell::new(0) };
    static SELALL: Cell<bool> = const { Cell::new(false) }; // Ctrl+A in the search: the next key replaces the query
    static ICONS: RefCell<HashMap<Vec<u16>, HICON>> = RefCell::new(HashMap::new()); // by path: the app list is reloaded and reordered
    static ICON_RETRY: RefCell<HashSet<Vec<u16>>> = RefCell::new(HashSet::new()); // paths whose icon failed once: retried once
    static SEL: Cell<usize> = const { Cell::new(0) }; // Start: the row Enter opens (arrow keys move it)
    static OVER: Cell<Option<Act>> = const { Cell::new(None) };
    static DRAG: Cell<u8> = const { Cell::new(0) }; // 0 none, 1 volume slider, 2 brightness slider
    static MENU_X: Cell<i32> = const { Cell::new(0) };
    static CONFIRM: Cell<i32> = const { Cell::new(-1) };
    static FIN: Cell<(i32, i32)> = const { Cell::new((0, 0)) }; // where the open flyout rests
    static FIN_TOP: Cell<bool> = const { Cell::new(false) }; // fixed top rather than fixed bottom on resize
    static ICON_WAIT: Cell<bool> = const { Cell::new(false) }; // ICON_TIMER runs on the open panel
    static T0: Cell<u64> = const { Cell::new(0) }; // when it started opening
    static JUST: RefCell<(String, u64)> = const { RefCell::new((String::new(), 0)) }; // the app pinned last and when: its row pulses
    static GHOST: Cell<(HWND, u64, (i32, i32))> = const { Cell::new((null_mut(), 0, (0, 0))) }; // the closing flyout: window, start, position
    static READ_GENERATION: Cell<u64> = const { Cell::new(0) };
    static SCAN_NETWORKS: Cell<bool> = const { Cell::new(false) };
    static SCAN_SPIN: Cell<u64> = const { Cell::new(0) }; // when the refresh button was pressed
    static NET_READ: RefCell<ReadSlot<NetworkSnapshot>> = const { RefCell::new(ReadSlot::new()) };
    static QUICK_READ: RefCell<ReadSlot<QuickState>> = const { RefCell::new(ReadSlot::new()) };
    static BRIGHT_READ: RefCell<ReadSlot<i32>> = const { RefCell::new(ReadSlot::new()) };
    static QUICK_CACHE: Cell<QuickState> = const { Cell::new(QuickState { access: false, saver: false, night_light: None }) };
}

/// One in-flight query per data source. Opening again or polling while it runs coalesces
/// into one pending read; the UI alone applies replies.
struct ReadSlot<T> {
    requested: bool,
    revision: u64,
    job: Option<ReadJob<T>>,
}

struct ReadJob<T> {
    generation: u64,
    revision: u64,
    rx: mpsc::Receiver<T>,
}

impl<T: Send + 'static> ReadSlot<T> {
    const fn new() -> Self {
        Self { requested: false, revision: 0, job: None }
    }

    fn invalidate(&mut self) {
        self.revision += 1;
    }

    fn take(&mut self, generation: u64) -> Option<T> {
        let job = self.job.as_ref()?;
        let reply = job.rx.try_recv();
        if matches!(reply, Err(mpsc::TryRecvError::Empty)) {
            return None;
        }
        let current = job.generation == generation && job.revision == self.revision;
        self.job = None;
        if current { reply.ok() } else { None }
    }

    fn start(&mut self, generation: u64, read: impl FnOnce() -> T + Send + 'static) -> bool {
        if self.job.is_some() || !self.requested {
            return false;
        }
        self.requested = false;
        let (tx, rx) = mpsc::channel();
        self.job = Some(ReadJob { generation, revision: self.revision, rx });
        thread::spawn(move || {
            if tx.send(read()).is_ok() {
                wake_reads(READS_READY);
            }
        });
        true
    }
}

fn wake_reads(msg: u32) {
    let hw = READ_TARGET.load(Relaxed) as HWND;
    if !hw.is_null() {
        unsafe { PostMessageW(hw, msg, 0, 0); }
    }
}

fn quick_changed() {
    QUICK_READ.with_borrow_mut(|slot| {
        slot.invalidate();
        slot.requested = true;
    });
    wake_reads(READS_READY);
}

fn networks_changed() {
    NET_READ.with_borrow_mut(|slot| {
        slot.invalidate();
        slot.requested = true;
    });
    wake_reads(READS_READY);
}

/// A radio operation has finished. Ask the current panel for a fresh list, never publish old data.
pub(crate) fn wifi_changed() { wake_reads(WIFI_CHANGED); }

/// Radio presence or state finished refreshing in `quick`: resize and repaint Quick Settings if open.
pub(crate) fn radios_changed() { wake_reads(RADIOS_CHANGED); }

unsafe fn deliver_reads(hw: HWND, k: Kind) {
    let generation = READ_GENERATION.get();
    let quick = QUICK_READ.with_borrow_mut(|slot| slot.take(generation));
    let network = NET_READ.with_borrow_mut(|slot| slot.take(generation));
    let bright = BRIGHT_READ.with_borrow_mut(|slot| slot.take(generation));
    let mut redraw = false;
    if k == Kind::Quick {
        if let Some(s) = quick {
            QUICK_CACHE.set(s);
            redraw = true;
        }
        if let Some(v) = bright.filter(|_| DRAG.get() != 2) {
            BRIGHT.set(v);
            redraw = true;
        }
    }
    if matches!(k, Kind::Quick | Kind::Wifi) && PASS.with_borrow(|p| p.is_none()) {
        if let Some(n) = network {
            apply_networks(n);
            redraw = true;
        }
    }
    if redraw {
        resize_state_panel(hw, k);
        InvalidateRect(hw, null(), 0);
    }

    if k == Kind::Quick {
        QUICK_READ.with_borrow_mut(|slot| slot.start(generation, QuickState::read));
        if DRAG.get() != 2 {
            BRIGHT_READ.with_borrow_mut(|slot| slot.start(generation, read_brightness));
        }
    }
    if matches!(k, Kind::Quick | Kind::Wifi) && PASS.with_borrow(|p| p.is_none()) {
        let scan = SCAN_NETWORKS.get();
        if NET_READ.with_borrow_mut(|slot| slot.start(generation, move || unsafe { read_nets(scan) })) {
            SCAN_NETWORKS.set(false);
        }
    }
}

// ---------- data ----------

const GROUP: &str = "group:";
static OPEN_GROUP: Mutex<String> = Mutex::new(String::new());

const EN_CHARS: [char; 33] = [
    'q', 'w', 'e', 'r', 't', 'y', 'u', 'i', 'o', 'p', '[', ']', 'a', 's', 'd', 'f', 'g', 'h', 'j', 'k', 'l', ';', '\'', 'z', 'x', 'c', 'v', 'b', 'n', 'm', ',', '.', '`',
];
const RU_CHARS: [char; 33] = [
    'й', 'ц', 'у', 'к', 'е', 'н', 'г', 'ш', 'щ', 'з', 'х', 'ъ', 'ф', 'ы', 'в', 'а', 'п', 'р', 'о', 'л', 'д', 'ж', 'э', 'я', 'ч', 'с', 'м', 'и', 'т', 'ь', 'б', 'ю', 'ё',
];

/// The same keys typed in the other layout: "сркщьу" -> "chrome", "ntktuhfv" -> "телеграм".
fn flip_layout(q: &str) -> String {
    q.chars()
        .map(|c| EN_CHARS.iter().position(|&x| x == c).map(|i| RU_CHARS[i]).or_else(|| RU_CHARS.iter().position(|&x| x == c).map(|i| EN_CHARS[i])).unwrap_or(c))
        .collect()
}

// ---------- apps pinned to the Start panel (empty at first; added from right-click menus) ----------

static PINNED: Mutex<Vec<String>> = Mutex::new(Vec::new()); // paths of .lnk / .exe files, in the order they were added

fn wstr(w: &[u16]) -> String {
    String::from_utf16_lossy(&w[..w.iter().position(|&c| c == 0).unwrap_or(w.len())])
}

pub fn is_open(k: Kind) -> bool {
    FLY.get() == Some(k)
}

pub fn has_text_input() -> bool {
    matches!(FLY.get(), Some(Kind::Start)) || FLY.get() == Some(Kind::Wifi) && PASS.with_borrow(|pass| pass.is_some())
}

pub fn any_open() -> bool {
    FLY.get().is_some()
}

pub(super) unsafe fn invalidate() {
    let h = FH.get();
    if !h.is_null() { InvalidateRect(h, null(), 0); }
}

/// Short status line shown at the bottom of the open panel (Start: "Added to Start: ...").
pub fn note(s: &str) {
    NOTE.set(s.to_string());
}

static EXE_GEN: AtomicU64 = AtomicU64::new(0);
static LOOSE_WORK: OnceLock<(Mutex<Option<(u64, String, isize)>>, Condvar)> = OnceLock::new();

struct NetworkSnapshot {
    nets: Vec<Net>,
    conn: Option<Conn>,
    denied: bool,
}

// ---------- geometry ----------

const CAL_H: i32 = 340; // the month
const REM_ROWS: usize = 3; // the reminders of the picked day that fit under the month
const REM_H: i32 = 76 + 30 * REM_ROWS as i32 + 8; // the reminders: title, input, rows
const NOTE_Y: i32 = CAL_H + REM_H; // the notifications start below the reminders
const NOTES_H: i32 = 40 + 56 * crate::notif::ROWS as i32 + 8; // the notifications below it (#126)

/// Wi-Fi panel rows in logical px: (top, bottom) per network (the connected one is a taller card),
/// y of the "Other networks" label, and the panel height.
/// How long the refresh arrow turns: a scan has reported its networks by then.
const SCAN_MS: u64 = 4000;

/// Quick settings: how many slider rows (volume, plus brightness on a laptop).
const TILES: u8 = 9; // a 3x3 grid

// the tiles can be dragged into another order (#166)
thread_local! {
    static ORDER: Cell<Option<[u8; TILES as usize]>> = const { Cell::new(None) }; // tile ids by place, read on first use
    // the tile the button went down on, where it went down and where the pointer is now (client px)
    static TILE_GRAB: Cell<Option<(u8, (i32, i32), (i32, i32))>> = const { Cell::new(None) };
    static TILE_POS: Cell<[(f32, f32); TILES as usize]> = const { Cell::new([(0.0, 0.0); TILES as usize]) }; // where each is drawn, unscaled
    static TILE_T: Cell<u64> = const { Cell::new(0) }; // when they were last drawn
}

// One quick-settings tile: 104 x 84, and the 8 px gap between tiles.
const TILE_W: i32 = 104;
const TILE_H: i32 = 84;
const TILE_DX: i32 = TILE_W + 8;
const TILE_DY: i32 = TILE_H + 8;

const SL_PCT_W: i32 = 46; // room at the right end of a slider row for its percentage label
const OUTPUT_H: i32 = 36;
const MEDIA_H: i32 = 68; // the player card (and its gap) under the sliders

const CTX_W: i32 = 196; // right-click menu width, logical px
const CTX_ROW: i32 = 34;

fn rects(k: Kind) -> Vec<(RECT, Act)> {
    let (w, h) = size(k);
    match k {
        Kind::Quick => {
            // 3-column grid of supported tiles; Wi-Fi, Bluetooth and the hotspot have a round "more" button in the corner (found first: act_at searches backwards)
            let mut v = vec![];
            for i in visible_tiles() {
                if let Some(rc) = tile_rect(i) {
                    v.push((rc, Act::Tile(i)));
                }
                v.extend(more_rect(i));
            }
            let mc = media_card(w);
            let glass = crate::mac();
            for j in 0..3u8 {
                let x = mc.right - sc(if glass { 12 } else { 16 } + 40 * (3 - j as i32));
                let inset = sc(if glass { 12 } else { 10 }); // round buttons on the glass
                v.push((RECT { left: x, top: mc.top + inset, right: x + sc(36), bottom: mc.bottom - inset }, Act::Media(j)));
            }
            let mut y = sl_top();
            if glass {
                // a slider is a capsule 30 high from QM + 38 to the right margin; its knob's centre runs from 15 inside
                // one end to 15 inside the other, and slide() reads a row 8 inside its rectangle: so 7 in at each end
                let row = |y: i32| r(QM + 38 + 7, y, w - QM - 7, y + 40);
                if BRIGHT.get() >= 0 {
                    v.push((row(y), Act::BrightSlide));
                    y += 44;
                }
                v.push((r(QM, y + 4, QM + 32, y + 36), Act::Mute));
                v.push((row(y), Act::VolSlide));
                v.push((out_row(w, y + 44), Act::Outputs));
                v.push((r(w - QM - 36, h - QM - 36, w - QM, h - QM), Act::Settings("ms-settings:")));
                return v;
            }
            let mut y = sl_top();
            if BRIGHT.get() >= 0 {
                v.push((r(64, y, w - 24, y + 40), Act::BrightSlide));
                y += 44;
            }
            v.push((r(24, y, 60, y + 40), Act::Mute));
            v.push((r(64, y, w - 24, y + 40), Act::VolSlide));
            v.push((r(24, y + 44, w - 24, y + 44 + OUTPUT_H), Act::Outputs));
            v.push((r(w - 54, h - 50, w - 14, h - 10), Act::Settings("ms-settings:")));
            v
        }
        Kind::Cal => {
            let mut v = vec![(r(w - 84, 10, w - 52, 42), Act::CalPrev), (r(w - 48, 10, w - 16, 42), Act::CalNext), (r(16, 10, w - 100, 42), Act::CalToday)];
            let (y, m) = CAL.get();
            let (first, dim) = cal_grid(y, m);
            v.extend((1..=dim).map(|d| {
                let (col, row) = ((first + d - 1) % 7, (first + d - 1) / 7);
                (r(18 + 42 * col, 84 + 40 * row, 60 + 42 * col, 120 + 40 * row), Act::CalDay(d))
            }));
            v.push((rem_add(w), Act::RemAdd));
            v.extend((0..crate::rem::on_day(pick_day()).len().min(REM_ROWS)).map(|i| (rem_del(w, i as i32), Act::RemDel(i))));
            if let Some(list) = crate::notif::LIST.lock().unwrap().as_ref().filter(|l| !l.is_empty()) {
                v.push((r(w - 110, NOTE_Y + 6, w - 16, NOTE_Y + 34), Act::NoteClear));
                v.extend(list.iter().take(crate::notif::ROWS).enumerate().flat_map(|(i, n)| {
                    let top = NOTE_Y + 40 + 56 * i as i32;
                    [(r(14, top, w - 14, top + 50), Act::NoteOpen(n.id)), (note_x(w, i as i32), Act::Note(n.id))]
                }));
            }
            v
        }
        Kind::Wifi => {
            let rows = wifi_rows().0;
            let mut v: Vec<_> = rows.iter().enumerate().map(|(i, &(t, b))| (r(12, t, w - 12, b), Act::Net(i))).collect();
            if let Some(i) = NETS.with_borrow(|n| n.iter().position(|n| n.connected)) {
                let (t, b) = rows[i];
                v.push((r(w - 12 - 108, t + 14, w - 24, b - 14), Act::NetOff));
            }
            v.push((r(w - 58, 18, w - 16, 42), Act::WifiSwitch));
            if NETS.with_borrow(|n| !n.is_empty()) || WIFI.get() >= 0 {
                v.push((r(w - 96, 14, w - 64, 46), Act::WifiScan));
            }
            v.push((r(12, h - 44, w - 84, h - 8), Act::Settings("ms-settings:network-wifi")));
            v.push((r(w - 80, h - 44, w - 12, h - 8), Act::Settings("ms-settings:network-vpn"))); // #340
            v.extend(ctx_rects()); // last: on top of the rows
            v
        }
        Kind::Menu => {
            let rows = menu_rows().0;
            let mut v = Vec::with_capacity(rows.len() + 1);
            if MHEAD.with_borrow(|h| h.is_some()) && MHEAD_ACT.with_borrow(|a| a.is_some()) {
                v.push((menu_head_rect(w), Act::MenuHead));
            }
            v.extend(rows.iter().enumerate().map(|(i, &(t, b))| (r(6, t, w - 6, b), Act::Menu(i as u8))));
            // after the rows: the × wins over the row it sits on
            MITEMS.with_borrow(|m| {
                let closable = rows.iter().enumerate().filter(|(i, _)| m.get(*i).is_some_and(|it| it.close));
                v.extend(closable.map(|(i, &(t, b))| (close_box(w, t, b), Act::MenuClose(i as u8))));
            });
            v
        }
        Kind::Start => {
            let f = filtered();
            let s = SCROLL.get();
            let mut v: Vec<_> = (0..start_rows()).filter(|i| s + i < f.len()).map(|i| (app_rect(w, i), Act::App(s + i))).collect();
            if store_on() {
                v.push((r(20, 66, w - 20, 118), Act::Store));
            }
            if crate::mac() {
                v.push((r(12, h - 54, (w - 16 - power_order().len() as i32 * 44 - 12).min(12 + 220), h - 10), Act::Settings("ms-settings:yourinfo"))); // who is signed in
            }
            if links_on() {
                let top = fav_y() + fav_h() + LINK_PAD;
                v.extend(links().into_iter().enumerate().map(|(j, i)| (r(w - SIDE_W, top + LINK_H * j as i32, w - 12, top + LINK_H * (j as i32 + 1)), Act::Link(i as u8))));
            }
            let pw = power_order();
            let n = pw.len() as i32;
            v.extend(pw.iter().enumerate().map(|(i, &p)| (r(w - 16 - n * 44 + 44 * i as i32, h - 52, w - 16 - n * 44 + 44 * (i as i32 + 1) - 4, h - 12), Act::Power(p))));
            v.push((r(w - 58, 24, w - 26, 52), Act::Keyboard)); // inside the search field, at its right end
            if fav_on() {
                let tw = (w - 32) / FAV_N as i32;
                v.extend(favorites().into_iter().enumerate().map(|(j, ai)| {
                    let (c, top) = ((j % FAV_N) as i32, fav_y() + FAV_ROW * (j / FAV_N) as i32);
                    (r(16 + tw * c, top + 2, 16 + tw * (c + 1), top + FAV_H - 8), Act::Fav(ai))
                }));
            }
            v
        }
    }
}

fn act_at(k: Kind, x: i32, y: i32) -> Option<(RECT, Act)> {
    rects(k).into_iter().rev().find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
}

// ---------- open / close ----------

pub fn init(hi: HINSTANCE) {
    pinned_load();
    unsafe {
        let class = wide("topbar_fly");
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..zeroed() };
        RegisterClassW(&wc);
    }
}

/// One row of a menu flyout: a label (with a window's icon when it stands for a window), a dim keyboard hint on the right,
/// a dot when it is the current choice, red when it destroys something, a separator line above it when `sep`.
pub struct MItem {
    pub icon: HICON,
    pub label: String,
    pub hint: std::borrow::Cow<'static, str>,
    pub on: bool,
    pub danger: bool,
    pub sep: bool,
    pub close: bool, // a window's row: a × on hover (and a middle click) closes that window only (#401)
}

impl MItem {
    pub fn new(label: impl Into<String>) -> Self {
        MItem { icon: null_mut(), label: label.into(), hint: "".into(), on: false, danger: false, sep: false, close: false }
    }
    pub fn closable(mut self) -> Self {
        self.close = true;
        self
    }
    pub fn hint(mut self, h: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        self.hint = h.into();
        self
    }
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    pub fn sep(mut self) -> Self {
        self.sep = true;
        self
    }
}

type Pick = Box<dyn FnOnce(usize)>;
type Action = Box<dyn FnOnce()>;
thread_local! {
    static MITEMS: RefCell<Vec<MItem>> = const { RefCell::new(Vec::new()) };
    static MHEAD: RefCell<Option<(HICON, &'static str, String, String)>> = const { RefCell::new(None) }; // icon (or a glyph when null), title, subtitle
    static MHEAD_ACT: RefCell<Option<Action>> = const { RefCell::new(None) }; // runs when the menu's header is clicked (#713)
    static MPICK: RefCell<Option<Pick>> = const { RefCell::new(None) };
    static MCLOSE: RefCell<Option<Pick>> = const { RefCell::new(None) }; // gets the index of a closable row whose × was clicked
    static MKEYS: RefCell<(String, Vec<&'static str>)> = const { RefCell::new((String::new(), Vec::new())) };
}
const MW: i32 = 272; // menu width
const MROW: i32 = 38;
const MHEAD_H: i32 = 58;

thread_local! {
    // a menu of long names (the sound outputs) asks for more width: taken by the next menu() and kept while it is open
    static MENU_ADD: Cell<(i32, i32)> = const { Cell::new((0, 0)) }; // (for the next menu, of the open one)
}
/// The menu's width, row height and header height: the Mac's menus are narrower and denser.
fn mw() -> i32 {
    (if crate::mac() { 252 } else { MW }) + MENU_ADD.get().1
}
fn mrow() -> i32 { if crate::mac() { 30 } else { MROW } }
fn mhead_h() -> i32 { if crate::mac() { 50 } else { MHEAD_H } }

/// Starts the fade-out of the open flyout (it stays as a ghost window until the fade ends).
pub fn close() {
    let h = FH.replace(null_mut());
    if FLY.replace(None) == Some(Kind::Start) {
        start_changed();
    }
    START_HW.store(0, Relaxed);
    READ_TARGET.store(0, Relaxed);
    if h.is_null() {
        return;
    }
    unsafe {
        repaint_bar(); // the search pill drops the typed text
        kill_ghost();
        GHOST.set((h, now_ms(), FIN.get()));
        KillTimer(h, 1);
        KillTimer(h, 2);
        SetTimer(h, 3, 15, None);
    }
}

/// Closes without the fade (another flyout replaces it, or a fullscreen app needs the screen).
pub fn close_now() {
    close();
    unsafe { kill_ghost() };
}

unsafe fn kill_ghost() {
    let (g, _, _) = GHOST.replace((null_mut(), 0, (0, 0)));
    if !g.is_null() {
        DestroyWindow(g);
    }
}

fn opening_opacity(now: u64) -> f32 {
    let t = (now.saturating_sub(T0.get()) as f32 / 220.0).min(1.0);
    1.0 - (1.0 - t).powi(3)
}

/// One frame of a flyout fade: opening rises up from the bar while fading in, closing fades out while sinking back down.
unsafe fn anim_step(hw: HWND) {
    let now = now_ms();
    let (g, gt0, gpos) = GHOST.get();
    if crate::mac() {
        if hw == g {
            kill_ghost();
        } else {
            if hw == FH.get() {
                let (x, y) = FIN.get();
                SetWindowPos(hw, null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
            KillTimer(hw, 3);
        }
        return;
    }
    if hw == g {
        let t = (now.saturating_sub(gt0) as f32 / 150.0).min(1.0);
        let q = t * t;
        SetLayeredWindowAttributes(hw, 0, ((1.0 - q) * 255.0) as u8, LWA_ALPHA);
        SetWindowPos(hw, null_mut(), gpos.0, gpos.1 + (q * sc(10) as f32) as i32, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        if t >= 1.0 {
            kill_ghost();
        }
    } else if hw == FH.get() {
        let p = opening_opacity(now);
        SetLayeredWindowAttributes(hw, 0, (p * 255.0) as u8, LWA_ALPHA);
        let (x, y) = FIN.get();
        SetWindowPos(hw, null_mut(), x, y + ((1.0 - p) * sc(14) as f32) as i32, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        if now.saturating_sub(T0.get()) >= 220 {
            KillTimer(hw, 3);
        }
    } else {
        KillTimer(hw, 3);
    }
}

/// toggle() for a click on the panel's own bar button. The click can deactivate the panel first (closing it), and a
/// plain toggle then opened it again with its animation (#140): a panel of this kind closed that way just now stays closed.
pub fn toggle_click(k: Kind) {
    let (dk, t) = DEACT.replace((None, 0));
    if dk == Some(k) && unsafe { now_ms() }.saturating_sub(t) < 400 {
        return;
    }
    toggle(k);
}

/// What is typed into Start's search while it is open: the bar's search pill shows it (#228).
pub(crate) fn typed() -> Option<String> {
    (FLY.get() == Some(Kind::Start)).then(|| QUERY.with_borrow(|q| q.clone()))
}

/// Puts the just opened Start panel over the bar's search pill, its left edge at screen `x` (#228).
pub(crate) fn move_over_pill(x: i32) {
    let x = x.min(unsafe { GetSystemMetrics(SM_CXSCREEN) } - sc(size(Kind::Start).0) - sc(8)).max(sc(8));
    let y = FIN.get().1;
    FIN.set((x, y));
    let rise = if crate::mac() { 0 } else { sc(14) };
    unsafe { SetWindowPos(FH.get(), null_mut(), x, y + rise, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
}

// Re-evaluate visibility after the flyout transition, even if the fullscreen poll is asleep.
/// `--preview start` with OXID_PREVIEW_TYPE: Start as it is with `q` typed.
pub(crate) unsafe fn preview_type(q: &str) {
    QUERY.set(q.to_string());
    QUERY_GEN.set(QUERY_GEN.get().wrapping_add(1));
    InvalidateRect(FH.get(), null(), 0);
}

fn start_changed() {
    let bar = BAR.load(Relaxed) as HWND;
    if !bar.is_null() {
        unsafe { PostMessageW(bar, START_CHANGED, 0, 0) };
    }
}

unsafe fn repaint_bar() {
    InvalidateRect(crate::BAR.load(Relaxed) as HWND, null(), 0);
}

/// Moves the just opened panel next to another monitor's bar (`bar`, screen coordinates).
pub(crate) fn move_to_bar(k: Kind, bar: RECT, top: bool) {
    if !is_open(k) {
        return;
    }
    let (w, h) = (sc(size(k).0), sc(size(k).1));
    let x = if k == Kind::Start { (bar.left + bar.right - w) / 2 } else { bar.right - w - sc(8) };
    let y = if top { bar.bottom + sc(8) } else { bar.top - sc(8) - h };
    // a shorter monitor than the main one: keep the top (Start's search field) on it, the bar may cover the bottom (#474)
    let mut mi: MONITORINFO = unsafe { zeroed() };
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    let y = if unsafe { GetMonitorInfoW(MonitorFromRect(&bar, MONITOR_DEFAULTTONEAREST), &mut mi) } != 0 { y.max(mi.rcMonitor.top + sc(8)) } else { y };
    FIN.set((x, y));
    FIN_TOP.set(top);
    let rise = if crate::mac() { 0 } else { sc(14) };
    unsafe { SetWindowPos(FH.get(), null_mut(), x, y + rise, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
}

/// Moves the just opened menu next to another monitor's bar (`bar`, screen coordinates) and centres it on screen x `cx`:
/// a right click on that bar opens its menu over the click, the way a right click on the primary bar does.
pub(crate) fn move_menu(cx: i32, bar: RECT, top: bool) {
    if !is_open(Kind::Menu) {
        return;
    }
    let (w, h) = (sc(size(Kind::Menu).0), sc(size(Kind::Menu).1));
    let mut mi: MONITORINFO = unsafe { zeroed() };
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    let (lo, hi, mtop) = if unsafe { GetMonitorInfoW(MonitorFromRect(&bar, MONITOR_DEFAULTTONEAREST), &mut mi) } != 0 {
        (mi.rcMonitor.left, mi.rcMonitor.right, mi.rcMonitor.top)
    } else {
        (bar.left, bar.right, bar.top)
    };
    let x = (cx - w / 2).min(hi - w - sc(8)).max(lo + sc(8));
    let y = if top { bar.bottom + sc(8) } else { bar.top - sc(8) - h }.max(mtop + sc(8));
    FIN.set((x, y));
    FIN_TOP.set(top);
    let rise = if crate::mac() { 0 } else { sc(14) };
    unsafe { SetWindowPos(FH.get(), null_mut(), x, y + rise, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
}

/// Preserve the monitor and the edge the flyout was attached to, including during its slide-in.
unsafe fn resize_state_panel(hw: HWND, k: Kind) {
    let (w, h) = (sc(size(k).0), sc(size(k).1));
    let mut r: RECT = zeroed();
    if GetClientRect(hw, &mut r) == 0 || (r.right, r.bottom) == (w, h) { return; }
    let (x, y) = FIN.get();
    let y = if FIN_TOP.get() { y } else { y + r.bottom - h };
    FIN.set((x, y));
    // the glass does not rise as it fades in, and cuts its own corners (liquid.rs)
    let offset = if crate::mac() { 0 } else { ((1.0 - opening_opacity(now_ms())) * sc(14) as f32) as i32 };
    SetWindowPos(hw, null_mut(), x, y + offset, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    if !crate::mac() {
        SetWindowRgn(hw, CreateRoundRectRgn(0, 0, w + 1, h + 1, rr(16), rr(16)), 1);
    }
}

unsafe fn begin_state_reads(hw: HWND, k: Kind) {
    if !matches!(k, Kind::Quick | Kind::Wifi) {
        return;
    }
    READ_GENERATION.set(READ_GENERATION.get() + 1);
    READ_TARGET.store(hw as isize, Relaxed);
    SCAN_NETWORKS.set(k == Kind::Wifi);
    NET_READ.with_borrow_mut(|slot| slot.requested = true);
    QUICK_READ.with_borrow_mut(|slot| slot.requested = k == Kind::Quick);
    BRIGHT_READ.with_borrow_mut(|slot| slot.requested = k == Kind::Quick);
    deliver_reads(hw, k);
}

pub fn toggle(k: Kind) {
    open_panel(k, None);
}

/// A standalone preview has no sign-in scan. Prepare the hidden flyout in
/// parallel with that scan, but always finish loading before its first paint.
pub fn preview_start(mut catalog: Option<std::thread::JoinHandle<()>>) {
    if catalog.is_none() { load_apps(); }
    if crate::mac() {
        // Glass sizes the window by its favorites, which need the catalog.
        if let Some(job) = catalog.take() { job.join().unwrap(); }
    }
    open_panel(Kind::Start, catalog);
}

fn open_panel(k: Kind, catalog: Option<std::thread::JoinHandle<()>>) {
    // The panel counts as open only while its window is alive: Alt+F4 (or anything else destroying the window behind our
    // back) leaves the state saying "open", and then every Win press would only "close" a dead window and never open a new
    // one — the button looks dead until the bar restarts.
    if FLY.get() == Some(k) && unsafe { IsWindow(FH.get()) } != 0 {
        return close();
    }
    // No debounce here: a Win press right after the panel closed (or while it is still fading out) must open it. The bar is
    // WS_EX_NOACTIVATE, so the click that closes the panel never comes back as a second toggle of its own.
    close();
    crate::liquid::note("open: start");
    unsafe {
        HV.with_borrow_mut(|m| m.retain(|k, _| *k < 1_000_000)); // flyout keys are >= 1_000_000: no stale glow from the last panel
        CTX.set(None);
        QUERY.set(String::new());
        QUERY_GEN.set(QUERY_GEN.get().wrapping_add(1));
        SELALL.set(false);
        SCROLL.set(0);
        SEL.set(0);
        PASS.set(None);
        NOTE.set(String::new());
        CONFIRM.set(-1);
        OVER.set(None);
        if k == Kind::Cal {
            let t = display_now();
            CAL.set((t.wYear as i32, t.wMonth as i32));
        }
        SELDAY.set((0, 0, 0)); // each opening starts on today
        REM_TEXT.set(String::new());
        REM_PAST.set(false);
        match k {
            Kind::Wifi => {
                // Until the first reply, do not offer an adapter/network from a previous opening.
                NETS.set(Vec::new());
                CONN.set(None);
                NO_ACCESS.set(false);
                NET_READY.set(false);
            }
            Kind::Quick => {
                read_volume();
                crate::quick::refresh();
            }
            Kind::Cal => crate::notif::refresh(),
            Kind::Start => {
                pinned_load(); // the search card (rs-launcher) can add to this list from another process
                let empty = APPS.lock().unwrap().is_empty();
                let stale = now_ms().saturating_sub(LAST_APPS_LOAD.load(Relaxed)) >= 60_000;
                if catalog.is_none() && (empty || stale) {
                    // refresh at most once a minute, never blocking Start open and not while it slides in
                    std::thread::spawn(move || {
                        if !empty {
                            std::thread::sleep(std::time::Duration::from_millis(400));
                        }
                        load_apps();
                    });
                }
            }
            _ => {}
        }
        crate::liquid::note("open: state read");
        let (w, h) = size(k);
        let (w, h) = (sc(w), sc(h));
        let sw = GetSystemMetrics(SM_CXSCREEN);
        let x = if vert() { side_x(w) } else { match k {
            Kind::Start => {
                let dock_start_cx = crate::mac_dock().then(|| {
                    let (bx, _) = crate::bar_x_w();
                    bx + crate::mac::pad() + crate::mac::cell() / 2
                });
                start_panel_x(sw, w, dock_start_cx, i18n::style::start_left() || i18n::style::align_left(), sc(8))
            }
            Kind::Menu => MENU_X.get().min(sw - w - sc(8)).max(sc(8)),
            // the macOS dock: panels line up with its right end, not the screen's
            _ if crate::mac_dock() => { let (bx, bw) = crate::bar_x_w(); (bx + bw - w).min(sw - w - sc(8)).max(sc(8)) }
            _ => sw - w - sc(8),
        } };
        let quiet = PREVIEW.load(Relaxed) && crate::liquid::PICTURE.get().is_some(); // drawn into a picture, not shown
        let class = wide("topbar_fly");
        // min/max, not clamp: a page taller than the screen (the bar page at 150 %) made clamp panic and the menu never
        // showed on a side bar (#271)
        let fy = if vert() && k == Kind::Menu { (MENU_X.get() - h / 2).min(GetSystemMetrics(SM_CYSCREEN) - h - sc(8)).max(sc(8)) } else { pop_y(h) }; // above the bar (below it at the top of the screen)
        // the macOS style: glass, so not layered (DWM blurs only behind plain windows), and no fade: it is there at once
        let glass = crate::mac();
        let hw = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | if glass { 0 } else { WS_EX_LAYERED }, class.as_ptr(), null(), WS_POPUP, x, if glass { fy } else { fy + sc(14) }, w, h, null_mut(), null_mut(), GetModuleHandleW(null()), null());
        if hw.is_null() { return; }
        if quiet {
            // nothing of it is on screen: the pointer and its wheel go to what is under it
            SetWindowLongPtrW(hw, GWL_EXSTYLE, GetWindowLongPtrW(hw, GWL_EXSTYLE) | (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE) as isize);
        }
        if glass {
            crate::mac_glass(hw); // also tells Windows not to round the window: the glass has its own corners
        } else {
            SetLayeredWindowAttributes(hw, 0, 0, LWA_ALPHA); // starts invisible, anim_step fades it in
        }
        if k == Kind::Start {
            // accept file drops (an app dragged onto the panel is added to Start); the bar may be elevated, so lift UIPI for them
            DragAcceptFiles(hw, 1);
            for m in [WM_DROPFILES, 0x49 /* WM_COPYGLOBALDATA */, WM_COPYDATA] {
                ChangeWindowMessageFilterEx(hw, m, MSGFLT_ALLOW, null_mut());
            }
            START_HW.store(hw as isize, Relaxed);
            if catalog.is_none() {
                drain_ready_icons(); // absorb icons pre-warmed at startup before the first paint
                enqueue_missing_icons();
            }
        }
        FIN.set((x, fy));
        FIN_TOP.set(at_top());
        T0.set(now_ms());
        ICON_WAIT.set(false);
        if !glass {
            SetWindowRgn(hw, CreateRoundRectRgn(0, 0, w + 1, h + 1, rr(16), rr(16)), 1);
        }
        FH.set(hw);
        FLY.set(Some(k));
        if k == Kind::Start {
            start_changed();
        }
        begin_state_reads(hw, k);
        crate::liquid::note("open: window made");
        ShowWindow(hw, SW_SHOW);
        crate::liquid::note("open: shown");
        if let Some(job) = catalog {
            job.join().unwrap();
            drain_ready_icons();
            enqueue_missing_icons();
            T0.set(now_ms()); // start the fade with the complete list
        }
        if k == Kind::Start || glass {
            // The fade changes only opacity and position. Draw Start before it begins.
            // Glass: a layered window gets no paint message for being shown, so every panel but Start stayed empty
            // until its once-a-second refresh came round: up to a second of nothing after the click.
            RedrawWindow(hw, null(), null_mut(), RDW_INVALIDATE | RDW_UPDATENOW);
        }
        if !quiet {
            force_fg(hw);
        }
        crate::liquid::note("open: focused");
        if matches!(k, Kind::Quick | Kind::Wifi | Kind::Cal) {
            SetTimer(hw, 1, 1000, None);
        }
        SetTimer(hw, 3, 15, None);
    }
}

// ---------- actions ----------

unsafe fn slide(a: Act, x: i32, rect: RECT) {
    let (left, len) = (rect.left + sc(8), rect.right - rect.left - sc(16 + SL_PCT_W));
    let f = ((x - left) as f32 / len as f32).clamp(0.0, 1.0);
    if a == Act::VolSlide {
        set_volume((f * 100.0).round() as i32);
    } else {
        // the screen follows the drag, not only the release: write each level the pointer passes (#558)
        let (v, write) = crate::slider::brightness_at(BRIGHT.get(), x, left, len);
        BRIGHT.set(v);
        if let Some(v) = write {
            set_brightness(v);
        }
    }
}

// Keep plain and elevated Enter on the same result, including the initial favourites view.
fn enter_target() -> Act {
    if SEL.get() == 0 && QUERY.with_borrow(|q| q.is_empty()) && fav_on()
        && let Some(&ai) = favorites().first()
    {
        return Act::Fav(ai);
    }
    Act::App(SEL.get())
}

/// Starts the i-th app of the filtered Start list and counts the launch (search ranks by it). false = no such row.
unsafe fn launch(i: usize) -> bool {
    let Some(app) = filtered().get(i).and_then(|&ai| APPS.lock().unwrap().get(ai).cloned()) else { return false };
    if let Some(g) = app.path_str.strip_prefix(GROUP) {
        let mut open = OPEN_GROUP.lock().unwrap();
        *open = if *open == g { String::new() } else { g.to_string() };
        OPEN_GROUP_GEN.set(OPEN_GROUP_GEN.get().wrapping_add(1));
        InvalidateRect(FH.get(), null(), 0);
        return false; // the panel stays
    }
    if app.is_store {
        bump_name(&app.name); // open() counts only .lnk files
    }
    open(&app.path);
    true
}

unsafe fn run_act(a: Act, rect: RECT, x: i32) {

    match a {
        Act::VolSlide | Act::BrightSlide => {
            if a == Act::BrightSlide {
                BRIGHT_READ.with_borrow_mut(ReadSlot::invalidate);
            }
            DRAG.set(if a == Act::VolSlide { 1 } else { 2 });
            SetCapture(FH.get());
            slide(a, x, rect);
        }
        Act::WifiMore => toggle(Kind::Wifi),
        Act::WifiScan => {
            SCAN_SPIN.set(now_ms());
            SCAN_NETWORKS.set(true);
            NET_READ.with_borrow_mut(|slot| slot.requested = true);
            deliver_reads(FH.get(), Kind::Wifi); // the 1 s timer then shows what the scan finds
            InvalidateRect(FH.get(), null(), 0);
        }
        Act::WifiSwitch => wifi_radio(WIFI.get() < 0 && NETS.with_borrow(|n| n.is_empty())),
        Act::Tile(i) => match i {
            0 => wifi_radio(WIFI.get() < 0),
            5 => {
                close();
                keys(&[VK_LWIN, VK_CONTROL, b'L' as u16]); // live captions
            }
            1 => match crate::quick::bluetooth() {
                Some(on) => crate::quick::set(false, !on),
                None => {
                    // no answer from the radio list (still reading, or Windows hides it from us): do not sit silent, show Windows' page
                    crate::quick::refresh();
                    NOTE.set(t!("Нет данных о Bluetooth, открываю параметры", "No Bluetooth state, opening Settings", ja: "Bluetooth の状態を取得できません。設定を開きます", pt: "Sem estado do Bluetooth, abrindo as Configurações", zh: "无法获取蓝牙状态，正在打开设置", es: "Sin estado de Bluetooth; abriendo Configuración", de: "Kein Bluetooth-Status, Einstellungen werden geöffnet", fr: "État Bluetooth indisponible, ouverture des Paramètres", tr: "Bluetooth durumu alınamadı, Ayarlar açılıyor", tw: "無法取得藍牙狀態，正在開啟設定").into());
                    open(&wide("ms-settings:bluetooth"));
                    close();
                }
            },
            2 => {
                NET_READ.with_borrow_mut(ReadSlot::invalidate);
                crate::quick::set(true, !crate::quick::airplane().unwrap_or(false));
            }
            3 => {
                let mut pt: POINT = zeroed();
                GetCursorPos(&mut pt);
                let (nar, mag) = (crate::quick::running("Narrator.exe"), crate::quick::running("Magnify.exe"));
                let (sticky, filter) = (crate::quick::sticky_keys(), crate::quick::filter_keys());
                let items = vec![
                    MItem::new(t!("Экранный диктор", "Narrator", ja: "ナレーター", pt: "Narrador", zh: "讲述人", es: "Narrador", de: "Sprachausgabe", fr: "Narrateur", tr: "Ekran Okuyucusu", tw: "朗讀程式")).hint("Win+Ctrl+Enter").on(nar),
                    MItem::new(t!("Экранная лупа", "Magnifier", ja: "拡大鏡", pt: "Lupa", zh: "放大镜", es: "Lupa", de: "Bildschirmlupe", fr: "Loupe", tr: "Büyüteç", tw: "放大鏡")).hint("Win +/Esc").on(mag),
                    MItem::new(t!("Залипание клавиш", "Sticky keys", ja: "固定キー機能", pt: "Teclas de Aderência", zh: "粘滞键", es: "Teclas especiales", de: "Einrastfunktion", fr: "Touches rémanentes", tr: "Yapışkan Tuşlar", tw: "相黏鍵")).on(sticky).sep(),
                    MItem::new(t!("Фильтрация ввода", "Filter keys", ja: "フィルター キー機能", pt: "Teclas de Filtro", zh: "筛选键", es: "Teclas filtro", de: "Anschlagverzögerung", fr: "Touches filtres", tr: "Filtre Tuşları", tw: "篩選鍵")).on(filter),
                ];
                menu(pt.x, None, items, move |i| match i {
                    0 => keys(&[VK_LWIN, VK_CONTROL, VK_RETURN]),
                    1 => keys(if mag { &[VK_LWIN, VK_ESCAPE] } else { &[VK_LWIN, VK_OEM_PLUS] }),
                    2 => crate::quick::set_keys(false, !sticky),
                    _ => crate::quick::set_keys(true, !filter),
                });
            }
            4 => {
                crate::quick::set_energy_saver(!crate::quick::energy_saver());
                quick_changed();
            }
            6 => match crate::quick::hotspot() {
                Some(on) => crate::quick::set_hotspot(!on),
                None => {
                    NOTE.set(t!("Нет подключения к интернету для раздачи, открываю параметры", "No internet connection to share, opening Settings", ja: "共有できるインターネット接続がありません。設定を開きます", pt: "Sem conexão com a internet para compartilhar, abrindo as Configurações", zh: "没有可共享的互联网连接，正在打开设置", es: "No hay conexión a internet para compartir, abriendo Configuración", de: "Keine Internetverbindung zum Teilen, Einstellungen werden geöffnet", fr: "Aucune connexion Internet à partager, ouverture des Paramètres", tr: "Paylaşılacak internet bağlantısı yok, Ayarlar açılıyor", tw: "沒有可分享的網際網路連線，正在開啟設定").into());
                    open(&wide("ms-settings:network-mobilehotspot"));
                    close();
                }
            },
            7 => {
                if !crate::quick::set_night_light(!crate::quick::night_light().unwrap_or(false)) {
                    open(&wide("ms-settings:nightlight")); // no state of its own yet (never set up) or an unknown layout
                    close();
                } else {
                    quick_changed();
                }
            }
            8 => {
                close();
                let _ = std::process::Command::new("DisplaySwitch.exe").spawn(); // Win+P's own panel; it needs no Explorer
            }
            _ => {}
        },
        Act::Media(j) => {
            if crate::quick::MEDIA.lock().unwrap().is_some() {
                crate::quick::media(j);
            }
        }
        Act::Mute => toggle_mute(),
        Act::Outputs => output_menu(true),
        Act::Menu(i) => {
            close();
            MCLOSE.take();
            MHEAD_ACT.take();
            if let Some(pick) = MPICK.take() {
                pick(i as usize);
            }
        }
        Act::MenuClose(i) => {
            close();
            MPICK.take();
            MHEAD_ACT.take();
            if let Some(shut) = MCLOSE.take() {
                shut(i as usize);
            }
        }
        Act::MenuHead => {
            close_now(); // drop the menu at once so its fade does not sit over what the header opens (#713)
            MPICK.take();
            MCLOSE.take();
            if let Some(act) = MHEAD_ACT.take() {
                act();
            }
        }
        Act::Settings(u) => {
            open(&wide(u));
            close();
        }
        Act::Keyboard => touch_keyboard(), // the panel stays open: the keys go to its search field
        Act::Link(i) => {
            link_go(i as usize);
            close();
        }
        Act::Store => {
            if open_store() {
                close();
            } else {
                note(t!("Магазин модов работает вместе с поиском rust-search: установите его в WinRust", "The mod store comes with rust-search: install it from WinRust", ja: "MOD ストアは rust-search と一緒に動作します: WinRust でインストールしてください", pt: "A loja de mods vem com o rust-search: instale-o pela WinRust", zh: "模组商店需要 rust-search：请在 WinRust 中安装", es: "La tienda de mods viene con rust-search: instálalo desde WinRust", de: "Der Mod-Store gehört zu rust-search: Installieren Sie es über WinRust", fr: "La boutique de mods est fournie avec rust-search : installez-le depuis WinRust", tr: "Mod mağazası rust-search ile gelir; WinRust üzerinden yükle", tw: "模組商店隨附於 rust-search：請從 WinRust 安裝"));
            }
        }
        Act::CalPrev | Act::CalNext => {
            let (mut y, mut m) = CAL.get();
            m += if a == Act::CalNext { 1 } else { -1 };
            (y, m) = if m < 1 { (y - 1, 12) } else if m > 12 { (y + 1, 1) } else { (y, m) };
            CAL.set((y, m));
        }
        Act::Note(id) => crate::notif::dismiss(id),
        Act::NoteOpen(id) => crate::notif::open(id),
        Act::NoteClear => crate::notif::clear(),
        Act::CalToday => {
            let t = display_now();
            CAL.set((t.wYear as i32, t.wMonth as i32));
            SELDAY.set((0, 0, 0));
        }
        Act::CalDay(d) => {
            let (y, m) = CAL.get();
            SELDAY.set((y, m, d));
        }
        Act::RemAdd => {
            REM_PAST.set(false);
            rem_commit();
        }
        Act::RemDel(i) => {
            if let Some(r) = crate::rem::on_day(pick_day()).get(i) {
                crate::rem::remove(r);
            }
        }
        Act::Net(i) => {
            let n = NETS.with_borrow(|n| n.get(i).map(|n| (n.connected, n.profile.clone(), n.auth, n.secure, n.ssid.clone(), n.g)));
            let Some((connected, profile, auth, secure, ssid, iface)) = n else { return };
            if connected {
                // the card is information; its Disconnect button is the action
            } else if let Some(p) = profile {
                wifi_connect(&p, &iface);
                start_connecting(&ssid);
            } else if !secure {
                NETS.with_borrow(|l| wifi_join(&l[i], ""));
            } else if matches!(auth, 4 | 7 | 8 | 9) {
                PASS.set(Some((i, String::new())));
            } else {
                open(&wide("ms-settings:network-wifi"));
                close();
            }
        }
        Act::NetOff => {
            for_each_wlan(|h, g| _ = WlanDisconnect(h, g, null()));
            CONNECTING.set(None);
            NOTE.set(t!("Отключено", "Disconnected", ja: "切断", pt: "Desconectado", zh: "已断开", es: "Desconectado", de: "Getrennt", fr: "Déconnecté", tr: "Bağlı değil", tw: "已中斷連線").into());
            networks_changed();
        }
        Act::Ctx(j) => {
            let Some((ssid, ..)) = CTX.take() else { return };
            match ctx_items(&ssid).get(j as usize).map(|i| i.1) {
                Some(0) => {
                    if let Some(i) = NETS.with_borrow(|n| n.iter().position(|n| n.ssid == ssid)) {
                        run_act(Act::Net(i), rect, x);
                    }
                }
                Some(1) => run_act(Act::NetOff, rect, x),
                Some(2) => forget(&ssid),
                Some(3) => {
                    open(&wide("ms-settings:network-wifisettings"));
                    close();
                }
                _ => {}
            }
        }
        Act::App(i) => {
            if launch(i) {
                close();
            }
        }
        Act::Fav(ai) => {
            let Some(app) = APPS.lock().unwrap().get(ai).cloned() else { return };
            if app.is_store {
                bump_name(&app.name);
            }
            open(&app.path);
            close();
        }
        Act::Power(p) => {
            if matches!(p, 2 | 3) && CONFIRM.get() != p as i32 {
                CONFIRM.set(p as i32); // first click only arms it
                return;
            }
            close();
            match p {
                0 => {
                    let _ = Command::new("rundll32.exe").args(["user32.dll,LockWorkStation"]).creation_flags(NO_WINDOW).spawn();
                }
                1 => {
                    // on its own thread: the call returns only after wake-up
                    std::thread::spawn(sleep_now);
                }
                // the macOS style with a Windows update waiting: the buttons say "Update and ...", and do that
                2 if update_at_power() && crate::mac::power_with_update(true) => {}
                3 if update_at_power() && crate::mac::power_with_update(false) => {}
                2 => {
                    let _ = Command::new("shutdown").args(["/r", "/t", "0"]).creation_flags(NO_WINDOW).spawn();
                }
                4 => {
                    let _ = Command::new("shutdown").arg("/h").creation_flags(NO_WINDOW).spawn();
                }
                _ => {
                    let _ = Command::new("shutdown").args(["/s", "/t", "0"]).creation_flags(NO_WINDOW).spawn();
                }
            }
        }
    }
}

pub use winrust_common::power::sleep_now;

/// Start's restart and shut down buttons finish a waiting Windows update on the way (the macOS style).
fn update_at_power() -> bool {
    crate::mac() && crate::mac::update_waits()
}

// ---------- painting ----------

/// Start in the macOS style, laid out like Spotlight: a big search line over a hairline, the apps as plain rows on the
/// glass with their icons scaled smoothly, the chosen row filled in the system blue, quiet power buttons at the foot.
/// The rows sit where rects() puts them, so clicks, keys and scrolling work as in the other styles.
/// The Control Center on glass (the layout is described at QW).
unsafe fn mac_quick(dc: HDC, w: i32, h: i32, hot: &dyn Fn(Act) -> bool, [f_txt, f_small, f_glyph, f_gs, f_semi]: [HFONT; 5]) {
    use crate::mac::{fill_round, wash};
    let rs = rects(Kind::Quick);
    let at = |a: Act| rs.iter().find(|x| x.1 == a).map(|x| x.0);
    let (q, states, tiles) = { let _t = crate::liquid::Span::new("    q-state"); tile_faces() };
    let light = style().light();
    let white = rgb(255, 255, 255);
    let soft = mix(pal().text, pal().dim, 0.45); // names under the round buttons, icons that do nothing
    let f_tiny = CreateFontW(-sc(11), 0, 0, 0, 500, 0, 0, 0, 1, 0, 0, 5, 0, wide(ui_face()).as_ptr());
    // a round icon button: lit in the accent when on, a patch of lighter glass when off
    let badge = |rc: RECT, on: bool, over: bool| {
        if on {
            fill(dc, rc, if over { mix(pal().accent, white, 0.1) } else { pal().accent }, rc.right - rc.left);
        } else {
            wash(dc, rc, if over { 0.2 } else { 0.12 }, (rc.right - rc.left) / 2);
        }
    };

    let drawn = tiles_drawn();
    let vis = visible_tiles();
    let grab = TILE_GRAB.get().filter(|&g| dragging(g) && vis.contains(&g.0));
    let lifted = grab.map(|g| g.0 as usize);
    // the place each tile is in, or is making for while one is dragged over the others; the dragged one keeps the
    // shape of the place it was taken from until it is dropped
    let to = visible_order(
        match grab {
            Some((t, _, (x, y))) => tile_under(x, y).map_or(order(), |u| moved(order(), t, u)),
            None => order(),
        },
        tile_caps(),
    );
    let mut ids: Vec<usize> = vis.into_iter().map(|i| i as usize).filter(|&i| Some(i) != lifted).collect();
    ids.extend(lifted); // last, so it passes over the others
    for i in ids {
        let (glyph, label, sub) = &tiles[i];
        let up = lifted == Some(i);
        let p = if up { place_of(i as u8) } else { to.iter().position(|&x| x as usize == i).unwrap_or(0) };
        let ((tl, tt), (tw, th)) = (drawn[i], slot_size(p));
        let (on, over) = (states[i], hot(Act::Tile(i as u8)) && lifted.is_none());
        let ink = if on { on_accent() } else { pal().text };
        let icon = |rc: RECT| {
            if i == 0 {
                // the same arcs as the dock: lit by the signal, a cross when not connected
                let faint = mix(ink, if on { pal().accent } else if light { rgb(225, 227, 232) } else { rgb(70, 72, 80) }, 0.55);
                wifi_glyph(dc, (rc.left + rc.right) / 2, (rc.top + rc.bottom) / 2 - sc(1), sc(15), if q >= 0 { arcs_lit(q) } else { 0 }, ink, faint, if q < 0 { 1 } else { 0 });
            } else {
                SelectObject(dc, f_glyph);
                text(dc, glyph, rc, ink, DT_CENTER);
            }
        };
        if p < 4 {
            let full = r(tl, tt, tl + tw, tt + th);
            wash(dc, full, if up { 0.22 } else if over { 0.14 } else { 0.09 }, sc(20));
            let b = r(tl + 10, tt + 12, tl + 46, tt + 48);
            badge(b, on, false);
            icon(b);
            let arrow = if up { None } else { more_rect(i as u8) };
            let right = tl + tw - if arrow.is_some() { 36 } else { 10 };
            SelectObject(dc, f_semi);
            if sub.is_empty() {
                text(dc, label.as_str(), r(tl + 54, tt, right, tt + th), pal().text, DT_LEFT);
            } else {
                text(dc, label.as_str(), r(tl + 54, tt + 12, right, tt + 30), pal().text, DT_LEFT);
                SelectObject(dc, f_small);
                text(dc, sub, r(tl + 54, tt + 30, right, tt + 47), pal().dim, DT_LEFT);
            }
            if let Some((mr, ma)) = arrow {
                wash(dc, mr, if hot(ma) { 0.14 } else { 0.0 }, sc(15));
                SelectObject(dc, f_gs);
                text(dc, "\u{E76C}", mr, if hot(ma) { pal().text } else { pal().dim }, DT_CENTER);
            }
        } else {
            let cx = tl + tw / 2;
            let b = r(cx - 22, tt + 2, cx + 22, tt + 46);
            if up {
                wash(dc, RECT { left: b.left - sc(3), top: b.top - sc(3), right: b.right + sc(3), bottom: b.bottom + sc(3) }, 0.14, sc(25));
            }
            badge(b, on, over);
            icon(b);
            // the name in up to two lines, centred under the button
            SelectObject(dc, f_tiny);
            SetTextColor(dc, if on || over { pal().text } else { soft });
            let mut lr = r(tl + 1, tt + 50, tl + tw - 1, tt + 80);
            DrawTextW(dc, wide(label).as_ptr(), -1, &mut lr, DT_CENTER | DT_WORDBREAK | DT_NOPREFIX | DT_END_ELLIPSIS | 0x2000 /* DT_EDITCONTROL: no half line */);
        }
    }

    // the sliders: a capsule that fills up to a white knob, the icon in a round button at its left
    let (vol, muted) = VOL.get();
    let slider = |y: i32, frac: f32, glyph: &str, ink: u32, press: Option<Act>| {
        let b = r(QM, y + 4, QM + 32, y + 36);
        if let Some(a) = press {
            wash(dc, b, if hot(a) { 0.18 } else { 0.09 }, sc(16));
        }
        SelectObject(dc, f_glyph);
        text(dc, glyph, b, ink, DT_CENTER);
        let c = r(QM + 38, y + 5, w - QM, y + 35);
        let (cw, kd) = ((c.right - c.left) as f32, (c.bottom - c.top) as f32);
        wash(dc, c, 0.12, (kd / 2.0) as i32);
        let end = kd + (cw - kd) * frac.clamp(0.0, 1.0);
        let (x, yy) = (c.left as f32, c.top as f32);
        fill_round(dc, x, yy, end, kd, kd / 2.0, if light { pal().accent } else { rgb(236, 237, 240) }, 1.0);
        // the knob: white, with a faint dark ring that sets it off from the fill
        fill_round(dc, x + end - kd - 1.0, yy - 1.0, kd + 2.0, kd + 2.0, kd / 2.0 + 1.0, rgb(0, 0, 0), 0.16);
        fill_round(dc, x + end - kd, yy, kd, kd, kd / 2.0, white, 1.0);
    };
    let mut y = sl_top();
    let b = BRIGHT.get();
    if b >= 0 {
        slider(y, b as f32 / 100.0, "\u{E706}", soft, None);
        y += 44;
    }
    slider(y, if muted { 0.0 } else { vol.max(0) as f32 / 100.0 }, if muted || vol == 0 { "\u{E74F}" } else { "\u{E767}" }, if muted { BAD } else { pal().text }, Some(Act::Mute));
    // where the sound goes: the device's name in a capsule, a click lists the others to switch to
    if let Some(row) = at(Act::Outputs) {
        wash(dc, row, if hot(Act::Outputs) { 0.17 } else { 0.08 }, (row.bottom - row.top) / 2);
        SelectObject(dc, f_gs);
        text(dc, "\u{E7F5}", RECT { right: row.left + sc(38), ..row }, soft, DT_CENTER);
        SelectObject(dc, f_small);
        crate::OUTPUT_NAME.with_borrow(|name| {
            let label = if name.is_empty() { output_title() } else { name.as_str() };
            text(dc, label, RECT { left: row.left + sc(38), right: row.right - sc(32), ..row }, pal().text, DT_LEFT);
        });
        SelectObject(dc, f_gs);
        text(dc, "\u{E76C}", RECT { left: row.right - sc(32), ..row }, soft, DT_CENTER);
    }

    // the player: what plays now, previous / play or pause / next
    let mc = media_card(w);
    wash(dc, mc, 0.09, sc(20));
    let m = crate::quick::MEDIA.lock().unwrap().clone();
    let tr = RECT { left: mc.left + sc(16), top: mc.top + sc(11), right: mc.right - sc(12 + 40 * 3 + 6), bottom: mc.top + sc(31) };
    match &m {
        Some(m) => {
            SelectObject(dc, f_semi);
            let named = !m.artist.is_empty();
            let title = if m.title.is_empty() { t!("Без названия", "Untitled", ja: "タイトルなし", pt: "Sem título", zh: "无标题") } else { m.title.as_str() };
            text(dc, title, if named { tr } else { RECT { top: mc.top, bottom: mc.bottom, ..tr } }, pal().text, DT_LEFT);
            SelectObject(dc, f_small);
            text(dc, &m.artist, RECT { top: tr.bottom, bottom: tr.bottom + sc(18), ..tr }, pal().dim, DT_LEFT);
        }
        None => {
            SelectObject(dc, f_txt);
            text(dc, t!("Ничего не воспроизводится", "Nothing playing", ja: "再生中のメディアはありません", pt: "Nada em reprodução", zh: "没有正在播放的内容"), RECT { top: mc.top, bottom: mc.bottom, ..tr }, pal().dim, DT_LEFT);
        }
    }
    SelectObject(dc, f_glyph);
    for (rc, a) in rs.iter().filter(|(_, a)| matches!(a, Act::Media(_))) {
        let Act::Media(j) = *a else { continue };
        if m.is_some() && hot(*a) {
            wash(dc, *rc, 0.16, (rc.right - rc.left) / 2);
        }
        let glyph = match j { 0 => "\u{E892}", 2 => "\u{E893}", _ if m.as_ref().is_some_and(|m| m.playing) => "\u{E769}", _ => "\u{E768}" };
        text(dc, glyph, *rc, if m.is_some() { pal().text } else { mix(pal().dim, pal().bg, 0.35) }, DT_CENTER);
    }

    // the foot: the battery in a capsule, the gear in a circle
    let (pct, ac) = BAT.get();
    if pct >= 0 {
        let pill = r(QM, h - QM - 36, QM + 94, h - QM);
        wash(dc, pill, 0.09, sc(18));
        SelectObject(dc, f_glyph);
        text(dc, if ac { "\u{E83E}" } else { "\u{E83F}" }, r(QM + 10, h - QM - 36, QM + 38, h - QM), if ac { GOOD } else if pct <= 15 { BAD } else { pal().text }, DT_CENTER);
        SelectObject(dc, f_semi);
        text(dc, &format!("{pct}%"), r(QM + 44, h - QM - 36, QM + 90, h - QM), pal().text, DT_LEFT);
    }
    if let Some(gear) = at(Act::Settings("ms-settings:")) {
        wash(dc, gear, if hot(Act::Settings("ms-settings:")) { 0.18 } else { 0.09 }, sc(18));
        SelectObject(dc, f_glyph);
        text(dc, "\u{E713}", gear, pal().text, DT_CENTER);
    }
    SelectObject(dc, f_txt);
    DeleteObject(f_tiny);
}

unsafe fn mac_start(dc: HDC, w: i32, h: i32, hot: &dyn Fn(Act) -> bool, [f_txt, f_small, f_glyph, f_gs, f_semi]: [HFONT; 5]) {
    let k = Kind::Start;
    let rs = rects(k);
    let white = rgb(255, 255, 255);
    let line = crate::mac::hair();
    // the search line
    let big = CreateFontW(-sc(20), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(ui_face()).as_ptr());
    let gbig = CreateFontW(-sc(18), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(winrust_common::style::icon_face()).as_ptr());
    SelectObject(dc, gbig);
    text(dc, "\u{E721}", r(18, 18, 50, 58), pal().dim, DT_CENTER);
    SelectObject(dc, big);
    let q = QUERY.with_borrow(|q| q.clone());
    let field = r(58, 18, w - 64, 58);
    if q.is_empty() {
        text(dc, t!("Поиск приложений", "Search apps", ja: "アプリを検索", pt: "Pesquisar apps", zh: "搜索应用"), field, mix(pal().dim, pal().bg, 0.2), DT_LEFT);
    } else {
        text(dc, &q, field, if SELALL.get() { pal().accent } else { pal().text }, DT_LEFT);
    }
    let mut tr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    if !q.is_empty() {
        DrawTextW(dc, wide(&q).as_ptr(), -1, &mut tr, DT_SINGLELINE | DT_NOPREFIX | DT_CALCRECT);
    }
    let cx = (sc(58) + tr.right).min(sc(w - 64)) + sc(1);
    fill(dc, RECT { left: cx, top: sc(26), right: cx + sc(2).max(1), bottom: sc(50) }, pal().accent, sc(2));
    SelectObject(dc, f_txt);
    DeleteObject(big);
    DeleteObject(gbig);
    if let Some((kr, ka)) = rs.iter().copied().find(|(_, a)| *a == Act::Keyboard) {
        crate::mac::wash(dc, kr, if hot(ka) { 0.1 } else { 0.0 }, sc(8));
        SelectObject(dc, f_gs);
        text(dc, "\u{E765}", kr, if hot(ka) { pal().text } else { mix(pal().dim, pal().bg, 0.3) }, DT_CENTER);
    }
    fill(dc, r(0, 66 - 4, w, 66 - 4 + 1), line, 0);
    let sel = SEL.get();
    // the mod store: a row like an app's, its tile in the accent
    if let Some((sr, sa)) = rs.iter().copied().find(|(_, a)| *a == Act::Store) {
        let sr = RECT { top: sr.top + sc(4), bottom: sr.bottom - sc(4), ..sr };
        crate::mac::wash(dc, sr, if hot(sa) { 0.08 } else { 0.0 }, sc(10));
        let tile = RECT { left: sr.left + sc(10), top: (sr.top + sr.bottom) / 2 - sc(14), right: sr.left + sc(38), bottom: (sr.top + sr.bottom) / 2 + sc(14) };
        fill(dc, tile, pal().accent, sc(14));
        SelectObject(dc, f_glyph);
        text(dc, "\u{E719}", tile, white, DT_CENTER);
        SelectObject(dc, f_semi);
        text(dc, t!("Магазин модов", "Mod store", ja: "MOD ストア", pt: "Loja de mods", zh: "模组商店"), RECT { left: sr.left + sc(50), top: sr.top, right: sr.right - sc(30), bottom: (sr.top + sr.bottom) / 2 + sc(1) }, pal().text, DT_LEFT);
        SelectObject(dc, f_small);
        text(dc, t!("Фишки от сообщества", "Features from the community", ja: "コミュニティ製の機能", pt: "Recursos da comunidade", zh: "社区制作的功能"), RECT { left: sr.left + sc(50), top: (sr.top + sr.bottom) / 2 - sc(1), right: sr.right - sc(30), bottom: sr.bottom }, pal().dim, DT_LEFT);
        SelectObject(dc, f_gs);
        text(dc, "\u{E76C}", RECT { left: sr.right - sc(30), right: sr.right - sc(8), ..sr }, pal().dim, DT_CENTER);
    }
    let f = filtered();
    SelectObject(dc, f_txt);
    if f.is_empty() {
        let msg = if q.is_empty() { t!("Здесь пока пусто", "Nothing here yet", ja: "まだ何もありません", pt: "Nada aqui ainda", zh: "这里还什么都没有") } else { t!("Приложения не найдены", "No apps found", ja: "アプリが見つかりません", pt: "Nenhum app encontrado", zh: "未找到应用") };
        text(dc, msg, r(24, list_y() + 4, w - 24, list_y() + 40), pal().dim, DT_LEFT);
    }
    // quick access: the favourites as tiles, a hairline under them
    if fav_on() {
        let names: Vec<(String, Vec<u16>)> = { let a = APPS.lock().unwrap(); rs.iter().filter_map(|(_, x)| if let Act::Fav(i) = x { a.get(*i).map(|e| (e.name.clone(), e.path.clone())) } else { None }).collect() };
        let mut n = 0;
        for (rc, a) in &rs {
            let Act::Fav(_) = *a else { continue };
            let Some(app) = names.get(n) else { break };
            n += 1;
            crate::mac::wash(dc, *rc, if hot(*a) { 0.09 } else { 0.0 }, sc(14));
            let ic = ICONS.with_borrow_mut(|m| *m.entry(app.1.clone()).or_insert_with(|| { let t = lnk_target(&app.1); lnk_icon(&app.1, &t) }));
            let sz = sc(44);
            let ix = (rc.left + rc.right - sz) / 2;
            if !ic.is_null() {
                crate::mac::draw_icon(dc, ic, ix as f32, (rc.top + sc(10)) as f32, sz as f32, 0.0);
            }
            SelectObject(dc, f_small);
            text(dc, &app.0, RECT { left: rc.left + sc(4), top: rc.top + sc(58), right: rc.right - sc(4), bottom: rc.bottom - sc(4) }, pal().text, DT_CENTER | DT_END_ELLIPSIS);
        }
        let y = fav_y() + fav_h() - 3;
        fill(dc, r(20, y, w - 20, y + 1), line, 0);
    }
    let lead = q.is_empty() && fav_on(); // nothing typed: the favourites lead, no row is lit
    // the recent apps lead the list: a caption says which part is on top, a hairline closes it
    let seg = SEG.get();
    let top = SCROLL.get();
    if cap_h() > 0 && !f.is_empty() {
        let cap = if top < seg.at {
            t!("Закреплённые", "Pinned")
        } else if top < seg.at + seg.n {
            t!("Недавние", "Recent")
        } else {
            t!("Все приложения", "All apps")
        };
        SelectObject(dc, f_small);
        text(dc, cap, r(24, list_y() - cap_h() + 4, w - 24, list_y() - 2), pal().dim, DT_LEFT);
    }
    // the places and tools at the right: a symbol and a name, lit under the pointer
    if links_on() {
        let side = w - SIDE_W;
        let f_link = CreateFontW(-sc(14), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(winrust_common::style::icon_face()).as_ptr());
        fill(dc, r(side - 5, fav_y() + fav_h() + 12, side - 4, h - 64 - 12), line, 0);
        for (rc, a) in &rs {
            let Act::Link(i) = *a else { continue };
            let Some(&(glyph, en, ru, _)) = i18n::style::START_LINKS.get(i as usize) else { continue };
            let rc = RECT { top: rc.top + sc(1), bottom: rc.bottom - sc(1), ..*rc };
            crate::mac::wash(dc, rc, if hot(*a) { 0.08 } else { 0.0 }, sc(8));
            SelectObject(dc, f_link);
            text(dc, glyph, RECT { left: rc.left + sc(6), right: rc.left + sc(28), ..rc }, if hot(*a) { pal().text } else { mix(pal().text, pal().dim, 0.6) }, DT_CENTER);
            SelectObject(dc, f_small);
            text(dc, t!(ru, en), RECT { left: rc.left + sc(34), right: rc.right - sc(4), ..rc }, if hot(*a) { pal().text } else { mix(pal().text, pal().dim, 0.25) }, DT_LEFT | DT_END_ELLIPSIS);
        }
        SelectObject(dc, f_txt);
        DeleteObject(f_link);
    }
    let apps = APPS.lock().unwrap();
    let open_group = OPEN_GROUP.lock().unwrap().clone();
    for (rc, a) in &rs {
        let Act::App(i) = *a else { continue };
        let Some(app) = f.get(i).and_then(|&ai| apps.get(ai)) else { continue };
        if q.is_empty() && i > top && (i == seg.at || i == seg.at + seg.n) {
            fill(dc, RECT { left: rc.left + sc(10), top: rc.top, right: rc.right - sc(10), bottom: rc.top + sc(1).max(1) }, line, 0);
        }
        let fresh = q.is_empty() && i >= seg.at && i < seg.at + seg.new; // installed lately, not opened yet
        let rc = RECT { top: rc.top + sc(2), bottom: rc.bottom - sc(2), ..*rc };
        let chosen = i == sel && !lead;
        let pulse = JUST.with_borrow(|j| {
            let age = now_ms().saturating_sub(j.1) as f32 / 1200.0;
            if age < 1.0 && !j.0.is_empty() && app.path == wide(&j.0) { (1.0 - age) * (1.0 - age) } else { 0.0 }
        });
        if pulse > 0.0 {
            BUSY.set(true);
        }
        if chosen {
            fill(dc, rc, mix(pal().accent, white, 0.25 * pulse), sc(12));
        } else {
            crate::mac::wash(dc, rc, if hot(*a) { 0.07 } else { 0.0 } + 0.2 * pulse, sc(12));
        }
        let ink = |c: u32| if chosen { white } else { c };
        let id = app.path_str.as_str();
        let icon = RECT { left: rc.left + sc(10), top: (rc.top + rc.bottom) / 2 - sc(12), right: rc.left + sc(34), bottom: (rc.top + rc.bottom) / 2 + sc(12) };
        if let Some(folder) = id.strip_prefix(GROUP) {
            // a Start menu folder: a folder glyph that turns when it is open
            SelectObject(dc, f_glyph);
            text(dc, if folder == open_group { "\u{E838}" } else { "\u{E8B7}" }, icon, ink(mix(pal().accent, white, 0.15)), DT_CENTER);
        } else {
            let ic = ICONS.with_borrow_mut(|m| {
                *m.entry(app.path.clone()).or_insert_with(|| {
                    let t = lnk_target(&app.path);
                    lnk_icon(&app.path, &t)
                })
            });
            if !ic.is_null() {
                crate::mac::draw_icon(dc, ic, icon.left as f32, icon.top as f32, sc(24) as f32, 0.0);
            }
        }
        // at the right: what Enter does, or that the app is new; the name has the rest of the row
        let kind = if chosen && !q.is_empty() { "↵" } else if fresh { t!("Новое", "New") } else { "" };
        let tag = if kind.is_empty() { sc(14) } else { sc(58) };
        SelectObject(dc, f_txt);
        text(dc, &app.name, RECT { left: rc.left + sc(46), top: rc.top, right: rc.right - tag, bottom: rc.bottom }, ink(pal().text), DT_LEFT | DT_END_ELLIPSIS);
        SelectObject(dc, f_small);
        text(dc, kind, RECT { left: rc.right - tag, top: rc.top, right: rc.right - sc(14), bottom: rc.bottom }, if chosen { mix(white, pal().accent, 0.25) } else if fresh { pal().accent } else { pal().dim }, DT_RIGHT);
    }
    drop(apps);
    // the foot: who is signed in (or a note), and the power buttons, quiet until pointed at
    fill(dc, r(0, h - 64, w, h - 63), line, 0);
    let update = update_at_power();
    for (rc, a) in &rs {
        let Act::Power(p) = *a else { continue };
        let armed = CONFIRM.get() == p as i32;
        if armed {
            fill(dc, *rc, BAD, sc(10));
        } else {
            crate::mac::wash(dc, *rc, if hot(*a) { 0.1 } else { 0.0 }, sc(10));
        }
        SelectObject(dc, f_glyph);
        text(dc, power_face(p).0, *rc, if armed { white } else if hot(*a) { pal().text } else { pal().dim }, DT_CENTER);
        if update && matches!(p, 2 | 3) && !armed {
            // a Windows update waits for this button: a dot in the accent at its corner
            let d = sc(6) as f32;
            crate::mac::fill_round(dc, rc.right as f32 - sc(9) as f32 - d, rc.top as f32 + sc(7) as f32, d, d, d / 2.0, pal().accent, 1.0);
        }
    }
    SelectObject(dc, f_small);
    let note = NOTE.with_borrow(|n| n.clone());
    let hint = match CONFIRM.get() {
        2 if update => t!("Нажмите ещё раз: обновить и перезагрузить", "Click again to update and restart").to_string(),
        3 if update => t!("Нажмите ещё раз: обновить и выключить", "Click again to update and shut down").to_string(),
        2 => t!("Нажмите ещё раз для перезагрузки", "Click again to restart", ja: "もう一度クリックで再起動", pt: "Clique de novo para reiniciar", zh: "再次点击以重启").to_string(),
        3 => t!("Нажмите ещё раз для выключения", "Click again to shut down", ja: "もう一度クリックでシャットダウン", pt: "Clique de novo para desligar", zh: "再次点击以关机").to_string(),
        _ if !note.is_empty() => note,
        // the buttons are bare icons: the one under the pointer says what it does
        _ => match rs.iter().find_map(|(_, a)| if let Act::Power(p) = *a { hot(*a).then_some(p) } else { None }) {
            Some(2) if update => t!("Обновить и перезагрузить", "Update and restart").to_string(),
            Some(3) if update => t!("Обновить и выключить", "Update and shut down").to_string(),
            Some(p) => power_face(p).1.to_string(),
            None => String::new(),
        },
    };
    // who is signed in: the account's picture (a plain disc without one) and its name; a click opens the account's
    // page. A hint (what a power button does, a note) takes the name's place while there is one.
    let me = rs.iter().copied().find(|(_, a)| matches!(a, Act::Settings(_)));
    if let Some((rc, a)) = me {
        crate::mac::wash(dc, rc, if hot(a) && hint.is_empty() { 0.08 } else { 0.0 }, sc(12));
    }
    let (ax, ay, d) = (sc(20), sc(h - 32) - sc(14), sc(28));
    if !crate::mac::draw_avatar(dc, ax as f32, ay as f32, d as f32) {
        crate::mac::fill_round(dc, ax as f32, ay as f32, d as f32, d as f32, d as f32 / 2.0, pal().text, 0.12);
        SelectObject(dc, f_gs);
        text(dc, "\u{E77B}", RECT { left: ax, top: ay, right: ax + d, bottom: ay + d }, pal().dim, DT_CENTER);
    }
    let named = hint.is_empty();
    SelectObject(dc, if named { f_txt } else { f_small });
    let who = if named { crate::mac::user_name() } else { hint };
    text(dc, &who, r(58, h - 52, w - 16 - 44 * power_order().len() as i32 - 8, h - 12), if named { pal().text } else { pal().dim }, DT_LEFT | DT_END_ELLIPSIS);
}

/// The menu rows of the macOS style: plain text on the glass; the row under the pointer filled in the system blue with
/// white text (at once, as on a Mac), a check mark in front of the current choice, shortcuts in grey at the right.
unsafe fn mac_menu_rows(dc: HDC, rs: &[(RECT, Act)], hot: &dyn Fn(Act) -> bool, [f_txt, f_small, f_gs]: [HFONT; 3]) {
    MITEMS.with_borrow(|items| {
        let checks = items.iter().any(|it| it.on);
        for (rc, a) in rs.iter() {
            let Act::Menu(i) = *a else { continue };
            let it = &items[i as usize];
            let rc = RECT { left: rc.left, right: rc.right, top: rc.top + sc(1), bottom: rc.bottom - sc(1) };
            if it.sep {
                fill(dc, RECT { left: rc.left + sc(8), top: rc.top - sc(5), right: rc.right - sc(8), bottom: rc.top - sc(5) + sc(1).max(1) }, crate::mac::hair(), 0);
            }
            let lit = hot(*a) || hot(Act::MenuClose(i));
            if lit {
                fill(dc, rc, if it.danger { BAD } else { pal().accent }, sc(10));
            }
            let ink = |c: u32| if lit { rgb(255, 255, 255) } else { c };
            let mut lx = rc.left + if checks { sc(26) } else { sc(12) };
            if it.on {
                SelectObject(dc, f_gs);
                text(dc, "\u{E73E}", RECT { left: rc.left + sc(6), right: rc.left + sc(24), ..rc }, ink(pal().text), DT_CENTER);
            }
            if !it.icon.is_null() {
                crate::mac::draw_icon(dc, it.icon, lx as f32, ((rc.top + rc.bottom) / 2 - sc(8)) as f32, sc(16) as f32, 0.0);
                lx += sc(24);
            }
            let mut rx = rc.right - sc(12);
            if let Some(&(xr, xa)) = rs.iter().find(|(_, b)| *b == Act::MenuClose(i)) {
                if lit {
                    SelectObject(dc, f_gs);
                    text(dc, "\u{E711}", xr, if hot(xa) { rgb(255, 255, 255) } else { mix(rgb(255, 255, 255), pal().accent, 0.35) }, DT_CENTER);
                }
                rx = xr.left - sc(6);
            }
            SelectObject(dc, f_small);
            if !it.hint.is_empty() {
                text(dc, &it.hint, RECT { left: lx, right: rx, ..rc }, if lit { mix(rgb(255, 255, 255), pal().accent, 0.25) } else { pal().dim }, DT_RIGHT);
            }
            SelectObject(dc, f_txt);
            let col = if it.danger { BAD } else { pal().text };
            text(dc, &it.label, RECT { left: lx, right: rx - match it.hint.chars().count() { 0 => 0, 1..=2 => sc(20), _ => sc(96) }, ..rc }, ink(col), DT_LEFT);
        }
    });
}

/// A slider: a thick rounded track filled in the accent up to `frac`, and a white knob with a soft shadow.
/// What the nine tiles show now: the Wi-Fi signal (-1: not connected), which are switched on, and of each its icon,
/// name and state line.
unsafe fn tile_faces() -> (i32, [bool; TILES as usize], [(&'static str, String, String); TILES as usize]) {
    let q = WIFI.get();
    let ssid = NETS.with_borrow(|n| n.iter().find(|n| n.connected).map(|n| n.ssid.clone()));
    let wsub = match (q >= 0, ssid) {
        (true, Some(s)) => s,
        (true, None) => t!("Подключено", "Connected", ja: "接続済み", pt: "Conectado", zh: "已连接", es: "Conectado", de: "Verbunden", fr: "Connecté", tr: "Bağlı", tw: "已連線").into(),
        _ if NETS.with_borrow(|n| n.is_empty()) => t!("Выключен", "Off", ja: "オフ", pt: "Desligado", zh: "关", es: "Desactivado", de: "Aus", fr: "Désactivé", tr: "Kapalı", tw: "關閉").into(),
        _ => t!("Не подключено", "Not connected", ja: "未接続", pt: "Não conectado", zh: "未连接", es: "No conectado", de: "Nicht verbunden", fr: "Non connecté", tr: "Bağlı değil", tw: "未連線").into(),
    };
    let QuickState { access: acc, saver: eco, night_light: night } = QUICK_CACHE.get();
    let (bt, air) = (crate::quick::bluetooth(), crate::quick::airplane());
    let onoff = |b: Option<bool>| match b {
        Some(true) => t!("Вкл.", "On", ja: "オン", pt: "Ligado", zh: "开", es: "Activado", de: "Ein", fr: "Activé", tr: "Açık", tw: "開啟").to_string(),
        Some(false) => t!("Выкл.", "Off", ja: "オフ", pt: "Desligado", zh: "关", es: "Desactivado", de: "Aus", fr: "Désactivé", tr: "Kapalı", tw: "關閉").to_string(),
        None => t!("Нет", "None", ja: "なし", pt: "Nenhum", zh: "无", es: "Ninguno", de: "Keine", fr: "Aucun", tr: "Yok", tw: "無").to_string(),
    };
    let hot = crate::quick::hotspot();
    let states = [q >= 0, bt == Some(true), air == Some(true), acc, eco, false, hot == Some(true), night == Some(true), false];
    let tiles = [
        ("\u{E701}", "Wi‑Fi".to_string(), wsub),
        ("\u{E702}", t!("Bluetooth", "Bluetooth", ja: "Bluetooth", pt: "Bluetooth", zh: "蓝牙", tw: "藍牙").to_string(), onoff(bt)),
        ("\u{E709}", t!("Авиарежим", "Airplane mode", ja: "機内モード", pt: "Modo avião", zh: "飞行模式", es: "Modo avión", de: "Flugzeugmodus", fr: "Mode avion", tr: "Uçak modu", tw: "飛航模式").to_string(), onoff(air)),
        ("\u{E776}", t!("Спец. возможности", "Accessibility", ja: "アクセシビリティ", pt: "Acessibilidade", zh: "辅助功能", es: "Accesibilidad", de: "Barrierefreiheit", fr: "Accessibilité", tr: "Erişilebilirlik", tw: "協助工具").to_string(), onoff(Some(acc))),
        ("\u{E945}", t!("Экономия энергии", "Energy saver", ja: "省エネ", pt: "Economia de energia", zh: "节能模式", es: "Modo ahorro", de: "Energiesparmodus", fr: "Économiseur d’énergie", tr: "Enerji tasarrufu", tw: "省電模式").to_string(), onoff(Some(eco))),
        ("\u{E7F0}", t!("Субтитры", "Live captions", ja: "ライブ キャプション", pt: "Legendas ao vivo", zh: "实时字幕", es: "Subtítulos", de: "Live-Untertitel", fr: "Sous-titres en direct", tr: "Canlı altyazılar", tw: "即時字幕").to_string(), String::new()),
        ("\u{E704}", t!("Точка доступа", "Mobile hotspot", ja: "モバイル ホットスポット", pt: "Hotspot móvel", zh: "移动热点", es: "Zona Wi-Fi", de: "Mobiler Hotspot", fr: "Point d’accès mobile", tr: "Mobil erişim noktası", tw: "行動熱點").to_string(), onoff(hot)),
        ("\u{E708}", t!("Ночной свет", "Night light", ja: "夜間モード", pt: "Luz noturna", zh: "夜间模式", es: "Luz nocturna", de: "Nachtlicht", fr: "Éclairage nocturne", tr: "Gece ışığı", tw: "夜間光線", ko: "야간 모드").to_string(), onoff(night)),
        ("\u{E7F4}", t!("Проецировать", "Project", ja: "表示", pt: "Projetar", zh: "投影", es: "Proyectar", de: "Projizieren", fr: "Projeter", tr: "Yansıt", tw: "投影").to_string(), String::new()),
    ];
    (q, states, tiles)
}

unsafe fn track(dc: HDC, rc: RECT, frac: f32) {
    let (l, rr, m, th) = (rc.left + sc(10), rc.right - sc(10 + SL_PCT_W), (rc.top + rc.bottom) / 2, sc(3));
    fill(dc, RECT { left: l, top: m - th, right: rr, bottom: m + th }, mix(card(), pal().text, 0.12), 2 * th);
    let x = l + ((rr - l) as f32 * frac.clamp(0.0, 1.0)) as i32;
    fill(dc, RECT { left: l, top: m - th, right: x.max(l + 2 * th), bottom: m + th }, pal().accent, 2 * th);
    let kr = sc(10);
    fill(dc, RECT { left: x - kr - 1, top: m - kr, right: x + kr + 1, bottom: m + kr + sc(2) }, mix(card(), 0, 0.22), 2 * kr + 2);
    fill(dc, RECT { left: x - kr, top: m - kr, right: x + kr, bottom: m + kr }, if style().light() { rgb(255, 255, 255) } else { mix(pal().text, card(), 0.04) }, 2 * kr);
}

#[derive(Clone, Copy)]
struct QuickState {
    access: bool,
    saver: bool,
    night_light: Option<bool>,
}

impl QuickState {
    fn read() -> Self {
        use crate::quick;
        Self {
            access: quick::accessibility_on(),
            saver: quick::energy_saver(),
            night_light: quick::night_light(),
        }
    }
}

/// Horizontal position of the Start panel. The Oxid dock is centered, so its Start button has its own
/// screen position; the ordinary bar keeps its left/center setting.
fn start_panel_x(screen_w: i32, panel_w: i32, dock_start_cx: Option<i32>, left: bool, margin: i32) -> i32 {
    let x = match dock_start_cx {
        Some(cx) => cx - panel_w / 2,
        None if left => margin,
        None => (screen_w - panel_w) / 2,
    };
    x.min(screen_w - panel_w - margin).max(margin)
}

/// Corner radius of a panel of glass: menus are tighter, like a Mac's.
fn glass_radius(k: Kind) -> i32 {
    match k {
        Kind::Menu => sc(12),
        Kind::Quick => sc(28), // rounder: what is in it is capsules and circles
        _ => sc(20),
    }
}

// ---------- window proc ----------

unsafe extern "system" fn proc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_TIMER && wp == 3 {
        anim_step(hw); // also for the fading-out ghost window
        return 0;
    }
    if hw != FH.get() {
        return DefWindowProcW(hw, msg, wp, lp); // ghost or a window still being created
    }
    let Some(k) = FLY.get() else { return DefWindowProcW(hw, msg, wp, lp) };
    let (x, y) = ((lp & 0xffff) as i16 as i32, (lp >> 16 & 0xffff) as i16 as i32);
    match msg {
        READS_READY => deliver_reads(hw, k),
        WIFI_CHANGED if matches!(k, Kind::Quick | Kind::Wifi) => networks_changed(),
        BRIGHTNESS_CHANGED if k == Kind::Quick => {
            BRIGHT_READ.with_borrow_mut(|slot| {
                slot.invalidate();
                slot.requested = true;
            });
            deliver_reads(hw, k);
        }
        RADIOS_CHANGED if k == Kind::Quick => {
            resize_state_panel(hw, k);
            InvalidateRect(hw, null(), 0);
        }
        WM_PAINT => paint(hw, k),
        WM_ERASEBKGND => return 1,
        WM_APP_ICON => {
            if !ICON_WAIT.replace(true) {
                SetTimer(hw, ICON_TIMER, 60, None);
            }
        }
        WM_TIMER if wp == ICON_TIMER => {
            KillTimer(hw, ICON_TIMER);
            ICON_WAIT.set(false);
            if drain_ready_icons() {
                InvalidateRect(hw, null(), 0);
            }
        }
        WM_APP_APPS => {
            InvalidateRect(hw, null(), 0);
        }
        WM_ACTIVATE if wp & 0xffff == 0 && !PREVIEW.load(Relaxed) => {
            // A file drag that began elsewhere (desktop icon, folder window) deactivates this panel with the button still
            // down: keep Start open so the drop can land on it, and close once the button is up (timer 6).
            if k == Kind::Start && GetAsyncKeyState(VK_LBUTTON as i32) < 0 {
                SetTimer(hw, 6, 150, None);
            } else {
                DEACT.set((Some(k), now_ms()));
                close();
            }
        }
        WM_TIMER if wp == 6 => {
            if GetAsyncKeyState(VK_LBUTTON as i32) >= 0 {
                KillTimer(hw, 6);
                if GetForegroundWindow() != hw {
                    close();
                }
            }
        }
        WM_DROPFILES => on_files(hw, wp as HDROP),
        WM_TIMER if wp == 2 => {
            InvalidateRect(hw, null(), 0);
        }
        WM_TIMER => {
            if k == Kind::Cal {
                crate::notif::refresh();
            }
            if k == Kind::Quick {
                QUICK_READ.with_borrow_mut(|slot| slot.requested = true);
            }
            if k == Kind::Wifi && PASS.with_borrow(|p| p.is_none()) {
                NET_READ.with_borrow_mut(|slot| slot.requested = true);
            }
            if matches!(k, Kind::Quick | Kind::Wifi) {
                deliver_reads(hw, k);
            }
            InvalidateRect(hw, null(), 0);
        }
        WM_MOUSEMOVE => {
            if let Some((t, down, _)) = TILE_GRAB.get() {
                TILE_GRAB.set(Some((t, down, (x, y))));
                InvalidateRect(hw, null(), 0);
            }
            if DRAG.get() != 0 {
                let want = if DRAG.get() == 1 { Act::VolSlide } else { Act::BrightSlide };
                if let Some((rc, a)) = rects(k).into_iter().find(|(_, a)| *a == want) {
                    slide(a, x, rc);
                }
            }
            let o = act_at(k, x, y).map(|a| a.1);
            if OVER.replace(o) != o || DRAG.get() != 0 {
                InvalidateRect(hw, null(), 0);
            }
        }
        WM_LBUTTONDOWN => {
            let hit = act_at(k, x, y);
            if CTX.with_borrow(|c| c.is_some()) && !matches!(hit, Some((_, Act::Ctx(_)))) {
                CTX.set(None); // a click beside the open menu only closes it
            } else if let Some((rc, a)) = hit {
                // a tile acts when the button comes up: until then it may be a drag
                if let Act::Tile(i) = a {
                    TILE_GRAB.set(Some((i, (x, y), (x, y))));
                    SetCapture(hw);
                } else {
                    run_act(a, rc, x);
                }
            }
            if FLY.get().is_some() {
                InvalidateRect(hw, null(), 0);
            }
        }
        WM_RBUTTONUP => {
            match (k, act_at(k, x, y)) {
                (Kind::Start, Some((_, Act::App(i)))) => app_menu(hw, i, x, y),
                (Kind::Start, Some((_, Act::Fav(ai)))) => app_menu_of(hw, ai, x, y), // a tile has the menu of its app
                (Kind::Start, Some((_, Act::Power(1)))) => {
                    let mut at = POINT { x, y };
                    ClientToScreen(hw, &mut at);
                    crate::sleep_menu(if vert() { at.y } else { at.x });
                    return 0;
                }
                (Kind::Start, Some((_, Act::Power(2)))) => {
                    let mut at = POINT { x, y };
                    ClientToScreen(hw, &mut at);
                    crate::restart_menu(if vert() { at.y } else { at.x });
                    return 0;
                }
                (Kind::Wifi, Some((_, Act::Net(_) | Act::NetOff))) if PASS.with_borrow(|p| p.is_none()) => {
                    let i = if let Some((_, Act::Net(i))) = act_at(k, x, y) { i } else { NETS.with_borrow(|n| n.iter().position(|n| n.connected)).unwrap_or(0) };
                    if let Some(ssid) = NETS.with_borrow(|n| n.get(i).map(|n| n.ssid.clone())) {
                        // keep the menu inside the panel
                        let (pw, ph) = (sc(size(k).0), sc(size(k).1));
                        let mh = sc(12 + CTX_ROW * ctx_items(&ssid).len() as i32);
                        CTX.set(Some((ssid, x.min(pw - sc(CTX_W) - sc(8)).max(sc(8)), y.min(ph - mh - sc(8)).max(sc(8)), now_ms())));
                    }
                }
                _ => {}
            }
            InvalidateRect(hw, null(), 0);
        }
        // a middle click on a window's row closes that window, as on a bar button (#401)
        WM_MBUTTONUP if k == Kind::Menu => {
            if let Some((rc, Act::Menu(i) | Act::MenuClose(i))) = act_at(k, x, y) {
                if MITEMS.with_borrow(|m| m.get(i as usize).is_some_and(|it| it.close)) {
                    run_act(Act::MenuClose(i), rc, x);
                }
            }
        }
        WM_LBUTTONUP => {
            if let Some(g) = TILE_GRAB.take() {
                ReleaseCapture();
                match tile_under(x, y) {
                    // not moved: a click (a drag that came back to its own place does nothing)
                    Some(i) if i == g.0 && !dragging((g.0, g.1, (x, y))) => {
                        if let Some(rc) = tile_rect(i) {
                            run_act(Act::Tile(i), rc, x);
                        }
                    }
                    Some(i) if i != g.0 => set_order(moved(order(), g.0, i)),
                    _ => {}
                }
                if FLY.get().is_some() {
                    InvalidateRect(hw, null(), 0);
                }
            }
            let d = DRAG.replace(0);
            if d != 0 {
                ReleaseCapture();
                if d == 2 {
                    set_brightness(BRIGHT.get());
                }
            }
        }
        WM_MOUSEWHEEL => {
            if k == Kind::Start {
                let up = (wp >> 16) as i16 > 0;
                let st = if grid() { GRID_COLS } else { 2 };
                SCROLL.set(if up { SCROLL.get().saturating_sub(st) } else { (SCROLL.get() + st).min(scroll_max()) });
                InvalidateRect(hw, null(), 0);
            }
        }
        WM_KEYDOWN if k == Kind::Start && (wp == VK_DOWN as usize || wp == VK_UP as usize || grid() && (wp == VK_LEFT as usize || wp == VK_RIGHT as usize)) => {
            // arrows move the row (the tile) Enter opens; the list scrolls to keep it in view
            let n = filtered().len();
            if n > 0 {
                let st = if wp == VK_DOWN as usize || wp == VK_UP as usize { start_step() } else { 1 };
                let s = if wp == VK_DOWN as usize || wp == VK_RIGHT as usize { (SEL.get() + st).min(n - 1) } else { SEL.get().saturating_sub(st) };
                SEL.set(s);
                let row = s - s % start_step(); // the grid scrolls by whole rows
                SCROLL.set(SCROLL.get().min(row).max((row + start_step()).saturating_sub(start_rows())));
                InvalidateRect(hw, null(), 0);
            }
        }
        WM_CHAR => {
            let c = wp as u32;
            if k == Kind::Cal && c != 27 {
                // typing in the calendar goes to the reminder field
                REM_PAST.set(false);
                match c {
                    13 => rem_commit(),
                    8 => _ = REM_TEXT.with_borrow_mut(|t| t.pop()),
                    _ => if let Some(ch) = char::from_u32(c).filter(|_| c >= 32) { REM_TEXT.with_borrow_mut(|t| if t.chars().count() < 80 { t.push(ch) }) },
                }
            } else if k == Kind::Cal && REM_TEXT.with_borrow(|t| !t.is_empty()) {
                REM_TEXT.set(String::new()); // Esc clears the field first, the next one closes
            } else if c == 27 {
                if CTX.with_borrow(|c| c.is_some()) {
                    CTX.set(None);
                } else if PASS.with_borrow(|p| p.is_some()) {
                    PASS.set(None);
                } else if k == Kind::Start && QUERY.with_borrow(|q| !q.is_empty()) {
                    QUERY.set(String::new()); // Esc clears the search first, the next one closes
                    QUERY_GEN.set(QUERY_GEN.get().wrapping_add(1));
                    SCROLL.set(0);
                    SEL.set(0);
                } else {
                    close();
                    return 0;
                }
            } else if k == Kind::Wifi && PASS.with_borrow(|p| p.is_some()) {
                if c == 13 {
                    if let Some((i, p)) = PASS.take() {
                        NETS.with_borrow(|n| wifi_join(&n[i], &p));
                    }
                } else if let Some(p) = PASS.with_borrow_mut(|p| p.as_mut().map(|p| &mut p.1 as *mut String)) {
                    let p = &mut *p;
                    if c == 8 {
                        p.pop();
                    } else if let Some(ch) = char::from_u32(c).filter(|_| c >= 32) {
                        p.push(ch);
                    }
                }
            } else if k == Kind::Menu {
                let ch: String = char::from_u32(c).into_iter().flat_map(char::to_lowercase).collect();
                let hit = MKEYS.with_borrow_mut(|(typed, keys)| {
                    typed.push_str(&if ch.is_ascii() { ch } else { flip_layout(&ch) });
                    let hit = keys.iter().position(|k| *k == typed.as_str());
                    if !keys.iter().any(|k| k.starts_with(typed.as_str())) {
                        typed.clear();
                    }
                    hit
                });
                if let Some(i) = hit {
                    close();
                    MHEAD_ACT.take();
                    if let Some(pick) = MPICK.take() {
                        pick(i);
                    }
                    return 0;
                }
            } else if k == Kind::Start {
                if c == 13 {
                    run_act(enter_target(), zeroed(), 0);
                    return 0;
                } else {
                    let mut changed = false;
                    QUERY.with_borrow_mut(|q| {
                        let all = SELALL.replace(false);
                        if c == 1 {
                            SELALL.set(!q.is_empty()); // Ctrl+A
                        } else if c == 127 {
                            // Ctrl+Backspace: the last word
                            if all { q.clear() } else { let t = q.trim_end().len(); q.truncate(q[..t].rfind(' ').map_or(0, |i| i + 1)); }
                            changed = true;
                        } else if c == 8 {
                            if all { q.clear() } else { q.pop(); }
                            changed = true;
                        } else if let Some(ch) = char::from_u32(c).filter(|_| c >= 32) {
                            if all { q.clear() }
                            q.push(ch);
                            changed = true;
                        }
                    });
                    if changed {
                        QUERY_GEN.set(QUERY_GEN.get().wrapping_add(1));
                        SCROLL.set(0);
                        SEL.set(0);
                        find_loose_exes(hw);
                    }
                }
            }
            InvalidateRect(hw, null(), 0);
            repaint_bar();
        }
        _ => return DefWindowProcW(hw, msg, wp, lp),
    }
    0
}

#[cfg(test)]
mod tile_glide_tests {
    #[test]
    fn glides_reach_their_place() {
        let mut x = 0.0;
        for _ in 0..10 {
            x = super::glide(x, 100.0, 16.0);
        }
        assert!(x > 85.0 && x < 100.0, "{x}");
        assert_eq!(super::glide(0.0, 100.0, 500.0), 100.0); // the panel just opened: no glide
    }
}

#[cfg(test)]
mod group_tests {
    #[test]
    fn folders_keep_their_apps_until_opened() {
        let p = |s: &str| format!(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\{s}");
        assert_eq!(super::group_of(&p(r"Git\Git Bash.lnk")), Some("Git"));
        assert_eq!(super::group_of(&p("Paint.lnk")), None);
        let paths = ["group:Git".to_string(), p(r"Git\Git Bash.lnk"), p(r"Git\Git GUI.lnk"), p("Paint.lnk"), p(r"Solo\Solo.lnk")];
        let keys: Vec<(Option<&str>, Option<&str>)> = paths.iter().map(|p| (super::group_of(p), p.strip_prefix(super::GROUP))).collect();
        assert_eq!(super::grouped(&keys, vec![], ""), [0, 3, 4]); // a folder with one app has no row: the app is listed
        assert_eq!(super::grouped(&keys, vec![], "Git"), [0, 1, 2, 3, 4]);
        assert_eq!(super::grouped(&keys, vec![3], ""), [3, 0, 4]);
        // an entry listed under another folder than its own (a Windows tool): it opens with that folder's row
        let keys = [(None, Some("Windows Tools")), (Some("Windows Tools"), None), (Some("Windows Tools"), None), (None, None)];
        assert_eq!(super::grouped(&keys, vec![], ""), [0, 3]);
        assert_eq!(super::grouped(&keys, vec![], "Windows Tools"), [0, 1, 2, 3]);
    }

    #[test]
    fn the_list_leaves_out_what_windows_start_leaves_out() {
        use super::Shown::*;
        let w = r"c:\windows";
        let lnk = |f, n, t| super::shown_like_windows(f, n, t, w, true); // a shortcut of the Start menu folders
        let item = |f, n, t| super::shown_like_windows(f, n, t, w, false); // an Apps folder item or one of our own entries
        // apps stay, wherever they sit
        assert_eq!(lnk(None, "Bitwarden", r"c:\users\a\appdata\local\programs\bitwarden\bitwarden.exe"), App);
        assert_eq!(lnk(Some("VideoLAN"), "VLC media player", r"c:\program files\videolan\vlc\vlc.exe"), App);
        assert_eq!(item(None, "Calculator", "microsoft.windowscalculator_8wekyb3d8bbwe!app"), App);
        assert_eq!(lnk(None, "Office", ""), App); // an advertised shortcut names no file
        // ... also when they start a program of the Windows folder
        assert_eq!(lnk(Some("Accessibility"), "Magnifier", r"c:\windows\system32\magnify.exe"), App);
        assert_eq!(lnk(Some("Visual Studio 2026"), "Developer Command Prompt for VS", r"c:\windows\system32\cmd.exe"), App);
        assert_eq!(lnk(None, "WSL", r"c:\windows\system32\wsl.exe"), App);
        // manuals, web links, installers and uninstallers go
        assert_eq!(lnk(Some("PuTTY (64-bit)"), "PuTTY Manual", r"c:\program files\putty\putty.chm"), No);
        assert_eq!(lnk(Some("Python 3.12"), "Python 3.12 Manuals (64-bit)", r"c:\python312\doc\html\index.html"), No);
        assert_eq!(item(Some("VideoLAN"), "Release Notes", r"{6d809377-6af0-444b-8957-a3773f02200e}\videolan\vlc\news.txt"), No);
        assert_eq!(item(None, "Node.js website", "https://nodejs.org/"), No);
        assert_eq!(item(None, "Nsight Redistributable", r"c:\programdata\nvidia\nsight.msi"), No);
        assert_eq!(lnk(Some("ONLYOFFICE"), "Uninstall", r"c:\program files\onlyoffice\unins000.exe"), No);
        assert_eq!(lnk(Some("Startup"), "Steam", r"c:\program files\steam\steam.exe"), No);
        assert_eq!(lnk(None, "Administrative Tools", ""), No);
        assert_eq!(item(None, "Windows Tools", "microsoft.windows.administrativetools"), No); // the folder row stands for it
        // Windows' own tools: in Windows Tools
        assert_eq!(lnk(Some("Administrative Tools"), "Services", r"c:\windows\system32\services.msc"), Tool);
        assert_eq!(lnk(Some("System Tools"), "Command Prompt", r"c:\windows\system32\cmd.exe"), Tool);
        assert_eq!(lnk(Some("Windows PowerShell"), "Windows PowerShell", r"c:\windows\system32\windowspowershell\v1.0\powershell.exe"), Tool);
        assert_eq!(item(None, "Component Services", r"{1ac14e77-02e7-4e5d-b744-2eb1ae5198b7}\comexp.msc"), Tool);
        assert_eq!(item(None, "Programs and Features", r"c:\windows\system32\appwiz.cpl"), Tool);
        assert_eq!(item(None, "Windows App", r"c:\windowsapps\app.exe"), App); // "c:\windows" is not a prefix of "c:\windowsapps"
    }

    #[test]
    fn apps_folder_ids_name_their_file() {
        assert_eq!(super::apps_folder_target(r"C:\Tools\x.EXE").as_deref(), Some(r"c:\tools\x.exe"));
        assert_eq!(super::apps_folder_target("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"), None);
        assert_eq!(super::apps_folder_target("electron.app.Bitwarden"), None);
        let win = std::env::var("SystemRoot").unwrap().to_lowercase();
        assert_eq!(super::apps_folder_target(r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\cmd.exe"), Some(format!(r"{win}\system32\cmd.exe")));
    }
}

#[cfg(test)]
mod state_read_tests {
    use super::*;

    #[test]
    fn only_replies_for_this_opening_and_revision_are_accepted() {
        let ready = |generation, revision| {
            let (tx, rx) = mpsc::channel();
            tx.send(42).unwrap();
            ReadSlot { job: Some(ReadJob { generation, revision, rx }), revision: 3, ..ReadSlot::new() }
        };
        assert_eq!(ready(6, 3).take(7), None);
        assert_eq!(ready(7, 2).take(7), None);
        assert_eq!(ready(7, 3).take(7), Some(42));
    }

    #[test]
    fn a_refresh_can_wait_behind_an_in_flight_read() {
        let (tx, rx) = mpsc::channel();
        let mut slot = ReadSlot { job: Some(ReadJob { generation: 1, revision: 0, rx }), ..ReadSlot::new() };
        slot.requested = true;
        assert_eq!(slot.take(2), None); // the previous opening is still reading
        assert!(!slot.start(2, || 9));
        assert!(slot.requested);
        tx.send(1).unwrap();
        assert_eq!(slot.take(2), None); // old reply is discarded and frees the worker slot
        assert!(slot.start(2, || 9));
        assert!(!slot.requested);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn search_exe_suffix_handles_unicode_paths() {
        for path in ["", "exe", "微", "微信", "游戏库", "文件.gz", "工具.exe备份", "🙂中文"] {
            assert!(!super::has_exe_suffix(path));
        }
        assert!(super::has_exe_suffix(r"C:\程序\微信.ExE"));
        assert!(super::has_exe_suffix("tool.exe"));
    }

    use super::{flip_layout, score, init, is_open, toggle, close_now, Kind, FLY, FH, GetModuleHandleW, GetUpdateRect, SetProcessDPIAware, null, null_mut, DestroyWindow, IsWindow};

    #[test]
    fn outputs_mark_the_default_and_distinguish_identical_names() {
        use winrust_common::audio::Dev;
        let devices = ["LG", "USB", "LG"].map(|name| name.to_string());
        let devices: Vec<_> = devices.into_iter().enumerate().map(|(i, name)| Dev { name, id: i.to_string(), default: i == 2 }).collect();
        let items = super::output_items(&devices);
        assert_eq!(items.iter().map(|it| (it.label.as_str(), it.on)).collect::<Vec<_>>(), [("1. LG", false), ("USB", false), ("2. LG", true)]);
    }

    #[test]
    fn recent_apps_are_the_new_ones_then_the_last_used() {
        use super::pick_recent;
        let (day, now) = (24 * 3600, 1_000 * 24 * 3600);
        // (index, installed, last used, launches)
        let apps = [
            (0, now - day, 0, 0),        // installed yesterday, never opened: new
            (1, now - 3 * day, 0, 0),    // three days ago: new, after the newer one
            (2, now - 30 * day, 0, 0),   // a month ago and never opened: neither new nor used
            (3, now - day, now - 60, 1), // installed yesterday and opened since: used, not new
            (4, 0, now - 3600, 9),       // used an hour ago
            (5, 0, 0, 4),                // counted before use was timed: after the timed ones, by its count
            (6, 0, 0, 7),
        ];
        assert_eq!(pick_recent(&apps, now, 6), (vec![0, 1, 3, 4, 6, 5], 2));
        // the new ones take half the rows at most while used ones wait for the rest
        assert_eq!(pick_recent(&apps, now, 2), (vec![0, 3], 1));
        // nothing used yet (a new PC): the new ones fill the rows
        assert_eq!(pick_recent(&apps[..3], now, 4), (vec![0, 1], 2));
        assert_eq!(pick_recent(&apps, now, 0), (vec![], 0));
        // a suite's shortcuts, made by one installer a minute and a half apart: two stand for all of them
        let suite: Vec<_> = (0..9).map(|i| (i, now - day - 90 * i as u64, 0, 0)).chain([(9, now - 2 * day, 0, 0)]).collect();
        assert_eq!(pick_recent(&suite, now, 6), (vec![0, 1, 9], 3));
    }

    #[test]
    fn start_keeps_its_rows_on_a_short_screen() {
        use super::{rows_in, ROWS};
        if crate::mac() {
            // this machine's own style is the macOS one: lower rows and a lower foot, eight rows under the caption
            assert_eq!(rows_in(66 + 26 + 8 * 36 + 72, 66 + 26), 8);
            assert_eq!(rows_in(66 + 8 * 36 + 26 + 72, 66), 8, "a search: the rows the caption's room does not make nine");
            return;
        }
        assert_eq!(rows_in(640, 128), ROWS); // the usual panel: ten rows under the store banner
        assert_eq!(rows_in(640, 66), ROWS, "no banner: still ten, the panel keeps its size");
        assert_eq!(rows_in(480, 128), 6); // 1600x1200 at 200 %: a shorter panel, the search field stays on screen
        assert_eq!(rows_in(128 + 112 + 3 * 40, 128), 3);
        assert_eq!(rows_in(100, 128), 0, "nonsense in, nothing out");
    }

    /// A window's row in an app's menu has a × of its own, inside the row and on top of it; other rows have none (#401).
    #[test]
    fn a_window_row_has_its_own_close_box() {
        use super::{act_at, rects, Act, MItem, MHEAD, MITEMS};
        MHEAD.set(None);
        MITEMS.set(vec![MItem::new("Edge – a").closable(), MItem::new("Edge – b").closable(), MItem::new("New window").sep()]);
        let rs = rects(Kind::Menu);
        let at = |a: Act| rs.iter().find(|(_, b)| *b == a).map(|(r, _)| *r);
        for i in 0..2u8 {
            let (row, x) = (at(Act::Menu(i)).unwrap(), at(Act::MenuClose(i)).unwrap());
            assert!(x.left > row.left && x.right <= row.right && x.top >= row.top && x.bottom <= row.bottom, "inside its row");
            let hit = act_at(Kind::Menu, (x.left + x.right) / 2, (x.top + x.bottom) / 2).map(|a| a.1);
            assert!(hit == Some(Act::MenuClose(i)), "a click on the × closes, it does not activate");
            let hit = act_at(Kind::Menu, row.left + 4, (row.top + row.bottom) / 2).map(|a| a.1);
            assert!(hit == Some(Act::Menu(i)), "the rest of the row still activates the window");
        }
        assert!(at(Act::MenuClose(2)).is_none(), "only window rows");
        MITEMS.set(Vec::new());
    }

    #[test]
    fn menu_header_is_only_clickable_with_an_action() {
        use super::{act_at, rects, Act, MItem, MHEAD, MHEAD_ACT, MITEMS};
        use std::ptr::null_mut;
        MITEMS.set(vec![MItem::new("New window")]);
        MHEAD.set(Some((null_mut(), "", "App".into(), "Running".into())));
        MHEAD_ACT.set(None);
        assert!(rects(Kind::Menu).iter().all(|(_, a)| *a != Act::MenuHead), "plain header is not a hit target");
        MHEAD_ACT.set(Some(Box::new(|| {})));
        let rs = rects(Kind::Menu);
        let head = rs.iter().find(|(_, a)| *a == Act::MenuHead).unwrap().0;
        let row = rs.iter().find(|(_, a)| *a == Act::Menu(0)).unwrap().0;
        assert!(head.bottom < row.top, "header stays above the first item");
        assert!(act_at(Kind::Menu, (head.left + head.right) / 2, (head.top + head.bottom) / 2).map(|a| a.1) == Some(Act::MenuHead));
        MHEAD.set(None);
        assert!(rects(Kind::Menu).iter().all(|(_, a)| *a != Act::MenuHead), "no header, no target");
        MHEAD_ACT.set(None);
        MITEMS.set(Vec::new());
    }

    #[test]
    fn layout_flip_both_ways() {
        assert_eq!(flip_layout("сркщьу"), "chrome");
        assert_eq!(flip_layout("ntktuhfv"), "телеграм");
        assert_eq!(flip_layout("vs code"), "мы сщву");
    }

    #[test]
    fn wheel_only_scrolls_the_start_flyout() {
        use super::*;
        unsafe {
            let hwnd = CreateWindowExW(WS_EX_NOACTIVATE, wide("STATIC").as_ptr(), null(), WS_POPUP | WS_VISIBLE, -32000, -32000, 100, 100, null_mut(), null_mut(), GetModuleHandleW(null()), null());
            assert!(!hwnd.is_null());
            FH.set(hwnd);
            FLY.set(Some(Kind::Quick));
            SCROLL.set(2);
            ValidateRect(hwnd, null());
            proc(hwnd, WM_MOUSEWHEEL, 120 << 16, 0);
            assert_eq!(SCROLL.get(), 2);
            assert_eq!(GetUpdateRect(hwnd, null_mut(), 0), 0);

            FLY.set(Some(Kind::Start));
            proc(hwnd, WM_MOUSEWHEEL, 120 << 16, 0);
            assert_eq!(SCROLL.get(), 0);
            assert_ne!(GetUpdateRect(hwnd, null_mut(), 0), 0);
            FH.set(null_mut());
            FLY.set(None);
            DestroyWindow(hwnd);
        }
    }

    /// The Win button always opens Start: a press right after a close is not dropped, and a state left saying "open" with no
    /// window behind it (CreateWindowExW failed) does not turn the button into a close-only no-op.
    #[test]
    fn win_button_always_opens_start() {
        unsafe {
            SetProcessDPIAware();
            init(GetModuleHandleW(null()));
            toggle(Kind::Start);
            assert!(is_open(Kind::Start), "the first press opens Start");
            assert_eq!(GetUpdateRect(FH.get(), null_mut(), 0), 0, "Start paints before returning to the message loop");
            toggle(Kind::Start);
            assert!(!is_open(Kind::Start), "the second press closes it");
            toggle(Kind::Start);
            assert!(is_open(Kind::Start), "a press right after the close opens it again");
            let live = FH.get();
            assert!(!live.is_null() && IsWindow(live) != 0);
            DestroyWindow(live);
            close_now();
            // the window is gone but the state still says "open" (what a failed creation or a kill behind our back leaves)
            FLY.set(Some(Kind::Start));
            FH.set(null_mut());
            toggle(Kind::Start);
            assert!(is_open(Kind::Start) && IsWindow(FH.get()) != 0, "the press opens a real panel");
            close_now();
        }
    }

    #[test]
    fn ranking() {
        assert_eq!(score("visual studio code", "vis"), Some(0));
        assert_eq!(score("visual studio code", "cod"), Some(1));
        assert_eq!(score("visual studio code", "vsc"), Some(2));
        assert_eq!(score("calculator", "cul"), Some(3));
        assert_eq!(score("calculator", "xyz"), None);
        assert_eq!(score("calculator", ""), None);
        assert_eq!(score("v", "v"), Some(0)); // one-letter initials do not count, the prefix does
    }
}

#[cfg(test)]
mod tile_tests {
    use super::*;

    #[test]
    fn saved_order_survives_junk_and_moves() {
        assert_eq!(parse_order(""), [0, 1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(parse_order("2 2 99 x 0"), [2, 0, 1, 3, 4, 5, 6, 7, 8]);
        let o = parse_order("");
        assert_eq!(moved(o, 0, 2), [1, 2, 0, 3, 4, 5, 6, 7, 8]);
        assert_eq!(moved(o, 8, 0), [8, 0, 1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(moved(o, 4, 4), o);
    }

    #[test]
    fn visible_order_hides_missing_radios_and_preserves_saved_order() {
        let base = parse_order("");
        let none = TileCaps { wifi: false, bluetooth: false, airplane: false, hotspot: false };
        let vis = visible_order(base, none);
        assert_eq!(vis, vec![3, 4, 5, 7, 8]);
        assert_eq!(tile_rows_for(vis.len()), 2);
        // Reordering visible tiles preserves hidden IDs so plugging in a USB adapter restores them.
        let reordered = moved(base, 8, 3);
        assert_eq!(visible_order(reordered, none), vec![8, 3, 4, 5, 7]);
        assert_eq!(visible_order(reordered, TileCaps { wifi: true, bluetooth: false, airplane: true, hotspot: true }), vec![0, 2, 8, 3, 4, 5, 6, 7]);
        assert_eq!(tile_rows_for(9), 3);
    }
}

#[cfg(test)]
mod start_panel_position_tests {
    use super::start_panel_x;

    #[test]
    fn oxid_start_opens_over_its_dock_button() {
        // 2560 screen, 500-wide Start panel, dock Start button centered at x=744
        assert_eq!(start_panel_x(2560, 500, Some(744), true, 8), 494);
        // the old start-left setting must not pull the Oxid panel to the desktop edge
        assert_ne!(start_panel_x(2560, 500, Some(744), true, 8), 8);
    }

    #[test]
    fn start_panel_stays_on_screen_and_keeps_ordinary_bar_modes() {
        assert_eq!(start_panel_x(2560, 500, Some(100), true, 8), 8);
        assert_eq!(start_panel_x(2560, 500, Some(2500), true, 8), 2052);
        assert_eq!(start_panel_x(2560, 500, None, true, 8), 8);
        assert_eq!(start_panel_x(2560, 500, None, false, 8), 1030);
    }
}
