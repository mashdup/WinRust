//! rust-explorer: the "Choose an app" window of "Open with…" (#667), a small modal list like Windows' own picker: a search field, every
//! app that can open the file (what Windows knows for its type, Store apps too, and the desktop programs of the Start menu) and, last,
//! "Browse for an app on this PC…" (the file dialog). Without Explorer as the shell Windows' picker does not work at all.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use super::ui::{pal, sc, ui_face};
use super::openwith::{App, enum_handlers, find_handler, icon_bitmap, run_exe, run_handler, run_other};
use std::{cell::RefCell, collections::HashMap, sync::{Arc, Mutex}};
use windows::{
    Win32::{
        Storage::FileSystem::WIN32_FIND_DATAW,
        System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile, STGM_READ},
        UI::Shell::{ASSOC_FILTER_NONE, ASSOC_FILTER_RECOMMENDED, IShellLinkW, ShellLink},
    },
    core::{HSTRING, Interface},
};
use windows_sys::Win32::{Graphics::Gdi::*, UI::Input::KeyboardAndMouse::{EnableWindow, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_DOWN, VK_ESCAPE, VK_NEXT, VK_PRIOR, VK_RETURN, VK_UP}};

const WM_APPS: u32 = WM_APP + 31; // worker -> window: the full list is waiting in the inbox
const WM_KEYSTEP: u32 = WM_APP + 32; // search field -> window: wp = the key (Up, Down, Enter…)
const WM_MOUSELEAVE: u32 = 0x02A3; // not exported under the enabled features
const EN_CHANGE: usize = 0x0300;
const HOT_LINK: i32 = -2; // the pointer is over "Browse…"

// ---------- pure parts ----------

/// The apps whose name contains `q`, any case (an empty `q`: all), as indexes into `apps`.
pub(super) fn filter(apps: &[App], q: &str) -> Vec<usize> {
    let q = q.trim().to_lowercase();
    apps.iter().enumerate().filter(|(_, a)| q.is_empty() || a.name.to_lowercase().contains(&q)).map(|(i, _)| i).collect()
}

/// Both sources as one list: by name, a program that is in two of them (same name, or the same exe) once. The first group wins.
pub(super) fn merge(groups: Vec<Vec<App>>) -> Vec<App> { super::openwith::ordered(groups.into_iter().flatten().collect(), |a| (&a.name, &a.exe)) }

/// Whether a Start menu shortcut called `name` that points to `target` is an app to offer: a program (.exe), not an uninstaller, an
/// installer or the Windows installer's launcher. (Help and web shortcuts point to no .exe.)
pub(super) fn is_app_target(name: &str, target: &str) -> bool {
    let target = target.to_lowercase();
    let Some(stem) = target.rsplit(['\\', '/']).next().and_then(|f| f.strip_suffix(".exe")) else { return false };
    !(stem.starts_with("unins") || stem.contains("uninstall") || matches!(stem, "setup" | "install" | "installer" | "msiexec") || name.to_lowercase().contains("uninstall"))
}

// ---------- the Start menu ----------

fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: u32) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() { if depth < 8 { walk(&p, out, depth + 1); } }
        else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) { out.push(p); }
    }
}

fn text_of(buf: &[u16]) -> String { String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())]) }

