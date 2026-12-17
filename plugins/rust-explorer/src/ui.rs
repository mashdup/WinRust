//! The look of the file manager window, in the same palette as topbar: the top part (tabs, back / forward / up / reload,
//! address pill) and the status line are painted by hand (double buffered, eased hover, click flash); the file list is the
//! native list themed dark with taller rows. Its metrics follow the window DPI.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use std::{cell::Cell, collections::HashMap, path::Path};
use windows_sys::Win32::{Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*}, System::{LibraryLoader::{GetProcAddress, LoadLibraryW}, SystemInformation::GetTickCount64}, UI::Input::KeyboardAndMouse::{GetFocus, TRACKMOUSEEVENT, TME_LEAVE, TrackMouseEvent}};

// The colours come from the WinRust style the topbar gear picks (normal, terminal, dock, tiling): the same palette as the bar.
pub use winrust_common::style::{pal, ui_face};
use winrust_common::{lang, Lang, t, tf};
// sunk surfaces: darker than the window on the dark styles, white on the light one
// a background the user picked is used as is: darkened, a white one turned grey (#355)
fn own_bg() -> bool { winrust_common::style::custom_colors().is_some_and(|c| c[0] != u32::MAX) }
pub fn listbg() -> u32 { if own_bg() { pal().bg } else if winrust_common::style::style().light() { winrust_common::style::card() } else { mix(pal().bg, 0, 0.22) } }
pub fn pill() -> u32 { if own_bg() { mix(pal().bg, pal().text, 0.06) } else if winrust_common::style::style().light() { mix(pal().bg, pal().text, 0.06) } else { mix(pal().bg, 0, 0.35) } }
pub fn off() -> u32 { mix(pal().dim, pal().bg, 0.45) }

pub const CHROME_H: i32 = 88;
pub const STATUS_H: i32 = 26;
pub const WM_UI: u32 = WM_APP + 4; // chrome -> window: wp = action (see Hit), lp = tab index
const WM_MOUSELEAVE: u32 = 0x02A3; // not exported under the enabled features

// what the pointer is over / what a click does
const NONE: i32 = -1;
const BACK: i32 = 1;
const FWD: i32 = 2;
const UP: i32 = 3;
const RELOAD: i32 = 4;
const SEARCH: i32 = 5;
const VIEW: i32 = 6;
const PLUS: i32 = 7;
const MORE: i32 = 8; // the folder menu
const CMD: i32 = 10; // + 0..5: cut, copy, paste, rename, delete (Windows 11 command buttons)
const CMD_GLYPHS: [&str; 5] = ["\u{E8C6}", "\u{E8C8}", "\u{E77F}", "\u{E8AC}", "\u{E74D}"];
const TAB: i32 = 100; // + index
const CLOSE: i32 = 200; // + index
const CRUMB: i32 = 400; // + index: a part of the path in the address pill

thread_local! {
    static CRUMBS: RefCell<Vec<(RECT, PathBuf)>> = const { RefCell::new(Vec::new()) }; // where each path part was painted
    static SEARCHING: RefCell<Option<String>> = const { RefCell::new(None) }; // the list shows hits for this query
}

/// The list shows search hits for `q` (None: a folder again); the pill says so instead of showing the path.
pub fn set_search(q: Option<String>) { SEARCHING.set(q); }
pub fn searching() -> bool { SEARCHING.with_borrow(|query| query.is_some()) }

thread_local! { static ASKING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// The address box is taking a search (Ctrl+F, the magnifier button): what is typed is a query, not a path.
pub fn set_asking(on: bool) { ASKING.set(on); }
pub fn asking() -> bool { ASKING.get() }

/// Folder of the path part `i` of the address pill.
pub fn crumb_path(i: usize) -> Option<PathBuf> { CRUMBS.with_borrow(|c| c.get(i).map(|x| x.1.clone())) }

fn crumb_at(x: i32, y: i32) -> Option<usize> { CRUMBS.with_borrow(|c| c.iter().position(|(r, _)| inside(r, x, y))) }

/// Path parts with the folder each one opens: C:\Users\me -> [("C:", C:\), ("Users", C:\Users), ("me", C:\Users\me)].
fn crumbs_of(dir: &Path) -> Vec<(String, PathBuf)> {
    if this_pc(dir) { return vec![(pc_label().into(), dir.to_path_buf())]; }
    let mut acc = PathBuf::new();
    dir.components().filter_map(|c| {
        acc.push(c.as_os_str());
        match c {
            std::path::Component::RootDir => None, // folded into the drive part
            std::path::Component::Prefix(p) => { acc.push("\\"); Some((p.as_os_str().to_string_lossy().into_owned(), acc.clone())) }
            _ => Some((c.as_os_str().to_string_lossy().into_owned(), acc.clone())),
        }
    }).collect()
}

thread_local! {
    static SCALE: Cell<f32> = const { Cell::new(1.0) };
    static HV: RefCell<HashMap<i32, (f32, u64)>> = RefCell::new(HashMap::new()); // eased hover per element: (0..1, last update)
    static BUSY: Cell<bool> = const { Cell::new(false) }; // something is still easing: paint another frame
    static HOT: Cell<i32> = const { Cell::new(NONE) };
    static PRESS: Cell<(i32, u64)> = const { Cell::new((i32::MIN, 0)) };
    static BRUSH: Cell<isize> = const { Cell::new(0) }; // address box background
}

pub fn init_scale() {
    unsafe {
        let dc = GetDC(ptr::null_mut());
        set_dpi(GetDeviceCaps(dc, LOGPIXELSX as i32) as u32);
        ReleaseDC(ptr::null_mut(), dc);
    }
}

pub fn set_dpi(dpi: u32) {
    if dpi != 0 { SCALE.set(dpi as f32 / 96.0); }
}

pub fn sc(v: i32) -> i32 { (v as f32 * SCALE.get()).round() as i32 }

fn now() -> u64 { unsafe { GetTickCount64() } }

fn ease(t: f32) -> f32 { t * t * (3.0 - 2.0 * t) }

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 255) as f32, ((b >> s) & 255) as f32);
        (x + (y - x) * t) as u32
    };
    ch(0) | ch(8) << 8 | ch(16) << 16
}

/// Eased 0..1 hover value of one element; keeps the painter running while it moves.
fn hv(key: i32, on: bool) -> f32 {
    let t = now();
    let target = if on { 1.0 } else { 0.0 };
    let v = HV.with_borrow_mut(|m| {
        let e = m.entry(key).or_insert((0.0, t));
        let dt = t.saturating_sub(e.1).min(50) as f32;
        e.1 = t;
        e.0 = if e.0 < target { (e.0 + dt / 120.0).min(target) } else { (e.0 - dt / 200.0).max(target) };
        e.0
    });
    if v != target { BUSY.set(true); }
    ease(v)
}

/// 1.0 right after a click, easing to 0 over 320 ms.
fn press_t(key: i32) -> f32 {
    let (k, t0) = PRESS.get();
    let t = now().saturating_sub(t0) as f32 / 320.0;
    if k != key || t >= 1.0 { return 0.0; }
    BUSY.set(true);
    (1.0 - t) * (1.0 - t)
}

pub fn font(px: i32, weight: i32, face: &str) -> isize {
    unsafe { CreateFontW(-sc(px), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, w(face).as_ptr()) as isize }
}

// ---------- window frame ----------

/// Dark title bar in the bar's colours, rounded corners.
pub fn dark_title(h: HWND) {
    unsafe {
        let set = |attr: u32, v: i32| { DwmSetWindowAttribute(h, attr, &v as *const _ as _, 4); };
        set(20, !winrust_common::style::style().light() as i32); // immersive dark mode, except on the light style
        set(33, if winrust_common::style::style().square() { 1 } else { 2 }); // round corners, square in the terminal and tiling styles
        set(35, pal().bg as i32); // caption
        set(36, pal().text as i32); // caption text
        set(34, pal().line as i32); // border
    }
}

/// Dark context menus / scrollbars for the whole process (uxtheme's unnamed exports 135 and 136). Missing = stays light.
pub fn dark_mode() {
    unsafe {
        let m = LoadLibraryW(w("uxtheme.dll").as_ptr());
        if m.is_null() { return; }
        if let Some(f) = GetProcAddress(m, 135usize as *const u8) { std::mem::transmute::<_, extern "system" fn(i32) -> i32>(f)(if winrust_common::style::style().light() { 3 } else { 2 }); } // SetPreferredAppMode: ForceLight on the light style, else ForceDark (#547)
        if let Some(f) = GetProcAddress(m, 136usize as *const u8) { std::mem::transmute::<_, extern "system" fn()>(f)(); } // FlushMenuThemes
    }
}

/// The WinRust style changed (the topbar's broadcast): the lists take the new colours and font, everything repaints.
pub unsafe fn restyle(h: HWND) {
    unsafe extern "system" fn each(c: HWND, _: LPARAM) -> i32 {
        let mut cls = [0u16; 32];
        let n = GetClassNameW(c, cls.as_mut_ptr(), 32).max(0) as usize;
        if String::from_utf16_lossy(&cls[..n]) == "SysListView32" {
            style_list(c);
        }
        1
    }
    let old_brush = BRUSH.replace(0);
    if old_brush != 0 { DeleteObject(old_brush as HGDIOBJ); }
    let (a, b) = FONTS.replace((0, 0)); // keep old fonts alive until the controls switch to their replacements
    let (list, glist, edit) = ST.with_borrow(|s| (s.main_list, s.glist, s.edit));
    if list.is_null() { EnumChildWindows(h, Some(each), 0); } // Recycle Bin owns its controls
    else {
        style_browser_list(list, edit);
        if !glist.is_null() {
            style_browser_list(glist, edit);
            // a new style or DPI changes the row height (and the border's colour): re-fit the date group boxes
            resize_group_images();
            if ST.with_borrow(|s| s.grouped_icons) { thumb_spacing(glist); fit_group_metrics(glist); InvalidateRect(glist, ptr::null(), 0); }
        }
    }
    for f in [a, b].into_iter().filter(|&f| f != 0) {
        DeleteObject(f as HGDIOBJ);
    }
    dark_title(h);
    dark_mode();
    // the window class was registered with the old background brush (shows while a pane resizes)
    let old = SetClassLongPtrW(h, GCLP_HBRBACKGROUND, CreateSolidBrush(pal().bg) as isize);
    DeleteObject(old as HGDIOBJ);
    RedrawWindow(h, ptr::null(), ptr::null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME);
}

/// Dark list: themed scrollbars and header, own colours and font, taller rows.
pub fn style_list(list: HWND) {
    style_list_with_font(list, font(14, 400, ui_face()));
}

pub fn style_browser_list(list: HWND, edit: HWND) {
    let (body, _) = list_fonts();
    style_list_with_font(list, body);
    unsafe { SendMessageW(edit, WM_SETFONT, body as usize, 1); }
}

fn style_list_with_font(list: HWND, body: isize) {
    unsafe {
        let light = winrust_common::style::style().light(); // the dark scrollbar theme on a light list was #547
        SetWindowTheme(list, w(if light { "Explorer" } else { "DarkMode_Explorer" }).as_ptr(), ptr::null());
        let hdr = SendMessageW(list, LVM_GETHEADER, 0, 0) as HWND;
        SetWindowTheme(hdr, w(if light { "ItemsView" } else { "DarkMode_ItemsView" }).as_ptr(), ptr::null());
        for (m, c) in [(LVM_SETBKCOLOR, listbg()), (LVM_SETTEXTBKCOLOR, listbg()), (LVM_SETTEXTCOLOR, pal().text)] { SendMessageW(list, m, 0, c as isize); }
        SendMessageW(list, WM_SETFONT, body as usize, 1);
        row_height(list, SendMessageW(list, LVM_GETVIEW, 0, 0) == LV_VIEW_DETAILS as isize);
        SetWindowSubclass(list, Some(list_sub), 1, 0); // paints the column header (the theme alone leaves it dim)
    }
}

pub const ROW_H: i32 = 36;

/// Details rows get ROW_H tall through an empty 1 px wide state image list (a row is as tall as its tallest image).
/// The thumbnail view instead gets icon cells sized by `thumb_spacing`, which always leaves room for two lines.
pub fn row_height(list: HWND, on: bool) {
    unsafe {
        let il = if on { ImageList_Create(1, sc(ROW_H), ILC_COLOR32, 1, 1) as isize } else { 0 };
        let old = SendMessageW(list, LVM_SETIMAGELIST, LVSIL_STATE as usize, il);
        if old != 0 { ImageList_Destroy(old as _); }
        if !on && !desk() { thumb_spacing(list); }
    }
}

/// Room per thumbnail across: the picture plus a margin, never narrower than a short name needs.
fn thumb_cell_w() -> i32 { (thumb() + sc(24)).max(sc(88)) }

/// Thumbnail cells of the grouped icon view: thumb() px for the picture plus `GROUP_HEAD_PAD` blank pixels above it
/// for the date heading, and room for two lines of the list's current font, at any DPI.
/// Labels are built on demand by `thumb_label` and cut to two lines, so the list never draws a selected item's
/// label over the row below.
pub(crate) unsafe fn thumb_spacing(list: HWND) {
    let cx = thumb_cell_w();
    let dc = GetDC(list);
    let old = SelectObject(dc, SendMessageW(list, WM_GETFONT, 0, 0) as HGDIOBJ);
    let mut tm: TEXTMETRICW = std::mem::zeroed();
    GetTextMetricsW(dc, &mut tm);
    SelectObject(dc, old);
    ReleaseDC(list, dc);
    let line_h = (tm.tmHeight + tm.tmExternalLeading).max(1);
    ST.with(|c| {
        if let Ok(mut st) = c.try_borrow_mut() {
            // labels are refilled lazily when the list asks for a visible item; empty = not built yet
            let n = st.rows.len();
            st.labels.clear();
            st.labels.resize(n, String::new());
        }
    });
    // the grouped icon view's pictures carry extra top padding for its date heading rows
    let pad = if ST.with(|c| c.try_borrow().is_ok_and(|st| st.glist == list)) { sc(GROUP_HEAD_PAD) } else { 0 };
    let cy = thumb() + pad + line_h * 2 + sc(6);
    let want = ((cy as isize) << 16) | cx as isize;
    if put(list, LVM_GETITEMSPACING, 0, 0) != want { put(list, LVM_SETICONSPACING, 0, want); }
}

