//! WinRust Agent: a chat window on the desktop that talks to pi over its RPC mode.
//!
//! A plain top-level window (not topmost): app windows cover it, it minimises to the bar like any app,
//! and the agent keeps working while it is hidden — the window is only a view onto the pi process.
//!
//! - pi is started once with `--mode rpc --no-extensions`; prompts go in as JSON lines, and the live
//!   stream (message_update/text_delta, tool_execution_start/end, agent_end, error) is parsed back.
//! - The conversation is painted in the WinRust style (common::style palette): roles, tool calls and
//!   their results; the wheel scrolls, Ctrl+C or the right-click menu copies the whole transcript.
//! - Enter sends, Shift+Enter is a newline; the Send button turns into Stop while pi is working;
//!   New chat / Retry sit under the conversation. Win+C toggles the window.
//! - Size and place: %APPDATA%\WinRust\agent-window.txt. pi path: %APPDATA%\WinRust\agent-pi.txt,
//!   else pi.exe next to agent.exe, else PATH.

#![windows_subsystem = "windows"]
#![allow(unsafe_op_in_unsafe_fn)]

#[macro_use]
extern crate winrust_common;

use std::collections::VecDeque;
use std::ffi::c_void;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::os::windows::process::CommandExt;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_SELECTED, ODT_BUTTON, SetWindowTheme, WM_MOUSELEAVE};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, RegisterHotKey, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, MOD_WIN, VK_CONTROL, VK_RETURN, VK_SHIFT};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use winrust_common::style::{self as st, mix, pal, rgb};

const WM_PI_EVENT: u32 = WM_APP + 1;
const K_AGENT_START: usize = 2;
const K_DELTA: usize = 3;
const K_TOOL_START: usize = 4;
const K_TOOL_END: usize = 5;
const K_DONE: usize = 6;
const K_ERROR: usize = 7;

const HOTKEY_ID: i32 = 1;
const TITLE_H: i32 = 34;
const ID_MIN: i32 = 105;
const ID_MAX: i32 = 106;
const ID_CLOSE: i32 = 107;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const ID_INPUT: i32 = 101;
const ID_SEND: i32 = 102;
const ID_NEW: i32 = 103;
const ID_RETRY: i32 = 104;

const SEP: char = '\u{1f}';

static PI_IN: Mutex<Option<std::process::ChildStdin>> = Mutex::new(None);
// pi events waiting for the UI thread; WM_PI_EVENT is just the wake-up signal
static EVENTS: Mutex<VecDeque<(usize, String)>> = Mutex::new(VecDeque::new());
static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);

static FONT_UI: AtomicIsize = AtomicIsize::new(0);
static FONT_SMALL: AtomicIsize = AtomicIsize::new(0);
static FONT_GLYPH: AtomicIsize = AtomicIsize::new(0);
static HOT_TITLE: AtomicIsize = AtomicIsize::new(0); // hover bits: 0 min, 1 max, 2 close
static BRUSH_INPUT: AtomicIsize = AtomicIsize::new(0);

#[derive(Clone, Copy, PartialEq)]
enum Role { You, Agent, Tool, Error }

struct Block { role: Role, text: String, id: String }

struct Chat {
    blocks: Vec<Block>,
    streaming: bool,
    scroll: i32,
    stick: bool, // follow the end while new text streams in
    width: i32,  // conversation width at the last layout, for scroll clamping between paints
}

static CHAT: Mutex<Chat> = Mutex::new(Chat { blocks: Vec::new(), streaming: false, scroll: 0, stick: true, width: 0 });

fn appdata() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

fn pi_exe() -> PathBuf {
    let cfg = appdata().join("WinRust").join("agent-pi.txt");
    if let Ok(p) = std::fs::read_to_string(&cfg) {
        let p = p.trim().to_string();
        if !p.is_empty() { return PathBuf::from(p); }
    }
    let mut me = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("agent.exe"));
    me.set_file_name("pi.exe");
    if me.exists() { return me; }
    PathBuf::from("pi.exe")
}

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }

fn font_handle(f: &AtomicIsize) -> HFONT { f.load(Relaxed) as HFONT }

// ---------- pi RPC client ----------

fn post_event(kind: usize, text: String) {
    EVENTS.lock().unwrap().push_back((kind, text));
    let h = MAIN_HWND.load(Relaxed);
    if h != 0 { unsafe { PostMessageW(h as HWND, WM_PI_EVENT, 1, 0); } }
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n { return s.to_string(); }
    let mut out: String = s.chars().take(n).collect();
    out.push('…');
    out
}

fn args_preview(args: &serde_json::Value) -> String {
    if let Some(o) = args.as_object() {
        for k in ["command", "path", "file_path", "pattern", "query", "url", "prompt", "text", "name"] {
            if let Some(v) = o.get(k) {
                let s = match v { serde_json::Value::String(s) => s.clone(), other => other.to_string() };
                return truncate(&s.replace(['\r', '\n'], " "), 90);
            }
        }
        if let Some((k, v)) = o.iter().next() {
            let s = match v { serde_json::Value::String(s) => format!("{k}: {s}"), other => format!("{k}: {other}") };
            return truncate(&s.replace(['\r', '\n'], " "), 90);
        }
    }
    String::new()
}

fn result_text(v: &serde_json::Value) -> String {
    v.get("content").and_then(|c| c.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.get("text").and_then(|t| t.as_str())).collect::<Vec<_>>().join(""))
        .unwrap_or_default()
}

