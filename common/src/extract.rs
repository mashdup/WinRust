//! The text of a file for the content search: plain text (UTF-8, UTF-16, the ANSI code page and Windows-1251), Office
//! Open XML (.docx/.xlsx/.pptx are zip files; Windows has no filter for them without Office), and PDF and old Office
//! through the filters Windows ships for its own indexer (IFilter).
use std::{
    ffi::c_void,
    fs,
    io::{Read, Write},
    os::windows::{ffi::OsStrExt, process::CommandExt},
    path::Path,
    process::{Command, Stdio},
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Globalization::{CP_ACP, GetACP, MultiByteToWideChar},
        System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, STGM_SHARE_DENY_NONE},
        System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode},
        UI::Shell::SHCreateStreamOnFileEx,
    },
    core::GUID,
};

const MAX_TEXT: usize = 32 << 20;

/// Lowercased text of the file. Some("") = a binary with no text; None = it could not be read this time.
pub fn text(path: &str) -> Option<String> {
    let ext = Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let t = match ext.as_str() {
        "docx" | "xlsx" | "pptx" => ooxml(&fs::read(path).ok()?)?,
        "pdf" | "doc" | "xls" | "ppt" => apart(path)?,
        _ => plain(&fs::read(path).ok()?),
    };
    Some(t.to_lowercase())
}

/// The argument that turns a WinRust program into the filter process, see `serve_filter`.
const FILTER_ARG: &str = "--filter-text";
const FILTER_TIME: Duration = Duration::from_secs(20);

/// Windows' filters parse whatever file they are given: in a process of their own, so one that crashes or hangs on a
/// broken document takes nothing with it. Such a file counts as one without text until it changes.
fn apart(path: &str) -> Option<String> {
    let mut c = Command::new(std::env::current_exe().ok()?);
    c.args([FILTER_ARG, path]).creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    run(c, FILTER_TIME)
}

/// The child's output; None when it says it could not read the file (exit 1) or did not start.
fn run(mut command: Command, limit: Duration) -> Option<String> {
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut pipe = child.stdout.take()?;
    // read while it runs: a long text would fill the pipe and stall the child
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = pipe.read_to_end(&mut out);
        out
    });
    let end = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let out = reader.join().ok()?;
    match status.and_then(|s| s.code()) {
        Some(0) => Some(String::from_utf8_lossy(&out).into_owned()),
        Some(1) => None,
        _ => Some(String::new()), // crashed or killed
    }
}

/// Call first in `main` of a program that searches file contents: true = this process was the filter and is done.
pub fn serve_filter() -> bool {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|a| a != FILTER_ARG) {
        return false;
    }
    unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) }; // no crash dialog for a broken file
    match args.next().and_then(|p| filtered(&p.to_string_lossy())) {
        Some(text) => {
            let _ = std::io::stdout().write_all(text.as_bytes());
        }
        None => std::process::exit(1),
    }
    true
}

fn plain(data: &[u8]) -> String {
    if let Some(wide) = data.strip_prefix(b"\xff\xfe") {
        let units: Vec<u16> = wide.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        return String::from_utf16_lossy(&units);
    }
    if data[..data.len().min(8192)].contains(&0) {
        return String::new();
    }
    if let Ok(s) = std::str::from_utf8(data) {
        return s.to_string();
    }
    // not UTF-8: the system's code page, and 1251 too, so Russian files are found on a Western system
    let mut s = ansi(data, CP_ACP);
    if unsafe { GetACP() } != 1251 {
        s.push('\0');
        s += &ansi(data, 1251);
    }
    s
}

fn ansi(data: &[u8], page: u32) -> String {
    let mut wide = vec![0u16; data.len()]; // one unit per byte at most
    let n = unsafe { MultiByteToWideChar(page, 0, data.as_ptr(), data.len() as i32, wide.as_mut_ptr(), wide.len() as i32) };
    String::from_utf16_lossy(&wide[..n.max(0) as usize])
}

fn le(d: &[u8], at: usize, n: usize) -> Option<usize> {
    Some(d.get(at..at + n)?.iter().rev().fold(0, |v, &b| v << 8 | b as usize))
}

