//! Win+. / Win+; without Explorer (#581): borderless Windows 11 Fluent emoji & symbol picker.
//! Captures the foreground window, anchors near the caret (falling back to cursor), and injects the picked
//! UTF-16 code units via `SendInput(KEYEVENTF_UNICODE)` without touching the clipboard.
use super::*;
use std::cell::{Cell, RefCell};
use std::sync::Once;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, ClientToScreen, CreateCompatibleDC, CreateDIBSection, CreateFontW,
    CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    FF_DONTCARE, FillRect, GetMonitorInfoW, HBITMAP, HFONT, MONITOR_DEFAULTTONEAREST,
    MONITORINFO, MonitorFromPoint, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, SelectObject,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GUITHREADINFO, GetCursorPos, GetGUIThreadInfo, GetWindowThreadProcessId, HTCAPTION,
    WM_NCLBUTTONDOWN,
};

#[path = "emoji_data.rs"]
mod emoji_data;
use emoji_data::EMOJIS;

const W_DP: i32 = 340;
const H_DP: i32 = 428;
const COLS: usize = 7;
const MRU_CAP: usize = 14;

#[derive(Clone, Copy)]
pub(super) struct Entry {
    pub ch: &'static str,
    pub name: &'static str,
    pub kw: &'static str,
    pub cat: u8,
}

const CATS: [(&str, &str); 10] = [
    ("🕘", "Most recently used"),
    ("😀", "Smileys & emotion"),
    ("👍", "People & body"),
    ("🦊", "Animals & nature"),
    ("🍕", "Food & drink"),
    ("🚀", "Travel & places"),
    ("⚽", "Activities"),
    ("💻", "Objects"),
    ("✨", "Symbols"),
    ("🏁", "Flags"),
];