fn start_pi() {
    let exe = pi_exe();
    let mut cmd = std::process::Command::new(&exe);
    // --no-extensions: the user's ~/.pi/agent settings may hold TS-pi extensions the Rust pi cannot load
    cmd.arg("--mode").arg("rpc").arg("--no-extensions");
    // --yolo: tools (bash, edit, ...) run without the interactive approval picker this window does not provide.
    // Create %APPDATA%\WinRustgent-safe.txt to leave approvals on (tools will be refused in RPC mode).
    if appdata().join("WinRust").join("agent-safe.txt").exists() == false {
        cmd.arg("--yolo");
    }
    cmd.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    // no console window flashes when pi is spawned from this GUI process (pi itself may run npm etc.)
    cmd.creation_flags(CREATE_NO_WINDOW);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => { post_event(K_ERROR, format!("could not start {} (--mode rpc): {e}", exe.display())); return; }
    };
    *PI_IN.lock().unwrap() = child.stdin.take();
    let stdout = child.stdout.take().unwrap();
    std::thread::spawn(move || {
        let buf = std::io::BufReader::new(stdout);
        for line in buf.lines().flatten() {
            let line = line.trim();
            if line.is_empty() { continue; }
            let v: serde_json::Value = match serde_json::from_str(line) { Ok(v) => v, Err(_) => continue };
            let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
            match ty {
                "agent_start" => post_event(K_AGENT_START, String::new()),
                "message_update" => {
                    // the live stream: assistantMessageEvent.type text_delta carries the chunk in "delta"
                    let ae = v.get("assistantMessageEvent");
                    if ae.and_then(|a| a.get("type")).and_then(|x| x.as_str()) == Some("text_delta") {
                        let t = ae.and_then(|a| a.get("delta")).and_then(|x| x.as_str()).unwrap_or("");
                        if !t.is_empty() { post_event(K_DELTA, t.to_string()); }
                    }
                }
                "text_delta" => {
                    // documented fallback shape: data.text, data.delta, data as string, text
                    let t = v.get("data").and_then(|d| d.get("text").or_else(|| d.get("delta")).and_then(|x| x.as_str()))
                        .or_else(|| v.get("data").and_then(|d| d.as_str()))
                        .or_else(|| v.get("text").and_then(|x| x.as_str()))
                        .unwrap_or("");
                    if !t.is_empty() { post_event(K_DELTA, t.to_string()); }
                }
                "tool_execution_start" => {
                    let id = v.get("toolCallId").and_then(|x| x.as_str()).unwrap_or("").to_string();
                    let name = v.get("toolName").and_then(|x| x.as_str()).unwrap_or("tool");
                    let args = args_preview(v.get("args").unwrap_or(&serde_json::Value::Null));
                    post_event(K_TOOL_START, format!("{id}{SEP}{name}{SEP}{args}"));
                }
                "tool_execution_end" => {
                    let id = v.get("toolCallId").and_then(|x| x.as_str()).unwrap_or("").to_string();
                    let err = v.get("isError").and_then(|x| x.as_bool()).unwrap_or(false);
                    let text = truncate(&result_text(v.get("result").unwrap_or(&serde_json::Value::Null)), 600);
                    post_event(K_TOOL_END, format!("{id}{SEP}{err}{SEP}{text}"));
                }
                "agent_end" => post_event(K_DONE, String::new()),
                "error" => {
                    let m = v.get("message").and_then(|x| x.as_str()).unwrap_or("pi error");
                    post_event(K_ERROR, m.to_string());
                }
                _ => {}
            }
        }
        *PI_IN.lock().unwrap() = None;
        post_event(K_ERROR, t!("процесс pi остановлен", "pi stopped").to_string());
        let _ = child.wait();
    });
}

fn send_frame(frame: String) {
    if PI_IN.lock().unwrap().is_none() { start_pi(); }
    let mut g = PI_IN.lock().unwrap();
    if let Some(w) = g.as_mut() {
        let _ = writeln!(w, "{frame}");
        let _ = w.flush();
    }
    drop(g);
}

static CMD_N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn cmd_id() -> String { format!("ui-{}", CMD_N.fetch_add(1, Relaxed) + 1) }

fn send_prompt(text: &str) {
    send_frame(serde_json::json!({ "id": cmd_id(), "type": "prompt", "message": text }).to_string());
}

// ---------- layout ----------

#[derive(Clone, Copy)]
struct Layout { conv: RECT, input: RECT, send: RECT, newb: RECT, retry: RECT, tmin: RECT, tmax: RECT, tclose: RECT }

fn layout(cw: i32, ch: i32) -> Layout {
    let pad = 10;
    let gap = 8;
    let input_h = 46;
    let send_w = 78;
    let small_h = 24;
    let new_w = 92;
    let retry_w = 72;
    let toolbar_y = ch - pad - input_h - gap - small_h;
    let bw = 44;
    Layout {
        conv: RECT { left: 0, top: TITLE_H, right: cw, bottom: toolbar_y - 6 },
        input: RECT { left: pad, top: ch - pad - input_h, right: cw - pad - send_w - gap, bottom: ch - pad },
        send: RECT { left: cw - pad - send_w, top: ch - pad - input_h, right: cw - pad, bottom: ch - pad },
        newb: RECT { left: pad, top: toolbar_y, right: pad + new_w, bottom: toolbar_y + small_h },
        retry: RECT { left: pad + new_w + 8, top: toolbar_y, right: pad + new_w + 8 + retry_w, bottom: toolbar_y + small_h },
        tclose: RECT { left: cw - bw, top: 0, right: cw, bottom: TITLE_H },
        tmax: RECT { left: cw - 2 * bw, top: 0, right: cw - bw, bottom: TITLE_H },
        tmin: RECT { left: cw - 3 * bw, top: 0, right: cw - 2 * bw, bottom: TITLE_H },
    }
}

