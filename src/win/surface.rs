//! Drawing: GDI into a top-down 32-bit DIB section, copied to
//! the window with `BitBlt`. The bar needs only flat fills, icons and text,
//! so no drawing library is linked.

use super::util::wide;
use crate::theme::Rgb;
use std::ffi::c_void;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, RECT, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{DrawIconEx, DI_NORMAL, HICON};

pub struct Surface {
    pub dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    pub w: i32,
    pub h: i32,
}

impl Surface {
    pub fn new(w: i32, h: i32) -> Option<Surface> {
        let w = w.max(1);
        let h = h.max(1);
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(dc);
                return None;
            };
            let old = SelectObject(dc, bmp.into());
            let _ = SetBkMode(dc, TRANSPARENT);
            Some(Surface { dc, bmp, old, bits: bits as *mut u32, w, h })
        }
    }

    #[cfg(test)]
    pub fn dc(&self) -> HDC {
        self.dc
    }

    pub fn fill(&self, r: RECT, c: Rgb) {
        unsafe {
            let b = CreateSolidBrush(COLORREF(c.colorref()));
            FillRect(self.dc, &r, b);
            let _ = DeleteObject(b.into());
        }
    }

    pub fn rect(&self, x: i32, y: i32, w: i32, h: i32, c: Rgb) {
        self.fill(RECT { left: x, top: y, right: x + w, bottom: y + h }, c);
    }

    pub fn text_size(&self, font: HFONT, s: &str) -> (i32, i32) {
        let w: Vec<u16> = s.encode_utf16().collect();
        let mut sz = SIZE::default();
        unsafe {
            let old = SelectObject(self.dc, font.into());
            let _ = GetTextExtentPoint32W(self.dc, &w, &mut sz);
            SelectObject(self.dc, old);
        }
        (sz.cx, sz.cy)
    }

    /// Draw `s` with its top-left at `(x, y)`; returns its width.
    /// The font's ascent: from the top of its cell to the baseline.
    pub fn ascent(&self, font: HFONT) -> i32 {
        let mut tm = TEXTMETRICW::default();
        unsafe {
            let old = SelectObject(self.dc, font.into());
            let _ = GetTextMetricsW(self.dc, &mut tm);
            SelectObject(self.dc, old);
        }
        tm.tmAscent
    }

    pub fn text(&self, font: HFONT, x: i32, y: i32, s: &str, c: Rgb) -> i32 {
        #[cfg(test)]
        DRAWN.with(|d| d.borrow_mut().push(s.to_string()));
        let w: Vec<u16> = s.encode_utf16().collect();
        let mut sz = SIZE::default();
        unsafe {
            let old = SelectObject(self.dc, font.into());
            SetTextColor(self.dc, COLORREF(c.colorref()));
            let _ = TextOutW(self.dc, x, y, &w);
            let _ = GetTextExtentPoint32W(self.dc, &w, &mut sz);
            SelectObject(self.dc, old);
        }
        sz.cx
    }

    /// Draw `s` centred in `r`.
    pub fn text_centered(&self, font: HFONT, r: RECT, s: &str, c: Rgb) {
        let (w, h) = self.text_size(font, s);
        #[cfg(test)]
        if w > r.right - r.left {
            CUT.with(|c| c.borrow_mut().push(s.to_string()));
        }
        self.text(font, r.left + (r.right - r.left - w) / 2, r.top + (r.bottom - r.top - h) / 2, s, c);
    }

    /// `s` in `r` on one line, vertically centred, cut with an ellipsis if
    /// it doesn't fit. `align` is `DT_LEFT`, `DT_CENTER` or `DT_RIGHT`.
    pub fn text_in(&self, font: HFONT, r: RECT, s: &str, c: Rgb, align: DRAW_TEXT_FORMAT) {
        // Nothing to draw. An empty string would also reach DrawTextW as a
        // zero-length buffer at a dangling address, which DT_END_ELLIPSIS
        // can read from: the settings window crashed on its empty status line.
        if s.is_empty() || r.right <= r.left || r.bottom <= r.top {
            return;
        }
        #[cfg(test)]
        DRAWN.with(|d| d.borrow_mut().push(s.to_string()));
        #[cfg(test)]
        if self.text_size(font, s).0 > r.right - r.left {
            CUT.with(|c| c.borrow_mut().push(s.to_string()));
        }
        let mut w: Vec<u16> = s.encode_utf16().collect();
        let mut rc = r;
        unsafe {
            let old = SelectObject(self.dc, font.into());
            SetTextColor(self.dc, COLORREF(c.colorref()));
            DrawTextW(self.dc, &mut w, &mut rc, align | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
            SelectObject(self.dc, old);
        }
    }

    /// `s` wrapped onto as many lines as `r`'s width needs, from its top.
    pub fn text_wrapped(&self, font: HFONT, r: RECT, s: &str, c: Rgb) {
        if s.is_empty() || r.right <= r.left || r.bottom <= r.top {
            return;
        }
        #[cfg(test)]
        DRAWN.with(|d| d.borrow_mut().push(s.to_string()));
        let mut w: Vec<u16> = s.encode_utf16().collect();
        let mut rc = r;
        unsafe {
            let old = SelectObject(self.dc, font.into());
            SetTextColor(self.dc, COLORREF(c.colorref()));
            DrawTextW(self.dc, &mut w, &mut rc, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX);
            SelectObject(self.dc, old);
        }
    }

    /// The height `text_wrapped` needs for `s` at `width`.
    pub fn wrapped_height(&self, font: HFONT, s: &str, width: i32) -> i32 {
        if s.is_empty() || width <= 0 {
            return 0;
        }
        let mut w: Vec<u16> = s.encode_utf16().collect();
        let mut rc = RECT { left: 0, top: 0, right: width, bottom: 0 };
        unsafe {
            let old = SelectObject(self.dc, font.into());
            DrawTextW(self.dc, &mut w, &mut rc, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX | DT_CALCRECT);
            SelectObject(self.dc, old);
        }
        rc.bottom - rc.top
    }

    /// A rectangle with corners of `radius`, filled and/or outlined (1 px).
    pub fn round_rect(&self, r: RECT, radius: i32, fill: Option<Rgb>, border: Option<Rgb>) {
        unsafe {
            let pen = border.map(|c| CreatePen(PS_SOLID, 1, COLORREF(c.colorref())));
            let brush = fill.map(|c| CreateSolidBrush(COLORREF(c.colorref())));
            let op = SelectObject(self.dc, pen.map(|p| p.into()).unwrap_or(GetStockObject(NULL_PEN)));
            let ob = SelectObject(self.dc, brush.map(|b| b.into()).unwrap_or(GetStockObject(NULL_BRUSH)));
            // Without a pen GDI leaves the right and bottom pixel unfilled.
            let grow = if pen.is_none() { 1 } else { 0 };
            let _ = RoundRect(self.dc, r.left, r.top, r.right + grow, r.bottom + grow, radius * 2, radius * 2);
            SelectObject(self.dc, op);
            SelectObject(self.dc, ob);
            if let Some(p) = pen {
                let _ = DeleteObject(p.into());
            }
            if let Some(b) = brush {
                let _ = DeleteObject(b.into());
            }
        }
    }

    /// Limit drawing to `r` (`None`: the whole surface).
    pub fn clip(&self, r: Option<RECT>) {
        unsafe {
            match r {
                Some(r) => {
                    let rgn = CreateRectRgn(r.left, r.top, r.right, r.bottom);
                    SelectClipRgn(self.dc, Some(rgn));
                    let _ = DeleteObject(rgn.into());
                }
                None => {
                    SelectClipRgn(self.dc, None);
                }
            }
        }
    }

    pub fn icon(&self, icon: HICON, x: i32, y: i32, size: i32) {
        unsafe {
            let _ = DrawIconEx(self.dc, x, y, icon, size, size, 0, None, DI_NORMAL);
        }
    }

    /// Composite premultiplied BGRA pixels (`w`×`h`) at `(x, y)`, clipped.
    /// Call `GdiFlush` first if GDI drew since the last direct access.
    pub fn blend(&self, src: &[u32], x: i32, y: i32, w: i32, h: i32) {
        unsafe {
            let _ = GdiFlush();
        }
        // SAFETY: `bits` is this surface's own bitmap, `w` × `h` pixels of 32 bits,
        // freed only by `drop`. The flush above ended GDI's own writing to it.
        let dst = unsafe { std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize) };
        for row in 0..h {
            let dy = y + row;
            if dy < 0 || dy >= self.h {
                continue;
            }
            for col in 0..w {
                let dx = x + col;
                if dx < 0 || dx >= self.w {
                    continue;
                }
                let d = &mut dst[(dy * self.w + dx) as usize];
                *d = crate::resample::over(*d | 0xFF00_0000, src[(row * w + col) as usize]);
            }
        }
    }

    /// GDI writes 0 into the alpha byte; every pixel NimbleBar draws is
    /// opaque, so set alpha to 255 before handing the bitmap to DWM.
    pub fn force_opaque(&mut self) {
        // GDI may still be holding drawing calls in its batch. Without this
        // flush they land after the alpha is set, leaving pixels with alpha 0,
        // and Windows treats alpha-0 pixels of a layered window as holes the
        // mouse falls through. That is why clicks never reached the bar.
        unsafe {
            let _ = GdiFlush();
        }
        let n = (self.w * self.h) as usize;
        // SAFETY: as in `blend`; `&mut self` keeps every other use out.
        let px = unsafe { std::slice::from_raw_parts_mut(self.bits, n) };
        for p in px {
            *p |= 0xFF00_0000;
        }
    }

    /// Copy the finished frame to the window now. The bar and panels are
    /// ordinary opaque windows (not layered), so every pixel takes the mouse;
    /// `WM_PAINT` copies the same frame again with [`Surface::blit_to`].
    pub fn present(&mut self, hwnd: HWND) {
        // No window is the whole screen to `GetDC`.
        if hwnd.is_invalid() {
            return;
        }
        unsafe {
            let _ = GdiFlush();
            let dc = GetDC(Some(hwnd));
            if !dc.is_invalid() {
                self.blit_to(dc);
                ReleaseDC(Some(hwnd), dc);
            }
        }
    }

    /// A copy of the pixels (top-down BGRA), for `--shot`.
    pub fn pixels(&self) -> Vec<u32> {
        unsafe {
            let _ = GdiFlush();
            // SAFETY: as in `blend`; copied before anything else can draw.
            std::slice::from_raw_parts(self.bits, (self.w * self.h) as usize).to_vec()
        }
    }

    pub fn blit_to(&self, dc: HDC) {
        unsafe {
            let _ = GdiFlush();
            let _ = BitBlt(dc, 0, 0, self.w, self.h, Some(self.dc), 0, 0, SRCCOPY);
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

// What there was no room for, for the tests.
#[cfg(test)]
thread_local!(pub static CUT: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) });