/// Label under a thumbnail: `name` wrapped to at most two lines of the list font, with a trailing ellipsis when it
/// does not fit. Called for visible items only.
pub(crate) unsafe fn thumb_label(list: HWND, name: &str) -> String {
    let cx = thumb_cell_w();
    let dc = GetDC(list);
    let old = SelectObject(dc, SendMessageW(list, WM_GETFONT, 0, 0) as HGDIOBJ);
    let mut tm: TEXTMETRICW = std::mem::zeroed();
    GetTextMetricsW(dc, &mut tm);
    let line_h = (tm.tmHeight + tm.tmExternalLeading).max(1);
    let (label, _) = fit_label(dc, name, cx - 4, line_h);
    SelectObject(dc, old);
    ReleaseDC(list, dc);
    label
}

/// Rows `s` takes at `width`, wrapped by the list's own rule (DrawText with DT_WORDBREAK). DrawText does not split a
/// word with no break in it: `label_width` tells whether such a line overflows the cell.
unsafe fn label_lines(dc: HDC, s: &str, width: i32, line_h: i32) -> i32 {
    let mut r = RECT { left: 0, top: 0, right: width.max(1), bottom: 0 };
    DrawTextW(dc, w(s).as_ptr(), -1, &mut r, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
    ((r.bottom - r.top + line_h / 2) / line_h).max(1)
}

/// Width `s` takes on a single line.
unsafe fn label_width(dc: HDC, s: &str) -> i32 {
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    DrawTextW(dc, w(s).as_ptr(), -1, &mut r, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
    r.right - r.left
}

/// Longest prefix of `chars` whose width fits `width` (binary search: a prefix is never wider than a longer one).
unsafe fn fit_prefix(dc: HDC, chars: &[char], width: i32, ellipsis: bool) -> usize {
    let build = |k: usize| { let mut t: String = chars[..k].iter().collect(); if ellipsis { t.push('…'); } t };
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if label_width(dc, &build(mid)) <= width { lo = mid; } else { hi = mid - 1; }
    }
    lo
}

/// `(label under the thumbnail, takes two lines)`: `s` itself while it wraps into at most two lines, else its longest
/// prefix that still fits with a trailing ellipsis. A single word wider than the cell is split over two lines with a
/// hard line break (the list breaks only at spaces), with an ellipsis when even two lines are not enough.
unsafe fn fit_label(dc: HDC, s: &str, width: i32, line_h: i32) -> (String, bool) {
    let n = label_lines(dc, s, width, line_h);
    if n == 1 {
        if label_width(dc, s) <= width { return (s.to_string(), false); }
        let chars: Vec<char> = s.chars().collect();
        let k = fit_prefix(dc, &chars, width, false);
        let rest = &chars[k..];
        let mut t: String = chars[..k].iter().collect();
        t.push('\n');
        if label_width(dc, &rest.iter().collect::<String>()) <= width {
            t.extend(rest);
        } else {
            let k2 = fit_prefix(dc, rest, width, true);
            t.extend(&rest[..k2]);
            t.push('…');
        }
        return (t, true);
    }
    if n <= 2 { return (s.to_string(), true); }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let mut t: String = chars[..mid].iter().collect();
        t.push('…');
        if label_lines(dc, &t, width, line_h) <= 2 { lo = mid; } else { hi = mid - 1; }
    }
    let mut t: String = chars[..lo].iter().collect();
    t.push('…');
    (t, true)
}

thread_local! {
    static ROWHOT: Cell<isize> = const { Cell::new(-1) }; // list row under the pointer
    static HDRHOT: Cell<isize> = const { Cell::new(-1) }; // date heading under the pointer in the grouped icon view
    static HDR_H: Cell<i32> = const { Cell::new(0) }; // height of a system group heading band, learned from the layout
    static FONTS: Cell<(isize, isize)> = const { Cell::new((0, 0)) }; // (name, details) fonts of the list rows
    static EDIT_ROW: Cell<isize> = const { Cell::new(-1) }; // row currently being renamed inline
    static EDIT_RECT: Cell<RECT> = const { Cell::new(RECT { left: 0, top: 0, right: 0, bottom: 0 }) }; // clamped rect for the rename EDIT control
}

/// UTF-16 code-unit length of the stem to pre-select on rename (keeps file extensions unselected).
pub(crate) fn stem_utf16_len(name: &str, is_dir: bool) -> usize {
    if is_dir { return name.encode_utf16().count(); }
    match name.rfind('.') {
        Some(dot) if dot > 0 => name[..dot].encode_utf16().count(),
        _ => name.encode_utf16().count(),
    }
}

