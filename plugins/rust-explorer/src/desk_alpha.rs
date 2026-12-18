//! Unified Windows 11-style desktop compositor for rust-explorer --desktop.
//! Replaces LWA_COLORKEY with 32-bit premultiplied ARGB dirty-rect rendering:
//! - Live wallpaper mode (Wallpaper Engine / WorkerW): UpdateLayeredWindowIndirect(prcDirty),
//!   alpha=1/255 over fullscreen live wallpapers (hit-testable, visually invisible) and alpha=0
//!   cutouts over non-fullscreen interactive WorkerW widgets.
//! - Static wallpaper mode: identical compositing over WALL HBITMAP via dirty-rect BitBlt.
//! - Per-item cached Gaussian-shadowed labels (SPI_GETICONTITLELOGFONT) keep hover/marquee < 1 ms (144Hz+).
#![allow(unsafe_op_in_unsafe_fn)]
use std::{cell::{Cell, RefCell}, collections::HashMap, mem::size_of, ptr, result::Result::Ok};
use windows_sys::Win32::{Foundation::*, Graphics::{Gdi::*, GdiPlus::*}, UI::{Controls::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*}};
use crate::{ST, WALL, desk, desk_icons::{self, PX_PARGB, argb, draw_rounded_rect}, put, shown_name, ui, w};

pub const WM_DESK_RENDER: u32 = WM_APP + 30;
const WM_MOUSELEAVE: u32 = 0x02A3;

struct Surface { dc: HDC, bmp: HBITMAP, old: HGDIOBJ, bits: *mut u32, w: i32, h: i32, ready: bool }
impl Default for Surface {
    fn default() -> Self { Self { dc: ptr::null_mut(), bmp: ptr::null_mut(), old: ptr::null_mut(), bits: ptr::null_mut(), w: 0, h: 0, ready: false } }
}
impl Drop for Surface { fn drop(&mut self) { unsafe { self.clear(); } } }
impl Surface {
    unsafe fn ensure(&mut self, w: i32, h: i32) -> bool {
        if w <= 0 || h <= 0 { return false; }
        if !self.bmp.is_null() && self.w == w && self.h == h { return true; }
        self.clear();
        let scr = GetDC(ptr::null_mut());
        let dc = CreateCompatibleDC(scr);
        ReleaseDC(ptr::null_mut(), scr);
        if dc.is_null() { return false; }
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed() };
        let mut bits: *mut std::ffi::c_void = ptr::null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
        if bmp.is_null() || bits.is_null() { DeleteDC(dc); return false; }
        self.old = SelectObject(dc, bmp as HGDIOBJ);
        (self.dc, self.bmp, self.bits, self.w, self.h, self.ready) = (dc, bmp, bits as *mut u32, w, h, false);
        true
    }
    unsafe fn clear(&mut self) {
        if !self.dc.is_null() {
            if !self.old.is_null() { SelectObject(self.dc, self.old); }
            if !self.bmp.is_null() { DeleteObject(self.bmp as HGDIOBJ); }
            DeleteDC(self.dc);
        }
        (self.dc, self.bmp, self.old, self.bits, self.w, self.h, self.ready) = (ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), 0, 0, false);
    }
}

#[derive(Hash, PartialEq, Eq, Clone)]
struct LabelKey { text: String, max_w: i32, px10: i32, lines: u8 }
struct CachedLabel { gp: *mut GpBitmap, w: i32, h: i32, text_h: i32, pad: i32, _buf: Box<[u32]> }
impl Drop for CachedLabel { fn drop(&mut self) { if !self.gp.is_null() { unsafe { GdipDisposeImage(self.gp as *mut GpImage); } } } }

#[derive(Clone)]
struct ItemLayout { idx: usize, name: String, sys_idx: i32, cx: i32, iy: i32, lbl_top: i32, max_lbl_w: i32, tile: RECT, sel: bool, drop_lit: bool, clip: u8 }

#[derive(Default)]
struct DeskState {
    cutouts: Vec<RECT>,
    hot: isize,
    marquee: Option<(POINT, POINT)>,
    marquee_base: Vec<usize>,
    drag_ghost: Option<(i32, i32, i32)>,
    pending: bool,
    items: Vec<ItemLayout>,
    icon_px: i32,
    font_px: f32,
    cw: i32,
    ch: i32,
}

thread_local! {
    static ATTACHED: Cell<bool> = const { Cell::new(false) };
    static LIVE_MODE: Cell<bool> = const { Cell::new(false) };
    static RENDERING: Cell<bool> = const { Cell::new(false) };
    static RERENDER: Cell<bool> = const { Cell::new(false) };
    static SURFACE_DIRTY: Cell<bool> = const { Cell::new(false) };
    static SUPPRESS_POST: Cell<bool> = const { Cell::new(false) };
    static STATE: RefCell<DeskState> = RefCell::new(DeskState { hot: -1, ..Default::default() });
    static SURFACE: RefCell<Surface> = RefCell::new(Surface::default());
    static LABELS: RefCell<HashMap<LabelKey, CachedLabel>> = RefCell::new(HashMap::new());
    static SYS_FONT: RefCell<Option<(String, i32)>> = const { RefCell::new(None) };
}

// ---------- Geometry & Gaussian Shadow Helpers ----------

pub fn norm_rect(a: POINT, b: POINT) -> RECT { RECT { left: a.x.min(b.x), top: a.y.min(b.y), right: a.x.max(b.x), bottom: a.y.max(b.y) } }
pub fn rects_intersect(a: RECT, b: RECT) -> bool { a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top }
pub fn covers_monitor(c: RECT, m: RECT) -> bool { c.left <= m.left && c.top <= m.top && c.right >= m.right && c.bottom >= m.bottom }
#[inline] fn rect_empty(r: RECT) -> bool { r.right <= r.left || r.bottom <= r.top }
fn rect_inflate(r: RECT, d: i32) -> RECT { if rect_empty(r) { r } else { RECT { left: r.left - d, top: r.top - d, right: r.right + d, bottom: r.bottom + d } } }
fn rect_clamp(r: RECT, cw: i32, ch: i32) -> RECT { RECT { left: r.left.clamp(0, cw), top: r.top.clamp(0, ch), right: r.right.clamp(0, cw), bottom: r.bottom.clamp(0, ch) } }
fn rect_union(a: RECT, b: RECT) -> RECT {
    if rect_empty(a) { b } else if rect_empty(b) { a } else { RECT { left: a.left.min(b.left), top: a.top.min(b.top), right: a.right.max(b.right), bottom: a.bottom.max(b.bottom) } }
}

