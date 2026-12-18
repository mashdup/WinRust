//! The UI style shared by the WinRust programs: %ProgramData%\WinRust\style.txt holds its name (the topbar settings window writes it).
//! Programs re-read it at most once a second and repaint at once on the broadcast `set_style` sends (`msg()`).
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering::Relaxed},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{HWND_BROADCAST, PostMessageW, RegisterWindowMessageW};

mod windows_looks;
pub use windows_looks::{WindowsLooks, following_windows, refresh_windows_look, set_windows_looks, windows_looks};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    Normal,
    Terminal, // monospace, green on black, square corners
    Dock,     // the bar is a floating pill in the middle
    Tiling,   // a thin status strip at the top, windows side by side
    Road,     // "White road": light ivory, faint triangles in the background
    Ruby,     // deep ruby, a smooth glossy gradient
    Win98,    // BETA: classic grey, navy accent, square corners, Tahoma
    Win7,     // BETA: Aero-like glass blue
    Win11Light,
    Win11Dark,
    Mac,      // Oxid: a Liquid Glass dock hugging its icons, glass menus, Inter type
}

pub const ALL: [Style; 11] = [Style::Normal, Style::Terminal, Style::Dock, Style::Tiling, Style::Road, Style::Ruby, Style::Win98, Style::Win7, Style::Win11Light, Style::Win11Dark, Style::Mac];

impl Style {
    pub fn name(self) -> &'static str {
        match self {
            Style::Normal => "normal",
            Style::Terminal => "terminal",
            Style::Dock => "dock",
            Style::Tiling => "tiling",
            Style::Road => "road",
            Style::Ruby => "ruby",
            Style::Win98 => "win98",
            Style::Win7 => "win7",
            Style::Win11Light => "win11-light",
            Style::Win11Dark => "win11-dark",
            Style::Mac => "oxid",
        }
    }
    /// Unknown or empty text (no file yet, a hand edit) is the normal style.
    pub fn parse(s: &str) -> Style {
        if s.trim().eq_ignore_ascii_case("macos") {
            return Style::Mac; // what Oxid was called before it had a name
        }
        ALL.into_iter().find(|v| v.name().eq_ignore_ascii_case(s.trim())).unwrap_or(Style::Normal)
    }
    /// Square corners everywhere.
    // only the terminal keeps the monospace, square look; tiling uses the same sans and rounded shapes as the rest
    pub fn square(self) -> bool {
        matches!(self, Style::Terminal | Style::Win98)
    }
    /// Still unfinished: the menu marks it with a red BETA.
    pub fn beta(self) -> bool {
        matches!(self, Style::Win98 | Style::Win7 | Style::Mac)
    }
    /// Frosted glass: the bar and its panels blur what is behind them (DWM acrylic), drawn on black that DWM keys out.
    pub fn glass(self) -> bool {
        self == Style::Mac
    }
    pub fn mono(self) -> bool {
        self == Style::Terminal
    }
    /// Dark text on a light background.
    pub fn light(self) -> bool {
        matches!(self, Style::Road | Style::Win98 | Style::Win11Light) || (self == Style::Mac && mac_light())
    }
}

static CUR: AtomicU8 = AtomicU8::new(u8::MAX); // index into ALL; MAX = not read yet
static READ_AT: AtomicU64 = AtomicU64::new(0); // when the file was last read, ms since the epoch

fn file() -> Option<PathBuf> {
    std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join("WinRust").join("style.txt"))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn store(s: Style) {
    CUR.store(ALL.iter().position(|&v| v == s).unwrap_or(0) as u8, Relaxed);
    READ_AT.store(now_ms(), Relaxed);
}

/// Reads the file again now (on the "style changed" broadcast).
pub fn reload() {
    reload_manual_style();
    if windows_looks::reload() {
        COLORS_AT.store(0, Relaxed);
        OPACITY_AT.store(0, Relaxed);
    }
}

fn reload_manual_style() {
    crate::reload_lang(); // the same broadcast also announces a language switch
    // WINRUST_STYLE overrides the file for this process only (to look at a style without switching every window)
    let name = std::env::var("WINRUST_STYLE").ok().or_else(|| file().and_then(|f| std::fs::read_to_string(f).ok()));
    store(Style::parse(&name.unwrap_or_default()));
}

/// The current style. The file is read again at most once a second, so a program that missed the broadcast still follows.
pub fn style() -> Style {
    if let Some(look) = windows_looks::active() { return look.style; }
    if CUR.load(Relaxed) == u8::MAX || now_ms().saturating_sub(READ_AT.load(Relaxed)) > 1000 {
        reload_manual_style();
    }
    ALL[CUR.load(Relaxed) as usize % ALL.len()]
}

/// Switches this process, writes the choice and tells the other WinRust windows to repaint in it.
pub fn set_style(s: Style) {
    windows_looks::clear();
    store(s);
    if let Some(f) = file() {
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let _ = std::fs::write(f, s.name());
    }
    broadcast();
}

/// Notify windows after the effective look changes.
pub fn broadcast() {
    unsafe { PostMessageW(HWND_BROADCAST, msg(), 0, 0) };
}
fn autohide_file() -> Option<PathBuf> {
    std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join("WinRust").join("autohide.txt"))
}

/// The bar hides when the pointer is away and comes back at the screen edge: never, only while the window in front
/// is in its way, or always (#458). autohide.txt holds 0, 2 or 1.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AutoHide {
    Off,
    Always,
    Smart,
}

/// Re-read once a second.
pub fn autohide_mode() -> AutoHide {
    if now_ms().saturating_sub(HIDE_AT.load(Relaxed)) > 1000 {
        HIDE.store(autohide_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|s| s.trim().parse().ok()).unwrap_or(0), Relaxed);
        HIDE_AT.store(now_ms(), Relaxed);
    }
    match HIDE.load(Relaxed) {
        1 => AutoHide::Always,
        2 => AutoHide::Smart,
        _ => AutoHide::Off,
    }
}

/// The bar may hide, so it reserves no strip of the screen.
pub fn autohide() -> bool {
    autohide_mode() != AutoHide::Off
}

static HIDE: AtomicU8 = AtomicU8::new(0);
static HIDE_AT: AtomicU64 = AtomicU64::new(0);

pub fn set_autohide_mode(m: AutoHide) {
    HIDE.store(m as u8, Relaxed);
    HIDE_AT.store(now_ms(), Relaxed);
    if let Some(f) = autohide_file() {
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let _ = std::fs::write(f, (m as u8).to_string());
    }
}

fn floating_file() -> Option<PathBuf> {
    std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join("WinRust").join("floating.txt"))
}

static FLOATING: AtomicU8 = AtomicU8::new(0);
static FLOATING_AT: AtomicU64 = AtomicU64::new(0);

/// Whether non-Dock bars use the floating appearance. Re-read once a second.
pub fn floating() -> bool {
    if now_ms().saturating_sub(FLOATING_AT.load(Relaxed)) > 1000 {
        FLOATING.store(floating_file().and_then(|f| std::fs::read_to_string(f).ok()).is_some_and(|s| s.trim() == "1") as u8, Relaxed);
        FLOATING_AT.store(now_ms(), Relaxed);
    }
    FLOATING.load(Relaxed) == 1
}

pub fn set_floating(on: bool) {
    FLOATING.store(on as u8, Relaxed);
    FLOATING_AT.store(now_ms(), Relaxed);
    if let Some(f) = floating_file() {
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let _ = std::fs::write(f, if on { "1" } else { "0" });
    }
}

fn left_file() -> Option<PathBuf> {
    std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join("WinRust").join("align-left.txt"))
}

static LEFT: AtomicU8 = AtomicU8::new(0);
static LEFT_AT: AtomicU64 = AtomicU64::new(0);

/// Start and the pinned apps sit at the bar's left end, like Windows 10. The file says 1 or 0; without it the bar looks like the
/// Windows it runs on: left on 10, centered on 11. Re-read once a second.
pub fn align_left() -> bool {
    if now_ms().saturating_sub(LEFT_AT.load(Relaxed)) > 1000 {
        LEFT.store(left_file().and_then(|f| std::fs::read_to_string(f).ok()).map_or(!crate::win11(), |s| s.trim() == "1") as u8, Relaxed);
        LEFT_AT.store(now_ms(), Relaxed);
    }
    LEFT.load(Relaxed) == 1
}