/// True when `name` cannot be a file name: \ / : * ? " < > | or a control character (a rename to it is refused with an explanation, #683).
pub(crate) fn has_invalid_name_chars(name: &str) -> bool {
    name.chars().any(|c| c.is_control() || matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
}

/// Preselect only the name stem of the label being renamed; the list view sets its own selection after
/// LVN_BEGINLABELEDIT returns, so post EM_SETSEL instead of sending it now (#682).
pub(crate) unsafe fn select_rename_stem(edit: HWND, is_dir: bool, name: &str) {
    PostMessageW(edit, EM_SETSEL, 0, stem_utf16_len(name, is_dir) as isize);
}

/// Aligns and styles the native SysListView32 rename EDIT control to match list_draw's custom row layout.
pub unsafe fn begin_rename(list: HWND, edit: HWND, item: usize, is_dir: bool, name: &str) {
    let (drives, thumbs) = ST.with(|c| c.try_borrow().map_or((false, true), |s| (this_pc(&s.dir) && !searching(), s.thumbs)));
    if thumbs && !drives {
        // the thumbnail view hands the list a shortened label: once the list has filled the box, put the whole name back
        let full = Box::into_raw(Box::new((w(name), stem_utf16_len(name, is_dir))));
        PostMessageW(edit, WM_LABEL_FULL, 0, full as isize);
        return;
    }
    PostMessageW(edit, EM_SETSEL, 0, stem_utf16_len(name, is_dir) as isize);
    let mut r = RECT { left: LVIR_BOUNDS as i32, ..std::mem::zeroed() };
    if SendMessageW(list, LVM_GETITEMRECT, item, &mut r as *mut _ as isize) == 0 { return; }
    let cw0 = SendMessageW(list, LVM_GETCOLUMNWIDTH, 0, 0) as i32;
    let himl = SendMessageW(list, LVM_GETIMAGELIST, LVSIL_SMALL as usize, 0);
    let (mut iw, mut ih) = (0, 0);
    ImageList_GetIconSize(himl as _, &mut iw, &mut ih);
    let left = r.left + sc(16) + iw + sc(12);
    let right = (r.left + cw0 - sc(12)).max(left + sc(48));
    let eh = sc(20).min((r.bottom - r.top - sc(8)).max(sc(16)));
    let top = (r.top + r.bottom - eh) / 2;
    let er = rc(left, top, right, top + eh);
    EDIT_ROW.set(item as isize);
    EDIT_RECT.set(er);
    SendMessageW(edit, WM_SETFONT, list_fonts().0 as usize, 1);
    let style = GetWindowLongPtrW(edit, GWL_STYLE);
    SetWindowLongPtrW(edit, GWL_STYLE, style & !(WS_BORDER as isize));
    SetWindowPos(edit, ptr::null_mut(), er.left, er.top, er.right - er.left, er.bottom - er.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    redraw_row(list, item as isize);
}

/// Prevents SysListView32 from shrinking or shifting the rename EDIT control while typing.
pub unsafe fn clamp_rename_pos(lp: LPARAM) {
    if EDIT_ROW.get() < 0 { return; }
    let wp = &mut *(lp as *mut WINDOWPOS);
    if (wp.flags & SWP_HIDEWINDOW) != 0 { return; }
    let r = EDIT_RECT.get();
    wp.x = r.left;
    wp.y = r.top;
    wp.cx = r.right - r.left;
    wp.cy = r.bottom - r.top;
}

/// Clears inline rename state and repaints the row when editing ends or cancels.
pub unsafe fn end_rename(list: HWND) {
    let prev = EDIT_ROW.replace(-1);
    if prev >= 0 { redraw_row(list, prev); }
}

fn list_fonts() -> (isize, isize) {
    if FONTS.get().0 == 0 { FONTS.set((font(14, 400, ui_face()), font(13, 400, ui_face()))); }
    FONTS.get()
}

/// "Today, 09:48" / "Yesterday, 21:50" for recent files, the plain date otherwise.
pub(crate) fn friendly_date(ft: u64) -> String {
    let s = date_text(ft);
    let mut now: windows_sys::Win32::Foundation::FILETIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime(&mut now) };
    let now = (now.dwHighDateTime as u64) << 32 | now.dwLowDateTime as u64;
    let (today, yest) = (date_text(now), date_text(now.saturating_sub(864_000_000_000))); // 24 h in 100 ns ticks
    match s.get(..10) {
        Some(d) if s.len() >= 16 && today.get(..10) == Some(d) => tf!("Сегодня, {}", "Today, {}", ja: "今日 {}", pt: "Hoje, {}", zh: "今天 {}", es: "Hoy, {}", de: "Heute, {}", fr: "Aujourd’hui, {}", tr: "Bugün, {}", tw: "今天 {}", &s[11..]),
        Some(d) if s.len() >= 16 && yest.get(..10) == Some(d) => tf!("Вчера, {}", "Yesterday, {}", ja: "昨日 {}", pt: "Ontem, {}", zh: "昨天 {}", es: "Ayer, {}", de: "Gestern, {}", fr: "Hier, {}", tr: "Dün, {}", tw: "昨天 {}", &s[11..]),
        _ => s,
    }
}

/// "3 items" with the right plural: the status line counts rows and the selection.
fn items_text(k: usize) -> String {
    match lang!() {
        Lang::Ru => match (k % 10, k % 100) {
            (1, x) if x != 11 => format!("{k} объект"),
            (2..=4, x) if !(12..=14).contains(&x) => format!("{k} объекта"),
            _ => format!("{k} объектов"),
        },
        Lang::Ja => format!("{k} 個の項目"),
        Lang::Pt => format!("{k} ite{}", if k == 1 { "m" } else { "ns" }),
        Lang::Zh => format!("{k} 个项目"),
        Lang::ZhTw => format!("{k} 個項目"),
        Lang::Tr => format!("{k} öğe"),
        Lang::Ko => format!("{k}개 항목"),
        Lang::Fr => format!("{k} élément{}", if k == 1 { "" } else { "s" }),
        Lang::De => format!("{k} Element{}", if k == 1 { "" } else { "e" }),
        Lang::Es => format!("{k} elemento{}", if k == 1 { "" } else { "s" }),
        Lang::En | Lang::Cs => format!("{k} item{}", if k == 1 { "" } else { "s" }),
    }
}

/// The details rows, painted by hand (NM_CUSTOMDRAW of the list): a rounded accent pill with a marker for the selection,
/// a soft one under the pointer, the name bright and the rest dimmed. The thumbnail view keeps the list's own drawing.
pub unsafe fn list_draw(lp: LPARAM) -> LRESULT {
    let cd = &*(lp as *const NMLVCUSTOMDRAW);
    let list = cd.nmcd.hdr.hwndFrom;
    let (drives, thumbs, grouped_icons) = ST.with(|c| c.try_borrow().map_or((false, true, false), |s| (this_pc(&s.dir) && !searching(), s.thumbs, s.grouped_icons && s.glist == list)));
    if grouped_icons { return grouped_icons_draw(lp); } // the system list's date headings, repainted like the details ones
    if thumbs && !drives { return CDRF_DODEFAULT as isize; }
    let dc = cd.nmcd.hdc;
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(list, &mut cr);
    match cd.nmcd.dwDrawStage {
        CDDS_PREPAINT => (CDRF_NOTIFYITEMDRAW | CDRF_NOTIFYPOSTPAINT) as isize,
        CDDS_POSTPAINT => {
            if SendMessageW(list, LVM_GETITEMCOUNT, 0, 0) == 0 {
                // an empty folder says so instead of showing a blank list
                let (f_big, f_txt) = (font(40, 400, winrust_common::style::icon_face()) as HFONT, font(14, 400, ui_face()) as HFONT);
                SetBkMode(dc, TRANSPARENT as i32);
                let mid = cr.bottom / 3;
                let of = SelectObject(dc, f_big);
                text(dc, "\u{E8B7}", rc(0, mid - sc(40), cr.right, mid + sc(10)), mix(listbg(), pal().dim, 0.5), DT_CENTER);
                SelectObject(dc, f_txt);
                let msg = if SEARCHING.with_borrow(|s| s.is_some()) { t!("Ничего не найдено", "Nothing found", ja: "何も見つかりません", pt: "Nada encontrado", zh: "未找到任何内容", es: "No se encontró nada", de: "Nichts gefunden", fr: "Aucun résultat", tr: "Bir şey bulunamadı", tw: "找不到任何項目", ko: "검색 결과가 없습니다") } else { t!("Эта папка пуста", "This folder is empty", ja: "このフォルダーは空です", pt: "Esta pasta está vazia", zh: "此文件夹为空", es: "Esta carpeta está vacía", de: "Dieser Ordner ist leer", fr: "Ce dossier est vide", tr: "Bu klasör boş", tw: "此資料夾是空的", ko: "이 폴더는 비어 있습니다") };
                text(dc, msg, rc(0, mid + sc(14), cr.right, mid + sc(40)), pal().dim, DT_CENTER);
                SelectObject(dc, of);
                DeleteObject(f_big);
                DeleteObject(f_txt);
            }
            CDRF_DODEFAULT as isize
        }
        CDDS_ITEMPREPAINT => {
            let i = cd.nmcd.dwItemSpec;
            let row = ST.with(|c| {
                let st = c.try_borrow().ok()?;
                let r = st.rows.get(i)?;
                let fetch = (r.icon < 0 && !r.hdr).then(|| (st.dir.clone(), r.name.clone(), r.dir));
                Some((r.name.clone(), r.dir, r.time, r.size, r.icon, r.hdr, r.grp, fetch))
            });
            let Some((name, is_dir, time, size, mut icon, hdr, grp, fetch)) = row else { return CDRF_DODEFAULT as isize };
            if let Some((dir, fname, fdir)) = fetch {
                icon = icon_of(&dir.join(&fname), fdir);
                store_row_icon(&dir, i, &fname, fdir, icon);
            }
            let clip = if hdr || !clipcue::any() { clipcue::NONE } else { clipcue::state(&ST.with_borrow(|st| st.dir.join(&name))) };
            let mut r = RECT { left: LVIR_BOUNDS as i32, ..std::mem::zeroed() };
            SendMessageW(list, LVM_GETITEMRECT, i, &mut r as *mut _ as isize);
            let row_r = rc(0, r.top, cr.right, r.bottom);
            let b = CreateSolidBrush(listbg());
            FillRect(dc, &row_r, b);
            DeleteObject(b);
            if hdr {
                // a date heading: a chevron (folded / unfolded) and its name in the accent colour, never highlighted
                let folded = ST.with_borrow(|st| (st.collapsed >> (grp.clamp(0, 7) as u8)) & 1 != 0);
                draw_group_heading(dc, rc(r.left, r.top, cr.right, r.bottom), &name[1..], folded, ROWHOT.get() == i as isize);
                return CDRF_SKIPDEFAULT as isize;
            }
            let sel = SendMessageW(list, LVM_GETITEMSTATE, i, (LVIS_SELECTED | LVIS_DROPHILITED) as isize) as u32 & (LVIS_SELECTED | LVIS_DROPHILITED) != 0; // or a drag is over it
            let hot = ROWHOT.get() == i as isize;
            let focus = GetFocus() == list;
            let pill = rc(sc(6), r.top + sc(2), cr.right - sc(6), r.bottom - sc(2));
            let bg = match (sel, focus) {
                (true, true) => mix(listbg(), pal().accent, if hot { 0.26 } else { 0.20 }),
                (true, false) => mix(listbg(), pal().text, 0.10),
                _ if hot => mix(listbg(), pal().text, 0.055),
                _ => listbg(),
            };
            if clip == clipcue::COPY {
                // a copied file waiting to be pasted: a thin accent outline round the row
                fill(dc, pill, mix(listbg(), pal().accent, 0.55), sc(10));
                fill(dc, rc(pill.left + 1, pill.top + 1, pill.right - 1, pill.bottom - 1), bg, sc(10) - 2);
            } else if bg != listbg() { fill(dc, pill, bg, sc(10)); }
            if sel { fill(dc, rc(pill.left, pill.top + sc(8), pill.left + sc(3), pill.bottom - sc(8)), if focus { pal().accent } else { pal().dim }, sc(3)); }
            // columns from the header widths (left of the row = minus the horizontal scroll)
            let cw: Vec<i32> = (0..4).map(|k| SendMessageW(list, LVM_GETCOLUMNWIDTH, k, 0) as i32).collect();
            let x: Vec<i32> = (0..4).map(|k| r.left + cw[..k].iter().sum::<i32>()).collect();
            let himl = SendMessageW(list, LVM_GETIMAGELIST, LVSIL_SMALL as usize, 0);
            let (mut iw, mut ih) = (0, 0);
            ImageList_GetIconSize(himl as _, &mut iw, &mut ih);
            if icon >= 0 && clip == clipcue::CUT { draw_dimmed(himl, icon, dc, x[0] + sc(16), (r.top + r.bottom - ih) / 2, iw, ih); } // a cut file waits half-faded, like in Explorer
            else if icon >= 0 { ImageList_Draw(himl as _, icon, dc, x[0] + sc(16), (r.top + r.bottom - ih) / 2, ILD_TRANSPARENT); }
            let (f_name, f_det) = list_fonts();
            SetBkMode(dc, TRANSPARENT as i32);
            let of = SelectObject(dc, f_name as HFONT);
            let p = Path::new(&name);
            let hit_of_search = p.is_absolute(); // search hits are absolute paths: show the name, and where it lies in the type column
            let shown = if drives { drive_text(&name, 0) } else if hit_of_search { p.file_name().map_or(name.clone(), |n| n.to_string_lossy().into_owned()) } else { name.clone() };
            if EDIT_ROW.get() == i as isize {
                let er = EDIT_RECT.get();
                let frame = rc(er.left - sc(5), er.top - sc(3), er.right + sc(5), er.bottom + sc(3));
                fill(dc, frame, pal().line, sc(5));
                fill(dc, rc(frame.left + 1, frame.top + 1, frame.right - 1, frame.bottom - 1), self::pill(), sc(4));
                fill(dc, rc(frame.left + 1, frame.bottom - sc(2), frame.right - 1, frame.bottom), pal().accent, sc(2));
            } else {
                text(dc, &shown, rc(x[0] + sc(16) + iw + sc(12), r.top, x[1] - sc(8), r.bottom), pal().text, DT_LEFT);
            }
            SelectObject(dc, f_det as HFONT);
            let dim = if sel { mix(pal().dim, pal().text, 0.45) } else { pal().dim };
            let details = if drives { drive_text(&name, 1) } else { friendly_date(time) };
            text(dc, &details, rc(x[1] + sc(10), r.top, x[2] - sc(8), r.bottom), dim, DT_LEFT);
            let kind = if drives { drive_text(&name, 2) } else if hit_of_search { p.parent().map_or(String::new(), |d| d.to_string_lossy().into_owned()) } else { type_text(&name, is_dir) };
            text(dc, &kind, rc(x[2] + sc(10), r.top, x[3] - sc(8), r.bottom), dim, DT_LEFT | DT_PATH_ELLIPSIS);
            if drives || !is_dir {
                let capacity = if drives { drive_text(&name, 3) } else { size_text(size) };
                text(dc, &capacity, rc(x[3], r.top, x[3] + cw[3] - sc(14), r.bottom), dim, DT_RIGHT);
            }
            SelectObject(dc, of);
            CDRF_SKIPDEFAULT as isize
        }
        _ => CDRF_DODEFAULT as isize,
    }
}

/// The grouped view's pictures are padded by a DPI-scaled amount, so its image list follows the DPI. Resizing drops
/// every picture: the rows are marked to be asked for again.
unsafe fn resize_group_images() {
    let himl = ST.with_borrow(|s| s.ghiml);
    let (mut cx, mut cy) = (0, 0);
    if himl == 0 || ImageList_GetIconSize(himl as _, &mut cx, &mut cy) == 0 || (cx, cy) == (thumb(), thumb() + sc(GROUP_HEAD_PAD)) { return; }
    ImageList_SetIconSize(himl as _, thumb(), thumb() + sc(GROUP_HEAD_PAD));
    reset_thumbs();
    ST.with_borrow_mut(|s| s.rows.iter_mut().for_each(|r| r.thumb = -2));
}

/// Sizes the native group boxes so a heading row is one ROW_H tall in every state, folded or not, like the details
/// view's rows. The control's heading band is shorter than ROW_H; the difference is added as a blank bottom border
/// (`LVM_SETGROUPMETRICS`), which is the one group height knob the list view offers. It applies to every group, so an
/// unfolded group simply gets that much blank space under its last row; the border draws no line.
pub(crate) unsafe fn fit_group_metrics(list: HWND) {
    let mut band = 0;
    for b in 0..8usize {
        let mut g: LVGROUP = std::mem::zeroed();
        g.cbSize = size_of::<LVGROUP>() as u32;
        g.mask = LVGF_ITEMS;
        g.iGroupId = b as i32 + 1;
        if SendMessageW(list, LVM_GETGROUPINFO, b + 1, &mut g as *mut _ as isize) < 0 || g.cItems == 0 { continue; }
        let mut r: RECT = std::mem::zeroed();
        if SendMessageW(list, LVM_GETGROUPRECT, b + 1, &mut r as *mut _ as isize) == 0 { continue; }
        let mut ir = RECT { left: LVIR_BOUNDS as i32, ..std::mem::zeroed() };
        if SendMessageW(list, LVM_GETITEMRECT, g.iFirstItem as usize, &mut ir as *mut _ as isize) != 0 && ir.top > r.top {
            band = ir.top - r.top;
            break;
        }
    }
    if band <= 0 { band = HDR_H.get(); }
    if band <= 0 { return; }
    HDR_H.set(band);
    let bg = listbg();
    let mut gm: LVGROUPMETRICS = std::mem::zeroed();
    gm.cbSize = size_of::<LVGROUPMETRICS>() as u32;
    gm.mask = LVGMF_BORDERSIZE | LVGMF_BORDERCOLOR;
    gm.Bottom = (sc(ROW_H) - band).max(0) as u32;
    (gm.crLeft, gm.crTop, gm.crRight, gm.crBottom) = (bg, bg, bg, bg);
    SendMessageW(list, LVM_SETGROUPMETRICS, 0, &gm as *const _ as isize);
}

/// The grouped icon view is the system list view with real groups; its date headings sit in a band at the top of each
/// group. Returns each present heading as (bucket, heading row rect, folded), reading the real layout from the list.
/// After `fit_group_metrics` every group, folded or not, is at least one ROW_H tall, so every heading row is ROW_H
/// tall too (never past the next heading or the bottom of the view).
unsafe fn icon_heading_bands(list: HWND) -> Vec<(usize, RECT, bool)> {
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(list, &mut cr);
    let mut header_h = HDR_H.get();
    let fallback = if header_h > 0 { header_h } else { sc(26) };
    let mut found: Vec<(usize, i32, bool, i32)> = Vec::new(); // bucket, top, folded, band bottom
    for b in 0..8usize {
        let mut g: LVGROUP = std::mem::zeroed();
        g.cbSize = size_of::<LVGROUP>() as u32;
        g.mask = LVGF_STATE | LVGF_ITEMS;
        g.stateMask = LVGS_COLLAPSED;
        g.iGroupId = b as i32 + 1;
        if SendMessageW(list, LVM_GETGROUPINFO, b + 1, &mut g as *mut _ as isize) < 0 { continue; }
        let mut r: RECT = std::mem::zeroed();
        if SendMessageW(list, LVM_GETGROUPRECT, b + 1, &mut r as *mut _ as isize) == 0 { continue; }
        let folded = g.state & LVGS_COLLAPSED != 0;
        let mut item_top = None;
        if !folded && g.cItems > 0 {
            // an unfolded group's first item sits right under its heading: the gap is the heading band
            let mut ir = RECT { left: LVIR_BOUNDS as i32, ..std::mem::zeroed() };
            if SendMessageW(list, LVM_GETITEMRECT, g.iFirstItem as usize, &mut ir as *mut _ as isize) != 0 && ir.bottom > ir.top && ir.top > r.top {
                item_top = Some(ir.top);
                header_h = ir.top - r.top;
            }
        }
        let bottom = item_top.unwrap_or(r.top + fallback);
        if bottom > r.top { found.push((b, r.top, folded, bottom)); }
    }
    if header_h <= 0 { header_h = sc(26); }
    HDR_H.set(header_h);
    heading_rows(found, cr.right, cr.bottom, sc(ROW_H))
}

/// Builds the heading rows from the groups' boxes: `found` holds (bucket, group top, folded, band bottom) in any order.
/// Each row starts at its group's top and is one `row_h` tall, clamped by the next group and the view's bottom.
fn heading_rows(mut found: Vec<(usize, i32, bool, i32)>, right: i32, client_bottom: i32, row_h: i32) -> Vec<(usize, RECT, bool)> {
    found.sort_by_key(|f| f.1);
    let mut out = Vec::with_capacity(found.len());
    for i in 0..found.len() {
        let (b, top, folded, natural) = found[i];
        let limit = found.get(i + 1).map_or(client_bottom, |n| n.1).min(client_bottom);
        let bottom = (top + row_h).min(limit).max(natural.min(limit));
        if bottom > top { out.push((b, rc(0, top, right, bottom), folded)); }
    }
    out
}

/// Bucket of the date heading at client point (x, y) of the grouped icon list, if any.
unsafe fn heading_at(list: HWND, x: i32, y: i32) -> Option<usize> {
    icon_heading_bands(list).into_iter().find(|(_, band, _)| y >= band.top && y < band.bottom && x < band.right).map(|(b, _, _)| b)
}

/// Paints a date heading in one style for both views: a chevron (folded / unfolded), the title in the accent colour,
/// a hairline underneath and the soft hover tint; the chevron and title sit exactly like the details view's rows.
unsafe fn draw_group_heading(dc: HDC, area: RECT, title: &str, folded: bool, hot: bool) {
    let bg = listbg();
    let b = CreateSolidBrush(bg);
    FillRect(dc, &area, b);
    DeleteObject(b);
    if hot { fill(dc, area, mix(bg, pal().text, 0.055), 0); }
    SetBkMode(dc, TRANSPARENT as i32);
    let x0 = area.left + sc(14);
    let glyph = font(11, 400, winrust_common::style::icon_face()) as HFONT;
    let ofg = SelectObject(dc, glyph);
    text(dc, if folded { "\u{E76C}" } else { "\u{E70D}" }, rc(x0, area.top + sc(7), x0 + sc(18), area.bottom), pal().dim, DT_LEFT);
    SelectObject(dc, ofg);
    DeleteObject(glyph);
    let of = SelectObject(dc, list_fonts().0 as HFONT);
    text(dc, title, rc(x0 + sc(20), area.top + sc(8), area.right, area.bottom), pal().accent, DT_LEFT);
    SelectObject(dc, of);
    fill(dc, rc(area.left + sc(16), area.bottom - 1, area.right - sc(16), area.bottom), pal().line, 0);
}

/// Custom draw of the grouped icon list: the list paints groups and items; its date headings are painted over in the
/// same style as the details view's heading rows once the list is done.
unsafe fn grouped_icons_draw(lp: LPARAM) -> LRESULT {
    let cd = &*(lp as *const NMLVCUSTOMDRAW);
    match cd.nmcd.dwDrawStage {
        CDDS_PREPAINT => CDRF_NOTIFYPOSTPAINT as isize,
        CDDS_POSTPAINT => {
            let (list, dc) = (cd.nmcd.hdr.hwndFrom, cd.nmcd.hdc);
            let hot = HDRHOT.get();
            for (b, band, folded) in icon_heading_bands(list) {
                draw_group_heading(dc, band, bucket_name(b), folded, hot == b as isize);
            }
            CDRF_DODEFAULT as isize
        }
        _ => CDRF_DODEFAULT as isize,
    }
}

/// An image-list icon at about 45 % strength over what is already painted (the row's background).
unsafe fn draw_dimmed(himl: isize, icon: i32, dc: HDC, x: i32, y: i32, w: i32, h: i32) {
    let (mdc, bmp) = (CreateCompatibleDC(dc), CreateCompatibleBitmap(dc, w, h));
    let old = SelectObject(mdc, bmp);
    BitBlt(mdc, 0, 0, w, h, dc, x, y, SRCCOPY);
    ImageList_Draw(himl as _, icon, mdc, 0, 0, ILD_TRANSPARENT);
    let bf = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 115, AlphaFormat: 0 };
    AlphaBlend(dc, x, y, w, h, mdc, 0, 0, w, h, bf);
    SelectObject(mdc, old);
    DeleteObject(bmp);
    DeleteDC(mdc);
}