/// The desktop programs of the Start menu (both Programs folders, subfolders too), by their shortcuts.
unsafe fn start_apps() -> Vec<App> {
    let mut files = vec![];
    for v in ["ProgramData", "APPDATA"] {
        if let Some(d) = env::var_os(v) { walk(&PathBuf::from(d).join(r"Microsoft\Windows\Start Menu\Programs"), &mut files, 0); }
    }
    let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else { return vec![] };
    let Ok(saved) = link.cast::<IPersistFile>() else { return vec![] };
    let mut apps = vec![];
    for f in files {
        if saved.Load(&HSTRING::from(f.as_os_str()), STGM_READ).is_err() { continue; }
        let (mut buf, mut fd) = ([0u16; 520], WIN32_FIND_DATAW::default());
        if link.GetPath(&mut buf, &mut fd, 0).is_err() { continue; }
        let (target, name) = (text_of(&buf), f.file_stem().map_or(String::new(), |n| n.to_string_lossy().into_owned()));
        if !is_app_target(&name, &target) || !Path::new(&target).is_file() { continue; }
        let (mut ibuf, mut index) = ([0u16; 520], 0i32);
        let own = if link.GetIconLocation(&mut ibuf, &mut index).is_ok() { Some(text_of(&ibuf)).filter(|p| Path::new(p).is_file()).map(|p| (p, index)) } else { None };
        apps.push(App { name, icon: own.or_else(|| Some((target.clone(), 0))), exe: target, program: true });
    }
    apps
}

// ---------- the window ----------

enum Out { App(App), Browse }

struct Ch {
    win: HWND,
    edit: HWND,
    apps: Vec<App>,
    shown: Vec<usize>, // indexes into apps: what the search leaves, in order
    q: String,
    sel: usize, // an index into shown
    top: usize, // the first row on screen, an index into shown
    hot: i32, // the row under the pointer (an index into shown), HOT_LINK, or -1
    tracking: bool,
    loading: bool,
    icons: HashMap<String, HBITMAP>, // by name, loaded when a row is first painted; null = none
    fonts: (isize, isize), // text, glyphs
    pill: isize, // the search field's brush
    inbox: Arc<Mutex<Option<Vec<App>>>>,
    out: Option<Out>,
    done: bool,
}

thread_local! { static CH: RefCell<Option<Ch>> = const { RefCell::new(None) }; }

struct Lay { pill: RECT, list: RECT, link: RECT, row: i32 }

fn lay(w: i32, h: i32) -> Lay {
    let m = sc(12);
    let pill = RECT { left: m, top: m, right: w - m, bottom: m + sc(34) };
    Lay { pill, list: RECT { left: sc(6), top: pill.bottom + sc(10), right: w - sc(6), bottom: h - sc(58) }, link: RECT { left: sc(6), top: h - sc(50), right: w - sc(6), bottom: h - sc(8) }, row: sc(40) }
}

fn visible(l: &Lay) -> usize { ((l.list.bottom - l.list.top) / l.row).max(1) as usize }

unsafe fn client(h: HWND) -> RECT {
    let mut r: RECT = std::mem::zeroed();
    GetClientRect(h, &mut r);
    r
}

fn vis_of(h: HWND) -> usize { let r = unsafe { client(h) }; visible(&lay(r.right, r.bottom)) }

impl Ch {
    /// The selection stays on screen.
    fn reveal(&mut self, vis: usize) {
        self.sel = self.sel.min(self.shown.len().saturating_sub(1));
        if self.sel < self.top { self.top = self.sel; } else if self.sel >= self.top + vis { self.top = self.sel + 1 - vis; }
        self.top = self.top.min(self.shown.len().saturating_sub(vis));
    }

    /// The search text or the list changed. `keep`: the selected app stays selected (the list only grew), else the first one is.
    fn refilter(&mut self, vis: usize, keep: bool) {
        let was = if keep { self.shown.get(self.sel).map(|&i| self.apps[i].name.clone()) } else { None };
        self.shown = filter(&self.apps, &self.q);
        self.sel = was.and_then(|n| self.shown.iter().position(|&i| self.apps[i].name == n)).unwrap_or(0);
        if !keep { self.top = 0; }
        self.reveal(vis);
    }

    fn pick(&mut self, i: usize) {
        if let Some(&a) = self.shown.get(i) { self.out = Some(Out::App(self.apps[a].clone())); self.done = true; }
    }

    fn hit(&self, l: &Lay, x: i32, y: i32) -> i32 {
        let inside = |r: &RECT| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
        if inside(&l.link) { return HOT_LINK; }
        if inside(&l.list) {
            let k = ((y - l.list.top) / l.row) as usize;
            if self.top + k < self.shown.len() && k < visible(l) { return (self.top + k) as i32; }
        }
        -1
    }
}

