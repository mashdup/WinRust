//! Win+V without Explorer (#171): the bar listens to the clipboard and keeps the last texts and images copied;
//! Win+V opens a Windows 11-style clipboard panel with multi-line text cards, image previews, pin/unpin,
//! individual remove, and clear all (preserving pinned entries). In memory only: nothing is written to disk,
//! and copies a password manager marks as private are not kept.
use std::{
    cell::{Cell, RefCell},
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const MAX: usize = 25;
const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const MAX_IMAGE_BYTES: usize = 24 * 1024 * 1024;
const MAX_TOTAL_IMAGE_BYTES: usize = 64 * 1024 * 1024;

// Panel layout in logical pixels (scaled by crate::sc).
const PANEL_W: i32 = 356;
const PANEL_MAX_H: i32 = 474;
const HEAD_H: i32 = 64;
const PAD_X: i32 = 14;
const CARD_GAP: i32 = 8;
const TEXT_CARD_H: i32 = 76;
const IMG_CARD_H: i32 = 108;
const BTN_SZ: i32 = 26;
const EMPTY_H: i32 = 168;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    Text(String),
    Image { dib: Vec<u8>, w: i32, h: i32 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub content: Content,
    pub pinned: bool,
}

impl Entry {
    fn image_bytes(&self) -> usize {
        match &self.content {
            Content::Image { dib, .. } => dib.len(),
            Content::Text(_) => 0,
        }
    }

    fn card_height(&self) -> i32 {
        match self.content {
            Content::Text(_) => TEXT_CARD_H,
            Content::Image { .. } => IMG_CARD_H,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Close,
    Clear,
    Card(usize),
    Remove(usize),
    Pin(usize),
}

struct PanelState {
    hwnd: HWND,
    bar: HWND,
    target: HWND,
    scroll: i32,
    sel: usize,
    hover: Option<Hit>,
    tracking: bool,
}

thread_local! {
    static HIST: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
    static PANEL: RefCell<Option<PanelState>> = const { RefCell::new(None) };
    static CLASS_READY: Cell<bool> = const { Cell::new(false) };
}

/// Starts listening (WM_CLIPBOARDUPDATE comes to `bar`).
pub unsafe fn init(bar: HWND) {
    AddClipboardFormatListener(bar);
}

fn dib_dims(dib: &[u8]) -> Option<(i32, i32)> {
    if dib.len() < 40 {
        return None;
    }
    let header_size = u32::from_le_bytes(dib[0..4].try_into().ok()?);
    if header_size < 40 {
        return None;
    }
    let w = i32::from_le_bytes(dib[4..8].try_into().ok()?);
    let h = i32::from_le_bytes(dib[8..12].try_into().ok()?).saturating_abs();
    (w > 0 && h > 0).then_some((w, h))
}

fn dib_pixel_offset(dib: &[u8]) -> Option<usize> {
    if dib.len() < 40 {
        return None;
    }
    let header_size = u32::from_le_bytes(dib[0..4].try_into().ok()?) as usize;
    let bpp = u16::from_le_bytes(dib[14..16].try_into().ok()?);
    let compression = u32::from_le_bytes(dib[16..20].try_into().ok()?);
    let clr_used = u32::from_le_bytes(dib[32..36].try_into().ok()?) as usize;
    let mut off = header_size;
    // BI_BITFIELDS (3) on a 40-byte BITMAPINFOHEADER stores 3 DWORD color masks right after the header.
    if header_size == 40 && compression == 3 {
        off += 12;
    }
    let palette = if clr_used != 0 {
        clr_used * 4
    } else if bpp <= 8 {
        (1usize << bpp) * 4
    } else {
        0
    };
    off = off.checked_add(palette)?;
    (off < dib.len()).then_some(off)
}

/// Microsoft's `CanIncludeInClipboardHistory` format carries a DWORD: 0 forbids saving, non-zero allows it.
fn allows_history(dword_bytes: Option<&[u8]>) -> bool {
    match dword_bytes {
        Some(b) if b.len() >= 4 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) != 0,
        _ => true,
    }
}

fn trim(v: &mut Vec<Entry>) {
    // Keep pinned entries intact while enforcing MAX on unpinned history.
    while v.len() > MAX {
        if let Some(pos) = v.iter().rposition(|e| !e.pinned) {
            v.remove(pos);
        } else {
            v.truncate(MAX);
            break;
        }
    }
    // Bound total in-memory image bytes by dropping oldest unpinned images first.
    let mut total: usize = v.iter().map(Entry::image_bytes).sum();
    while total > MAX_TOTAL_IMAGE_BYTES {
        if let Some(pos) = v.iter().rposition(|e| !e.pinned && matches!(e.content, Content::Image { .. })) {
            total -= v[pos].image_bytes();
            v.remove(pos);
        } else {
            break;
        }
    }
}

/// The newest copy goes on top; a repeat moves up instead of appearing twice while keeping its pin state.
pub fn push(v: &mut Vec<Entry>, content: Content) {
    match &content {
        Content::Text(s) if s.trim().is_empty() => return,
        Content::Image { dib, w, h } if dib.is_empty() || dib.len() > MAX_IMAGE_BYTES || *w <= 0 || *h <= 0 => return,
        _ => {}
    }
    let was_pinned = if let Some(pos) = v.iter().position(|e| e.content == content) {
        v.remove(pos).pinned
    } else {
        false
    };
    v.insert(0, Entry { content, pinned: was_pinned });
    trim(v);
}

/// Toggles pin on `idx` in place without reordering the list.
pub fn toggle_pin(v: &mut [Entry], idx: usize) {
    if let Some(entry) = v.get_mut(idx) {
        entry.pinned = !entry.pinned;
    }
}

/// Removes a single entry by index.
pub fn remove(v: &mut Vec<Entry>, idx: usize) {
    if idx < v.len() {
        v.remove(idx);
    }
}

/// Clears all unpinned entries, leaving pinned items untouched (matches Windows 11).
pub fn clear(v: &mut Vec<Entry>) {
    v.retain(|e| e.pinned);
}

fn format(name: &str) -> u32 {
    let w: Vec<u16> = name.encode_utf16().chain([0]).collect();
    unsafe { RegisterClipboardFormatW(w.as_ptr()) }
}

/// WM_CLIPBOARDUPDATE: keeps the new text or image, unless the copying app asked clipboard history not to keep it.
pub unsafe fn on_update(bar: HWND) {
    let excluded = ["ExcludeClipboardContentFromMonitorProcessing", "Clipboard Viewer Ignore"].iter().any(|f| IsClipboardFormatAvailable(format(f)) != 0);
    let has_text = IsClipboardFormatAvailable(CF_UNICODETEXT) != 0;
    let has_dib = IsClipboardFormatAvailable(CF_DIB) != 0;
    if excluded || (!has_text && !has_dib) || OpenClipboard(bar) == 0 {
        return;
    }
    let can_include_fmt = format("CanIncludeInClipboardHistory");
    let mut allowed = true;
    if IsClipboardFormatAvailable(can_include_fmt) != 0 {
        let h = GetClipboardData(can_include_fmt);
        if !h.is_null() {
            let len = GlobalSize(h as _);
            let p = GlobalLock(h as _) as *const u8;
            if !p.is_null() {
                allowed = allows_history(Some(std::slice::from_raw_parts(p, len.min(4))));
                GlobalUnlock(h as _);
            }
        }
    }
    let mut captured = None;
    if allowed && has_text {
        let h = GetClipboardData(CF_UNICODETEXT);
        if !h.is_null() {
            let p = GlobalLock(h as _) as *const u16;
            if !p.is_null() {
                let n = (0..GlobalSize(h as _) / 2).take_while(|&i| *p.add(i) != 0).count();
                let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
                GlobalUnlock(h as _);
                if !s.trim().is_empty() {
                    captured = Some(Content::Text(s));
                }
            }
        }
    }
    if allowed && captured.is_none() && has_dib {
        let h = GetClipboardData(CF_DIB);
        if !h.is_null() {
            let len = GlobalSize(h as _);
            if (40..=MAX_IMAGE_BYTES).contains(&len) {
                let p = GlobalLock(h as _) as *const u8;
                if !p.is_null() {
                    let bytes = std::slice::from_raw_parts(p, len).to_vec();
                    GlobalUnlock(h as _);
                    if let Some((w, h)) = dib_dims(&bytes) {
                        captured = Some(Content::Image { dib: bytes, w, h });
                    }
                }
            }
        }
    }
    CloseClipboard();
    if let Some(c) = captured {
        HIST.with_borrow_mut(|v| push(v, c));
        if let Some(hw) = PANEL.with_borrow(|p| p.as_ref().map(|s| s.hwnd)) {
            resize_and_repaint(hw);
        }
    }
}

unsafe fn set_bytes(bar: HWND, fmt: u32, bytes: &[u8]) -> bool {
    let g = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
    if g.is_null() {
        return false;
    }
    let p = GlobalLock(g) as *mut u8;
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
    GlobalUnlock(g);
    if OpenClipboard(bar) == 0 {
        GlobalFree(g);
        return false;
    }
    EmptyClipboard();
    let ok = !SetClipboardData(fmt, g as _).is_null(); // the clipboard owns the memory from here on
    CloseClipboard();
    if !ok {
        GlobalFree(g);
    }
    ok
}

pub(crate) unsafe fn set_text(bar: HWND, s: &str) -> bool {
    let w: Vec<u16> = s.encode_utf16().chain([0]).collect();
    let bytes = std::slice::from_raw_parts(w.as_ptr() as *const u8, w.len() * 2);
    set_bytes(bar, CF_UNICODETEXT, bytes)
}

unsafe fn set_entry(bar: HWND, entry: &Entry) -> bool {
    match &entry.content {
        Content::Text(s) => set_text(bar, s),
        Content::Image { dib, .. } => set_bytes(bar, CF_DIB, dib),
    }
}

/// Text preview formatted cleanly for multi-line card display (collapses excessive blank lines/tabs).
fn preview_text(s: &str) -> String {
    let mut lines = Vec::new();
    for line in s.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            lines.push(trimmed.split_whitespace().collect::<Vec<_>>().join(" "));
            if lines.len() == 4 {
                break;
            }
        }
    }
    let joined = if lines.is_empty() {
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        lines.join("\n")
    };
    if joined.chars().count() > 240 {
        format!("{}…", joined.chars().take(240).collect::<String>())
    } else {
        joined
    }
}