/// Name column takes what the other three leave, so the list never needs a horizontal scrollbar.
pub unsafe fn fit_columns(list: HWND) {
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(list, &mut cr);
    let rest: i32 = (1..4).map(|k| SendMessageW(list, LVM_GETCOLUMNWIDTH, k, 0) as i32).sum();
    SendMessageW(list, LVM_SETCOLUMNWIDTH, 0, (cr.right - rest).max(sc(200)) as isize);
}

/// This PC shows free and total space where a folder shows date and size.
pub fn drive_columns(list: HWND, drives: bool) {
    let date = t!("Дата изменения", "Date modified", ja: "更新日時", pt: "Data de modificação", zh: "修改日期", es: "Fecha de modificación", de: "Änderungsdatum", fr: "Date de modification", tr: "Değiştirilme tarihi", tw: "修改日期");
    let free = t!("Свободно", "Free space", ja: "空き領域", pt: "Espaço livre", zh: "可用空间");
    let size = t!("Размер", "Size", ja: "サイズ", pt: "Tamanho", zh: "大小", es: "Tamaño", de: "Größe", fr: "Taille", tr: "Boyut", tw: "大小", ko: "크기");
    let cap = t!("Ёмкость", "Capacity", ja: "容量", pt: "Capacidade", zh: "容量");
    for (i, txt) in [(1, if drives { free } else { date }), (3, if drives { cap } else { size })] {
        let mut text = w(txt);
        let col = LVCOLUMNW { mask: LVCF_TEXT, pszText: text.as_mut_ptr(), ..Default::default() };
        put(list, LVM_SETCOLUMNW, i, &col as *const _ as isize);
    }
}

/// The list row under the pointer (-1: none), kept by the list's subclass.
pub fn row_hot() -> isize { ROWHOT.get() }

/// Repaints one row (hover moved on or off it).
unsafe fn redraw_row(list: HWND, i: isize) {
    if i < 0 { return; }
    let mut r = RECT { left: LVIR_BOUNDS as i32, ..std::mem::zeroed() };
    if SendMessageW(list, LVM_GETITEMRECT, i as usize, &mut r as *mut _ as isize) != 0 {
        let mut cr: RECT = std::mem::zeroed();
        GetClientRect(list, &mut cr);
        InvalidateRect(list, &rc(0, r.top, cr.right, r.bottom), 0);
    }
}

/// Column header, drawn by hand: bar colour, white / dim title, a sort arrow on the sorted column. The header reports its
/// custom draw to its parent, the list, so the hook sits on the list.
unsafe extern "system" fn list_sub(h: HWND, m: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if m == WM_CTLCOLOREDIT {
        let dc = wp as HDC;
        SetTextColor(dc, pal().text);
        SetBkColor(dc, pill());
        if BRUSH.get() == 0 { BRUSH.set(CreateSolidBrush(pill()) as isize); }
        return BRUSH.get();
    }
    if m == WM_LBUTTONDOWN || m == WM_LBUTTONDBLCLK || m == WM_LBUTTONUP {
        // grouped icon view: a date heading (chevron, name or the rest of its band) folds its group on one click
        let (x, y) = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
        if ST.with(|c| c.try_borrow().is_ok_and(|st| st.grouped_icons && st.glist == h)) {
            if let Some(b) = heading_at(h, x, y) {
                if m == WM_LBUTTONDOWN { SetFocus(h); toggle_icon_group(h, b); }
                return 0; // the second press of a double click must not fold it back
            }
        }
    }
    if m == WM_MOUSEMOVE {
        // hover row for list_draw
        let mut ht: LVHITTESTINFO = std::mem::zeroed();
        let (mx, my) = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
        ht.pt = POINT { x: mx, y: my };
        let i = SendMessageW(h, LVM_HITTEST, 0, &mut ht as *mut _ as isize);
        let old = ROWHOT.replace(i);
        let mut moved = old != i;
        if moved {
            redraw_row(h, old);
            redraw_row(h, i);
        }
        // date heading under the pointer in the grouped icon view (same soft highlight as the details headings)
        let hb = if ST.with(|c| c.try_borrow().is_ok_and(|st| st.grouped_icons && st.glist == h)) { heading_at(h, mx, my).map_or(-1, |b| b as isize) } else { -1 };
        if HDRHOT.replace(hb) != hb {
            moved = true;
            InvalidateRect(h, ptr::null(), 0);
        }
        if moved {
            let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            TrackMouseEvent(&mut tme);
        }
    } else if m == WM_MOUSELEAVE {
        redraw_row(h, ROWHOT.replace(-1));
        if HDRHOT.replace(-1) != -1 { InvalidateRect(h, ptr::null(), 0); }
    } else if m == WM_SETFOCUS || m == WM_KILLFOCUS {
        InvalidateRect(h, ptr::null(), 0); // the selection is accent-coloured only while the list has the focus
    }
    if m == WM_NOTIFY {
        let nm = &*(lp as *const NMCUSTOMDRAW);
        let hdr = SendMessageW(h, LVM_GETHEADER, 0, 0) as HWND;
        if nm.hdr.hwndFrom == hdr && nm.hdr.code == NM_CUSTOMDRAW {
            return match nm.dwDrawStage {
                CDDS_PREPAINT => {
                    let b = CreateSolidBrush(pal().bg); // the bar behind the columns too
                    FillRect(nm.hdc, &nm.rc, b);
                    DeleteObject(b);
                    CDRF_NOTIFYITEMDRAW as isize
                }
                CDDS_ITEMPREPAINT => {
                    let (dc, r, i) = (nm.hdc, nm.rc, nm.dwItemSpec);
                    let b = CreateSolidBrush(pal().bg);
                    FillRect(dc, &r, b);
                    DeleteObject(b);
                    fill(dc, rc(r.right - 1, r.top + sc(8), r.right, r.bottom - sc(8)), pal().line, 0);
                    let mut buf = [0u16; 128];
                    let mut it: HDITEMW = std::mem::zeroed();
                    it.mask = HDI_TEXT;
                    it.pszText = buf.as_mut_ptr();
                    it.cchTextMax = 128;
                    SendMessageW(hdr, HDM_GETITEMW, i, &mut it as *mut _ as isize);
                    let drives = ST.with(|s| s.try_borrow().is_ok_and(|s| this_pc(&s.dir))) && !searching();
                    let sorted = !drives && SORT_COL.load(Relaxed) == i;
                    let arrow = if !sorted { "" } else if SORT_ASC.load(Relaxed) { "  \u{2191}" } else { "  \u{2193}" };
                    let f = font(13, if sorted { 600 } else { 400 }, ui_face()) as HFONT;
                    let of = SelectObject(dc, f);
                    SetBkMode(dc, TRANSPARENT as i32);
                    let align = if i == 3 { DT_RIGHT } else { DT_LEFT }; // the size column is right-aligned like its numbers
                    text(dc, &format!("{}{arrow}", wstr(buf.as_ptr())), rc(r.left + sc(10), r.top, r.right - sc(12), r.bottom), if sorted { pal().text } else { pal().dim }, align);
                    SelectObject(dc, of);
                    DeleteObject(f);
                    CDRF_SKIPDEFAULT as isize
                }
                _ => 0,
            };
        }
    }
    DefSubclassProc(h, m, wp, lp)
}

// ---------- layout and hit testing ----------

struct Layout { tabs: Vec<RECT>, close: Vec<RECT>, plus: RECT, back: RECT, fwd: RECT, up: RECT, reload: RECT, pill: RECT, search: RECT, view: RECT, more: RECT, cmds: Vec<RECT> }

fn rc(l: i32, t: i32, r: i32, b: i32) -> RECT { RECT { left: l, top: t, right: r, bottom: b } }

fn layout(cw: i32, n: usize) -> Layout {
    let (ty0, ty1) = (sc(8), sc(36));
    let tw = ((cw - sc(12) * 2 - sc(36)) / n.max(1) as i32 - sc(4)).clamp(sc(90), sc(220));
    let tabs: Vec<RECT> = (0..n as i32).map(|i| { let l = sc(12) + i * (tw + sc(4)); rc(l, ty0, l + tw, ty1) }).collect();
    let close = tabs.iter().map(|t| rc(t.right - sc(26), (t.top + t.bottom) / 2 - sc(10), t.right - sc(6), (t.top + t.bottom) / 2 + sc(10))).collect();
    let px = tabs.last().map_or(sc(12), |t| t.right + sc(4));
    let plus = rc(px, ty0 + sc(2), px + sc(26), ty1 - sc(2));
    let (by0, by1, bs) = (sc(44), sc(80), sc(36));
    let btn = |i: i32| rc(sc(12) + i * (bs + sc(4)), by0, sc(12) + i * (bs + sc(4)) + bs, by1);
    let more = rc(cw - sc(12) - bs, by0, cw - sc(12), by1);
    let view = rc(more.left - sc(4) - bs, by0, more.left - sc(4), by1);
    let search = rc(view.left - sc(4) - bs, by0, view.left - sc(4), by1);
    let reload = btn(3);
    // command buttons only while the address pill keeps a usable width
    let drives = ST.with(|s| s.try_borrow().is_ok_and(|s| this_pc(&s.dir)));
    let cmds: Vec<RECT> = if cw >= sc(900) && !drives { (4..9).map(btn).collect() } else { vec![] };
    let pill = rc(cmds.last().unwrap_or(&reload).right + sc(8), by0, search.left - sc(8), by1);
    Layout { tabs, close, plus, back: btn(0), fwd: btn(1), up: btn(2), reload, pill, search, view, more, cmds }
}

fn inside(r: &RECT, x: i32, y: i32) -> bool { x >= r.left && x < r.right && y >= r.top && y < r.bottom }

/// The tab under (x, y), the chrome's client coordinates: files dragged over the tabs go there.
pub unsafe fn tab_at(chrome: HWND, x: i32, y: i32) -> Option<usize> {
    let mut r: RECT = std::mem::zeroed();
    GetClientRect(chrome, &mut r);
    let n = ST.with(|c| c.try_borrow().map_or(1, |s| s.tabs.len()));
    layout(r.right, n).tabs.iter().position(|t| inside(t, x, y))
}

fn hit(l: &Layout, x: i32, y: i32) -> i32 {
    for (i, c) in l.close.iter().enumerate() { if inside(c, x, y) && l.tabs.len() > 1 { return CLOSE + i as i32; } }
    for (i, t) in l.tabs.iter().enumerate() { if inside(t, x, y) { return TAB + i as i32; } }
    for (k, r) in [(BACK, &l.back), (FWD, &l.fwd), (UP, &l.up), (RELOAD, &l.reload), (SEARCH, &l.search), (VIEW, &l.view), (MORE, &l.more), (PLUS, &l.plus)] {
        if inside(r, x, y) { return k; }
    }
    for (i, r) in l.cmds.iter().enumerate() { if inside(r, x, y) { return CMD + i as i32; } }
    NONE
}