unsafe fn blit(dc: HDC, bmp: HBITMAP, slot: RECT) {
    let mut b: BITMAP = std::mem::zeroed();
    GetObjectW(bmp, size_of::<BITMAP>() as i32, &mut b as *mut _ as _);
    let src = CreateCompatibleDC(dc);
    let old = SelectObject(src, bmp);
    let (x, y) = ((slot.left + slot.right - b.bmWidth) / 2, (slot.top + slot.bottom - b.bmHeight) / 2);
    AlphaBlend(dc, x, y, b.bmWidth, b.bmHeight, src, 0, 0, b.bmWidth, b.bmHeight, BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 });
    SelectObject(src, old);
    DeleteDC(src);
}

fn browse_label() -> &'static str { t!("Найти приложение на этом компьютере…", "Browse for an app on this PC…", ja: "この PC でアプリを探す…", pt: "Procurar um aplicativo neste PC…", zh: "在这台电脑上查找应用…", es: "Buscar una aplicación en este equipo…", de: "Auf diesem PC nach einer App suchen …", fr: "Rechercher une application sur ce PC…", tr: "Bu bilgisayarda uygulama ara…", tw: "在此電腦上尋找應用程式…") }

unsafe fn draw(dc: HDC, cr: RECT, c: &mut Ch) {
    let l = lay(cr.right, cr.bottom);
    ui::fill(dc, cr, pal().bg, 0);
    SetBkMode(dc, TRANSPARENT as i32);
    ui::fill(dc, l.pill, ui::pill(), sc(8));
    let old = SelectObject(dc, c.fonts.1 as _);
    ui::text(dc, "\u{E721}", RECT { left: l.pill.left + sc(8), right: l.pill.left + sc(32), ..l.pill }, pal().dim, DT_CENTER);
    SelectObject(dc, c.fonts.0 as _);
    let (vis, n) = (visible(&l), c.shown.len());
    if n == 0 {
        let msg = if c.loading { t!("Загрузка…", "Loading…", ja: "読み込み中…", pt: "Carregando…", zh: "正在加载…", es: "Cargando…", de: "Wird geladen …", fr: "Chargement…", tr: "Yükleniyor…", tw: "載入中…") } else { t!("Приложения не найдены", "No apps found", ja: "アプリが見つかりません", pt: "Nenhum aplicativo encontrado", zh: "未找到应用", es: "No se encontraron aplicaciones", de: "Keine Apps gefunden", fr: "Aucune application trouvée", tr: "Uygulama bulunamadı", tw: "找不到應用程式") };
        ui::text(dc, msg, RECT { bottom: l.list.top + l.row * 2, ..l.list }, pal().dim, DT_CENTER);
    }
    IntersectClipRect(dc, l.list.left, l.list.top, l.list.right, l.list.bottom);
    for k in 0..vis.min(n.saturating_sub(c.top)) {
        let i = c.top + k;
        let app = &c.apps[c.shown[i]];
        let r = RECT { left: l.list.left, top: l.list.top + k as i32 * l.row, right: l.list.right - sc(10), bottom: l.list.top + (k as i32 + 1) * l.row };
        let shade = if i == c.sel { Some(pal().active) } else if c.hot == i as i32 { Some(pal().hover) } else { None };
        let box_ = RECT { left: r.left + sc(4), top: r.top + sc(2), right: r.right - sc(4), bottom: r.bottom - sc(2) };
        if let Some(s) = shade { ui::fill(dc, box_, s, sc(8)); }
        if i == c.sel { ui::fill(dc, RECT { left: box_.left, top: box_.top + sc(10), right: box_.left + sc(3), bottom: box_.bottom - sc(10) }, pal().accent, sc(3)); }
        let bmp = *c.icons.entry(app.name.clone()).or_insert_with(|| app.icon.as_ref().map_or(ptr::null_mut(), |(f, ix)| icon_bitmap(f, *ix)));
        let slot = RECT { left: r.left + sc(14), top: r.top, right: r.left + sc(40), bottom: r.bottom };
        if bmp.is_null() {
            SelectObject(dc, c.fonts.1 as _);
            ui::text(dc, "\u{E7AC}", slot, pal().dim, DT_CENTER);
            SelectObject(dc, c.fonts.0 as _);
        } else { blit(dc, bmp, slot); }
        ui::text(dc, &app.name, RECT { left: r.left + sc(50), right: r.right - sc(10), ..r }, pal().text, DT_LEFT);
    }
    SelectClipRgn(dc, ptr::null_mut());
    if n > vis {
        let (th, thumb) = (l.list.bottom - l.list.top, ((l.list.bottom - l.list.top) * vis as i32 / n as i32).max(sc(24)));
        let y = l.list.top + (th - thumb) * c.top as i32 / (n - vis) as i32;
        ui::fill(dc, RECT { left: l.list.right - sc(7), top: y, right: l.list.right - sc(3), bottom: y + thumb }, pal().dim, sc(4));
    }
    // "Browse…" under a thin line
    ui::fill(dc, RECT { left: l.link.left + sc(8), top: l.link.top - sc(5), right: l.link.right - sc(8), bottom: l.link.top - sc(4) }, pal().line, 0);
    if c.hot == HOT_LINK { ui::fill(dc, RECT { left: l.link.left + sc(4), top: l.link.top, right: l.link.right - sc(4), bottom: l.link.bottom }, pal().hover, sc(8)); }
    SelectObject(dc, c.fonts.1 as _);
    ui::text(dc, "\u{E838}", RECT { left: l.link.left + sc(14), right: l.link.left + sc(40), ..l.link }, pal().dim, DT_CENTER);
    SelectObject(dc, c.fonts.0 as _);
    ui::text(dc, browse_label(), RECT { left: l.link.left + sc(50), right: l.link.right - sc(10), ..l.link }, pal().text, DT_LEFT);
    SelectObject(dc, old);
}