const SYMBOLS: &[Entry] = &[
    // Punctuation & quotes
    Entry { ch: "—", name: "em dash", kw: "dash punctuation long", cat: 0 },
    Entry { ch: "–", name: "en dash", kw: "dash range", cat: 0 },
    Entry { ch: "…", name: "ellipsis", kw: "dots three", cat: 0 },
    Entry { ch: "•", name: "bullet", kw: "dot list", cat: 0 },
    Entry { ch: "·", name: "middle dot", kw: "interpunct dot", cat: 0 },
    Entry { ch: "«", name: "left guillemet", kw: "quote angle", cat: 0 },
    Entry { ch: "»", name: "right guillemet", kw: "quote angle", cat: 0 },
    Entry { ch: "“", name: "left double quote", kw: "quote smart", cat: 0 },
    Entry { ch: "”", name: "right double quote", kw: "quote smart", cat: 0 },
    Entry { ch: "‘", name: "left single quote", kw: "quote apostrophe", cat: 0 },
    Entry { ch: "’", name: "right single quote", kw: "quote apostrophe", cat: 0 },
    Entry { ch: "§", name: "section sign", kw: "legal paragraph", cat: 0 },
    Entry { ch: "¶", name: "pilcrow", kw: "paragraph", cat: 0 },
    Entry { ch: "†", name: "dagger", kw: "footnote", cat: 0 },
    Entry { ch: "‡", name: "double dagger", kw: "footnote", cat: 0 },
    Entry { ch: "¡", name: "inverted exclamation", kw: "spanish punctuation", cat: 0 },
    Entry { ch: "¿", name: "inverted question", kw: "spanish punctuation", cat: 0 },
    Entry { ch: "№", name: "numero sign", kw: "number", cat: 0 },
    Entry { ch: "©", name: "copyright", kw: "legal", cat: 0 },
    Entry { ch: "®", name: "registered", kw: "legal trademark", cat: 0 },
    Entry { ch: "™", name: "trademark", kw: "legal", cat: 0 },
    // Currency
    Entry { ch: "$", name: "dollar", kw: "currency money usd", cat: 0 },
    Entry { ch: "¢", name: "cent", kw: "currency money", cat: 0 },
    Entry { ch: "€", name: "euro", kw: "currency money eur", cat: 0 },
    Entry { ch: "£", name: "pound", kw: "currency money gbp", cat: 0 },
    Entry { ch: "¥", name: "yen", kw: "currency money jpy cny", cat: 0 },
    Entry { ch: "₹", name: "indian rupee", kw: "currency money inr", cat: 0 },
    Entry { ch: "৳", name: "taka", kw: "currency money bdt bangladesh", cat: 0 },
    Entry { ch: "₩", name: "won", kw: "currency money krw", cat: 0 },
    Entry { ch: "₽", name: "ruble", kw: "currency money rub", cat: 0 },
    Entry { ch: "₿", name: "bitcoin", kw: "currency crypto btc", cat: 0 },
    // Arrows
    Entry { ch: "→", name: "right arrow", kw: "arrow next", cat: 0 },
    Entry { ch: "←", name: "left arrow", kw: "arrow back", cat: 0 },
    Entry { ch: "↑", name: "up arrow", kw: "arrow up", cat: 0 },
    Entry { ch: "↓", name: "down arrow", kw: "arrow down", cat: 0 },
    Entry { ch: "↔", name: "left right arrow", kw: "arrow both", cat: 0 },
    Entry { ch: "↕", name: "up down arrow", kw: "arrow vertical", cat: 0 },
    Entry { ch: "↗", name: "north east arrow", kw: "arrow external", cat: 0 },
    Entry { ch: "↘", name: "south east arrow", kw: "arrow diagonal", cat: 0 },
    Entry { ch: "↙", name: "south west arrow", kw: "arrow diagonal", cat: 0 },
    Entry { ch: "↖", name: "north west arrow", kw: "arrow diagonal", cat: 0 },
    Entry { ch: "⇒", name: "right double arrow", kw: "implies arrow", cat: 0 },
    Entry { ch: "⇐", name: "left double arrow", kw: "implies arrow", cat: 0 },
    Entry { ch: "⇔", name: "left right double arrow", kw: "iff arrow", cat: 0 },
    Entry { ch: "↵", name: "return arrow", kw: "enter newline", cat: 0 },
    // Math & Greek
    Entry { ch: "°", name: "degree", kw: "temp angle", cat: 0 },
    Entry { ch: "±", name: "plus minus", kw: "math", cat: 0 },
    Entry { ch: "×", name: "multiply", kw: "times math", cat: 0 },
    Entry { ch: "÷", name: "divide", kw: "math", cat: 0 },
    Entry { ch: "≠", name: "not equal", kw: "math code", cat: 0 },
    Entry { ch: "≈", name: "almost equal", kw: "approx math", cat: 0 },
    Entry { ch: "≤", name: "less or equal", kw: "math", cat: 0 },
    Entry { ch: "≥", name: "greater or equal", kw: "math", cat: 0 },
    Entry { ch: "∞", name: "infinity", kw: "math forever", cat: 0 },
    Entry { ch: "√", name: "square root", kw: "math radical", cat: 0 },
    Entry { ch: "∑", name: "summation", kw: "math sigma sum", cat: 0 },
    Entry { ch: "∫", name: "integral", kw: "math calculus", cat: 0 },
    Entry { ch: "π", name: "pi", kw: "math greek", cat: 0 },
    Entry { ch: "Δ", name: "delta", kw: "math change greek", cat: 0 },
    Entry { ch: "μ", name: "micro mu", kw: "math greek unit", cat: 0 },
    Entry { ch: "Ω", name: "omega ohm", kw: "math greek", cat: 0 },
    Entry { ch: "‰", name: "per mille", kw: "percent math", cat: 0 },
    Entry { ch: "¼", name: "one quarter", kw: "fraction math", cat: 0 },
    Entry { ch: "½", name: "one half", kw: "fraction math", cat: 0 },
    Entry { ch: "¾", name: "three quarters", kw: "fraction math", cat: 0 },
    Entry { ch: "¹", name: "superscript one", kw: "power math", cat: 0 },
    Entry { ch: "²", name: "superscript two", kw: "squared power math", cat: 0 },
    Entry { ch: "³", name: "superscript three", kw: "cubed power math", cat: 0 },
    // Shapes, checks & misc
    Entry { ch: "✓", name: "check mark", kw: "tick done", cat: 0 },
    Entry { ch: "✔", name: "heavy check mark", kw: "tick done", cat: 0 },
    Entry { ch: "✕", name: "cross", kw: "close x", cat: 0 },
    Entry { ch: "★", name: "black star", kw: "star rating", cat: 0 },
    Entry { ch: "☆", name: "white star", kw: "star outline", cat: 0 },
    Entry { ch: "●", name: "black circle", kw: "dot shape", cat: 0 },
    Entry { ch: "○", name: "white circle", kw: "ring shape", cat: 0 },
    Entry { ch: "■", name: "black square", kw: "box shape", cat: 0 },
    Entry { ch: "□", name: "white square", kw: "box shape", cat: 0 },
    Entry { ch: "▲", name: "up triangle", kw: "shape", cat: 0 },
    Entry { ch: "▼", name: "down triangle", kw: "shape", cat: 0 },
    Entry { ch: "◆", name: "black diamond", kw: "shape", cat: 0 },
    Entry { ch: "◇", name: "white diamond", kw: "shape", cat: 0 },
    Entry { ch: "♥", name: "heart suit", kw: "cards love", cat: 0 },
    Entry { ch: "♠", name: "spade suit", kw: "cards", cat: 0 },
    Entry { ch: "♣", name: "club suit", kw: "cards", cat: 0 },
    Entry { ch: "♦", name: "diamond suit", kw: "cards", cat: 0 },
    Entry { ch: "♪", name: "eighth note", kw: "music", cat: 0 },
    Entry { ch: "♫", name: "beamed notes", kw: "music", cat: 0 },
];

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Close,
    Grip,
    Mode(bool), // false = emoji, true = symbols
    Cat(u8),
    Pick(usize),
    Quick(usize),
    Search,
}