/// Square-proportioned Win11 tile rect hugging the icon and actual wrapped label height.
pub fn compute_tile_rect(cx: i32, iy: i32, icon_px: i32, cell_w: i32, cell_h: i32, text_h: i32, pad_top: i32, gap: i32, pad_bot: i32, cw: i32, ch: i32) -> (RECT, i32, i32) {
    let max_w = (icon_px + (icon_px * 11) / 10).max(icon_px + 34);
    let min_w = icon_px + 26;
    let tile_w = (cell_w - 10).min(max_w).max(min_w).min(cell_w.max(min_w));
    let half_w = tile_w / 2;
    let lbl_top = iy + icon_px + gap;
    let tile_top = (iy - pad_top).max(1);
    let max_bot = (tile_top + cell_h - 4).min(ch - 1).max(tile_top + icon_px + gap + 12);
    let r = RECT { left: (cx - half_w).max(1), top: tile_top, right: (cx + half_w).min(cw - 1), bottom: (lbl_top + text_h + pad_bot).min(max_bot) };
    (r, tile_w, lbl_top)
}

/// 2-pass separable 5-tap Gaussian blur (`[1, 4, 6, 4, 1] / 16`) for DrawShadowText-like soft label halos.
pub fn blur_alpha_5x5(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    if w == 0 || h == 0 || src.len() < w * h { return vec![]; }
    let (mut cur, mut tmp) = (src[..w * h].to_vec(), vec![0u8; w * h]);
    for _ in 0..2 {
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                let s = cur[row + x.saturating_sub(2)] as u32 + cur[row + x.saturating_sub(1)] as u32 * 4
                    + cur[row + x] as u32 * 6 + cur[row + (x + 1).min(w - 1)] as u32 * 4 + cur[row + (x + 2).min(w - 1)] as u32;
                tmp[row + x] = ((s + 8) >> 4) as u8;
            }
        }
        for y in 0..h {
            let (y0, y1, y2, y3, y4) = (y.saturating_sub(2) * w, y.saturating_sub(1) * w, y * w, (y + 1).min(h - 1) * w, (y + 2).min(h - 1) * w);
            for x in 0..w {
                let s = tmp[y0 + x] as u32 + tmp[y1 + x] as u32 * 4 + tmp[y2 + x] as u32 * 6 + tmp[y3 + x] as u32 * 4 + tmp[y4 + x] as u32;
                cur[y2 + x] = ((s + 8) >> 4) as u8;
            }
        }
    }
    cur
}

/// Composites crisp white glyph alpha over a shifted Gaussian black shadow into premultiplied PARGB.
pub fn composite_white_over_shadow(text_alpha: &[u8], w: usize, h: usize, shadow_dy: usize) -> Vec<u32> {
    let blur = blur_alpha_5x5(text_alpha, w, h);
    let mut out = vec![0u32; w * h];
    for y in 0..h {
        let row = y * w;
        let srow = if y >= shadow_dy { (y - shadow_dy) * w } else { usize::MAX };
        for x in 0..w {
            let ta = text_alpha[row + x] as u32;
            let ba = if srow != usize::MAX { blur[srow + x] as u32 } else { 0 };
            let sa = ((ba * 295) >> 8).min(225);
            let out_a = ta + ((sa * (255 - ta) + 127) / 255);
            out[row + x] = (out_a << 24) | (ta << 16) | (ta << 8) | ta;
        }
    }
    out
}

// ---------- Native Icon Font & Per-Item Cached Shadowed Labels ----------

unsafe fn desktop_icon_font() -> (String, i32) {
    SYS_FONT.with_borrow_mut(|slot| {
        if let Some(ref v) = *slot { return v.clone(); }
        let mut lf: LOGFONTW = std::mem::zeroed();
        let res = if SystemParametersInfoW(SPI_GETICONTITLELOGFONT, size_of::<LOGFONTW>() as u32, &mut lf as *mut _ as _, 0) != 0 {
            let end = lf.lfFaceName.iter().position(|&c| c == 0).unwrap_or(lf.lfFaceName.len());
            let face = String::from_utf16_lossy(&lf.lfFaceName[..end]);
            if !face.is_empty() { (face, lf.lfHeight.abs().clamp(11, 36)) } else { (ui::ui_face().to_string(), ui::sc(12).max(11)) }
        } else {
            (ui::ui_face().to_string(), ui::sc(12).max(11))
        };
        *slot = Some(res.clone());
        res
    })
}

unsafe fn label_font_px() -> f32 {
    let (_, base_h) = desktop_icon_font();
    crate::desk_metrics::label_font_px(base_h, crate::desktop_scale())
}

unsafe fn open_gp_font(font_px: f32) -> Option<(*mut GpFontFamily, *mut GpFont)> {
    let (face, _) = desktop_icon_font();
    let mut fam: *mut GpFontFamily = ptr::null_mut();
    if GdipCreateFontFamilyFromName(w(&face).as_ptr(), ptr::null_mut(), &mut fam) != 0 || fam.is_null() {
        let _ = GdipCreateFontFamilyFromName(w("Segoe UI").as_ptr(), ptr::null_mut(), &mut fam);
    }
    if fam.is_null() { return None; }
    let mut font: *mut GpFont = ptr::null_mut();
    if GdipCreateFont(fam, font_px.max(9.0), FontStyleRegular, UnitPixel, &mut font) != 0 || font.is_null() {
        GdipDeleteFontFamily(fam);
        return None;
    }
    Some((fam, font))
}