/// The parts of a document that hold its text, out of the zip's central directory.
fn ooxml(zip: &[u8]) -> Option<String> {
    let end = zip.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let (count, mut at) = (le(zip, end + 10, 2)?, le(zip, end + 16, 4)?);
    let mut out = String::new();
    for _ in 0..count {
        let (method, size, name_len) = (le(zip, at + 10, 2)?, le(zip, at + 20, 4)?, le(zip, at + 28, 2)?);
        let (skip, local) = (le(zip, at + 30, 2)? + le(zip, at + 32, 2)?, le(zip, at + 42, 4)?);
        let name = std::str::from_utf8(zip.get(at + 46..at + 46 + name_len)?).unwrap_or("");
        at += 46 + name_len + skip;
        let wanted = name == "word/document.xml" || name == "xl/sharedStrings.xml" || (name.starts_with("ppt/slides/slide") && name.ends_with(".xml"));
        if !wanted {
            continue;
        }
        let start = local + 30 + le(zip, local + 26, 2)? + le(zip, local + 28, 2)?;
        let raw = zip.get(start..start + size)?;
        let xml = if method == 8 { miniz_oxide::inflate::decompress_to_vec_with_limit(raw, MAX_TEXT).ok()? } else { raw.to_vec() };
        strip_tags(&String::from_utf8_lossy(&xml), &mut out);
    }
    Some(out)
}

/// Tags go (Word splits one word across several of them); the end of a paragraph or cell becomes a line break.
fn strip_tags(xml: &str, out: &mut String) {
    for (i, piece) in xml.split('<').enumerate() {
        let (tag, text) = if i == 0 { ("", piece) } else { piece.split_once('>').unwrap_or((piece, "")) };
        if matches!(tag, "/w:p" | "/a:p" | "/si" | "w:tab/" | "w:br/") {
            out.push('\n');
        }
        if text.contains('&') {
            out.push_str(&text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&"));
        } else {
            out.push_str(text);
        }
    }
}

#[link(name = "query")]
unsafe extern "system" {
    fn LoadIFilter(path: *const u16, outer: *mut c_void, filter: *mut *mut *const FilterVtbl) -> i32;
}

type This = *mut *const FilterVtbl;

/// Windows' own PDF filter (Windows.Data.Pdf.dll) takes a stream only, so LoadIFilter, which hands over a path, fails.
unsafe fn pdf_filter(path: &[u16]) -> Option<This> {
    const CLASS: GUID = GUID::from_u128(0x6c337b26_3e38_4f98_813b_fba18bab64f5);
    const UNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
    const WITH_STREAM: GUID = GUID::from_u128(0xb824b49d_22ac_4161_ac8a_9916e8fa3f7f);
    const FILTER: GUID = GUID::from_u128(0x89bcb740_6119_101a_bcb7_00dd010655af);
    #[repr(C)]
    struct Unknown {
        query_interface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32,
        add_ref: usize,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        initialize: unsafe extern "system" fn(*mut c_void, *mut c_void, u32) -> i32, // IInitializeWithStream only
    }
    unsafe {
        let vtbl = |p: *mut c_void| &**(p as *const *const Unknown);
        let (mut object, mut init, mut filter, mut stream) = (null_mut(), null_mut(), null_mut(), null_mut());
        if CoCreateInstance(&CLASS, null_mut(), CLSCTX_INPROC_SERVER, &UNKNOWN, &mut object) < 0 {
            return None;
        }
        if (vtbl(object).query_interface)(object, &WITH_STREAM, &mut init) >= 0 {
            if SHCreateStreamOnFileEx(path.as_ptr(), STGM_SHARE_DENY_NONE, 0, 0, null_mut(), &mut stream) >= 0 {
                if (vtbl(init).initialize)(init, stream, 0) >= 0 {
                    (vtbl(object).query_interface)(object, &FILTER, &mut filter);
                }
                (vtbl(stream).release)(stream);
            }
            (vtbl(init).release)(init);
        }
        (vtbl(object).release)(object);
        (!filter.is_null()).then_some(filter as This)
    }
}

#[repr(C)]
struct FilterVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(This) -> u32,
    init: unsafe extern "system" fn(This, u32, u32, *const c_void, *mut u32) -> i32,
    get_chunk: unsafe extern "system" fn(This, *mut u32) -> i32, // STAT_CHUNK: [1] break type, [2] flags
    get_text: unsafe extern "system" fn(This, *mut u32, *mut u16) -> i32,
}

