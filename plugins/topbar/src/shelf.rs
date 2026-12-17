//! topbar: the dock's notch. A dock that got out of an app's way (it lies flat: see liquid::tilt) leaves a miniature of
//! itself on the bottom edge of the screen: a tab of the dock's own glass with the icons of the apps that run, a dot
//! under the one in front, the typing language, the battery and the time. Clicks go through it, and it is gone
//! while the dock stands or a fullscreen app runs. The pointer on it, or at the screen's bottom edge as without the
//! notch, stands the dock up again.
//!
//! The glass is the dock's (liquid::base, with the dock's tint, clarity and light or dark): a rounded shape whose
//! lower corners lie under the screen's edge, so the tab grows out of the edge. Two feet widen it where it meets the
//! edge. The picture is kept; fading and rising cost one call a frame. The glass looks behind itself again now and
//! then: the app under it scrolls and plays.
use super::*;
use std::hash::{Hash, Hasher};

const CLASS: &str = "topbar_shelf";
// logical px
const H: i32 = 26; // what shows of it
const ICON: i32 = 16;
const TOP: i32 = 5; // the icons' upper edge (the dot of the app in front has the room below)
const GAP: i32 = 9;
const PAD: i32 = 13;
const WORD_GAP: i32 = 9; // between the language, the battery and the time
const FOOT: i32 = 9; // how far a foot reaches out along the edge, and up
const MAX_APPS: usize = 12;
const RISE_MS: f32 = 150.0; // it comes out of the edge once the dock is down
/// The glass looks behind itself again this often, as the dock's does (the setting; 0: only with a new picture).
fn look_ms() -> u64 {
    i18n::style::glass_cfg().look as u64 * 1000
}

struct State {
    hwnd: HWND,
    dc: HDC,
    bmp: HBITMAP,
    bits: *mut u32, // the picture's pixels
    w: i32,
    h: i32,
    sig: u64,      // what the kept picture shows (0: none)
    v: f32,        // how far out it is, 0..1
    at: u64,       // when v was last moved
    look: u64,     // when the glass last looked behind itself
    drawn: (u8, i32), // the opacity and the place on screen now
    shown: bool,
    font: (HFONT, u32),
    /// The picture on its way to one with new glass: where from, where to, since when (see fade.rs).
    fade: Option<(Vec<u32>, Vec<u32>, u64)>,
}

thread_local! {
    static ST: RefCell<State> = const { RefCell::new(State {
        hwnd: null_mut(), dc: null_mut(), bmp: null_mut(), bits: null_mut(), w: 0, h: 0, sig: 0, v: 0.0, at: 0, look: 0, drawn: (0, 0), shown: false, font: (null_mut(), 0), fade: None,
    }) };
}

/// The dock leaves a notch when it gets out of the way (the setting, and only for a dock at the bottom).
pub(crate) fn on() -> bool {
    mac_dock() && i18n::style::glass_cfg().shelf && !vert() && !at_top()
}

/// How far out the notch is after `dt` ms more: it waits until the dock is all the way down (`p` 0), then comes out of
/// the edge; a dock that stands up again sends it back at once: the two are not seen through each other.
pub(crate) fn out(v: f32, p: f32, dt: f32, active: bool) -> f32 {
    if !active {
        0.0
    } else if p <= 0.0 {
        (v + dt / RISE_MS).min(1.0)
    } else {
        v.min(1.0 - smooth(0.0, 0.12, p))
    }
}

/// The typing language as the notch names it: two letters of the dock's label ("ENG" is "EN", "ARA" is "AR"); a label
/// in another script as it is; nothing while the language is not known.
pub(crate) fn short_lang(label: &str) -> String {
    if label.chars().count() >= 2 && label.chars().all(|c| c.is_ascii_alphabetic()) {
        label[..2].to_uppercase()
    } else if label == "—" {
        String::new()
    } else {
        label.to_string()
    }
}

/// Where the notch's top edge is, while it is on screen.
pub(crate) unsafe fn top() -> Option<i32> {
    ST.with_borrow(|s| s.shown.then(|| GetSystemMetrics(SM_CYSCREEN) - s.h))
}

