//! Crisp icons on high-DPI screens.
//!
//! Two parts:
//! - [`sys_icon`] fetches an icon from the shell's image lists at the
//!   smallest stock size that is at least the size wanted (32, 48 or 256 px),
//!   so the bar scales *down*, never up. Used on the shell worker thread.
//! - [`draw`] draws any `HICON` at an exact pixel size with a proper
//!   resampling filter ([`crate::resample`]) instead of `DrawIconEx`'s
//!   nearest-neighbour stretch. Results are cached per (icon, size) until
//!   that icon changes ([`refreshed`]) or is destroyed ([`destroy`]): scaling
//!   them all again at every layout kept a core a third busy.

use super::surface::Surface;
use super::util::wide;
use crate::resample;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use windows::core::PCWSTR;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// (icon handle, size) → the icon scaled to that size, or `None` for one
/// that couldn't be read.
type Scaled = HashMap<(isize, i32), Option<Rc<Vec<u32>>>>;

thread_local! {
    static CACHE: RefCell<Scaled> = RefCell::new(HashMap::new());
}

/// More than the bar and its panels show at once; past it (the Start menu's
/// app list, a size slider being dragged) the next layout starts over.
const CACHE_MAX: usize = 150;

thread_local! {
    /// What each window's icon looked like when last asked for.
    static LOOKS: RefCell<HashMap<isize, u64>> = RefCell::new(HashMap::new());
}

pub fn clear_cache() {
    CACHE.with(|c| c.borrow_mut().clear());
    GLYPHS.with(|c| c.borrow_mut().clear());
    LOOKS.with(|c| c.borrow_mut().clear());
}

/// Keep the caches from growing without end.
pub fn trim_cache() {
    let n =
        CACHE.with(|c| c.borrow().len()).max(GLYPHS.with(|c| c.borrow().len())).max(LOOKS.with(|c| c.borrow().len()));
    if n > CACHE_MAX {
        clear_cache();
    }
}

fn forget(icon: isize) {
    CACHE.with(|c| c.borrow_mut().retain(|k, _| k.0 != icon));
}

/// Destroy an icon the bar owns. Every icon that may have been drawn goes
/// through here: Windows can give its handle to the next icon made.
pub fn destroy(icon: HICON) {
    if icon.is_invalid() {
        return;
    }
    forget(icon.0 as isize);
    LOOKS.with(|c| c.borrow_mut().remove(&(icon.0 as isize)));
    unsafe {
        let _ = DestroyIcon(icon);
    }
}

/// A window showing `old` now says its icon is `new`. Does that look any
/// different? Told by the picture: an app can redraw an icon and keep its
/// handle, or (Chromium apps) hand out new handles for the same picture many
/// times a minute. The same picture keeps its scaled pixels.
pub fn refreshed(old: HICON, new: HICON) -> bool {
    let (from, to) = (old.0 as isize, new.0 as isize);
    // Unreadable, or gone already: what's cached is the best there is.
    let Some((px, w, h)) = icon_pixels(new) else { return from != to };
    // FNV-1a over whole pixels.
    let look = px.iter().fold(0xcbf2_9ce4_8422_2325u64 ^ ((w as u64) << 32 | h as u64), |a, p| {
        (a ^ *p as u64).wrapping_mul(0x100_0000_01b3)
    });
    let known = LOOKS.with(|c| {
        let mut c = c.borrow_mut();
        let known = c.remove(&from);
        c.insert(to, look);
        known
    });
    if known != Some(look) {
        forget(to);
        return true;
    }
    if from != to {
        forget(to);
        CACHE.with(|c| {
            let mut c = c.borrow_mut();
            let sizes: Vec<i32> = c.keys().filter(|k| k.0 == from).map(|k| k.1).collect();
            for size in sizes {
                if let Some(px) = c.remove(&(from, size)) {
                    c.insert((to, size), px);
                }
            }
        });
    }
    false
}