// ---------- theme ----------

fn contrast_fg(c: u32) -> u32 {
    let (r, g, b) = (c & 255, (c >> 8) & 255, (c >> 16) & 255);
    if r * 299 + g * 587 + b * 114 > 128_000 { rgb(20, 20, 20) } else { rgb(255, 255, 255) }
}

unsafe fn apply_theme(hwnd: HWND) {
    let light = st::style().light();
    let dark: i32 = (!light) as i32;
    DwmSetWindowAttribute(hwnd, 20, (&dark as *const i32).cast(), 4); // DWMWA_USE_IMMERSIVE_DARK_MODE
    let face: Vec<u16> = match st::style() {
        st::Style::Terminal => wide("Consolas"),
        st::Style::Win98 => wide("Tahoma"),
        _ => wide("Segoe UI"),
    };
    let ui = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32, CLIP_DEFAULT_PRECIS as u32, CLEARTYPE_QUALITY as u32, DEFAULT_PITCH as u32, face.as_ptr());
    let small = CreateFontW(-11, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32, CLIP_DEFAULT_PRECIS as u32, CLEARTYPE_QUALITY as u32, DEFAULT_PITCH as u32, face.as_ptr());
    for f in [FONT_UI.swap(ui as isize, Relaxed), FONT_SMALL.swap(small as isize, Relaxed)] {
        if f != 0 { DeleteObject(f as HGDIOBJ); }
    }
    let gface = wide("Segoe MDL2 Assets");
    let glyph = CreateFontW(-11, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32, CLIP_DEFAULT_PRECIS as u32, CLEARTYPE_QUALITY as u32, DEFAULT_PITCH as u32, gface.as_ptr());
    let oldg = FONT_GLYPH.swap(glyph as isize, Relaxed);
    if oldg != 0 { DeleteObject(oldg as HGDIOBJ); }
    let corner: i32 = 2; // DWMWCP_ROUND
    DwmSetWindowAttribute(hwnd, 33, (&corner as *const i32).cast(), 4);
    let old_brush = BRUSH_INPUT.swap(CreateSolidBrush(mix(pal().bg, pal().text, 0.07)) as isize, Relaxed);
    if old_brush != 0 { DeleteObject(old_brush as HGDIOBJ); }
    let input = GetDlgItem(hwnd, ID_INPUT);
    if !input.is_null() {
        SendMessageW(input, WM_SETFONT, font_handle(&FONT_UI) as usize, 1);
        let theme = if light { wide("Explorer") } else { wide("DarkMode_CFD") };
        SetWindowTheme(input, theme.as_ptr(), null());
    }
    InvalidateRect(hwnd, null(), 1);
}

// ---------- painting the conversation ----------

unsafe fn measure_text(dc: HDC, font: HFONT, text: &str, width: i32) -> i32 {
    if text.is_empty() { return 0; }
    let old = SelectObject(dc, font as HGDIOBJ);
    let mut rc = RECT { left: 0, top: 0, right: width.max(10), bottom: 0 };
    let w = wide(text);
    DrawTextW(dc, w.as_ptr(), -1, &mut rc, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL);
    SelectObject(dc, old);
    (rc.bottom - rc.top).max(0)
}

unsafe fn draw_text(dc: HDC, font: HFONT, color: u32, text: &str, x: i32, y: i32, width: i32, height: i32) {
    if text.is_empty() { return; }
    let old = SelectObject(dc, font as HGDIOBJ);
    SetTextColor(dc, color);
    SetBkMode(dc, TRANSPARENT as i32);
    let mut rc = RECT { left: x, top: y, right: x + width, bottom: y + height };
    let w = wide(text);
    DrawTextW(dc, w.as_ptr(), -1, &mut rc, DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL | DT_NOCLIP);
    SelectObject(dc, old);
}

const HEAD_GAP: i32 = 14; // between blocks
const LABEL_H: i32 = 16;