/// The pointer is on the notch: pointing at it stands the dock up, like the screen's edge under it.
pub(crate) unsafe fn under(pt: POINT) -> bool {
    ST.with_borrow(|s| {
        if !s.shown || s.v < 1.0 {
            return false;
        }
        let left = (GetSystemMetrics(SM_CXSCREEN) - s.w) / 2;
        let sh = GetSystemMetrics(SM_CYSCREEN);
        pt.x >= left && pt.x < left + s.w && pt.y >= sh - s.h && pt.y < sh
    })
}

/// The apps that run, in the dock's order: their icon and whether the window in front is theirs.
unsafe fn running() -> Vec<(HICON, bool)> {
    let fg = GetForegroundWindow();
    BTNS.with_borrow(|b| {
        b.iter()
            .filter(|b| !b.wins.is_empty() && b.mon == 0)
            .take(MAX_APPS)
            .map(|b| {
                let ic = match b.pin {
                    Some(p) => PINS.with_borrow(|pins| pins.get(p).map_or(null_mut(), |p| p.icon)),
                    None => b.icon,
                };
                let ic = if ic.is_null() { b.wins.first().map_or(ic, |&w| icon_of(w)) } else { ic };
                (ic, b.wins.contains(&fg))
            })
            .collect()
    })
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_TIMER {
        if wp == 2 {
            fade_step(); // on its way to new glass
        } else {
            update(); // on its way out of the edge
        }
        return 0;
    }
    DefWindowProcW(h, msg, wp, lp)
}