unsafe fn build_cached_label(key: &LabelKey) -> Option<CachedLabel> {
    let (font_px, max_w, pad) = (key.px10 as f32 / 10.0, key.max_w.max(24), 4i32);
    let line_h = (font_px * 1.38).ceil() as i32;
    let max_h = (line_h * key.lines as i32).max(line_h);
    let (fam, font) = open_gp_font(font_px)?;
    let mut fmt: *mut GpStringFormat = ptr::null_mut();
    if GdipCreateStringFormat(StringFormatFlagsLineLimit, 0, &mut fmt) != 0 || fmt.is_null() {
        GdipDeleteFont(font); GdipDeleteFontFamily(fam); return None;
    }
    GdipSetStringFormatAlign(fmt, StringAlignmentCenter);
    GdipSetStringFormatLineAlign(fmt, StringAlignmentNear);
    GdipSetStringFormatTrimming(fmt, StringTrimmingEllipsisCharacter);
    let wide = w(&key.text);
    let len = wide.len().saturating_sub(1) as i32;

    let (mut tmp_px, mut meas_bmp, mut measured_h) = ([0u32; 1], ptr::null_mut(), line_h);
    if GdipCreateBitmapFromScan0(1, 1, 4, PX_PARGB, tmp_px.as_mut_ptr() as *mut u8, &mut meas_bmp) == 0 && !meas_bmp.is_null() {
        let mut mg: *mut GpGraphics = ptr::null_mut();
        if GdipGetImageGraphicsContext(meas_bmp as *mut GpImage, &mut mg) == 0 && !mg.is_null() {
            GdipSetTextRenderingHint(mg, TextRenderingHintAntiAliasGridFit);
            let layout = RectF { X: 0.0, Y: 0.0, Width: max_w as f32, Height: max_h as f32 };
            let mut bound: RectF = std::mem::zeroed();
            if GdipMeasureString(mg, wide.as_ptr(), len, font, &layout, fmt, &mut bound, ptr::null_mut(), ptr::null_mut()) == 0 {
                measured_h = (bound.Height.ceil() as i32).clamp(line_h, max_h);
            }
            GdipDeleteGraphics(mg);
        }
        GdipDisposeImage(meas_bmp as *mut GpImage);
    }

    let (bw, bh) = (max_w + pad * 2, measured_h + pad * 2 + 2);
    let (mut mask_argb, mut mask_bmp) = (vec![0u32; (bw * bh) as usize], ptr::null_mut());
    if GdipCreateBitmapFromScan0(bw, bh, bw * 4, PX_PARGB, mask_argb.as_mut_ptr() as *mut u8, &mut mask_bmp) == 0 && !mask_bmp.is_null() {
        let mut g: *mut GpGraphics = ptr::null_mut();
        if GdipGetImageGraphicsContext(mask_bmp as *mut GpImage, &mut g) == 0 && !g.is_null() {
            GdipSetTextRenderingHint(g, TextRenderingHintAntiAliasGridFit);
            let mut br: *mut GpSolidFill = ptr::null_mut();
            if GdipCreateSolidFill(0xFFFF_FFFF, &mut br) == 0 && !br.is_null() {
                let rf = RectF { X: pad as f32, Y: pad as f32, Width: max_w as f32, Height: measured_h as f32 };
                GdipDrawString(g, wide.as_ptr(), len, font, &rf, fmt, br as *mut GpBrush);
                GdipDeleteBrush(br as *mut GpBrush);
            }
            GdipDeleteGraphics(g);
        }
        GdipDisposeImage(mask_bmp as *mut GpImage);
    }
    GdipDeleteStringFormat(fmt); GdipDeleteFont(font); GdipDeleteFontFamily(fam);

    let alpha_mask: Vec<u8> = mask_argb.iter().map(|&p| (p >> 24) as u8).collect();
    let mut final_px = composite_white_over_shadow(&alpha_mask, bw as usize, bh as usize, 1).into_boxed_slice();
    let mut gp: *mut GpBitmap = ptr::null_mut();
    if GdipCreateBitmapFromScan0(bw, bh, bw * 4, PX_PARGB, final_px.as_mut_ptr() as *mut u8, &mut gp) != 0 || gp.is_null() { return None; }
    Some(CachedLabel { gp, w: bw, h: bh, text_h: measured_h, pad, _buf: final_px })
}

unsafe fn ensure_label(text: &str, max_w: i32, font_px: f32, lines: u8) -> Option<(*mut GpBitmap, i32, i32, i32, i32)> {
    let key = LabelKey { text: text.to_string(), max_w: max_w.max(24), px10: (font_px * 10.0).round() as i32, lines };
    if let Some(hit) = LABELS.with_borrow(|m| m.get(&key).map(|c| (c.gp, c.w, c.h, c.text_h, c.pad))) { return Some(hit); }
    let built = build_cached_label(&key)?;
    let info = (built.gp, built.w, built.h, built.text_h, built.pad);
    LABELS.with_borrow_mut(|m| { if m.len() > 512 { m.clear(); } m.insert(key, built); });
    Some(info)
}

unsafe fn draw_crisp_marquee(g: *mut GpGraphics, mr: RECT, accent: u32) {
    let (w, h) = (mr.right - mr.left, mr.bottom - mr.top);
    if w <= 1 || h <= 1 { return; }
    GdipSetSmoothingMode(g, SmoothingModeNone);
    GdipSetPixelOffsetMode(g, PixelOffsetModeNone);
    let (mut br, mut pen) = (ptr::null_mut(), ptr::null_mut());
    if GdipCreateSolidFill(argb(66, accent), &mut br) == 0 && !br.is_null() { GdipFillRectangleI(g, br as *mut GpBrush, mr.left, mr.top, w, h); GdipDeleteBrush(br as *mut GpBrush); }
    if GdipCreatePen1(argb(225, accent), 1.0, UnitPixel, &mut pen) == 0 && !pen.is_null() { GdipDrawRectangleI(g, pen, mr.left, mr.top, w - 1, h - 1); GdipDeletePen(pen); }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
}

unsafe fn draw_plain_text(g: *mut GpGraphics, s: &str, r: RECT, font_px: f32, color: u32) {
    let Some((fam, font)) = open_gp_font(font_px) else { return };
    let (mut fmt, mut br) = (ptr::null_mut(), ptr::null_mut());
    if GdipCreateStringFormat(StringFormatFlagsNoWrap, 0, &mut fmt) == 0 && !fmt.is_null() {
        GdipSetStringFormatAlign(fmt, StringAlignmentCenter);
        GdipSetStringFormatLineAlign(fmt, StringAlignmentCenter);
        GdipSetStringFormatTrimming(fmt, StringTrimmingEllipsisCharacter);
        if GdipCreateSolidFill(color, &mut br) == 0 && !br.is_null() {
            let wide = w(s);
            let rf = RectF { X: r.left as f32, Y: r.top as f32, Width: (r.right - r.left).max(1) as f32, Height: (r.bottom - r.top).max(1) as f32 };
            GdipDrawString(g, wide.as_ptr(), wide.len().saturating_sub(1) as i32, font, &rf, fmt, br as *mut GpBrush);
            GdipDeleteBrush(br as *mut GpBrush);
        }
        GdipDeleteStringFormat(fmt);
    }
    GdipDeleteFont(font); GdipDeleteFontFamily(fam);
}

// ---------- Public Control API ----------

pub unsafe fn clear_label_cache() {
    LABELS.with_borrow_mut(|m| m.clear());
    SYS_FONT.with_borrow_mut(|f| *f = None);
}