/// Puts the address box inside the pill.
pub fn place_edit(chrome: HWND) {
    unsafe {
        let edit = ST.with(|c| c.try_borrow().map_or(ptr::null_mut(), |s| s.edit));
        if edit.is_null() { return; }
        let mut r: RECT = std::mem::zeroed();
        GetClientRect(chrome, &mut r);
        let p = layout(r.right, 1).pill;
        let eh = sc(20);
        MoveWindow(edit, p.left + sc(40), (p.top + p.bottom - eh) / 2, (p.right - p.left - sc(40) - sc(16)).max(0), eh, 1);
        if GetFocus() != edit { ShowWindow(edit, SW_HIDE); } // the path parts are painted instead until the pill is clicked
    }
}

// ---------- painting ----------

/// GDI+ for anti-aliased rounded shapes (started once in main); fill() falls back to plain GDI without it.
pub fn gdiplus_start() {
    use windows_sys::Win32::Graphics::GdiPlus::{GdiplusStartup, GdiplusStartupInput};
    unsafe {
        let (mut tok, mut inp): (usize, GdiplusStartupInput) = (0, std::mem::zeroed());
        inp.GdiplusVersion = 1;
        GdiplusStartup(&mut tok, &inp, ptr::null_mut());
    }
}

/// Fills `r` (right / bottom exclusive) in `c`; `rad` > 0 rounds the corners (rad = corner diameter), anti-aliased.
pub(crate) unsafe fn fill(dc: HDC, r: RECT, c: u32, rad: i32) {
    let rad = if winrust_common::style::style().square() { 0 } else { rad };
    use windows_sys::Win32::Graphics::GdiPlus::*;
    let (wd, ht) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    if wd <= 0.0 || ht <= 0.0 { return; }
    let mut g: *mut GpGraphics = ptr::null_mut();
    if rad <= 0 || GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        let b = CreateSolidBrush(c);
        if rad <= 0 {
            FillRect(dc, &r, b);
        } else {
            let (ob, op) = (SelectObject(dc, b), SelectObject(dc, GetStockObject(NULL_PEN)));
            RoundRect(dc, r.left, r.top, r.right + 1, r.bottom + 1, rad, rad);
            SelectObject(dc, ob);
            SelectObject(dc, op);
        }
        DeleteObject(b);
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf); // pixel i spans [i, i+1): straight edges stay crisp
    let (x, y, d) = (r.left as f32, r.top as f32, (rad as f32).min(wd).min(ht));
    let mut path: *mut GpPath = ptr::null_mut();
    GdipCreatePath(FillModeAlternate, &mut path);
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + wd - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, x + wd - d, y + ht - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, x, y + ht - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    let mut br: *mut GpSolidFill = ptr::null_mut();
    GdipCreateSolidFill(0xFF00_0000 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255), &mut br); // COLORREF -> ARGB
    GdipFillPath(g, br as *mut GpBrush, path);
    GdipDeleteBrush(br as *mut GpBrush);
    GdipDeletePath(path);
    GdipDeleteGraphics(g);
}

pub(crate) unsafe fn text(dc: HDC, s: &str, mut r: RECT, c: u32, flags: u32) {
    SetTextColor(dc, c);
    DrawTextW(dc, w(s).as_ptr(), -1, &mut r, flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
}

/// A rounded highlight that eases in on hover and flashes in the accent colour on click; `base` is what it sits on.
unsafe fn glow(dc: HDC, key: i32, r: RECT, base: u32, to: u32, rad: i32, on: bool) {
    let (t, p) = (hv(key, on), press_t(key));
    if t > 0.01 || p > 0.0 { fill(dc, r, mix(mix(base, to, t), pal().accent, 0.45 * p), rad); }
}

unsafe fn paint_chrome(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let wdc = BeginPaint(hwnd, &mut ps);
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut cr);
    // everything painting needs from the window state, copied out so nothing is borrowed while drawing
    let snap = ST.with(|c| c.try_borrow().ok().map(|s| (s.tabs.iter().map(label).collect::<Vec<_>>(), s.active, s.hist.pos > 0, s.hist.pos + 1 < s.hist.v.len(), s.thumbs, s.edit, s.dir.clone())));
    let Some((labels, active, can_back, can_fwd, thumbs, edit, dir)) = snap else { EndPaint(hwnd, &ps); return };
    BUSY.set(false);
    let (dc, bmp) = (CreateCompatibleDC(wdc), CreateCompatibleBitmap(wdc, cr.right, cr.bottom));
    let old = SelectObject(dc, bmp);
    let bg = CreateSolidBrush(pal().bg);
    FillRect(dc, &cr, bg);
    DeleteObject(bg);
    winrust_common::style::backdrop(dc, cr, sc(100) as f32 / 100.0);
    SetBkMode(dc, TRANSPARENT as i32);
    let l = layout(cr.right, labels.len());
    let hot = HOT.get();
    let (f_txt, f_glyph, f_small) = (font(13, 400, ui_face()) as HFONT, font(16, 400, winrust_common::style::icon_face()) as HFONT, font(12, 400, winrust_common::style::icon_face()) as HFONT);
    let of = SelectObject(dc, f_txt);

    // tabs
    for (i, t) in l.tabs.iter().enumerate() {
        let on = i == active;
        let (th, ta) = (hv(TAB + i as i32, hot == TAB + i as i32 || hot == CLOSE + i as i32), hv(1000 + i as i32, on));
        let p = press_t(TAB + i as i32);
        fill(dc, *t, mix(mix(mix(pal().bg, pal().hover, th), pal().active, ta), pal().accent, 0.35 * p), sc(8));
        if ta > 0.01 { fill(dc, rc(t.left + (t.right - t.left) / 2 - sc(12), t.bottom - sc(3), t.left + (t.right - t.left) / 2 + sc(12), t.bottom), mix(pal().active, pal().accent, ta), sc(3)); }
        SelectObject(dc, f_txt);
        text(dc, &labels[i], rc(t.left + sc(14), t.top, t.right - sc(if labels.len() > 1 { 30 } else { 10 }), t.bottom), mix(pal().dim, pal().text, ta.max(th)), DT_LEFT);
        if labels.len() > 1 && (on || th > 0.05) {
            let c = l.close[i];
            glow(dc, CLOSE + i as i32, c, mix(pal().bg, pal().active, ta), pal().hover, sc(6), hot == CLOSE + i as i32);
            SelectObject(dc, f_small);
            text(dc, "\u{E711}", c, mix(pal().dim, pal().text, if hot == CLOSE + i as i32 { 1.0 } else { 0.4 }), DT_CENTER);
        }
    }
    glow(dc, PLUS, l.plus, pal().bg, pal().hover, sc(6), hot == PLUS);
    SelectObject(dc, f_small);
    text(dc, "\u{E710}", l.plus, pal().dim, DT_CENTER);

    // toolbar buttons
    SelectObject(dc, f_glyph);
    for (k, r, g, enabled) in [(BACK, l.back, "\u{E72B}", can_back), (FWD, l.fwd, "\u{E72A}", can_fwd), (UP, l.up, "\u{E74A}", true), (RELOAD, l.reload, "\u{E72C}", true), (SEARCH, l.search, "\u{E721}", true), (VIEW, l.view, if thumbs { "\u{E8FD}" } else { "\u{E80A}" }, true), (MORE, l.more, "\u{E712}", true)] {
        if enabled { glow(dc, k, r, pal().bg, pal().hover, sc(8), hot == k); }
        text(dc, g, r, if enabled { pal().text } else { off() }, DT_CENTER);
    }

    for (i, r) in l.cmds.iter().enumerate() {
        glow(dc, CMD + i as i32, *r, pal().bg, pal().hover, sc(8), hot == CMD + i as i32);
        text(dc, CMD_GLYPHS[i], *r, pal().text, DT_CENTER);
    }

    // address pill: accent outline while it is being edited
    let focused = !edit.is_null() && GetFocus() == edit;
    let f = hv(2000, focused);
    fill(dc, l.pill, mix(pal().line, pal().accent, f), sc(18));
    fill(dc, rc(l.pill.left + 1, l.pill.top + 1, l.pill.right - 1, l.pill.bottom - 1), pill(), sc(17));
    SelectObject(dc, f_glyph);
    let searching = SEARCHING.with_borrow(|s| s.clone());
    text(dc, if searching.is_some() || asking() { "\u{E721}" } else { "\u{E838}" }, rc(l.pill.left + sc(10), l.pill.top, l.pill.left + sc(38), l.pill.bottom), mix(pal().dim, pal().accent, f), DT_CENTER);
    // not being edited: the path as clickable parts, like Windows 11 Explorer ("C: > Users > me"); the edit box is hidden
    let mut crumbs = vec![];
    if !focused {
        let (x0, x1) = (l.pill.left + sc(40), l.pill.right - sc(12));
        let (t, b) = (l.pill.top + sc(5), l.pill.bottom - sc(5));
        if let Some(q) = &searching {
            SelectObject(dc, f_txt);
            text(dc, &format!("Results for \u{201C}{q}\u{201D}"), rc(x0 + sc(6), l.pill.top, x1, l.pill.bottom), pal().accent, DT_LEFT);
        } else {
            let parts = crumbs_of(&dir);
            let width = |s: &str| { let mut r = rc(0, 0, 0, 0); DrawTextW(dc, w(s).as_ptr(), -1, &mut r, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX); r.right + sc(16) };
            let chev = sc(18);
            SelectObject(dc, f_txt);
            let ws: Vec<i32> = parts.iter().map(|p| width(&p.0)).collect();
            // too long: drop parts from the left; a "..." part then opens the last one dropped
            let mut first = 0;
            while first + 1 < parts.len() && ws[first..].iter().sum::<i32>() + chev * (parts.len() - first) as i32 + width("\u{2026}") > x1 - x0 { first += 1; }
            let mut shown: Vec<(String, PathBuf, i32)> = vec![];
            if first > 0 { shown.push(("\u{2026}".into(), parts[first - 1].1.clone(), width("\u{2026}"))); }
            shown.extend(parts[first..].iter().zip(&ws[first..]).map(|(p, &wd)| (p.0.clone(), p.1.clone(), wd)));
            let mut x = x0;
            let last = shown.len().saturating_sub(1);
            for (i, (label, path, wd)) in shown.into_iter().enumerate() {
                let r = rc(x, t, (x + wd).min(x1), b);
                glow(dc, CRUMB + i as i32, r, pill(), pal().hover, sc(8), hot == CRUMB + i as i32);
                SelectObject(dc, f_txt);
                text(dc, &label, r, if i == last { pal().text } else { mix(pal().dim, pal().text, if hot == CRUMB + i as i32 { 1.0 } else { 0.35 }) }, DT_CENTER);
                crumbs.push((r, path));
                x = r.right;
                if i < last {
                    SelectObject(dc, f_small);
                    text(dc, "\u{E76C}", rc(x, t, x + chev, b), mix(pal().dim, pill(), 0.3), DT_CENTER);
                    x += chev;
                }
            }
        }
    }
    CRUMBS.set(crumbs);

    fill(dc, rc(0, cr.bottom - 1, cr.right, cr.bottom), pal().line, 0); // hairline under the chrome
    BitBlt(wdc, 0, 0, cr.right, cr.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, of);
    for f in [f_txt, f_glyph, f_small] { DeleteObject(f); }
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    if BUSY.get() { SetTimer(hwnd, 4, 16, None); } else { KillTimer(hwnd, 4); }
    EndPaint(hwnd, &ps);
}

/// Item / selection counts and the sort order, along the bottom edge.
pub unsafe fn paint_status(h: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(h, &mut ps);
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(h, &mut cr);
    let strip = rc(0, cr.bottom - sc(STATUS_H), cr.right, cr.bottom);
    let bg = CreateSolidBrush(pal().bg);
    FillRect(dc, &strip, bg);
    DeleteObject(bg);
    winrust_common::style::backdrop(dc, strip, sc(100) as f32 / 100.0);
    fill(dc, rc(0, strip.top, cr.right, strip.top + 1), pal().line, 0); // hairline above the status line
    let snap = ST.with(|c| {
        c.try_borrow().ok().map(|s| {
            // selected count and the total size of the selected files
            let (mut n, mut bytes, mut i) = (0usize, 0u64, -1isize);
            loop {
                i = SendMessageW(s.list, LVM_GETNEXTITEM, i as usize, LVNI_SELECTED as isize);
                let Some(r) = usize::try_from(i).ok().and_then(|i| s.rows.get(i)) else { break };
                if r.hdr { continue; }
                n += 1;
                if !r.dir { bytes += r.size; }
            }
            let total = s.rows.iter().filter(|r| !r.hdr).count() + s.hidden.iter().map(Vec::len).sum::<usize>();
            (total, n, bytes, this_pc(&s.dir) && !searching())
        })
    });
    if let Some((n, sel, bytes, drives)) = snap {
        let selected = |s: usize| tf!("выбрано: {}", "{} selected", ja: "{} 個選択", pt: "{} selecionado(s)", zh: "已选择 {} 项", es: "{} seleccionados", de: "{} ausgewählt", fr: "{} élément(s) sélectionné(s)", tr: "{} seçili", tw: "已選取 {} 個項目", s);
        let left = match (sel, bytes) {
            (0, _) => items_text(n),
            (s, 0) => format!("{}  \u{00B7}  {}", items_text(n), selected(s)),
            (s, b) => format!("{}  \u{00B7}  {}  \u{00B7}  {}", items_text(n), selected(s), size_text(b)),
        };
        let left = crate::jobs::status_text().unwrap_or(left); // a copy, packing or unpacking in progress
        let by = [
            t!("Имя", "Name", ja: "名前", pt: "Nome", zh: "名称", es: "Nombre", fr: "Nom", tr: "Ad", tw: "名稱", ko: "이름"),
            t!("Дата", "Date", ja: "日付", pt: "Data", zh: "日期", es: "Fecha", de: "Datum", tr: "Tarih", tw: "日期", ko: "날짜"),
            t!("Тип", "Type", ja: "種類", pt: "Tipo", zh: "类型", es: "Tipo", de: "Typ", tr: "Tür", tw: "類型", ko: "유형"),
            t!("Размер", "Size", ja: "サイズ", pt: "Tamanho", zh: "大小", es: "Tamaño", de: "Größe", fr: "Taille", tr: "Boyut", tw: "大小", ko: "크기"),
        ][SORT_COL.load(Relaxed).min(3)];
        let right = format!("{by} {}", if SORT_ASC.load(Relaxed) { "\u{2191}" } else { "\u{2193}" });
        let f = font(12, 400, ui_face()) as HFONT;
        let of = SelectObject(dc, f);
        SetBkMode(dc, TRANSPARENT as i32);
        text(dc, &left, rc(strip.left + sc(14), strip.top, strip.right / 2, strip.bottom), pal().dim, DT_LEFT);
        if !drives {
            text(dc, &right, rc(strip.right / 2, strip.top, strip.right - sc(14), strip.bottom), pal().dim, DT_RIGHT);
        }
        SelectObject(dc, of);
        DeleteObject(f);
    }
    EndPaint(h, &ps);
}