// Every text drawn, for the tests.
#[cfg(test)]
thread_local!(pub static DRAWN: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) });

/// The font for NimbleBar's own words, in the language it speaks.
pub fn text_font(px_height: i32, weight: i32) -> HFONT {
    font(px_height, weight, crate::lang::font())
}

pub fn font(px_height: i32, weight: i32, face: &str) -> HFONT {
    let f = wide(face);
    unsafe {
        CreateFontW(
            -px_height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            PCWSTR(f.as_ptr()),
        )
    }
}

/// The font for Windows' system glyphs: Segoe Fluent Icons on Windows 11,
/// Segoe MDL2 Assets (mostly the same code points) where it's missing, as
/// on Windows 10.
pub fn glyph_family() -> &'static str {
    static FAMILY: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    FAMILY.get_or_init(|| {
        let has = |name: &str| unsafe {
            let dc = CreateCompatibleDC(None);
            let f = font(16, 400, name);
            let old = SelectObject(dc, f.into());
            let mut buf = [0u16; 64];
            let n = GetTextFaceW(dc, Some(&mut buf));
            SelectObject(dc, old);
            let _ = DeleteObject(f.into());
            let _ = DeleteDC(dc);
            String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize]).eq_ignore_ascii_case(name)
        };
        if has("Segoe Fluent Icons") {
            "Segoe Fluent Icons"
        } else {
            "Segoe MDL2 Assets"
        }
    })
}

/// Register the built-in Material Design Icons font for this process only
/// (no install, invisible to other apps). Call once, before creating fonts
/// with [`crate::mdi::FAMILY`].
pub fn load_mdi_font() -> bool {
    static FONT: &[u8] = include_bytes!("../../assets/mdi/materialdesignicons-subset.ttf");
    let mut count = 0u32;
    // Windows writes the number of fonts into `count`, though the binding
    // declares the pointer const: hence a pointer made for writing.
    let h = unsafe {
        AddFontMemResourceEx(FONT.as_ptr() as *const c_void, FONT.len() as u32, None, std::ptr::addr_of_mut!(count))
    };
    !h.is_invalid() && count > 0
}

pub fn delete_font(f: HFONT) {
    if !f.is_invalid() {
        unsafe {
            let _ = DeleteObject(f.into());
        }
    }
}