pub fn set_align_left(on: bool) {
    LEFT.store(on as u8, Relaxed);
    LEFT_AT.store(now_ms(), Relaxed);
    if let Some(f) = left_file() {
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let _ = std::fs::write(f, if on { "1" } else { "0" });
    }
}

/// A 0/1 switch in %ProgramData%\WinRust\<file>, read again at most once a second. No file = the caller's default.
struct Flag {
    file: &'static str,
    val: AtomicU8, // 0 off, 1 on, MAX not read yet
    at: AtomicU64,
}

impl Flag {
    const fn new(file: &'static str) -> Flag {
        Flag { file, val: AtomicU8::new(u8::MAX), at: AtomicU64::new(0) }
    }
    fn path(&self) -> Option<PathBuf> {
        std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join("WinRust").join(self.file))
    }
    fn get(&self, default: impl FnOnce() -> bool) -> bool {
        if self.val.load(Relaxed) == u8::MAX || now_ms().saturating_sub(self.at.load(Relaxed)) > 1000 {
            let on = self.path().and_then(|f| std::fs::read_to_string(f).ok()).map_or_else(default, |s| s.trim() == "1");
            self.val.store(on as u8, Relaxed);
            self.at.store(now_ms(), Relaxed);
        }
        self.val.load(Relaxed) == 1
    }
    fn set(&self, on: bool) {
        self.val.store(on as u8, Relaxed);
        self.at.store(now_ms(), Relaxed);
        if let Some(f) = self.path() {
            let _ = std::fs::create_dir_all(f.parent().unwrap());
            let _ = std::fs::write(f, if on { "1" } else { "0" });
        }
    }
    /// Back to the default: the file goes, the next `get` asks the default again.
    fn clear(&self) {
        self.val.store(u8::MAX, Relaxed);
        if let Some(f) = self.path() {
            let _ = std::fs::remove_file(f);
        }
    }
}

static TRAY_ALL: Flag = Flag::new("tray-all.txt");

/// Every tray icon sits on the bar, none behind the arrow. Without a choice of ours: Windows 10's "Always show all icons"
/// (Windows 11 dropped that switch; its per-icon choices seed the bar instead, see topbar's tray.rs).
pub fn tray_all() -> bool {
    TRAY_ALL.get(|| !crate::win11() && crate::reg::get_dword(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer", "EnableAutoTray") == Some(0))
}

pub fn set_tray_all(on: bool) {
    TRAY_ALL.set(on);
}

fn start_left_file() -> Option<PathBuf> {
    std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join("WinRust").join("start-left.txt"))
}

static START_LEFT: AtomicU8 = AtomicU8::new(0);
static START_LEFT_AT: AtomicU64 = AtomicU64::new(0);

/// Start (Windows) button sits at the bar's far left end next to the gear, even when app buttons stay centered. Re-read once a second.
pub fn start_left() -> bool {
    if now_ms().saturating_sub(START_LEFT_AT.load(Relaxed)) > 1000 {
        START_LEFT.store(start_left_file().and_then(|f| std::fs::read_to_string(f).ok()).is_some_and(|s| s.trim() == "1") as u8, Relaxed);
        START_LEFT_AT.store(now_ms(), Relaxed);
    }
    START_LEFT.load(Relaxed) == 1
}

pub fn set_start_left(on: bool) {
    START_LEFT.store(on as u8, Relaxed);
    START_LEFT_AT.store(now_ms(), Relaxed);
    if let Some(f) = start_left_file() {
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let _ = std::fs::write(f, if on { "1" } else { "0" });
    }
}

/// Which screen edge the topbar sits on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Bottom,
    Top,
    Left,
    Right,
}

impl Side {
    pub fn parse(s: &str) -> Side {
        match s.trim().to_ascii_lowercase().as_str() {
            "top" => Side::Top,
            "left" => Side::Left,
            "right" => Side::Right,
            _ => Side::Bottom,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Side::Bottom => "bottom",
            Side::Top => "top",
            Side::Left => "left",
            Side::Right => "right",
        }
    }
}

fn side_file() -> Option<PathBuf> {
    std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join("WinRust").join("side.txt"))
}

static SIDE: AtomicU8 = AtomicU8::new(0);
static SIDE_AT: AtomicU64 = AtomicU64::new(0);

fn side_code(s: Side) -> u8 {
    match s {
        Side::Bottom => 0,
        Side::Left => 1,
        Side::Right => 2,
        Side::Top => 3,
    }
}

/// The bar's edge (bottom unless %ProgramData%\WinRust\side.txt names another edge). Re-read once a second.
pub fn side() -> Side {
    if now_ms().saturating_sub(SIDE_AT.load(Relaxed)) > 1000 {
        let s = side_file().and_then(|f| std::fs::read_to_string(f).ok()).map_or(Side::Bottom, |s| Side::parse(&s));
        SIDE.store(side_code(s), Relaxed);
        SIDE_AT.store(now_ms(), Relaxed);
    }
    match SIDE.load(Relaxed) {
        1 => Side::Left,
        2 => Side::Right,
        3 => Side::Top,
        _ => Side::Bottom,
    }
}

pub fn set_side(s: Side) {
    SIDE.store(side_code(s), Relaxed);
    SIDE_AT.store(now_ms(), Relaxed);
    if let Some(f) = side_file() {
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let _ = std::fs::write(f, s.name());
    }
}

/// The broadcast message a window gets when the style changed: call `reload()` and repaint.
pub fn msg() -> u32 {
    static M: AtomicU32 = AtomicU32::new(0);
    match M.load(Relaxed) {
        0 => {
            let n: Vec<u16> = "WinRustStyleChanged\0".encode_utf16().collect();
            let m = unsafe { RegisterWindowMessageW(n.as_ptr()) };
            M.store(m, Relaxed);
            m
        }
        m => m,
    }
}

/// Colours of one style, as COLORREF (0x00BBGGRR) like GDI wants them.
#[derive(Clone, Copy)]
pub struct Pal {
    pub bg: u32,
    pub line: u32,
    pub hover: u32,
    pub active: u32,
    pub accent: u32,
    pub text: u32,
    pub dim: u32,
}

pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

