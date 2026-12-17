//! The few Win32 wrappers every tool here needs: a window, native controls, a list, a tree, dialogs.
//! Rule for callers: never hold a RefCell borrow across a call here that can pump or send messages.
use crate::theme::{self, ui_font};
use std::{
    cell::Cell,
    ptr::{null, null_mut},
};
pub use windows_sys::Win32::{
    Foundation::*,
    UI::{Controls::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use windows_sys::Win32::{
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::Dialogs::*, HiDpi::GetDpiForSystem},
};

/// Resource id of this tool's icon (app.rc), set once by main.
pub static ICON: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);

pub fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn from_w(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())])
}

/// Logical (96 dpi) pixels to physical.
pub fn px(v: i32) -> i32 {
    v * unsafe { GetDpiForSystem() } as i32 / 96
}

pub fn send(h: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    unsafe { SendMessageW(h, msg, wp, lp) }
}

pub fn text(h: HWND) -> String {
    let n = unsafe { GetWindowTextLengthW(h) } as usize;
    let mut b = vec![0u16; n + 1];
    unsafe { GetWindowTextW(h, b.as_mut_ptr(), b.len() as i32) };
    from_w(&b)
}

pub fn set_text(h: HWND, s: &str) {
    unsafe { SetWindowTextW(h, w(s).as_ptr()) };
}

pub fn msg_box(owner: HWND, s: &str, flags: u32) -> i32 {
    unsafe { MessageBoxW(owner, w(s).as_ptr(), w("WinRust").as_ptr(), flags) }
}

pub fn info(owner: HWND, s: &str) {
    msg_box(owner, s, MB_ICONINFORMATION);
}

pub fn confirm(owner: HWND, s: &str) -> bool {
    msg_box(owner, s, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) == IDYES
}

pub fn os_error(owner: HWND, what: &str, code: u32) {
    info(owner, &format!("{what}: {}", std::io::Error::from_raw_os_error(code as i32)));
}

pub fn font(face: &str, pt: i32) -> HFONT {
    unsafe { CreateFontW(-px(pt * 96 / 72), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, w(face).as_ptr()) }
}

pub type Proc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

/// A top-level window of `width` x `height` logical pixels; controls are made in WM_CREATE.
pub fn window(class: &str, title: &str, width: i32, height: i32, proc: Proc, style: u32, ex: u32) -> HWND {
    unsafe {
        let icc = INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_LISTVIEW_CLASSES | ICC_TREEVIEW_CLASSES | ICC_BAR_CLASSES };
        InitCommonControlsEx(&icc);
        let class = w(class);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: class.as_ptr(),
            hIcon: LoadIconW(GetModuleHandleW(null()), ICON.load(std::sync::atomic::Ordering::Relaxed) as *const u16),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: (COLOR_BTNFACE + 1) as usize as HBRUSH,
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        let p = winrust_common::place::centered(px(width), px(height));
        let h = CreateWindowExW(ex, class.as_ptr(), w(title).as_ptr(), style, p.x, p.y, p.w, p.h, null_mut(), null_mut(), wc.hInstance, null());
        assert!(!h.is_null(), "window was not created");
        h
    }
}