fn rects_eq(a: &[RECT], b: &[RECT]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.left == y.left && x.top == y.top && x.right == y.right && x.bottom == y.bottom)
}

fn mark_surface_dirty() {
    SURFACE_DIRTY.set(true);
    SURFACE.with(|s| if let Ok(mut s) = s.try_borrow_mut() { s.ready = false; });
}

fn surface_is_ready() -> bool {
    !SURFACE_DIRTY.get() && SURFACE.with(|s| s.try_borrow().is_ok_and(|s| s.ready))
}

pub unsafe fn set_live(h: HWND, list: HWND, active: bool, cutouts: Vec<RECT>) {
    let was = LIVE_MODE.get();
    let changed = STATE.with_borrow_mut(|s| { let ch = was != active || !rects_eq(&s.cutouts, &cutouts); s.cutouts = cutouts; s.pending = false; ch });
    LIVE_MODE.set(active);
    if !changed { return; }
    mark_surface_dirty();
    let ex = GetWindowLongPtrW(list, GWL_EXSTYLE);
    if active {
        if !was {
            if (ex & WS_EX_LAYERED as isize) != 0 { SetWindowLongPtrW(list, GWL_EXSTYLE, ex & !(WS_EX_LAYERED as isize)); }
            SetWindowLongPtrW(list, GWL_EXSTYLE, ex | WS_EX_LAYERED as isize);
        }
        render_core(list, None, None);
    } else {
        SetWindowLongPtrW(list, GWL_EXSTYLE, ex & !(WS_EX_LAYERED as isize));
        render_core(list, None, None);
        RedrawWindow(h, ptr::null(), ptr::null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
    }
}

pub unsafe fn invalidate_wallpaper(list: HWND) { mark_surface_dirty(); request_render(list); }

pub unsafe fn request_render(list: HWND) {
    if list.is_null() || !ATTACHED.get() || SUPPRESS_POST.get() { return; }
    let post = STATE.with_borrow_mut(|s| if s.pending { false } else { s.pending = true; true });
    if post { PostMessageW(list, WM_DESK_RENDER, 0, 0); }
}

pub unsafe fn set_drag_ghost(list: HWND, ghost: Option<(i32, i32, i32)>) {
    let (old, px) = STATE.with_borrow_mut(|s| { let o = s.drag_ghost; s.drag_ghost = ghost; (o, s.icon_px.max(48)) });
    let half = px / 2 + 8;
    let mut dirty = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    for g in [old, ghost].into_iter().flatten() {
        dirty = rect_union(dirty, RECT { left: g.1 - half, top: g.2 - half, right: g.1 + half, bottom: g.2 + half });
    }
    if !rect_empty(dirty) { render_core(list, Some(dirty), None); }
}

pub unsafe fn attach(list: HWND) { ATTACHED.set(true); SetWindowSubclass(list, Some(desk_list_sub), 2, 0); }

// ---------- Dirty-Rect Compositor ----------

struct RenderGuard;
impl Drop for RenderGuard { fn drop(&mut self) { RENDERING.set(false); } }

unsafe fn refresh_layout(list: HWND, cw: i32, ch: i32) {
    // Snapshot without holding ST across icon_of: SHGetFileInfoW can pump COM messages on .lnk shortcuts (#722).
    let Some((dir, mut rows_snap)) = ST.with(|c| {
        let Ok(st) = c.try_borrow() else { return None };
        let snap: Vec<(String, String, bool, bool, i32)> = st.rows.iter().map(|r| (r.name.clone(), shown_name(&r.name, true), r.dir, r.hdr, r.icon)).collect();
        Some((st.dir.clone(), snap))
    }) else { RERENDER.set(true); return; };
    let mut resolved = false;
    for (raw_name, _, is_dir, hdr, icon) in &mut rows_snap {
        if *icon < 0 && !*hdr {
            *icon = crate::icon_of(&dir.join(raw_name.as_str()), *is_dir);
            resolved = true;
        }
    }
    if resolved {
        let drifted = ST.with(|c| match c.try_borrow_mut() {
            Ok(mut st) if st.dir == dir => {
                for (i, (raw_name, _, is_dir, _, icon)) in rows_snap.iter().enumerate() {
                    if *icon >= 0 {
                        if let Some(r) = st.rows.get_mut(i).filter(|r| r.name == *raw_name && r.dir == *is_dir && r.icon < 0) {
                            r.icon = *icon;
                        }
                    }
                }
                st.rows.len() != rows_snap.len()
            }
            _ => true,
        });
        if drifted { RERENDER.set(true); }
    }
    let font_px = label_font_px();
    let icon_px = ui::sc(crate::desk_metrics::desktop_metrics(crate::desktop_scale()).0).max(1);
    let sp = put(list, LVM_GETITEMSPACING, 0, 0) as u32;
    let (cell_w, cell_h) = (((sp & 0xFFFF) as i32).max(icon_px + ui::sc(28)), ((sp >> 16) as i32).max(icon_px + ui::sc(36)));
    let count = (put(list, LVM_GETITEMCOUNT, 0, 0).max(0) as usize).min(rows_snap.len());
    let (pad_top, gap, pad_bot, pad_x) = (ui::sc(6), ui::sc(5), ui::sc(6), ui::sc(4));

    let mut items = Vec::with_capacity(count);
    for i in 0..count {
        let mut ri = RECT { left: LVIR_ICON as i32, ..std::mem::zeroed() };
        let (cx, iy) = if SendMessageW(list, LVM_GETITEMRECT, i, &mut ri as *mut _ as isize) != 0 && ri.right > ri.left {
            ((ri.left + ri.right) / 2, (ri.top + ri.bottom - icon_px) / 2)
        } else {
            let mut pt = POINT { x: 0, y: 0 };
            if SendMessageW(list, LVM_GETITEMPOSITION, i, &mut pt as *mut _ as isize) == 0 { continue; }
            (pt.x + icon_px / 2, pt.y + ui::sc(4)) // the position is the icon's, not the cell's (desk::cell_inset)
        };
        let st_bits = SendMessageW(list, LVM_GETITEMSTATE, i, (LVIS_SELECTED | LVIS_DROPHILITED) as isize) as u32;
        let (sel, drop_lit) = ((st_bits & LVIS_SELECTED) != 0, (st_bits & LVIS_DROPHILITED) != 0);
        let (_, tw, _) = compute_tile_rect(cx, iy, icon_px, cell_w, cell_h, 20, pad_top, gap, pad_bot, cw, ch);
        let max_lbl_w = (tw - pad_x * 2).max(24);
        let (ref raw, ref name, _, hdr, sys_idx) = rows_snap[i];
        let clip = if hdr || !crate::clipcue::any() { crate::clipcue::NONE } else { crate::clipcue::state(&dir.join(raw.as_str())) };
        let text_h = ensure_label(name, max_lbl_w, font_px, if sel { 3 } else { 2 }).map_or((font_px * 1.4).ceil() as i32, |v| v.3);
        let (tile, _, lbl_top) = compute_tile_rect(cx, iy, icon_px, cell_w, cell_h, text_h, pad_top, gap, pad_bot, cw, ch);
        items.push(ItemLayout { idx: i, name: name.clone(), sys_idx, cx, iy, lbl_top, max_lbl_w, tile, sel, drop_lit, clip });
    }
    STATE.with_borrow_mut(|s| { s.items = items; s.icon_px = icon_px; s.font_px = font_px; s.cw = cw; s.ch = ch; });
}

unsafe fn fill_bg_dirty(surf: &mut Surface, dirty: RECT, live: bool, cutouts: &[RECT]) {
    let (cw, ch) = (surf.w, surf.h);
    let (x0, x1, y0, y1) = (dirty.left.clamp(0, cw), dirty.right.clamp(0, cw), dirty.top.clamp(0, ch), dirty.bottom.clamp(0, ch));
    if x1 <= x0 || y1 <= y0 { return; }
    if live {
        let buf = std::slice::from_raw_parts_mut(surf.bits, (cw * ch) as usize);
        for y in y0..y1 { buf[(y * cw) as usize + x0 as usize..(y * cw) as usize + x1 as usize].fill(0x0100_0000); }
        for cut in cutouts {
            let (cx0, cx1, cy0, cy1) = (cut.left.clamp(x0, x1), cut.right.clamp(x0, x1), cut.top.clamp(y0, y1), cut.bottom.clamp(y0, y1));
            for y in cy0..cy1 { buf[(y * cw) as usize + cx0 as usize..(y * cw) as usize + cx1 as usize].fill(0); }
        }
    } else {
        let (bmp, bw, bh) = WALL.get();
        if bmp != 0 && bw > 0 && bh > 0 {
            let mem = CreateCompatibleDC(surf.dc);
            if !mem.is_null() {
                let old = SelectObject(mem, bmp as HGDIOBJ);
                BitBlt(surf.dc, x0, y0, x1 - x0, y1 - y0, mem, x0, y0, SRCCOPY);
                SelectObject(mem, old); DeleteDC(mem);
            }
            let buf = std::slice::from_raw_parts_mut(surf.bits, (cw * ch) as usize);
            for y in y0..y1 { for px in &mut buf[(y * cw) as usize + x0 as usize..(y * cw) as usize + x1 as usize] { *px |= 0xFF00_0000; } }
        } else {
            let bg = argb(255, GetSysColor(COLOR_BACKGROUND));
            let buf = std::slice::from_raw_parts_mut(surf.bits, (cw * ch) as usize);
            for y in y0..y1 { buf[(y * cw) as usize + x0 as usize..(y * cw) as usize + x1 as usize].fill(bg); }
        }
    }
}

/// An icon at half strength (a cut file waiting to be pasted).
unsafe fn draw_faded(g: *mut GpGraphics, gp: *mut GpBitmap, x: i32, y: i32, px: i32) {
    let mut ia: *mut GpImageAttributes = ptr::null_mut();
    if GdipCreateImageAttributes(&mut ia) != 0 || ia.is_null() { return; }
    let cm = ColorMatrix { m: [1.0,0.0,0.0,0.0,0.0, 0.0,1.0,0.0,0.0,0.0, 0.0,0.0,1.0,0.0,0.0, 0.0,0.0,0.0,0.5,0.0, 0.0,0.0,0.0,0.0,1.0] };
    GdipSetImageAttributesColorMatrix(ia, ColorAdjustTypeBitmap, 1, &cm, ptr::null(), ColorMatrixFlagsDefault);
    GdipDrawImageRectRectI(g, gp as *mut GpImage, x, y, px, px, 0, 0, px, px, UnitPixel, ia, 0, ptr::null_mut());
    GdipDisposeImageAttributes(ia);
}

unsafe fn render_core(list: HWND, dirty_opt: Option<RECT>, paint_dc: Option<HDC>) {
    if list.is_null() || IsWindowVisible(list) == 0 { return; }
    if RENDERING.replace(true) { RERENDER.set(true); return; }
    {
    let _guard = RenderGuard;
    let mut cr: RECT = std::mem::zeroed();
    if GetClientRect(list, &mut cr) == 0 || cr.right <= 0 || cr.bottom <= 0 { return; }
    let (cw, ch) = (cr.right, cr.bottom);
    let need_full = dirty_opt.is_none() || SURFACE_DIRTY.get() || !SURFACE.with(|s| s.try_borrow().is_ok_and(|s| s.ready && s.w == cw && s.h == ch)) || STATE.with_borrow(|s| s.cw != cw || s.ch != ch);
    if need_full { refresh_layout(list, cw, ch); }

    let live = LIVE_MODE.get();
    let edit_hwnd = if live { SendMessageW(list, LVM_GETEDITCONTROL, 0, 0) as HWND } else { ptr::null_mut() };
    let edit_snap = (!edit_hwnd.is_null() && IsWindowVisible(edit_hwnd) != 0).then(|| {
        let mut er: RECT = std::mem::zeroed();
        if GetWindowRect(edit_hwnd, &mut er) == 0 { return None; }
        let (mut tl, mut br) = (POINT { x: er.left, y: er.top }, POINT { x: er.right, y: er.bottom });
        ScreenToClient(list, &mut tl); ScreenToClient(list, &mut br);
        let n = GetWindowTextLengthW(edit_hwnd).max(0) as usize;
        let mut tb = vec![0u16; n + 1];
        GetWindowTextW(edit_hwnd, tb.as_mut_ptr(), (n + 1) as i32);
        Some((RECT { left: tl.x - 2, top: tl.y - 2, right: br.x + 2, bottom: br.y + 2 }, String::from_utf16_lossy(&tb[..n])))
    }).flatten();

    let (items, cutouts, hot, marquee, drag_ghost, icon_px, font_px) = STATE.with_borrow_mut(|s| {
        if need_full { s.pending = false; }
        (s.items.clone(), s.cutouts.clone(), s.hot, s.marquee, s.drag_ghost, s.icon_px.max(1), s.font_px.max(10.0))
    });
    let full = RECT { left: 0, top: 0, right: cw, bottom: ch };
    let dirty = if need_full || SURFACE_DIRTY.get() { full } else { rect_clamp(dirty_opt.unwrap_or(full), cw, ch) };
    if !rect_empty(dirty) {
    // Pre-warm shell icons before borrowing SURFACE: SHGetImageList / GetIcon can pump COM messages (#722).
    for it in &items {
        if rects_intersect(rect_inflate(it.tile, 6), dirty) {
            let _ = desk_icons::ensure_cached(it.sys_idx, icon_px);
        }
    }
    if let Some((sys_idx, _, _)) = drag_ghost {
        let _ = desk_icons::ensure_cached(sys_idx, icon_px);
    }

    let pre_dirty = SURFACE_DIRTY.replace(false);
    if pre_dirty && !need_full { RERENDER.set(true); }
    SURFACE.with(|cell| {
        let Ok(mut surf) = cell.try_borrow_mut() else { RERENDER.set(true); return; };
        let surf = &mut *surf;
        if !surf.ensure(cw, ch) { return; }
        let was_ready = surf.ready && !pre_dirty;
        let eff = if !was_ready { full } else { dirty };
        fill_bg_dirty(surf, eff, live, &cutouts);

        let mut gpbmp: *mut GpBitmap = ptr::null_mut();
        if GdipCreateBitmapFromScan0(cw, ch, cw * 4, PX_PARGB, surf.bits as *mut u8, &mut gpbmp) == 0 && !gpbmp.is_null() {
            let mut g: *mut GpGraphics = ptr::null_mut();
            if GdipGetImageGraphicsContext(gpbmp as *mut GpImage, &mut g) == 0 && !g.is_null() {
                GdipSetClipRectI(g, eff.left, eff.top, eff.right - eff.left, eff.bottom - eff.top, CombineModeReplace);
                GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
                GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
                let (accent, rad) = (ui::pal().accent, ui::sc(4) as f32);

                for it in &items {
                    if !rects_intersect(rect_inflate(it.tile, 6), eff) { continue; }
                    let is_hot = hot == it.idx as isize;
                    if it.drop_lit { draw_rounded_rect(g, it.tile, rad, argb(96, accent), Some((argb(215, accent), 1.5))); }
                    else if it.sel && is_hot { draw_rounded_rect(g, it.tile, rad, 0x4DFF_FFFF, Some((0x9EFF_FFFF, 1.0))); }
                    else if it.sel { draw_rounded_rect(g, it.tile, rad, 0x3DFF_FFFF, Some((0x7AFF_FFFF, 1.0))); }
                    else if is_hot { draw_rounded_rect(g, it.tile, rad, 0x24FF_FFFF, Some((0x3DFF_FFFF, 1.0))); }

                    let gp_icon = desk_icons::get_cached(it.sys_idx, icon_px);
                    if !gp_icon.is_null() && it.clip == crate::clipcue::CUT { draw_faded(g, gp_icon, it.cx - icon_px / 2, it.iy, icon_px); } // cut: half-faded, like Explorer
                    else if !gp_icon.is_null() { GdipDrawImageRectI(g, gp_icon as *mut GpImage, it.cx - icon_px / 2, it.iy, icon_px, icon_px); }
                    if it.clip == crate::clipcue::COPY { draw_rounded_rect(g, it.tile, rad, 0, Some((argb(150, accent), 1.0))); } // copied: a thin accent outline
                    if !(edit_snap.is_some() && it.sel) {
                        if let Some((lbl, lw, lh, _, pad)) = ensure_label(&it.name, it.max_lbl_w, font_px, if it.sel { 3 } else { 2 }) {
                            GdipDrawImageRectI(g, lbl as *mut GpImage, it.cx - lw / 2, it.lbl_top - pad, lw, lh);
                        }
                    }
                }
                if let Some((a, b)) = marquee {
                    let mr = norm_rect(a, b);
                    if rects_intersect(rect_inflate(mr, 2), eff) { draw_crisp_marquee(g, mr, accent); }
                }
                if let Some((sys_idx, gx, gy)) = drag_ghost {
                    let gp = desk_icons::get_cached(sys_idx, icon_px);
                    let mut ia: *mut GpImageAttributes = ptr::null_mut();
                    if !gp.is_null() && GdipCreateImageAttributes(&mut ia) == 0 && !ia.is_null() {
                        let cm = ColorMatrix { m: [1.0,0.0,0.0,0.0,0.0, 0.0,1.0,0.0,0.0,0.0, 0.0,0.0,1.0,0.0,0.0, 0.0,0.0,0.0,0.72,0.0, 0.0,0.0,0.0,0.0,1.0] };
                        GdipSetImageAttributesColorMatrix(ia, ColorAdjustTypeBitmap, 1, &cm, ptr::null(), ColorMatrixFlagsDefault);
                        GdipDrawImageRectRectI(g, gp as *mut GpImage, gx - icon_px / 2, gy - icon_px / 2, icon_px, icon_px, 0, 0, icon_px, icon_px, UnitPixel, ia, 0, ptr::null_mut());
                        GdipDisposeImageAttributes(ia);
                    }
                }
                if let Some((br, ref txt)) = edit_snap {
                    draw_rounded_rect(g, br, 3.0, 0xEE1E_1E1E, Some((argb(235, accent), 1.5)));
                    draw_plain_text(g, txt, br, font_px, 0xFFFF_FFFF);
                }
                GdipResetClip(g); GdipDeleteGraphics(g);
            }
            GdipDisposeImage(gpbmp as *mut GpImage);
        }
        surf.ready = true;

        if live {
            let (scr, pt0, sz) = (GetDC(ptr::null_mut()), POINT { x: 0, y: 0 }, SIZE { cx: cw, cy: ch });
            let bf = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let partial = was_ready && (eff.left > 0 || eff.top > 0 || eff.right < cw || eff.bottom < ch);
            let ulwi = UPDATELAYEREDWINDOWINFO { cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32, hdcDst: scr, pptDst: &pt0, psize: &sz, hdcSrc: surf.dc, pptSrc: &pt0, crKey: 0, pblend: &bf, dwFlags: ULW_ALPHA, prcDirty: &eff };
            if !partial || UpdateLayeredWindowIndirect(list, &ulwi) == 0 {
                UpdateLayeredWindow(list, scr, &pt0, &sz, surf.dc, &pt0, 0, &bf, ULW_ALPHA);
            }
            ReleaseDC(ptr::null_mut(), scr);
        } else {
            let (dx, dy, dw, dh) = (eff.left, eff.top, eff.right - eff.left, eff.bottom - eff.top);
            if let Some(hdc) = paint_dc { BitBlt(hdc, dx, dy, dw, dh, surf.dc, dx, dy, SRCCOPY); }
            else { let hdc = GetDC(list); if !hdc.is_null() { BitBlt(hdc, dx, dy, dw, dh, surf.dc, dx, dy, SRCCOPY); ReleaseDC(list, hdc); } }
        }
    });
    }
    }
    if (SURFACE_DIRTY.get() || RERENDER.replace(false)) && IsWindowVisible(list) != 0 {
        request_render(list);
    }
}

// ---------- Hit-Testing, Marquee, and Subclass ----------

unsafe fn current_selection(list: HWND) -> Vec<usize> {
    let (mut out, mut i) = (vec![], -1isize);
    loop { i = put(list, LVM_GETNEXTITEM, i as usize, LVNI_SELECTED as isize); if i < 0 { break; } out.push(i as usize); }
    out
}

unsafe fn hit_item(list: HWND, pt: POINT) -> isize {
    let cached = STATE.with_borrow(|s| (!s.items.is_empty()).then(|| s.items.iter().find(|it| pt.x >= it.tile.left && pt.x < it.tile.right && pt.y >= it.tile.top && pt.y < it.tile.bottom).map_or(-1, |it| it.idx as isize)));
    if let Some(hit) = cached { return hit; }
    let mut ht: LVHITTESTINFO = std::mem::zeroed();
    ht.pt = pt;
    SendMessageW(list, LVM_HITTEST, 0, &mut ht as *mut _ as isize)
}

unsafe fn remap_tile_lp(list: HWND, lp: LPARAM, hit: isize) -> LPARAM {
    let mut ht: LVHITTESTINFO = std::mem::zeroed();
    ht.pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y: ((lp >> 16) & 0xFFFF) as i16 as i32 };
    if SendMessageW(list, LVM_HITTEST, 0, &mut ht as *mut _ as isize) >= 0 { return lp; }
    STATE.with_borrow(|s| s.items.iter().find(|it| it.idx as isize == hit).map_or(lp, |it| ((((it.iy + s.icon_px / 2) as u16) as isize) << 16) | (it.cx as u16) as isize))
}