/// In the order of `ALL`. Neutral, low-contrast surfaces and one restrained accent (the look of macOS / modern fintech apps).
pub const PALS: [Pal; 11] = [
    // normal: graphite with the Apple system blue
    Pal { bg: rgb(22, 22, 24), line: rgb(46, 46, 50), hover: rgb(36, 36, 40), active: rgb(44, 44, 49), accent: rgb(10, 132, 255), text: rgb(245, 245, 247), dim: rgb(142, 142, 147) },
    // terminal: green on black
    Pal { bg: rgb(8, 11, 9), line: rgb(30, 48, 35), hover: rgb(16, 28, 20), active: rgb(22, 38, 27), accent: rgb(74, 222, 128), text: rgb(204, 232, 212), dim: rgb(98, 132, 108) },
    // dock: midnight ink with indigo
    Pal { bg: rgb(17, 18, 25), line: rgb(40, 42, 56), hover: rgb(29, 31, 42), active: rgb(37, 40, 54), accent: rgb(124, 134, 255), text: rgb(240, 241, 246), dim: rgb(138, 142, 160) },
    // tiling: dark with amber
    Pal { bg: rgb(16, 17, 20), line: rgb(38, 40, 46), hover: rgb(27, 29, 34), active: rgb(35, 37, 43), accent: rgb(245, 182, 82), text: rgb(224, 226, 231), dim: rgb(120, 125, 138) },
    // white road: warm ivory with gold
    Pal { bg: rgb(247, 245, 240), line: rgb(226, 220, 207), hover: rgb(238, 233, 222), active: rgb(232, 225, 210), accent: rgb(176, 134, 52), text: rgb(28, 26, 22), dim: rgb(124, 117, 104) },
    // ruby: deep garnet surfaces, a bright ruby accent, warm rose-white text
    Pal { bg: rgb(26, 7, 13), line: rgb(72, 22, 36), hover: rgb(46, 13, 24), active: rgb(60, 17, 31), accent: rgb(232, 52, 84), text: rgb(252, 238, 241), dim: rgb(178, 126, 139) },
    // win98: button-face grey, navy title colour
    Pal { bg: rgb(192, 192, 192), line: rgb(128, 128, 128), hover: rgb(212, 208, 200), active: rgb(160, 160, 160), accent: rgb(0, 0, 128), text: rgb(0, 0, 0), dim: rgb(64, 64, 64) },
    // win7: Aero glass blue
    Pal { bg: rgb(31, 58, 96), line: rgb(72, 108, 154), hover: rgb(58, 92, 138), active: rgb(74, 112, 160), accent: rgb(120, 190, 255), text: rgb(255, 255, 255), dim: rgb(176, 198, 226) },
    // Windows 11 light: neutral surfaces, subtle borders, and the system blue accent
    Pal { bg: rgb(243, 243, 243), line: rgb(229, 229, 229), hover: rgb(234, 234, 234), active: rgb(214, 214, 214), accent: rgb(0, 103, 192), text: rgb(26, 26, 26), dim: rgb(97, 97, 97) },
    // Windows 11 dark: charcoal surfaces and the brighter dark-mode system accent
    Pal { bg: rgb(32, 32, 32), line: rgb(59, 59, 59), hover: rgb(42, 42, 42), active: rgb(51, 51, 51), accent: rgb(96, 205, 255), text: rgb(255, 255, 255), dim: rgb(157, 157, 157) },
    // macos: dark vibrancy. Window graphite, separator grey, the system blue, label white and secondary label grey
    Pal { bg: rgb(30, 30, 32), line: rgb(62, 62, 66), hover: rgb(50, 50, 54), active: rgb(64, 64, 68), accent: rgb(10, 132, 255), text: rgb(242, 242, 247), dim: rgb(152, 152, 158) },
];

/// Status colours shared by every style (Apple's dark-mode system green, yellow, red).
pub const GOOD: u32 = rgb(48, 209, 88);
pub const WARN: u32 = rgb(255, 214, 10);
pub const BAD: u32 = rgb(255, 69, 58);

pub fn pal() -> &'static Pal {
    let base = if style() == Style::Mac && mac_light() { &MAC_LIGHT } else { &PALS[ALL.iter().position(|&s| s == style()).unwrap_or(0)] };
    let Some(o) = custom_colors() else { return base };
    // one leaked copy per (style, overrides): a handful at most, and pal() has to hand out a reference
    static CACHE: std::sync::Mutex<Vec<(usize, [u32; 7], &'static Pal)>> = std::sync::Mutex::new(Vec::new());
    let key = base as *const Pal as usize;
    let mut v = CACHE.lock().unwrap();
    if let Some(e) = v.iter().find(|e| e.0 == key && e.1 == o) {
        return e.2;
    }
    let p: &'static Pal = Box::leak(Box::new(custom_pal(base, o)));
    v.push((key, o, p));
    p
}

/// The style's palette with the user's colours on top. Lines, hover and pressed colours that were not set follow the
/// background and text colours, so changing just the background still gives a consistent bar.
fn custom_pal(base: &Pal, o: [u32; 7]) -> Pal {
    let get = |i: usize, d: u32| if o[i] == u32::MAX { d } else { o[i] };
    let bg = get(0, base.bg);
    let text = get(5, base.text);
    let derive = o[0] != u32::MAX || o[5] != u32::MAX;
    Pal {
        bg,
        line: get(1, if derive { mix(bg, text, 0.12) } else { base.line }),
        hover: get(2, if derive { mix(bg, text, 0.07) } else { base.hover }),
        active: get(3, if derive { mix(bg, text, 0.12) } else { base.active }),
        accent: get(4, base.accent),
        text,
        dim: get(6, if derive { mix(bg, text, 0.55) } else { base.dim }),
    }
}

/// Names of the colours the user can set, in the order of `Pal`'s fields (bg, line, hover, active, accent, text, dim).
/// The macOS style's own settings, from %ProgramData%\WinRust\glass.txt (`name=value` lines, written by the Glass
/// settings app). Re-read once a second, like colors.txt.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct GlassCfg {
    /// Liquid Glass drawn by rust-glass (off: a plain dark surface).
    pub liquid: bool,
    /// 0 = clear glass .. 100 = fully tinted.
    pub tint: u8,
    /// 0 = frosted .. 100 = clear (less blur, more bend).
    pub clarity: u8,
    /// 0 = light glass with dark text, 1 = dark glass with light text, 2 = as Windows' app theme.
    pub appearance: u8,
    /// Search on the dock: 0 = none, 1 = a pill, 2 = just an icon.
    pub search: u8,
    /// A button for the window switcher and the virtual desktops (Task View).
    pub taskview: bool,
    /// A bell with the number of notifications that wait; it opens them.
    pub bell: bool,
    /// Maximized apps fill the whole screen and the dock floats over them (off: they stop above the dock). The apps
    /// in dock-apps.txt do the opposite.
    pub fill: bool,
    /// The dock stays on top of an app that fills the screen (off: it slides away there and comes back when the
    /// pointer reaches the bottom edge).
    pub float: bool,
    /// A dock that slides away leaves a notch at the screen's bottom edge: the running apps' icons and the time
    /// (off: nothing is left of it).
    pub shelf: bool,
    /// The dock's app icons, logical px (0: as the icon size setting has them, 30 to 38).
    pub icon: u8,
    /// The dock's height, logical px (0: the icon and 9 more, as before the two were set apart).
    pub dock: u8,
    /// Start shows the pinned apps as a grid of favourites over the list.
    pub favorites: bool,
    /// Rows of six in that grid, 1 to 4: the pinned apps first, the most opened ones fill up the rest.
    pub rows: u8,
    /// Dots under running apps.
    pub dots: bool,
    /// The clock shows seconds.
    pub seconds: bool,
    /// 0 = Inter, 1 = Segoe UI Variable, 2 = the system's.
    pub font: u8,
    /// Dock corner roundness, 0 = square .. 100 = capsule.
    pub round: u8,
    /// Start's list begins with this many recent apps: the newly installed, then the last used (0: A to Z only).
    pub recent: u8,
    /// The places and tools listed at the right of Start: one bit per entry of `START_LINKS` (0: no such list).
    pub links: u32,
    /// The mod store's row at the top of Start.
    pub store: bool,
    /// How often the glass looks at what is behind it while a window lies under the dock, seconds (1 to 10);
    /// 0: only when a window comes, goes or moves there. Each new look is blended in (see topbar's fade.rs).
    pub look: u8,
    /// The apps opened most fill the places the pinned ones leave in Start's grid (off: only what is pinned).
    pub mostused: bool,
}

/// What Start can list at its right, in the order shown: (symbol of the icon font, English, Russian, target).
/// "folder:" targets are the user's own folders, "!" ones are the bar's own actions, the rest is opened as it is.
/// A link's bit in `GlassCfg::links` is its place here: add new ones at the end.
pub const START_LINKS: [(&str, &str, &str, &str); 22] = [
    ("\u{EC50}", "File Explorer", "Проводник", "shell:MyComputerFolder"),
    ("\u{E896}", "Downloads", "Загрузки", "folder:Downloads"),
    ("\u{E8A5}", "Documents", "Документы", "folder:Documents"),
    ("\u{EB9F}", "Pictures", "Изображения", "folder:Pictures"),
    ("\u{EC4F}", "Music", "Музыка", "folder:Music"),
    ("\u{E714}", "Videos", "Видео", "folder:Videos"),
    ("\u{E713}", "Settings", "Параметры", "ms-settings:"),
    ("\u{E719}", "Microsoft Store", "Microsoft Store", "ms-windows-store:"),
    ("\u{E71D}", "Installed apps", "Установленные приложения", "ms-settings:appsfeatures"),
    ("\u{E756}", "Terminal", "Терминал", "!term"),
    ("\u{E9D9}", "Task Manager", "Диспетчер задач", "taskmgr.exe"),
    ("\u{E9E9}", "Control Panel", "Панель управления", "control.exe"),
    ("\u{E772}", "Device Manager", "Диспетчер устройств", "devmgmt.msc"),
    ("\u{E774}", "Network", "Сеть", "ms-settings:network"),
    ("\u{E945}", "Power options", "Электропитание", "powercfg.cpl"),
    ("\u{EDA2}", "Disk Management", "Управление дисками", "diskmgmt.msc"),
    ("\u{E977}", "Computer Management", "Управление компьютером", "compmgmt.msc"),
    ("\u{E9F9}", "Event Viewer", "Просмотр событий", "eventvwr.msc"),
    ("\u{E7F8}", "About this PC", "О системе", "ms-settings:about"),
    ("\u{E706}", "Mobility Center", "Центр мобильности", "mblctr.exe"),
    ("\u{E768}", "Run", "Выполнить", "!run"),
    ("\u{E74D}", "Recycle Bin", "Корзина", "shell:RecycleBinFolder"),
];
/// The links a new install starts with: File Explorer, Downloads, Documents, Settings, Microsoft Store, Installed
/// apps, Terminal and Task Manager.
pub const START_LINKS_DEFAULT: u32 = 0b111_1100_0111;