/// Shows the window and pumps messages. `keys`: (Ctrl held, virtual key, command id) sent to the window as WM_COMMAND.
pub fn run(main: HWND, keys: &[(bool, u16, usize)]) {
    theme::attach(main);
    crate::anim::open(main);
    unsafe {
        ShowWindow(main, SW_SHOW);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
            if m.message == WM_KEYDOWN && GetAncestor(m.hwnd, GA_ROOT) == main {
                if let Some(k) = keys.iter().find(|k| k.0 == ctrl && k.1 as usize == m.wParam) {
                    send(main, WM_COMMAND, k.2, 0);
                    continue;
                }
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

pub fn ctl(parent: HWND, class: &str, label: &str, style: u32, ex: u32, id: usize) -> HWND {
    unsafe {
        let h = CreateWindowExW(ex, w(class).as_ptr(), w(label).as_ptr(), WS_CHILD | WS_VISIBLE | style, 0, 0, 0, 0, parent, id as HMENU, GetModuleHandleW(null()), null());
        send(h, WM_SETFONT, ui_font() as usize, 1);
        h
    }
}

pub fn place(h: HWND, x: i32, y: i32, cx: i32, cy: i32) {
    unsafe { MoveWindow(h, x, y, cx.max(0), cy.max(0), 1) };
}

pub fn client(h: HWND) -> (i32, i32) {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetClientRect(h, &mut r) };
    (r.right, r.bottom)
}

pub type Item<'a> = (usize, &'a str); // command id and label; id 0 = separator

pub fn menu(h: HWND, items: &[(&str, &[Item])]) {
    theme::hook(h);
    unsafe {
        let bar = CreateMenu();
        for (title, sub) in items {
            let m = CreatePopupMenu();
            for &(id, label) in *sub {
                let kind = MF_OWNERDRAW | if id == 0 { MF_SEPARATOR } else { 0 };
                AppendMenuW(m, kind, id, theme::add_menu_label(label) as *const u16);
            }
            AppendMenuW(bar, MF_POPUP | MF_OWNERDRAW, m as usize, theme::add_menu_label(title) as *const u16);
        }
        SetMenu(h, bar);
    }
}

// ---- list view (report mode) ----
pub fn list(parent: HWND, id: usize, cols: &[(&str, i32)]) -> HWND {
    let h = ctl(parent, "SysListView32", "", WS_TABSTOP | LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS, WS_EX_CLIENTEDGE, id);
    send(h, LVM_SETEXTENDEDLISTVIEWSTYLE, 0, (LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER) as isize);
    for (i, (name, width)) in cols.iter().enumerate() {
        let mut t = w(name);
        let mut c: LVCOLUMNW = unsafe { std::mem::zeroed() };
        c.mask = LVCF_TEXT | LVCF_WIDTH;
        c.cx = px(*width);
        c.pszText = t.as_mut_ptr();
        send(h, LVM_INSERTCOLUMNW, i, &c as *const _ as isize);
    }
    h
}

pub fn row(h: HWND, cells: &[&str]) {
    let at = send(h, LVM_GETITEMCOUNT, 0, 0) as i32;
    for (col, cell) in cells.iter().enumerate() {
        let mut t = w(cell);
        let mut it: LVITEMW = unsafe { std::mem::zeroed() };
        it.mask = LVIF_TEXT;
        it.iItem = at;
        it.iSubItem = col as i32;
        it.pszText = t.as_mut_ptr();
        send(h, if col == 0 { LVM_INSERTITEMW } else { LVM_SETITEMW }, 0, &it as *const _ as isize);
    }
}

pub fn clear(h: HWND) {
    send(h, LVM_DELETEALLITEMS, 0, 0);
}

pub fn selected(h: HWND) -> Option<usize> {
    let i = send(h, LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED as isize);
    (i >= 0).then_some(i as usize)
}

/// The notification code and source id of a WM_NOTIFY.
pub fn notification(lp: LPARAM) -> (usize, u32) {
    let n = unsafe { &*(lp as *const NMHDR) };
    (n.idFrom, n.code)
}

// ---- tree view ----
pub fn tree(parent: HWND, id: usize) -> HWND {
    ctl(parent, "SysTreeView32", "", WS_TABSTOP | TVS_HASBUTTONS | TVS_HASLINES | TVS_LINESATROOT | TVS_SHOWSELALWAYS, WS_EX_CLIENTEDGE, id)
}

/// Adds a node; `has_children` shows the [+] before they are loaded. `parent` 0 = top level.
pub fn node(h: HWND, parent: HTREEITEM, label: &str, param: isize, has_children: bool) -> HTREEITEM {
    let mut t = w(label);
    let mut ins: TVINSERTSTRUCTW = unsafe { std::mem::zeroed() };
    ins.hParent = if parent == 0 { TVI_ROOT } else { parent };
    ins.hInsertAfter = TVI_LAST;
    let item = unsafe { &mut ins.Anonymous.item };
    item.mask = TVIF_TEXT | TVIF_PARAM | TVIF_CHILDREN;
    item.pszText = t.as_mut_ptr();
    item.lParam = param;
    item.cChildren = has_children as i32;
    send(h, TVM_INSERTITEMW, 0, &ins as *const _ as isize) as HTREEITEM
}

pub fn tree_next(h: HWND, rel: u32, item: HTREEITEM) -> HTREEITEM {
    send(h, TVM_GETNEXTITEM, rel as usize, item) as HTREEITEM
}

pub fn tree_param(h: HWND, item: HTREEITEM) -> Option<isize> {
    let mut it: TVITEMW = unsafe { std::mem::zeroed() };
    it.mask = TVIF_PARAM;
    it.hItem = item;
    (item != 0 && send(h, TVM_GETITEMW, 0, &mut it as *mut _ as isize) != 0).then_some(it.lParam)
}

pub fn expand(h: HWND, item: HTREEITEM) {
    send(h, TVM_EXPAND, TVE_EXPAND as usize, item);
}

// ---- dialogs ----
fn file_dialog(owner: HWND, save: bool, initial: &str, filter: &str) -> Option<std::path::PathBuf> {
    let mut buf = vec![0u16; 32768];
    for (d, s) in buf.iter_mut().zip(initial.encode_utf16().take(32000)) {
        *d = s;
    }
    let filter = w(&filter.replace('|', "\0"));
    let mut o: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    o.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    o.hwndOwner = owner;
    o.lpstrFilter = filter.as_ptr();
    o.lpstrFile = buf.as_mut_ptr();
    o.nMaxFile = buf.len() as u32;
    o.Flags = OFN_NOCHANGEDIR | OFN_HIDEREADONLY | if save { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST };
    let ok = unsafe { if save { GetSaveFileNameW(&mut o) } else { GetOpenFileNameW(&mut o) } } != 0;
    ok.then(|| from_w(&buf).into())
}

pub fn open_file(owner: HWND, filter: &str) -> Option<std::path::PathBuf> {
    file_dialog(owner, false, "", filter)
}

pub fn save_file(owner: HWND, initial: &str, filter: &str) -> Option<std::path::PathBuf> {
    file_dialog(owner, true, initial, filter)
}

thread_local!(static PROMPT: Cell<i32> = const { Cell::new(0) }); // 0 open, 1 OK, 2 cancel

unsafe extern "system" fn prompt_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND if (wp & 0xffff) == IDOK as usize || (wp & 0xffff) == IDCANCEL as usize => {
            PROMPT.set(if (wp & 0xffff) == IDOK as usize { 1 } else { 2 });
            0
        }
        WM_CLOSE => {
            PROMPT.set(2);
            0
        }
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

/// A modal one-line input box. None = cancelled.
pub fn prompt(owner: HWND, title: &str, initial: &str) -> Option<String> {
    let h = window("wintools-prompt", title, 420, 140, prompt_proc, WS_POPUP | WS_CAPTION | WS_SYSMENU, WS_EX_DLGMODALFRAME);
    // not id 1: that is IDOK, and the edit's focus notice would press it
    let edit = ctl(h, "EDIT", initial, WS_TABSTOP | ES_AUTOHSCROLL as u32, WS_EX_CLIENTEDGE, 100);
    send(edit, EM_SETLIMITTEXT, 0x10000, 0);
    let ok = ctl(h, "BUTTON", "OK", WS_TABSTOP | BS_DEFPUSHBUTTON as u32, 0, IDOK as usize);
    let no = ctl(h, "BUTTON", winrust_common::t!("Отмена", "Cancel"), WS_TABSTOP, 0, IDCANCEL as usize);
    let (cx, cy) = client(h);
    place(edit, px(12), px(16), cx - px(24), px(24));
    place(ok, cx - px(196), cy - px(40), px(90), px(28));
    place(no, cx - px(100), cy - px(40), px(90), px(28));
    theme::attach(h);
    PROMPT.set(0);
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(owner, &mut r);
        SetWindowPos(h, null_mut(), r.left + px(80), r.top + px(80), 0, 0, SWP_NOSIZE | SWP_NOZORDER);
        EnableWindow(owner, 0);
        crate::anim::open(h);
        ShowWindow(h, SW_SHOW);
        SetFocus(edit);
        send(edit, EM_SETSEL, 0, -1);
        let mut m: MSG = std::mem::zeroed();
        while PROMPT.get() == 0 && GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(h, &m) == 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        let r = (PROMPT.get() == 1).then(|| text(edit));
        EnableWindow(owner, 1);
        DestroyWindow(h);
        SetForegroundWindow(owner);
        r
    }
}

pub const MAIN: u32 = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN;

/// How theme paints a push button.
pub const KIND_TAB: usize = 1;
pub const KIND_FLAT: usize = 2;
pub const KIND_FLAT_STRIP: usize = 3; // flat, on the darker tab strip
pub const KIND_ACCENT: usize = 4;

pub fn set_kind(button: HWND, kind: usize) {
    unsafe { SetPropW(button, w("wr-kind").as_ptr(), kind as HANDLE) };
}

/// Restarts this tool as administrator and closes the current window.
pub fn elevate(main: HWND, tool: &str) {
    let Ok(exe) = std::env::current_exe() else { return };
    let (verb, exe, tool) = (w("runas"), w(&exe.display().to_string()), w(tool));
    let code = unsafe { windows_sys::Win32::UI::Shell::ShellExecuteW(main, verb.as_ptr(), exe.as_ptr(), tool.as_ptr(), null(), SW_SHOW) };
    if code as isize > 32 {
        unsafe { DestroyWindow(main) };
    }
}