unsafe fn update_marquee_selection(list: HWND, mr: RECT, base: &[usize]) -> RECT {
    let sp = put(list, LVM_GETITEMSPACING, 0, 0) as u32;
    let (cw, ch, px, fpx) = STATE.with_borrow(|s| (s.cw, s.ch, s.icon_px.max(1), s.font_px.max(10.0)));
    let (cell_w, cell_h) = (((sp & 0xFFFF) as i32).max(px + ui::sc(28)), ((sp >> 16) as i32).max(px + ui::sc(36)));
    let (pad_top, gap, pad_bot) = (ui::sc(6), ui::sc(5), ui::sc(6));
    let (mut changes, mut dirty) = (vec![], RECT { left: 0, top: 0, right: 0, bottom: 0 });
    STATE.with_borrow_mut(|s| {
        for it in &mut s.items {
            let want = rects_intersect(mr, it.tile) || base.contains(&it.idx);
            if want != it.sel {
                let old = it.tile;
                it.sel = want;
                let th = ensure_label(&it.name, it.max_lbl_w, fpx, if want { 3 } else { 2 }).map_or((fpx * 1.4).ceil() as i32, |v| v.3);
                let (new_r, _, lbl_top) = compute_tile_rect(it.cx, it.iy, px, cell_w, cell_h, th, pad_top, gap, pad_bot, cw, ch);
                it.tile = new_r; it.lbl_top = lbl_top;
                dirty = rect_union(dirty, rect_inflate(rect_union(old, new_r), 6));
                changes.push((it.idx, want));
            }
        }
    });
    if !changes.is_empty() {
        SUPPRESS_POST.set(true);
        for (idx, want) in changes {
            let mut lvi: LVITEMW = std::mem::zeroed();
            lvi.stateMask = LVIS_SELECTED; lvi.state = if want { LVIS_SELECTED } else { 0 };
            put(list, LVM_SETITEMSTATE, idx, &lvi as *const _ as isize);
        }
        SUPPRESS_POST.set(false);
    }
    dirty
}