unsafe fn paint(h: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let wdc = BeginPaint(h, &mut ps);
    let cr = client(h);
    let (dc, bmp) = (CreateCompatibleDC(wdc), CreateCompatibleBitmap(wdc, cr.right, cr.bottom));
    let old = SelectObject(dc, bmp);
    CH.with_borrow_mut(|c| if let Some(c) = c { draw(dc, cr, c); });
    BitBlt(wdc, 0, 0, cr.right, cr.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(h, &ps);
}

/// Up, Down, Page Up / Down move the selection; Enter takes the selected app; Esc closes.
unsafe fn key(h: HWND, vk: u16) {
    let vis = vis_of(h);
    CH.with_borrow_mut(|c| if let Some(c) = c {
        let last = c.shown.len().saturating_sub(1);
        match vk {
            VK_ESCAPE => c.done = true,
            VK_RETURN => c.pick(c.sel),
            VK_UP => c.sel = c.sel.saturating_sub(1),
            VK_DOWN => c.sel = (c.sel + 1).min(last),
            VK_PRIOR => c.sel = c.sel.saturating_sub(vis),
            VK_NEXT => c.sel = (c.sel + vis).min(last),
            _ => {}
        }
        c.reveal(vis);
    });
    InvalidateRect(h, ptr::null(), 0);
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => paint(h),
        WM_ERASEBKGND => return 1,
        WM_SETFOCUS => { if let Some(e) = CH.with_borrow(|c| c.as_ref().map(|c| c.edit)) { SetFocus(e); } }
        WM_CTLCOLOREDIT => {
            SetTextColor(wp as HDC, pal().text);
            SetBkColor(wp as HDC, ui::pill());
            return CH.with_borrow(|c| c.as_ref().map_or(0, |c| c.pill));
        }
        WM_COMMAND if wp >> 16 == EN_CHANGE => {
            let mut buf = [0u16; 256];
            let n = GetWindowTextW(lp as HWND, buf.as_mut_ptr(), 256).max(0) as usize;
            let (q, vis) = (String::from_utf16_lossy(&buf[..n]), vis_of(h));
            CH.with_borrow_mut(|c| if let Some(c) = c { c.q = q; c.refilter(vis, false); });
            InvalidateRect(h, ptr::null(), 0);
        }
        WM_APPS => {
            let vis = vis_of(h);
            CH.with_borrow_mut(|c| if let Some(c) = c {
                if let Some(all) = c.inbox.lock().ok().and_then(|mut g| g.take()) { c.apps = all; c.loading = false; c.refilter(vis, true); }
            });
            InvalidateRect(h, ptr::null(), 0);
        }
        WM_KEYSTEP => key(h, wp as u16),
        WM_KEYDOWN => key(h, wp as u16),
        WM_MOUSEMOVE => {
            let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
            let r = client(h);
            let track = CH.with_borrow_mut(|c| c.as_mut().is_some_and(|c| {
                let hot = c.hit(&lay(r.right, r.bottom), x, y);
                if hot != c.hot { c.hot = hot; InvalidateRect(h, ptr::null(), 0); }
                !std::mem::replace(&mut c.tracking, true)
            }));
            if track { TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }); }
        }
        WM_MOUSELEAVE => {
            CH.with_borrow_mut(|c| if let Some(c) = c { c.hot = -1; c.tracking = false; });
            InvalidateRect(h, ptr::null(), 0);
        }
        WM_LBUTTONDOWN => { if let Some(e) = CH.with_borrow(|c| c.as_ref().map(|c| c.edit)) { SetFocus(e); } }
        WM_LBUTTONUP => {
            let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
            let r = client(h);
            CH.with_borrow_mut(|c| if let Some(c) = c {
                match c.hit(&lay(r.right, r.bottom), x, y) {
                    HOT_LINK => { c.out = Some(Out::Browse); c.done = true; }
                    i if i >= 0 => c.pick(i as usize),
                    _ => {}
                }
            });
        }
        WM_MOUSEWHEEL => {
            let (steps, vis) = (((wp >> 16) as i16 as i32) / 120 * 3, vis_of(h));
            CH.with_borrow_mut(|c| if let Some(c) = c { c.top = (c.top as i32 - steps).clamp(0, c.shown.len().saturating_sub(vis) as i32) as usize; });
            InvalidateRect(h, ptr::null(), 0);
        }
        WM_CLOSE => CH.with_borrow_mut(|c| if let Some(c) = c { c.done = true; }),
        _ => return DefWindowProcW(h, m, wp, lp),
    }
    0
}

