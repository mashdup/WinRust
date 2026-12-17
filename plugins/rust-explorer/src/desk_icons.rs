//! High-DPI desktop shell icon extraction (SHIL_LARGE / EXTRALARGE / JUMBO with GDI+ bicubic scaling)
//! and translucent 32-bit drag preview bitmaps for IDragSourceHelper.
#![allow(unsafe_op_in_unsafe_fn)]
use std::{cell::{Cell, RefCell}, collections::HashMap, mem::size_of, ptr, result::Result::Ok};
use windows::Win32::UI::{Controls::IImageList, Shell::{SHGetImageList, SHIL_EXTRALARGE, SHIL_JUMBO, SHIL_LARGE}};
use windows_sys::Win32::{Foundation::*, Graphics::{Gdi::*, GdiPlus::*}, UI::{Controls::*, Shell::*, WindowsAndMessaging::*}};
use crate::{ui, w};

pub(crate) const PX_ARGB: i32 = 0x0026_200A;
pub(crate) const PX_PARGB: i32 = 0x000E_200B;

struct CachedIcon { px: i32, gp: *mut GpBitmap, _buf: Box<[u32]> }
impl Drop for CachedIcon {
    fn drop(&mut self) { if !self.gp.is_null() { unsafe { GdipDisposeImage(self.gp as *mut GpImage); } } }
}

thread_local! {
    static CACHE: RefCell<HashMap<i32, CachedIcon>> = RefCell::new(HashMap::new());
    static PX: Cell<i32> = const { Cell::new(32) };
}

/// Smallest shell image list whose native size is >= `px`.
pub fn choose_shil(px: i32) -> i32 {
    if px <= 32 { SHIL_LARGE as i32 } else if px <= 48 { SHIL_EXTRALARGE as i32 } else { SHIL_JUMBO as i32 }
}

/// True when a 256x256 SHIL_JUMBO slot only holds a small legacy icon tucked into its top-left corner: all of it fits in
/// the `xl` square, the SHIL_EXTRALARGE size (48 px at 100 %, 72 at 150 %: a fixed 64 missed it there and drew it tiny).
pub fn is_jumbo_corner_icon(w: i32, h: i32, argb: &[u32], xl: i32) -> bool {
    if w < 128 || h < 128 || xl >= w.min(h) || argb.len() < (w * h) as usize { return false; }
    let mut corner = false;
    for y in 0..h {
        let row = (y * w) as usize;
        for x in 0..w {
            if (argb[row + x as usize] >> 24) > 8 {
                if x >= xl || y >= xl { return false; }
                corner = true;
            }
        }
    }
    corner
}

/// Converts a 0x00BBGGRR COLORREF to 0xAARRGGBB GDI+ ARGB.
#[inline]
pub fn argb(a: u8, colorref: u32) -> u32 {
    ((a as u32) << 24) | ((colorref & 0xFF) << 16) | (colorref & 0xFF00) | ((colorref >> 16) & 0xFF)
}

unsafe fn extract_hicon(hicon: HICON) -> Option<(i32, i32, Vec<u32>)> {
    let mut ii: ICONINFO = std::mem::zeroed();
    if GetIconInfo(hicon, &mut ii) == 0 { return None; }
    let res = (|| {
        if ii.hbmColor.is_null() { return None; }
        let mut bm: BITMAP = std::mem::zeroed();
        if GetObjectW(ii.hbmColor as HGDIOBJ, size_of::<BITMAP>() as i32, &mut bm as *mut _ as _) == 0 { return None; }
        let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
        if w <= 0 || h <= 0 || w > 512 || h > 512 { return None; }
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed() };
        let mut px = vec![0u32; (w * h) as usize];
        let scr = GetDC(ptr::null_mut());
        let ok = GetDIBits(scr, ii.hbmColor, 0, h as u32, px.as_mut_ptr() as _, &mut bi, DIB_RGB_COLORS);
        if ok == 0 { ReleaseDC(ptr::null_mut(), scr); return None; }
        if !px.iter().any(|&p| (p >> 24) != 0) && !ii.hbmMask.is_null() {
            let mut mask = vec![0u32; (w * h) as usize];
            if GetDIBits(scr, ii.hbmMask, 0, h as u32, mask.as_mut_ptr() as _, &mut bi, DIB_RGB_COLORS) != 0 {
                for (p, m) in px.iter_mut().zip(mask.iter()) { *p = if (*m & 0x00FF_FFFF) == 0 { *p | 0xFF00_0000 } else { 0 }; }
            }
        }
        ReleaseDC(ptr::null_mut(), scr);
        Some((w, h, px))
    })();
    if !ii.hbmColor.is_null() { DeleteObject(ii.hbmColor as HGDIOBJ); }
    if !ii.hbmMask.is_null() { DeleteObject(ii.hbmMask as HGDIOBJ); }
    res
}