unsafe fn paint_window(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let screen = BeginPaint(hwnd, &mut ps);
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut cr);
    let (cw, ch) = (cr.right, cr.bottom);
    if cw <= 0 || ch <= 0 { EndPaint(hwnd, &ps); return; }
    let lay = layout(cw, ch);
    let p = pal();

    let mem = CreateCompatibleDC(screen);
    let bmp = CreateCompatibleBitmap(screen, cw, ch);
    let old_bmp = SelectObject(mem, bmp);
    let bg_brush = CreateSolidBrush(p.bg);
    FillRect(mem, &cr, bg_brush);
    DeleteObject(bg_brush as HGDIOBJ);

    // title bar: a slightly lifted strip, a hairline under it and the window title
    let tb = CreateSolidBrush(mix(p.bg, p.text, 0.035));
    let tr = RECT { left: 0, top: 0, right: cw, bottom: TITLE_H };
    FillRect(mem, &tr, tb);
    DeleteObject(tb as HGDIOBJ);
    let hl = CreateSolidBrush(p.line);
    let hr = RECT { left: 0, top: TITLE_H - 1, right: cw, bottom: TITLE_H };
    FillRect(mem, &hr, hl);
    DeleteObject(hl as HGDIOBJ);
    {
        let mut tbuf = vec![0u16; 256];
        let n = GetWindowTextW(hwnd, tbuf.as_mut_ptr(), tbuf.len() as i32);
        let title = String::from_utf16_lossy(&tbuf[..n.max(0) as usize]);
        let oldf = SelectObject(mem, font_handle(&FONT_UI) as HGDIOBJ);
        SetTextColor(mem, p.text);
        SetBkMode(mem, TRANSPARENT as i32);
        let tw = wide(&title);
        let mut trc = RECT { left: 14, top: 0, right: cw - 140, bottom: TITLE_H };
        DrawTextW(mem, tw.as_ptr(), -1, &mut trc, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
        SelectObject(mem, oldf);
    }

    let ui = font_handle(&FONT_UI);
    let small = font_handle(&FONT_SMALL);
    let pad_in = 14;
    let text_w = (lay.conv.right - lay.conv.left - 2 * pad_in).max(60);

    let mut chat = CHAT.lock().unwrap();
    chat.width = text_w;

    // pass 1: total height
    let mut total = pad_in;
    {
        let block_gap = HEAD_GAP;
        for b in &chat.blocks {
            let body_h = if b.role == Role::Tool {
                measure_text(mem, small, &b.text, text_w)
            } else {
                LABEL_H + measure_text(mem, ui, &b.text, text_w)
            };
            total += body_h + block_gap;
        }
        total += pad_in;
    }
    let view_h = lay.conv.bottom - lay.conv.top;
    let max_scroll = (total - view_h).max(0);
    if chat.stick { chat.scroll = max_scroll; }
    chat.scroll = chat.scroll.clamp(0, max_scroll);
    if chat.scroll >= max_scroll { chat.stick = true; }

    // clip to the conversation area
    let saved_dc = SaveDC(mem);
    let rgn = CreateRectRgn(lay.conv.left, lay.conv.top, lay.conv.right, lay.conv.bottom);
    SelectClipRgn(mem, rgn);

    let mut y = lay.conv.top + pad_in - chat.scroll;
    for b in &chat.blocks {
        let (label, label_color, body_font, body_color, body_h) = match b.role {
            Role::You => (t!("Вы", "You", ja: "あなた", pt: "Você", zh: "你"), p.accent, ui, p.text, LABEL_H + measure_text(mem, ui, &b.text, text_w)),
            Role::Agent => (t!("Агент", "Agent", ja: "エージェント", pt: "Agente", zh: "助手"), p.accent, ui, p.text, LABEL_H + measure_text(mem, ui, &b.text, text_w)),
            Role::Tool => ("", p.dim, small, p.dim, measure_text(mem, small, &b.text, text_w)),
            Role::Error => ("!", rgb(255, 99, 88), ui, rgb(255, 120, 110), LABEL_H + measure_text(mem, ui, &b.text, text_w)),
        };
        let block_h = body_h;
        if y + block_h > lay.conv.top && y < lay.conv.bottom {
            let mut by = y;
            if b.role != Role::Tool {
                draw_text(mem, small, label_color, label, lay.conv.left + pad_in, by, text_w, LABEL_H);
                by += LABEL_H;
            }
            let bh = (body_h - if b.role == Role::Tool { 0 } else { LABEL_H }).max(0);
            draw_text(mem, body_font, body_color, &b.text, lay.conv.left + pad_in, by, text_w, bh);
        }
        y += block_h + HEAD_GAP;
    }
    RestoreDC(mem, saved_dc);
    DeleteObject(rgn as HGDIOBJ);

    // input border
    let border = CreateSolidBrush(p.line);
    FrameRect(mem, &lay.input, border);
    DeleteObject(border as HGDIOBJ);

    // scrollbar hint: a thin bar on the right when there is something to scroll
    if max_scroll > 0 {
        let track_h = view_h - 8;
        let bar_h = ((view_h as f32 / total as f32) * track_h as f32).max(24.0) as i32;
        let bar_y = lay.conv.top + 4 + ((chat.scroll as f32 / max_scroll as f32) * (track_h - bar_h) as f32) as i32;
        let sb = CreateSolidBrush(p.line);
        let r = RECT { left: cw - 5, top: bar_y, right: cw - 2, bottom: bar_y + bar_h };
        FillRect(mem, &r, sb);
        DeleteObject(sb as HGDIOBJ);
    }
    drop(chat);

    BitBlt(screen, 0, 0, cw, ch, mem, 0, 0, SRCCOPY);
    SelectObject(mem, old_bmp);
    DeleteObject(bmp as HGDIOBJ);
    DeleteDC(mem);
    EndPaint(hwnd, &ps);
}

// ---------- helper actions ----------

unsafe fn get_text(h: HWND) -> String {
    let n = GetWindowTextLengthW(h);
    let mut buf = vec![0u16; (n + 1) as usize];
    let got = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32);
    String::from_utf16_lossy(&buf[..got.max(0) as usize])
}