thread_local! {
    static HW: Cell<HWND> = const { Cell::new(null_mut()) };
    static TARGET: Cell<HWND> = const { Cell::new(null_mut()) };
    static SYM_MODE: Cell<bool> = const { Cell::new(false) };
    static CAT: Cell<u8> = const { Cell::new(1) };
    static SEL: Cell<usize> = const { Cell::new(0) };
    static SCROLL: Cell<usize> = const { Cell::new(0) };
    static VISIBLE_ROWS: Cell<usize> = const { Cell::new(4) };
    static HOVER: Cell<Option<Hit>> = const { Cell::new(None) };
    static SEL_ALL: Cell<bool> = const { Cell::new(false) };
    static QUERY: RefCell<String> = const { RefCell::new(String::new()) };
    static MRU: RefCell<Vec<&'static str>> = RefCell::new(vec!["🔥", "👍", "😂", "🎉", "❤️", "🦀", "🚀"]);
    static HITS: RefCell<Vec<(RECT, Hit)>> = const { RefCell::new(Vec::new()) };
}

fn push_mru(v: &mut Vec<&'static str>, ch: &'static str) {
    v.retain(|&x| x != ch);
    v.insert(0, ch);
    v.truncate(MRU_CAP);
}

fn filter_items(sym_mode: bool, cat: u8, query: &str, mru: &[&'static str]) -> Vec<&'static str> {
    let q = query.trim().to_ascii_lowercase();
    let pool = if sym_mode { SYMBOLS } else { EMOJIS };
    if !q.is_empty() {
        return pool
            .iter()
            .filter(|e| e.name.contains(&q) || e.kw.contains(&q))
            .map(|e| e.ch)
            .collect();
    }
    if sym_mode {
        return SYMBOLS.iter().map(|e| e.ch).collect();
    }
    if cat == 0 {
        return mru.to_vec();
    }
    EMOJIS.iter().filter(|e| e.cat == cat).map(|e| e.ch).collect()
}

fn utf16_inputs(s: &str) -> Vec<INPUT> {
    let mut out = Vec::new();
    for code in s.encode_utf16() {
        for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
            let mut inp: INPUT = unsafe { zeroed() };
            inp.r#type = INPUT_KEYBOARD;
            inp.Anonymous = INPUT_0 {
                ki: KEYBDINPUT { wVk: 0, wScan: code, dwFlags: flags, time: 0, dwExtraInfo: 0 },
            };
            out.push(inp);
        }
    }
    out
}

fn clamp_to_work(x: i32, y: i32, w: i32, h: i32, work: RECT) -> (i32, i32) {
    let min_x = work.left + 8;
    let max_x = (work.right - w - 8).max(min_x);
    let min_y = work.top + 8;
    let max_y = (work.bottom - h - 8).max(min_y);
    (x.clamp(min_x, max_x), y.clamp(min_y, max_y))
}

unsafe fn anchor_pos(target: HWND, w: i32, h: i32) -> (i32, i32) {
    let mut pt = POINT { x: 0, y: 0 };
    let mut found = false;
    if !target.is_null() {
        let tid = GetWindowThreadProcessId(target, null_mut());
        let mut gui: GUITHREADINFO = zeroed();
        gui.cbSize = size_of::<GUITHREADINFO>() as u32;
        if tid != 0 && GetGUIThreadInfo(tid, &mut gui) != 0 && !gui.hwndFocus.is_null() {
            let rc = gui.rcCaret;
            if rc.right > rc.left || rc.bottom > rc.top {
                pt = POINT { x: rc.left, y: rc.bottom + sc(6) };
                if ClientToScreen(gui.hwndFocus, &mut pt) != 0 {
                    found = true;
                }
            }
        }
    }
    if !found {
        GetCursorPos(&mut pt);
        pt.y += sc(14);
    }
    let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(mon, &mut mi) != 0 {
        clamp_to_work(pt.x, pt.y, w, h, mi.rcWork)
    } else {
        (pt.x.max(8), pt.y.max(8))
    }
}

unsafe fn make_font(px: i32, face: &str, weight: i32) -> HFONT {
    let f = wide(face);
    CreateFontW(
        -px, 0, 0, 0, weight, 0, 0, 0,
        DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32, CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32, (DEFAULT_PITCH | FF_DONTCARE) as u32, f.as_ptr(),
    )
}

unsafe fn close_picker() {
    let hw = HW.get();
    if !hw.is_null() {
        ShowWindow(hw, SW_HIDE);
    }
}

unsafe fn pick_char(ch: &'static str) {
    let target = TARGET.get();
    close_picker();
    if !SYM_MODE.get() {
        MRU.with_borrow_mut(|v| push_mru(v, ch));
    }
    if !target.is_null() && IsWindow(target) != 0 {
        force_fg(target);
        let inputs = utf16_inputs(ch);
        if !inputs.is_empty() {
            SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32);
        }
    }
}

