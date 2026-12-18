//! Optional DWM materials behind the ordinary bar. Off keeps the existing layered-window painter byte for byte;
//! Blur and Acrylic use a normal (non-layered) window whose alpha channel DWM composites over the desktop.
//! Acrylic uses user32's SetWindowCompositionAttribute, which is undocumented; failure falls back to plain painting.
use super::*;
use windows_sys::Win32::Graphics::Dwm::{DWM_BB_ENABLE, DWM_BLURBEHIND, DwmEnableBlurBehindWindow};

#[repr(C)]
struct Accent {
    state: u32,
    flags: u32,
    color: u32,
    anim: u32,
}
#[repr(C)]
struct Composition {
    attr: u32,
    data: *mut Accent,
    size: usize,
}

thread_local! {
    // One slot per window: the primary and secondary bars paint on the same thread.
    static APPLIED: RefCell<std::collections::HashMap<isize, (u8, u32, u8)>> = RefCell::new(std::collections::HashMap::new());
}

pub(crate) fn mode() -> u8 {
    if style().glass() { 0 } else { i18n::style::bar_blur() }
}

pub(crate) fn enabled() -> bool {
    mode() != 0
}

/// The opacity of the theme tint over the material. At 100% the background is solid and the blur is hidden,
/// exactly as it is with the ordinary painter; lower values reveal progressively more of the desktop.
pub(crate) fn tint_alpha() -> u8 {
    bar_alpha()
}

unsafe fn accent(hwnd: HWND, acrylic: bool) -> bool {
    #[allow(non_snake_case)]
    type SetWindowCompositionAttribute = unsafe extern "system" fn(HWND, *mut Composition) -> i32;
    let user = wide("user32.dll");
    let Some(f) = GetProcAddress(GetModuleHandleW(user.as_ptr()), c"SetWindowCompositionAttribute".as_ptr() as *const u8) else {
        return false;
    };
    let f: SetWindowCompositionAttribute = std::mem::transmute(f);
    // ACCENT_ENABLE_ACRYLICBLURBEHIND = 4. Zero tint lets our DIB provide the theme colour and opacity;
    // a nonzero acrylic tint would be composited over it and hide that alpha on current Windows.
    let mut a = if acrylic {
        Accent { state: 4, flags: 2, color: 0, anim: 0 }
    } else {
        Accent { state: 0, flags: 0, color: 0, anim: 0 } // ACCENT_DISABLED
    };
    let mut d = Composition { attr: 19 /* WCA_ACCENT_POLICY */, data: &mut a, size: size_of::<Accent>() };
    f(hwnd, &mut d) != 0
}

/// Applies the current material after a mode/theme/opacity change and before each paint. DWM documents that
/// DwmEnableBlurBehindWindow should be called immediately before BeginPaint for prompt application.
/// Returns false if the requested material could not be enabled, so the caller can use the ordinary painter.
pub(crate) unsafe fn apply(hwnd: HWND) -> bool {
    let m = mode();
    let (tint, alpha) = (pal().bg, tint_alpha());
    let old = APPLIED.with_borrow(|a| a.get(&(hwnd as isize)).copied());
    if old.is_some_and(|(old_mode, _, _)| old_mode == m) {
        if m != 0 {
            // Refresh DWM's blur immediately before BeginPaint, as its documentation recommends.
            if m == 1 {
                let bb = DWM_BLURBEHIND { dwFlags: DWM_BB_ENABLE, fEnable: 1, hRgnBlur: null_mut(), fTransitionOnMaximized: 0 };
                DwmEnableBlurBehindWindow(hwnd, &bb);
            }
            APPLIED.with_borrow_mut(|a| { a.insert(hwnd as isize, (m, tint, alpha)); });
            return true;
        }
        APPLIED.with_borrow_mut(|a| { a.insert(hwnd as isize, (m, tint, alpha)); });
        return false;
    }
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    if m == 0 {
        let bb = DWM_BLURBEHIND { dwFlags: DWM_BB_ENABLE, fEnable: 0, hRgnBlur: null_mut(), fTransitionOnMaximized: 0 };
        DwmEnableBlurBehindWindow(hwnd, &bb);
        accent(hwnd, false);
        if ex & WS_EX_LAYERED as isize == 0 {
            // Reset the layered style as paint::layer does when changing presentation modes.
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED as isize));
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED as isize);
        }
        APPLIED.with_borrow_mut(|a| { a.insert(hwnd as isize, (m, tint, alpha)); });
        return false;
    }
    // UpdateLayeredWindow and SetLayeredWindowAttributes redirect painting away from the window DC. DWM's
    // per-pixel backdrop needs an ordinary window DC, so remove WS_EX_LAYERED for the material modes.
    if ex & WS_EX_LAYERED as isize != 0 {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED as isize));
    }
    let ok = if m == 2 {
        // Let our DIB supply the theme tint and opacity. A nonzero acrylic tint is composited by user32
        // over the window and hides the DIB's background alpha (verified on Windows 11); zero tint keeps
        // the acrylic blur/noise while our straight-alpha background remains visible.
        accent(hwnd, true)
    } else {
        let bb = DWM_BLURBEHIND { dwFlags: DWM_BB_ENABLE, fEnable: 1, hRgnBlur: null_mut(), fTransitionOnMaximized: 0 };
        DwmEnableBlurBehindWindow(hwnd, &bb) >= 0
    };
    // If acrylic is unavailable, Blur still gives a useful, supported fallback rather than a black bar.
    let actual = if ok { m } else if m == 2 {
        let bb = DWM_BLURBEHIND { dwFlags: DWM_BB_ENABLE, fEnable: 1, hRgnBlur: null_mut(), fTransitionOnMaximized: 0 };
        if DwmEnableBlurBehindWindow(hwnd, &bb) >= 0 { 1 } else { 0 }
    } else { 0 };
    if actual == 0 {
        if GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_LAYERED as isize == 0 {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, GetWindowLongPtrW(hwnd, GWL_EXSTYLE) | WS_EX_LAYERED as isize);
        }
        APPLIED.with_borrow_mut(|a| { a.insert(hwnd as isize, (0, tint, alpha)); });
        return false;
    }
    APPLIED.with_borrow_mut(|a| { a.insert(hwnd as isize, (actual, tint, alpha)); });
    true
}