/// The links that are switched on, as places in `START_LINKS`.
pub fn start_links(mask: u32) -> Vec<usize> {
    (0..START_LINKS.len()).filter(|i| mask & (1 << i) != 0).collect()
}

pub const GLASS_DEFAULT: GlassCfg = GlassCfg { liquid: true, tint: 35, clarity: 35, appearance: 2, search: 1, taskview: true, bell: true, fill: false, float: false, shelf: true, icon: 0, dock: 0, favorites: true, rows: 2, dots: true, seconds: false, font: 0, round: 60, recent: 6, links: START_LINKS_DEFAULT, store: false, look: 2, mostused: true };

/// The sizes the settings offer for the dock's app icons and for its height, logical px: XS to XL.
pub const DOCK_ICONS: [u8; 5] = [24, 28, 32, 35, 38];
pub const DOCK_HEIGHTS: [u8; 5] = [34, 38, 42, 44, 47];

/// The dock's app icon and its height, logical px, from the two settings. 0 is "as it was": the icon as the icon size
/// setting gives it (`old_icon`), the height 9 more than the icon. The icon leaves 7 px of the height free: air above
/// and below, and the line under a running app.
pub fn dock_sizes(icon: u8, dock: u8, old_icon: f32) -> (f32, f32) {
    let i = if icon > 0 { icon as f32 } else { old_icon };
    let d = if dock > 0 { dock as f32 } else { i + 9.0 };
    (i.min(d - 7.0), d)
}

/// How big the dock's side pieces are for a dock `dock` logical px high: the text (the clock, the language, the
/// percentage) against its 13 px, and the symbols (network, volume, battery, tray icons) against their 16 px. Both
/// follow the dock's height, not the app icons' size: the text is a third of it, a symbol's box 0.37 of it.
pub fn dock_side(dock: f32) -> (f32, f32) {
    (dock / 3.0 / 13.0, dock * 0.37 / 16.0)
}

/// Which of `sizes` is nearest to `v`.
pub fn nearest_size(sizes: &[u8], v: f32) -> usize {
    (0..sizes.len()).min_by(|&a, &b| (sizes[a] as f32 - v).abs().total_cmp(&(sizes[b] as f32 - v).abs())).unwrap_or(0)
}

pub fn glass_file() -> Option<PathBuf> {
    std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join("WinRust").join("glass.txt"))
}

/// %ProgramData%\WinRust\oxid-welcome.txt: the welcome page of Oxid's settings has been shown.
pub fn welcome_file() -> Option<PathBuf> {
    std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join("WinRust").join("oxid-welcome.txt"))
}

/// A first install: the welcome page was never shown and nothing has been chosen yet. Settings from before the page
/// existed count as chosen, so an update does not greet somebody who has been here for a while.
pub fn welcome_due() -> bool {
    welcome_due_of(welcome_file().is_some_and(|p| p.exists()), glass_file().is_some_and(|p| p.exists()))
}
pub fn welcome_due_of(shown: bool, chosen: bool) -> bool {
    !shown && !chosen
}

/// Remembers that the welcome page was shown.
pub fn welcome_seen() {
    if let Some(p) = welcome_file().filter(|p| !p.exists()) {
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let _ = std::fs::write(p, "1");
    }
}

pub fn parse_glass(text: &str) -> GlassCfg {
    let mut c = GLASS_DEFAULT;
    for l in text.lines() {
        let Some((k, v)) = l.split_once('=') else { continue };
        let Ok(n) = v.trim().parse::<u32>() else { continue };
        let pct = n.min(100) as u8;
        match k.trim() {
            "liquid" => c.liquid = n != 0,
            "tint" => c.tint = pct,
            "clarity" => c.clarity = pct,
            "appearance" => c.appearance = n.min(2) as u8,
            "search" => c.search = n.min(2) as u8,
            "taskview" => c.taskview = n != 0,
            "bell" => c.bell = n != 0,
            "fill" => c.fill = n != 0,
            "float" => c.float = n != 0,
            "shelf" => c.shelf = n != 0,
            "icon" => c.icon = if n == 0 { 0 } else { n.clamp(20, 44) as u8 },
            "dock" => c.dock = if n == 0 { 0 } else { n.clamp(30, 56) as u8 },
            "favorites" => c.favorites = n != 0,
            "rows" => c.rows = n.clamp(1, 4) as u8,
            "dots" => c.dots = n != 0,
            "seconds" => c.seconds = n != 0,
            "font" => c.font = n.min(2) as u8,
            "round" => c.round = pct,
            "recent" => c.recent = n.min(12) as u8,
            "links" => c.links = n & ((1 << START_LINKS.len()) - 1),
            "store" => c.store = n != 0,
            "look" => c.look = n.min(10) as u8,
            "mostused" => c.mostused = n != 0,
            _ => {}
        }
    }
    c
}

pub fn glass_text(c: &GlassCfg) -> String {
    format!(
        "liquid={}\ntint={}\nclarity={}\nappearance={}\nsearch={}\ntaskview={}\nbell={}\nfill={}\nfloat={}\nshelf={}\nicon={}\ndock={}\nfavorites={}\nrows={}\ndots={}\nseconds={}\nfont={}\nround={}\nrecent={}\nlinks={}\nstore={}\nlook={}\nmostused={}\n",
        c.liquid as u8, c.tint, c.clarity, c.appearance, c.search, c.taskview as u8, c.bell as u8, c.fill as u8, c.float as u8, c.shelf as u8, c.icon, c.dock, c.favorites as u8, c.rows, c.dots as u8, c.seconds as u8, c.font, c.round, c.recent, c.links, c.store as u8, c.look, c.mostused as u8
    )
}

/// The apps (exe file names, lower case) that do the opposite of `GlassCfg::fill`: %ProgramData%\WinRust\dock-apps.txt,
/// one a line. Re-read once a second.
pub fn dock_apps() -> Vec<String> {
    static LIST: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    static AT: AtomicU64 = AtomicU64::new(0);
    let mut l = LIST.lock().unwrap();
    if AT.load(Relaxed) == 0 || now_ms().saturating_sub(AT.load(Relaxed)) > 1000 {
        *l = dock_file("dock-apps.txt").and_then(|f| std::fs::read_to_string(f).ok()).map(|t| t.lines().map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).collect()).unwrap_or_default();
        AT.store(now_ms().max(1), Relaxed);
    }
    l.clone()
}

pub fn set_dock_apps(apps: &[String]) {
    if let Some(f) = dock_file("dock-apps.txt") {
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let _ = std::fs::write(f, apps.join("\n"));
    }
}

/// The apps on the dock as the bar last saw them ("exe file name<TAB>name" lines, written by the bar for the Glass
/// settings app, which offers them for `dock_apps`).
pub fn dock_seen() -> Vec<(String, String)> {
    dock_file("dock-seen.txt").and_then(|f| std::fs::read_to_string(f).ok()).map(|t| t.lines().filter_map(|l| l.split_once('\t')).map(|(e, n)| (e.to_string(), n.to_string())).collect()).unwrap_or_default()
}

