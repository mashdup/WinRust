//! The mod store window: its own window (Start's banner, `mods` in the search card), drawn by hand like the search card
//! in the WinRust style. A title bar to drag, a search box (just type), tabs (all / checked / installed), a two-column
//! grid of mod cards with Install / Remove, and links to the mods folder and to "make your own".
//! Lives in rs-launcher's process: installing goes through the same flow as before (download → show what it does →
//! confirm → save, `mod_got`), and the hotkeys stay registered on the launcher's own window.
use super::*;
use windows_sys::Win32::Graphics::GdiPlus::{CombineModeReplace, GdipSetClipRectI};
use winrust_common::{mods::{self, Entry}, t, tf};

// logical pixels, multiplied by the screen scale when drawn
const SW: i32 = 940;
const SH: i32 = 700;
const TITLE_H: i32 = 44;
const SIDE: i32 = 32;
const GRID_TOP: i32 = 186;
const FOOT_H: i32 = 54;
const CARD_H: i32 = 166;
const GAP: i32 = 16;
const TAB_W: i32 = 168;

const F_TITLE: usize = 0;
const F_NAME: usize = 1;
const F_BODY: usize = 2;
const F_SMALL: usize = 3;
const F_ICON: usize = 4;
const F_GLYPH: usize = 5;
const F_BUTTON: usize = 6;

const WM_STORE_DATA: u32 = WM_APP + 20; // lParam = Box<Option<Vec<(Entry, bool)>>> from the catalog thread

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit {
    Close,
    Min,
    Search,
    Tab(u8),
    Card(usize),   // index into the visible list
    Button(usize), // its Install / Remove button
    Logs(usize),     // an installed script mod's log
    Settings(usize), // its settings file (once the mod has made one)
    Folder,
    Howto,
    NewMod,
}

/// One card of the grid: a catalog entry or a mod the user put in the mods folder by hand.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Row {
    Mod(usize),   // index into the catalog list
    Local(usize), // index into Store's hand-added mods
}

#[derive(Default)]
struct Store {
    hwnd: isize,
    main: isize,
    scale: f32,
    fonts: Vec<isize>,
    list: Option<Option<Vec<(Entry, bool)>>>, // None: loading; Some(None): no connection
    local: Vec<Local>,                       // mods in the mods folder that no catalog entry lists
    filter: String,
    tab: u8,
    scroll: i32,
    hover: Option<Hit>,
    busy: Option<String>, // the file being downloaded
}
thread_local!(static S: RefCell<Store> = RefCell::new(Store::default()));

// short borrows only: Win32 calls re-enter the window proc
fn ss<R>(f: impl FnOnce(&mut Store) -> R) -> R {
    S.with(|s| f(&mut s.borrow_mut()))
}

/// Which catalog entries show: the search text matches the name, description or author; the tab picks all / checked /
/// installed. Checked mods first, otherwise the catalog's order.
pub fn visible(list: &[(Entry, bool)], filter: &str, tab: u8, installed: impl Fn(&str) -> bool) -> Vec<usize> {
    let f = filter.trim().to_lowercase();
    let mut v: Vec<usize> = (0..list.len())
        .filter(|&i| {
            let (e, ok) = &list[i];
            let hit = f.is_empty() || [&e.name, &e.desc, &e.author].iter().any(|s| s.to_lowercase().contains(&f));
            hit && match tab {
                1 => *ok,
                2 => installed(&e.file),
                _ => true,
            }
        })
        .collect();
    v.sort_by_key(|&i| !list[i].1);
    v
}

/// Card `k` of the grid (logical px): two columns.
pub fn card_rect(k: usize, scroll: i32) -> (i32, i32, i32, i32) {
    let cw = (SW - 2 * SIDE - GAP) / 2;
    let (col, row) = ((k % 2) as i32, (k / 2) as i32);
    let l = SIDE + col * (cw + GAP);
    let t = GRID_TOP + row * (CARD_H + GAP) - scroll;
    (l, t, l + cw, t + CARD_H)
}

fn max_scroll(n: usize) -> i32 {
    let rows = n.div_ceil(2) as i32;
    (rows * (CARD_H + GAP) - GAP + 8 - (SH - FOOT_H - GRID_TOP)).max(0)
}

fn button_rect((_, _, r, b): (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    (r - 18 - 128, b - 18 - 34, r - 18, b - 18)
}

/// The small round buttons left of Install / Remove: 0 the log, 1 the settings.
fn tool_rect(card: (i32, i32, i32, i32), k: i32) -> (i32, i32, i32, i32) {
    let b = button_rect(card);
    let r = b.0 - 10 - k * 44;
    (r - 34, b.1, r, b.3)
}

/// Where an installed mod keeps its own files (script.rs).
fn ctx_of(file: &str) -> Option<script::Ctx> {
    let stem = file.strip_suffix(".rhai")?;
    Some(script::Ctx { name: stem.to_string(), dir: mods::dir()? })
}

/// A mod in the mods folder that no catalog entry lists: the user added it by hand, so the store knows nothing
/// about it beyond its file.
#[derive(Clone, PartialEq, Debug)]
struct Local {
    file: String,
    name: String, // what the mod calls itself (a script's `// name:`), else the file name without its extension
    script: bool,
}

impl Local {
    fn matches(&self, f: &str) -> bool {
        f.is_empty() || self.name.to_lowercase().contains(f) || self.file.to_lowercase().contains(f)
    }
}

/// What the user added by hand: the files of the mods folder (`file name, the name it gives itself`) that no catalog
/// entry lists, by name. File names are compared as Windows does, ignoring case.
fn local_mods(files: &[(String, Option<String>)], catalog: &[(Entry, bool)]) -> Vec<Local> {
    let mut v: Vec<Local> = files
        .iter()
        .filter(|(f, _)| !catalog.iter().any(|(e, _)| e.file.eq_ignore_ascii_case(f)))
        .map(|(f, n)| Local {
            file: f.clone(),
            name: n.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| f.rsplit_once('.').map_or(f.as_str(), |(stem, _)| stem).to_string()),
            script: f.to_ascii_lowercase().ends_with(".rhai"),
        })
        .collect();
    v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.file.cmp(&b.file)));
    v
}