/// Scales `(w, h)` proportionally to fit inside `(max_w, max_h)`.
fn fit_image(w: i32, h: i32, max_w: i32, max_h: i32) -> (i32, i32) {
    if w <= 0 || h <= 0 || max_w <= 0 || max_h <= 0 {
        return (max_w.max(1), max_h.max(1));
    }
    let s = (max_w as f32 / w as f32).min(max_h as f32 / h as f32).min(1.0);
    (((w as f32 * s).round() as i32).max(1), ((h as f32 * s).round() as i32).max(1))
}

/// Clamps a `(w, h)` popup into the monitor's work area `work` with an 8px margin.
fn clamp_to_work(x: i32, y: i32, w: i32, h: i32, work: RECT) -> (i32, i32) {
    let min_x = work.left + 8;
    let max_x = (work.right - w - 8).max(min_x);
    let min_y = work.top + 8;
    let max_y = (work.bottom - h - 8).max(min_y);
    (x.clamp(min_x, max_x), y.clamp(min_y, max_y))
}

/// Logical height of all cards stacked, and panel logical height.
fn content_and_panel_h(v: &[Entry]) -> (i32, i32) {
    if v.is_empty() {
        return (0, HEAD_H + EMPTY_H);
    }
    let cards: i32 = v.iter().map(|e| e.card_height() + CARD_GAP).sum::<i32>() + 6;
    let total = (HEAD_H + cards).clamp(HEAD_H + TEXT_CARD_H + 18, PANEL_MAX_H);
    (cards, total)
}

