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
//! - Closing the window hides it to the tray (the session keeps running); left-click the tray icon to
//!   bring it back, right-click to open the menu with Close, which ends pi and exits.
//! - Size and place: %APPDATA%\WinRust\agent-window.txt. pi path: %APPDATA%\WinRust\agent-pi.txt,
//!   else pi.exe next to agent.exe, else PATH.
//! - v3: the previous session is resumed on launch (pi --continue + get_messages) and shown;
//!   opt out with %APPDATA%\WinRust\agent-no-resume.txt. Drag to select text (double-click a word,
//!   Ctrl+C / right-click Copy), PgUp/PgDn/Home/End scroll, Esc clears the selection. The title bar
//!   shows model and context usage from get_state; the window has a painted, borderless frame.

#![windows_subsystem = "windows"]
#![allow(unsafe_op_in_unsafe_fn)]

#[macro_use]
extern crate winrust_common;

mod markdown;
use markdown::{LineKind, MdLine, RunKind, SChar};

use std::collections::VecDeque;
use std::ffi::c_void;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::os::windows::process::CommandExt;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_SELECTED, ODT_BUTTON, SetWindowTheme, WM_MOUSELEAVE};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, RegisterHotKey, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, MOD_WIN, VK_CONTROL, VK_END, VK_ESCAPE, VK_HOME, VK_NEXT, VK_PRIOR, VK_RETURN, VK_SHIFT};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, SetWindowSubclass, Shell_NotifyIconW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use winrust_common::style::{self as st, mix, pal, rgb};

const WM_PI_EVENT: u32 = WM_APP + 1;
const WM_TRAY: u32 = WM_APP + 2;
const WM_QUIT_AGENT: u32 = WM_APP + 3;
const TRAY_UID: u32 = 1;
const TRAY_TIMER: usize = 98;
const TRAY_CMD_OPEN: i32 = 1;
const TRAY_CMD_CLOSE: i32 = 2;
const K_AGENT_START: usize = 2;
const K_DELTA: usize = 3;
const K_TOOL_START: usize = 4;
const K_TOOL_END: usize = 5;
const K_DONE: usize = 6;
const K_ERROR: usize = 7;
const K_HISTORY: usize = 8;
const K_STATE: usize = 9;
const K_MODELS: usize = 10;

const HOTKEY_ID: i32 = 1;
const TITLE_H: i32 = 34;
const TOOLBAR_H: i32 = 38;
const MODEL_ROW_H: i32 = 38;
const ID_MIN: i32 = 105;
const ID_MAX: i32 = 106;
const ID_CLOSE: i32 = 107;
const ID_SETTINGS: i32 = 108;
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
static TRAY_ADDED: AtomicBool = AtomicBool::new(false);
static TASKBAR_MSG: AtomicU32 = AtomicU32::new(0);
static PI_PID: AtomicU32 = AtomicU32::new(0);

static FONT_UI: AtomicIsize = AtomicIsize::new(0);
static FONT_SMALL: AtomicIsize = AtomicIsize::new(0);
static FONT_GLYPH: AtomicIsize = AtomicIsize::new(0);
static FONT_BOLD: AtomicIsize = AtomicIsize::new(0);
static FONT_ITALIC: AtomicIsize = AtomicIsize::new(0);
static FONT_BOLD_ITALIC: AtomicIsize = AtomicIsize::new(0);
static FONT_MONO: AtomicIsize = AtomicIsize::new(0);
static FONT_H1: AtomicIsize = AtomicIsize::new(0);
static FONT_H2: AtomicIsize = AtomicIsize::new(0);
static FONT_H3: AtomicIsize = AtomicIsize::new(0);
static HOT_TITLE: AtomicIsize = AtomicIsize::new(0); // hover bits: 0 min, 1 max, 2 close, 3 new chat, 4 settings, 5 retry
static VIEW: AtomicIsize = AtomicIsize::new(0); // 0 chat, 1 settings, 2 model picker
static HOT_MODEL: AtomicIsize = AtomicIsize::new(-1);
static FONT_ICON: AtomicIsize = AtomicIsize::new(0);
static BRUSH_INPUT: AtomicIsize = AtomicIsize::new(0);

#[derive(Clone, Copy, PartialEq)]
enum Role { You, Agent, Tool, Error }

struct Block { role: Role, text: String, id: String }

#[derive(Clone, Copy, PartialEq, Eq)]
struct SelPos { block: usize, ch: usize } // ch is a char boundary within the block's text

struct Chat {
    blocks: Vec<Block>,
    streaming: bool,
    scroll: i32,
    stick: bool, // follow the end while new text streams in
    width: i32,  // conversation width at the last layout, for scroll clamping between paints
    sel_anchor: Option<SelPos>,
    sel_focus: Option<SelPos>,
    dragging: bool,
    geom: Vec<BlockGeom>, // geometry of the last paint, for hit-testing the selection
}

static CHAT: Mutex<Chat> = Mutex::new(Chat {
    blocks: Vec::new(), streaming: false, scroll: 0, stick: true, width: 0,
    sel_anchor: None, sel_focus: None, dragging: false, geom: Vec::new(),
});

#[derive(Clone)]
struct Status {
    model_name: String,
    model_id: String,
    provider: String,
    ctx: u64,
    win: u64,
}

// model / context window readout, filled from pi's get_state
static STATUS: Mutex<Status> = Mutex::new(Status {
    model_name: String::new(), model_id: String::new(), provider: String::new(), ctx: 0, win: 0,
});

#[derive(Clone)]
struct ModelInfo {
    provider: String,
    id: String,
    name: String,
    context_window: u64,
}

// available models from pi's get_available_models, for the settings model picker
static MODELS: Mutex<Vec<ModelInfo>> = Mutex::new(Vec::new());
static MODEL_SCROLL: Mutex<i32> = Mutex::new(0);

fn sel_range(chat: &Chat) -> Option<(SelPos, SelPos)> {
    let (a, b) = (chat.sel_anchor?, chat.sel_focus?);
    let (lo, hi) = if (a.block, a.ch) <= (b.block, b.ch) { (a, b) } else { (b, a) };
    if lo == hi { return None; }
    Some((lo, hi))
}

fn selection_text(chat: &Chat) -> String {
    let Some((lo, hi)) = sel_range(chat) else { return String::new(); };
    let mut out = String::new();
    for bi in lo.block..=hi.block {
        let (Some(g), Some(b)) = (chat.geom.get(bi), chat.blocks.get(bi)) else { continue; };
        let block_len = b.text.chars().count();
        let s_ch = if bi == lo.block { lo.ch.min(block_len) } else { 0 };
        let e_ch = if bi == hi.block { hi.ch.min(block_len) } else { block_len };
        let mut block_out = String::new();
        let mut wrote_line = false;
        let mut prev_hard = false;
        for l in &g.lines {
            let chars: Vec<char> = l.text.chars().collect();
            let mut piece = String::new();
            let mut any = false;
            if chars.is_empty() {
                if l.src_pos >= s_ch && l.src_pos < e_ch { any = true; }
            } else {
                for (ch, r) in chars.iter().zip(l.raw.iter()) {
                    let in_lo = bi > lo.block || *r >= s_ch;
                    let in_hi = bi < hi.block || *r < e_ch;
                    if in_lo && in_hi {
                        piece.push(*ch);
                        any = true;
                    }
                }
            }
            if !any { continue; }
            if wrote_line && prev_hard { block_out.push('\n'); }
            block_out.push_str(&piece);
            wrote_line = true;
            prev_hard = l.hard;
        }
        if !block_out.is_empty() {
            if !out.is_empty() { out.push_str("\n\n"); }
            out.push_str(&block_out);
        }
    }
    out
}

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
    // Create %APPDATA%\WinRust\agent-safe.txt to leave approvals on (tools will be refused in RPC mode).
    if appdata().join("WinRust").join("agent-safe.txt").exists() == false {
        cmd.arg("--yolo");
    }
    // resume the previous session on launch and show its messages; opt out with %APPDATA%\WinRust\agent-no-resume.txt
    let selftest = std::env::var_os("WINRUST_AGENT_SELFTEST").is_some();
    if !selftest && appdata().join("WinRust").join("agent-no-resume.txt").exists() == false {
        cmd.arg("--continue");
    }
    cmd.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    // no console window flashes when pi is spawned from this GUI process (pi itself may run npm etc.)
    cmd.creation_flags(CREATE_NO_WINDOW);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => { post_event(K_ERROR, format!("could not start {} (--mode rpc): {e}", exe.display())); return; }
    };
    PI_PID.store(child.id(), Relaxed);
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
                    let text = truncate(&result_text(v.get("result").unwrap_or(&serde_json::Value::Null)), 1500);
                    post_event(K_TOOL_END, format!("{id}{SEP}{err}{SEP}{text}"));
                }
                "response" => {
                    let ok = v.get("success").and_then(|x| x.as_bool()).unwrap_or(false);
                    match v.get("command").and_then(|x| x.as_str()) {
                        Some("get_state") if ok => {
                            if let Some(d) = v.get("data") { post_event(K_STATE, d.to_string()); }
                        }
                        Some("get_messages") if ok => {
                            if let Some(d) = v.get("data") { post_event(K_HISTORY, d.to_string()); }
                        }
                        Some("get_available_models") if ok => {
                            if let Some(d) = v.get("data") { post_event(K_MODELS, d.to_string()); }
                        }
                        Some("set_model") if ok => {
                            send_frame(serde_json::json!({ "id": cmd_id(), "type": "get_state" }).to_string());
                        }
                        Some("set_model") => {
                            let e = v.get("error").and_then(|x| x.as_str()).unwrap_or("failed");
                            post_event(K_ERROR, format!("set_model: {e}"));
                        }
                        _ => {}
                    }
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
        PI_PID.store(0, Relaxed);
        post_event(K_ERROR, t!("процесс pi остановлен", "pi stopped").to_string());
        let _ = child.wait();
    });
    // ask for the model/context readout and the restored transcript
    send_frame(serde_json::json!({ "id": cmd_id(), "type": "get_state" }).to_string());
    send_frame(serde_json::json!({ "id": cmd_id(), "type": "get_messages" }).to_string());
    send_frame(serde_json::json!({ "id": cmd_id(), "type": "get_available_models" }).to_string());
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
struct Layout {
    conv: RECT, status: RECT, input: RECT, send: RECT,
    newb: RECT, retry: RECT,
    tmin: RECT, tmax: RECT, tclose: RECT, tset: RECT,
}