/// The mods folder as `(file name, the name the mod gives itself)`: the same files the runtime loads.
fn scan_files() -> Vec<(String, Option<String>)> {
    let Some(d) = mods::dir() else { return vec![] };
    fs::read_dir(d)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let file = p.file_name()?.to_string_lossy().into_owned();
            let ext = p.extension()?.to_string_lossy().to_ascii_lowercase();
            if ext != "txt" && ext != "rhai" {
                return None;
            }
            let name = (ext == "rhai").then(|| fs::read_to_string(&p).ok().and_then(|t| script::header(&t, "name").map(str::to_string))).flatten();
            Some((file, name))
        })
        .collect()
}

/// Reads the mods folder again: a mod installed or removed while the window is open changes the list.
fn rescan() {
    let files = scan_files();
    ss(|s| {
        s.local = match &s.list {
            Some(Some(l)) => local_mods(&files, l),
            _ => vec![], // no catalog to compare with: nothing can be called local yet
        }
    });
}

/// Opens a text file of a mod in Notepad (a .log / .ini / .rhai may have no app of its own), making it first if needed.
unsafe fn edit(path: &std::path::Path, default: &str) {
    if !path.exists() {
        let _ = fs::create_dir_all(path.parent().unwrap());
        let _ = fs::write(path, default);
    }
    ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(&crate::run::past_alias("notepad.exe")).as_ptr(), wide(&format!("\"{}\"", path.display())).as_ptr(), null(), SW_SHOWNORMAL);
}

/// "New mod": the template as a new file in the mods folder, open in Notepad. It loads the next time the card opens.
unsafe fn new_mod() {
    let Some(d) = mods::dir() else { return };
    let p = (1..100).map(|i| d.join(if i == 1 { "my-mod.rhai".to_string() } else { format!("my-mod-{i}.rhai") })).find(|p| !p.exists());
    if let Some(p) = p {
        edit(&p, script::TEMPLATE);
    }
}

fn shown() -> Vec<Row> {
    ss(|s| {
        let Some(Some(l)) = &s.list else { return vec![] };
        let mut v: Vec<Row> = visible(l, &s.filter, s.tab, mods::installed).into_iter().map(Row::Mod).collect();
        if s.tab == 2 {
            // after the catalog's mods: the ones the user added by hand
            let f = s.filter.trim().to_lowercase();
            v.extend(s.local.iter().enumerate().filter(|(_, m)| m.matches(&f)).map(|(i, _)| Row::Local(i)));
        }
        v
    })
}

/// Everything clickable, logical px; later entries win.
fn hits() -> Vec<((i32, i32, i32, i32), Hit)> {
    let mut v = vec![((SW - 92, 0, SW - 46, TITLE_H), Hit::Min), ((SW - 46, 0, SW, TITLE_H), Hit::Close), ((SW - SIDE - 280, 62, SW - SIDE, 102), Hit::Search)];
    for i in 0..3u8 {
        let l = SIDE + i as i32 * (TAB_W + 10);
        v.push(((l, 130, l + TAB_W, 166), Hit::Tab(i)));
    }
    let scroll = ss(|s| s.scroll);
    let rows = shown();
    for k in 0..rows.len() {
        let r = card_rect(k, scroll);
        if r.3 < GRID_TOP || r.1 > SH - FOOT_H {
            continue;
        }
        v.push((r, Hit::Card(k)));
        if !matches!(rows[k], Row::Mod(_)) {
            continue; // a local mod has nothing to install, remove or update from the store
        }
        v.push((button_rect(r), Hit::Button(k)));
        if let Some(c) = tools_of(k) {
            v.push((tool_rect(r, 0), Hit::Logs(k)));
            if c.settings_file().exists() {
                v.push((tool_rect(r, 1), Hit::Settings(k)));
            }
        }
    }
    v.push(((SIDE - 6, SH - FOOT_H + 8, SIDE + 160, SH - 8), Hit::Folder));
    v.push(((SIDE + 172, SH - FOOT_H + 8, SIDE + 380, SH - 8), Hit::Howto));
    v.push(((SIDE + 392, SH - FOOT_H + 8, SIDE + 560, SH - 8), Hit::NewMod));
    v
}

/// The installed script mod of visible card `k`, if it is one: it gets the log / settings buttons.
fn tools_of(k: usize) -> Option<script::Ctx> {
    let Row::Mod(i) = *shown().get(k)? else { return None };
    let file = ss(|s| s.list.as_ref()?.as_ref()?.get(i).map(|e| e.0.file.clone()))?;
    mods::installed(&file).then(|| ctx_of(&file)).flatten()
}

fn hit_at(x: i32, y: i32) -> Option<Hit> {
    let s = ss(|s| s.scale);
    let (x, y) = ((x as f32 / s) as i32, (y as f32 / s) as i32);
    let in_grid = (GRID_TOP..SH - FOOT_H).contains(&y);
    hits().into_iter().rev().find(|((l, t, r, b), h)| x >= *l && x < *r && y >= *t && y < *b && (in_grid || !matches!(h, Hit::Card(_) | Hit::Button(_)))).map(|(_, h)| h)
}