unsafe fn shil_icon(shil: i32, idx: i32) -> HICON {
    let Ok(il) = SHGetImageList::<IImageList>(shil) else { return ptr::null_mut() };
    il.GetIcon(idx, ILD_TRANSPARENT).map_or(ptr::null_mut(), |h| h.0 as HICON)
}

/// The native icon size of a shell image list (it follows the system DPI).
unsafe fn shil_px(shil: i32) -> i32 {
    let (mut cx, mut cy) = (0, 0);
    SHGetImageList::<IImageList>(shil).and_then(|il| il.GetIconSize(&mut cx, &mut cy)).map_or(48, |_| cx)
}

unsafe fn build_scaled(idx: i32, px: i32) -> Option<(Box<[u32]>, *mut GpBitmap)> {
    let px = px.max(1);
    let want = choose_shil(px);
    let mut hi = shil_icon(want, idx);
    if hi.is_null() {
        let mut fi: SHFILEINFOW = std::mem::zeroed();
        let src = SHGetFileInfoW(w("C:\\").as_ptr(), 0, &mut fi, size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX | SHGFI_LARGEICON);
        hi = ImageList_GetIcon(src as _, idx, ILD_NORMAL);
    }
    if hi.is_null() { return None; }
    let mut ext = extract_hicon(hi);
    DestroyIcon(hi);
    if want == SHIL_JUMBO as i32 && ext.as_ref().is_some_and(|(w, h, a)| is_jumbo_corner_icon(*w, *h, a, shil_px(SHIL_EXTRALARGE as i32))) {
        let fb = shil_icon(SHIL_EXTRALARGE as i32, idx);
        if !fb.is_null() { if let Some(e2) = extract_hicon(fb) { ext = Some(e2); } DestroyIcon(fb); }
    }
    let (sw, sh, mut src_px) = ext?;
    let (mut src, mut dst) = (ptr::null_mut(), ptr::null_mut());
    if GdipCreateBitmapFromScan0(sw, sh, sw * 4, PX_ARGB, src_px.as_mut_ptr() as *mut u8, &mut src) != 0 || src.is_null() { return None; }
    let mut out = vec![0u32; (px * px) as usize].into_boxed_slice();
    if GdipCreateBitmapFromScan0(px, px, px * 4, PX_PARGB, out.as_mut_ptr() as *mut u8, &mut dst) != 0 || dst.is_null() {
        GdipDisposeImage(src as *mut GpImage);
        return None;
    }
    let mut g: *mut GpGraphics = ptr::null_mut();
    if GdipGetImageGraphicsContext(dst as *mut GpImage, &mut g) == 0 && !g.is_null() {
        GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);
        GdipSetSmoothingMode(g, SmoothingModeHighQuality);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHighQuality);
        GdipDrawImageRectI(g, src as *mut GpImage, 0, 0, px, px);
        GdipDeleteGraphics(g);
    }
    GdipDisposeImage(src as *mut GpImage);
    Some((out, dst))
}

pub unsafe fn clear_cache(new_px: i32) {
    PX.set(new_px.max(1));
    CACHE.with_borrow_mut(|m| m.clear());
}