fn entry_name(sym_mode: bool, ch: &str) -> &'static str {
    let pool = if sym_mode { SYMBOLS } else { EMOJIS };
    pool.iter().find(|e| e.ch == ch).map(|e| e.name).unwrap_or("")
}

fn current_items() -> Vec<&'static str> {
    QUERY.with_borrow(|q| MRU.with_borrow(|mru| filter_items(SYM_MODE.get(), CAT.get(), q, mru)))
}


struct ColorRenderer {
    rt: windows::Win32::Graphics::Direct2D::ID2D1DCRenderTarget,
    brush: windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
    fmt_grid: windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    fmt_tab: windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    px_grid: i32,
}

impl ColorRenderer {
    unsafe fn new(px_grid: i32, px_tab: i32) -> Option<Self> {
        use windows::core::w;
        use windows::Win32::Graphics::Direct2D::Common::{
            D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
        };
        use windows::Win32::Graphics::Direct2D::{
            D2D1CreateFactory, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
            D2D1_RENDER_TARGET_TYPE_DEFAULT, ID2D1Factory,
        };
        use windows::Win32::Graphics::DirectWrite::{
            DWriteCreateFactory, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
            DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_REGULAR,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, IDWriteFactory,
        };
        use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let rt = factory.CreateDCRenderTarget(&props).ok()?;
        let brush = rt
            .CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }, None)
            .ok()?;
        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let make_fmt = |px: i32| -> Option<windows::Win32::Graphics::DirectWrite::IDWriteTextFormat> {
            let f = dw
                .CreateTextFormat(
                    w!("Segoe UI Emoji"),
                    None,
                    DWRITE_FONT_WEIGHT_REGULAR,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    px as f32,
                    w!(""),
                )
                .ok()?;
            let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            Some(f)
        };
        Some(Self {
            rt,
            brush,
            fmt_grid: make_fmt(px_grid)?,
            fmt_tab: make_fmt(px_tab)?,
            px_grid,
        })
    }
}

thread_local! {
    static D2D: RefCell<Option<ColorRenderer>> = const { RefCell::new(None) };
}