/// Shows, moves or hides the notch for where the dock is now, and draws it again if the apps, the app in front or the
/// time changed. Called on every step of the dock's way down or up, once a second, when another app comes to front,
/// and by its own timer while it comes out.
pub(crate) unsafe fn update() {
    let (p, t) = (BAR_P.get(), now_ms());
    let active = on() && !FULLSCREEN.load(Relaxed);
    let (v, hwnd) = ST.with_borrow_mut(|s| {
        let dt = if s.v <= 0.0 { 15.0 } else { t.saturating_sub(s.at).min(50) as f32 };
        s.at = t;
        s.v = out(s.v, p, dt, active);
        (s.v, s.hwnd)
    });
    if v <= 0.0 {
        if !hwnd.is_null() {
            KillTimer(hwnd, 1);
            if ST.with_borrow_mut(|s| std::mem::replace(&mut s.shown, false)) {
                ShowWindow(hwnd, SW_HIDE);
                liquid::forget(hwnd); // its glass is made anew, for what is behind it then
                ST.with_borrow_mut(|s| (s.sig, s.drawn) = (0, (0, 0)));
            }
        }
        return;
    }
    let hwnd = if hwnd.is_null() {
        let hi = GetModuleHandleW(null());
        let class = wide(CLASS);
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, lpszClassName: class.as_ptr(), ..zeroed() });
        // never takes a click: what is under it stays the app's
        let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
        let h = CreateWindowExW(ex, class.as_ptr(), null(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), hi, null());
        if h.is_null() {
            return;
        }
        ST.with_borrow_mut(|s| s.hwnd = h);
        liquid::aside(h); // the dock's glass does not see it
        h
    } else {
        hwnd
    };
    let apps = running();
    let (time, _) = clock_texts();
    let p_ = pal();
    let g = i18n::style::glass_cfg();
    // after the apps: the typing language, the battery, the time (the first two a little dimmer: the time leads)
    let quiet = mix(p_.text, p_.dim, 0.45);
    let mut words: Vec<(String, u32)> = Vec::new();
    let lang = LANG_LABEL.with_borrow(|l| short_lang(l));
    if !lang.is_empty() {
        words.push((lang, quiet));
    }
    let (pct, ac) = BAT.get();
    if pct >= 0 {
        words.push((format!("{pct}%"), if pct <= 20 && !ac { rgb(255, 105, 97) } else { quiet }));
    }
    words.push((time, p_.text));
    let mut hs = std::collections::hash_map::DefaultHasher::new();
    (apps.iter().map(|(i, f)| (*i as isize, *f)).collect::<Vec<_>>(), &words, SCALE.get().to_bits(), p_.accent, p_.text).hash(&mut hs);
    (g.liquid, g.tint, g.clarity, g.round, winrust_common::style::mac_light()).hash(&mut hs);
    let sig = hs.finish() | 1;
    // the glass looks behind itself again when the picture is made anew, and now and then while it rests (not on its
    // way: the dock is still in the picture then)
    let (fresh, look) = ST.with_borrow(|s| (s.sig != sig, s.sig != 0 && v >= 1.0 && p <= 0.0 && look_ms() > 0 && t.saturating_sub(s.look) >= look_ms()));
    if fresh || look {
        if look || ST.with_borrow(|s| s.sig != 0) {
            liquid::refresh(hwnd);
        }
        // a look alone (the same icons and words over new glass): the picture on screen goes over to the new one
        let old = ST.with_borrow(|s| if look && !fresh && s.shown && !s.bits.is_null() { std::slice::from_raw_parts(s.bits, (s.w * s.h) as usize).to_vec() } else { Vec::new() });
        render(hwnd, &apps, &words, p_.accent, p_.text);
        ST.with_borrow_mut(|s| {
            (s.sig, s.look, s.fade) = (sig, t, None);
            if !old.is_empty() && old.len() == (s.w * s.h) as usize && !s.bits.is_null() {
                let px = std::slice::from_raw_parts_mut(s.bits, old.len());
                if px[..] != old[..] {
                    let to = px.to_vec();
                    px.copy_from_slice(&old);
                    s.fade = Some((old, to, t));
                    SetTimer(hwnd, 2, 30, None);
                }
            }
        });
    }
    ST.with_borrow_mut(|s| {
        if s.dc.is_null() {
            return;
        }
        let e = 1.0 - (1.0 - v) * (1.0 - v) * (1.0 - v);
        let y = GetSystemMetrics(SM_CYSCREEN) - s.h + ((1.0 - e) * s.h as f32 * 0.8) as i32;
        let a = (v * 255.0) as u8;
        if fresh || look || s.drawn != (a, y) || !s.shown {
            let dst = POINT { x: (GetSystemMetrics(SM_CXSCREEN) - s.w) / 2, y };
            let (size, src) = (SIZE { cx: s.w, cy: s.h }, POINT { x: 0, y: 0 });
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: a, AlphaFormat: AC_SRC_ALPHA as u8 };
            UpdateLayeredWindow(s.hwnd, null_mut(), &dst, &size, s.dc, &src, 0, &blend, ULW_ALPHA);
            if !s.shown {
                SetWindowPos(s.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
            (s.shown, s.drawn) = (true, (a, y));
        }
    });
    if v < 1.0 && p <= 0.0 {
        SetTimer(hwnd, 1, 15, None);
    } else {
        KillTimer(hwnd, 1);
    }
}

/// A step of the notch's way to its new glass: the two pictures mixed and shown where the notch is.
unsafe fn fade_step() {
    ST.with_borrow_mut(|s| {
        let n = (s.w * s.h) as usize;
        let k = match &s.fade {
            Some((from, to, t0)) if !s.bits.is_null() && from.len() == n => {
                let k = crate::fade::part(now_ms().saturating_sub(*t0) as u32, crate::fade::length_ms(i18n::style::glass_cfg().look));
                crate::fade::mix(from, to, std::slice::from_raw_parts_mut(s.bits, n), k);
                k
            }
            _ => 256,
        };
        if s.fade.is_some() && s.shown {
            let (size, src) = (SIZE { cx: s.w, cy: s.h }, POINT { x: 0, y: 0 });
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: s.drawn.0, AlphaFormat: AC_SRC_ALPHA as u8 };
            UpdateLayeredWindow(s.hwnd, null_mut(), null(), &size, s.dc, &src, 0, &blend, ULW_ALPHA);
        }
        if k >= 256 {
            s.fade = None;
            KillTimer(s.hwnd, 2);
        }
    });
}