unsafe fn copy_all(hwnd: HWND) {
    let text = {
        let chat = CHAT.lock().unwrap();
        let mut out = String::new();
        for b in &chat.blocks {
            match b.role {
                Role::You => out.push_str(&format!("{}: {}\n\n", t!("Вы", "You"), b.text)),
                Role::Agent => out.push_str(&format!("{}: {}\n\n", t!("Агент", "Agent"), b.text)),
                Role::Tool => out.push_str(&format!("{}\n", b.text)),
                Role::Error => out.push_str(&format!("! {}\n\n", b.text)),
            }
        }
        out
    };
    let w = wide(&text);
    unsafe {
        if OpenClipboard(hwnd) == 0 { return; }
        EmptyClipboard();
        let bytes = w.len() * 2;
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if !hmem.is_null() {
            let dst = GlobalLock(hmem);
            if !dst.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr() as *const u8, dst as *mut u8, bytes);
                GlobalUnlock(hmem);
                SetClipboardData(CF_UNICODETEXT as u32, hmem as HANDLE);
            }
        }
        CloseClipboard();
    }
}

unsafe fn update_status(hwnd: HWND) {
    let (streaming, title) = {
        let chat = CHAT.lock().unwrap();
        let t = if chat.streaming { format!("WinRust Agent — {}", t!("работает…", "working…")) } else { "WinRust Agent".to_string() };
        (chat.streaming, t)
    };
    SetWindowTextW(hwnd, wide(&title).as_ptr());
    let label = if streaming { t!("Стоп", "Stop") } else { t!("Отправить", "Send") };
    SetWindowTextW(GetDlgItem(hwnd, ID_SEND), wide(&label).as_ptr());
    InvalidateRect(hwnd, null(), 0);
}

unsafe fn send_current(hwnd: HWND) {
    let input = GetDlgItem(hwnd, ID_INPUT);
    let text = get_text(input).trim().to_string();
    if text.is_empty() { return; }
    SetWindowTextW(input, wide("").as_ptr());
    {
        let mut chat = CHAT.lock().unwrap();
        chat.blocks.push(Block { role: Role::You, text: text.clone(), id: String::new() });
        chat.stick = true;
    }
    send_prompt(&text);
    InvalidateRect(hwnd, null(), 0);
}

unsafe fn apply_event(kind: usize, text: String) {
    let mut chat = CHAT.lock().unwrap();
    match kind {
        K_AGENT_START => {
            chat.blocks.push(Block { role: Role::Agent, text: String::new(), id: String::new() });
            chat.streaming = true;
        }
        K_DELTA => {
            match chat.blocks.last_mut() {
                Some(b) if b.role == Role::Agent => b.text.push_str(&text),
                _ => chat.blocks.push(Block { role: Role::Agent, text, id: String::new() }),
            }
        }
        K_TOOL_START => {
            let mut it = text.splitn(3, SEP);
            let id = it.next().unwrap_or("").to_string();
            let name = it.next().unwrap_or("tool");
            let args = it.next().unwrap_or("");
            let line = if args.is_empty() { format!("⚙ {name}") } else { format!("⚙ {name} · {args}") };
            chat.blocks.push(Block { role: Role::Tool, text: line, id });
        }
        K_TOOL_END => {
            let mut it = text.splitn(3, SEP);
            let id = it.next().unwrap_or("");
            let err = it.next().unwrap_or("false") == "true";
            let result = it.next().unwrap_or("");
            if let Some(b) = chat.blocks.iter_mut().rev().find(|b| b.role == Role::Tool && b.id == id) {
                if err { b.text.push_str("\n✗ "); } else if !result.is_empty() { b.text.push('\n'); }
                if !result.is_empty() { b.text.push_str(result.trim_end()); }
            }
        }
        K_DONE => chat.streaming = false,
        K_ERROR => {
            chat.streaming = false;
            chat.blocks.push(Block { role: Role::Error, text, id: String::new() });
        }
        _ => {}
    }
}

// ---------- window proc ----------

unsafe extern "system" fn input_sub(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    // Enter sends, Shift+Enter is a newline
    if msg == WM_KEYDOWN && wp == VK_RETURN as usize {
        let shift = GetKeyState(VK_SHIFT as i32) < 0;
        if !shift {
            let parent = GetParent(h);
            send_current(parent);
            return 0;
        }
    }
    DefSubclassProc(h, msg, wp, lp)
}

