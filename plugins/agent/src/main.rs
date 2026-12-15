//! WinRust Agent: a chat window on the desktop that talks to pi over its RPC mode.
//!
//! A plain top-level window (not topmost): app windows cover it, it minimises to the bar like any app,
//! and the agent keeps working while it is hidden — the window is only a view onto the pi process.
//!
//! - pi is started once with `--mode rpc`; prompts go in as JSON lines on its stdin,
//!   events (agent_start, text_delta, tool_execution_*, agent_end, error) come back on its stdout.
//! - Win+C toggles the window; its size and place are remembered in %APPDATA%\WinRust\agent-window.txt.
//! - The pi executable: %APPDATA%\WinRust\agent-pi.txt holds its path, else pi.exe next to agent.exe.
#![allow(unused_unsafe)]
use std::collections::VecDeque;
use std::ffi::c_void;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::mpsc;
use std::sync::Mutex;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::EM_SCROLLCARET;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, MOD_WIN, VK_RETURN};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const EN_KEYDOWN: u32 = 0x0200; // not in windows-sys

const WM_PI_EVENT: u32 = WM_APP + 1; // wParam = event kind, lParam = Box<str> as isize
const KIND_USER: usize = 1;
const KIND_ASSISTANT_START: usize = 2;
const KIND_DELTA: usize = 3;
const KIND_TOOL: usize = 4;
const KIND_END: usize = 5;
const KIND_ERROR: usize = 6;
const HOTKEY_ID: i32 = 1;

static PI_IN: Mutex<Option<std::process::ChildStdin>> = Mutex::new(None);
// pi events waiting for the UI thread; WM_PI_EVENT is just the wake-up signal
static STORE: Mutex<VecDeque<(usize, String)>> = Mutex::new(VecDeque::new());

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
    PathBuf::from("pi.exe") // PATH
}

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }

// ---------- the pi RPC client: one reader thread, events posted to the window ----------

fn start_pi(hwnd: HWND, tx: mpsc::Sender<(usize, String)>) {
    let exe = pi_exe();
    let mut cmd = std::process::Command::new(&exe);
    // --no-extensions: the user's ~/.pi/agent settings may hold TS-pi extensions the Rust pi cannot load
    cmd.arg("--mode").arg("rpc").arg("--no-extensions").stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => { let _ = tx.send((KIND_ERROR, format!("could not start {} (--mode rpc): {e}", exe.display()))); return; }
    };
    *PI_IN.lock().unwrap() = child.stdin.take();
    let stdout = child.stdout.take().unwrap();
    std::thread::spawn(move || {
        // keep the child alive for the process lifetime
        let mut child = child;
        let buf = std::io::BufReader::new(stdout);
        for line in buf.lines().flatten() {
            let line = line.trim();
            if line.is_empty() { continue; }
            let v: serde_json::Value = match serde_json::from_str(line) { Ok(v) => v, Err(_) => continue };
            let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
            let data = v.get("data");
            match ty {
                "agent_start" => { let _ = tx.send((KIND_ASSISTANT_START, String::new())); }
                "message_update" => {
                    // the live stream: assistantMessageEvent.type text_delta carries the chunk in "delta"
                    let ae = v.get("assistantMessageEvent");
                    if ae.and_then(|a| a.get("type")).and_then(|x| x.as_str()) == Some("text_delta") {
                        let t = ae.and_then(|a| a.get("delta")).and_then(|x| x.as_str()).unwrap_or("");
                        if !t.is_empty() { let _ = tx.send((KIND_DELTA, t.to_string())); }
                    }
                }
                "text_delta" => {
                    // documented fallback shape: data.text, data.delta, data as string, text
                    let t = data.and_then(|d| d.get("text").or_else(|| d.get("delta")).and_then(|x| x.as_str()))
                        .or_else(|| data.and_then(|d| d.as_str()))
                        .or_else(|| v.get("text").and_then(|x| x.as_str()))
                        .unwrap_or("");
                    if !t.is_empty() { let _ = tx.send((KIND_DELTA, t.to_string())); }
                }
                "tool_execution_start" => {
                    let name = data.or(Some(&v)).and_then(|d| d.get("toolName").or_else(|| d.get("tool")).or_else(|| d.get("name")))
                        .and_then(|x| x.as_str()).unwrap_or("tool");
                    let _ = tx.send((KIND_TOOL, name.to_string()));
                }
                "agent_end" => { let _ = tx.send((KIND_END, String::new())); }
                "error" => {
                    let m = v.get("message").and_then(|x| x.as_str()).unwrap_or("pi error");
                    let _ = tx.send((KIND_ERROR, m.to_string()));
                }
                _ => {} // responses to our own commands and the rest: not shown in v1
            }
        }
        let _ = tx.send((KIND_ERROR, "pi stopped".to_string()));
        let _ = child.wait();
    });
}