pub unsafe fn open(main: HWND) {
    let old = ss(|s| s.hwnd) as HWND;
    if !old.is_null() && IsWindow(old) != 0 {
        ShowWindow(old, SW_RESTORE);
        winrust_common::fg::force(old);
        return load(old);
    }
    static CLASS: std::sync::Once = std::sync::Once::new();
    let cls = wide("rs_store");
    CLASS.call_once(|| {
        RegisterClassW(&WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(proc_),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: GetModuleHandleW(null()),
            hIcon: LoadIconW(null_mut(), IDI_APPLICATION),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: cls.as_ptr(),
        });
    });
    let scale = st(|s| s.scale);
    let mut pt: POINT = zeroed();
    GetCursorPos(&mut pt);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY), &mut mi);
    let wa = mi.rcWork;
    let (w, h) = (((SW as f32 * scale) as i32).min(wa.right - wa.left), ((SH as f32 * scale) as i32).min(wa.bottom - wa.top));
    let title = wide(t!("Магазин модов WinRust", "WinRust mod store", ja: "WinRust MOD ストア", pt: "Loja de mods da WinRust", zh: "WinRust 模组商店", es: "Tienda de mods de WinRust", de: "WinRust Mod-Store", fr: "Boutique de mods WinRust", tr: "WinRust mod mağazası", tw: "WinRust 模組商店"));
    let hw = CreateWindowExW(WS_EX_APPWINDOW, cls.as_ptr(), title.as_ptr(), WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU, wa.left + (wa.right - wa.left - w) / 2, wa.top + (wa.bottom - wa.top - h) / 2, w, h, null_mut(), null_mut(), GetModuleHandleW(null()), null());
    if hw.is_null() {
        return;
    }
    ss(|s| *s = Store { hwnd: hw as isize, main: main as isize, scale, ..Default::default() });
    restyle(hw);
    ShowWindow(hw, SW_SHOW);
    winrust_common::fg::force(hw);
    load(hw);
}

/// Called after a mod was installed or removed: the cards show the new state.
pub unsafe fn refresh() {
    ss(|s| s.busy = None);
    rescan();
    let h = ss(|s| s.hwnd) as HWND;
    if !h.is_null() {
        InvalidateRect(h, null(), 0);
    }
}

unsafe fn load(h: HWND) {
    ss(|s| (s.list, s.local) = (None, vec![]));
    InvalidateRect(h, null(), 0);
    let hw = h as isize;
    std::thread::spawn(move || {
        let l = store_catalog();
        unsafe { PostMessageW(hw as HWND, WM_STORE_DATA, 0, Box::into_raw(Box::new(l)) as isize) };
    });
}

unsafe fn restyle(h: HWND) {
    let scale = ss(|s| s.scale);
    let font = |px: i32, weight: i32, face: &str| CreateFontW(-((px as f32 * scale).round() as i32), 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, CLEARTYPE_QUALITY as _, 0, wide(face).as_ptr()) as isize;
    let (face, icons) = (ui_face(), winrust_common::style::icon_face());
    let fonts = vec![font(30, 700, face), font(17, 600, face), font(13, 400, face), font(12, 400, face), font(24, 400, icons), font(13, 400, icons), font(13, 600, face)];
    for f in ss(|s| std::mem::replace(&mut s.fonts, fonts)) {
        DeleteObject(f as _);
    }
    let (round, dark, border) = (if style().square() { 1i32 } else { 2i32 }, !style().light() as i32, rgb(c_border()) as i32);
    DwmSetWindowAttribute(h, 33, &round as *const _ as _, 4);
    DwmSetWindowAttribute(h, 20, &dark as *const _ as _, 4);
    DwmSetWindowAttribute(h, 34, &border as *const _ as _, 4);
}