fn max_scroll(v: &[Entry], panel_h: i32) -> i32 {
    let (content_h, _) = content_and_panel_h(v);
    let view_h = (panel_h - HEAD_H).max(0);
    (content_h - view_h).max(0)
}

fn rc(l: i32, t: i32, r: i32, b: i32) -> RECT {
    RECT { left: crate::sc(l), top: crate::sc(t), right: crate::sc(r), bottom: crate::sc(b) }
}

fn pt_in(r: RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn close_btn_rect() -> RECT {
    rc(PANEL_W - 34, 6, PANEL_W - 10, 26)
}

/// Right edge aligns flush with the clipboard cards (`PANEL_W - PAD_X`).
fn clear_btn_rect() -> RECT {
    rc(PANEL_W - PAD_X - 88, 30, PANEL_W - PAD_X, 56)
}

/// Logical `(top, bottom)` of each card inside the scroll container (before scroll offset).
fn card_spans(v: &[Entry]) -> Vec<(i32, i32)> {
    let mut y = 2;
    v.iter()
        .map(|e| {
            let h = e.card_height();
            let span = (y, y + h);
            y += h + CARD_GAP;
            span
        })
        .collect()
}

fn card_rects(top: i32, bottom: i32, scroll: i32) -> (RECT, RECT, RECT) {
    let t = HEAD_H + top - scroll;
    let b = HEAD_H + bottom - scroll;
    let card = rc(PAD_X, t, PANEL_W - PAD_X, b);
    let rx = PANEL_W - PAD_X - 8 - BTN_SZ;
    let rem = rc(rx, t + 8, rx + BTN_SZ, t + 8 + BTN_SZ);
    let pin = rc(rx, b - 8 - BTN_SZ, rx + BTN_SZ, b - 8);
    (card, rem, pin)
}

fn hit_test(v: &[Entry], scroll: i32, panel_h: i32, x: i32, y: i32) -> Option<Hit> {
    if pt_in(close_btn_rect(), x, y) {
        return Some(Hit::Close);
    }
    if v.iter().any(|e| !e.pinned) && pt_in(clear_btn_rect(), x, y) {
        return Some(Hit::Clear);
    }
    let view_top = crate::sc(HEAD_H);
    let view_bot = crate::sc(panel_h);
    if y < view_top || y >= view_bot {
        return None;
    }
    for (i, (top, bottom)) in card_spans(v).into_iter().enumerate() {
        let (card, rem, pin) = card_rects(top, bottom, scroll);
        if card.bottom <= view_top || card.top >= view_bot {
            continue;
        }
        if pt_in(rem, x, y) {
            return Some(Hit::Remove(i));
        }
        if pt_in(pin, x, y) {
            return Some(Hit::Pin(i));
        }
        if pt_in(card, x, y) {
            return Some(Hit::Card(i));
        }
    }
    None
}

unsafe fn mk_font(px: i32, weight: i32, face: &str) -> HFONT {
    let mut lf: LOGFONTW = zeroed();
    lf.lfHeight = -crate::sc(px);
    lf.lfWeight = weight;
    lf.lfQuality = CLEARTYPE_QUALITY;
    for (dst, src) in lf.lfFaceName.iter_mut().zip(face.encode_utf16()) {
        *dst = src;
    }
    CreateFontIndirectW(&lf)
}

/// Spawns near the mouse cursor, clamped to that cursor's monitor work area (multi-monitor safe).
unsafe fn cursor_origin(pw: i32, ph: i32) -> (i32, i32) {
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    let want_x = pt.x - pw / 2;
    let want_y = pt.y + crate::sc(14);
    if GetMonitorInfoW(mon, &mut mi) != 0 {
        clamp_to_work(want_x, want_y, pw, ph, mi.rcWork)
    } else {
        (want_x.max(8), want_y.max(8))
    }
}

unsafe fn close_panel() {
    if let Some(st) = PANEL.take() {
        if !st.hwnd.is_null() {
            DestroyWindow(st.hwnd);
        }
    }
}

unsafe fn apply_window_style(hw: HWND, pw_px: i32, ph_px: i32) {
    let st = crate::style();
    let dark: i32 = (!st.light()) as i32;
    let _ = DwmSetWindowAttribute(hw, 20, &dark as *const i32 as _, 4);
    let corner: i32 = if st.square() { 1 } else { 2 }; // DWMWCP_DONOTROUND / DWMWCP_ROUND
    let dwm = DwmSetWindowAttribute(hw, 33, &corner as *const i32 as _, 4) == 0;
    if st.square() || dwm {
        SetWindowRgn(hw, null_mut(), 1);
    } else {
        SetWindowRgn(hw, CreateRoundRectRgn(0, 0, pw_px + 1, ph_px + 1, crate::sc(14), crate::sc(14)), 1);
    }
    let border = crate::pal().line;
    let _ = DwmSetWindowAttribute(hw, 34, &border as *const u32 as _, 4);
}

/// Resizes the panel in place, preserving any position the user dragged it to (only clamping if growth overflows).
unsafe fn resize_and_repaint(hw: HWND) {
    let ph = HIST.with_borrow(|v| {
        let (_, ph) = content_and_panel_h(v);
        PANEL.with_borrow_mut(|p| {
            let Some(st) = p.as_mut() else { return };
            let ms = max_scroll(v, ph);
            st.scroll = st.scroll.clamp(0, ms);
            if v.is_empty() {
                st.sel = 0;
            } else {
                st.sel = st.sel.min(v.len() - 1);
            }
        });
        ph
    });
    let (pw_px, ph_px) = (crate::sc(PANEL_W), crate::sc(ph));
    let mut wr: RECT = zeroed();
    if GetWindowRect(hw, &mut wr) != 0 {
        let pt = POINT { x: (wr.left + wr.right) / 2, y: (wr.top + wr.bottom) / 2 };
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(mon, &mut mi) != 0 {
            let (cx, cy) = clamp_to_work(wr.left, wr.top, pw_px, ph_px, mi.rcWork);
            if cx != wr.left || cy != wr.top {
                SetWindowPos(hw, HWND_TOPMOST, cx, cy, pw_px, ph_px, SWP_NOACTIVATE);
            } else {
                SetWindowPos(hw, HWND_TOPMOST, 0, 0, pw_px, ph_px, SWP_NOMOVE | SWP_NOACTIVATE);
            }
        } else {
            SetWindowPos(hw, HWND_TOPMOST, 0, 0, pw_px, ph_px, SWP_NOMOVE | SWP_NOACTIVATE);
        }
    } else {
        SetWindowPos(hw, HWND_TOPMOST, 0, 0, pw_px, ph_px, SWP_NOMOVE | SWP_NOACTIVATE);
    }
    apply_window_style(hw, pw_px, ph_px);
    InvalidateRect(hw, null(), 0);
}

unsafe fn ensure_visible(sel: usize) {
    HIST.with_borrow(|v| {
        let spans = card_spans(v);
        let Some(&(top, bottom)) = spans.get(sel) else { return };
        let (_, ph) = content_and_panel_h(v);
        let view_h = ph - HEAD_H;
        let ms = max_scroll(v, ph);
        PANEL.with_borrow_mut(|p| {
            let Some(st) = p.as_mut() else { return };
            if top < st.scroll {
                st.scroll = top.max(0);
            } else if bottom > st.scroll + view_h {
                st.scroll = (bottom - view_h).clamp(0, ms);
            }
        });
    });
}

unsafe fn paste_index(idx: usize) {
    let picked = HIST.with_borrow(|v| v.get(idx).cloned());
    let ctx = PANEL.with_borrow(|p| p.as_ref().map(|s| (s.bar, s.target)));
    close_panel();
    if let (Some(entry), Some((bar, target))) = (picked, ctx) {
        if set_entry(bar, &entry) && !target.is_null() {
            crate::force_fg(target);
            crate::keys(&[VK_CONTROL, b'V' as u16]);
        }
    }
}

/// Win+V: opens (or toggles closed) the Windows 11-style clipboard history panel near the mouse cursor.
pub unsafe fn show(bar: HWND, _cx: i32) {
    if PANEL.with_borrow(|p| p.is_some()) {
        close_panel();
        return;
    }
    let target = GetForegroundWindow();
    let hi = GetModuleHandleW(null());
    let cls = crate::wide("WinRustClipboard");
    if !CLASS_READY.replace(true) {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: hi,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: cls.as_ptr(),
            ..zeroed()
        };
        RegisterClassW(&wc);
    }
    let (_, ph) = HIST.with_borrow(|v| content_and_panel_h(v));
    let (pw_px, ph_px) = (crate::sc(PANEL_W), crate::sc(ph));
    let (x, y) = cursor_origin(pw_px, ph_px);
    let hw = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        cls.as_ptr(),
        null(),
        WS_POPUP | WS_CLIPCHILDREN,
        x,
        y,
        pw_px,
        ph_px,
        null_mut(),
        null_mut(),
        hi,
        null(),
    );
    if hw.is_null() {
        return;
    }
    apply_window_style(hw, pw_px, ph_px);

    PANEL.set(Some(PanelState { hwnd: hw, bar, target, scroll: 0, sel: 0, hover: None, tracking: false }));
    ShowWindow(hw, SW_SHOW);
    crate::force_fg(hw);
    InvalidateRect(hw, null(), 0);
}