unsafe fn draw_color_emojis(mem: HDC, rc: &RECT, draws: &[(&str, RECT, bool, u32)]) -> bool {
    use windows::Win32::Foundation::RECT as WRECT;
    use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
    use windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT;
    use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;
    use windows::Win32::Graphics::Gdi::HDC as WHDC;

    if draws.is_empty() {
        return true;
    }
    let px_grid = sc(20);
    let px_tab = sc(14);
    D2D.with_borrow_mut(|slot| {
        if slot.as_ref().is_none_or(|c| c.px_grid != px_grid) {
            *slot = ColorRenderer::new(px_grid, px_tab);
        }
        let Some(cr) = slot.as_ref() else { return false };
        let wrc = WRECT { left: rc.left, top: rc.top, right: rc.right, bottom: rc.bottom };
        if cr.rt.BindDC(WHDC(mem as _), &wrc).is_err() {
            return false;
        }
        cr.rt.BeginDraw();
        for &(ch, r, is_tab, col) in draws {
            let color = D2D1_COLOR_F {
                r: (col & 0xFF) as f32 / 255.0,
                g: ((col >> 8) & 0xFF) as f32 / 255.0,
                b: ((col >> 16) & 0xFF) as f32 / 255.0,
                a: 1.0,
            };
            cr.brush.SetColor(&color);
            let utf16: Vec<u16> = ch.encode_utf16().collect();
            let fmt = if is_tab { &cr.fmt_tab } else { &cr.fmt_grid };
            let dr = D2D_RECT_F {
                left: r.left as f32,
                top: r.top as f32,
                right: r.right as f32,
                bottom: r.bottom as f32,
            };
            cr.rt.DrawText(
                &utf16,
                fmt,
                &dr,
                &cr.brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        cr.rt.EndDraw(None, None).is_ok()
    })
}

unsafe fn paint(hw: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let hdc = BeginPaint(hw, &mut ps);
    let mut rc: RECT = zeroed();
    GetClientRect(hw, &mut rc);
    let (w, h) = (rc.right, rc.bottom);

    let mem = CreateCompatibleDC(hdc);
    let mut bi: BITMAPINFO = zeroed();
    bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -h;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    let mut bits = null_mut();
    let bmp: HBITMAP = CreateDIBSection(mem, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    let ob = SelectObject(mem, bmp as _);
    SetBkMode(mem, TRANSPARENT as i32);

    let p = pal();
    let bg_br = CreateSolidBrush(p.bg);
    FillRect(mem, &rc, bg_br);
    DeleteObject(bg_br as _);

    let f_ui = make_font(sc(12), ui_face(), 400);
    let f_sec = make_font(sc(11), ui_face(), 600);
    let f_sym = make_font(sc(16), ui_face(), 500);
    let f_emoji = make_font(sc(20), "Segoe UI Emoji", 400);
    let f_tab = make_font(sc(14), "Segoe UI Emoji", 400);

    HITS.with_borrow_mut(|v| v.clear());
    let push_hit = |r: RECT, hit: Hit| {
        HITS.with_borrow_mut(|v| v.push((r, hit)));
    };

    let hov = HOVER.get();
    let sym_mode = SYM_MODE.get();
    let cat = CAT.get();
    let sel = SEL.get();
    let scroll = SCROLL.get();

    // Drag grip pill + Close button
    let grip = RECT { left: (w - sc(36)) / 2, top: sc(8), right: (w + sc(36)) / 2, bottom: sc(12) };
    fill(mem, grip, mix(p.bg, p.dim, 0.55), sc(4));
    push_hit(RECT { left: 0, top: 0, right: w - sc(36), bottom: sc(20) }, Hit::Grip);

    let close_r = RECT { left: w - sc(32), top: sc(6), right: w - sc(8), bottom: sc(28) };
    if hov == Some(Hit::Close) {
        fill(mem, close_r, p.hover, sc(6));
    }
    SelectObject(mem, f_ui as _);
    text(mem, "✕", close_r, p.dim, DT_CENTER);
    push_hit(close_r, Hit::Close);

    let mut color_draws: Vec<(&str, RECT, bool, u32)> = Vec::new();

    // Mode tabs: Emoji (color icon via Direct2D) / Symbols
    let tab_y = sc(24);
    let tab_h = sc(28);
    let tab_w = sc(92);
    let t1 = RECT { left: w / 2 - tab_w - sc(4), top: tab_y, right: w / 2 - sc(4), bottom: tab_y + tab_h };
    let t2 = RECT { left: w / 2 + sc(4), top: tab_y, right: w / 2 + tab_w + sc(4), bottom: tab_y + tab_h };
    for (r, is_sym) in [(t1, false), (t2, true)] {
        let active = sym_mode == is_sym;
        let col = if active { p.text } else { p.dim };
        if hov == Some(Hit::Mode(is_sym)) {
            fill(mem, r, p.hover, sc(6));
        }
        SelectObject(mem, f_ui as _);
        if !is_sym {
            let icon_r = RECT { left: r.left + sc(14), top: r.top, right: r.left + sc(34), bottom: r.bottom - sc(2) };
            let txt_r = RECT { left: r.left + sc(36), top: r.top, right: r.right - sc(8), bottom: r.bottom - sc(2) };
            color_draws.push(("😊", icon_r, true, col));
            text(mem, "Emoji", txt_r, col, DT_LEFT);
        } else {
            text(mem, "Ω  Symbols", r, col, DT_CENTER);
        }
        if active {
            let pill = RECT { left: (r.left + r.right) / 2 - sc(10), top: r.bottom - sc(3), right: (r.left + r.right) / 2 + sc(10), bottom: r.bottom };
            fill(mem, pill, p.accent, sc(3));
        }
        push_hit(r, Hit::Mode(is_sym));
    }

    // WinUI 3 Search Box (subtle hairline + 2px accent bottom stroke + caret/selection)
    let sr = RECT { left: sc(12), top: sc(58), right: w - sc(12), bottom: sc(88) };
    fill(mem, sr, mix(p.bg, p.text, 0.06), sc(6));
    let accent_line = RECT { left: sr.left + sc(2), top: sr.bottom - sc(2), right: sr.right - sc(2), bottom: sr.bottom };
    fill(mem, accent_line, p.accent, sc(2));
    push_hit(sr, Hit::Search);
    SelectObject(mem, f_ui as _);
    let sel_all = SEL_ALL.get();
    QUERY.with_borrow(|q| {
        let txt_r = RECT { left: sr.left + sc(10), top: sr.top, right: sr.right - sc(28), bottom: sr.bottom - sc(2) };
        let caret_top = sr.top + sc(6);
        let caret_bot = sr.bottom - sc(7);
        if q.is_empty() {
            let ph = if sym_mode { "Search symbols" } else { "Search emoji" };
            text(mem, ph, txt_r, p.dim, DT_LEFT);
            fill(mem, RECT { left: txt_r.left, top: caret_top, right: txt_r.left + sc(1).max(1), bottom: caret_bot }, p.text, 0);
        } else {
            let tw = text_size(mem, f_ui, q).0.min((txt_r.right - txt_r.left).max(0));
            if sel_all {
                fill(mem, RECT { left: txt_r.left - sc(1), top: caret_top - sc(1), right: txt_r.left + tw + sc(1), bottom: caret_bot + sc(1) }, mix(p.bg, p.accent, 0.45), sc(3));
            }
            text(mem, q, txt_r, p.text, DT_LEFT);
            if !sel_all {
                let cx = (txt_r.left + tw + sc(1)).min(txt_r.right - sc(1));
                fill(mem, RECT { left: cx, top: caret_top, right: cx + sc(1).max(1), bottom: caret_bot }, p.text, 0);
            }
        }
    });
    text(mem, "⌕", RECT { left: sr.right - sc(24), top: sr.top, right: sr.right - sc(6), bottom: sr.bottom }, p.dim, DT_CENTER);

    // Content area
    let mut y = sc(98);
    let status_h = sc(20);
    let strip_top = if sym_mode { h } else { h - sc(40) };
    let footer_top = strip_top - status_h;
    let pad_x = sc(12);
    let cell_w = (w - pad_x * 2) / COLS as i32;
    let cell_h = sc(38);
    let query_empty = QUERY.with_borrow(|q| q.is_empty());

    if !sym_mode && query_empty && cat != 0 {
        SelectObject(mem, f_sec as _);
        text(mem, "Most recently used", RECT { left: pad_x + sc(4), top: y, right: w - pad_x, bottom: y + sc(18) }, p.dim, DT_LEFT);
        y += sc(20);
        MRU.with_borrow(|mru| {
            for (i, ch) in mru.iter().take(COLS).enumerate() {
                let cx = pad_x + i as i32 * cell_w;
                let cr = RECT { left: cx, top: y, right: cx + cell_w, bottom: y + cell_h };
                if hov == Some(Hit::Quick(i)) {
                    fill(mem, cr, p.hover, sc(6));
                }
                color_draws.push((ch, cr, false, p.text));
                push_hit(cr, Hit::Quick(i));
            }
        });
        y += cell_h + sc(8);
    }

    let sec_title = if !query_empty {
        "Search results"
    } else if sym_mode {
        "General punctuation & symbols"
    } else {
        CATS[cat as usize].1
    };
    SelectObject(mem, f_sec as _);
    text(mem, sec_title, RECT { left: pad_x + sc(4), top: y, right: w - pad_x, bottom: y + sc(18) }, p.dim, DT_LEFT);
    y += sc(20);

    let items = current_items();
    let max_rows = ((footer_top - y) / cell_h).max(1) as usize;
    VISIBLE_ROWS.set(max_rows);
    let start_idx = scroll * COLS;
    SelectObject(mem, if sym_mode { f_sym } else { f_emoji } as _);
    if items.is_empty() {
        SelectObject(mem, f_ui as _);
        text(mem, "No results", RECT { left: pad_x, top: y + sc(16), right: w - pad_x, bottom: y + sc(44) }, p.dim, DT_CENTER);
    } else {
        for (slot, ch) in items.iter().skip(start_idx).take(max_rows * COLS).enumerate() {
            let idx = start_idx + slot;
            let row = slot / COLS;
            let col = slot % COLS;
            let cx = pad_x + col as i32 * cell_w;
            let cy = y + row as i32 * cell_h;
            let cr = RECT { left: cx, top: cy, right: cx + cell_w, bottom: cy + cell_h };
            if idx == sel || hov == Some(Hit::Pick(idx)) {
                fill(mem, cr, p.hover, sc(6));
            }
            if sym_mode {
                text(mem, ch, cr, p.text, DT_CENTER);
            } else {
                color_draws.push((ch, cr, false, p.text));
            }
            push_hit(cr, Hit::Pick(idx));
        }
    }

    // Subtle 1-line hovered/selected name readout (especially helpful for Windows 2-letter flag codes)
    let active_ch = match hov {
        Some(Hit::Quick(i)) => MRU.with_borrow(|m| m.get(i).copied()),
        Some(Hit::Pick(i)) => items.get(i).copied(),
        _ => items.get(sel).copied(),
    };
    if let Some(ch) = active_ch {
        let label = entry_name(sym_mode, ch);
        if !label.is_empty() {
            SelectObject(mem, f_sec as _);
            text(mem, label, RECT { left: pad_x + sc(4), top: footer_top, right: w - pad_x, bottom: strip_top }, p.dim, DT_LEFT);
        }
    }

    // Bottom category strip (Emoji mode)
    if !sym_mode {
        let strip = RECT { left: 0, top: strip_top, right: w, bottom: h };
        fill(mem, strip, mix(p.bg, p.text, 0.03), 0);
        let cw = (w - sc(16)) / CATS.len() as i32;
        SelectObject(mem, f_tab as _);
        for (i, (icon, _)) in CATS.iter().enumerate() {
            let ci = i as u8;
            let r = RECT { left: sc(8) + i as i32 * cw, top: strip_top + sc(4), right: sc(8) + (i as i32 + 1) * cw, bottom: h - sc(4) };
            let active = query_empty && cat == ci;
            if hov == Some(Hit::Cat(ci)) {
                fill(mem, r, p.hover, sc(6));
            }
            color_draws.push((icon, r, true, if active { p.text } else { p.dim }));
            if active {
                let pill = RECT { left: (r.left + r.right) / 2 - sc(8), top: r.bottom - sc(3), right: (r.left + r.right) / 2 + sc(8), bottom: r.bottom };
                fill(mem, pill, p.accent, sc(3));
            }
            push_hit(r, Hit::Cat(ci));
        }
    }

    if !draw_color_emojis(mem, &rc, &color_draws) {
        for &(ch, r, is_tab, col) in &color_draws {
            SelectObject(mem, if is_tab { f_tab } else { f_emoji } as _);
            text(mem, ch, r, col, DT_CENTER);
        }
    }

    BitBlt(hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
    SelectObject(mem, ob);
    DeleteObject(bmp as _);
    DeleteDC(mem);
    for f in [f_ui, f_sec, f_sym, f_emoji, f_tab] {
        DeleteObject(f as _);
    }
    EndPaint(hw, &ps);
}

unsafe fn hit_at(pt: POINT) -> Option<Hit> {
    HITS.with_borrow(|v| {
        v.iter().rev().find(|(r, _)| pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom).map(|(_, h)| *h)
    })
}

unsafe extern "system" fn wnd_proc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint(hw);
            0
        }
        WM_ACTIVATE if (wp & 0xFFFF) == 0 => {
            close_picker();
            0
        }
        WM_MOUSEMOVE => {
            let pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y: ((lp >> 16) & 0xFFFF) as i16 as i32 };
            let next = hit_at(pt);
            if next != HOVER.get() {
                HOVER.set(next);
                InvalidateRect(hw, null(), 0);
            }
            0
        }
        WM_LBUTTONDOWN => {
            let pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y: ((lp >> 16) & 0xFFFF) as i16 as i32 };
            match hit_at(pt) {
                Some(Hit::Close) => close_picker(),
                Some(Hit::Grip) => {
                    ReleaseCapture();
                    SendMessageW(hw, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
                }
                Some(Hit::Search) => {
                    if SEL_ALL.replace(false) {
                        InvalidateRect(hw, null(), 0);
                    }
                }
                Some(Hit::Mode(sym)) => {
                    SYM_MODE.set(sym);
                    SEL.set(0);
                    SCROLL.set(0);
                    SEL_ALL.set(false);
                    QUERY.with_borrow_mut(|q| q.clear());
                    InvalidateRect(hw, null(), 0);
                }
                Some(Hit::Cat(c)) => {
                    CAT.set(c);
                    SEL.set(0);
                    SCROLL.set(0);
                    SEL_ALL.set(false);
                    QUERY.with_borrow_mut(|q| q.clear());
                    InvalidateRect(hw, null(), 0);
                }
                Some(Hit::Quick(i)) => {
                    if let Some(ch) = MRU.with_borrow(|v| v.get(i).copied()) {
                        pick_char(ch);
                    }
                }
                Some(Hit::Pick(i)) => {
                    if let Some(ch) = current_items().get(i).copied() {
                        pick_char(ch);
                    }
                }
                None => {}
            }
            0
        }
        WM_MOUSEWHEEL => {
            let up = (wp >> 16) as i16 > 0;
            let total_rows = current_items().len().div_ceil(COLS);
            let vis = VISIBLE_ROWS.get();
            let cur = SCROLL.get();
            let next = if up { cur.saturating_sub(3) } else { (cur + 3).min(total_rows.saturating_sub(vis)) };
            if next != cur {
                SCROLL.set(next);
                InvalidateRect(hw, null(), 0);
            }
            0
        }
        WM_KEYDOWN => {
            let items = current_items();
            let n = items.len();
            match wp as u16 {
                VK_ESCAPE => close_picker(),
                VK_DELETE => {
                    let had = SEL_ALL.replace(false) || QUERY.with_borrow(|q| !q.is_empty());
                    if had {
                        QUERY.with_borrow_mut(|q| q.clear());
                        SEL.set(0);
                        SCROLL.set(0);
                        InvalidateRect(hw, null(), 0);
                    }
                }
                VK_RETURN if n > 0 => {
                    let idx = SEL.get().min(n - 1);
                    pick_char(items[idx]);
                }
                VK_LEFT if n > 0 => {
                    SEL.set(SEL.get().saturating_sub(1));
                    InvalidateRect(hw, null(), 0);
                }
                VK_RIGHT if n > 0 => {
                    SEL.set((SEL.get() + 1).min(n - 1));
                    InvalidateRect(hw, null(), 0);
                }
                VK_UP if n > 0 => {
                    let s = SEL.get().saturating_sub(COLS);
                    SEL.set(s);
                    SCROLL.set(SCROLL.get().min(s / COLS));
                    InvalidateRect(hw, null(), 0);
                }
                VK_DOWN if n > 0 => {
                    let s = (SEL.get() + COLS).min(n - 1);
                    SEL.set(s);
                    let row = s / COLS;
                    let vis = VISIBLE_ROWS.get();
                    if row >= SCROLL.get() + vis {
                        SCROLL.set(row + 1 - vis);
                    }
                    InvalidateRect(hw, null(), 0);
                }
                _ => {}
            }
            0
        }
        WM_CHAR => {
            let c = wp as u32;
            match c {
                1 => {
                    // Ctrl+A: select entire query
                    if QUERY.with_borrow(|q| !q.is_empty()) {
                        SEL_ALL.set(true);
                        InvalidateRect(hw, null(), 0);
                    }
                }
                127 => {
                    // Ctrl+Backspace: clear query
                    SEL_ALL.set(false);
                    QUERY.with_borrow_mut(|q| q.clear());
                    SEL.set(0);
                    SCROLL.set(0);
                    InvalidateRect(hw, null(), 0);
                }
                8 => {
                    if SEL_ALL.replace(false) {
                        QUERY.with_borrow_mut(|q| q.clear());
                    } else {
                        QUERY.with_borrow_mut(|q| { q.pop(); });
                    }
                    SEL.set(0);
                    SCROLL.set(0);
                    InvalidateRect(hw, null(), 0);
                }
                32.. if c != 127 => {
                    if let Some(ch) = char::from_u32(c) {
                        if SEL_ALL.replace(false) {
                            QUERY.with_borrow_mut(|q| q.clear());
                        }
                        QUERY.with_borrow_mut(|q| q.push(ch));
                        SEL.set(0);
                        SCROLL.set(0);
                        InvalidateRect(hw, null(), 0);
                    }
                }
                _ => {}
            }
            0
        }
        _ => DefWindowProcW(hw, msg, wp, lp),
    }
}