unsafe extern "system" fn proc_(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if m == winrust_common::style::msg() {
        winrust_common::style::reload(); // style or language switched: whichever window gets it first must not paint stale
        restyle(h);
        InvalidateRect(h, null(), 0);
        return 0;
    }
    let pos = || ((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32);
    match m {
        WM_NCHITTEST => {
            let mut p = POINT { x: pos().0, y: pos().1 };
            ScreenToClient(h, &mut p);
            let top = (p.y as f32) < TITLE_H as f32 * ss(|s| s.scale);
            if top && !matches!(hit_at(p.x, p.y), Some(Hit::Close | Hit::Min)) { HTCAPTION as isize } else { HTCLIENT as isize }
        }
        WM_MOUSEMOVE => {
            let hv = hit_at(pos().0, pos().1);
            if ss(|s| std::mem::replace(&mut s.hover, hv)) != hv {
                InvalidateRect(h, null(), 0);
            }
            0
        }
        WM_SETCURSOR if (lp & 0xffff) as u32 == HTCLIENT => {
            let hand = ss(|s| s.hover).is_some_and(|x| !matches!(x, Hit::Card(_) | Hit::Search));
            SetCursor(LoadCursorW(null_mut(), if hand { IDC_HAND } else { IDC_ARROW }));
            1
        }
        WM_LBUTTONUP => {
            click(h, hit_at(pos().0, pos().1));
            0
        }
        WM_MOUSEWHEEL => {
            let n = shown().len();
            let d = ((wp >> 16) & 0xffff) as i16 as i32;
            ss(|s| s.scroll = (s.scroll - d * 70 / 120).clamp(0, max_scroll(n)));
            InvalidateRect(h, null(), 0);
            0
        }
        WM_CHAR => {
            let c = wp as u32;
            let close = ss(|s| {
                match c {
                    27 if s.filter.is_empty() => return true,
                    27 => s.filter.clear(),
                    8 => _ = s.filter.pop(),
                    c if c >= 32 && s.filter.chars().count() < 40 => s.filter.extend(char::from_u32(c)),
                    _ => {}
                }
                s.scroll = 0;
                false
            });
            if close {
                DestroyWindow(h);
            } else {
                InvalidateRect(h, null(), 0);
            }
            0
        }
        WM_STORE_DATA => {
            let l = *Box::from_raw(lp as *mut Option<Vec<(Entry, bool)>>);
            ss(|s| s.list = Some(l));
            rescan();
            InvalidateRect(h, null(), 0);
            0
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            paint(h);
            0
        }
        WM_DESTROY => {
            for f in ss(|s| std::mem::take(&mut s.fonts)) {
                DeleteObject(f as _);
            }
            ss(|s| s.hwnd = 0); // the launcher keeps running: no PostQuitMessage here
            0
        }
        _ => DefWindowProcW(h, m, wp, lp),
    }
}

unsafe fn click(h: HWND, hit: Option<Hit>) {
    let main = ss(|s| s.main) as HWND;
    match hit {
        Some(Hit::Close) => _ = DestroyWindow(h),
        Some(Hit::Min) => _ = ShowWindow(h, SW_MINIMIZE),
        Some(Hit::Tab(i)) => ss(|s| (s.tab, s.scroll) = (i, 0)),
        Some(Hit::Button(k)) => {
            let Some(Row::Mod(i)) = shown().get(k).copied() else { return };
            let Some((e, ok)) = ss(|s| s.list.as_ref().and_then(|l| l.as_ref()).and_then(|l| l.get(i).cloned())) else { return };
            if ss(|s| s.busy.is_some()) {
                return;
            }
            let v = if ok { "v" } else { "u" };
            if mods::installed(&e.file) {
                quick_act(main, &format!("moddel:{v}:{}", e.file));
            } else {
                ss(|s| s.busy = Some(e.file.clone()));
                quick_act(main, &format!("modadd:{v}:{}", e.file)); // download on a thread → mod_got → refresh()
            }
        }
        Some(Hit::Logs(k)) => {
            if let Some(c) = tools_of(k) {
                edit(&c.log_file(), "");
            }
        }
        Some(Hit::Settings(k)) => {
            if let Some(c) = tools_of(k) {
                edit(&c.settings_file(), "");
            }
        }
        Some(Hit::NewMod) => new_mod(),
        Some(Hit::Folder) => quick_act(main, "mods"),
        Some(Hit::Howto) => _ = ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(mods::HOWTO).as_ptr(), null(), null(), SW_SHOWNORMAL),
        _ => return,
    }
    InvalidateRect(h, null(), 0);
}

/// A soft colour per mod for its icon tile, picked from its name.
fn tile(name: &str) -> Rgb {
    const T: [Rgb; 6] = [(0xE8, 0x5D, 0x75), (0x4F, 0x8D, 0xF7), (0x2E, 0xB8, 0x8A), (0xF2, 0x9E, 0x38), (0x9B, 0x6B, 0xF2), (0x1F, 0xB2, 0xC9)];
    T[name.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32)) as usize % T.len()]
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