/// The search field: the keys that move the list go to the window; typing stays here.
unsafe extern "system" fn edit_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match m {
        WM_KEYDOWN if matches!(wp as u16, VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT | VK_RETURN | VK_ESCAPE) => { SendMessageW(GetParent(h), WM_KEYSTEP, wp, 0); return 0; }
        WM_CHAR if wp == 13 || wp == 27 => return 0, // no beep
        WM_MOUSEWHEEL => { SendMessageW(GetParent(h), m, wp, lp); return 0; }
        _ => {}
    }
    DefSubclassProc(h, m, wp, lp)
}

/// Where a window of this size goes to be centred on `owner` (the desktop without one), kept on its monitor.
unsafe fn centred(owner: HWND, w: i32, h: i32) -> (i32, i32) {
    let on = if owner.is_null() { GetDesktopWindow() } else { owner };
    let mut r: RECT = std::mem::zeroed();
    GetWindowRect(on, &mut r);
    let mut mi: MONITORINFO = std::mem::zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(MonitorFromWindow(on, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 { return ((r.left + r.right - w) / 2, (r.top + r.bottom - h) / 2); }
    let a = mi.rcWork;
    (((r.left + r.right - w) / 2).clamp(a.left, (a.right - w).max(a.left)), ((r.top + r.bottom - h) / 2).clamp(a.top, (a.bottom - h).max(a.top)))
}

/// "Choose another app on this PC…": the window; what is picked in it runs after it closes. Modal: `h` is disabled meanwhile.
pub(super) unsafe fn choose(h: HWND, file: &Path) {
    let first: Vec<App> = merge(vec![enum_handlers(file, ASSOC_FILTER_RECOMMENDED).into_iter().map(|(a, _)| a).collect()]);
    let inbox = Arc::new(Mutex::new(None));
    let (inst, class) = (GetModuleHandleW(ptr::null()), w("RxChooseApp"));
    RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: class.as_ptr(), hCursor: LoadCursorW(0 as _, IDC_ARROW), ..std::mem::zeroed() });
    let owner = if desk() { ptr::null_mut() } else { GetAncestor(h, GA_ROOT) };
    let (ui_font, glyph_font) = (ui::font(14, 400, ui_face()), ui::font(16, 400, winrust_common::style::icon_face()));
    let pill = CreateSolidBrush(ui::pill()) as isize;
    let mut ch = Ch { win: ptr::null_mut(), edit: ptr::null_mut(), apps: first.clone(), shown: vec![], q: String::new(), sel: 0, top: 0, hot: -1, tracking: false, loading: true, icons: HashMap::new(), fonts: (ui_font, glyph_font), pill, inbox: inbox.clone(), out: None, done: false };
    ch.refilter(1, false);
    CH.set(Some(ch));
    let (style, ex) = (WS_POPUP | WS_CAPTION | WS_SYSMENU, WS_EX_DLGMODALFRAME);
    let mut r = RECT { left: 0, top: 0, right: sc(380), bottom: sc(520) };
    AdjustWindowRectEx(&mut r, style, 0, ex);
    let (ww, wh) = (r.right - r.left, r.bottom - r.top);
    let (x, y) = centred(owner, ww, wh);
    let title = w(t!("Выберите приложение", "Choose an app", ja: "アプリを選択", pt: "Escolha um aplicativo", zh: "选择应用", es: "Elige una aplicación", de: "App auswählen", fr: "Choisir une application", tr: "Bir uygulama seçin", tw: "選擇應用程式"));
    let win = CreateWindowExW(ex, class.as_ptr(), title.as_ptr(), style, x, y, ww, wh, owner, ptr::null_mut(), inst, ptr::null());
    if win.is_null() {
        CH.set(None);
        DeleteObject(pill as _);
        for f in [ui_font, glyph_font] { DeleteObject(f as _); }
        return;
    }
    let cr = client(win);
    let l = lay(cr.right, cr.bottom);
    let edit = CreateWindowExW(0, w("EDIT").as_ptr(), ptr::null(), WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32, l.pill.left + sc(38), (l.pill.top + l.pill.bottom - sc(20)) / 2, l.pill.right - l.pill.left - sc(50), sc(20), win, 0 as _, inst, ptr::null());
    SendMessageW(edit, WM_SETFONT, ui_font as usize, 1);
    SendMessageW(edit, 0x1501, 1, w(t!("Поиск приложений", "Search apps", ja: "アプリを検索", pt: "Pesquisar aplicativos", zh: "搜索应用", es: "Buscar aplicaciones", de: "Apps suchen", fr: "Rechercher des applications", tr: "Uygulama ara", tw: "搜尋應用程式")).as_ptr() as isize); // EM_SETCUEBANNER
    SetWindowSubclass(edit, Some(edit_proc), 1, 0);
    CH.with_borrow_mut(|c| if let Some(c) = c { c.win = win; c.edit = edit; });
    ui::dark_title(win);
    // the apps of the Start menu and everything Windows knows for the type take a moment: on a thread, the window is up at once
    let (id, file2) = (win as isize, file.to_path_buf());
    std::thread::spawn(move || {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let known: Vec<App> = enum_handlers(&file2, ASSOC_FILTER_NONE).into_iter().map(|(a, _)| a).collect();
        let all = merge(vec![first, known, start_apps()]);
        if let Ok(mut g) = inbox.lock() { *g = Some(all); }
        PostMessageW(id as HWND, WM_APPS, 0, 0);
    });
    if !owner.is_null() { EnableWindow(owner, 0); }
    ShowWindow(win, SW_SHOW);
    SetForegroundWindow(win);
    SetFocus(edit);
    let mut msg: MSG = std::mem::zeroed();
    while !CH.with_borrow(|c| c.as_ref().is_none_or(|c| c.done)) {
        let got = GetMessageW(&mut msg, ptr::null_mut(), 0, 0);
        if got <= 0 {
            if got == 0 { PostQuitMessage(msg.wParam as i32); } // not ours: the program is quitting
            break;
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    if !owner.is_null() { EnableWindow(owner, 1); } // before the window goes: or another program's window comes to the front
    DestroyWindow(win);
    if !owner.is_null() { SetForegroundWindow(owner); }
    let Some(done) = CH.take() else { return };
    for b in done.icons.into_values().filter(|b| !b.is_null()) { DeleteObject(b as _); }
    for f in [ui_font, glyph_font, pill] { DeleteObject(f as _); }
    match done.out {
        Some(Out::Browse) => run_other(h, file),
        Some(Out::App(a)) if a.program => run_exe(h, &a.exe, file),
        Some(Out::App(a)) => match find_handler(file, &a) {
            Some(handler) => if let Err(e) = run_handler(&handler, file) { warn(h, &e.message()); },
            None => super::openwith::cant_start(h, &a.name),
        },
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str, exe: &str, program: bool) -> App { App { name: name.into(), exe: exe.into(), icon: None, program } }
    fn names(v: &[App]) -> Vec<&str> { v.iter().map(|a| a.name.as_str()).collect() }

    #[test]
    fn the_search_is_a_substring_of_the_name_in_any_case() {
        let v = vec![app("Notepad", "", false), app("Visual Studio Code", "", false), app("WordPad", "", true)];
        assert_eq!(filter(&v, "PAD"), vec![0, 2]);
        assert_eq!(filter(&v, "  studio "), vec![1]);
        assert_eq!(filter(&v, ""), vec![0, 1, 2]);
        assert!(filter(&v, "zzz").is_empty());
    }

    #[test]
    fn both_sources_merge_by_name_and_by_exe_and_the_first_one_wins() {
        let known = vec![app("Notepad", r"C:\Program Files\WindowsApps\Notepad.exe", false), app("Visual Studio Code", r"C:\Code\Code.exe", false)];
        let start = vec![app("notepad", r"C:\Windows\notepad.exe", true), app("Code", r"c:\code\CODE.EXE", true), app("Paint", r"C:\Windows\mspaint.exe", true), app("7-Zip", r"C:\7z\7zFM.exe", true)];
        let all = merge(vec![known, start]);
        assert_eq!(names(&all), vec!["7-Zip", "Notepad", "Paint", "Visual Studio Code"]);
        assert!(!all[1].program && !all[3].program && all[2].program);
    }

    #[test]
    fn only_programs_that_are_apps_come_from_the_start_menu() {
        assert!(is_app_target("Paint", r"C:\Windows\System32\mspaint.exe"));
        assert!(is_app_target("Tool", r"C:\Tools\SetupTool.EXE"));
        assert!(!is_app_target("Uninstall Foo", r"C:\Foo\foo.exe"));
        assert!(!is_app_target("Foo", r"C:\Foo\unins000.exe"));
        assert!(!is_app_target("Foo", r"C:\Windows\System32\msiexec.exe"));
        assert!(!is_app_target("Foo", r"C:\Foo\setup.exe"));
        assert!(!is_app_target("Foo help", r"C:\Foo\foo.chm"));
        assert!(!is_app_target("Foo", ""));
    }
}