/// Another app may have put itself over the notch: on top again (no move, no size, no activation).
pub(crate) unsafe fn retop() {
    ST.with_borrow(|s| {
        if s.shown {
            SetWindowPos(s.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        }
    });
}

/// How much of a foot's pixel is glass. The foot is a square of side `foot` beside the tab; its edge is a quarter
/// circle around the square's upper outer corner, so it runs from the tab's side down and out to the screen's edge.
/// `dx`, `dy`: the pixel's middle, from that corner.
pub(crate) fn foot_cover(dx: f32, dy: f32, foot: f32) -> f32 {
    ((dx * dx + dy * dy).sqrt() - foot + 0.5).clamp(0.0, 1.0)
}

/// Draws the notch into a bitmap of its own, kept in the state for update() to show.
unsafe fn render(hwnd: HWND, apps: &[(HICON, bool)], words: &[(String, u32)], accent: u32, ink: u32) {
    let key = SCALE.get().to_bits();
    let font = ST.with_borrow_mut(|s| {
        if s.font.0.is_null() || s.font.1 != key {
            if !s.font.0.is_null() {
                DeleteObject(s.font.0);
            }
            s.font = (CreateFontW(-sc(12), 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, wide(winrust_common::style::sans_face()).as_ptr()), key);
        }
        s.font.0
    });
    let screen = GetDC(null_mut());
    let dc = CreateCompatibleDC(screen);
    let widths: Vec<i32> = words.iter().map(|(w, _)| text_size(dc, font, w).0).collect();
    let tw = widths.iter().sum::<i32>() + (words.len() as i32 - 1).max(0) * sc(WORD_GAP);
    let n = apps.len() as i32;
    let icons = n * sc(ICON) + (n - 1).max(0) * sc(GAP);
    let rule = if n > 0 { sc(GAP) * 2 + sc(1).max(1) } else { 0 }; // a hairline between the apps and the time
    let (wi, vis) = (sc(PAD) * 2 + icons + rule + tw, sc(H));
    let rad = mac::radius(vis).clamp(sc(4), sc(11));
    let hi = vis + rad; // the lower corners lie under the screen's edge
    let (bmp, bits) = mac::dib(screen, wi, hi);
    if bmp.is_null() || bits.is_null() {
        ReleaseDC(null_mut(), screen);
        DeleteDC(dc);
        return;
    }
    let old = SelectObject(dc, bmp);

    // 1. the dock's glass, made for where the notch rests
    liquid::home(Some(((GetSystemMetrics(SM_CXSCREEN) - wi) / 2, GetSystemMetrics(SM_CYSCREEN) - vis)));
    liquid::base(hwnd, bits, wi, hi, rad, liquid::Mat::Bar, true);
    liquid::home(None);

    // 2. what stands on it
    {
        let _frame = liquid::frame(dc, bits, wi, hi);
        SetBkMode(dc, TRANSPARENT as i32);
        let mut x = sc(PAD);
        for (ic, front) in apps {
            if !ic.is_null() {
                mac::draw_icon(dc, *ic, x as f32, sc(TOP) as f32, sc(ICON) as f32, 0.0);
            }
            if *front {
                let d = sc(5) as f32 / 2.0;
                liquid::fill(dc, x as f32 + (sc(ICON) as f32 - d) / 2.0, (sc(TOP) + sc(ICON)) as f32 + sc(1) as f32, d, d, d, accent, 1.0);
            }
            x += sc(ICON) + sc(GAP);
        }
        if n > 0 {
            liquid::fill(dc, x as f32, (sc(TOP) + sc(1)) as f32, sc(1).max(1) as f32, (sc(ICON) - sc(2)) as f32, 0.0, ink, 0.28);
            x += sc(1).max(1) + sc(GAP);
        }
        SelectObject(dc, font);
        for ((word, colour), wd) in words.iter().zip(&widths) {
            text(dc, word, RECT { left: x, top: sc(TOP), right: wi, bottom: sc(TOP) + sc(ICON) }, *colour, DT_LEFT);
            x += wd + sc(WORD_GAP);
        }
    }
    liquid::finish(hwnd, bits, wi, hi);
    let inner = std::slice::from_raw_parts(bits, (wi * hi) as usize);

    // 3. the part over the screen's edge, and a foot on each side: the glass's own colour beside it, row by row
    let foot = sc(FOOT);
    let w = wi + 2 * foot;
    let (obmp, obits) = mac::dib(screen, w, vis);
    ReleaseDC(null_mut(), screen);
    if obmp.is_null() || obits.is_null() {
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        return;
    }
    let px = std::slice::from_raw_parts_mut(obits, (w * vis) as usize);
    px.fill(0);
    for y in 0..vis {
        let row = &inner[(y * wi) as usize..((y + 1) * wi) as usize];
        px[(y * w + foot) as usize..(y * w + foot + wi) as usize].copy_from_slice(row);
        let fy = y - (vis - foot);
        if fy < 0 {
            continue;
        }
        for fx in 0..foot {
            let a = (foot_cover(fx as f32 + 0.5, fy as f32 + 0.5, foot as f32) * 255.0) as u32;
            let tone = |c: u32| a << 24 | ((c >> 16 & 255) * a / 255) << 16 | ((c >> 8 & 255) * a / 255) << 8 | ((c & 255) * a / 255);
            px[(y * w + fx) as usize] = tone(row[1]);
            px[(y * w + w - 1 - fx) as usize] = tone(row[(wi - 2) as usize]);
        }
    }
    SelectObject(dc, old);
    DeleteObject(bmp);
    SelectObject(dc, obmp);
    ST.with_borrow_mut(|s| {
        if !s.dc.is_null() {
            DeleteDC(s.dc);
            DeleteObject(s.bmp);
        }
        (s.dc, s.bmp, s.bits, s.w, s.h) = (dc, obmp, obits, w, vis);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notch_waits_for_the_dock_to_be_down_and_leaves_as_it_stands_up() {
        assert_eq!(out(0.0, 0.5, 15.0, true), 0.0); // the dock is on its way down: not yet
        let mut v = 0.0;
        for _ in 0..12 {
            v = out(v, 0.0, 15.0, true); // down: it comes out
        }
        assert_eq!(v, 1.0);
        assert!(out(1.0, 0.05, 15.0, true) < 1.0); // the dock stands up: back in
        assert_eq!(out(1.0, 0.12, 15.0, true), 0.0); // and gone before the dock is seen
        assert_eq!(out(1.0, 0.0, 15.0, false), 0.0); // a fullscreen app, or the setting off
    }

    #[test]
    fn the_typing_language_in_two_letters() {
        assert_eq!((short_lang("ENG"), short_lang("ARA"), short_lang("en")), ("EN".into(), "AR".into(), "EN".into()));
        assert_eq!((short_lang("中"), short_lang("—"), short_lang("")), ("中".into(), String::new(), String::new()));
    }

    #[test]
    fn the_docks_icon_and_height_are_set_apart() {
        use winrust_common::style::{dock_sizes, nearest_size, DOCK_HEIGHTS, DOCK_ICONS};
        assert_eq!(dock_sizes(0, 0, 33.2), (33.2, 42.2)); // neither set: as before
        assert_eq!(dock_sizes(24, 47, 33.2), (24.0, 47.0)); // a small icon in a tall dock
        assert_eq!(dock_sizes(38, 34, 33.2), (27.0, 34.0)); // a big icon in a small dock: what fits
        assert_eq!(dock_sizes(0, 34, 30.0), (27.0, 34.0));
        assert_eq!((nearest_size(&DOCK_ICONS, 33.2), nearest_size(&DOCK_HEIGHTS, 42.2)), (2, 2)); // M and M
        // the side text and symbols grow with the dock, whatever the icon: 11 to 16 px of text, 13 to 17 px symbols
        let px: Vec<(i32, i32)> = DOCK_HEIGHTS.iter().map(|&d| winrust_common::style::dock_side(d as f32)).map(|(t, g)| ((13.0 * t).round() as i32, (16.0 * g).round() as i32)).collect();
        assert_eq!(px, [(11, 13), (13, 14), (14, 16), (15, 16), (16, 17)]);
    }

    #[test]
    fn the_status_symbols_stand_evenly() {
        // 3 px a unit; the volume's ink 45 px, "77%" 66 px
        let s = crate::mac::status_layout(3.0, 45, Some(66));
        let wifi = (s.wifi.0 - 25, s.wifi.0 - 25 + 51); // a 41 px symbol is 51 px wide
        let pad = wifi.0 - s.pill;
        assert_eq!(pad, 27);
        assert_eq!((s.vol - wifi.1, s.bat.0 - (s.vol + 45)), (pad, pad)); // the same air between the three
        assert_eq!(s.w - (s.pct + 66), pad); // and after the percentage
        assert_eq!((s.wifi.1, s.bat.2), (41, 33)); // one height: the symbol is as tall as its size, the battery a little less
        assert!(s.cuts.0 > wifi.1 && s.cuts.0 < s.vol && s.cuts.1 > s.vol + 45 && s.cuts.1 < s.bat.0);
        let none = crate::mac::status_layout(3.0, 45, None);
        assert_eq!((none.bat.0, none.w), (-1, none.vol + 45 + pad)); // no battery: the pill ends after the volume
    }

    #[test]
    fn a_maximized_window_without_any_frame_is_in_full_screen() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{WS_CAPTION, WS_MAXIMIZE, WS_POPUP, WS_THICKFRAME, WS_VISIBLE};
        assert!(crate::bare(WS_VISIBLE | WS_MAXIMIZE)); // a browser's video: maximized, title and border gone
        assert!(crate::bare(WS_VISIBLE | WS_POPUP));
        assert!(!crate::bare(WS_VISIBLE | WS_MAXIMIZE | WS_THICKFRAME)); // frameless by design, maximized: an app
        assert!(!crate::bare(WS_VISIBLE | WS_MAXIMIZE | WS_CAPTION | WS_THICKFRAME)); // an ordinary maximized window
    }

    #[test]
    fn a_screenshot_opens_in_snipping_tool_then_paint() {
        let app = |class: &str, id: &str| (class.to_string(), id.to_string());
        let all = [app("AppXphotos", "Microsoft.Windows.Photos_8wekyb3d8bbwe!App"), app("AppXpaint", "Microsoft.Paint_8wekyb3d8bbwe!App"), app("AppXsnip", "Microsoft.ScreenSketch_8wekyb3d8bbwe!App")];
        assert_eq!(crate::shot::editor_class(&all).as_deref(), Some("AppXsnip"));
        assert_eq!(crate::shot::editor_class(&all[..2]).as_deref(), Some("AppXpaint"));
        assert_eq!(crate::shot::editor_class(&all[..1]), None); // a viewer is no editor: the file's own "edit" then
    }

    #[test]
    fn the_desktop_corner_is_there_with_the_dock_but_not_in_full_screen() {
        let wanted = crate::mac::corner_wanted;
        assert!(wanted(false, true, true, false)); // the dock is up, over the desktop or over a maximized app
        assert!(!wanted(true, true, true, false)); // a film has the screen: that corner is its "leave full screen"
        assert!(!wanted(false, false, true, false)); // the dock is down
        assert!(!wanted(false, true, true, true)); // an area of the screen is being picked
        assert!(!wanted(false, true, false, false)); // WinRust's own bar has no such corner
    }

    #[test]
    fn a_readout_keeps_to_what_is_on_screen() {
        let y = crate::tip_resting_y;
        assert_eq!(y(true, Some(2322), 2400, 74, 18), None); // the dock is up: over its own symbol, as ever
        assert_eq!(y(false, Some(2322), 2400, 74, 18), Some(2230)); // the dock is down: right above the notch
        assert_eq!(y(false, None, 2400, 74, 18), Some(2308)); // a film has the screen: at its bottom edge
    }

    #[test]
    fn a_foot_runs_from_the_tabs_side_to_the_edge() {
        let f = 27.0;
        assert_eq!(foot_cover(0.5, 0.5, f), 0.0); // the upper outer corner: open
        assert_eq!(foot_cover(f - 0.5, f - 0.5, f), 1.0); // the corner between tab and edge: glass
        assert!(foot_cover(f - 0.5, 0.5, f) > 0.0 && foot_cover(f - 0.5, 0.5, f) < 1.0); // it meets the tab's side
        assert!(foot_cover(0.5, f - 0.5, f) > 0.0 && foot_cover(0.5, f - 0.5, f) < 1.0); // and thins out along the edge
    }
}