pub fn set_dock_seen(apps: &[(String, String)]) {
    if let Some(f) = dock_file("dock-seen.txt") {
        let _ = std::fs::write(f, apps.iter().map(|(e, n)| format!("{e}\t{n}")).collect::<Vec<_>>().join("\n"));
    }
}

fn dock_file(name: &str) -> Option<PathBuf> {
    std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join("WinRust").join(name))
}

static GLASS: std::sync::Mutex<GlassCfg> = std::sync::Mutex::new(GLASS_DEFAULT);
static GLASS_AT: AtomicU64 = AtomicU64::new(0);

/// The macOS style's glass is light (dark text on it): the appearance setting, or Windows' app theme when it follows it.
pub fn mac_light() -> bool {
    match glass_cfg().appearance {
        0 => true,
        1 => false,
        _ => {
            static V: AtomicU8 = AtomicU8::new(0);
            static AT: AtomicU64 = AtomicU64::new(0);
            if now_ms().saturating_sub(AT.load(Relaxed)) > 2000 {
                use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
                let w = |t: &str| t.encode_utf16().chain([0]).collect::<Vec<u16>>();
                let (mut v, mut n) = (0u32, 4u32);
                let ok = unsafe { RegGetValueW(HKEY_CURRENT_USER, w(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").as_ptr(), w("AppsUseLightTheme").as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut v as *mut u32 as _, &mut n) } == 0;
                let light = ok && v != 0;
                V.store(light as u8, Relaxed);
                AT.store(now_ms(), Relaxed);
            }
            V.load(Relaxed) != 0
        }
    }
}

/// The macOS style's light colours (light glass, dark text).
pub const MAC_LIGHT: Pal = Pal { bg: rgb(236, 238, 242), line: rgb(204, 206, 212), hover: rgb(224, 226, 231), active: rgb(212, 215, 221), accent: rgb(0, 122, 255), text: rgb(28, 28, 30), dim: rgb(98, 100, 108) };

/// The macOS style's settings, re-read once a second.
pub fn glass_cfg() -> GlassCfg {
    let mut c = GLASS.lock().unwrap();
    if now_ms().saturating_sub(GLASS_AT.load(Relaxed)) > 1000 {
        *c = parse_glass(&glass_file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default());
        GLASS_AT.store(now_ms(), Relaxed);
    }
    *c
}

pub const COLOR_NAMES: [&str; 7] = ["bg", "line", "hover", "active", "accent", "text", "dim"];

fn colors_file() -> Option<PathBuf> {
    std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join("WinRust").join("colors.txt"))
}

static COLORS: std::sync::Mutex<[u32; 7]> = std::sync::Mutex::new([u32::MAX; 7]); // COLORREF, u32::MAX = the style's own
static COLORS_AT: AtomicU64 = AtomicU64::new(0);

fn read_colors() -> [u32; 7] {
    parse_colors(&colors_file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default())
}

/// `bg=RRGGBB` pairs, one per line or separated by `;` (colors.txt and the templates); unknown names and junk are skipped.
fn parse_colors(text: &str) -> [u32; 7] {
    let mut o = [u32::MAX; 7];
    for l in text.split(['\n', ';']) {
        if let Some((k, v)) = l.split_once('=') {
            if let (Some(i), Ok(v)) = (COLOR_NAMES.iter().position(|n| *n == k.trim()), u32::from_str_radix(v.trim(), 16)) {
                if v <= 0xFFFFFF { o[i] = rgb((v >> 16) as u8, (v >> 8) as u8, v as u8); }
            }
        }
    }
    o
}

fn colors_text(c: &[u32; 7], sep: &str) -> String {
    c.iter().enumerate().filter(|(_, v)| **v != u32::MAX).map(|(i, v)| format!("{}={:02X}{:02X}{:02X}{sep}", COLOR_NAMES[i], v & 255, (v >> 8) & 255, (v >> 16) & 255)).collect()
}

/// The user's colours (one per `COLOR_NAMES`, u32::MAX = not set), None when none is set. Re-read once a second.
pub fn custom_colors() -> Option<[u32; 7]> {
    if let Some(look) = windows_looks::active() {
        return look.colors.iter().any(|&v| v != u32::MAX).then_some(look.colors);
    }
    let mut c = COLORS.lock().unwrap();
    if now_ms().saturating_sub(COLORS_AT.load(Relaxed)) > 1000 {
        *c = read_colors();
        COLORS_AT.store(now_ms(), Relaxed);
    }
    c.iter().any(|v| *v != u32::MAX).then_some(*c)
}

/// Sets colour `i` (COLORREF; None = back to the style's own) and tells the other WinRust windows to repaint.
pub fn set_custom_color(i: usize, c: Option<u32>) {
    let mut cur = read_colors();
    cur[i] = c.unwrap_or(u32::MAX);
    save_colors(cur);
}

/// Back to the style's own colours and opacity.
pub fn reset_custom() {
    save_colors([u32::MAX; 7]);
    set_bar_opacity(100);
}

fn save_colors(c: [u32; 7]) {
    windows_looks::clear();
    let text = colors_text(&c, "\n");
    if let Some(f) = colors_file() {
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let _ = if text.is_empty() { std::fs::remove_file(f) } else { std::fs::write(f, text) };
    }
    *COLORS.lock().unwrap() = c;
    COLORS_AT.store(now_ms(), Relaxed);
    unsafe { PostMessageW(HWND_BROADCAST, msg(), 0, 0) };
}

fn opacity_file() -> Option<PathBuf> {
    std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join("WinRust").join("bar-opacity.txt"))
}

static OPACITY: AtomicU8 = AtomicU8::new(100);
static OPACITY_AT: AtomicU64 = AtomicU64::new(0);

/// How opaque the topbar is, percent (30..=100). Re-read once a second.
pub fn bar_opacity() -> u8 {
    if let Some(look) = windows_looks::active() { return look.opacity; }
    if now_ms().saturating_sub(OPACITY_AT.load(Relaxed)) > 1000 {
        let v = opacity_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|s| s.trim().parse::<u8>().ok()).map_or(100, |v| v.clamp(30, 100));
        OPACITY.store(v, Relaxed);
        OPACITY_AT.store(now_ms(), Relaxed);
    }
    OPACITY.load(Relaxed)
}

pub fn set_bar_opacity(v: u8) {
    windows_looks::clear(); // a manual change ends "Follow Windows"
    let v = v.clamp(30, 100);
    OPACITY.store(v, Relaxed);
    OPACITY_AT.store(now_ms(), Relaxed);
    if let Some(f) = opacity_file() {
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let _ = std::fs::write(f, v.to_string());
    }
}

/// The material behind the bar: 0 keeps the ordinary painted background, 1 uses DWM blur, 2 uses acrylic.
/// Kept apart from saved looks so choosing a look never silently enables an undocumented compositor effect.
fn blur_file() -> Option<PathBuf> {
    std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join("WinRust").join("bar-blur.txt"))
}

static BLUR: AtomicU8 = AtomicU8::new(0);
static BLUR_AT: AtomicU64 = AtomicU64::new(0);

pub fn bar_blur() -> u8 {
    if now_ms().saturating_sub(BLUR_AT.load(Relaxed)) > 1000 {
        let v = blur_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|s| s.trim().parse::<u8>().ok()).unwrap_or(0).min(2);
        BLUR.store(v, Relaxed);
        BLUR_AT.store(now_ms(), Relaxed);
    }
    BLUR.load(Relaxed)
}

pub fn set_bar_blur(v: u8) {
    let v = v.min(2);
    BLUR.store(v, Relaxed);
    BLUR_AT.store(now_ms(), Relaxed);
    if let Some(f) = blur_file() {
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let _ = std::fs::write(f, v.to_string());
    }
    broadcast();
}

/// The Dynamic Island keeps its own look: its own opacity (percent, 30..=100) and its own background colour.
fn island_opacity_file() -> Option<PathBuf> {
    std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join("WinRust").join("island-opacity.txt"))
}

static ISLAND_OPACITY: AtomicU8 = AtomicU8::new(100);
static ISLAND_OPACITY_AT: AtomicU64 = AtomicU64::new(0);