unsafe fn draw_owner_button(dis: &DRAWITEMSTRUCT) {
    let p = pal();
    let id = dis.CtlID as i32;
    let title_bg = mix(p.bg, p.text, 0.035);
    let idx = match id { ID_MIN => 0, ID_MAX => 1, ID_CLOSE => 2, _ => -1 };
    let pressed = dis.itemState & ODS_SELECTED as u32 != 0;
    let is_hot = idx >= 0 && (HOT_TITLE.load(Relaxed) >> idx) & 1 != 0;
    // clear the whole item rect with what sits behind the rounded shape (kills the white native corners)
    let under = if idx >= 0 { title_bg } else { p.bg };
    let ub = CreateSolidBrush(under);
    FillRect(dis.hDC, &dis.rcItem, ub);
    DeleteObject(ub as HGDIOBJ);
    let mut tmp = vec![0u16; 64];
    let n = GetWindowTextW(dis.hwndItem, tmp.as_mut_ptr(), 64);
    let label = String::from_utf16_lossy(&tmp[..n.max(0) as usize]);

    if idx >= 0 {
        // custom title bar buttons: a glyph, full-cell hover, red close
        let (bg, fg) = if id == ID_CLOSE {
            if is_hot || pressed { (rgb(232, 17, 35), rgb(255, 255, 255)) } else { (under, p.text) }
        } else if pressed { (mix(under, p.text, 0.20), p.text) }
        else if is_hot { (mix(under, p.text, 0.12), p.text) }
        else { (under, p.text) };
        if bg != under {
            let b = CreateSolidBrush(bg);
            FillRect(dis.hDC, &dis.rcItem, b);
            DeleteObject(b as HGDIOBJ);
        }
        let old = SelectObject(dis.hDC, font_handle(&FONT_GLYPH) as HGDIOBJ);
        SetTextColor(dis.hDC, fg);
        SetBkMode(dis.hDC, TRANSPARENT as i32);
        let w = wide(&label);
        let mut rc = dis.rcItem;
        DrawTextW(dis.hDC, w.as_ptr(), -1, &mut rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(dis.hDC, old);
        return;
    }

    let (bg, fg) = if id == ID_SEND {
        (if pressed { mix(p.accent, 0, 0.25) } else { p.accent }, contrast_fg(p.accent))
    } else if pressed { (p.active, p.text) }
    else { (mix(p.bg, p.text, 0.08), p.text) };
    let old = SelectObject(dis.hDC, font_handle(&FONT_SMALL) as HGDIOBJ);
    let b = CreateSolidBrush(bg);
    let pen = CreatePen(PS_SOLID as i32, 1, p.line);
    let oldpen = SelectObject(dis.hDC, pen as HGDIOBJ);
    SelectObject(dis.hDC, b as HGDIOBJ);
    let r = dis.rcItem;
    let rad = (r.bottom - r.top).min(16);
    RoundRect(dis.hDC, r.left, r.top, r.right, r.bottom, rad, rad);
    SelectObject(dis.hDC, oldpen);
    DeleteObject(pen as HGDIOBJ);
    DeleteObject(b as HGDIOBJ);
    SetTextColor(dis.hDC, fg);
    SetBkMode(dis.hDC, TRANSPARENT as i32);
    let w = wide(&label);
    let mut rc = r;
    DrawTextW(dis.hDC, w.as_ptr(), -1, &mut rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    SelectObject(dis.hDC, old);
}

unsafe extern "system" fn title_sub(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, idx: usize, _data: usize) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            let mask = HOT_TITLE.load(Relaxed);
            if (mask >> idx) & 1 == 0 {
                HOT_TITLE.store(mask | (1 << idx), Relaxed);
                let mut tme: TRACKMOUSEEVENT = std::mem::zeroed();
                tme.cbSize = size_of::<TRACKMOUSEEVENT>() as u32;
                tme.dwFlags = TME_LEAVE;
                tme.hwndTrack = h;
                TrackMouseEvent(&mut tme);
                InvalidateRect(h, null(), 0);
            }
        }
        WM_MOUSELEAVE => {
            HOT_TITLE.fetch_and(!(1 << idx), Relaxed);
            InvalidateRect(h, null(), 0);
        }
        _ => {}
    }
    DefSubclassProc(h, msg, wp, lp)
}