fn send_prompt(text: &str) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let id = format!("ui-{}", N.fetch_add(1, Ordering::Relaxed) + 1);
    let frame = serde_json::json!({ "id": id, "type": "prompt", "message": text }).to_string();
    let mut g = PI_IN.lock().unwrap();
    if let Some(w) = g.as_mut() {
        let _ = writeln!(w, "{frame}");
        let _ = w.flush();
    }
}

// ---------- the window ----------

unsafe fn set_text(h: HWND, s: &str) { SetWindowTextW(h, wide(s).as_ptr()); }
unsafe fn get_text(h: HWND) -> String {
    let n = GetWindowTextLengthW(h);
    let mut buf = vec![0u16; (n + 1) as usize];
    let got = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32);
    String::from_utf16_lossy(&buf[..got as usize])
}

unsafe fn layout(hwnd: HWND, log: HWND, input: HWND, send: HWND) {
    let mut r: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut r);
    let (w, h) = ((r.right - r.left) as i32, (r.bottom - r.top) as i32);
    let (ih, bw, pad) = (34, 72, 8);
    let input_h = if w < 380 { 56 } else { ih }; // narrow: the input wraps to two rows above the button
    MoveWindow(input, pad, h - input_h - pad - bw - 4, w - 2 * pad - bw - 4, input_h, 1);
    MoveWindow(send, w - pad - bw, h - input_h - pad - bw - 4, bw, input_h, 1);
    MoveWindow(log, pad, pad, w - 2 * pad, h - input_h - pad - bw - 4 - 2 * pad, 1);
}