/// How opaque the Dynamic Island is, percent (30..=100). Re-read once a second.
pub fn island_opacity() -> u8 {
    if now_ms().saturating_sub(ISLAND_OPACITY_AT.load(Relaxed)) > 1000 {
        let v = island_opacity_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|s| s.trim().parse::<u8>().ok()).map_or(100, |v| v.clamp(30, 100));
        ISLAND_OPACITY.store(v, Relaxed);
        ISLAND_OPACITY_AT.store(now_ms(), Relaxed);
    }
    ISLAND_OPACITY.load(Relaxed)
}

pub fn set_island_opacity(v: u8) {
    let v = v.clamp(30, 100);
    ISLAND_OPACITY.store(v, Relaxed);
    ISLAND_OPACITY_AT.store(now_ms(), Relaxed);
    if let Some(f) = island_opacity_file() {
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let _ = std::fs::write(f, v.to_string());
    }
}

fn island_color_file() -> Option<PathBuf> {
    std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join("WinRust").join("island-color.txt"))
}

static ISLAND_COLOR: std::sync::Mutex<Option<(u64, u32)>> = std::sync::Mutex::new(None); // (read at, RRGGBB)

/// The island's background colour (0xRRGGBB), or None for the default black. Re-read once a second.
pub fn island_color() -> Option<u32> {
    let mut cache = ISLAND_COLOR.lock().unwrap();
    let fresh = cache.as_ref().is_some_and(|(at, _)| now_ms().saturating_sub(*at) <= 1000);
    if !fresh {
        let v = island_color_file().and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|s| u32::from_str_radix(s.trim().trim_start_matches('#'), 16).ok())
            .filter(|v| *v <= 0xFF_FFFF);
        *cache = Some((now_ms(), v.unwrap_or(0)));
        v?;
    }
    cache.as_ref().and_then(|(_, v)| (*v != 0).then_some(*v))
}

/// Sets the island's background colour; None goes back to the default black.
pub fn set_island_color(c: Option<u32>) {
    if let Some(f) = island_color_file() {
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let _ = match c {
            Some(c) => std::fs::write(f, format!("{:06X}", c & 0xFF_FFFF)),
            None => std::fs::remove_file(f),
        };
    }
    *ISLAND_COLOR.lock().unwrap() = Some((now_ms(), c.unwrap_or(0)));
}

/// A saved look (a "template"): the style, the user's colours and the bar's opacity. One per line of
/// %ProgramData%\WinRust\themes.txt: `name<TAB>style<TAB>opacity<TAB>bg=RRGGBB;text=RRGGBB;`.
#[derive(Clone, PartialEq, Debug)]
pub struct Theme {
    pub name: String,
    pub style: Style,
    pub colors: [u32; 7],
    pub opacity: u8,
}

impl Theme {
    fn line(&self) -> String {
        format!("{}\t{}\t{}\t{}", self.name.replace(['\t', '\r', '\n'], " "), self.style.name(), self.opacity, colors_text(&self.colors, ";"))
    }
    fn parse(l: &str) -> Option<Theme> {
        let mut f = l.trim_end_matches('\r').splitn(4, '\t');
        let name = f.next().filter(|n| !n.trim().is_empty())?.to_string();
        let style = Style::parse(f.next()?);
        let opacity = f.next()?.trim().parse::<u8>().ok()?.clamp(30, 100);
        Some(Theme { name, style, colors: parse_colors(f.next().unwrap_or("")), opacity })
    }
    /// What is on screen now.
    pub fn current(name: &str) -> Theme {
        let colors = windows_looks::active().map_or_else(read_colors, |look| look.colors);
        Theme { name: name.into(), style: style(), colors, opacity: bar_opacity() }
    }
    /// Switches every WinRust window to this look.
    pub fn apply(&self) {
        set_bar_opacity(self.opacity);
        save_colors(self.colors);
        set_style(self.style);
    }
}

fn themes_file() -> Option<PathBuf> {
    std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join("WinRust").join("themes.txt"))
}

/// The saved templates, oldest first.
pub fn themes() -> Vec<Theme> {
    // (a byte order mark, left by an editor or a script, is not a part of the first name)
    themes_file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default().trim_start_matches('\u{FEFF}').lines().filter_map(Theme::parse).collect()
}

pub fn save_themes(t: &[Theme]) {
    if let Some(f) = themes_file() {
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        if std::fs::write(f, t.iter().map(|t| t.line() + "\n").collect::<String>()).is_ok() && windows_looks::reload() {
            broadcast();
        }
    }
}

/// Everything the bar settings window sets, back to how a fresh install looks (the saved templates stay).
pub fn reset_all() {
    set_side(Side::Bottom);
    set_bar_size(1);
    set_icon_size(60);
    set_autohide_mode(AutoHide::Off);
    set_floating(false);
    set_align_left(!crate::win11()); // as a fresh install on this Windows: left on 10, centered on 11
    TRAY_ALL.clear();
    set_start_left(false);
    set_alttab_per_monitor(false);
    set_bar_blur(0);
    Theme { name: String::new(), style: Style::Normal, colors: [u32::MAX; 7], opacity: 100 }.apply();
}

/// A raised surface (a card, a tile): pure white on the light style, a step up from the background on the dark ones.
pub fn card() -> u32 {
    if style().light() { rgb(255, 255, 255) } else { mix(pal().bg, pal().text, 0.06) }
}

/// Text and glyphs drawn on an accent fill.
pub fn on_accent() -> u32 {
    if style().light() || matches!(style(), Style::Ruby | Style::Mac) { rgb(255, 255, 255) } else { pal().bg }
}

/// `a` moved toward `b` by `t` (0..1), per channel.
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 255) as f32, ((b >> s) & 255) as f32);
        (x + (y - x) * t.clamp(0.0, 1.0)).round() as u32
    };
    ch(0) | ch(8) << 8 | ch(16) << 16
}