fn layout(cw: i32, ch: i32) -> Layout {
    let pad = 10;
    let gap = 8;
    let input_h = 46;
    let send_w = input_h; // square icon button
    let status_h = 22;
    let retry_w = 78;
    let new_w = 96;
    let set_w = 36;
    let bw = 44;
    let status_y = ch - pad - input_h - gap - status_h;
    let content_top = TITLE_H + TOOLBAR_H;
    let tclose = RECT { left: cw - bw, top: 0, right: cw, bottom: TITLE_H };
    let tmax = RECT { left: cw - 2 * bw, top: 0, right: cw - bw, bottom: TITLE_H };
    let tmin = RECT { left: cw - 3 * bw, top: 0, right: cw - 2 * bw, bottom: TITLE_H };
    let tb_top = TITLE_H + 6;
    let tb_bot = tb_top + 26;
    let newb = RECT { left: pad, top: tb_top, right: pad + new_w, bottom: tb_bot };
    let retry = RECT { left: newb.right + 8, top: tb_top, right: newb.right + 8 + retry_w, bottom: tb_bot };
    let tset = RECT { left: cw - pad - set_w, top: tb_top, right: cw - pad, bottom: tb_bot };
    Layout {
        conv: RECT { left: 0, top: content_top, right: cw, bottom: status_y - 6 },
        status: RECT { left: pad, top: status_y, right: cw - pad, bottom: status_y + status_h },
        input: RECT { left: pad, top: ch - pad - input_h, right: cw - pad - send_w - gap, bottom: ch - pad },
        send: RECT { left: cw - pad - send_w, top: ch - pad - input_h, right: cw - pad, bottom: ch - pad },
        newb, retry, tmin, tmax, tclose, tset,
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
    let mono_face = wide("Consolas");
    let mkf = |h: i32, weight: i32, italic: u32, f: &[u16]| CreateFontW(-h, 0, 0, 0, weight, italic, 0, 0, DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32, CLIP_DEFAULT_PRECIS as u32, CLEARTYPE_QUALITY as u32, DEFAULT_PITCH as u32, f.as_ptr());
    let ui = mkf(13, 400, 0, &face);
    let small = mkf(11, 400, 0, &face);
    let bold = mkf(13, 700, 0, &face);
    let italic = mkf(13, 400, 1, &face);
    let bold_italic = mkf(13, 700, 1, &face);
    let mono = mkf(12, 400, 0, &mono_face);
    let h1 = mkf(20, 700, 0, &face);
    let h2 = mkf(17, 700, 0, &face);
    let h3 = mkf(14, 700, 0, &face);
    for (slot, f) in [
        (&FONT_UI, ui), (&FONT_SMALL, small), (&FONT_BOLD, bold), (&FONT_ITALIC, italic),
        (&FONT_BOLD_ITALIC, bold_italic), (&FONT_MONO, mono), (&FONT_H1, h1), (&FONT_H2, h2), (&FONT_H3, h3),
    ] {
        let oldf = slot.swap(f as isize, Relaxed);
        if oldf != 0 { DeleteObject(oldf as HGDIOBJ); }
    }
    let gface = wide("Segoe MDL2 Assets");
    let glyph = CreateFontW(-11, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32, CLIP_DEFAULT_PRECIS as u32, CLEARTYPE_QUALITY as u32, DEFAULT_PITCH as u32, gface.as_ptr());
    let oldg = FONT_GLYPH.swap(glyph as isize, Relaxed);
    if oldg != 0 { DeleteObject(oldg as HGDIOBJ); }
    let icon = CreateFontW(-15, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32, CLIP_DEFAULT_PRECIS as u32, CLEARTYPE_QUALITY as u32, DEFAULT_PITCH as u32, gface.as_ptr());
    let oldi = FONT_ICON.swap(icon as isize, Relaxed);
    if oldi != 0 { DeleteObject(oldi as HGDIOBJ); }
    let corner: i32 = 2; // DWMWCP_ROUND
    DwmSetWindowAttribute(hwnd, 33, (&corner as *const i32).cast(), 4);
    // no DWM border: a borderless window still gets a 1px frame line from the system otherwise
    let no_border: u32 = 0xFFFF_FFFE; // DWMWA_COLOR_NONE
    DwmSetWindowAttribute(hwnd, 34, (&no_border as *const u32).cast(), 4);
    // make the frame changes apply immediately instead of on the next resize
    SetWindowPos(hwnd, null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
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

const HEAD_GAP: i32 = 14; // between blocks
const LABEL_H: i32 = 16;

fn run_font(kind: RunKind) -> HFONT {
    let f = match kind {
        RunKind::Bold => font_handle(&FONT_BOLD),
        RunKind::Italic => font_handle(&FONT_ITALIC),
        RunKind::BoldItalic => font_handle(&FONT_BOLD_ITALIC),
        RunKind::Code | RunKind::CodeBlock => font_handle(&FONT_MONO),
        RunKind::H1 => font_handle(&FONT_H1),
        RunKind::H2 => font_handle(&FONT_H2),
        RunKind::H3 => font_handle(&FONT_H3),
        RunKind::Small => font_handle(&FONT_SMALL),
        _ => font_handle(&FONT_UI),
    };
    if f.is_null() { font_handle(&FONT_UI) } else { f }
}

fn run_fg(kind: RunKind, err: Option<u32>) -> u32 {
    let p = pal();
    match kind {
        RunKind::Quote | RunKind::Bullet | RunKind::Small => p.dim,
        RunKind::Link => p.accent,
        RunKind::Code | RunKind::CodeBlock => p.text,
        _ => err.unwrap_or(p.text),
    }
}

#[derive(Clone)]
struct StyleRun { kind: RunKind, text: String }

#[derive(Clone)]
struct WrappedLine {
    runs: Vec<StyleRun>,
    text: String,
    raw: Vec<usize>,
    xs: Vec<i32>,
    line_h: i32,
    kind: LineKind,
    hard: bool,
    src_pos: usize,
}

#[derive(Clone)]
struct LineGeom {
    x: i32, y: i32, h: i32,
    raw: Vec<usize>, ws: Vec<i32>, text: String,
    hard: bool, src_pos: usize,
}

struct BlockGeom { top: i32, bottom: i32, label_h: i32, lines: Vec<LineGeom> }

struct BlockPrep {
    label: Option<String>,
    label_color: u32,
    err_color: Option<u32>,
    label_h: i32,
    lines: Vec<WrappedLine>,
    height: i32,
}

fn fmt_tokens(n: u64) -> String {
    if n >= 1_000_000 { format!("{:.2}M", n as f64 / 1_000_000.0) }
    else if n >= 1000 { format!("{:.1}k", n as f64 / 1000.0) }
    else { format!("{n}") }
}

unsafe fn draw_label(dc: HDC, font: HFONT, color: u32, text: &str, x: i32, y: i32, width: i32, height: i32) {
    if text.is_empty() { return; }
    let old = SelectObject(dc, font as HGDIOBJ);
    SetTextColor(dc, color);
    SetBkMode(dc, TRANSPARENT as i32);
    let mut rc = RECT { left: x, top: y, right: x + width, bottom: y + height };
    let w = wide(text);
    DrawTextW(dc, w.as_ptr(), -1, &mut rc, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
    SelectObject(dc, old);
}

unsafe fn text_measure(dc: HDC, text: &str) -> i32 {
    let w: Vec<u16> = text.encode_utf16().collect();
    let mut sz: SIZE = std::mem::zeroed();
    GetTextExtentPoint32W(dc, w.as_ptr(), w.len() as i32, &mut sz);
    sz.cx
}

unsafe fn line_height(dc: HDC, font: HFONT) -> i32 {
    if font.is_null() { return 16; }
    let old = SelectObject(dc, font as HGDIOBJ);
    let mut tm: TEXTMETRICW = std::mem::zeroed();
    GetTextMetricsW(dc, &mut tm);
    SelectObject(dc, old);
    (tm.tmHeight + tm.tmExternalLeading).max(1)
}

unsafe fn measure_span(dc: HDC, chars: &[SChar]) -> i32 {
    let mut total = 0i32;
    let mut i = 0usize;
    let mut prev: HGDIOBJ = null_mut();
    let mut have = false;
    while i < chars.len() {
        let k = chars[i].kind;
        let mut j = i;
        let mut text = String::new();
        while j < chars.len() && chars[j].kind == k { text.push(chars[j].ch); j += 1; }
        let f = run_font(k) as HGDIOBJ;
        if !have { prev = SelectObject(dc, f); have = true; } else { SelectObject(dc, f); }
        let w: Vec<u16> = text.encode_utf16().collect();
        let mut sz: SIZE = std::mem::zeroed();
        GetTextExtentPoint32W(dc, w.as_ptr(), w.len() as i32, &mut sz);
        total += sz.cx;
        i = j;
    }
    if have { SelectObject(dc, prev); }
    total
}

unsafe fn make_wrapped_line(dc: HDC, slice: &[SChar], kind: LineKind, hard: bool, src_pos: usize) -> WrappedLine {
    let mut runs: Vec<StyleRun> = Vec::new();
    let mut raw: Vec<usize> = Vec::with_capacity(slice.len());
    let mut text = String::new();
    let mut xs: Vec<i32> = Vec::with_capacity(slice.len() + 1);
    xs.push(0);
    let mut i = 0usize;
    while i < slice.len() {
        let k = slice[i].kind;
        let mut j = i;
        let mut seg = String::new();
        while j < slice.len() && slice[j].kind == k {
            seg.push(slice[j].ch);
            raw.push(slice[j].raw);
            j += 1;
        }
        let font = run_font(k);
        let prev = SelectObject(dc, font as HGDIOBJ);
        let w: Vec<u16> = seg.encode_utf16().collect();
        let mut dx = vec![0i32; w.len()];
        let mut fit = 0i32;
        let mut sz: SIZE = std::mem::zeroed();
        GetTextExtentExPointW(dc, w.as_ptr(), w.len() as i32, i32::MAX / 2, &mut fit, dx.as_mut_ptr(), &mut sz);
        SelectObject(dc, prev);
        let base = *xs.last().unwrap();
        let mut uidx = 0usize;
        for c in seg.chars() {
            uidx += c.len_utf16();
            let px = if uidx >= 1 && uidx <= dx.len() { dx[uidx - 1] } else { 0 };
            xs.push(base + px);
        }
        text.push_str(&seg);
        runs.push(StyleRun { kind: k, text: seg });
        i = j;
    }
    let mut lh = 0;
    for r in &runs { lh = lh.max(line_height(dc, run_font(r.kind))); }
    if lh == 0 {
        let k = match kind { LineKind::CodeBlock => RunKind::CodeBlock, LineKind::Quote => RunKind::Quote, _ => RunKind::Text };
        lh = line_height(dc, run_font(k));
    }
    WrappedLine { runs, text, raw, xs, line_h: lh.max(4), kind, hard, src_pos }
}

unsafe fn wrap_md_line(dc: HDC, md: &MdLine, width: i32, out: &mut Vec<WrappedLine>) {
    if md.kind == LineKind::Rule {
        out.push(WrappedLine { runs: Vec::new(), text: String::new(), raw: Vec::new(), xs: vec![0], line_h: 12, kind: LineKind::Rule, hard: true, src_pos: md.src_pos });
        return;
    }
    let indent = if md.kind == LineKind::Quote { 10 } else { 0 };
    let avail = (width - indent).max(20);
    let chars = &md.chars;
    let n = chars.len();
    if n == 0 {
        let k = match md.kind { LineKind::CodeBlock => RunKind::CodeBlock, LineKind::Quote => RunKind::Quote, _ => RunKind::Text };
        let f = run_font(k);
        out.push(WrappedLine { runs: Vec::new(), text: String::new(), raw: Vec::new(), xs: vec![0], line_h: line_height(dc, f).max(4), kind: md.kind, hard: true, src_pos: md.src_pos });
        return;
    }
    let code = md.kind == LineKind::CodeBlock;
    let mut i = 0usize;
    while i < n {
        let rest = n - i;
        let mut fit = rest;
        if measure_span(dc, &chars[i..]) > avail {
            let mut lo = 1usize;
            let mut hi = rest;
            while lo < hi {
                let mid = (lo + hi + 1) / 2;
                if measure_span(dc, &chars[i..i + mid]) <= avail { lo = mid; } else { hi = mid - 1; }
            }
            fit = lo.max(1);
        }
        if fit >= rest {
            out.push(make_wrapped_line(dc, &chars[i..n], md.kind, true, md.src_pos));
            break;
        }
        if code {
            let take = fit;
            let hard = i + take >= n;
            out.push(make_wrapped_line(dc, &chars[i..i + take], md.kind, hard, md.src_pos));
            i += take;
        } else {
            let mut brk = None;
            for k in (0..fit).rev() {
                if chars[i + k].ch == ' ' || chars[i + k].ch == '\t' { brk = Some(k + 1); break; }
            }
            let take = brk.unwrap_or(fit);
            let mut next = i + take;
            while next < n && chars[next].ch == ' ' { next += 1; }
            let hard = next >= n;
            out.push(make_wrapped_line(dc, &chars[i..i + take], md.kind, hard, md.src_pos));
            i = next;
        }
    }
}

fn hit_test(chat: &Chat, pt: POINT) -> Option<SelPos> {
    if chat.blocks.is_empty() || chat.geom.is_empty() { return None; }
    let last_i = chat.geom.len() - 1;
    let end_of = |bi: usize| chat.blocks.get(bi).map(|b| b.text.chars().count()).unwrap_or(0);
    for (bi, g) in chat.geom.iter().enumerate() {
        let is_last = bi == last_i;
        if pt.y < g.bottom || is_last {
            if pt.y <= g.top { return Some(SelPos { block: bi, ch: 0 }); }
            if pt.y >= g.bottom { return Some(SelPos { block: bi, ch: end_of(bi) }); }
            if g.label_h > 0 && pt.y < g.top + g.label_h { return Some(SelPos { block: bi, ch: 0 }); }
            for l in &g.lines {
                if pt.y < l.y + l.h {
                    let len = l.raw.len();
                    if len == 0 {
                        return Some(SelPos { block: bi, ch: l.src_pos.min(end_of(bi)) });
                    }
                    let rel = (pt.x - l.x).max(0);
                    let mut k = 0usize;
                    while k < len && k + 1 < l.ws.len() && l.ws[k + 1] <= rel { k += 1; }
                    if k < len && k + 1 < l.ws.len() && l.ws[k + 1] > l.ws[k] {
                        let dl = rel - l.ws[k];
                        let dr = l.ws[k + 1] - rel;
                        if dr < dl { k += 1; }
                    }
                    let ch = if k == 0 { l.raw[0] }
                        else if k >= len { l.raw[len - 1] + 1 }
                        else { (l.raw[k - 1] + 1).min(l.raw[k]) };
                    return Some(SelPos { block: bi, ch });
                }
            }
            return Some(SelPos { block: bi, ch: end_of(bi) });
        }
    }
    Some(SelPos { block: last_i, ch: end_of(last_i) })
}

// ---------- settings screen + model picker ----------

fn config_dir() -> PathBuf {
    let d = appdata().join("WinRust");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn yolo_on() -> bool {
    !config_dir().join("agent-safe.txt").exists()
}

fn set_yolo(on: bool) {
    let p = config_dir().join("agent-safe.txt");
    if on { let _ = std::fs::remove_file(p); } else { let _ = std::fs::write(p, "1"); }
}

fn resume_on() -> bool {
    !config_dir().join("agent-no-resume.txt").exists()
}

fn set_resume(on: bool) {
    let p = config_dir().join("agent-no-resume.txt");
    if on { let _ = std::fs::remove_file(p); } else { let _ = std::fs::write(p, "1"); }
}

#[derive(Clone, Copy)]
struct SettingsLayout { panel: RECT, row_resume: RECT, row_yolo: RECT, row_model: RECT }

fn settings_layout(cw: i32, ch: i32) -> SettingsLayout {
    let content_top = TITLE_H + TOOLBAR_H;
    let pad = 18;
    let left = pad;
    let right = (cw - pad - 6).max(left + 120);
    let rows_top = content_top + 66;
    let row_h = 50;
    let row_model_top = rows_top + 2 * row_h + 54;
    SettingsLayout {
        panel: RECT { left, top: content_top + 12, right, bottom: ch - pad },
        row_resume: RECT { left, top: rows_top, right, bottom: rows_top + row_h },
        row_yolo: RECT { left, top: rows_top + row_h, right, bottom: rows_top + 2 * row_h },
        row_model: RECT { left, top: row_model_top, right, bottom: row_model_top + row_h },
    }
}

unsafe fn draw_toggle_row(dc: HDC, r: &RECT, title: &str, desc: &str, on: bool) {
    let p = pal();
    let switch_w = 40;
    let tw = (r.right - r.left - switch_w - 14).max(60);
    draw_label(dc, font_handle(&FONT_UI), p.text, title, r.left, r.top, tw, 22);
    draw_label(dc, font_handle(&FONT_SMALL), p.dim, desc, r.left, r.top + 22, tw, 18);
    let sw = 40;
    let sh = 22;
    let x = r.right - sw;
    let y = r.top + (r.bottom - r.top - sh) / 2;
    let track = if on { p.accent } else { mix(p.bg, p.text, 0.18) };
    let b = CreateSolidBrush(track);
    let pen = CreatePen(PS_SOLID as i32, 1, track);
    let oldb = SelectObject(dc, b as HGDIOBJ);
    let oldp = SelectObject(dc, pen as HGDIOBJ);
    RoundRect(dc, x, y, x + sw, y + sh, sh, sh);
    SelectObject(dc, oldp);
    SelectObject(dc, oldb);
    DeleteObject(pen as HGDIOBJ);
    DeleteObject(b as HGDIOBJ);
    let kd = 16;
    let kx = if on { x + sw - 3 - kd } else { x + 3 };
    let kb = CreateSolidBrush(rgb(255, 255, 255));
    let kpen = CreatePen(PS_SOLID as i32, 1, rgb(255, 255, 255));
    let oldb = SelectObject(dc, kb as HGDIOBJ);
    let oldp = SelectObject(dc, kpen as HGDIOBJ);
    Ellipse(dc, kx, y + 3, kx + kd, y + 19);
    SelectObject(dc, oldp);
    SelectObject(dc, oldb);
    DeleteObject(kpen as HGDIOBJ);
    DeleteObject(kb as HGDIOBJ);
    let sep = CreateSolidBrush(p.line);
    let line = RECT { left: r.left, top: r.bottom - 1, right: r.right, bottom: r.bottom };
    FillRect(dc, &line, sep);
    DeleteObject(sep as HGDIOBJ);
}

unsafe fn draw_model_row(dc: HDC, r: &RECT, title: &str, desc: &str) {
    let p = pal();
    let tw = (r.right - r.left - 34).max(60);
    draw_label(dc, font_handle(&FONT_UI), p.text, title, r.left, r.top + 5, tw, 21);
    draw_label(dc, font_handle(&FONT_SMALL), p.dim, desc, r.left, r.top + 24, tw, 18);
    let old = SelectObject(dc, font_handle(&FONT_GLYPH) as HGDIOBJ);
    SetTextColor(dc, p.dim);
    SetBkMode(dc, TRANSPARENT as i32);
    let w = wide("\u{E76C}");
    let mut rc = RECT { left: r.right - 30, top: r.top, right: r.right - 6, bottom: r.bottom };
    DrawTextW(dc, w.as_ptr(), -1, &mut rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    SelectObject(dc, old);
    let sep = CreateSolidBrush(p.line);
    let line = RECT { left: r.left, top: r.bottom - 1, right: r.right, bottom: r.bottom };
    FillRect(dc, &line, sep);
    DeleteObject(sep as HGDIOBJ);
}

unsafe fn paint_settings(mem: HDC, cw: i32, ch: i32) {
    let p = pal();
    let sl = settings_layout(cw, ch);
    let content_top = TITLE_H + TOOLBAR_H;
    let small = font_handle(&FONT_SMALL);
    let ui = font_handle(&FONT_UI);
    let h2 = font_handle(&FONT_H2);
    let left = sl.panel.left;
    let width = sl.panel.right - sl.panel.left;

    draw_label(mem, h2, p.text, t!("Настройки", "Settings"), left, content_top + 12, width, 30);

    let sec1 = sl.row_resume.top - 20;
    draw_label(mem, small, p.dim, t!("АГЕНТ", "AGENT"), left, sec1, width, 18);
    draw_toggle_row(mem, &sl.row_resume,
        t!("Продолжать последний чат", "Resume last conversation"),
        t!("При запуске открывать предыдущую сессию", "Reopen the previous session on launch"),
        resume_on());
    draw_toggle_row(mem, &sl.row_yolo,
        t!("Инструменты без подтверждения", "Allow tools without asking"),
        t!("Запускать pi с --yolo, без диалогов подтверждения", "Run pi with --yolo, no approval prompts"),
        yolo_on());
    draw_label(mem, small, p.dim,
        t!("Изменения вступят в силу при следующем запуске pi.", "Changes apply the next time pi starts."),
        left, sl.row_yolo.bottom + 6, width, 18);

    let sec2 = sl.row_model.top - 20;
    draw_label(mem, small, p.dim, t!("МОДЕЛЬ", "MODEL"), left, sec2, width, 18);
    let st = STATUS.lock().unwrap().clone();
    let model_title = if st.model_name.is_empty() { "—".to_string() } else { st.model_name.clone() };
    let mut model_desc = String::new();
    if !st.provider.is_empty() { model_desc.push_str(&st.provider); }
    if st.win > 0 {
        if !model_desc.is_empty() { model_desc.push_str(" · "); }
        model_desc.push_str(&format!("{} {}", fmt_tokens(st.win), t!("контекст", "context")));
    }
    if model_desc.is_empty() { model_desc = t!("Нажмите, чтобы выбрать модель", "Click to choose a model").to_string(); }
    draw_model_row(mem, &sl.row_model, &model_title, &model_desc);

    let sec3 = sl.row_model.bottom + 26;
    draw_label(mem, small, p.dim, "PI", left, sec3, width, 18);
    let card = RECT { left, top: sec3 + 20, right: sl.panel.right, bottom: (sec3 + 20 + 108).min(ch - 12) };
    if card.bottom > card.top + 30 {
        let b = CreateSolidBrush(mix(p.bg, p.text, 0.035));
        let pen = CreatePen(PS_SOLID as i32, 1, p.line);
        let oldb = SelectObject(mem, b as HGDIOBJ);
        let oldp = SelectObject(mem, pen as HGDIOBJ);
        RoundRect(mem, card.left, card.top, card.right, card.bottom, 10, 10);
        SelectObject(mem, oldp);
        SelectObject(mem, oldb);
        DeleteObject(pen as HGDIOBJ);
        DeleteObject(b as HGDIOBJ);
        let ctx = if st.ctx > 0 || st.win > 0 { format!("{} / {}", fmt_tokens(st.ctx), fmt_tokens(st.win)) } else { "—".to_string() };
        let exe = pi_exe();
        let mut exe_s = exe.display().to_string();
        if !exe.exists() {
            exe_s.push_str(" (");
            exe_s.push_str(t!("не найден", "not found"));
            exe_s.push(')');
        }
        let folder = appdata().join("WinRust").display().to_string();
        let rows: [(&str, String); 3] = [
            (t!("Исполняемый файл", "Executable"), exe_s),
            (t!("Контекст", "Context"), ctx),
            (t!("Папка настроек", "Settings folder"), folder),
        ];
        for (i, (label, value)) in rows.iter().enumerate() {
            let ry = card.top + 6 + i as i32 * 32;
            if ry + 28 > card.bottom { break; }
            if i > 0 {
                let sep = CreateSolidBrush(p.line);
                let r = RECT { left: card.left + 10, top: ry - 2, right: card.right - 10, bottom: ry - 1 };
                FillRect(mem, &r, sep);
                DeleteObject(sep as HGDIOBJ);
            }
            draw_label(mem, small, p.dim, label, card.left + 12, ry, 105, 28);
            let mut vrc = RECT { left: card.left + 120, top: ry, right: card.right - 12, bottom: ry + 28 };
            let oldf = SelectObject(mem, ui as HGDIOBJ);
            SetTextColor(mem, p.text);
            SetBkMode(mem, TRANSPARENT as i32);
            let w = wide(value);
            DrawTextW(mem, w.as_ptr(), -1, &mut vrc, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
            SelectObject(mem, oldf);
        }
    }
}

#[derive(Clone, Copy)]
struct ModelsLayout { heading: RECT, list: RECT }

fn models_layout(cw: i32, ch: i32) -> ModelsLayout {
    let content_top = TITLE_H + TOOLBAR_H;
    let left = 18;
    let right = (cw - 18).max(left + 120);
    ModelsLayout {
        heading: RECT { left, top: content_top + 12, right, bottom: content_top + 42 },
        list: RECT { left, top: content_top + 70, right, bottom: (ch - 12).max(content_top + 120) },
    }
}

fn model_index_at(ml: &ModelsLayout, scroll: i32, n: usize, pt: POINT) -> Option<usize> {
    if n == 0 { return None; }
    if pt.x < ml.list.left || pt.x >= ml.list.right || pt.y < ml.list.top || pt.y >= ml.list.bottom { return None; }
    let row = (pt.y - ml.list.top + scroll) / MODEL_ROW_H;
    if row >= 0 && (row as usize) < n { Some(row as usize) } else { None }
}

unsafe fn paint_models(mem: HDC, cw: i32, ch: i32) {
    let p = pal();
    let ml = models_layout(cw, ch);
    draw_label(mem, font_handle(&FONT_H2), p.text, t!("Выбрать модель", "Choose model"),
        ml.heading.left, ml.heading.top, ml.heading.right - ml.heading.left, 30);
    let st = STATUS.lock().unwrap().clone();
    let sub = if st.model_name.is_empty() {
        t!("Доступные модели pi", "Models available to pi").to_string()
    } else {
        format!("{}: {}", t!("Текущая", "Current"), st.model_name)
    };
    draw_label(mem, font_handle(&FONT_SMALL), p.dim, &sub,
        ml.heading.left, ml.heading.top + 30, ml.heading.right - ml.heading.left, 18);

    let models = MODELS.lock().unwrap();
    if models.is_empty() {
        draw_label(mem, font_handle(&FONT_UI), p.dim,
            t!("Загрузка моделей…", "Loading models…"),
            ml.list.left, ml.list.top + 8, ml.list.right - ml.list.left, 24);
        return;
    }
    let row_h = MODEL_ROW_H;
    let view_h = (ml.list.bottom - ml.list.top).max(1);
    let total = models.len() as i32 * row_h;
    let max_scroll = (total - view_h).max(0);
    let scroll_val = {
        let mut sc = MODEL_SCROLL.lock().unwrap();
        *sc = (*sc).clamp(0, max_scroll);
        *sc
    };
    let first = (scroll_val / row_h).max(0) as usize;
    let mut y = ml.list.top - (scroll_val % row_h);
    let saved = SaveDC(mem);
    let rgn = CreateRectRgn(ml.list.left - 2, ml.list.top, ml.list.right + 2, ml.list.bottom);
    SelectClipRgn(mem, rgn);
    let hot = HOT_MODEL.load(Relaxed);
    let ui = font_handle(&FONT_UI);
    let small = font_handle(&FONT_SMALL);
    for (i, m) in models.iter().enumerate().skip(first) {
        if y >= ml.list.bottom { break; }
        if y + row_h > ml.list.top {
            let r = RECT { left: ml.list.left, top: y, right: ml.list.right, bottom: y + row_h };
            let selected = m.provider == st.provider && m.id == st.model_id;
            let hovered = hot == i as isize;
            if selected || hovered {
                let fill = if selected { mix(p.bg, p.accent, 0.16) } else { mix(p.bg, p.text, 0.06) };
                let b = CreateSolidBrush(fill);
                FillRect(mem, &r, b);
                DeleteObject(b as HGDIOBJ);
            }
            if selected {
                let bar = CreateSolidBrush(p.accent);
                let br = RECT { left: r.left, top: r.top, right: r.left + 3, bottom: r.bottom };
                FillRect(mem, &br, bar);
                DeleteObject(bar as HGDIOBJ);
            }
            let tw = r.right - r.left - 16;
            draw_label(mem, ui, p.text, &m.name, r.left + 10, r.top + 5, tw, 17);
            let mut sub2 = String::new();
            if !m.provider.is_empty() { sub2.push_str(&m.provider); sub2.push_str(" · "); }
            sub2.push_str(&m.id);
            if m.context_window > 0 { sub2.push_str(&format!(" · {}", fmt_tokens(m.context_window))); }
            draw_label(mem, small, p.dim, &sub2, r.left + 10, r.top + 21, tw, 15);
            let sep = CreateSolidBrush(p.line);
            let lr = RECT { left: r.left, top: r.bottom - 1, right: r.right, bottom: r.bottom };
            FillRect(mem, &lr, sep);
            DeleteObject(sep as HGDIOBJ);
        }
        y += row_h;
    }
    RestoreDC(mem, saved);
    DeleteObject(rgn as HGDIOBJ);
    if max_scroll > 0 {
        let track_h = view_h - 8;
        let bar_h = ((view_h as f32 / total as f32) * track_h as f32).max(24.0) as i32;
        let bar_y = ml.list.top + 4 + ((scroll_val as f32 / max_scroll as f32) * (track_h - bar_h) as f32) as i32;
        let sb = CreateSolidBrush(p.line);
        let sr = RECT { left: ml.list.right + 4, top: bar_y, right: ml.list.right + 7, bottom: bar_y + bar_h };
        FillRect(mem, &sr, sb);
        DeleteObject(sb as HGDIOBJ);
    }
}

unsafe fn show_view(hwnd: HWND, view: isize) {
    VIEW.store(view, Relaxed);
    HOT_MODEL.store(-1, Relaxed);
    let show = if view == 0 { SW_SHOW } else { SW_HIDE };
    for id in [ID_INPUT, ID_SEND, ID_RETRY] {
        ShowWindow(GetDlgItem(hwnd, id), show);
    }
    let newb = GetDlgItem(hwnd, ID_NEW);
    let lbl = if view == 0 { t!("Новый чат", "New chat") } else { t!("Назад", "Back") };
    SetWindowTextW(newb, wide(lbl).as_ptr());
    if view == 2 {
        let mut cr: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut cr);
        let ml = models_layout(cr.right, cr.bottom);
        let visible = (ml.list.bottom - ml.list.top).max(1);
        let st = STATUS.lock().unwrap().clone();
        let models = MODELS.lock().unwrap();
        if let Some(i) = models.iter().position(|m| m.provider == st.provider && m.id == st.model_id) {
            let max_scroll = (models.len() as i32 * MODEL_ROW_H - visible).max(0);
            let target = (i as i32 * MODEL_ROW_H - (visible - MODEL_ROW_H) / 2).clamp(0, max_scroll);
            *MODEL_SCROLL.lock().unwrap() = target;
        } else {
            *MODEL_SCROLL.lock().unwrap() = 0;
        }
    }
    {
        let mut chat = CHAT.lock().unwrap();
        chat.dragging = false;
        if view == 0 {
            chat.sel_anchor = None;
            chat.sel_focus = None;
        }
    }
    if view == 0 { SetFocus(GetDlgItem(hwnd, ID_INPUT)); }
    InvalidateRect(hwnd, null(), 1);
}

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

    // title bar: a slightly lifted strip, a hairline under it, the title and a model/context readout
    let tb = CreateSolidBrush(mix(p.bg, p.text, 0.035));
    let tr = RECT { left: 0, top: 0, right: cw, bottom: TITLE_H };
    FillRect(mem, &tr, tb);
    DeleteObject(tb as HGDIOBJ);
    let hl = CreateSolidBrush(p.line);
    let hr = RECT { left: 0, top: TITLE_H - 1, right: cw, bottom: TITLE_H };
    FillRect(mem, &hr, hl);
    DeleteObject(hl as HGDIOBJ);
    {
        let ui = font_handle(&FONT_UI);
        let oldf = SelectObject(mem, ui as HGDIOBJ);
        SetTextColor(mem, p.text);
        SetBkMode(mem, TRANSPARENT as i32);
        let mut tbuf = vec![0u16; 256];
        let n = GetWindowTextW(hwnd, tbuf.as_mut_ptr(), tbuf.len() as i32).max(0) as usize;
        let mut trc = RECT { left: 14, top: 0, right: (lay.tmin.left - 10).max(40), bottom: TITLE_H };
        DrawTextW(mem, tbuf.as_ptr(), n as i32, &mut trc, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
        SelectObject(mem, oldf);
    }

    // toolbar strip below the title bar: a hairline separates it from the content view
    {
        let hl2 = CreateSolidBrush(p.line);
        let hr2 = RECT { left: 0, top: TITLE_H + TOOLBAR_H - 1, right: cw, bottom: TITLE_H + TOOLBAR_H };
        FillRect(mem, &hr2, hl2);
        DeleteObject(hl2 as HGDIOBJ);
    }

    let view = VIEW.load(Relaxed);
    if view != 0 {
        if view == 2 { paint_models(mem, cw, ch); } else { paint_settings(mem, cw, ch); }
        BitBlt(screen, 0, 0, cw, ch, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old_bmp);
        DeleteObject(bmp as HGDIOBJ);
        DeleteDC(mem);
        EndPaint(hwnd, &ps);
        return;
    }

    // model / context readout directly above the input box
    {
        let st = STATUS.lock().unwrap().clone();
        let small = font_handle(&FONT_SMALL);
        let oldf = SelectObject(mem, small as HGDIOBJ);
        SetBkMode(mem, TRANSPARENT as i32);
        let mut right = lay.status.right;
        if st.ctx > 0 || st.win > 0 {
            let ctxt = format!("{} / {}", fmt_tokens(st.ctx), fmt_tokens(st.win));
            let cwidth = text_measure(mem, &ctxt);
            SetTextColor(mem, p.dim);
            let mut crc = RECT { left: (right - cwidth).max(lay.status.left), top: lay.status.top, right, bottom: lay.status.bottom };
            let w = wide(&ctxt);
            DrawTextW(mem, w.as_ptr(), -1, &mut crc, DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            right -= cwidth + 12;
        }
        if !st.model_name.is_empty() && right > lay.status.left + 16 {
            SetTextColor(mem, mix(p.dim, p.text, 0.35));
            let mut mrc = RECT { left: lay.status.left, top: lay.status.top, right, bottom: lay.status.bottom };
            let w = wide(&st.model_name);
            DrawTextW(mem, w.as_ptr(), -1, &mut mrc, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
        }
        SelectObject(mem, oldf);
    }

    let small = font_handle(&FONT_SMALL);
    let pad_in = 14;
    let text_w = (lay.conv.right - lay.conv.left - 2 * pad_in - 10).max(60);

    let mut chat = CHAT.lock().unwrap();
    chat.width = text_w;

    // parse markdown and wrap every block: heights, highlight spans and hit-testing share this layout
    let mut preps: Vec<BlockPrep> = Vec::with_capacity(chat.blocks.len());
    for b in &chat.blocks {
        let (label, label_color, is_tool, err_color) = match b.role {
            Role::You => (Some(t!("Вы", "You", ja: "あなた", pt: "Você", zh: "你").to_string()), p.accent, false, None),
            Role::Agent => (Some(t!("Агент", "Agent", ja: "エージェント", pt: "Agente", zh: "助手").to_string()), p.accent, false, None),
            Role::Tool => (None, p.dim, true, None),
            Role::Error => (Some("!".to_string()), rgb(255, 99, 88), false, Some(rgb(255, 120, 110))),
        };
        let md_lines = if is_tool {
            markdown::parse_plain(&b.text, RunKind::Small, LineKind::Normal)
        } else {
            markdown::parse_markdown(&b.text)
        };
        let mut wlines: Vec<WrappedLine> = Vec::new();
        for ml in &md_lines {
            wrap_md_line(mem, ml, text_w, &mut wlines);
        }
        let label_h = if is_tool { 0 } else { LABEL_H };
        let height = label_h + wlines.iter().map(|l| l.line_h).sum::<i32>();
        preps.push(BlockPrep { label, label_color, err_color, label_h, lines: wlines, height });
    }
    let total = pad_in + preps.iter().map(|b| b.height + HEAD_GAP).sum::<i32>() + pad_in;
    let view_h = lay.conv.bottom - lay.conv.top;
    let max_scroll = (total - view_h).max(0);
    if chat.stick { chat.scroll = max_scroll; }
    chat.scroll = chat.scroll.clamp(0, max_scroll);
    if chat.scroll >= max_scroll { chat.stick = true; }
    let scroll = chat.scroll;
    let sel = sel_range(&chat);

    let saved_dc = SaveDC(mem);
    let rgn = CreateRectRgn(lay.conv.left, lay.conv.top, lay.conv.right, lay.conv.bottom);
    SelectClipRgn(mem, rgn);
    let hl_brush = CreateSolidBrush(mix(p.bg, p.accent, 0.32));
    let code_bg = CreateSolidBrush(mix(p.bg, p.text, 0.06));
    let inline_bg = CreateSolidBrush(mix(p.bg, p.text, 0.12));
    let quote_bar = CreateSolidBrush(mix(p.bg, p.accent, 0.55));
    let rule_brush = CreateSolidBrush(p.line);
    let link_ul = CreateSolidBrush(p.accent);

    let mut geom: Vec<BlockGeom> = Vec::with_capacity(preps.len());
    let mut y = lay.conv.top + pad_in - scroll;
    for (bi, prep) in preps.iter().enumerate() {
        let top = y;
        let mut bgeom = BlockGeom { top, bottom: top + prep.height, label_h: prep.label_h, lines: Vec::new() };
        if top + prep.height > lay.conv.top && top < lay.conv.bottom {
            if let Some(lbl) = &prep.label {
                draw_label(mem, small, prep.label_color, lbl, lay.conv.left + pad_in, top, text_w, prep.label_h);
            }
        }
        let mut ly = top + prep.label_h;
        for wl in &prep.lines {
            let indent = if wl.kind == LineKind::Quote { 10 } else { 0 };
            let lx = lay.conv.left + pad_in + indent;
            let visible = ly + wl.line_h > lay.conv.top && ly < lay.conv.bottom;
            if visible {
                if wl.kind == LineKind::CodeBlock {
                    let bgr = RECT { left: lay.conv.left + pad_in - 4, top: ly, right: lay.conv.right - 6, bottom: ly + wl.line_h };
                    FillRect(mem, &bgr, code_bg);
                } else if wl.kind == LineKind::Quote {
                    let bgr = RECT { left: lx - 7, top: ly + 1, right: lx - 4, bottom: ly + wl.line_h - 1 };
                    FillRect(mem, &bgr, quote_bar);
                } else if wl.kind == LineKind::Rule {
                    let rr = RECT { left: lx, top: ly + wl.line_h / 2, right: lay.conv.right - pad_in, bottom: ly + wl.line_h / 2 + 1 };
                    FillRect(mem, &rr, rule_brush);
                }
                if wl.kind != LineKind::Rule {
                    let mut ci = 0usize;
                    for r in &wl.runs {
                        let nch = r.text.chars().count();
                        if r.kind == RunKind::Code && nch > 0 {
                            let xa = lx + wl.xs[ci];
                            let xb = lx + wl.xs[ci + nch];
                            let r2 = RECT { left: xa - 1, top: ly + 1, right: xb + 1, bottom: ly + wl.line_h - 1 };
                            FillRect(mem, &r2, inline_bg);
                        }
                        ci += nch;
                    }
                }
            }
            let mut sel_span: Option<(usize, usize)> = None;
            if let Some((lo, hi)) = sel {
                if bi >= lo.block && bi <= hi.block {
                    let s_ch = if bi == lo.block { lo.ch } else { 0 };
                    let e_ch = if bi == hi.block { hi.ch } else { usize::MAX };
                    let mut a: Option<usize> = None;
                    let mut b = 0usize;
                    for (ci, r) in wl.raw.iter().enumerate() {
                        if *r >= s_ch && *r < e_ch {
                            if a.is_none() { a = Some(ci); }
                            b = ci + 1;
                        }
                    }
                    if let Some(a) = a {
                        if b > a { sel_span = Some((a, b)); }
                    }
                }
            }
            if visible {
                if let Some((a, b)) = sel_span {
                    let r = RECT { left: lx + wl.xs[a], top: ly, right: lx + wl.xs[b], bottom: ly + wl.line_h };
                    FillRect(mem, &r, hl_brush);
                }
                if wl.kind != LineKind::Rule {
                    let mut ci = 0usize;
                    for r in &wl.runs {
                        let nch = r.text.chars().count();
                        if nch > 0 {
                            let rx = lx + wl.xs[ci];
                            let fg = run_fg(r.kind, prep.err_color);
                            let font = run_font(r.kind);
                            let oldf = SelectObject(mem, font as HGDIOBJ);
                            SetTextColor(mem, fg);
                            SetBkMode(mem, TRANSPARENT as i32);
                            let w: Vec<u16> = r.text.encode_utf16().collect();
                            TextOutW(mem, rx, ly, w.as_ptr(), w.len() as i32);
                            SelectObject(mem, oldf);
                            if r.kind == RunKind::Link {
                                let ux = RECT { left: rx, top: ly + wl.line_h - 2, right: lx + wl.xs[ci + nch], bottom: ly + wl.line_h - 1 };
                                FillRect(mem, &ux, link_ul);
                            }
                        }
                        ci += nch;
                    }
                }
            }
            bgeom.lines.push(LineGeom {
                x: lx, y: ly, h: wl.line_h, raw: wl.raw.clone(), ws: wl.xs.clone(),
                text: wl.text.clone(), hard: wl.hard, src_pos: wl.src_pos,
            });
            ly += wl.line_h;
        }
        geom.push(bgeom);
        y += prep.height + HEAD_GAP;
    }
    chat.geom = geom;
    DeleteObject(hl_brush as HGDIOBJ);
    DeleteObject(code_bg as HGDIOBJ);
    DeleteObject(inline_bg as HGDIOBJ);
    DeleteObject(quote_bar as HGDIOBJ);
    DeleteObject(rule_brush as HGDIOBJ);
    DeleteObject(link_ul as HGDIOBJ);
    RestoreDC(mem, saved_dc);
    DeleteObject(rgn as HGDIOBJ);
    drop(chat);

    // input border
    let border = CreateSolidBrush(p.line);
    FrameRect(mem, &lay.input, border);
    DeleteObject(border as HGDIOBJ);

    // scrollbar hint: a thin bar on the right when there is something to scroll
    if max_scroll > 0 {
        let track_h = view_h - 8;
        let bar_h = ((view_h as f32 / total as f32) * track_h as f32).max(24.0) as i32;
        let bar_y = lay.conv.top + 4 + ((scroll as f32 / max_scroll as f32) * (track_h - bar_h) as f32) as i32;
        let sb = CreateSolidBrush(p.line);
        let r = RECT { left: cw - 5, top: bar_y, right: cw - 2, bottom: bar_y + bar_h };
        FillRect(mem, &r, sb);
        DeleteObject(sb as HGDIOBJ);
    }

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

unsafe fn set_clipboard(hwnd: HWND, text: &str) {
    let w = wide(text);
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
    set_clipboard(hwnd, &text);
}

unsafe fn copy_selection(hwnd: HWND) {
    let text = { let chat = CHAT.lock().unwrap(); selection_text(&chat) };
    if !text.is_empty() { set_clipboard(hwnd, &text); }
}

unsafe fn update_status(hwnd: HWND) {
    let (streaming, title) = {
        let chat = CHAT.lock().unwrap();
        let t = if chat.streaming { format!("WinRust Agent — {}", t!("работает…", "working…")) } else { "WinRust Agent".to_string() };
        (chat.streaming, t)
    };
    SetWindowTextW(hwnd, wide(&title).as_ptr());
    let glyph = if streaming { "\u{E71A}" } else { "\u{E724}" };
    SetWindowTextW(GetDlgItem(hwnd, ID_SEND), wide(glyph).as_ptr());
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
        chat.sel_anchor = None;
        chat.sel_focus = None;
    }
    send_prompt(&text);
    InvalidateRect(hwnd, null(), 0);
}

fn history_to_blocks(data: &serde_json::Value) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    let msgs: Vec<serde_json::Value> = data.get("messages").and_then(|m| m.as_array()).cloned().unwrap_or_default();
    let start = msgs.len().saturating_sub(80); // keep the window light: restore the tail of long sessions
    for m in &msgs[start..] {
        let role = m.get("role").and_then(|x| x.as_str()).unwrap_or("");
        let content = m.get("content");
        match role {
            "user" => {
                let mut parts: Vec<String> = Vec::new();
                if let Some(arr) = content.and_then(|c| c.as_array()) {
                    for blk in arr {
                        match blk.get("type").and_then(|x| x.as_str()) {
                            Some("text") => if let Some(t) = blk.get("text").and_then(|x| x.as_str()) { parts.push(t.to_string()); },
                            Some("image") => parts.push("[image]".to_string()),
                            Some("media") => parts.push("[media]".to_string()),
                            _ => {}
                        }
                    }
                } else if let Some(t) = content.and_then(|c| c.as_str()) {
                    parts.push(t.to_string());
                }
                let text = parts.join("\n").trim().to_string();
                if !text.is_empty() { blocks.push(Block { role: Role::You, text, id: String::new() }); }
            }
            "assistant" => {
                let mut cur = String::new();
                if let Some(arr) = content.and_then(|c| c.as_array()) {
                    for blk in arr {
                        match blk.get("type").and_then(|x| x.as_str()) {
                            Some("text") => {
                                if let Some(t) = blk.get("text").and_then(|x| x.as_str()) {
                                    if !cur.is_empty() { cur.push_str("\n\n"); }
                                    cur.push_str(t);
                                }
                            }
                            Some("toolCall") => {
                                let t = cur.trim_end().to_string();
                                if !t.is_empty() { blocks.push(Block { role: Role::Agent, text: t, id: String::new() }); }
                                cur.clear();
                                let name = blk.get("name").and_then(|x| x.as_str()).unwrap_or("tool");
                                let id = blk.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string();
                                let args = args_preview(blk.get("arguments").unwrap_or(&serde_json::Value::Null));
                                let line = if args.is_empty() { format!("⚙ {name}") } else { format!("⚙ {name} · {args}") };
                                blocks.push(Block { role: Role::Tool, text: line, id });
                            }
                            _ => {}
                        }
                    }
                }
                let t = cur.trim_end().to_string();
                if !t.is_empty() { blocks.push(Block { role: Role::Agent, text: t, id: String::new() }); }
            }
            "toolResult" => {
                let id = m.get("toolCallId").and_then(|x| x.as_str()).unwrap_or("");
                let err = m.get("isError").and_then(|x| x.as_bool()).unwrap_or(false);
                let result = truncate(&result_text(m), 1500);
                if let Some(b) = blocks.iter_mut().rev().find(|b| b.role == Role::Tool && !b.id.is_empty() && b.id == id) {
                    if err { b.text.push_str("\n✗ "); } else if !result.is_empty() { b.text.push('\n'); }
                    if !result.is_empty() { b.text.push_str(result.trim_end()); }
                }
            }
            _ => {}
        }
    }
    blocks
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
        K_HISTORY => {
            if chat.blocks.is_empty() {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                    chat.blocks = history_to_blocks(&v);
                    chat.streaming = false;
                    chat.stick = true;
                    chat.scroll = 0;
                    chat.geom.clear();
                    chat.sel_anchor = None;
                    chat.sel_focus = None;
                }
            }
        }
        K_STATE => {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                let mo = v.get("model");
                let model_name = mo
                    .and_then(|m| m.get("name").or_else(|| m.get("id")))
                    .and_then(|x| x.as_str()).unwrap_or("").to_string();
                let model_id = mo.and_then(|m| m.get("id")).and_then(|x| x.as_str()).unwrap_or("").to_string();
                let provider = mo.and_then(|m| m.get("provider")).and_then(|x| x.as_str()).unwrap_or("").to_string();
                let ctx = v.get("contextTokens").and_then(|x| x.as_u64()).unwrap_or(0);
                let win = v.get("contextWindow").and_then(|x| x.as_u64()).unwrap_or(0);
                if let Ok(mut st) = STATUS.lock() {
                    *st = Status { model_name, model_id, provider, ctx, win };
                }
            }
        }
        K_MODELS => {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                let arr = v.get("models").and_then(|m| m.as_array()).cloned().unwrap_or_default();
                let list: Vec<ModelInfo> = arr.iter().map(|m| {
                    let id = m.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string();
                    let name = m.get("name").and_then(|x| x.as_str()).map(|x| x.to_string()).unwrap_or_else(|| id.clone());
                    ModelInfo {
                        provider: m.get("provider").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                        id,
                        name,
                        context_window: m.get("contextWindow").and_then(|x| x.as_u64()).unwrap_or(0),
                    }
                }).collect();
                if !list.is_empty() { *MODELS.lock().unwrap() = list; }
            }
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
    let idx = match id {
        ID_MIN => 0, ID_MAX => 1, ID_CLOSE => 2,
        ID_NEW => 3, ID_SETTINGS => 4, ID_RETRY => 5,
        _ => -1,
    };
    let pressed = dis.itemState & ODS_SELECTED as u32 != 0;
    let is_hot = idx >= 0 && (HOT_TITLE.load(Relaxed) >> idx) & 1 != 0;
    let is_title_glyph = matches!(id, ID_MIN | ID_MAX | ID_CLOSE);
    // clear the whole item rect with what sits behind the rounded shape (kills the white native corners)
    let under = if is_title_glyph { title_bg } else { p.bg };
    let ub = CreateSolidBrush(under);
    FillRect(dis.hDC, &dis.rcItem, ub);
    DeleteObject(ub as HGDIOBJ);
    let mut tmp = vec![0u16; 64];
    let n = GetWindowTextW(dis.hwndItem, tmp.as_mut_ptr(), 64);
    let label = String::from_utf16_lossy(&tmp[..n.max(0) as usize]);

    if is_title_glyph {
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

    if id == ID_SETTINGS {
        // toolbar gear pill: accent-tinted while settings/models are open
        let active = VIEW.load(Relaxed) != 0;
        let (bg, fg) = if active {
            if is_hot || pressed { (mix(p.bg, p.accent, 0.30), p.accent) } else { (mix(p.bg, p.accent, 0.20), p.accent) }
        } else if pressed { (mix(p.bg, p.text, 0.20), p.text) }
        else if is_hot { (mix(p.bg, p.text, 0.12), p.text) }
        else { (mix(p.bg, p.text, 0.07), p.text) };
        let b = CreateSolidBrush(bg);
        let pen = CreatePen(PS_SOLID as i32, 1, if active { p.accent } else { p.line });
        let oldpen = SelectObject(dis.hDC, pen as HGDIOBJ);
        SelectObject(dis.hDC, b as HGDIOBJ);
        let r = dis.rcItem;
        RoundRect(dis.hDC, r.left, r.top, r.right, r.bottom, 8, 8);
        SelectObject(dis.hDC, oldpen);
        DeleteObject(pen as HGDIOBJ);
        DeleteObject(b as HGDIOBJ);
        let old = SelectObject(dis.hDC, font_handle(&FONT_GLYPH) as HGDIOBJ);
        SetTextColor(dis.hDC, fg);
        SetBkMode(dis.hDC, TRANSPARENT as i32);
        let w = wide(&label);
        let mut rc = r;
        DrawTextW(dis.hDC, w.as_ptr(), -1, &mut rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(dis.hDC, old);
        return;
    }

    if id == ID_SEND {
        // square accent icon button: paper plane / stop square
        let bg = if pressed { mix(p.accent, 0, 0.25) } else { p.accent };
        let b = CreateSolidBrush(bg);
        let pen = CreatePen(PS_SOLID as i32, 1, bg);
        let oldpen = SelectObject(dis.hDC, pen as HGDIOBJ);
        SelectObject(dis.hDC, b as HGDIOBJ);
        let r = dis.rcItem;
        let rad = 12;
        RoundRect(dis.hDC, r.left, r.top, r.right, r.bottom, rad, rad);
        SelectObject(dis.hDC, oldpen);
        DeleteObject(pen as HGDIOBJ);
        DeleteObject(b as HGDIOBJ);
        let old = SelectObject(dis.hDC, font_handle(&FONT_ICON) as HGDIOBJ);
        SetTextColor(dis.hDC, contrast_fg(p.accent));
        SetBkMode(dis.hDC, TRANSPARENT as i32);
        let w = wide(&label);
        let mut rc = r;
        DrawTextW(dis.hDC, w.as_ptr(), -1, &mut rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(dis.hDC, old);
        return;
    }

    // secondary pill: New chat / Back in the header, Retry above the input
    let (bg, fg) = if pressed { (mix(under, p.text, 0.20), p.text) }
    else if is_hot { (mix(under, p.text, 0.12), p.text) }
    else { (mix(under, p.text, 0.07), p.text) };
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

unsafe fn tray_nid(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_UID;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    let inst = GetModuleHandleW(null_mut());
    let mut ic = LoadIconW(inst, 1 as *const u16);
    if ic.is_null() { ic = LoadIconW(null_mut(), IDI_APPLICATION); }
    nid.hIcon = ic;
    let tip = wide("WinRust Agent");
    let n = tip.len().min(nid.szTip.len());
    nid.szTip[..n].copy_from_slice(&tip[..n]);
    nid
}

unsafe fn tray_add(hwnd: HWND) {
    let nid = tray_nid(hwnd);
    if Shell_NotifyIconW(NIM_ADD, &nid) != 0 {
        TRAY_ADDED.store(true, Relaxed);
        KillTimer(hwnd, TRAY_TIMER);
    } else {
        TRAY_ADDED.store(false, Relaxed);
        SetTimer(hwnd, TRAY_TIMER, 3000, None);
    }
}

unsafe fn tray_remove(hwnd: HWND) {
    if TRAY_ADDED.swap(false, Relaxed) {
        let nid = tray_nid(hwnd);
        Shell_NotifyIconW(NIM_DELETE, &nid);
    }
    KillTimer(hwnd, TRAY_TIMER);
}

unsafe fn show_agent(hwnd: HWND) {
    ShowWindow(hwnd, SW_RESTORE);
    ShowWindow(hwnd, SW_SHOW);
    SetForegroundWindow(hwnd);
    if VIEW.load(Relaxed) == 0 { SetFocus(GetDlgItem(hwnd, ID_INPUT)); }
}

unsafe fn stop_pi() {
    *PI_IN.lock().unwrap() = None;
    let pid = PI_PID.swap(0, Relaxed);
    if pid != 0 {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if !h.is_null() {
            TerminateProcess(h, 1);
            CloseHandle(h);
        }
    }
}

unsafe fn tray_menu(hwnd: HWND) {
    let menu = CreatePopupMenu();
    let m_open = wide(t!("Открыть", "Open"));
    let m_close = wide(t!("Закрыть", "Close"));
    AppendMenuW(menu, MF_STRING, TRAY_CMD_OPEN as usize, m_open.as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING, TRAY_CMD_CLOSE as usize, m_close.as_ptr());
    SetMenuDefaultItem(menu, TRAY_CMD_OPEN as u32, 0);
    let mut pt: POINT = std::mem::zeroed();
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, null());
    DestroyMenu(menu);
    PostMessageW(hwnd, 0 /* WM_NULL */, 0, 0);
    if chosen == TRAY_CMD_OPEN { show_agent(hwnd); }
    else if chosen == TRAY_CMD_CLOSE { PostMessageW(hwnd, WM_QUIT_AGENT, 0, 0); }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // borderless custom title bar: the whole window is client area (WS_THICKFRAME only gives the resize behaviour)
    if msg == WM_NCCALCSIZE && wp != 0 { return 0; }
    if msg == WM_NCPAINT { return 0; }   // never let the system draw a frame around the borderless window
    if msg == WM_NCACTIVATE { return 1; } // nor repaint it on focus changes
    if msg == TASKBAR_MSG.load(Relaxed) && msg != 0 { tray_add(hwnd); return 0; } // shell restarted: re-register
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
            let send = CreateWindowExW(0, wide("BUTTON").as_ptr(), wide("\u{E724}").as_ptr(),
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
            let mk_title_btn = |glyph: &str, id: i32| CreateWindowExW(0, wide("BUTTON").as_ptr(), wide(glyph).as_ptr(),
                (WS_CHILD as i32 | WS_VISIBLE as i32 | BS_OWNERDRAW) as u32,
                0, 0, 10, 10, hwnd, id as *mut c_void, inst, null());
            let _ = send;
            let tmin = mk_title_btn("\u{E921}", ID_MIN);
            let tmax = mk_title_btn("\u{E922}", ID_MAX);
            let tclose = mk_title_btn("\u{E8BB}", ID_CLOSE);
            let tset = mk_title_btn("\u{E713}", ID_SETTINGS);
            SetWindowSubclass(tmin, Some(title_sub), 0, 0);
            SetWindowSubclass(tmax, Some(title_sub), 1, 0);
            SetWindowSubclass(tclose, Some(title_sub), 2, 0);
            SetWindowSubclass(newb, Some(title_sub), 3, 0);
            SetWindowSubclass(tset, Some(title_sub), 4, 0);
            SetWindowSubclass(retry, Some(title_sub), 5, 0);
            let _ = tset;
            let _ = input;
            apply_theme(hwnd);
            let cue = wide(t!("Спросить pi…", "Ask pi…"));
            SendMessageW(input, 0x1501 /* EM_SETCUEBANNER */, 1, cue.as_ptr() as isize);
            SetWindowSubclass(input, Some(input_sub), 1, 0);
            tray_add(hwnd);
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
                send_frame(serde_json::json!({ "id": cmd_id(), "type": "get_state" }).to_string());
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
        WM_TIMER if wp == TRAY_TIMER => {
            tray_add(hwnd);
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
            mmi.ptMinTrackSize.x = 380;
            mmi.ptMinTrackSize.y = 520;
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
            mv(GetDlgItem(hwnd, ID_SETTINGS), lay.tset);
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
                        match VIEW.load(Relaxed) {
                            2 => show_view(hwnd, 1),
                            1 => show_view(hwnd, 0),
                            _ => {
                                send_frame(serde_json::json!({ "id": cmd_id(), "type": "new_session" }).to_string());
                                send_frame(serde_json::json!({ "id": cmd_id(), "type": "get_state" }).to_string());
                                let mut chat = CHAT.lock().unwrap();
                                chat.blocks.clear();
                                chat.streaming = false;
                                chat.scroll = 0;
                                chat.stick = true;
                                chat.sel_anchor = None;
                                chat.sel_focus = None;
                                chat.dragging = false;
                                chat.geom.clear();
                                drop(chat);
                                update_status(hwnd);
                            }
                        }
                    }
                    ID_SETTINGS => {
                        let v = VIEW.load(Relaxed);
                        show_view(hwnd, if v == 1 { 0 } else { 1 });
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
            let view = VIEW.load(Relaxed);
            let delta = ((wp >> 16) as i16) as i32;
            if view == 2 {
                let mut cr: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut cr);
                let ml = models_layout(cr.right, cr.bottom);
                let view_h = (ml.list.bottom - ml.list.top).max(1);
                let n = MODELS.lock().unwrap().len() as i32;
                let max_scroll = (n * MODEL_ROW_H - view_h).max(0);
                let mut sc = MODEL_SCROLL.lock().unwrap();
                *sc = (*sc - delta / 120 * MODEL_ROW_H * 3).clamp(0, max_scroll);
                drop(sc);
                InvalidateRect(hwnd, null(), 0);
                return 0;
            }
            if view != 0 { return 0; }
            let mut chat = CHAT.lock().unwrap();
            chat.stick = false;
            chat.scroll = (chat.scroll - delta / 120 * 60).max(0);
            drop(chat);
            InvalidateRect(hwnd, null(), 0);
            return 0;
        }
        WM_LBUTTONDOWN => {
            SetFocus(hwnd);
            let pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y: ((lp >> 16) & 0xFFFF) as i16 as i32 };
            let mut cr: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut cr);
            let view = VIEW.load(Relaxed);
            if view == 1 {
                let sl = settings_layout(cr.right, cr.bottom);
                let inside = |r: &RECT| pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom;
                if inside(&sl.row_resume) {
                    set_resume(!resume_on());
                    InvalidateRect(hwnd, null(), 0);
                } else if inside(&sl.row_yolo) {
                    set_yolo(!yolo_on());
                    InvalidateRect(hwnd, null(), 0);
                } else if inside(&sl.row_model) {
                    show_view(hwnd, 2);
                }
                return 0;
            }
            if view == 2 {
                let ml = models_layout(cr.right, cr.bottom);
                let scroll = *MODEL_SCROLL.lock().unwrap();
                let picked = {
                    let models = MODELS.lock().unwrap();
                    model_index_at(&ml, scroll, models.len(), pt).map(|i| models[i].clone())
                };
                if let Some(m) = picked {
                    let st = STATUS.lock().unwrap().clone();
                    if m.provider == st.provider && m.id == st.model_id {
                        show_view(hwnd, 1);
                    } else {
                        send_frame(serde_json::json!({
                            "id": cmd_id(), "type": "set_model",
                            "provider": m.provider, "modelId": m.id
                        }).to_string());
                        show_view(hwnd, 1);
                    }
                }
                return 0;
            }
            let lay = layout(cr.right, cr.bottom);
            if pt.x >= lay.conv.left && pt.x < lay.conv.right && pt.y >= lay.conv.top && pt.y < lay.conv.bottom {
                let mut chat = CHAT.lock().unwrap();
                if let Some(p0) = hit_test(&chat, pt) {
                    chat.sel_anchor = Some(p0);
                    chat.sel_focus = Some(p0);
                    chat.dragging = true;
                }
                drop(chat);
                SetCapture(hwnd);
                InvalidateRect(hwnd, null(), 0);
            }
            return 0;
        }
        WM_MOUSEMOVE => {
            if VIEW.load(Relaxed) == 2 {
                let pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y: ((lp >> 16) & 0xFFFF) as i16 as i32 };
                let mut cr: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut cr);
                let ml = models_layout(cr.right, cr.bottom);
                let scroll = *MODEL_SCROLL.lock().unwrap();
                let n = MODELS.lock().unwrap().len();
                let idx = model_index_at(&ml, scroll, n, pt).map(|i| i as isize).unwrap_or(-1);
                if HOT_MODEL.swap(idx, Relaxed) != idx { InvalidateRect(hwnd, null(), 0); }
                return 0;
            }
            if CHAT.lock().unwrap().dragging {
                let pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y: ((lp >> 16) & 0xFFFF) as i16 as i32 };
                let mut chat = CHAT.lock().unwrap();
                if let Some(p0) = hit_test(&chat, pt) { chat.sel_focus = Some(p0); }
                drop(chat);
                InvalidateRect(hwnd, null(), 0);
            }
            return 0;
        }
        WM_LBUTTONUP => {
            let mut chat = CHAT.lock().unwrap();
            if chat.dragging {
                chat.dragging = false;
                if chat.sel_anchor == chat.sel_focus {
                    chat.sel_anchor = None;
                    chat.sel_focus = None;
                }
                drop(chat);
                ReleaseCapture();
                InvalidateRect(hwnd, null(), 0);
            }
            return 0;
        }
        WM_CAPTURECHANGED => {
            CHAT.lock().unwrap().dragging = false;
            return 0;
        }
        WM_LBUTTONDBLCLK => {
            if VIEW.load(Relaxed) != 0 { return 0; }
            let pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y: ((lp >> 16) & 0xFFFF) as i16 as i32 };
            let mut chat = CHAT.lock().unwrap();
            if let Some(pos) = hit_test(&chat, pt) {
                if let Some(b) = chat.blocks.get(pos.block) {
                    let chars: Vec<char> = b.text.chars().collect();
                    if !chars.is_empty() {
                        let i = pos.ch.min(chars.len() - 1);
                        let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '\\');
                        if chars[i].is_whitespace() {
                            let mut a = i; while a > 0 && chars[a - 1].is_whitespace() { a -= 1; }
                            let mut z = i + 1; while z < chars.len() && chars[z].is_whitespace() { z += 1; }
                            chat.sel_anchor = Some(SelPos { block: pos.block, ch: a });
                            chat.sel_focus = Some(SelPos { block: pos.block, ch: z });
                        } else if word(chars[i]) {
                            let mut a = i; while a > 0 && word(chars[a - 1]) { a -= 1; }
                            let mut z = i + 1; while z < chars.len() && word(chars[z]) { z += 1; }
                            chat.sel_anchor = Some(SelPos { block: pos.block, ch: a });
                            chat.sel_focus = Some(SelPos { block: pos.block, ch: z });
                        } else {
                            chat.sel_anchor = Some(SelPos { block: pos.block, ch: i });
                            chat.sel_focus = Some(SelPos { block: pos.block, ch: i + 1 });
                        }
                    }
                }
            }
            drop(chat);
            InvalidateRect(hwnd, null(), 0);
            return 0;
        }
        WM_RBUTTONUP => {
            if VIEW.load(Relaxed) != 0 { return 0; }
            let has_sel = { let chat = CHAT.lock().unwrap(); sel_range(&chat).is_some() };
            let menu = CreatePopupMenu();
            let m_copy = wide(t!("Копировать", "Copy"));
            let m_all = wide(t!("Копировать всё", "Copy all"));
            AppendMenuW(menu, MF_STRING | if has_sel { MF_ENABLED } else { MF_GRAYED }, 2, m_copy.as_ptr());
            AppendMenuW(menu, MF_STRING, 1, m_all.as_ptr());
            if has_sel { SetMenuDefaultItem(menu, 2, 0); }
            let mut pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y: ((lp >> 16) & 0xFFFF) as i16 as i32 };
            ClientToScreen(hwnd, &mut pt);
            let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, null());
            DestroyMenu(menu);
            if chosen == 2 { copy_selection(hwnd); }
            else if chosen == 1 { copy_all(hwnd); }
            return 0;
        }
        WM_KEYDOWN => {
            if wp == VK_ESCAPE as usize && VIEW.load(Relaxed) != 0 {
                show_view(hwnd, if VIEW.load(Relaxed) == 2 { 1 } else { 0 });
                return 0;
            }
            if VIEW.load(Relaxed) != 0 { return 0; }
            if wp == 'C' as usize && GetKeyState(VK_CONTROL as i32) < 0 {
                let has_sel = { let chat = CHAT.lock().unwrap(); sel_range(&chat).is_some() };
                if has_sel { copy_selection(hwnd); } else { copy_all(hwnd); }
                return 0;
            }
            if wp == VK_ESCAPE as usize {
                let mut chat = CHAT.lock().unwrap();
                if chat.sel_anchor.is_some() {
                    chat.sel_anchor = None;
                    chat.sel_focus = None;
                    drop(chat);
                    InvalidateRect(hwnd, null(), 0);
                    return 0;
                }
            }
            if wp == VK_HOME as usize || wp == VK_END as usize || wp == VK_PRIOR as usize || wp == VK_NEXT as usize {
                let mut cr: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut cr);
                let step = ((cr.bottom - 160) * 3 / 4).max(60);
                let mut chat = CHAT.lock().unwrap();
                if wp == VK_HOME as usize { chat.scroll = 0; chat.stick = false; }
                else if wp == VK_END as usize { chat.stick = true; }
                else if wp == VK_PRIOR as usize { chat.stick = false; chat.scroll = (chat.scroll - step).max(0); }
                else { chat.stick = false; chat.scroll += step; }
                drop(chat);
                InvalidateRect(hwnd, null(), 0);
                return 0;
            }
        }
        WM_HOTKEY if wp as i32 == HOTKEY_ID => {
            if IsWindowVisible(hwnd) == 0 || (GetWindowLongW(hwnd, GWL_STYLE) as u32) & WS_MINIMIZE != 0 {
                show_agent(hwnd);
            } else {
                ShowWindow(hwnd, SW_MINIMIZE);
            }
            return 0;
        }
        WM_TRAY => {
            let ev = lp as u32;
            if ev == WM_LBUTTONUP || ev == WM_LBUTTONDBLCLK {
                show_agent(hwnd);
            } else if ev == WM_RBUTTONUP {
                tray_menu(hwnd);
            }
            return 0;
        }
        WM_MOVING | WM_EXITSIZEMOVE => { save_geometry(hwnd); return 0; }
        WM_CLOSE => {
            // closing the window keeps the session alive in the tray; end it from the tray menu
            save_geometry(hwnd);
            ShowWindow(hwnd, SW_HIDE);
            return 0;
        }
        WM_QUIT_AGENT => {
            DestroyWindow(hwnd);
            return 0;
        }
        WM_DESTROY => {
            tray_remove(hwnd);
            stop_pi();
            PostQuitMessage(0);
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

unsafe fn register_wide(class_name: &str) -> Vec<u16> {
    let cname = wide(class_name);
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
        lpfnWndProc: Some(proc),
        hInstance: GetModuleHandleW(null_mut()),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: CreateSolidBrush(pal().bg),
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
        TASKBAR_MSG.store(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), Relaxed);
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