pub unsafe fn status_dirty(h: HWND) {
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(h, &mut cr);
    let strip = rc(0, cr.bottom - sc(STATUS_H), cr.right, cr.bottom);
    InvalidateRect(h, &strip, 0);
}

// ---------- chrome window ----------

pub unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
    let layout_now = || {
        let mut r: RECT = std::mem::zeroed();
        GetClientRect(h, &mut r);
        layout(r.right, ST.with(|c| c.try_borrow().map_or(1, |s| s.tabs.len())))
    };
    match m {
        WM_PAINT => paint_chrome(h),
        WM_ERASEBKGND => return 1,
        WM_SIZE => { place_edit(h); InvalidateRect(h, ptr::null(), 0); } // the pill and the tabs re-flow: repaint it all
        WM_TIMER if wp == 4 => { InvalidateRect(h, ptr::null(), 0); }
        WM_MOUSEMOVE => {
            let k = match hit(&layout_now(), x, y) { NONE => crumb_at(x, y).map_or(NONE, |i| CRUMB + i as i32), k => k };
            let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            TrackMouseEvent(&mut tme);
            if HOT.replace(k) != k { InvalidateRect(h, ptr::null(), 0); }
        }
        WM_MOUSELEAVE => {
            HOT.set(NONE);
            InvalidateRect(h, ptr::null(), 0);
        }
        WM_LBUTTONDOWN | WM_MBUTTONDOWN => {
            let l = layout_now();
            let k = hit(&l, x, y);
            if k == NONE {
                if let Some(i) = crumb_at(x, y) {
                    PRESS.set((CRUMB + i as i32, now()));
                    PostMessageW(GetParent(h), WM_UI, 21, i as isize); // a path part: go there
                } else if inside(&l.pill, x, y) {
                    // the rest of the pill: type a path
                    let edit = ST.with(|c| c.try_borrow().map_or(ptr::null_mut(), |s| s.edit));
                    SetFocus(edit);
                    SendMessageW(edit, EM_SETSEL, 0, -1);
                }
                InvalidateRect(h, ptr::null(), 0);
                return 0;
            }
            PRESS.set((k, now()));
            InvalidateRect(h, ptr::null(), 0);
            let (act, idx) = match k {
                k if (CMD..CMD + 5).contains(&k) => (k as usize - CMD as usize + 10, 0), BACK => (4, 0), FWD => (5, 0), UP => (6, 0), RELOAD => (7, 0), SEARCH => (9, 0), VIEW => (8, 0), MORE => (23, 0), PLUS => (3, 0),
                k if k >= CLOSE => (2, (k - CLOSE) as isize),
                k => (if m == WM_MBUTTONDOWN { 2 } else { 1 }, (k - TAB) as isize), // middle click on a tab closes it
            };
            PostMessageW(GetParent(h), WM_UI, act, idx);
        }
        WM_COMMAND if (wp >> 16) == 0x0100 || (wp >> 16) == 0x0200 => {
            // edit got / lost focus: shown only while typing (the path parts otherwise), outline colour
            ShowWindow(lp as HWND, if (wp >> 16) == 0x0100 { SW_SHOW } else { SW_HIDE });
            if (wp >> 16) == 0x0200 {
                set_asking(false); // left without a search: the box is an address again
                SendMessageW(lp as HWND, 0x1501, 0, w("").as_ptr() as isize); // EM_SETCUEBANNER: no hint
            }
            InvalidateRect(h, ptr::null(), 0);
        }
        WM_CTLCOLOREDIT => {
            // the address box: white text on the pill's colour
            let dc = wp as HDC;
            SetTextColor(dc, pal().text);
            SetBkColor(dc, pill());
            if BRUSH.get() == 0 { BRUSH.set(CreateSolidBrush(pill()) as isize); }
            return BRUSH.get();
        }
        _ => return DefWindowProcW(h, m, wp, lp),
    }
    0
}


// ---------- navigation pane (left): quick access folders and the drives, like Explorer's ----------

pub const NAV_W: i32 = 232;
const NAV_ROW: i32 = 34;
const NAV_HEAD: i32 = 32;

#[derive(PartialEq)]
struct NavItem { title: String, path: PathBuf, glyph: &'static str, cap: Option<(u64, u64)> } // empty path = section heading; cap = (free, total) bytes of a drive

const NAV_DRIVE: i32 = 52; // a drive row also shows how full it is

fn nav_h(it: &NavItem) -> i32 {
    sc(if it.path.as_os_str().is_empty() { NAV_HEAD } else if it.cap.is_some() { NAV_DRIVE } else { NAV_ROW })
}

thread_local! {
    static NAV: RefCell<Vec<NavItem>> = const { RefCell::new(Vec::new()) };
    static NAVWND: Cell<isize> = const { Cell::new(0) };
    static NAVHOT: Cell<i32> = const { Cell::new(-1) };
    static NAVSCROLL: Cell<i32> = const { Cell::new(0) }; // px the pane is scrolled down (many drives, #326)
    static KNOWN_FOLDERS: std::cell::OnceCell<Vec<pins::KnownFolder>> = const { std::cell::OnceCell::new() };
    static PIN_COUNT: Cell<usize> = const { Cell::new(0) };
    static NAVDRAG: Cell<Option<(usize, i32, bool)>> = const { Cell::new(None) }; // a pin pressed: (its row, y at the press, being dragged)
    static NAVGAP: Cell<Option<usize>> = const { Cell::new(None) }; // the gap between pins a dragged one would land in
}

const FIRST_PIN: usize = 2; // after the Quick access heading and Home

fn is_pin(i: usize) -> bool {
    (FIRST_PIN..FIRST_PIN + PIN_COUNT.get()).contains(&i)
}

/// The rows were read again (another window changed the pins, a drive came or went): a drag's row index means nothing now.
fn cancel_nav_drag() {
    if NAVDRAG.take().is_some() {
        NAVGAP.set(None);
        unsafe { ReleaseCapture() };
    }
}

/// `x` (client) is over the pane: a pin let go elsewhere goes back where it was.
unsafe fn in_pane(h: HWND, x: i32) -> bool {
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(h, &mut cr);
    x >= 0 && x < cr.right
}

/// The gap between the pins nearest to height `y`: 0 above the first pin, PIN_COUNT below the last.
fn pin_gap(y: i32) -> usize {
    let mut top = sc(8) - NAVSCROLL.get();
    NAV.with_borrow(|n| {
        let mut gap = 0;
        for (i, it) in n.iter().enumerate().take(FIRST_PIN + PIN_COUNT.get()) {
            let hgt = nav_h(it);
            if is_pin(i) && y >= top + hgt / 2 { gap += 1; }
            top += hgt;
        }
        gap
    })
}

fn pin_rows() -> Vec<NavItem> {
    KNOWN_FOLDERS.with(|cell| {
        let folders = cell.get_or_init(pins::known_folders);
        pins::load(folders).into_iter().map(|path| {
            let known = folders.iter().find(|f| pins::same_path(&f.path, &path));
            let (title, glyph) = match known {
                Some(f) => (f.label.into(), f.glyph),
                None => (path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned(), "\u{E718}"),
            };
            NavItem { title, path, glyph, cap: None }
        }).collect()
    })
}

pub fn pin_action(path: &Path) -> Option<pins::Action> {
    KNOWN_FOLDERS.with(|cell| {
        let folders = cell.get_or_init(pins::known_folders);
        pins::Action::for_path(path, &pins::load(folders))
    })
}

pub fn save_pin(path: &Path, action: pins::Action) -> std::io::Result<()> {
    KNOWN_FOLDERS.with(|cell| pins::edit(path, action, cell.get_or_init(pins::known_folders)))
}

pub fn save_pin_place(path: &Path, to: usize) -> std::io::Result<()> {
    KNOWN_FOLDERS.with(|cell| pins::move_to(path, to, cell.get_or_init(pins::known_folders)))
}

/// Update pins without rescanning the drives and portable devices.
pub fn nav_refresh_pins() {
    if NAVWND.get() == 0 { return; }
    let rows = pin_rows();
    let changed = NAV.with_borrow_mut(|nav| {
        let range = FIRST_PIN..FIRST_PIN + PIN_COUNT.get();
        let Some(old) = nav.get(range.clone()) else { return false; };
        if old == rows { return false; }
        PIN_COUNT.set(rows.len());
        nav.splice(range, rows);
        true
    });
    if changed {
        cancel_nav_drag();
        NAVHOT.set(-1);
        unsafe { nav_scroll(NAVWND.get() as HWND, 0); }
        nav_dirty();
    }
}

/// Reads the drives again: one was plugged in or removed (#186).
pub fn nav_refresh() {
    let h = NAVWND.get() as HWND;
    if !h.is_null() { cancel_nav_drag(); nav_init(h); nav_dirty(); }
}

pub fn nav_window() -> isize { NAVWND.get() }

/// The pane's item at height `y` and the folder it opens (for a drop onto it).
pub fn nav_at(y: i32) -> Option<(usize, PathBuf)> { nav_hit(y).and_then(|i| nav_path(i).map(|p| (i, p))) }

/// Lights the item a drag is over (-1: none).
pub fn nav_hot(i: i32) {
    if NAVHOT.replace(i) != i { nav_dirty(); }
}

/// The installed Linux distributions, from the registry: asking the \\wsl.localhost share would start them.
fn wsl_distros() -> Vec<String> {
    use windows_sys::Win32::System::Registry::*;
    const LXSS: &str = r"Software\Microsoft\Windows\CurrentVersion\Lxss";
    let (mut out, mut k) = (vec![], ptr::null_mut());
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, w(LXSS).as_ptr(), 0, KEY_READ, &mut k) != 0 { return out; }
        for i in 0.. {
            let (mut name, mut n) = ([0u16; 64], 64u32);
            if RegEnumKeyExW(k, i, name.as_mut_ptr(), &mut n, ptr::null(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut()) != 0 { break; }
            let key = format!(r"HKCU\{LXSS}\{}", String::from_utf16_lossy(&name[..n as usize]));
            out.extend(winrust_common::reg::get_text(&key, "DistributionName").filter(|d| !d.starts_with("docker-desktop")));
        }
        RegCloseKey(k);
    }
    out
}

struct Drive { root: String, title: String, kind: &'static str, cap: Option<(u64, u64)>, icon: SHSTOCKICONID }

thread_local! { static DRIVES: RefCell<Vec<Drive>> = const { RefCell::new(Vec::new()) }; }

fn drive_inventory() -> Vec<Drive> {
    use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
    let mut drives = Vec::new();
    unsafe {
        let mask = GetLogicalDrives();
        for i in 0..26u32 {
            if mask & (1 << i) == 0 { continue; }
            let letter = (b'A' + i as u8) as char;
            let root = format!("{letter}:\\");
            let path = w(&root);
            let (kind, icon) = match GetDriveTypeW(path.as_ptr()) {
                2 => (t!("Съёмный диск", "Removable drive", ja: "リムーバブル ドライブ", pt: "Unidade removível", zh: "可移动驱动器"), SIID_DRIVEREMOVE),
                3 => (t!("Локальный диск", "Local disk", ja: "ローカル ディスク", pt: "Disco local", zh: "本地磁盘", es: "Disco local", de: "Lokaler Datenträger", fr: "Disque local", tr: "Yerel disk", tw: "本機磁碟"), SIID_DRIVEFIXED),
                4 => (t!("Сетевой диск", "Network drive", ja: "ネットワーク ドライブ", pt: "Unidade de rede", zh: "网络驱动器"), SIID_DRIVENET),
                5 => (t!("Оптический диск", "Optical drive", ja: "光学ドライブ", pt: "Unidade ótica", zh: "光驱"), SIID_DRIVECD),
                6 => (t!("RAM-диск", "RAM disk", ja: "RAM ディスク", pt: "Disco RAM", zh: "内存盘"), SIID_DRIVEFIXED),
                _ => continue,
            };
            // Do not query a network share's metadata: an unavailable share can stall the UI.
            let mut label = [0u16; 64];
            let mut cap = None;
            if icon != SIID_DRIVENET && GetVolumeInformationW(path.as_ptr(), label.as_mut_ptr(), label.len() as u32,
                ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), 0) != 0
            {
                let (mut free, mut total) = (0u64, 0u64);
                if GetDiskFreeSpaceExW(path.as_ptr(), &mut free, &mut total, ptr::null_mut()) != 0 && total > 0 {
                    cap = Some((free, total));
                }
            }
            let label = wstr(label.as_ptr());
            let name = if label.is_empty() { kind } else { &label };
            drives.push(Drive { root, title: format!("{name} ({letter}:)"), kind, cap, icon });
        }
    }
    drives
}