type GlyphKey = (String, &'static str, i32, u32, usize);
/// A glyph's pixels and the side of their square.
type Glyph = Rc<(Vec<u32>, i32)>;

thread_local! {
    /// Supersampled glyphs: (text, font, size, colour, grow) → pixels and side.
    static GLYPHS: RefCell<HashMap<GlyphKey, Glyph>> = RefCell::new(HashMap::new());
}

/// Draw a font glyph centred in `r`, smoothed in both directions and with
/// strokes grown by `grow` quarter-pixels (see
/// [`crate::resample::glyph_from_mask`]). For the bar's system icons.
pub fn crisp_glyph(
    s: &mut Surface,
    face: &'static str,
    text: &str,
    size: i32,
    r: RECT,
    color: crate::theme::Rgb,
    grow: usize,
) {
    const SS: i32 = 4;
    let rgb = (color.0 as u32) << 16 | (color.1 as u32) << 8 | color.2 as u32;
    let key = (text.to_string(), face, size, rgb, grow);
    let made = GLYPHS.with(|c| c.borrow().get(&key).cloned()).or_else(|| {
        let side = size * 3 / 2;
        let big = Surface::new(side * SS, side * SS)?;
        big.fill(RECT { left: 0, top: 0, right: big.w, bottom: big.h }, crate::theme::Rgb(0, 0, 0));
        let f = super::surface::font(size * SS, 400, face);
        big.text_centered(
            f,
            RECT { left: 0, top: 0, right: big.w, bottom: big.h },
            text,
            crate::theme::Rgb(255, 255, 255),
        );
        let mask: Vec<u8> =
            big.pixels().iter().map(|p| ((p >> 16) & 0xFF).max((p >> 8) & 0xFF).max(p & 0xFF) as u8).collect();
        unsafe {
            let _ = DeleteObject(f.into());
        }
        let px = crate::resample::glyph_from_mask(&mask, big.w as usize, big.h as usize, SS as usize, grow, rgb);
        let made = Rc::new((px, side));
        GLYPHS.with(|c| c.borrow_mut().insert(key, made.clone()));
        Some(made)
    });
    if let Some(g) = made {
        let side = g.1;
        let x = r.left + (r.right - r.left - side) / 2;
        let y = r.top + (r.bottom - r.top - side) / 2;
        s.blend(&g.0, x, y, side, side);
    }
}

/// The icon's pixels as straight-alpha BGRA, top row first, with its size.
fn icon_pixels(icon: HICON) -> Option<(Vec<u32>, usize, usize)> {
    unsafe {
        let mut ii = ICONINFO::default();
        GetIconInfo(icon, &mut ii).ok()?;
        let cleanup = |ii: &ICONINFO| {
            if !ii.hbmColor.is_invalid() {
                let _ = DeleteObject(ii.hbmColor.into());
            }
            if !ii.hbmMask.is_invalid() {
                let _ = DeleteObject(ii.hbmMask.into());
            }
        };
        let read = |bmp: HBITMAP, w: i32, h: i32| -> Option<Vec<u32>> {
            let dc = CreateCompatibleDC(None);
            let mut bi = BITMAPINFO {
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
            let mut buf = vec![0u32; (w * h) as usize];
            let n = GetDIBits(dc, bmp, 0, h as u32, Some(buf.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
            let _ = DeleteDC(dc);
            (n == h).then_some(buf)
        };
        let mut bm = BITMAP::default();
        let src = if !ii.hbmColor.is_invalid() { ii.hbmColor } else { ii.hbmMask };
        if GetObjectW(src.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _)) == 0 {
            cleanup(&ii);
            return None;
        }
        let w = bm.bmWidth;
        // A monochrome icon's mask holds the AND mask on top of the XOR image.
        let h = if ii.hbmColor.is_invalid() { bm.bmHeight / 2 } else { bm.bmHeight };
        if w <= 0 || h <= 0 || ii.hbmColor.is_invalid() {
            cleanup(&ii);
            return None;
        }
        let Some(mut px) = read(ii.hbmColor, w, h) else {
            cleanup(&ii);
            return None;
        };
        if px.iter().all(|p| p >> 24 == 0) {
            // No alpha channel: take transparency from the mask.
            if let Some(mask) = read(ii.hbmMask, w, h) {
                for (p, m) in px.iter_mut().zip(mask) {
                    *p = (*p & 0x00FF_FFFF) | if m & 0x00FF_FFFF == 0 { 0xFF00_0000 } else { 0 };
                }
            } else {
                for p in px.iter_mut() {
                    *p |= 0xFF00_0000;
                }
            }
        }
        cleanup(&ii);
        Some((px, w as usize, h as usize))
    }
}

fn scaled(icon: HICON, size: i32) -> Option<Rc<Vec<u32>>> {
    let key = (icon.0 as isize, size);
    if let Some(hit) = CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return hit;
    }
    let made = icon_pixels(icon).map(|(mut px, w, h)| {
        resample::premultiply(&mut px);
        Rc::new(resample::resize(&px, w, h, size as usize, size as usize))
    });
    CACHE.with(|c| c.borrow_mut().insert(key, made.clone()));
    made
}

thread_local! {
    /// Custom tray icon files: `None` while loading or if unreadable.
    static IMAGES: RefCell<HashMap<String, Option<Rc<super::image::Image>>>> = RefCell::new(HashMap::new());
}

pub fn image_loaded(path: String, img: Option<super::image::Image>) {
    IMAGES.with(|m| m.borrow_mut().insert(path, img.map(Rc::new)));
    // Images are cached by address, which the next one may get.
    clear_cache();
}

/// A custom image's pixels at `size`, loading it the first time it's asked
/// for (the app's own icon shows until then, or if the file can't be read).
fn custom_scaled(path: &str, size: i32) -> Option<Rc<Vec<u32>>> {
    let img = IMAGES.with(|m| {
        let mut m = m.borrow_mut();
        match m.get(path) {
            Some(i) => i.clone(),
            None => {
                m.insert(path.to_string(), None);
                super::image::load_async(path.to_string());
                None
            }
        }
    })?;
    // Cached with the HICON-scaled pixels, keyed by the image's address.
    let key = (Rc::as_ptr(&img) as isize, size);
    if let Some(hit) = CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return hit;
    }
    let made = Some(Rc::new(img.square(size as usize)));
    CACHE.with(|c| c.borrow_mut().insert(key, made.clone()));
    made
}

/// The pictures in the `icons` folder changed: read them again when next
/// drawn, since a file may have been replaced under the same name.
pub fn forget_images() {
    IMAGES.with(|m| m.borrow_mut().clear());
    clear_cache();
}

/// A picture file at `size`, darkened by `dim` percent. False (and nothing
/// drawn) while it loads or if it can't be read.
pub fn draw_picture(s: &Surface, path: &str, dim: u8, x: i32, y: i32, size: i32) -> bool {
    let Some(px) = (size > 0).then(|| custom_scaled(path, size)).flatten() else { return false };
    unsafe {
        let _ = GdiFlush();
    }
    if dim > 0 {
        s.blend(&resample::darken(&px, dim), x, y, size, size);
    } else {
        s.blend(&px, x, y, size, size);
    }
    true
}

/// A tray icon: the user's own image if they picked one, else the app's,
/// darkened by `dim` percent.
pub fn draw_tray(s: &Surface, icon: HICON, custom: Option<&str>, dim: u8, x: i32, y: i32, size: i32) {
    if size <= 0 {
        return;
    }
    let px = custom
        .and_then(|p| custom_scaled(p, size))
        .or_else(|| (!icon.is_invalid()).then(|| scaled(icon, size)).flatten());
    match px {
        Some(px) if dim > 0 => {
            unsafe {
                let _ = GdiFlush();
            }
            let dimmed = resample::darken(&px, dim);
            s.blend(&dimmed, x, y, size, size);
        }
        Some(px) => {
            unsafe {
                let _ = GdiFlush();
            }
            s.blend(&px, x, y, size, size);
        }
        None => draw(s, icon, x, y, size),
    }
}

/// Draw `icon` at exactly `size`×`size` with its top-left at `(x, y)`.
pub fn draw(s: &Surface, icon: HICON, x: i32, y: i32, size: i32) {
    if icon.is_invalid() || size <= 0 {
        return;
    }
    match scaled(icon, size) {
        Some(px) => {
            unsafe {
                let _ = GdiFlush();
            }
            s.blend(&px, x, y, size, size);
        }
        None => s.icon(icon, x, y, size),
    }
}

/// An icon for a file, folder, shortcut or `shell:` path (such as
/// `shell:AppsFolder\<AUMID>`), at least `px` pixels square. The caller owns
/// the returned icon. 0 if the shell has none.
pub fn sys_icon(spec: &str, px: i32) -> isize {
    let list = match px {
        ..=32 => SHIL_LARGE,
        33..=48 => SHIL_EXTRALARGE,
        _ => SHIL_JUMBO,
    };
    let w = wide(spec);
    let mut sfi = SHFILEINFOW::default();
    unsafe {
        let r = if spec.to_lowercase().starts_with("shell:") {
            let mut pidl: *mut Common::ITEMIDLIST = std::ptr::null_mut();
            if SHParseDisplayName(PCWSTR(w.as_ptr()), None, &mut pidl, 0, None).is_err() || pidl.is_null() {
                return 0;
            }
            let r = SHGetFileInfoW(
                PCWSTR(pidl as *const u16),
                Default::default(),
                Some(&mut sfi),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_PIDL | SHGFI_SYSICONINDEX,
            );
            CoTaskMemFree(Some(pidl as *const _));
            r
        } else {
            SHGetFileInfoW(
                PCWSTR(w.as_ptr()),
                Default::default(),
                Some(&mut sfi),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_SYSICONINDEX,
            )
        };
        if r == 0 {
            return 0;
        }
        let Ok(il) = SHGetImageList::<IImageList>(list as i32) else { return 0 };
        il.GetIcon(sfi.iIcon, ILD_TRANSPARENT.0).map(|h| h.0 as isize).unwrap_or(0)
    }
}

/// An icon from a `path,index` resource string (as in a window's
/// `RelaunchIconResource`, which Chrome sets to each profile's own badged
/// icon), extracted at exactly `px` pixels. The caller owns it. 0 if none.
pub fn resource_icon(resource: &str, px: i32) -> isize {
    let (path, index) = crate::identity::split_icon_resource(resource);
    let path = path.as_str();
    let mut buf = [0u16; 260];
    for (d, s) in buf.iter_mut().zip(path.encode_utf16().take(259)) {
        *d = s;
    }
    let mut out = [HICON::default()];
    let n = unsafe { PrivateExtractIconsW(&buf, index, px, px, Some(&mut out), None, 0) };
    if n >= 1 && n != u32::MAX && !out[0].is_invalid() {
        return out[0].0 as isize;
    }
    sys_icon(path, px)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icon(colour: u8) -> HICON {
        let (and, xor) = (vec![0u8; 16 * 16 / 8], vec![colour; 16 * 16 * 4]);
        unsafe { CreateIcon(None, 16, 16, 1, 32, and.as_ptr(), xor.as_ptr()) }.unwrap()
    }

    #[test]
    fn same_picture_keeps_its_scaled_pixels() {
        clear_cache();
        let (a, b) = (icon(200), icon(200));
        assert!(refreshed(HICON::default(), a), "first seen");
        let first = scaled(a, 24).unwrap();
        assert!(!refreshed(a, a));
        trim_cache();
        assert!(Rc::ptr_eq(&first, &scaled(a, 24).unwrap()), "a layout keeps it");
        assert!(!refreshed(a, b), "a new handle for the same picture");
        assert!(Rc::ptr_eq(&first, &scaled(b, 24).unwrap()), "not scaled again");
        destroy(a);
        destroy(b);
    }

    #[test]
    fn a_changed_or_destroyed_icon_is_scaled_again() {
        clear_cache();
        let (a, b) = (icon(200), icon(90));
        refreshed(HICON::default(), a);
        let first = scaled(a, 24).unwrap();
        assert!(refreshed(a, b), "another picture");
        assert_ne!(first, scaled(b, 24).unwrap());
        // As if the app had redrawn it under the same handle.
        LOOKS.with(|c| c.borrow_mut().insert(b.0 as isize, 1));
        assert!(refreshed(b, b));
        assert!(!CACHE.with(|c| c.borrow().contains_key(&(b.0 as isize, 24))));
        scaled(b, 24);
        destroy(b);
        assert!(!CACHE.with(|c| c.borrow().contains_key(&(b.0 as isize, 24))), "the next icon may get this handle");
        assert!(!refreshed(b, b), "gone: nothing newer to show");
        destroy(a);
    }
}