unsafe fn save_geometry(hwnd: HWND) {
    let mut r: RECT = std::mem::zeroed();
    GetWindowRect(hwnd, &mut r);
    let dir = appdata().join("WinRust");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("agent-window.txt"), format!("{} {} {} {}", r.left, r.top, r.right - r.left, r.bottom - r.top));
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    static mut LOG: HWND = null_mut();
    static mut INPUT: HWND = null_mut();
    static mut FONT: HFONT = null_mut();
    match msg {
        WM_CREATE => {
            let inst = (*(lp as *mut CREATESTRUCTW)).hInstance;
            let font = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32, CLIP_DEFAULT_PRECIS as u32, CLEARTYPE_QUALITY as u32, DEFAULT_PITCH as u32, wide("Segoe UI").as_ptr());
            FONT = font;
            let edit_st = (WS_CHILD as i32 | WS_VISIBLE as i32 | ES_READONLY | ES_MULTILINE | ES_AUTOVSCROLL) as u32;
            let edit = CreateWindowExW(WS_EX_CLIENTEDGE, wide("EDIT").as_ptr(), wide("").as_ptr(),
                edit_st,
                0, 0, 10, 10, hwnd, 100 as *mut c_void, inst, null());
            let input_st = (WS_CHILD as i32 | WS_VISIBLE as i32 | ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32;
            let input = CreateWindowExW(WS_EX_CLIENTEDGE, wide("EDIT").as_ptr(), wide("").as_ptr(),
                input_st,
                0, 0, 10, 10, hwnd, 101 as *mut c_void, inst, null());
            let send_st = (WS_CHILD as i32 | WS_VISIBLE as i32 | BS_FLAT) as u32;
            let send = CreateWindowExW(0, wide("BUTTON").as_ptr(), wide("Send").as_ptr(),
                send_st,
                0, 0, 10, 10, hwnd, 102 as *mut c_void, inst, null());
            for &c in &[edit, input, send] { SendMessageW(c, WM_SETFONT, font as usize, 1); }
            LOG = edit; INPUT = input;
            set_text(edit, "WinRust Agent — talking to pi.\r\nType a message and press Send (or Enter).\r\n");
            layout(hwnd, edit, input, send);
            let (tx, rx) = mpsc::channel::<(usize, String)>();
            start_pi(hwnd, tx);
            // drain the event channel on a helper thread; events queue up in STORE and the UI thread
            // pops them on WM_PI_EVENT (no heap pointers travel through lParam)
            let hwnd_raw = hwnd as isize;
            std::thread::spawn(move || {
                loop {
                    let (kind, text) = match rx.recv() { Ok(v) => v, Err(_) => return };
                    STORE.lock().unwrap().push_back((kind, text));
                    unsafe { PostMessageW(hwnd_raw as HWND, WM_PI_EVENT, 1, 0); };
                }
            });
            // self-test: 1.5 s in, type into the input, read it back, fire the send branch
            unsafe { SetTimer(hwnd, 99, 1500, None); }
            return 0;
        }
        WM_PI_EVENT => {
            // drain everything queued so far
            let events: Vec<(usize, String)> = {
                let mut g = STORE.lock().unwrap();
                g.drain(..).collect()
            };
            for (kind, text) in events {
                match kind {
                    KIND_USER => {}
                    KIND_ASSISTANT_START => { append(LOG, "\r\nagent: "); }
                    KIND_DELTA => append(LOG, &text),
                    KIND_TOOL => append(LOG, &format!("\r\n  [{text}] ")),
                    KIND_END => append(LOG, "\r\n"),
                    KIND_ERROR => append(LOG, &format!("\r\n! {text}\r\n")),
                    _ => {}
                }
            }
            SendMessageW(LOG, EM_SCROLLCARET, 0, 0);
            return 0;
        }
        WM_SIZE => { layout(hwnd, LOG, INPUT, unsafe { GetDlgItem(hwnd, 102) }); return 0; }
        WM_COMMAND => {
            let id = wp as u32 & 0xFFFF;
            let notif = (wp as u32) >> 16;
            let enter = (lp as u32 & 0xFFFF) == VK_RETURN as u32;
            if (id == 101 && (notif == BN_CLICKED || (notif == EN_KEYDOWN && enter))) || (id == 102 && notif == BN_CLICKED) {
                let input_h = unsafe { GetDlgItem(hwnd, 101) };
                let text = get_text(unsafe { GetDlgItem(hwnd, 101) });
                let text = text.trim().to_string();
                if !text.is_empty() {
                    set_text(unsafe { GetDlgItem(hwnd, 101) }, "");
                    append(LOG, &format!("\r\nyou: {text}\r\n"));
                    send_prompt(&text);
                }
            }
            return 0;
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
        WM_TIMER if wp as i32 == 99 => {
            KillTimer(hwnd, 99);
            let input_h = GetDlgItem(hwnd, 101);
            SetWindowTextW(input_h, wide("ping from self-test").as_ptr());
            let t = get_text(input_h);
            let _ = std::fs::write(std::env::temp_dir().join("agent-debug.txt"), format!("self-test readback: [{t}]\n"));
            append(LOG, &format!("\r\nyou: {t}\r\n"));
            SetWindowTextW(input_h, wide("").as_ptr());
            send_prompt(&t);
            return 0;
        }
        WM_DESTROY => { PostQuitMessage(0); return 0; }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

unsafe fn append(h: HWND, s: &str) {
    if h.is_null() { return; }
    let cur = get_text(h);
    SetWindowTextW(h, wide(&format!("{cur}{s}")).as_ptr());
}

fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let class = register_wide("WinRustAgent", "WinRust Agent");
        let hwnd = CreateWindowExW(0, class.as_ptr(), wide("WinRust Agent").as_ptr(), WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT, CW_USEDEFAULT, 420, 640, null_mut(), null_mut(), GetModuleHandleW(null_mut()), null());
        // remembered geometry
        if let Ok(s) = std::fs::read_to_string(appdata().join("WinRust").join("agent-window.txt")) {
            let n: Vec<i32> = s.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            if n.len() == 4 { SetWindowPos(hwnd, null_mut(), n[0], n[1], n[2], n[3], SWP_NOACTIVATE); }
        }
        ShowWindow(hwnd, SW_SHOWNORMAL);
        if RegisterHotKey(hwnd, HOTKEY_ID, MOD_WIN, 'C' as u32) == 0 { /* another app holds Win+C: the bar button still works */ }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

unsafe fn register_wide(class_name: &str, title: &str) -> Vec<u16> {
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(proc),
        hInstance: GetModuleHandleW(null_mut()),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: (COLOR_WINDOWFRAME + 1) as HBRUSH,
        lpszClassName: wide(class_name).as_ptr(),
        hIcon: LoadIconW(null_mut(), IDI_APPLICATION),
        ..std::mem::zeroed()
    };
    RegisterClassExW(&wc);
    let _ = title;
    wide(class_name)
}