pub fn drive_rows() -> Vec<Row> {
    DRIVES.with_borrow(|drives| drives.iter().map(|d| {
        let mut info = SHSTOCKICONINFO { cbSize: size_of::<SHSTOCKICONINFO>() as u32, ..Default::default() };
        let icon = if unsafe { SHGetStockIconInfo(d.icon, SHGSI_SYSICONINDEX, &mut info) } >= 0 { info.iSysImageIndex } else { -1 };
        Row { name: d.root.clone(), dir: true, size: 0, time: 0, icon, thumb: -1, hdr: false, grp: -1 }
    }).collect())
}

pub fn drive_text(root: &str, column: i32) -> String {
    DRIVES.with_borrow(|drives| drives.iter().find(|d| d.root == root).map_or_else(String::new, |d| match column {
        0 => d.title.clone(),
        1 => d.cap.map_or_else(String::new, |(free, _)| size_text(free)),
        2 => d.kind.into(),
        _ => d.cap.map_or_else(String::new, |(_, total)| size_text(total)),
    }))
}

pub fn nav_init(h: HWND) {
    NAVWND.set(h as isize);
    let home = PathBuf::from(env::var_os("USERPROFILE").unwrap_or_default());
    let head = |lbl: &str| NavItem { title: lbl.into(), path: PathBuf::new(), glyph: "", cap: None };
    let mut v = vec![head(t!("Быстрый доступ", "Quick access", ja: "クイック アクセス", pt: "Acesso rápido", zh: "快速访问", es: "Acceso rápido", de: "Schnellzugriff", fr: "Accès rapide", tr: "Hızlı erişim", tw: "快速存取", ko: "빠른 액세스")), NavItem { title: t!("Главная", "Home", ja: "ホーム", pt: "Início", zh: "主页", es: "Inicio", de: "Start", fr: "Accueil", tr: "Ana sayfa", tw: "首頁", ko: "홈").into(), path: home.clone(), glyph: "\u{E80F}", cap: None }];
    let rows = pin_rows();
    let pin_count = rows.len();
    v.extend(rows);
    if let Some(p) = env::var_os("OneDrive").map(PathBuf::from).filter(|p| p.is_dir()) {
        v.push(NavItem { title: "OneDrive".into(), path: p, glyph: "\u{E753}", cap: None });
    }
    v.push(NavItem { title: t!("Корзина", "Recycle Bin", ja: "ごみ箱", pt: "Lixeira", zh: "回收站", es: "Papelera de reciclaje", de: "Papierkorb", fr: "Corbeille", tr: "Geri Dönüşüm Kutusu", tw: "資源回收筒", ko: "휴지통").into(), path: PathBuf::from(crate::BIN), glyph: "\u{E74D}", cap: None });
    v.push(NavItem { title: pc_label().into(), path: THIS_PC.into(), glyph: "\u{E7F4}", cap: None });
    let drives = drive_inventory();
    v.extend(drives.iter().map(|d| NavItem {
        title: d.title.clone(), path: PathBuf::from(&d.root), glyph: if d.icon == SIID_DRIVENET { "\u{E8CE}" } else { "\u{EDA2}" }, cap: d.cap,
    }));
    DRIVES.set(drives);
    v.push(NavItem { title: t!("Подключить сетевой диск…", "Map network drive…", ja: "ネットワーク ドライブの割り当て…", pt: "Mapear unidade de rede…", zh: "映射网络驱动器…", es: "Conectar a unidad de red…", fr: "Connecter un lecteur réseau…", ko: "네트워크 드라이브 연결…").into(), path: PathBuf::from(MAPDRIVE), glyph: "\u{E710}", cap: None });
    for d in wsl_distros() {
        v.push(NavItem { path: PathBuf::from(format!(r"\\wsl.localhost\{d}\")), title: d, glyph: "\u{E756}", cap: None });
    }
    if !crate::sh::portable_devices().is_empty() {
        v.push(NavItem { title: crate::sh::PORTABLE.into(), path: PathBuf::from(crate::sh::PORTABLE), glyph: "\u{E8EA}", cap: None }); // cell phone glyph
    }
    NAV.with_borrow_mut(|n| *n = v);
    PIN_COUNT.set(pin_count);
}


/// Not a folder: the left-pane row that opens the "Map network drive" dialog.
pub const MAPDRIVE: &str = "::mapdrive";
pub fn nav_wnd() -> HWND { NAVWND.get() as HWND }

pub fn nav_path(i: usize) -> Option<PathBuf> {
    NAV.with_borrow(|n| n.get(i).map(|x| x.path.clone()).filter(|p| !p.as_os_str().is_empty()))
}

pub fn nav_dirty() {
    let h = NAVWND.get() as HWND;
    if !h.is_null() { unsafe { InvalidateRect(h, ptr::null(), 0) }; }
}

/// Chrome on top, the pane on the left (hidden when the window is narrow), the list takes the rest.
pub unsafe fn layout_children(cw: i32, ch: i32) {
    let (chrome, main_list, glist) = ST.with(|c| c.try_borrow().map_or((ptr::null_mut(), ptr::null_mut(), ptr::null_mut()), |s| (s.tab, s.main_list, s.glist)));
    let nav = NAVWND.get() as HWND;
    let (top, status) = (sc(CHROME_H), sc(STATUS_H));
    let nw = if cw > sc(760) { sc(NAV_W) } else { 0 };
    let h = (ch - top - status).max(0);
    MoveWindow(chrome, 0, 0, cw, top, 1);
    MoveWindow(nav, 0, top, nw, h, 1);
    if !main_list.is_null() {
        MoveWindow(main_list, nw, top, cw - nw, h, 1);
        fit_columns(main_list);
    }
    if !glist.is_null() { MoveWindow(glist, nw, top, cw - nw, h, 1); }
}

/// The pane's scroll offset after moving by `by` px: never past the first or the last item.
fn nav_clamp(cur: i32, by: i32, content: i32, view: i32) -> i32 {
    (cur + by).min(content - view).max(0)
}

unsafe fn nav_scroll(hwnd: HWND, by: i32) {
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut cr);
    let content = NAV.with_borrow(|n| n.iter().map(nav_h).sum::<i32>()) + sc(16);
    let s = nav_clamp(NAVSCROLL.get(), by, content, cr.bottom);
    if NAVSCROLL.replace(s) != s { InvalidateRect(hwnd, ptr::null(), 0); }
}

/// Item under y (None over headings or empty space).
fn nav_hit(y: i32) -> Option<usize> {
    let mut top = sc(8) - NAVSCROLL.get();
    NAV.with_borrow(|n| {
        for (i, it) in n.iter().enumerate() {
            let hgt = nav_h(it);
            if y >= top && y < top + hgt { return (!it.path.as_os_str().is_empty()).then_some(i); }
            top += hgt;
        }
        None
    })
}

unsafe fn paint_nav(hwnd: HWND) {
    nav_scroll(hwnd, 0); // the window grew or a drive left: back inside the list
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let wdc = BeginPaint(hwnd, &mut ps);
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut cr);
    BUSY.set(false);
    let (dc, bmp) = (CreateCompatibleDC(wdc), CreateCompatibleBitmap(wdc, cr.right.max(1), cr.bottom.max(1)));
    let old = SelectObject(dc, bmp);
    let bg = CreateSolidBrush(pal().bg);
    FillRect(dc, &cr, bg);
    DeleteObject(bg);
    winrust_common::style::backdrop(dc, cr, sc(100) as f32 / 100.0);
    SetBkMode(dc, TRANSPARENT as i32);
    let (f_txt, f_head, f_glyph, f_small) = (font(13, 400, ui_face()) as HFONT, font(12, 600, ui_face()) as HFONT, font(16, 400, winrust_common::style::icon_face()) as HFONT, font(11, 400, ui_face()) as HFONT);
    let of = SelectObject(dc, f_txt);
    // where we are = the deepest item that contains the current folder
    let cur = ST.with(|c| c.try_borrow().ok().map(|s| s.dir.to_string_lossy().to_lowercase())).unwrap_or_default();
    let dragged = NAVDRAG.get().filter(|d| d.2).map(|d| d.0);
    let hot = dragged.map_or(NAVHOT.get(), |d| d as i32); // the dragged pin stays lit
    // where a dragged pin would land: a line in that gap
    let gap = NAVGAP.get().filter(|_| dragged.is_some());
    let gap_line = |dc: HDC, y: i32| fill(dc, rc(sc(24), y - sc(1), cr.right - sc(24), y + sc(1)), pal().accent, sc(1));
    NAV.with_borrow(|n| {
        let here = n.iter().enumerate().filter(|(_, it)| !it.path.as_os_str().is_empty() && cur.starts_with(&it.path.to_string_lossy().to_lowercase())).max_by_key(|(_, it)| it.path.as_os_str().len()).map(|(i, _)| i);
        let mut y = sc(8) - NAVSCROLL.get();
        for (i, it) in n.iter().enumerate() {
            if it.path.as_os_str().is_empty() {
                SelectObject(dc, f_head);
                text(dc, &it.title.to_uppercase(), rc(sc(18), y + sc(6), cr.right - sc(8), y + sc(NAV_HEAD)), pal().dim, DT_LEFT);
                y += sc(NAV_HEAD);
                continue;
            }
            let hgt = nav_h(it);
            let r = rc(sc(8), y, cr.right - sc(8), y + hgt);
            let (th, ta) = (hv(5000 + i as i32, hot == i as i32), hv(6000 + i as i32, here == Some(i)));
            let p = press_t(5000 + i as i32);
            if th.max(ta) > 0.01 || p > 0.0 { fill(dc, r, mix(mix(mix(pal().bg, pal().hover, th), pal().active, ta), pal().accent, 0.3 * p), sc(10)); }
            if ta > 0.01 { fill(dc, rc(r.left, y + sc(10), r.left + sc(3), y + hgt - sc(10)), mix(pal().active, pal().accent, ta), sc(3)); }
            let line = rc(r.left, y, r.right, y + sc(NAV_ROW)); // the title line (a drive has its usage bar below it)
            SelectObject(dc, f_glyph);
            text(dc, it.glyph, rc(r.left + sc(10), line.top, r.left + sc(40), line.bottom), mix(pal().dim, pal().accent, ta), DT_CENTER);
            SelectObject(dc, f_txt);
            text(dc, &it.title, rc(r.left + sc(48), line.top, r.right - sc(8), line.bottom), mix(pal().dim, pal().text, ta.max(th)), DT_LEFT);
            if let Some((free, total)) = it.cap {
                // usage bar like Windows' "This PC": accent, red once the drive is more than 90 % full
                let used = 1.0 - free as f32 / total as f32;
                let bar = rc(r.left + sc(48), y + sc(30), r.right - sc(14), y + sc(34));
                fill(dc, bar, mix(pal().bg, pal().text, 0.12), sc(4));
                let fw = ((bar.right - bar.left) as f32 * used) as i32;
                fill(dc, rc(bar.left, bar.top, bar.left + fw.max(sc(4)), bar.bottom), if used > 0.9 { winrust_common::style::BAD } else { pal().accent }, sc(4));
                SelectObject(dc, f_small);
                let gb = |b: u64| b as f64 / 1_073_741_824.0;
                text(dc, &tf!("Свободно {} ГБ из {} ГБ", "{} GB free of {} GB", ja: "空き {} GB / {} GB", pt: "{} GB livres de {} GB", zh: "可用 {} GB，共 {} GB", es: "{} GB libres de {} GB", de: "{} GB frei von {} GB", fr: "{} Go libres sur {} Go", tr: "{} GB boş / {} GB", tw: "可用 {} GB，共 {} GB", format!("{:.0}", gb(free)), format!("{:.0}", gb(total))), rc(bar.left, bar.bottom + sc(1), r.right - sc(8), y + hgt - sc(2)), pal().dim, DT_LEFT);
            }
            if is_pin(i) && gap == Some(i - FIRST_PIN) { gap_line(dc, y); }
            if is_pin(i) && gap == Some(i + 1 - FIRST_PIN) && !is_pin(i + 1) { gap_line(dc, y + hgt); } // below the last pin
            y += hgt;
        }
    });
    fill(dc, rc(cr.right - 1, 0, cr.right, cr.bottom), pal().line, 0); // hairline between the pane and the list
    BitBlt(wdc, 0, 0, cr.right, cr.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, of);
    for f in [f_txt, f_head, f_glyph, f_small] { DeleteObject(f); }
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    if BUSY.get() { SetTimer(hwnd, 4, 16, None); } else { KillTimer(hwnd, 4); }
    EndPaint(hwnd, &ps);
}

pub unsafe extern "system" fn nav_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
    match m {
        WM_PAINT => paint_nav(h),
        WM_ERASEBKGND => return 1,
        WM_TIMER if wp == 4 => { InvalidateRect(h, ptr::null(), 0); }
        WM_MOUSEMOVE => {
            let k = nav_hit(y).map_or(-1, |i| i as i32);
            let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            TrackMouseEvent(&mut tme);
            if NAVHOT.replace(k) != k { InvalidateRect(h, ptr::null(), 0); }
            // a pressed pin that moves past the drag distance is being dragged to another place in the list
            if let Some((i, y0, moving)) = NAVDRAG.get() {
                if moving || (y - y0).abs() >= GetSystemMetrics(SM_CYDRAG) {
                    NAVDRAG.set(Some((i, y0, true)));
                    let gap = in_pane(h, (lp & 0xFFFF) as i16 as i32).then(|| pin_gap(y)); // off the pane: no gap, a release there cancels
                    if NAVGAP.replace(gap) != gap || !moving { InvalidateRect(h, ptr::null(), 0); }
                }
            }
        }
        WM_LBUTTONUP => {
            if let Some((i, _, moving)) = NAVDRAG.take() {
                let gap = NAVGAP.take().filter(|_| in_pane(h, (lp & 0xFFFF) as i16 as i32));
                ReleaseCapture();
                InvalidateRect(h, ptr::null(), 0);
                if !moving {
                    // a click: the pin opens, as other rows do on the press
                    if nav_hit(y) == Some(i) { PostMessageW(GetParent(h), WM_UI, 20, i as isize); }
                } else if let (Some(gap), Some(path)) = (gap, nav_path(i)) {
                    let (from, to) = (i - FIRST_PIN, pins::drop_place(i - FIRST_PIN, gap));
                    if to != from { crate::move_pin(GetParent(h), &path, to); }
                }
            }
        }
        // the capture went elsewhere (Alt+Tab, a popup): the drag is called off
        WM_CAPTURECHANGED if NAVDRAG.get().is_some() => {
            NAVDRAG.set(None);
            NAVGAP.set(None);
            InvalidateRect(h, ptr::null(), 0);
        }
        WM_MOUSELEAVE => { NAVHOT.set(-1); InvalidateRect(h, ptr::null(), 0); }
        // one wheel notch (120) = two rows
        WM_MOUSEWHEEL => {
            nav_scroll(h, -i32::from((wp >> 16) as u16 as i16) * sc(NAV_ROW * 2) / 120);
            if NAVDRAG.get().is_some_and(|d| d.2) {
                // the rows moved under a dragged pin: its gap follows (the wheel gives screen coordinates)
                let mut pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y };
                ScreenToClient(h, &mut pt);
                NAVGAP.set(in_pane(h, pt.x).then(|| pin_gap(pt.y)));
                InvalidateRect(h, ptr::null(), 0);
            }
        }
        WM_RBUTTONUP => {
            if let Some((i, path)) = nav_at(y).filter(|(_, p)| p.as_os_str() != MAPDRIVE) {
                let mut at = POINT { x: (lp & 0xFFFF) as i16 as i32, y };
                ClientToScreen(h, &mut at);
                crate::nav_menu(GetParent(h), path, (FIRST_PIN..FIRST_PIN + PIN_COUNT.get()).contains(&i), at);
            }
        }
        WM_LBUTTONDOWN => {
            if let Some(i) = nav_hit(y) {
                PRESS.set((5000 + i as i32, now()));
                InvalidateRect(h, ptr::null(), 0);
                if is_pin(i) && PIN_COUNT.get() > 1 {
                    // a pin can be dragged to another place: it opens on the release unless it moved
                    NAVDRAG.set(Some((i, y, false)));
                    SetCapture(h);
                } else {
                    PostMessageW(GetParent(h), WM_UI, 20, i as isize);
                }
            }
        }
        _ => return DefWindowProcW(h, m, wp, lp),
    }
    0
}