/// The White road background over `r`: faceted ivory triangles, a few of them traced in gold.
/// Does nothing in the other styles. Needs GDI+ started (GdiplusStartup) by the program.
///
/// # Safety
/// `dc` must be a valid device context for the whole call.
pub unsafe fn backdrop(dc: windows_sys::Win32::Graphics::Gdi::HDC, r: windows_sys::Win32::Foundation::RECT, scale: f32) {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    let s = style();
    let ruby = s == Style::Ruby;
    if !matches!(s, Style::Road | Style::Win98) && !ruby {
        return;
    }
    let mut g: *mut GpGraphics = std::ptr::null_mut();
    if unsafe { GdipCreateFromHDC(dc, &mut g) } != 0 || g.is_null() {
        return;
    }
    let argb = |c: u32, a: f32| ((a.clamp(0.0, 1.0) * 255.0) as u32) << 24 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255);
    if ruby {
        // smooth: a vertical ruby gradient (lighter on top, near-black garnet below) and a soft gloss over the upper third
        let (x, y, w, h) = (r.left, r.top, (r.right - r.left).max(1), (r.bottom - r.top).max(1));
        unsafe {
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            let mut br: *mut GpLineGradient = std::ptr::null_mut();
            GdipCreateLineBrushI(&Point { X: x, Y: y }, &Point { X: x, Y: y + h }, argb(mix(pal().bg, rgb(150, 18, 42), 0.62), 1.0), argb(mix(pal().bg, rgb(0, 0, 0), 0.25), 1.0), WrapModeTileFlipXY, &mut br);
            GdipFillRectangleI(g, br as *mut GpBrush, x, y, w, h);
            GdipDeleteBrush(br as *mut GpBrush);
            let gh = (h / 3).max(1);
            GdipCreateLineBrushI(&Point { X: x, Y: y }, &Point { X: x, Y: y + gh }, argb(rgb(255, 255, 255), 0.09), argb(rgb(255, 255, 255), 0.0), WrapModeTileFlipXY, &mut br);
            GdipFillRectangleI(g, br as *mut GpBrush, x, y, w, gh);
            GdipDeleteBrush(br as *mut GpBrush);
            GdipDeleteGraphics(g);
        }
        return;
    }
    let (x0, y0, w, h) = (r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32);
    let s = 58.0 * scale.max(0.5);
    let (cols, rows) = ((w / s) as i32 + 2, (h / (s * 0.866)) as i32 + 2);
    // a lattice of equilateral-ish triangles; each vertex nudged by a hash so the facets look cut by hand
    let pt = |i: i32, j: i32| {
        let (hx, hy) = (hash(i, j, 1) - 0.5, hash(i, j, 2) - 0.5);
        let off = if j & 1 == 1 { s * 0.5 } else { 0.0 };
        PointF { X: x0 + i as f32 * s - off + hx * s * 0.34, Y: y0 + j as f32 * s * 0.866 + hy * s * 0.3 - s * 0.4 }
    };
    let gold = pal().accent;
    unsafe {
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        let mut br: *mut GpSolidFill = std::ptr::null_mut();
        GdipCreateSolidFill(0, &mut br);
        let mut pen: *mut GpPen = std::ptr::null_mut();
        GdipCreatePen1(0, 1.0, UnitPixel, &mut pen);
        for j in 0..rows {
            for i in 0..cols {
                let (a, b, c, d) = if j & 1 == 0 { (pt(i, j), pt(i + 1, j), pt(i, j + 1), pt(i + 1, j + 1)) } else { (pt(i, j), pt(i + 1, j), pt(i + 1, j + 1), pt(i + 2, j + 1)) };
                for (k, tri) in [[a, b, c], [b, d, c]].iter().enumerate() {
                    let v = hash(i, j, 3 + k as u32);
                    // light from the top left: most facets near white, some a touch warmer or greyer
                    let shade = if v < 0.5 { mix(pal().bg, rgb(255, 255, 255), 0.25 + v) } else { mix(pal().bg, rgb(226, 214, 190), (v - 0.5) * 0.45) };
                    GdipSetSolidFillColor(br, argb(shade, 1.0));
                    GdipFillPolygon(g, br as *mut GpBrush, tri.as_ptr(), 3, FillModeAlternate);
                    // facet edges: a hairline of white; one triangle in nine traced in gold
                    let (edge, wd) = if hash(i, j, 7 + k as u32) > 0.84 { (argb(gold, 0.6), 1.0 * scale) } else { (argb(rgb(255, 255, 255), 0.7), 0.6) };
                    GdipSetPenColor(pen, edge);
                    GdipSetPenWidth(pen, wd);
                    GdipDrawPolygon(g, pen, tri.as_ptr(), 3);
                }
            }
        }
        GdipDeletePen(pen);
        GdipDeleteBrush(br as *mut GpBrush);
        GdipDeleteGraphics(g);
    }
}

/// 0..1 from a lattice point (stable between paints).
fn hash(i: i32, j: i32, salt: u32) -> f32 {
    let mut x = (i as u32).wrapping_mul(0x9E37_79B1) ^ (j as u32).wrapping_mul(0x85EB_CA77) ^ salt.wrapping_mul(0xC2B2_AE3D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
}

fn font_file(name: &str) -> bool {
    std::env::var_os("WINDIR").is_some_and(|w| PathBuf::from(w).join("Fonts").join(name).is_file())
}

/// The proportional UI font: Windows 11's Segoe UI Variable where it is installed, else Segoe UI.
pub fn sans_face() -> &'static str {
    static F: std::sync::OnceLock<&str> = std::sync::OnceLock::new();
    F.get_or_init(|| if font_file("SegUIVar.ttf") { "Segoe UI Variable Text" } else { "Segoe UI" })
}

/// The macOS style's font: Inter (the open-source face closest to Apple's San Francisco) when it is installed, either
/// for every program (Windows\Fonts) or for this process only (`load_private_fonts`), else the Windows sans.
pub fn mac_face() -> &'static str {
    match glass_cfg().font {
        1 if font_file("SegUIVar.ttf") => return "Segoe UI Variable Text",
        1 => return sans_face(),
        2 => return "Segoe UI",
        _ => {}
    }
    static F: std::sync::OnceLock<&str> = std::sync::OnceLock::new();
    F.get_or_init(|| {
        let user = std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join(r"Microsoft\Windows\Fonts\InterVariable.ttf"));
        if font_file("InterVariable.ttf") || PRIVATE_INTER.load(Relaxed) || user.is_some_and(|p| p.is_file()) { "Inter Variable Text" } else { sans_face() }
    })
}

static PRIVATE_INTER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Loads the fonts that sit next to the program (InterVariable.ttf) for this process only; call before the first paint.
pub fn load_private_fonts() {
    use windows_sys::Win32::Graphics::Gdi::{AddFontResourceExW, FR_PRIVATE};
    let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(PathBuf::from)) else { return };
    let f = dir.join("InterVariable.ttf");
    if f.is_file() {
        let w: Vec<u16> = f.to_string_lossy().encode_utf16().chain([0]).collect();
        if unsafe { AddFontResourceExW(w.as_ptr(), FR_PRIVATE, std::ptr::null()) } > 0 {
            PRIVATE_INTER.store(true, Relaxed);
        }
    }
}

/// The UI font of the current style.
pub fn ui_face() -> &'static str {
    match style() {
        s if s.mono() => "Consolas",
        Style::Win98 => "Tahoma",
        Style::Mac => mac_face(),
        _ => sans_face(),
    }
}

/// Puts DWM's frosted glass behind `hwnd` (`tint` a COLORREF laid over the blur with `alpha` 0..255), or takes it off
/// (`alpha` None). GDI paints alpha 0, so DWM adds the painted colours onto the blur: black stays clear glass, white
/// text stays white. Undocumented (user32!SetWindowCompositionAttribute) but stable since Windows 10 1803; does nothing
/// where it is missing.
///
/// # Safety
/// `hwnd` must be a valid, live window handle for the duration of this call.
pub unsafe fn set_glass(hwnd: windows_sys::Win32::Foundation::HWND, tint: u32, alpha: Option<u8>) {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    #[repr(C)]
    struct Accent { state: u32, flags: u32, color: u32, anim: u32 }
    #[repr(C)]
    struct Data { attr: u32, data: *mut Accent, size: usize }
    type Swca = unsafe extern "system" fn(windows_sys::Win32::Foundation::HWND, *mut Data) -> i32;
    let u: Vec<u16> = "user32.dll\0".encode_utf16().collect();
    let Some(f) = (unsafe { GetProcAddress(GetModuleHandleW(u.as_ptr()), c"SetWindowCompositionAttribute".as_ptr() as *const u8) }) else { return };
    let f: Swca = unsafe { std::mem::transmute(f) };
    // ACCENT_ENABLE_ACRYLICBLURBEHIND (4) takes an ABGR tint; ACCENT_DISABLED (0) takes the glass away
    let (r, g, b) = (tint & 255, (tint >> 8) & 255, (tint >> 16) & 255);
    let mut a = match alpha {
        Some(al) => Accent { state: 4, flags: 2, color: (al as u32) << 24 | b << 16 | g << 8 | r, anim: 0 },
        None => Accent { state: 0, flags: 0, color: 0, anim: 0 },
    };
    let mut d = Data { attr: 19 /* WCA_ACCENT_POLICY */, data: &mut a, size: std::mem::size_of::<Accent>() };
    unsafe { f(hwnd, &mut d) };
}

/// The icon font: Segoe Fluent Icons (Windows 11, same code points) or Segoe MDL2 Assets.
pub fn icon_face() -> &'static str {
    static F: std::sync::OnceLock<&str> = std::sync::OnceLock::new();
    F.get_or_init(|| if font_file("SegoeIcons.ttf") { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" })
}

fn size_file() -> Option<PathBuf> {
    std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join("WinRust").join("bar-size.txt"))
}

static SIZE: AtomicU8 = AtomicU8::new(1);
static SIZE_AT: AtomicU64 = AtomicU64::new(0);

/// Height class of the topbar: 0 small, 1 normal (default), 2 large. Re-read once a second.
pub fn bar_size() -> u8 {
    if now_ms().saturating_sub(SIZE_AT.load(Relaxed)) > 1000 {
        let v = size_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|s| s.trim().parse::<u8>().ok()).filter(|v| *v <= 2).unwrap_or(1);
        SIZE.store(v, Relaxed);
        SIZE_AT.store(now_ms(), Relaxed);
    }
    SIZE.load(Relaxed)
}