unsafe extern "system" fn desk_list_sub(h: HWND, m: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    let pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y: ((lp >> 16) & 0xFFFF) as i16 as i32 };
    match m {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            if LIVE_MODE.get() { ValidateRect(h, ptr::null()); render_core(h, None, None); }
            else {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(h, &mut ps);
                if !hdc.is_null() {
                    let ready = surface_is_ready();
                    render_core(h, (ready && !rect_empty(ps.rcPaint)).then_some(ps.rcPaint), Some(hdc));
                }
                EndPaint(h, &ps);
            }
            return 0;
        }
        WM_PRINTCLIENT if !LIVE_MODE.get() => { if !(wp as HDC).is_null() { render_core(h, None, Some(wp as HDC)); } return 0; }
        WM_DESK_RENDER => { STATE.with_borrow_mut(|s| s.pending = false); render_core(h, None, None); return 0; }
        WM_SIZE => { let r = DefSubclassProc(h, m, wp, lp); mark_surface_dirty(); render_core(h, None, None); return r; }
        WM_LBUTTONDOWN => {
            let hit = hit_item(h, pt);
            if hit < 0 {
                SetFocus(h); SetCapture(h);
                let keep = GetKeyState(VK_CONTROL as i32) < 0 || GetKeyState(VK_SHIFT as i32) < 0;
                let base = if keep { current_selection(h) } else { vec![] };
                let mut dirty = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                if !keep {
                    SUPPRESS_POST.set(true);
                    let mut it: LVITEMW = std::mem::zeroed(); it.stateMask = LVIS_SELECTED;
                    put(h, LVM_SETITEMSTATE, usize::MAX, &it as *const _ as isize);
                    SUPPRESS_POST.set(false);
                    STATE.with_borrow_mut(|s| for it in &mut s.items { if it.sel { it.sel = false; dirty = rect_union(dirty, rect_inflate(it.tile, 6)); } });
                }
                if let Some(hr) = STATE.with_borrow_mut(|s| { let old = s.hot; s.marquee = Some((pt, pt)); s.marquee_base = base; s.hot = -1; s.items.iter().find(|it| it.idx as isize == old).map(|it| rect_inflate(it.tile, 6)) }) {
                    dirty = rect_union(dirty, hr);
                }
                if !rect_empty(dirty) { render_core(h, Some(dirty), None); }
                return 0;
            }
            let r = DefSubclassProc(h, m, wp, remap_tile_lp(h, lp, hit));
            request_render(h);
            return r;
        }
        WM_LBUTTONDBLCLK | WM_RBUTTONDOWN => {
            let hit = hit_item(h, pt);
            let r = DefSubclassProc(h, m, wp, if hit >= 0 { remap_tile_lp(h, lp, hit) } else { lp });
            request_render(h);
            return r;
        }
        WM_MOUSEMOVE => {
            let step = STATE.with_borrow_mut(|s| s.marquee.as_mut().map(|(st, cur)| { let old = norm_rect(*st, *cur); *cur = pt; (old, norm_rect(*st, pt), s.marquee_base.clone()) }));
            if let Some((old_r, new_r, base)) = step {
                let d = rect_union(rect_union(rect_inflate(old_r, 3), rect_inflate(new_r, 3)), update_marquee_selection(h, new_r, &base));
                render_core(h, Some(d), None);
                return 0;
            }
            let i = hit_item(h, pt);
            let hover_d = STATE.with_borrow_mut(|s| {
                let old = s.hot;
                if old == i { return None; }
                s.hot = i;
                let mut d = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                for t in [old, i] { if let Some(it) = s.items.iter().find(|it| it.idx as isize == t) { d = rect_union(d, rect_inflate(it.tile, 6)); } }
                Some(d)
            });
            if let Some(d) = hover_d {
                let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                TrackMouseEvent(&mut tme);
                if !rect_empty(d) { render_core(h, Some(d), None); }
            }
            return DefSubclassProc(h, m, wp, lp);
        }
        WM_MOUSELEAVE => {
            if let Some(d) = STATE.with_borrow_mut(|s| { let old = s.hot; s.hot = -1; s.items.iter().find(|it| it.idx as isize == old).map(|it| rect_inflate(it.tile, 6)) }) {
                render_core(h, Some(d), None);
            }
            return DefSubclassProc(h, m, wp, lp);
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            if let Some((a, b)) = STATE.with_borrow_mut(|s| { s.marquee_base.clear(); s.marquee.take() }) {
                if m == WM_LBUTTONUP && GetCapture() == h { ReleaseCapture(); }
                render_core(h, Some(rect_inflate(norm_rect(a, b), 4)), None);
                return 0;
            }
            let r = DefSubclassProc(h, m, wp, lp); request_render(h); return r;
        }
        WM_KEYDOWN if wp == VK_ESCAPE as usize => {
            if let Some((a, b)) = STATE.with_borrow_mut(|s| { s.marquee_base.clear(); s.marquee.take() }) {
                if GetCapture() == h { ReleaseCapture(); }
                render_core(h, Some(rect_inflate(norm_rect(a, b), 4)), None);
                return 0;
            }
        }
        WM_RBUTTONUP | WM_SETFOCUS | WM_KILLFOCUS | WM_KEYDOWN | WM_CHAR => { let r = DefSubclassProc(h, m, wp, lp); request_render(h); return r; }
        _ => {}
    }
    let _ = desk::dragging();
    DefSubclassProc(h, m, wp, lp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marquee_rect_normalizes_and_intersects() {
        let r = norm_rect(POINT { x: 200, y: 150 }, POINT { x: 50, y: 40 });
        assert_eq!((r.left, r.top, r.right, r.bottom), (50, 40, 200, 150));
        assert!(rects_intersect(r, RECT { left: 10, top: 10, right: 60, bottom: 50 }));
        assert!(!rects_intersect(r, RECT { left: 200, top: 150, right: 260, bottom: 210 }));
    }

    #[test]
    fn monitor_coverage_distinguishes_wallpaper_from_widgets() {
        let mon = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        assert!(covers_monitor(RECT { left: 0, top: 0, right: 1920, bottom: 1080 }, mon));
        assert!(!covers_monitor(RECT { left: 1400, top: 40, right: 1880, bottom: 300 }, mon));
    }

    #[test]
    fn gaussian_shadow_preserves_premultiplied_alpha_invariant() {
        let mut mask = vec![0u8; 16 * 16];
        for y in 6..10 { for x in 6..10 { mask[y * 16 + x] = 255; } }
        let out = composite_white_over_shadow(&mask, 16, 16, 1);
        for &p in &out {
            let (a, r, g, b) = ((p >> 24) & 0xFF, (p >> 16) & 0xFF, (p >> 8) & 0xFF, p & 0xFF);
            assert!(r <= a && g <= a && b <= a);
        }
        assert_eq!(out[7 * 16 + 7], 0xFFFF_FFFF);
        let below = out[11 * 16 + 7];
        assert!((below >> 24) > 0 && (below & 0x00FF_FFFF) == 0);
    }

    #[test]
    fn rect_union_and_clip_handle_empty_and_bounds() {
        let e = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        let (a, b) = (RECT { left: 10, top: 20, right: 50, bottom: 60 }, RECT { left: -5, top: 40, right: 120, bottom: 90 });
        let u = rect_union(e, a);
        assert_eq!((u.left, u.top, u.right, u.bottom), (10, 20, 50, 60));
        let u2 = rect_clamp(rect_union(a, b), 100, 80);
        assert_eq!((u2.left, u2.top, u2.right, u2.bottom), (0, 20, 100, 80));
    }

    #[test]
    fn tile_geometry_hugs_single_vs_double_line_labels() {
        let (r1, w1, _) = compute_tile_rect(70, 10, 50, 138, 143, 19, 6, 5, 6, 1920, 1080);
        let (r2, w2, _) = compute_tile_rect(70, 10, 50, 138, 143, 38, 6, 5, 6, 1920, 1080);
        assert_eq!(w1, w2);
        assert!((90..=110).contains(&w1));
        assert!((r1.bottom - r1.top) < (r2.bottom - r2.top));
    }

    #[test]
    fn surface_clear_and_drop_do_not_recurse() {
        let mut s = Surface::default();
        unsafe { s.clear(); }
        drop(s);
    }

    #[test]
    fn surface_dirty_and_ready_checks_do_not_panic_while_borrowed() {
        SURFACE_DIRTY.set(false);
        SURFACE.with(|cell| {
            let mut guard = cell.borrow_mut();
            guard.ready = true;
            assert!(!surface_is_ready(), "borrowed surface reports not ready instead of panicking");
            mark_surface_dirty();
            assert!(SURFACE_DIRTY.get());
        });
        assert!(!surface_is_ready());
        SURFACE_DIRTY.set(false);
        SURFACE.with_borrow_mut(|s| s.ready = false);
    }
}