fn filtered(path: &str) -> Option<String> {
    let wide: Vec<u16> = Path::new(path).as_os_str().encode_wide().chain([0]).collect();
    let mut f: This = null_mut();
    unsafe {
        CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED as u32); // once per thread; later calls change nothing
        if LoadIFilter(wide.as_ptr(), null_mut(), &mut f) < 0 || f.is_null() {
            f = pdf_filter(&wide)?;
        }
        let v = &**f;
        let (mut out, mut flags) = (Vec::<u16>::new(), 0u32);
        // canonical paragraphs, line breaks, hyphens and spaces; apply index attributes
        let ok = (v.init)(f, 1 | 2 | 4 | 8 | 16, 0, std::ptr::null(), &mut flags) >= 0;
        let mut chunk = [0u32; 32]; // larger than STAT_CHUNK
        let mut buf = [0u16; 4096];
        while ok && out.len() < MAX_TEXT / 2 {
            let hr = (v.get_chunk)(f, chunk.as_mut_ptr());
            // embedding / link unavailable: that chunk only
            if hr == 0x80041707u32 as i32 || hr == 0x80041708u32 as i32 {
                continue;
            }
            if hr < 0 {
                break;
            }
            if chunk[2] & 1 == 0 {
                continue; // not text
            }
            if chunk[1] != 0 {
                out.push(b'\n' as u16);
            }
            loop {
                let mut n = buf.len() as u32;
                if (v.get_text)(f, &mut n, buf.as_mut_ptr()) < 0 || n == 0 || out.len() >= MAX_TEXT / 2 {
                    break;
                }
                out.extend_from_slice(&buf[..(n as usize).min(buf.len())]);
            }
        }
        (v.release)(f);
        ok.then(|| String::from_utf16_lossy(&out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A zip with one deflated part, as Office writes it.
    fn zip(name: &str, body: &[u8]) -> Vec<u8> {
        let z = miniz_oxide::deflate::compress_to_vec(body, 6);
        let le2 = |v: usize| (v as u16).to_le_bytes();
        let le4 = |v: usize| (v as u32).to_le_bytes();
        let mut out = [&b"PK\x03\x04"[..], &[0; 22], &le2(name.len()), &le2(0), name.as_bytes(), &z].concat();
        let dir = out.len();
        out.extend([&b"PK\x01\x02"[..], &[0; 6], &le2(8), &[0; 8], &le4(z.len()), &le4(body.len()), &le2(name.len()), &[0; 12], &le4(0), name.as_bytes()].concat());
        out.extend([&b"PK\x05\x06"[..], &[0; 4], &le2(1), &le2(1), &le4(out.len() - dir), &le4(dir), &le2(0)].concat());
        out
    }

    #[test]
    fn a_filter_that_fails_or_hangs_is_cut_off() {
        let cmd = |line: &str| {
            let mut c = Command::new("cmd");
            c.args(["/c", line]);
            c
        };
        let long = Duration::from_secs(20);
        assert_eq!(run(cmd("echo hi"), long).unwrap().trim(), "hi");
        assert_eq!(run(cmd("exit 1"), long), None);
        assert_eq!(run(cmd("exit 9"), long), Some(String::new()), "a crash");
        let t = Instant::now();
        let mut ping = Command::new("ping"); // not through cmd: a grandchild would keep the pipe open
        ping.args(["-n", "30", "127.0.0.1"]);
        assert_eq!(run(ping, Duration::from_millis(200)), Some(String::new()));
        assert!(t.elapsed() < long);
    }

    #[test]
    fn office_documents_give_their_words() {
        let doc = zip("word/document.xml", "<w:p><w:r><w:t>Го</w:t></w:r><w:r><w:t>довой &amp; отчёт</w:t></w:r></w:p>".as_bytes());
        assert_eq!(ooxml(&doc).unwrap(), "Годовой & отчёт\n");
        assert_eq!(ooxml(b"not a zip"), None);
        assert_eq!(ooxml(&doc[..doc.len() - 30]), None);
    }

    #[test]
    fn plain_text_in_any_of_the_encodings() {
        assert_eq!(plain("Мир".as_bytes()), "Мир");
        assert_eq!(plain(b"\xff\xfeH\0i\0"), "Hi");
        assert_eq!(plain(b"MZ\0text"), "");
        assert!(plain(b"\xcf\xf0\xe8\xe2\xe5\xf2").contains("Привет"));
    }
}