unsafe fn save_geometry(hwnd: HWND) {
    let mut r: RECT = std::mem::zeroed();
    GetWindowRect(hwnd, &mut r);
    let dir = appdata().join("WinRust");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("agent-window.txt"), format!("{} {} {} {}", r.left, r.top, r.right - r.left, r.bottom - r.top));
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // borderless custom title bar: the whole window is client area (WS_THICKFRAME only gives the resize behaviour)
    if msg == WM_NCCALCSIZE && wp != 0 { return 0; }
    if msg == st::msg() { // WinRust style switch: re-read the palette and fonts live
        apply_theme(hwnd);
        InvalidateRect(hwnd, null(), 1);
        return 0;
    }
    match msg {
        WM_CREATE => {
            let inst = (*(lp as *mut CREATESTRUCTW)).hInstance;
            MAIN_HWND.store(hwnd as isize, Relaxed);
            let input = CreateWindowExW(0, wide("EDIT").as_ptr(), wide("").as_ptr(),
                (WS_CHILD as i32 | WS_VISIBLE as i32 | ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32,
                0, 0, 10, 10, hwnd, ID_INPUT as *mut c_void, inst, null());
            let send = CreateWindowExW(0, wide("BUTTON").as_ptr(), wide("Send").as_ptr(),
                (WS_CHILD as i32 | WS_VISIBLE as i32 | BS_OWNERDRAW) as u32,
                0, 0, 10, 10, hwnd, ID_SEND as *mut c_void, inst, null());
            let newb = CreateWindowExW(0, wide("BUTTON").as_ptr(), wide("New chat").as_ptr(),
                (WS_CHILD as i32 | WS_VISIBLE as i32 | BS_OWNERDRAW) as u32,
                0, 0, 10, 10, hwnd, ID_NEW as *mut c_void, inst, null());
            let retry = CreateWindowExW(0, wide("BUTTON").as_ptr(), wide("Retry").as_ptr(),
                (WS_CHILD as i32 | WS_VISIBLE as i32 | BS_OWNERDRAW) as u32,
                0, 0, 10, 10, hwnd, ID_RETRY as *mut c_void, inst, null());
            SetWindowTextW(newb, wide(t!("Новый чат", "New chat")).as_ptr());
            SetWindowTextW(retry, wide(t!("Повторить", "Retry")).as_ptr());
            SetWindowTextW(send, wide(t!("Отправить", "Send")).as_ptr());
            let mk_title_btn = |glyph: &str, id: i32| CreateWindowExW(0, wide("BUTTON").as_ptr(), wide(glyph).as_ptr(),
                (WS_CHILD as i32 | WS_VISIBLE as i32 | BS_OWNERDRAW) as u32,
                0, 0, 10, 10, hwnd, id as *mut c_void, inst, null());
            let tmin = mk_title_btn("\u{E921}", ID_MIN);
            let tmax = mk_title_btn("\u{E922}", ID_MAX);
            let tclose = mk_title_btn("\u{E8BB}", ID_CLOSE);
            SetWindowSubclass(tmin, Some(title_sub), 0, 0);
            SetWindowSubclass(tmax, Some(title_sub), 1, 0);
            SetWindowSubclass(tclose, Some(title_sub), 2, 0);
            let _ = input;
            apply_theme(hwnd);
            let cue = wide(t!("Спросить pi…", "Ask pi…"));
            SendMessageW(input, 0x1501 /* EM_SETCUEBANNER */, 1, cue.as_ptr() as isize);
            SetWindowSubclass(input, Some(input_sub), 1, 0);
            start_pi();
            if std::env::var_os("WINRUST_AGENT_SELFTEST").is_some() { SetTimer(hwnd, 99, 1400, None); }
            return 0;
        }
        WM_PI_EVENT => {
            let events: Vec<(usize, String)> = { let mut g = EVENTS.lock().unwrap(); g.drain(..).collect() };
            let mut finished = false;
            for (kind, text) in events {
                if kind == K_DONE { finished = true; }
                apply_event(kind, text);
            }
            update_status(hwnd);
            if finished {
                let fg = GetForegroundWindow() == hwnd;
                let minimized = IsIconic(hwnd) != 0;
                if !fg || minimized {
                    let mut fi: FLASHWINFO = std::mem::zeroed();
                    fi.cbSize = size_of::<FLASHWINFO>() as u32;
                    fi.hwnd = hwnd;
                    fi.dwFlags = FLASHW_TRAY;
                    fi.uCount = 3;
                    FlashWindowEx(&fi);
                }
            }
            return 0;
        }
        WM_TIMER if wp == 99 => {
            // self-test hook (WINRUST_AGENT_SELFTEST=1): prove the pipe end to end on launch
            KillTimer(hwnd, 99);
            let input = GetDlgItem(hwnd, ID_INPUT);
            SetWindowTextW(input, wide("Run the bash command `echo hello-from-pi` and tell me what it printed.").as_ptr());
            send_current(hwnd);
            return 0;
        }
        WM_NCHITTEST => {
            let mut pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y: ((lp >> 16) & 0xFFFF) as i16 as i32 };
            ScreenToClient(hwnd, &mut pt);
            let mut cr: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut cr);
            if IsZoomed(hwnd) == 0 {
                let b = 6;
                let (l, r) = (pt.x < b, pt.x >= cr.right - b);
                let (t, bo) = (pt.y < b, pt.y >= cr.bottom - b);
                if t && l { return HTTOPLEFT as LRESULT; }
                if t && r { return HTTOPRIGHT as LRESULT; }
                if bo && l { return HTBOTTOMLEFT as LRESULT; }
                if bo && r { return HTBOTTOMRIGHT as LRESULT; }
                if l { return HTLEFT as LRESULT; }
                if r { return HTRIGHT as LRESULT; }
                if t { return HTTOP as LRESULT; }
                if bo { return HTBOTTOM as LRESULT; }
            }
            if pt.y < TITLE_H { return HTCAPTION as LRESULT; }
            return HTCLIENT as LRESULT;
        }
        WM_GETMINMAXINFO => {
            // a maximized borderless window must still stop at the work area (not cover the bar)
            let mmi = &mut *(lp as *mut MINMAXINFO);
            let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(mon, &mut mi) != 0 {
                mmi.ptMaxPosition.x = mi.rcWork.left - mi.rcMonitor.left;
                mmi.ptMaxPosition.y = mi.rcWork.top - mi.rcMonitor.top;
                mmi.ptMaxSize.x = mi.rcWork.right - mi.rcWork.left;
                mmi.ptMaxSize.y = mi.rcWork.bottom - mi.rcWork.top;
            }
            return 0;
        }
        WM_SIZE => {
            let mut cr: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut cr);
            let lay = layout(cr.right, cr.bottom);
            let mv = |h: HWND, r: RECT| {
                MoveWindow(h, r.left, r.top, r.right - r.left, r.bottom - r.top, 1);
            };
            mv(GetDlgItem(hwnd, ID_INPUT), lay.input);
            mv(GetDlgItem(hwnd, ID_SEND), lay.send);
            mv(GetDlgItem(hwnd, ID_NEW), lay.newb);
            mv(GetDlgItem(hwnd, ID_RETRY), lay.retry);
            mv(GetDlgItem(hwnd, ID_MIN), lay.tmin);
            mv(GetDlgItem(hwnd, ID_MAX), lay.tmax);
            mv(GetDlgItem(hwnd, ID_CLOSE), lay.tclose);
            let zoomed = IsZoomed(hwnd) != 0;
            SetWindowTextW(GetDlgItem(hwnd, ID_MAX), wide(if zoomed { "\u{E923}" } else { "\u{E922}" }).as_ptr());
            InvalidateRect(hwnd, null(), 0);
            return 0;
        }
        WM_PAINT => {
            paint_window(hwnd);
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_CTLCOLOREDIT => {
            SetTextColor(wp as HDC, pal().text);
            SetBkColor(wp as HDC, mix(pal().bg, pal().text, 0.07));
            SetBkMode(wp as HDC, OPAQUE as i32);
            return BRUSH_INPUT.load(Relaxed) as LRESULT;
        }
        WM_DRAWITEM => {
            let dis = &*(lp as *const DRAWITEMSTRUCT);
            if dis.CtlType == ODT_BUTTON { draw_owner_button(dis); return 1; }
            return 0;
        }
        WM_COMMAND => {
            let id = wp as u32 & 0xFFFF;
            let notif = (wp as u32) >> 16;
            if notif == BN_CLICKED as u32 {
                match id as i32 {
                    ID_SEND => {
                        let streaming = CHAT.lock().unwrap().streaming;
                        if streaming {
                            send_frame(serde_json::json!({ "id": cmd_id(), "type": "abort" }).to_string());
                        } else {
                            send_current(hwnd);
                        }
                    }
                    ID_NEW => {
                        send_frame(serde_json::json!({ "id": cmd_id(), "type": "new_session" }).to_string());
                        let mut chat = CHAT.lock().unwrap();
                        chat.blocks.clear();
                        chat.streaming = false;
                        chat.scroll = 0;
                        chat.stick = true;
                        drop(chat);
                        update_status(hwnd);
                    }
                    ID_RETRY => {
                        send_frame(serde_json::json!({ "id": cmd_id(), "type": "retry" }).to_string());
                    }
                    ID_MIN => { ShowWindow(hwnd, SW_MINIMIZE); }
                    ID_MAX => {
                        if IsZoomed(hwnd) != 0 { ShowWindow(hwnd, SW_RESTORE); } else { ShowWindow(hwnd, SW_MAXIMIZE); }
                    }
                    ID_CLOSE => { PostMessageW(hwnd, WM_CLOSE, 0, 0); }
                    _ => {}
                }
            }
            return 0;
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp >> 16) as i16) as i32;
            let mut chat = CHAT.lock().unwrap();
            chat.stick = false;
            chat.scroll = (chat.scroll - delta / 120 * 60).max(0);
            drop(chat);
            InvalidateRect(hwnd, null(), 0);
            return 0;
        }
        WM_LBUTTONDOWN => { SetFocus(hwnd); return 0; }
        WM_RBUTTONUP => {
            let menu = CreatePopupMenu();
            let label = wide(t!("Копировать всё", "Copy all"));
            AppendMenuW(menu, MF_STRING, 1, label.as_ptr());
            let mut pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y: ((lp >> 16) & 0xFFFF) as i16 as i32 };
            ClientToScreen(hwnd, &mut pt);
            let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, null());
            DestroyMenu(menu);
            if chosen == 1 { copy_all(hwnd); }
            return 0;
        }
        WM_KEYDOWN => {
            if wp == 'C' as usize && GetKeyState(VK_CONTROL as i32) < 0 {
                copy_all(hwnd);
                return 0;
            }
        }
        WM_HOTKEY if wp as i32 == HOTKEY_ID => {
            if IsWindowVisible(hwnd) == 0 || (GetWindowLongW(hwnd, GWL_STYLE) as u32) & WS_MINIMIZE != 0 {
                ShowWindow(hwnd, SW_RESTORE);
                SetForegroundWindow(hwnd);
            } else {
                ShowWindow(hwnd, SW_MINIMIZE);
            }
            return 0;
        }
        WM_MOVING | WM_EXITSIZEMOVE => { save_geometry(hwnd); return 0; }
        WM_DESTROY => { PostQuitMessage(0); return 0; }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