/// Cache-only icon lookup (never invokes Shell COM); callers holding a `RefCell` across paint call `ensure_cached` first (#722).
pub(crate) fn get_cached(idx: i32, px: i32) -> *mut GpBitmap {
    if idx < 0 { return ptr::null_mut(); }
    CACHE.with_borrow(|m| m.get(&idx).filter(|c| c.px == px).map_or(ptr::null_mut(), |c| c.gp))
}

pub(crate) unsafe fn ensure_cached(idx: i32, px: i32) -> *mut GpBitmap {
    let hit = get_cached(idx, px);
    if !hit.is_null() || idx < 0 { return hit; }
    let Some((_buf, gp)) = build_scaled(idx, px) else { return ptr::null_mut() };
    CACHE.with_borrow_mut(|m| { m.insert(idx, CachedIcon { px, gp, _buf }); });
    gp
}

/// Returns a crisp `px x px` HICON from the high-DPI shell image list (null if GDI+ is inactive).
pub unsafe fn build_hd_hicon(idx: i32, px: i32) -> HICON {
    if PX.get() != px { clear_cache(px); }
    let gp = ensure_cached(idx, px);
    if gp.is_null() { return ptr::null_mut(); }
    let mut hi: HICON = ptr::null_mut();
    if GdipCreateHICONFromBitmap(gp, &mut hi) == 0 { hi } else { ptr::null_mut() }
}

pub(crate) unsafe fn draw_rounded_rect(g: *mut GpGraphics, r: RECT, radius: f32, fill: u32, border: Option<(u32, f32)>) {
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    if w <= 0.0 || h <= 0.0 { return; }
    let rad = if winrust_common::style::style().square() { 0.0 } else { radius.min(w * 0.5).min(h * 0.5) };
    let mut path: *mut GpPath = ptr::null_mut();
    GdipCreatePath(FillModeAlternate, &mut path);
    if path.is_null() { return; }
    let (x, y) = (r.left as f32, r.top as f32);
    if rad > 0.5 {
        let d = rad * 2.0;
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
    } else {
        GdipAddPathRectangle(path, x, y, w, h);
    }
    if (fill >> 24) > 0 {
        let mut br: *mut GpSolidFill = ptr::null_mut();
        if GdipCreateSolidFill(fill, &mut br) == 0 && !br.is_null() { GdipFillPath(g, br as *mut GpBrush, path); GdipDeleteBrush(br as *mut GpBrush); }
    }
    if let Some((bc, bw)) = border.filter(|(bc, _)| (*bc >> 24) > 0) {
        let mut pen: *mut GpPen = ptr::null_mut();
        if GdipCreatePen1(bc, bw, UnitPixel, &mut pen) == 0 && !pen.is_null() { GdipDrawPath(g, pen, path); GdipDeletePen(pen); }
    }
    GdipDeletePath(path);
}