pub(crate) unsafe fn forget(hwnd: HWND) {
    APPLIED.with_borrow_mut(|a| { a.remove(&(hwnd as isize)); });
}

/// DWM honours the alpha in the window's pixels. GDI drawing leaves alpha zero, so restore it from the
/// background captured before the icons/text were drawn. Unlike UpdateLayeredWindow this buffer is not
/// premultiplied: DWM expects straight alpha for a normal window.
pub(crate) unsafe fn composite(bits: *mut u32, bg: &[u32], alpha: u8) {
    if bits.is_null() || bg.is_empty() {
        return;
    }
    GdiFlush();
    let px = std::slice::from_raw_parts_mut(bits, bg.len());
    for (p, &b) in px.iter_mut().zip(bg) {
        // Untouched background: theme colour at the chosen opacity over DWM's backdrop.
        // Text, icons and hover pills stay solid; antialiased edge pixels keep their colour.
        *p = material_pixel(b, *p, alpha);
    }
}

/// Pure pixel rule, separated from the window DC so it can be tested on any host.
pub(crate) fn material_pixel(bg: u32, fg: u32, alpha: u8) -> u32 {
    let (fa, a) = (fg >> 24, alpha as u32);
    let rgb = fg & 0x00FF_FFFF;
    if fa == 0 {
        if rgb == (bg & 0x00FF_FFFF) {
            // Untouched background: straight (not premultiplied) theme colour at the chosen opacity.
            return a << 24 | rgb;
        }
        // GDI text and shapes: solid foreground. This is the same rule the layered painter uses.
        return 0xFF00_0000 | rgb;
    }
    // Icons and GDI+ antialiasing already carry premultiplied alpha. Composite that foreground over the
    // translucent background, then un-premultiply for DWM. Simply forcing alpha to 255 would give every
    // antialiased edge a dark/coloured fringe, and copying premultiplied RGB would double-darken it.
    if a == 255 {
        // Nothing behind the foreground shows through: retain its alpha, but turn premultiplied RGB
        // into the straight alpha DWM expects for a normal window.
        let ch = |s: u32| ((((rgb >> s) & 255) * 255 / fa).min(255)) << s;
        return fa << 24 | ch(16) | ch(8) | ch(0);
    }
    let out = fa + a * (255 - fa) / 255;
    if out == 0 {
        return 0;
    }
    let bg_rgb = bg & 0x00FF_FFFF;
    let ch = |s: u32| {
        // Foreground RGB is premultiplied by fa. The uncovered part shows the background at alpha a;
        // divide that background contribution by 255 before adding it to the premultiplied foreground.
        let back = ((bg_rgb >> s) & 255) * a * (255 - fa) / (255 * 255);
        let front = ((rgb >> s) & 255) + back;
        (front.min(out) * 255 / out) << s
    };
    out << 24 | ch(16) | ch(8) | ch(0)
}

#[cfg(test)]
mod tests {
    use super::{super::composite_pixel, material_pixel};

    #[test]
    fn ordinary_opacity_is_unchanged() {
        let bg = 0x0064_3210;
        assert_eq!(composite_pixel(bg, bg, 128), 0x8032_1908);
        assert_eq!(composite_pixel(bg, 0x00FF_FFFF, 128), 0xFFFF_FFFF);
    }

    #[test]
    fn material_keeps_foreground_solid_and_background_translucent() {
        let bg = 0x0064_3210;
        assert_eq!(material_pixel(bg, bg, 128), 0x8064_3210);
        assert_eq!(material_pixel(bg, 0x00FF_FFFF, 128), 0xFFFF_FFFF);
        // Half-alpha white over a half-alpha black background is 75% opaque straight white (integer
        // compositing rounds the alpha to 191 and the colour to 170), never premultiplied dark grey.
        assert_eq!(material_pixel(0, 0x8080_8080, 128), 0xBFAA_AAAA);
        // At full background opacity the foreground keeps its own alpha and straight colour.
        assert_eq!(material_pixel(0, 0x4010_2030, 255), 0x403F_7FBF);
        assert_eq!(material_pixel(0x0064_3210, 0x8080_8080, 255), 0x80FF_FFFF);
        assert_eq!(material_pixel(bg, bg, 255), 0xFF64_3210);
    }
}