unsafe fn register_wide(class_name: &str) -> Vec<u16> {
    let cname = wide(class_name);
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(proc),
        hInstance: GetModuleHandleW(null_mut()),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: null_mut(),
        lpszClassName: cname.as_ptr(),
        hIcon: LoadIconW(null_mut(), IDI_APPLICATION),
        ..std::mem::zeroed()
    };
    RegisterClassExW(&wc);
    cname
}

fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let class = register_wide("WinRustAgent");
        let style = WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_CLIPCHILDREN;
        let hwnd = CreateWindowExW(WS_EX_APPWINDOW, class.as_ptr(), wide("WinRust Agent").as_ptr(), style,
            CW_USEDEFAULT, CW_USEDEFAULT, 440, 660, null_mut(), null_mut(), GetModuleHandleW(null_mut()), null());
        if let Ok(s) = std::fs::read_to_string(appdata().join("WinRust").join("agent-window.txt")) {
            let n: Vec<i32> = s.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            if n.len() == 4 { SetWindowPos(hwnd, null_mut(), n[0], n[1], n[2], n[3], SWP_NOACTIVATE); }
        }
        ShowWindow(hwnd, SW_SHOWNORMAL);
        if RegisterHotKey(hwnd, HOTKEY_ID, MOD_WIN, 'C' as u32) == 0 { /* another app holds Win+C: the window still works */ }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}