unsafe fn draw_card_border(dc: HDC, r: RECT, fill_c: u32, border_c: u32, border_px: i32, rad: i32) {
    if crate::style().light() && !crate::style().square() {
        crate::fill(dc, RECT { top: r.top + crate::sc(1), bottom: r.bottom + crate::sc(2), ..r }, crate::mix(crate::pal().bg, crate::pal().dim, 0.16), rad);
    }
    crate::fill(dc, r, border_c, rad);
    let inner = RECT {
        left: r.left + border_px,
        top: r.top + border_px,
        right: r.right - border_px,
        bottom: r.bottom - border_px,
    };
    if inner.right > inner.left && inner.bottom > inner.top {
        crate::fill(dc, inner, fill_c, (rad - border_px).max(0));
    }
}

unsafe fn draw_dib_preview(dc: HDC, dib: &[u8], w: i32, h: i32, dst: RECT) {
    let Some(px_off) = dib_pixel_offset(dib) else { return };
    let (dw, dh) = fit_image(w, h, dst.right - dst.left, dst.bottom - dst.top);
    let left = dst.left;
    let top = dst.top + ((dst.bottom - dst.top) - dh) / 2;
    let img_rc = RECT { left, top, right: left + dw, bottom: top + dh };

    let saved = SaveDC(dc);
    if !crate::style().square() {
        let rgn = CreateRoundRectRgn(img_rc.left, img_rc.top, img_rc.right + 1, img_rc.bottom + 1, crate::sc(8), crate::sc(8));
        if !rgn.is_null() {
            ExtSelectClipRgn(dc, rgn, RGN_AND);
            DeleteObject(rgn);
        }
    }
    SetStretchBltMode(dc, HALFTONE);
    SetBrushOrgEx(dc, 0, 0, null_mut());
    StretchDIBits(
        dc,
        img_rc.left,
        img_rc.top,
        dw,
        dh,
        0,
        0,
        w,
        h,
        dib.as_ptr().add(px_off) as *const _,
        dib.as_ptr() as *const BITMAPINFO,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
    RestoreDC(dc, saved);
}

unsafe fn paint(hw: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let wdc = BeginPaint(hw, &mut ps);
    let mut cr: RECT = zeroed();
    GetClientRect(hw, &mut cr);
    let (w, h) = (cr.right.max(1), cr.bottom.max(1));

    let dc = CreateCompatibleDC(wdc);
    let bmp = CreateCompatibleBitmap(wdc, w, h);
    let old_bmp = SelectObject(dc, bmp);
    SetBkMode(dc, TRANSPARENT as i32);

    let p = crate::pal();
    let light = crate::style().light();
    let bg = p.bg;
    let card_bg = winrust_common::style::card();
    let card_hover = if light { crate::mix(card_bg, p.accent, 0.06) } else { crate::mix(card_bg, p.text, 0.05) };
    let card_edge = if light { crate::mix(bg, p.line, 0.9) } else { crate::mix(card_bg, p.text, 0.08) };

    let outer_edge = if light { crate::mix(bg, p.dim, 0.3) } else { crate::mix(bg, p.text, 0.12) };
    crate::fill(dc, cr, outer_edge, 0);
    let inner_cr = RECT { left: 1, top: 1, right: (w - 1).max(1), bottom: (h - 1).max(1) };
    crate::fill(dc, inner_cr, bg, 0);
    winrust_common::style::backdrop(dc, inner_cr, crate::sc(100) as f32 / 100.0);

    let ui = winrust_common::style::ui_face();
    let ico = winrust_common::style::icon_face();
    let f_title = mk_font(15, FW_SEMIBOLD as i32, ui);
    let f_body = mk_font(13, FW_NORMAL as i32, ui);
    let f_small = mk_font(11, FW_NORMAL as i32, ui);
    let f_btn = mk_font(12, FW_MEDIUM as i32, ui);
    let f_glyph = mk_font(13, FW_NORMAL as i32, ico);
    let f_glyph_lg = mk_font(16, FW_NORMAL as i32, ico);

    let (scroll, sel, hover) = PANEL.with_borrow(|st| st.as_ref().map_or((0, 0, None), |s| (s.scroll, s.sel, s.hover)));

    // Top drag pill handle (matches Windows 11 clipboard flyout).
    crate::fill(dc, rc(PANEL_W / 2 - 18, 10, PANEL_W / 2 + 18, 13), crate::mix(bg, p.dim, 0.45), crate::sc(3));

    // Close × button at top-right.
    let close_rc = close_btn_rect();
    if hover == Some(Hit::Close) {
        crate::fill(dc, close_rc, crate::mix(bg, p.text, 0.10), crate::sc(6));
    }
    SelectObject(dc, f_glyph);
    crate::text(dc, "\u{E711}", close_rc, if hover == Some(Hit::Close) { p.text } else { p.dim }, DT_CENTER);

    // Header row: Clipboard icon + title on left, "Clear all" flush with card right edge.
    SelectObject(dc, f_glyph_lg);
    crate::text(dc, "\u{E77F}", rc(PAD_X, 30, PAD_X + 22, 56), p.accent, DT_CENTER);
    SelectObject(dc, f_title);
    let title = winrust_common::t!("Буфер обмена", "Clipboard", ja: "クリップボード", pt: "Área de transferência", zh: "剪贴板", es: "Portapapeles", de: "Zwischenablage", fr: "Presse-papiers", tr: "Pano", tw: "剪貼簿");
    crate::text(dc, title, rc(PAD_X + 26, 30, PANEL_W - PAD_X - 96, 56), p.text, DT_LEFT);

    HIST.with_borrow(|v| {
        if !v.is_empty() {
            let clr_rc = clear_btn_rect();
            let has_unpinned = v.iter().any(|e| !e.pinned);
            let clr_label = winrust_common::t!("Очистить всё", "Clear all", ja: "すべてクリア", pt: "Limpar tudo", zh: "全部清除", es: "Borrar todo", de: "Alle löschen", fr: "Tout effacer", tr: "Hepsini temizle", tw: "全部清除");
            let hot = has_unpinned && hover == Some(Hit::Clear);
            let cfill = if hot { crate::mix(card_bg, p.text, 0.08) } else { card_bg };
            draw_card_border(dc, clr_rc, cfill, card_edge, 1, crate::sc(6));
            SelectObject(dc, f_btn);
            crate::text(dc, clr_label, clr_rc, if has_unpinned { p.text } else { p.dim }, DT_CENTER);
        }

        let (_, panel_h) = content_and_panel_h(v);
        if v.is_empty() {
            SelectObject(dc, f_glyph_lg);
            crate::text(dc, "\u{E77F}", rc(0, HEAD_H + 30, PANEL_W, HEAD_H + 62), p.dim, DT_CENTER);
            SelectObject(dc, f_title);
            let empty_t = winrust_common::t!("Буфер обмена пуст", "Nothing here yet", ja: "履歴は空です", pt: "Nada aqui ainda", zh: "剪贴板为空", es: "El portapapeles está vacío", de: "Zwischenablage ist leer", fr: "Presse-papiers vide", tr: "Pano geçmişi boş", tw: "剪貼簿是空的");
            crate::text(dc, empty_t, rc(PAD_X, HEAD_H + 66, PANEL_W - PAD_X, HEAD_H + 92), p.text, DT_CENTER);
            SelectObject(dc, f_small);
            let empty_s = winrust_common::t!("Скопируйте текст или сделайте скриншот (Win+Shift+S)", "Copy text or press Win+Shift+S to save an image", ja: "テキストのコピーや Win+Shift+S で画像を保存できます", pt: "Copie texto ou use Win+Shift+S para salvar uma imagem", zh: "复制文本或按 Win+Shift+S 截取图片", es: "Copia texto o pulsa Win+Shift+S para guardar una imagen", de: "Text kopieren oder Win+Shift+S für ein Bild drücken", fr: "Copiez du texte ou utilisez Win+Shift+S pour une image", tr: "Metin kopyala veya Win+Shift+S ile görsel yakala", tw: "複製文字或按 Win+Shift+S 擷取圖片");
            let mut sr = rc(PAD_X + 12, HEAD_H + 96, PANEL_W - PAD_X - 12, HEAD_H + 146);
            SetTextColor(dc, p.dim);
            let ws = crate::wide(empty_s);
            DrawTextW(dc, ws.as_ptr(), -1, &mut sr, DT_CENTER | DT_WORDBREAK | DT_NOPREFIX);
            return;
        }

        // Clip card list strictly below the header so scrolling never bleeds over the title.
        let view_top = crate::sc(HEAD_H);
        let view_bot = h - crate::sc(6);
        let saved = SaveDC(dc);
        IntersectClipRect(dc, 0, view_top, w, view_bot);

        for (i, (top, bottom)) in card_spans(v).into_iter().enumerate() {
            let (card, rem_rc, pin_rc) = card_rects(top, bottom, scroll);
            if card.bottom <= view_top || card.top >= view_bot {
                continue;
            }
            let entry = &v[i];
            let is_sel = i == sel;
            let is_hot = matches!(hover, Some(Hit::Card(j) | Hit::Remove(j) | Hit::Pin(j)) if j == i);
            let bg_c = if is_hot { card_hover } else { card_bg };
            let (b_col, b_px) = if is_sel { (p.accent, crate::sc(2).max(2)) } else { (card_edge, 1) };
            draw_card_border(dc, card, bg_c, b_col, b_px, crate::sc(10));

            let content_r = RECT {
                left: card.left + crate::sc(12),
                top: card.top + crate::sc(9),
                right: rem_rc.left - crate::sc(8),
                bottom: card.bottom - crate::sc(9),
            };
            match &entry.content {
                Content::Text(s) => {
                    SelectObject(dc, f_body);
                    SetTextColor(dc, p.text);
                    let mut tr = content_r;
                    let wt = crate::wide(&preview_text(s));
                    DrawTextW(dc, wt.as_ptr(), -1, &mut tr, DT_LEFT | DT_TOP | DT_WORDBREAK | DT_END_ELLIPSIS | DT_NOPREFIX);
                }
                Content::Image { dib, w: iw, h: ih } => {
                    let img_area = RECT { bottom: content_r.bottom - crate::sc(16), ..content_r };
                    draw_dib_preview(dc, dib, *iw, *ih, img_area);
                    SelectObject(dc, f_small);
                    let dim_rc = RECT { top: content_r.bottom - crate::sc(15), ..content_r };
                    let tag = winrust_common::t!("Изображение", "Image", ja: "画像", pt: "Imagem", zh: "图片", es: "Imagen", de: "Bild", fr: "Image", tr: "Görsel", tw: "圖片");
                    crate::text(dc, &format!("{tag} · {iw}×{ih}"), dim_rc, p.dim, DT_LEFT);
                }
            }

            // Right-column action buttons: Remove (×) on top, Pin on bottom (matching Win11 layout).
            let rem_hot = hover == Some(Hit::Remove(i));
            if rem_hot {
                crate::fill(dc, rem_rc, crate::mix(bg_c, crate::BAD, 0.22), crate::sc(6));
            }
            SelectObject(dc, f_glyph);
            crate::text(dc, "\u{E711}", rem_rc, if rem_hot { crate::BAD } else { p.dim }, DT_CENTER);

            let pin_hot = hover == Some(Hit::Pin(i));
            if entry.pinned {
                crate::fill(dc, pin_rc, crate::mix(bg_c, p.accent, if pin_hot { 0.28 } else { 0.16 }), crate::sc(6));
            } else if pin_hot {
                crate::fill(dc, pin_rc, crate::mix(bg_c, p.text, 0.10), crate::sc(6));
            }
            // \u{E718} = Pin (angled), \u{E840} = Pinned (solid/upright) in Segoe MDL2 / Fluent Icons.
            crate::text(dc, if entry.pinned { "\u{E840}" } else { "\u{E718}" }, pin_rc, if entry.pinned { p.accent } else if pin_hot { p.text } else { p.dim }, DT_CENTER);
        }

        // Subtle scrollbar thumb when content exceeds viewport.
        let ms = max_scroll(v, panel_h);
        if ms > 0 {
            let (content_h, _) = content_and_panel_h(v);
            let track_t = view_top + crate::sc(4);
            let track_h = (view_bot - track_t - crate::sc(4)).max(1);
            let thumb_h = ((track_h as f32 * (panel_h - HEAD_H) as f32 / content_h.max(1) as f32) as i32).clamp(crate::sc(24), track_h);
            let thumb_y = track_t + ((track_h - thumb_h) as f32 * (scroll as f32 / ms as f32)) as i32;
            let bar_rc = RECT { left: w - crate::sc(6), top: thumb_y, right: w - crate::sc(3), bottom: thumb_y + thumb_h };
            crate::fill(dc, bar_rc, crate::mix(bg, p.dim, 0.55), crate::sc(3));
        }

        RestoreDC(dc, saved);
    });

    BitBlt(wdc, 0, 0, w, h, dc, 0, 0, SRCCOPY);
    for f in [f_title, f_body, f_small, f_btn, f_glyph, f_glyph_lg] {
        DeleteObject(f as _);
    }
    SelectObject(dc, old_bmp);
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(hw, &ps);
}

unsafe fn current_hit(x: i32, y: i32) -> Option<Hit> {
    HIST.with_borrow(|v| {
        let (_, ph) = content_and_panel_h(v);
        let scroll = PANEL.with_borrow(|p| p.as_ref().map_or(0, |s| s.scroll));
        hit_test(v, scroll, ph, x, y)
    })
}

unsafe fn on_key(hw: HWND, vk: u16) {
    let len = HIST.with_borrow(Vec::len);
    match vk {
        VK_ESCAPE => close_panel(),
        VK_UP if len > 0 => {
            let next = PANEL.with_borrow_mut(|p| {
                let st = p.as_mut()?;
                st.sel = st.sel.saturating_sub(1);
                Some(st.sel)
            });
            if let Some(s) = next {
                ensure_visible(s);
                InvalidateRect(hw, null(), 0);
            }
        }
        VK_DOWN if len > 0 => {
            let next = PANEL.with_borrow_mut(|p| {
                let st = p.as_mut()?;
                st.sel = (st.sel + 1).min(len - 1);
                Some(st.sel)
            });
            if let Some(s) = next {
                ensure_visible(s);
                InvalidateRect(hw, null(), 0);
            }
        }
        VK_RETURN if len > 0 => {
            if let Some(s) = PANEL.with_borrow(|p| p.as_ref().map(|st| st.sel)) {
                paste_index(s);
            }
        }
        VK_DELETE if len > 0 => {
            if let Some(s) = PANEL.with_borrow(|p| p.as_ref().map(|st| st.sel)) {
                HIST.with_borrow_mut(|v| remove(v, s));
                resize_and_repaint(hw);
            }
        }
        _ => {}
    }
}

unsafe extern "system" fn proc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = (lp & 0xffff) as i16 as i32;
    let y = ((lp >> 16) & 0xffff) as i16 as i32;
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            paint(hw);
            0
        }
        WM_ACTIVATE => {
            if (wp & 0xffff) == WA_INACTIVE as usize {
                close_panel();
            }
            0
        }
        WM_MOUSEMOVE => {
            let hit = current_hit(x, y);
            let mut need_paint = false;
            PANEL.with_borrow_mut(|p| {
                if let Some(st) = p.as_mut() {
                    if !st.tracking {
                        let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hw, dwHoverTime: 0 };
                        TrackMouseEvent(&mut tme);
                        st.tracking = true;
                    }
                    if st.hover != hit {
                        st.hover = hit;
                        need_paint = true;
                    }
                }
            });
            if need_paint {
                InvalidateRect(hw, null(), 0);
            }
            0
        }
        crate::WM_MOUSELEAVE => {
            PANEL.with_borrow_mut(|p| {
                if let Some(st) = p.as_mut() {
                    st.tracking = false;
                    st.hover = None;
                }
            });
            InvalidateRect(hw, null(), 0);
            0
        }
        WM_LBUTTONDOWN => {
            // Clicking empty space in the header lets the user drag the panel smoothly.
            if current_hit(x, y).is_none() && y < crate::sc(HEAD_H) {
                ReleaseCapture();
                SendMessageW(hw, WM_NCLBUTTONDOWN, HTCAPTION as WPARAM, 0);
            }
            0
        }
        WM_LBUTTONUP => {
            match current_hit(x, y) {
                Some(Hit::Close) => close_panel(),
                Some(Hit::Clear) => {
                    HIST.with_borrow_mut(clear);
                    resize_and_repaint(hw);
                }
                Some(Hit::Remove(i)) => {
                    HIST.with_borrow_mut(|v| remove(v, i));
                    resize_and_repaint(hw);
                }
                Some(Hit::Pin(i)) => {
                    HIST.with_borrow_mut(|v| toggle_pin(v, i));
                    resize_and_repaint(hw);
                }
                Some(Hit::Card(i)) => paste_index(i),
                None => {}
            }
            0
        }
        WM_RBUTTONUP => {
            if let Some(Hit::Card(i) | Hit::Pin(i) | Hit::Remove(i)) = current_hit(x, y) {
                HIST.with_borrow_mut(|v| toggle_pin(v, i));
                resize_and_repaint(hw);
            }
            0
        }
        WM_MBUTTONUP => {
            if let Some(Hit::Card(i) | Hit::Pin(i) | Hit::Remove(i)) = current_hit(x, y) {
                HIST.with_borrow_mut(|v| remove(v, i));
                resize_and_repaint(hw);
            }
            0
        }
        WM_MOUSEWHEEL => {
            let delta = (wp >> 16) as i16 as i32;
            HIST.with_borrow(|v| {
                let (_, ph) = content_and_panel_h(v);
                let ms = max_scroll(v, ph);
                PANEL.with_borrow_mut(|p| {
                    if let Some(st) = p.as_mut() {
                        st.scroll = (st.scroll - delta / 3).clamp(0, ms);
                    }
                });
            });
            InvalidateRect(hw, null(), 0);
            0
        }
        WM_KEYDOWN => {
            on_key(hw, wp as u16);
            0
        }
        WM_DESTROY => {
            PANEL.with_borrow_mut(|p| {
                if p.as_ref().is_some_and(|s| s.hwnd == hw) {
                    *p = None;
                }
            });
            0
        }
        _ => DefWindowProcW(hw, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_dib(w: i32, h: i32, fill: u8) -> Vec<u8> {
        let mut b = vec![0u8; 64];
        b[0..4].copy_from_slice(&40u32.to_le_bytes());
        b[4..8].copy_from_slice(&w.to_le_bytes());
        b[8..12].copy_from_slice(&h.to_le_bytes());
        b[14..16].copy_from_slice(&32u16.to_le_bytes());
        b[40..].fill(fill);
        b
    }

    #[test]
    fn history_keeps_newest_first_without_repeats() {
        let mut v = vec![];
        for s in ["a", "b", "a", " ", "c"] {
            push(&mut v, Content::Text(s.to_string()));
        }
        let texts: Vec<&str> = v.iter().map(|e| match &e.content { Content::Text(s) => s.as_str(), _ => "" }).collect();
        assert_eq!(texts, ["c", "a", "b"]);
        for i in 0..40 {
            push(&mut v, Content::Text(i.to_string()));
        }
        assert_eq!(v.len(), 25);
        assert_eq!(v[0].content, Content::Text("39".into()));
        assert_eq!(preview_text("x\n  y\tz"), "x\ny z");
        assert!(preview_text(&"й".repeat(300)).ends_with('…'));
    }

    #[test]
    fn images_are_stored_deduplicated_and_parsed() {
        let mut v = vec![];
        let d1 = fake_dib(1920, -1080, 1);
        let d2 = fake_dib(800, 600, 2);
        assert_eq!(dib_dims(&d1), Some((1920, 1080)));
        assert_eq!(dib_dims(&d2), Some((800, 600)));
        assert_eq!(dib_dims(&[0u8; 10]), None);
        assert_eq!(dib_pixel_offset(&d1), Some(40));
        assert_eq!(fit_image(1920, 1080, 200, 100), (178, 100));

        push(&mut v, Content::Image { dib: d1.clone(), w: 1920, h: 1080 });
        push(&mut v, Content::Text("hello".into()));
        push(&mut v, Content::Image { dib: d1.clone(), w: 1920, h: 1080 });
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].content, Content::Image { dib: d1, w: 1920, h: 1080 });
    }

    #[test]
    fn pin_stays_in_place_and_clear_never_wipes_pinned_items() {
        let mut v = vec![];
        push(&mut v, Content::Text("one".into()));
        push(&mut v, Content::Text("two".into()));
        push(&mut v, Content::Text("three".into()));
        // Order: three (0), two (1), one (2) -> pin "one" stays at index 2
        toggle_pin(&mut v, 2);
        assert!(v[2].pinned);
        assert_eq!(v[0].content, Content::Text("three".into()));
        assert_eq!(v[2].content, Content::Text("one".into()));

        // New copy goes to index 0; pinned "one" shifts down naturally and stays pinned
        push(&mut v, Content::Text("four".into()));
        assert_eq!(v[0].content, Content::Text("four".into()));
        assert_eq!(v[3].content, Content::Text("one".into()));
        assert!(v[3].pinned);

        // Remove "four"
        remove(&mut v, 0);
        assert_eq!(v[0].content, Content::Text("three".into()));

        // Clear removes unpinned items and NEVER wipes pinned items even if clicked again
        clear(&mut v);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].content, Content::Text("one".into()));
        clear(&mut v);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].content, Content::Text("one".into()));
    }

    #[test]
    fn can_include_in_clipboard_history_respects_dword_value() {
        assert!(!allows_history(Some(&0u32.to_le_bytes())));
        assert!(allows_history(Some(&1u32.to_le_bytes())));
        assert!(allows_history(None));
        assert!(allows_history(Some(&[0, 0])));
    }

    #[test]
    fn clamp_to_work_keeps_panel_on_cursor_monitor() {
        // Secondary monitor to the right: x = 1920..3840, y = 0..1040
        let work = RECT { left: 1920, top: 0, right: 3840, bottom: 1040 };
        assert_eq!(clamp_to_work(2500, 400, 356, 300, work), (2500, 400));
        assert_eq!(clamp_to_work(3700, 900, 356, 300, work), (3476, 732));
        assert_eq!(clamp_to_work(1900, -20, 356, 300, work), (1928, 8));
    }
}
