//! Per-pixel background for the two window preview popups. A normal DWM window, rather than a
//! layered window, keeps native thumbnails composited above its own paint.
use super::*;
use windows_sys::Win32::Graphics::Dwm::{DWM_BB_ENABLE, DWM_BLURBEHIND, DwmEnableBlurBehindWindow};

struct Buffer {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
}

impl Buffer {
    unsafe fn new(dc: HDC, w: i32, h: i32, dib: bool) -> Option<Self> {
        if w <= 0 || h <= 0 { return None; }
        let mut bits = null_mut();
        let bmp = if dib {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0)
        } else {
            CreateCompatibleBitmap(dc, w, h)
        };
        if bmp.is_null() { return None; }
        let memory = CreateCompatibleDC(dc);
        if memory.is_null() {
            DeleteObject(bmp);
            return None;
        }
        let old = SelectObject(memory, bmp);
        Some(Self { dc: memory, bmp, old, bits: bits.cast() })
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}

pub(super) struct Frame {
    color: Buffer,
    coverage: Option<Buffer>,
    bounds: RECT,
    alpha: bool,
}

impl Frame {
    pub(super) unsafe fn new(host: HWND, dc: HDC, bounds: RECT, glass: bool) -> Option<Self> {
        let old = GetWindowLongPtrW(host, GWLP_USERDATA) != 0;
        let (w, h) = (bounds.right, bounds.bottom);
        let color = Buffer::new(dc, w, h, glass || old)?;
        let coverage = if glass { Buffer::new(dc, w, h, true) } else { None };
        let want = coverage.is_some();
        let mut alpha = old;
        if want != old {
            // The DWM API retains its original name, but on modern Windows it honours alpha without blur.
            let effect = DWM_BLURBEHIND { dwFlags: DWM_BB_ENABLE, fEnable: want as i32, hRgnBlur: null_mut(), fTransitionOnMaximized: 0 };
            if DwmEnableBlurBehindWindow(host, &effect) >= 0 {
                SetWindowLongPtrW(host, GWLP_USERDATA, want as isize);
                alpha = want;
            }
        }
        let coverage = coverage.filter(|_| alpha);
        if let Some(mask) = &coverage {
            fill(mask.dc, bounds, rgb(224, 224, 224), 0);
            let rim = sc(7);
            let interior = RECT { left: rim, top: rim, right: w - rim, bottom: h - rim };
            // Keep the interior quiet, even when the window behind the preview is full of text.
            fill(mask.dc, interior, rgb(251, 251, 251), sc(6));
        }
        Some(Self { color, coverage, bounds, alpha })
    }

    pub(super) fn dc(&self) -> HDC { self.color.dc }

    pub(super) unsafe fn opaque(&self, r: RECT, radius: i32) {
        if let Some(mask) = &self.coverage { fill(mask.dc, r, rgb(255, 255, 255), radius); }
    }

    pub(super) unsafe fn present(&self, dc: HDC) {
        let (w, h) = (self.bounds.right, self.bounds.bottom);
        if self.alpha {
            GdiFlush();
            let len = w as usize * h as usize * 4;
            let pixels = std::slice::from_raw_parts_mut(self.color.bits, len);
            if let Some(mask) = &self.coverage {
                premultiply(pixels, std::slice::from_raw_parts(mask.bits, len));
            } else {
                // If DWM refused to disable alpha, a fully opaque alpha channel still draws solid.
                for a in pixels.iter_mut().skip(3).step_by(4) { *a = 255; }
            }
        }
        BitBlt(dc, 0, 0, w, h, self.color.dc, 0, 0, SRCCOPY);
    }
}

fn premultiply(pixels: &mut [u8], mask: &[u8]) {
    for (p, &a) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(mask.iter().step_by(4)) {
        if a != 255 {
            for c in &mut p[..3] { *c = ((u16::from(*c) * u16::from(a) + 127) / 255) as u8; }
        }
        p[3] = a;
    }
}

#[cfg(test)]
mod tests {
    use super::premultiply;

    #[test]
    fn popup_alpha_only_blends_the_background() {
        let mut pixels = [200, 100, 0, 0, 0, 90, 215, 7];
        premultiply(&mut pixels, &[128, 128, 128, 0, 255, 255, 255, 0]);
        assert_eq!(pixels, [100, 50, 0, 128, 0, 90, 215, 255]);
    }
}