/// Win+. / Win+;: opens the emoji picker near the active caret (or cursor), toggling closed if already open.
pub unsafe fn show() {
    static REG: Once = Once::new();
    let cls = wide("topbar_emoji");
    REG.call_once(|| {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: cls.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..zeroed()
        };
        RegisterClassW(&wc);
    });

    let mut hw = HW.get();
    if !hw.is_null() && IsWindowVisible(hw) != 0 {
        close_picker();
        return;
    }

    let target = GetForegroundWindow();
    TARGET.set(target);
    SEL.set(0);
    SCROLL.set(0);
    HOVER.set(None);
    SEL_ALL.set(false);
    QUERY.with_borrow_mut(|q| q.clear());

    let (w, h) = (sc(W_DP), sc(H_DP));
    if hw.is_null() {
        hw = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            cls.as_ptr(),
            null(),
            WS_POPUP,
            0, 0, w, h,
            null_mut(), null_mut(), GetModuleHandleW(null()), null(),
        );
        if hw.is_null() {
            return;
        }
        HW.set(hw);
        let corner: i32 = 2; // DWMWCP_ROUND
        DwmSetWindowAttribute(hw, 33, &corner as *const i32 as _, 4);
    }

    let (x, y) = anchor_pos(target, w, h);
    SetWindowPos(hw, HWND_TOPMOST, x, y, w, h, SWP_SHOWWINDOW);
    InvalidateRect(hw, null(), 0);
    force_fg(hw);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_matches_keywords_and_names() {
        let mru = ["🔥", "👍"];
        let r = filter_items(false, 1, "crab", &mru);
        assert_eq!(r, vec!["🦀"]);
        assert_eq!(filter_items(false, 0, "", &mru), vec!["🔥", "👍"]);
        assert!(filter_items(true, 0, "arrow", &mru).contains(&"→"));
    }

    #[test]
    fn mru_dedupes_and_caps() {
        let mut v = vec!["🔥", "👍", "😂"];
        push_mru(&mut v, "👍");
        assert_eq!(v, vec!["👍", "🔥", "😂"]);
        for i in 0..EMOJIS.len().min(20) {
            push_mru(&mut v, EMOJIS[i].ch);
        }
        assert_eq!(v.len(), MRU_CAP);
    }

    #[test]
    fn utf16_inputs_handles_surrogate_pairs() {
        let inputs = utf16_inputs("🦀"); // U+1F980 -> 2 UTF-16 code units -> 4 key events
        assert_eq!(inputs.len(), 4);
        assert_eq!(unsafe { inputs[0].Anonymous.ki.dwFlags }, KEYEVENTF_UNICODE);
        assert_eq!(unsafe { inputs[1].Anonymous.ki.dwFlags }, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP);
    }

    #[test]
    fn clamp_to_work_area_stays_on_screen() {
        let work = RECT { left: 0, top: 40, right: 1920, bottom: 1080 };
        assert_eq!(clamp_to_work(1850, 900, 340, 412, work), (1572, 660));
        assert_eq!(clamp_to_work(-20, 0, 340, 412, work), (8, 48));
    }
}