/// Builds a 32-bit premultiplied HBITMAP (owned by caller / IDragSourceHelper) for Explorer-style drag ghosts.
pub unsafe fn make_drag_hbitmap(idx: i32, px: i32, count: usize) -> (HBITMAP, i32, i32) {
    let (bw, bh) = ((px + ui::sc(28)).max(px), (px + ui::sc(28)).max(px));
    let scr = GetDC(ptr::null_mut());
    let dc = CreateCompatibleDC(scr);
    ReleaseDC(ptr::null_mut(), scr);
    if dc.is_null() { return (ptr::null_mut(), 0, 0); }
    let mut bi: BITMAPINFO = std::mem::zeroed();
    bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: bw, biHeight: -bh, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed() };
    let mut bits: *mut std::ffi::c_void = ptr::null_mut();
    let hbmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
    DeleteDC(dc);
    if hbmp.is_null() || bits.is_null() { return (ptr::null_mut(), 0, 0); }
    std::slice::from_raw_parts_mut(bits as *mut u32, (bw * bh) as usize).fill(0);
    let mut gpbmp: *mut GpBitmap = ptr::null_mut();
    if GdipCreateBitmapFromScan0(bw, bh, bw * 4, PX_PARGB, bits as *mut u8, &mut gpbmp) == 0 && !gpbmp.is_null() {
        let mut g: *mut GpGraphics = ptr::null_mut();
        if GdipGetImageGraphicsContext(gpbmp as *mut GpImage, &mut g) == 0 && !g.is_null() {
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
            GdipSetTextRenderingHint(g, TextRenderingHintAntiAliasGridFit);
            draw_rounded_rect(g, RECT { left: 2, top: 2, right: bw - 2, bottom: bh - 2 }, ui::sc(6) as f32, 0x30FF_FFFF, Some((0x66FF_FFFF, 1.0)));
            let gp = ensure_cached(idx, px);
            if !gp.is_null() { GdipDrawImageRectI(g, gp as *mut GpImage, (bw - px) / 2, (bh - px) / 2, px, px); }
            if count > 1 {
                let badge = count.to_string();
                let bp = ui::sc(18).max(16);
                let bwp = (ui::sc(12) + badge.len() as i32 * ui::sc(7)).max(bp);
                let br = RECT { left: bw - bwp - 2, top: bh - bp - 2, right: bw - 2, bottom: bh - 2 };
                draw_rounded_rect(g, br, (bp / 2) as f32, argb(235, ui::pal().accent), Some((argb(230, 0x00FF_FFFF), 1.0)));
                let (mut fam, mut font, mut fmt, mut sbr) = (ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
                if GdipCreateFontFamilyFromName(w(ui::ui_face()).as_ptr(), ptr::null_mut(), &mut fam) == 0 && !fam.is_null() {
                    if GdipCreateFont(fam, ui::sc(11).max(9) as f32, FontStyleRegular, UnitPixel, &mut font) == 0 && !font.is_null() {
                        if GdipCreateStringFormat(StringFormatFlagsNoWrap, 0, &mut fmt) == 0 && !fmt.is_null() {
                            GdipSetStringFormatAlign(fmt, StringAlignmentCenter);
                            GdipSetStringFormatLineAlign(fmt, StringAlignmentCenter);
                            if GdipCreateSolidFill(0xFFFF_FFFF, &mut sbr) == 0 && !sbr.is_null() {
                                let wide = w(&badge);
                                let rf = RectF { X: br.left as f32, Y: br.top as f32, Width: bwp as f32, Height: bp as f32 };
                                GdipDrawString(g, wide.as_ptr(), wide.len() as i32 - 1, font, &rf, fmt, sbr as *mut GpBrush);
                                GdipDeleteBrush(sbr as *mut GpBrush);
                            }
                            GdipDeleteStringFormat(fmt);
                        }
                        GdipDeleteFont(font);
                    }
                    GdipDeleteFontFamily(fam);
                }
            }
            GdipDeleteGraphics(g);
        }
        GdipDisposeImage(gpbmp as *mut GpImage);
    }
    (hbmp, bw, bh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shil_tier_matches_target_icon_size() {
        assert_eq!(choose_shil(24), SHIL_LARGE as i32);
        assert_eq!(choose_shil(32), SHIL_LARGE as i32);
        assert_eq!(choose_shil(40), SHIL_EXTRALARGE as i32);
        assert_eq!(choose_shil(48), SHIL_EXTRALARGE as i32);
        assert_eq!(choose_shil(50), SHIL_JUMBO as i32);
    }

    #[test]
    fn jumbo_corner_legacy_icon_is_detected() {
        let mut buf = vec![0u32; 256 * 256];
        for y in 0..48 { for x in 0..48 { buf[y * 256 + x] = 0xFF33_6699; } }
        assert!(is_jumbo_corner_icon(256, 256, &buf, 48));
        // 150 %: the corner icon is 72 px, the size of the extra-large list
        for y in 0..72 { for x in 0..72 { buf[y * 256 + x] = 0xFF33_6699; } }
        assert!(is_jumbo_corner_icon(256, 256, &buf, 72));
        assert!(!is_jumbo_corner_icon(256, 256, &buf, 48));
        buf[200 * 256 + 200] = 0xFF33_6699;
        assert!(!is_jumbo_corner_icon(256, 256, &buf, 72));
    }

    #[test]
    fn colorref_converts_to_argb() {
        assert_eq!(argb(0x80, 0x0033_2211), 0x8011_2233);
    }
}
