//! topbar: clock texts, their settings, and the Discord badge.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

thread_local! {
    pub(super) static DISCORD: RefCell<Vec<(HWND, u32)>> = const { RefCell::new(Vec::new()) }; // Discord windows with unread messages and how many
    pub(super) static CLOCK_CFG: Cell<(u64, (Option<i32>, Option<bool>))> = const { Cell::new((u64::MAX, (None, None))) };
}

pub(super) unsafe fn clock_texts() -> (String, String) {
    let (off, h24) = clock_prefs();
    let t = display_now();
    let (time, date) = clock_texts_for(&t, 0x0400, h24.unwrap_or(off.is_some()), mac() && i18n::style::glass_cfg().seconds);
    (time, date)
}

/// The time and the date as `locale` (an LCID) formats them: short time without seconds, short date.
#[cfg(test)]
pub(super) unsafe fn clock_texts_of(locale: u32) -> (String, String) {
    let mut t: SYSTEMTIME = zeroed();
    GetLocalTime(&mut t);
    clock_texts_for(&t, locale, false, false)
}

/// Time and date of a SYSTEMTIME; `h24` formats the time as HH:mm, whatever the locale's short time looks like.
/// `secs` adds the seconds (the macOS style's setting).
pub(super) unsafe fn clock_texts_for(t: &SYSTEMTIME, locale: u32, h24: bool, secs: bool) -> (String, String) {
    let time = if h24 {
        if secs { format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond) } else { format!("{:02}:{:02}", t.wHour, t.wMinute) }
    } else {
        let mut a = [0u16; 40];
        let n = GetTimeFormatW(locale, if secs { 0 } else { 2 }, t, null(), a.as_mut_ptr(), 40).max(1) as usize - 1; // TIME_NOSECONDS
        String::from_utf16_lossy(&a[..n])
    };
    let mut b = [0u16; 40];
    let m = GetDateFormatW(locale, 1, t, null(), b.as_mut_ptr(), 40).max(1) as usize - 1; // DATE_SHORTDATE
    (time, String::from_utf16_lossy(&b[..m]))
}

/// %ProgramData%\WinRust\clock-offset.txt: hours from UTC to show instead of the system time zone ("8" = Beijing
/// time); absent or not a whole number from -12 to 14 = the system's local time. clock-24h.txt: "1" = 24-hour HH:mm,
/// "0" = the locale's format; absent = 24-hour when a fixed offset is set, the locale's format otherwise.
pub(super) fn clock_cfg_file(name: &str) -> Option<PathBuf> {
    std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join("WinRust").join(name))
}

pub(super) fn clock_offset_of(s: &str) -> Option<i32> {
    let s = s.trim();
    let s = s.strip_prefix("UTC").or_else(|| s.strip_prefix("GMT")).unwrap_or(s).trim();
    let n: i32 = s.parse().ok()?;
    (-12..=14).contains(&n).then_some(n)
}

/// (fixed UTC offset in hours, forced 24-hour setting), re-read at most once a second so the files can be edited live.
pub(super) fn clock_prefs() -> (Option<i32>, Option<bool>) {
    let sec = unsafe { GetTickCount64() / 1000 };
    CLOCK_CFG.with(|c| {
        let (at, v) = c.get();
        if at == sec {
            return v;
        }
        let read = |name: &str| clock_cfg_file(name).and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        let off = clock_offset_of(&read("clock-offset.txt"));
        let h24 = match read("clock-24h.txt").trim().to_ascii_lowercase().as_str() {
            "" => None,
            "0" | "false" | "no" | "off" => Some(false),
            _ => Some(true),
        };
        let v = (off, h24);
        c.set((sec, v));
        v
    })
}

/// The time the bar shows: the system's local time, or UTC shifted by clock-offset.txt when that file sets one.
pub(crate) unsafe fn display_now() -> SYSTEMTIME {
    let (off, _) = clock_prefs();
    let Some(h) = off else {
        let mut t: SYSTEMTIME = zeroed();
        GetLocalTime(&mut t);
        return t;
    };
    let mut utc: SYSTEMTIME = zeroed();
    GetSystemTime(&mut utc);
    let (mut ft, mut shifted) = (zeroed::<FILETIME>(), zeroed::<SYSTEMTIME>());
    if SystemTimeToFileTime(&utc, &mut ft) == 0 {
        return utc;
    }
    let ticks = ((ft.dwHighDateTime as u64) << 32 | ft.dwLowDateTime as u64) as i64 + h as i64 * 3600 * 10_000_000;
    if ticks < 0 {
        return utc;
    }
    ft.dwLowDateTime = ticks as u32;
    ft.dwHighDateTime = (ticks >> 32) as u32;
    if FileTimeToSystemTime(&ft, &mut shifted) == 0 { utc } else { shifted }
}

pub(super) unsafe fn set_overlay(w: HWND, icon: HICON) {
    if IsWindow(w) == 0 { return; }
    let copy = if icon.is_null() { null_mut() } else { CopyIcon(icon) };
    if !icon.is_null() && copy.is_null() { return; }
    OVERLAYS.with_borrow_mut(|icons| {
        if let Some(i) = icons.iter().position(|&(h, _)| h == w) {
            DestroyIcon(icons.remove(i).1);
        }
        if !copy.is_null() {
            if icons.len() >= 512 { DestroyIcon(icons.remove(0).1); }
            icons.push((w, copy));
        }
    });
    let bar = BAR.load(Relaxed) as HWND;
    if !bar.is_null() { InvalidateRect(bar, null(), 0); }
    second::invalidate();
}

/// Discord's unread counts, from its windows' titles: the overlay badge it sets goes to Explorer's taskbar.
pub(super) unsafe fn refresh_discord() {
    let mut now = Vec::new();
    if opt(Opt::NoDiscordCount) == 0 {
        BTNS.with_borrow(|b| for &w in b.iter().flat_map(|b| &b.wins) {
            let title = win_title(w);
            if title.starts_with('(') && discord::is_discord(&exe_of(w)) {
                if let Some(n) = discord::title_count(&title).filter(|&n| n > 0) { now.push((w, n)); }
            }
        });
    }
    if DISCORD.with_borrow(|d| *d != now) {
        DISCORD.set(now);
        InvalidateRect(BAR.load(Relaxed) as HWND, null(), 0);
        second::invalidate();
    }
}

pub(super) fn discord_for(wins: &[HWND]) -> Option<u32> {
    DISCORD.with_borrow(|d| d.iter().filter(|(w, _)| wins.contains(w)).map(|&(_, n)| n).max())
}

pub(super) fn overlay_for(wins: &[HWND]) -> HICON {
    OVERLAYS.with_borrow(|icons| icons.iter().rev().find(|(w, _)| wins.contains(w)).map_or(null_mut(), |&(_, icon)| icon))
}