pub fn set_bar_size(v: u8) {
    SIZE.store(v.min(2), Relaxed);
    SIZE_AT.store(now_ms(), Relaxed);
    if let Some(f) = size_file() {
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let _ = std::fs::write(f, v.min(2).to_string());
    }
}

fn icon_size_file() -> Option<PathBuf> {
    std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join("WinRust").join("icon-size.txt"))
}

static ICON_SIZE: AtomicU8 = AtomicU8::new(60);
static ICON_SIZE_AT: AtomicU64 = AtomicU64::new(0);

fn valid_icon_size(v: u8) -> Option<u8> {
    (50..=100).contains(&v).then_some(v).filter(|v| v % 10 == 0)
}

/// Icon size as a percentage of the original, 60 by default. Re-read once a second.
pub fn icon_size() -> u8 {
    if now_ms().saturating_sub(ICON_SIZE_AT.load(Relaxed)) > 1000 {
        let v = icon_size_file().and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|s| s.trim().parse::<u8>().ok()).and_then(valid_icon_size).unwrap_or(60);
        ICON_SIZE.store(v, Relaxed);
        ICON_SIZE_AT.store(now_ms(), Relaxed);
    }
    ICON_SIZE.load(Relaxed)
}

pub fn set_icon_size(v: u8) {
    let v = valid_icon_size(v).unwrap_or(60);
    ICON_SIZE.store(v, Relaxed);
    ICON_SIZE_AT.store(now_ms(), Relaxed);
    if let Some(f) = icon_size_file() {
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let _ = std::fs::write(f, v.to_string());
    }
}

fn mon_file() -> Option<PathBuf> {
    std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join("WinRust").join("alttab-monitor.txt"))
}

static MON: AtomicU8 = AtomicU8::new(0);
static MON_AT: AtomicU64 = AtomicU64::new(0);

/// Alt+Tab lists only the windows of the monitor the active window is on (off unless the file says 1). Re-read once a second.
pub fn alttab_per_monitor() -> bool {
    if now_ms().saturating_sub(MON_AT.load(Relaxed)) > 1000 {
        MON.store(mon_file().and_then(|f| std::fs::read_to_string(f).ok()).is_some_and(|s| s.trim() == "1") as u8, Relaxed);
        MON_AT.store(now_ms(), Relaxed);
    }
    MON.load(Relaxed) == 1
}

pub fn set_alttab_per_monitor(on: bool) {
    MON.store(on as u8, Relaxed);
    MON_AT.store(now_ms(), Relaxed);
    if let Some(f) = mon_file() {
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let _ = std::fs::write(f, if on { "1" } else { "0" });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_links_and_recent_apps_are_kept_in_the_settings_file() {
        let on: Vec<&str> = start_links(GLASS_DEFAULT.links).into_iter().map(|i| START_LINKS[i].1).collect();
        assert_eq!(on, ["File Explorer", "Downloads", "Documents", "Settings", "Microsoft Store", "Installed apps", "Terminal", "Task Manager"]);
        // a file from before these settings existed has them as a new install does
        let old = parse_glass("liquid=0\nappearance=1\n");
        assert_eq!((old.recent, old.links, old.store), (6, START_LINKS_DEFAULT, false));
        let mine = GlassCfg { recent: 8, links: 0b101, store: true, ..GLASS_DEFAULT };
        assert_eq!(parse_glass(&glass_text(&mine)), mine);
        // a bit past the table is dropped, the list switched off stays off
        assert_eq!(parse_glass("links=4294967295\n").links, (1 << START_LINKS.len()) - 1);
        assert_eq!(parse_glass("links=0\nrecent=99\n").links, 0);
        assert_eq!(parse_glass("recent=99\n").recent, 12);
        // the glass looks behind itself every other second unless told otherwise; never less often than every ten
        assert_eq!((old.look, parse_glass("look=0\n").look, parse_glass("look=1\n").look, parse_glass("look=60\n").look), (2, 0, 1, 10));
        assert_eq!(parse_glass(&glass_text(&GlassCfg { look: 5, ..GLASS_DEFAULT })).look, 5);
        // the most opened apps fill Start's grid unless switched off
        assert!(old.mostused && !parse_glass(&glass_text(&GlassCfg { mostused: false, ..GLASS_DEFAULT })).mostused);
    }


    #[test]
    fn names_round_trip_and_junk_is_normal() {
        for s in ALL {
            assert_eq!(Style::parse(s.name()), s);
        }
        assert_eq!(Style::parse(" Tiling\r\n"), Style::Tiling);
        assert_eq!(Style::parse(""), Style::Normal);
        assert_eq!(Style::parse("neon"), Style::Normal);
        assert_eq!(PALS.len(), ALL.len());
    }

    #[test]
    fn oxid_is_a_beta_style_with_a_legacy_alias() {
        assert_eq!(Style::parse(" Oxid "), Style::Mac);
        assert_eq!(Style::parse("MACOS"), Style::Mac);
        assert_eq!(Style::Mac.name(), "oxid");
        assert!(Style::Mac.beta());
        let index = ALL.iter().position(|&s| s == Style::Mac).unwrap();
        assert_eq!(PALS[index].accent, rgb(10, 132, 255));
    }

    #[test]
    fn windows_11_styles_have_light_and_dark_palettes() {
        assert_eq!(Style::parse("WIN11-LIGHT"), Style::Win11Light);
        assert_eq!(Style::parse("win11-dark"), Style::Win11Dark);
        assert!(Style::Win11Light.light());
        assert!(!Style::Win11Dark.light());
        assert!(!Style::Win11Light.square() && !Style::Win11Dark.square());
        assert!(!Style::Win11Light.beta() && !Style::Win11Dark.beta());
        assert_eq!(PALS[8].bg, rgb(243, 243, 243));
        assert_eq!(PALS[9].bg, rgb(32, 32, 32));
        assert_eq!(PALS[8].accent, rgb(0, 103, 192));
        assert_eq!(PALS[9].accent, rgb(96, 205, 255));
    }

    #[test]
    fn hash_is_stable_and_in_range() {
        assert_eq!(hash(3, 4, 1), hash(3, 4, 1));
        assert!((0..50).all(|i| (0.0..=1.0).contains(&hash(i, -i, 2))));
        assert_eq!(mix(rgb(0, 0, 0), rgb(200, 100, 50), 0.5), rgb(100, 50, 25));
    }

    #[test]
    fn theme_line_round_trips() {
        let mut c = [u32::MAX; 7];
        c[0] = rgb(1, 2, 3);
        c[4] = rgb(250, 128, 0);
        let t = Theme { name: "Ночь\tтест".into(), style: Style::Ruby, colors: c, opacity: 70 };
        let back = Theme::parse(&t.line()).unwrap();
        assert_eq!(back.name, "Ночь тест");
        assert_eq!((back.style, back.colors, back.opacity), (Style::Ruby, c, 70));
        assert_eq!(Theme::parse("a\tnormal\t5\t").unwrap().opacity, 30);
        assert!(Theme::parse("").is_none() && Theme::parse("x\tnormal").is_none());
        let mut one = [u32::MAX; 7];
        one[0] = rgb(1, 2, 3);
        assert_eq!(parse_colors("bg=010203\nzz=1;text=GG"), one);
    }

    #[test]
    fn side_parses_and_defaults_to_bottom() {
        assert_eq!(Side::parse(" Left
"), Side::Left);
        assert_eq!(Side::parse("right"), Side::Right);
        assert_eq!(Side::parse("TOP"), Side::Top);
        assert_eq!(Side::Top.name(), "top");
        assert_eq!(Side::parse(""), Side::Bottom);
        assert_eq!(Side::parse("unknown"), Side::Bottom);
    }

    #[test]
    fn icon_size_accepts_menu_choices_only() {
        assert_eq!(valid_icon_size(50), Some(50));
        assert_eq!(valid_icon_size(60), Some(60));
        assert_eq!(valid_icon_size(100), Some(100));
        assert_eq!(valid_icon_size(55), None);
        assert_eq!(valid_icon_size(0), None);
    }
}