unsafe fn paint(h: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let dc0 = BeginPaint(h, &mut ps);
    let mut rc: RECT = zeroed();
    GetClientRect(h, &mut rc);
    let dc = CreateCompatibleDC(dc0);
    let bmp = CreateCompatibleBitmap(dc0, rc.right, rc.bottom);
    let old = SelectObject(dc, bmp);
    draw(dc, rc.right, rc.bottom);
    BitBlt(dc0, 0, 0, rc.right, rc.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(h, &ps);
}

unsafe fn draw(dc: HDC, w: i32, hgt: i32) {
    let (scale, fonts, hover, tab, filter, scroll, busy, local) = ss(|s| (s.scale, s.fonts.clone(), s.hover, s.tab, s.filter.clone(), s.scroll, s.busy.clone(), s.local.clone()));
    if fonts.len() < 7 {
        return;
    }
    let p = |v: i32| (v as f32 * scale).round() as i32;
    let rect = |(l, t, r, b): (i32, i32, i32, i32)| RECT { left: p(l), top: p(t), right: p(r), bottom: p(b) };
    let (bg, txt, dim, acc, line) = (c_bg(), c_text(), c_dim(), c_accent(), c_border());
    let card_bg = mix(bg, line, 0.38);
    SetBkMode(dc, TRANSPARENT as i32);
    fill(dc, 0, 0, w, hgt, bg);
    let mut g: *mut GpGraphics = null_mut();
    GdipCreateFromHDC(dc, &mut g);
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let rr = |g: *mut GpGraphics, (l, t, r, b): (i32, i32, i32, i32), rad: i32, c: Rgb| round_rect(g, p(l) as f32, p(t) as f32, (p(r) - p(l)) as f32, (p(b) - p(t)) as f32, p(rad) as f32, c);

    let all: Vec<(Entry, bool)> = ss(|s| s.list.clone().flatten().unwrap_or_default());
    let counts = [all.len(), all.iter().filter(|x| x.1).count(), all.iter().filter(|x| mods::installed(&x.0.file)).count() + local.len()];

    // the grid first, clipped to its area
    let vis = shown();
    GdipDeleteGraphics(g); // first: deleting it restores the DC, which would drop the clip set below
    let saved = SaveDC(dc);
    IntersectClipRect(dc, 0, p(GRID_TOP - 4), w, p(SH - FOOT_H));
    let state = ss(|s| s.list.as_ref().map(|l| l.is_some()));
    let centre = rect((SIDE, GRID_TOP + 60, SW - SIDE, GRID_TOP + 120));
    match state {
        None => text(dc, fonts[F_NAME], dim, centre, t!("Загружаем каталог…", "Loading the catalog…", ja: "カタログを読み込み中…", pt: "Carregando o catálogo…", zh: "正在加载目录…", es: "Cargando el catálogo…", de: "Katalog wird geladen …", fr: "Chargement du catalogue…", tr: "Katalog yükleniyor…", tw: "正在載入目錄…"), DT_SINGLELINE | DT_VCENTER | DT_CENTER),
        Some(false) => text(dc, fonts[F_NAME], dim, centre, t!("Нет связи с GitHub. Установленные моды продолжают работать", "No connection to GitHub. Installed mods keep working", ja: "GitHub に接続できません。インストール済みの MOD は動作します", pt: "Sem conexão com o GitHub. Os mods instalados continuam funcionando", zh: "无法连接 GitHub。已安装的模组仍可使用", es: "Sin conexión con GitHub. Los mods instalados siguen funcionando", de: "Keine Verbindung zu GitHub. Installierte Mods funktionieren weiter", fr: "Aucune connexion à GitHub. Les mods installés continuent de fonctionner.", tr: "GitHub bağlantısı yok. Kurulu modlar çalışmaya devam eder", tw: "無法連線至 GitHub。已安裝的模組仍可正常運作"), DT_SINGLELINE | DT_VCENTER | DT_CENTER),
        Some(true) if all.is_empty() && vis.is_empty() => {
            text(dc, fonts[F_NAME], txt, centre, t!("В магазине пока нет модов", "No mods in the store yet", ja: "ストアにはまだ MOD がありません", pt: "Ainda não há mods na loja", zh: "商店里还没有模组", es: "Todavía no hay mods en la tienda", de: "Noch keine Mods im Store", fr: "Aucun mod dans la boutique pour le moment", tr: "Mağazada henüz mod yok", tw: "商店中尚無模組"), DT_SINGLELINE | DT_VCENTER | DT_CENTER);
            text(dc, fonts[F_BODY], dim, rect((SIDE, GRID_TOP + 120, SW - SIDE, GRID_TOP + 150)), t!("Сделайте первый: «Сделать свой мод» внизу — после проверки модератором он появится у всех", "Make the first one: \"Make your own mod\" below — once a moderator checks it, everyone gets it", ja: "最初の MOD を作りましょう: 下の「自分の MOD を作る」— モデレーターの確認後、全員に届きます", pt: "Crie o primeiro: \"Criar seu mod\" abaixo — depois que um moderador verificar, todos recebem", zh: "来做第一个吧：点下方的“制作自己的模组”——审核通过后所有人都能用上", es: "Crea el primero con «Crea tu propio mod» aquí abajo: cuando un moderador lo revise, les llegará a todos", de: "Erstellen Sie den ersten: „Eigenen Mod erstellen“ unten — sobald ein Moderator ihn geprüft hat, bekommen ihn alle", fr: "Soyez le premier : « Créez votre propre mod » ci-dessous. Après vérification par un modérateur, il sera accessible à tous.", tr: "İlkini sen yap: aşağıdaki \"Kendi modunu yap\" seçeneğine bak; moderatör onaylayınca herkese açılır", tw: "製作第一個模組：點選下方的「製作自己的模組」——經審核員審查後，大家都能使用"), DT_SINGLELINE | DT_VCENTER | DT_CENTER);
        }
        Some(true) if vis.is_empty() => text(dc, fonts[F_NAME], dim, centre, t!("Ничего не найдено", "Nothing found", ja: "見つかりません", pt: "Nada encontrado", zh: "未找到", es: "No se encontró nada", de: "Nichts gefunden", fr: "Aucun résultat", tr: "Bir şey bulunamadı", tw: "找不到任何項目", ko: "검색 결과가 없습니다"), DT_SINGLELINE | DT_VCENTER | DT_CENTER),
        _ => {}
    }
    let mut g: *mut GpGraphics = null_mut();
    GdipCreateFromHDC(dc, &mut g);
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetClipRectI(g, 0, p(GRID_TOP - 4), w, p(SH - FOOT_H) - p(GRID_TOP - 4), CombineModeReplace);
    for (k, row) in vis.iter().enumerate() {
        let r = card_rect(k, scroll);
        if r.3 < GRID_TOP - 4 || r.1 > SH - FOOT_H {
            continue;
        }
        let hot = matches!(hover, Some(Hit::Card(x) | Hit::Button(x)) if x == k);
        rr(g, r, 16, if hot { mix(card_bg, txt, 0.06) } else { card_bg });
        // icon tile
        let tl = (r.0 + 18, r.1 + 18, r.0 + 70, r.1 + 70);
        let i = match *row {
            Row::Mod(i) => i,
            Row::Local(li) => {
                // a mod added by hand: its own name and file, a "Local mod" mark, no catalog details or button
                let l = &local[li];
                let badge = (r.2 - 18 - 128, r.1 + 18, r.2 - 18, r.1 + 44);
                rr(g, tl, 14, tile(&l.name));
                rr(g, badge, 13, mix(card_bg, txt, 0.08));
                text(dc, fonts[F_ICON], (255, 255, 255), rect(tl), if l.script { "\u{E943}" } else { "\u{EA86}" }, DT_SINGLELINE | DT_VCENTER | DT_CENTER);
                text(dc, fonts[F_SMALL], dim, rect(badge), t!("Локальный мод", "Local mod", ja: "ローカル MOD", pt: "Mod local", zh: "本地模组", es: "Mod local", de: "Lokaler Mod", fr: "Mod local", tr: "Yerel mod", tw: "本機模組"), DT_SINGLELINE | DT_VCENTER | DT_CENTER);
                text(dc, fonts[F_NAME], txt, rect((r.0 + 86, r.1 + 18, badge.0 - 10, r.1 + 44)), &l.name, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
                text(dc, fonts[F_SMALL], dim, rect((r.0 + 86, r.1 + 46, r.2 - 18, r.1 + 68)), &l.file, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
                text(dc, fonts[F_BODY], mix(dim, txt, 0.25), rect((r.0 + 18, r.1 + 82, r.2 - 18, r.3 - 18)), t!("Добавлен вручную в папку модов", "Added by hand to the mods folder", ja: "MOD フォルダーに手動で追加", pt: "Adicionado à mão na pasta de mods", zh: "手动放入模组文件夹", es: "Añadido a mano a la carpeta de mods", de: "Von Hand in den Mods-Ordner gelegt", fr: "Ajouté à la main dans le dossier des mods", tr: "Mod klasörüne elle eklendi", tw: "手動放入模組資料夾"), DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS);
                continue;
            }
        };
        let (e, ok) = &all[i];
        let inst = mods::installed(&e.file);
        rr(g, tl, 14, tile(&e.name));
        let script = e.file.ends_with(".rhai");
        // badge
        let (bt, bc, bb) = if *ok {
            (t!("✓ Проверено", "✓ Checked", ja: "✓ 確認済み", pt: "✓ Verificado", zh: "✓ 已审核", es: "✓ Revisado", de: "✓ Geprüft", fr: "✓ Vérifié", tr: "✓ Kontrol edildi", tw: "✓ 已審核"), acc, mix(card_bg, acc, 0.2))
        } else {
            (t!("Не проверено", "Not checked", ja: "未確認", pt: "Não verificado", zh: "未审核", es: "Sin revisar", de: "Nicht geprüft", fr: "Non vérifié", tr: "Kontrol edilmedi", tw: "未審核"), dim, mix(card_bg, txt, 0.08))
        };
        let badge = (r.2 - 18 - 128, r.1 + 18, r.2 - 18, r.1 + 44);
        rr(g, badge, 13, bb);
        // button
        let b = button_rect(r);
        let bhot = hover == Some(Hit::Button(k));
        let doing = busy.as_deref() == Some(e.file.as_str());
        let (fill_c, label, lc) = if doing {
            (mix(card_bg, txt, 0.1), t!("Загрузка…", "Downloading…", ja: "ダウンロード中…", pt: "Baixando…", zh: "下载中…", es: "Descargando…", de: "Wird heruntergeladen …", fr: "Téléchargement…", tr: "İndiriliyor…", tw: "正在下載…"), dim)
        } else if inst {
            (if bhot { mix(card_bg, (0xE8, 0x11, 0x23), 0.35) } else { mix(card_bg, txt, 0.1) }, t!("Удалить", "Remove", ja: "削除", pt: "Remover", zh: "移除", es: "Quitar", de: "Entfernen", fr: "Supprimer", tr: "Kaldır", tw: "移除"), txt)
        } else {
            (if bhot { mix(acc, txt, 0.18) } else { acc }, t!("Установить", "Install", ja: "インストール", pt: "Instalar", zh: "安装", es: "Instalar", de: "Installieren", fr: "Installer", tr: "Yükle", tw: "安裝", ko: "설치"), bg)
        };
        rr(g, b, 17, fill_c);
        text(dc, fonts[F_ICON], (255, 255, 255), rect(tl), if script { "\u{E943}" } else { "\u{EA86}" }, DT_SINGLELINE | DT_VCENTER | DT_CENTER);
        text(dc, fonts[F_SMALL], bc, rect(badge), bt, DT_SINGLELINE | DT_VCENTER | DT_CENTER);
        text(dc, fonts[F_BUTTON], lc, rect(b), label, DT_SINGLELINE | DT_VCENTER | DT_CENTER);
        text(dc, fonts[F_NAME], txt, rect((r.0 + 86, r.1 + 18, badge.0 - 10, r.1 + 44)), &e.name, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
        let kind = if script { t!("Скрипт", "Script", ja: "スクリプト", pt: "Script", zh: "脚本", de: "Skript", tr: "Betik", tw: "指令碼") } else { t!("Команды", "Commands", ja: "コマンド", pt: "Comandos", zh: "命令", es: "Comandos", de: "Befehle", fr: "Commandes", tr: "Komutlar", tw: "命令") };
        let by = if e.author.is_empty() { kind.to_string() } else { tf!("{kind}  ·  {}", "{kind}  ·  {}", ja: "{kind}  ·  {}", pt: "{kind}  ·  {}", zh: "{kind}  ·  {}", tr: "{kind} · {}", e.author) };
        text(dc, fonts[F_SMALL], dim, rect((r.0 + 86, r.1 + 46, r.2 - 18, r.1 + 68)), &by, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
        text(dc, fonts[F_BODY], mix(dim, txt, 0.25), rect((r.0 + 18, r.1 + 82, r.2 - 18, b.1 - 6)), &e.desc, DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS);
        let tools = if inst { tools_of(k) } else { None };
        let mut free = b.0 - 10;
        if let Some(c) = &tools {
            for (n, (glyph, hit, show)) in [("\u{E9D9}", Hit::Logs(k), true), ("\u{E713}", Hit::Settings(k), c.settings_file().exists())].into_iter().enumerate() {
                if !show {
                    continue;
                }
                let tr = tool_rect(r, n as i32);
                rr(g, tr, 17, if hover == Some(hit) { mix(card_bg, txt, 0.18) } else { mix(card_bg, txt, 0.08) });
                text(dc, fonts[F_GLYPH], txt, rect(tr), glyph, DT_SINGLELINE | DT_VCENTER | DT_CENTER);
                free = tr.0 - 10;
            }
        }
        if inst {
            text(dc, fonts[F_SMALL], acc, rect((r.0 + 18, b.1, free, b.3)), &format!("\u{25CF}  {}", t!("Установлен", "Installed", ja: "インストール済み", pt: "Instalado", zh: "已安装", es: "Instalado", de: "Installiert", fr: "Installé", tr: "Yüklü", tw: "已安裝")), DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
        }
    }
    // scrollbar
    let ms = max_scroll(vis.len());
    if ms > 0 {
        let (top, bot) = (GRID_TOP, SH - FOOT_H - 8);
        let span = bot - top;
        let th = (span * span / (span + ms)).max(40);
        let y = top + (span - th) * scroll / ms;
        rr(g, (SW - 12, y, SW - 7, y + th), 3, mix(bg, txt, 0.25));
    }
    GdipDeleteGraphics(g);
    RestoreDC(dc, saved);

    // the header and the footer go over the grid on their own background: GDI text ignores the clip while GDI+ draws
    fill(dc, 0, 0, w, p(GRID_TOP - 4), bg);
    fill(dc, 0, p(SH - FOOT_H), w, hgt, bg);
    let mut g: *mut GpGraphics = null_mut();
    GdipCreateFromHDC(dc, &mut g);
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    // title bar
    text(dc, fonts[F_GLYPH], acc, rect((SIDE - 14, 0, SIDE + 10, TITLE_H)), "\u{E719}", DT_SINGLELINE | DT_VCENTER | DT_CENTER);
    text(dc, fonts[F_SMALL], dim, rect((SIDE + 16, 0, SW / 2, TITLE_H)), "WinRust", DT_SINGLELINE | DT_VCENTER);
    if hover == Some(Hit::Close) {
        fill(dc, p(SW - 46), 0, p(SW), p(TITLE_H), (0xE8, 0x11, 0x23));
    } else if hover == Some(Hit::Min) {
        fill(dc, p(SW - 92), 0, p(SW - 46), p(TITLE_H), c_sel());
    }
    text(dc, fonts[F_GLYPH], txt, rect((SW - 92, 0, SW - 46, TITLE_H)), "\u{E921}", DT_SINGLELINE | DT_VCENTER | DT_CENTER);
    text(dc, fonts[F_GLYPH], txt, rect((SW - 46, 0, SW, TITLE_H)), "\u{E8BB}", DT_SINGLELINE | DT_VCENTER | DT_CENTER);

    // header
    text(dc, fonts[F_TITLE], txt, rect((SIDE, 50, SW - 340, 92)), t!("Магазин модов", "Mod store", ja: "MOD ストア", pt: "Loja de mods", zh: "模组商店", es: "Tienda de mods", de: "Mod-Store", fr: "Boutique de mods", tr: "Mod mağazası", tw: "模組商店"), DT_SINGLELINE | DT_VCENTER);
    text(dc, fonts[F_BODY], dim, rect((SIDE, 92, SW - 340, 116)), t!("Фишки от сообщества WinRust. ✓ — проверено и подписано модератором", "Features made by the WinRust community. ✓ means checked and signed by a moderator", ja: "WinRust コミュニティ製の機能。✓ はモデレーターが確認・署名済み", pt: "Recursos feitos pela comunidade da WinRust. ✓ = verificado e assinado por um moderador", zh: "WinRust 社区制作的功能。✓ 表示已由审核员审核并签名", es: "Funciones creadas por la comunidad de WinRust. ✓ significa revisado y firmado por un moderador", de: "Funktionen aus der WinRust-Community. ✓ bedeutet: von einem Moderator geprüft und signiert", fr: "Fonctionnalités créées par la communauté WinRust. ✓ indique qu’elles ont été vérifiées et signées par un modérateur", tr: "WinRust topluluğunun yaptığı özellikler. ✓ işareti moderatörün kontrol edip imzaladığını gösterir", tw: "WinRust 社群製作的功能。✓ 代表已經過審核員審查並簽章"), DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);

    // search box: typing anywhere filters
    let sb = (SW - SIDE - 280, 62, SW - SIDE, 102);
    rr(g, sb, 20, if hover == Some(Hit::Search) || !filter.is_empty() { c_sel() } else { c_menu_bg() });
    text(dc, fonts[F_GLYPH], dim, rect((sb.0 + 14, sb.1, sb.0 + 40, sb.3)), "\u{E721}", DT_SINGLELINE | DT_VCENTER | DT_CENTER);
    let (st_text, st_col) = if filter.is_empty() { (t!("Поиск модов", "Search mods", ja: "MOD を検索", pt: "Pesquisar mods", zh: "搜索模组", es: "Buscar mods", de: "Mods suchen", fr: "Rechercher des mods", tr: "Mod ara", tw: "搜尋模組").to_string(), c_faint()) } else { (format!("{filter}\u{2502}"), txt) };
    text(dc, fonts[F_BODY], st_col, rect((sb.0 + 46, sb.1, sb.2 - 14, sb.3)), &st_text, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);

    // tabs with counts
    let names = [t!("Все", "All", ja: "すべて", pt: "Todos", zh: "全部", es: "Todos", de: "Alle", fr: "Tout", tr: "Tümü", tw: "全部"), t!("✓ Проверенные", "✓ Checked", ja: "✓ 確認済み", pt: "✓ Verificados", zh: "✓ 已审核", es: "✓ Revisado", de: "✓ Geprüfte", fr: "✓ Vérifié", tr: "✓ Kontrol edildi", tw: "✓ 已審核"), t!("Установленные", "Installed", ja: "インストール済み", pt: "Instalados", zh: "已安装", es: "Instalado", de: "Installierte", fr: "Installé", tr: "Yüklü", tw: "已安裝")];
    for i in 0..3u8 {
        let l = SIDE + i as i32 * (TAB_W + 10);
        let r = (l, 130, l + TAB_W, 166);
        let on = tab == i;
        rr(g, r, 18, if on { acc } else if hover == Some(Hit::Tab(i)) { c_sel() } else { c_menu_bg() });
        text(dc, fonts[F_BUTTON], if on { bg } else { txt }, rect(r), &format!("{}  {}", names[i as usize], counts[i as usize]), DT_SINGLELINE | DT_VCENTER | DT_CENTER);
    }

    GdipDeleteGraphics(g);


    // footer
    fill(dc, p(SIDE), p(SH - FOOT_H), p(SW - SIDE), p(SH - FOOT_H) + 1, line);
    for (hit, glyph, label, l, r) in [
        (Hit::Folder, "\u{E838}", t!("Папка модов", "Mods folder", ja: "MOD フォルダー", pt: "Pasta de mods", zh: "模组文件夹", es: "Carpeta de mods", de: "Mods-Ordner", fr: "Dossier des mods", tr: "Mod klasörü", tw: "模組資料夾"), SIDE, SIDE + 160),
        (Hit::Howto, "\u{E897}", t!("Как писать моды", "How to write mods", ja: "MOD の書き方", pt: "Como escrever mods", zh: "如何编写模组", es: "Cómo escribir mods", de: "So schreibt man Mods", fr: "Comment créer des mods", tr: "Mod yazma rehberi", tw: "如何編寫模組"), SIDE + 172, SIDE + 380),
        (Hit::NewMod, "\u{E70F}", t!("Новый мод", "New mod", ja: "新しい MOD", pt: "Novo mod", zh: "新建模组", es: "Nuevo mod", de: "Neuer Mod", fr: "Nouveau mod", tr: "Yeni mod", tw: "新增模組"), SIDE + 392, SIDE + 560),
    ] {
        let c = if hover == Some(hit) { acc } else { dim };
        text(dc, fonts[F_GLYPH], c, rect((l, SH - FOOT_H, l + 22, SH)), glyph, DT_SINGLELINE | DT_VCENTER);
        text(dc, fonts[F_BODY], c, rect((l + 26, SH - FOOT_H, r, SH)), label, DT_SINGLELINE | DT_VCENTER);
    }
    if !all.is_empty() || !local.is_empty() {
        let n = tf!("Модов: {}  ·  установлено: {}", "{} mods  ·  {} installed", ja: "MOD {} 個  ·  インストール済み {} 個", pt: "{} mods  ·  {} instalados", zh: "{} 个模组  ·  已安装 {} 个", es: "{} mods  ·  {} instalados", de: "{} Mods  ·  {} installiert", fr: "{} mods  ·  {} installés", tr: "{} mod · {} yüklü", tw: "{} 個模組  ·  已安裝 {} 個", all.len() + local.len(), counts[2]);
        text(dc, fonts[F_SMALL], c_faint(), rect((SW / 2, SH - FOOT_H, SW - SIDE, SH)), &n, DT_SINGLELINE | DT_VCENTER | DT_RIGHT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_and_tabs() {
        let e = |f: &str, n: &str, a: &str| Entry { file: f.into(), name: n.into(), desc: "does things".into(), author: a.into() };
        let l = vec![(e("a.txt", "Alpha", "bob"), false), (e("b.rhai", "Beta", "ann"), true), (e("c.txt", "Gamma", "ann"), false)];
        assert_eq!(visible(&l, "", 0, |_| false), vec![1, 0, 2], "checked first, then catalog order");
        assert_eq!(visible(&l, "ANN", 0, |_| false), vec![1, 2], "author matches");
        assert_eq!(visible(&l, "", 1, |_| false), vec![1]);
        assert_eq!(visible(&l, "", 2, |f| f == "c.txt"), vec![2]);
    }

    #[test]
    fn hand_added_mods_are_local() {
        let e = |f: &str| Entry { file: f.into(), ..Default::default() };
        let f = |n: &str, t: Option<&str>| (n.to_string(), t.map(str::to_string));
        let cat = [(e("terminal.txt"), false), (e("date-stamp.rhai"), true)];
        let l = local_mods(&[f("date-stamp.rhai", None), f("my-mod.rhai", Some("My mod")), f("notes.txt", None), f("Terminal.TXT", None)], &cat);
        assert_eq!(l.iter().map(|x| (x.name.as_str(), x.script)).collect::<Vec<_>>(), vec![("My mod", true), ("notes", false)], "catalog files left out, by name, case-insensitive");
        assert!(local_mods(&[], &cat).is_empty());
        assert_eq!(local_mods(&[f("a.txt", Some(""))], &[]).len(), 1, "no catalog: everything in the folder is local, an empty name falls back to the file");
    }

    #[test]
    fn grid() {
        let (a, b) = (card_rect(0, 0), card_rect(1, 0));
        assert_eq!(a.1, b.1, "two per row");
        assert!(a.2 < b.0 && b.2 <= SW - SIDE);
        assert_eq!(card_rect(2, 0).1, GRID_TOP + CARD_H + GAP);
        assert_eq!(max_scroll(2), 0);
        assert!(max_scroll(20) > 0);
        let br = button_rect(a);
        assert!(br.0 > a.0 && br.2 < a.2 && br.3 < a.3);
    }
}