#[cfg(test)]
mod nav_tests {
    #[test]
    fn pane_scroll_stays_inside_the_list() {
        use super::nav_clamp;
        assert_eq!(nav_clamp(0, -50, 900, 400), 0);
        assert_eq!(nav_clamp(0, 50, 900, 400), 50);
        assert_eq!(nav_clamp(480, 50, 900, 400), 500);
        assert_eq!(nav_clamp(500, 0, 300, 400), 0); // everything fits
    }
}

#[cfg(test)]
mod rename_tests {
    use super::{has_invalid_name_chars, stem_utf16_len};

    #[test]
    fn selects_stem_for_files_and_full_name_for_dirs_and_dotfiles() {
        assert_eq!(stem_utf16_len("WORD1.exe", false), 5);
        assert_eq!(stem_utf16_len("archive.tar.gz", false), 11);
        assert_eq!(stem_utf16_len(".gitignore", false), 10);
        assert_eq!(stem_utf16_len("README", false), 6);
        assert_eq!(stem_utf16_len("v0.8.3", true), 6);
        assert_eq!(stem_utf16_len("新建文档.txt", false), 4);
    }

    #[test]
    fn refuses_windows_reserved_name_characters() {
        for bad in ["a\\b", "a/b", "a:b", "a*b", "a?b", "a\"b", "a<b", "a>b", "a|b", "a\tb", "a\u{1f}b"] {
            assert!(has_invalid_name_chars(bad), "{bad:?}");
        }
        assert!(!has_invalid_name_chars("a file (copy) [1].txt"));
        assert!(!has_invalid_name_chars("新建文档.txt"));
        assert!(!has_invalid_name_chars(""));
    }
}

#[cfg(test)]
mod heading_tests {
    use super::*;

    #[test]
    fn heading_rows_are_one_height_folded_or_not() {
        // after fit_group_metrics a folded group's box (native band + bottom border) is already one row tall
        let rows = heading_rows(vec![(1, 0, true, 26), (0, 45, false, 71)], 800, 600, 45);
        assert_eq!(rows.len(), 2);
        assert!((rows[0].1.top, rows[0].1.bottom, rows[0].1.left, rows[0].1.right, rows[0].2) == (0, 45, 0, 800, true));
        assert!((rows[1].1.top, rows[1].1.bottom, rows[1].2) == (45, 90, false));
    }

    #[test]
    fn heading_rows_never_overlap_a_shorter_next_group() {
        // a group sits closer than one row (e.g. a folded band without the bottom border): the row stops there
        let rows = heading_rows(vec![(0, 0, false, 26), (2, 126, false, 152), (1, 100, true, 126)], 800, 600, 45);
        assert_eq!((rows[0].1.top, rows[0].1.bottom), (0, 45));
        assert_eq!((rows[1].1.top, rows[1].1.bottom), (100, 126));
        assert_eq!((rows[2].1.top, rows[2].1.bottom), (126, 171));
    }

    #[test]
    fn heading_rows_stay_inside_the_view() {
        let rows = heading_rows(vec![(0, 0, true, 26)], 800, 30, 45);
        assert_eq!((rows[0].1.top, rows[0].1.bottom), (0, 30));
        assert!(heading_rows(vec![], 800, 600, 45).is_empty());
    }

    /// A reload of the grouped icon view keeps the scroll, and only the painted items ask for their pictures.
    #[test]
    fn grouped_icons_reload_in_place_and_load_pictures_lazily() {
        thread_local!(static ASKED: Cell<usize> = const { Cell::new(0) });
        unsafe extern "system" fn count(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
            if m == WM_NOTIFY && (*(lp as *const NMHDR)).code == LVN_GETDISPINFOW && (*(lp as *const NMLVDISPINFOW)).item.mask & LVIF_IMAGE != 0 {
                ASKED.set(ASKED.get() + 1);
            }
            DefWindowProcW(h, m, wp, lp)
        }
        unsafe {
            init_scale();
            let inst = GetModuleHandleW(ptr::null());
            let cls = w("RustExplorerReloadTest");
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(count);
            wc.hInstance = inst;
            wc.lpszClassName = cls.as_ptr();
            RegisterClassW(&wc);
            let h = CreateWindowExW(0, cls.as_ptr(), ptr::null(), WS_POPUP, 0, 0, 900, 600, ptr::null_mut(), ptr::null_mut(), inst, ptr::null());
            let list = CreateWindowExW(0, w("SysListView32").as_ptr(), ptr::null(), WS_CHILD | WS_VISIBLE | LVS_ICON, 0, 0, 800, 500, h, ptr::null_mut(), inst, ptr::null());
            let gl = ImageList_Create(thumb(), thumb(), ILC_COLOR32, 4, 4);
            SendMessageW(list, LVM_SETIMAGELIST, LVSIL_NORMAL as usize, gl as isize);
            ST.with_borrow_mut(|st| st.rows = (0..400).map(|i| crate::Row { name: format!("f{i}"), dir: false, size: 0, time: 0, icon: -1, thumb: -2, hdr: false, grp: (i / 200) as i8 }).collect());
            let paint = || {
                let screen = GetDC(ptr::null_mut());
                let dc = CreateCompatibleDC(screen);
                let bmp = CreateCompatibleBitmap(screen, 800, 500);
                let old = SelectObject(dc, bmp as _);
                SendMessageW(list, WM_PRINTCLIENT, dc as usize, PRF_CLIENT as isize);
                SelectObject(dc, old);
                DeleteObject(bmp as _);
                DeleteDC(dc);
                ReleaseDC(ptr::null_mut(), screen);
            };
            let origin = || { let mut p = POINT { x: 0, y: 0 }; SendMessageW(list, LVM_GETORIGIN, 0, &mut p as *mut _ as isize); p.y };
            fill_icon_groups(list, false);
            paint();
            let asked = ASKED.get();
            assert!(asked > 0 && asked < 200, "{asked} pictures asked for, of 400");
            SendMessageW(list, LVM_SCROLL, 0, 900);
            let was = origin();
            assert!(was > 0);
            fill_icon_groups(list, true);
            assert_eq!(origin(), was);
            fill_icon_groups(list, false);
            assert_eq!(origin(), 0);
            DestroyWindow(h);
            ImageList_Destroy(gl);
            ST.with_borrow_mut(|st| st.rows.clear());
        }
    }

    /// A real grouped SysListView32 laid out like the grouped icon view: LVM_SETGROUPMETRICS must give a folded
    /// group the same heading row height as an unfolded one. Needs the common controls v6 manifest of the binary.
    #[test]
    fn group_metrics_make_folded_headings_as_tall_as_unfolded_ones() {
        unsafe fn group(list: HWND, id: usize, state: u32, state_mask: u32) {
            let mut g: LVGROUP = std::mem::zeroed();
            g.cbSize = size_of::<LVGROUP>() as u32;
            g.mask = LVGF_STATE;
            g.iGroupId = id as i32;
            g.stateMask = state_mask;
            g.state = state;
            SendMessageW(list, LVM_SETGROUPINFO, id, &g as *const _ as isize);
        }
        unsafe {
            init_scale();
            let inst = GetModuleHandleW(ptr::null());
            let cls = w("RustExplorerHeadingTest");
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(DefWindowProcW);
            wc.hInstance = inst;
            wc.lpszClassName = cls.as_ptr();
            RegisterClassW(&wc);
            let h = CreateWindowExW(0, cls.as_ptr(), ptr::null(), WS_OVERLAPPEDWINDOW, 0, 0, 900, 600, ptr::null_mut(), ptr::null_mut(), inst, ptr::null());
            assert!(!h.is_null());
            let list = CreateWindowExW(0, w("SysListView32").as_ptr(), ptr::null(), WS_CHILD | WS_VISIBLE | LVS_ICON | LVS_SHAREIMAGELISTS, 0, 0, 860, 560, h, ptr::null_mut(), inst, ptr::null());
            assert!(!list.is_null());
            let f = font(14, 400, ui_face());
            SendMessageW(list, WM_SETFONT, f as usize, 1);
            for (i, title) in ["Today", "Yesterday", "Last week"].iter().enumerate() {
                let mut text = w(title);
                let mut g: LVGROUP = std::mem::zeroed();
                g.cbSize = size_of::<LVGROUP>() as u32;
                g.mask = LVGF_HEADER | LVGF_GROUPID | LVGF_STATE;
                g.pszHeader = text.as_mut_ptr();
                g.cchHeader = title.encode_utf16().count() as i32;
                g.iGroupId = i as i32 + 1;
                g.stateMask = LVGS_COLLAPSIBLE;
                g.state = LVGS_COLLAPSIBLE;
                SendMessageW(list, LVM_INSERTGROUP, usize::MAX, &g as *const _ as isize);
            }
            for i in 0..6usize {
                let mut text = w(&format!("item {i}"));
                let mut it: LVITEMW = std::mem::zeroed();
                it.mask = LVIF_TEXT | LVIF_GROUPID | LVIF_IMAGE;
                it.iItem = i as i32;
                it.pszText = text.as_mut_ptr();
                it.iGroupId = (i / 2) as i32 + 1;
                it.iImage = I_IMAGENONE;
                SendMessageW(list, LVM_INSERTITEMW, 0, &it as *const _ as isize);
            }
            SendMessageW(list, LVM_ENABLEGROUPVIEW, 1, 0);
            fit_group_metrics(list);
            let row = sc(ROW_H);
            let open = icon_heading_bands(list);
            assert_eq!(open.len(), 3);
            for &(_, r, folded) in &open {
                assert_eq!(r.bottom - r.top, row, "unfolded heading");
                assert!(!folded);
            }
            group(list, 2, LVGS_COLLAPSIBLE | LVGS_COLLAPSED, LVGS_COLLAPSED);
            let folded = icon_heading_bands(list);
            assert_eq!(folded.len(), 3);
            for &(_, r, _) in &folded {
                assert_eq!(r.bottom - r.top, row, "folded heading");
            }
            assert!(folded[1].2, "second heading is the folded one");
            assert_eq!((folded[1].1.top, folded[1].1.bottom), (open[1].1.top, open[1].1.bottom), "folded heading keeps its place and height");
            // a click anywhere in the folded row folds/unfolds that group, not its neighbour
            assert_eq!(heading_at(list, 10, folded[1].1.top + row / 2), Some(1));
            DestroyWindow(h);
        }
    }
}
