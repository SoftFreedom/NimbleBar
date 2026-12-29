//! Drawing the icons described in `crate::icon_maker` into pixels and a PNG.
//!
//! Letters are drawn with GDI. An emoji needs colour, which GDI doesn't draw,
//! so it goes through Direct2D and DirectWrite with colour fonts on. Both are
//! loaded by hand only when an emoji icon is made, so NimbleBar doesn't map
//! them at startup (the memory budget, CONTRIBUTING.md).

use super::surface::{delete_font, font, Surface};
use super::util::{settings_dir, wide};
use crate::icon_maker::{compose, Shape, Spec};
use windows::core::{Interface, GUID, HRESULT, PCWSTR};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::GdiFlush;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

/// Pixels each icon is drawn at; the tray scales it down.
pub const SIZE: usize = 96;

/// The icon as straight-alpha `0xAARRGGBB`, `size`×`size`.
pub fn render(spec: &Spec, size: usize) -> Vec<u32> {
    if spec.is_emoji() {
        let layer = emoji_layer(spec, size).unwrap_or_default();
        compose(size, spec, &[], spec.ink(), &layer)
    } else {
        let ink = letters(spec, size);
        compose(size, spec, &ink, spec.ink(), &[])
    }
}

/// How wide the letters may be, as a share of the icon.
fn room(shape: Shape) -> f64 {
    match shape {
        Shape::Circle => 0.74,
        Shape::Square => 0.8,
        Shape::None => 0.96,
    }
}

/// `text`'s coverage, centred in a `size` square, at most `share` of it
/// tall and `room` pixels wide (live icons' letter).
pub fn letter_coverage(text: &str, size: usize, share: f64, room: f64) -> Vec<u8> {
    let text = text.trim();
    if text.is_empty() {
        return Vec::new();
    }
    let Some(s) = Surface::new(size as i32, size as i32) else { return Vec::new() };
    s.fill(RECT { left: 0, top: 0, right: size as i32, bottom: size as i32 }, crate::theme::Rgb(0, 0, 0));
    let face = "Segoe UI Semibold";
    let mut h = ((size as f64 * share).round() as i32).max(6);
    let mut f = font(h, 600, face);
    let (w, _) = s.text_size(f, text);
    if w as f64 > room && w > 0 {
        delete_font(f);
        h = ((h as f64 * room / w as f64) as i32).max(6);
        f = font(h, 600, face);
    }
    s.text_centered(
        f,
        RECT { left: 0, top: 0, right: size as i32, bottom: size as i32 },
        text,
        crate::theme::Rgb(255, 255, 255),
    );
    delete_font(f);
    unsafe {
        let _ = GdiFlush();
    }
    s.pixels().iter().map(|p| ((((p >> 16) & 0xFF) + ((p >> 8) & 0xFF) + (p & 0xFF)) / 3) as u8).collect()
}

/// The letters' coverage: white text drawn on black, read back.
fn letters(spec: &Spec, size: usize) -> Vec<u8> {
    let text = spec.text.trim();
    if text.is_empty() {
        return Vec::new();
    }
    let Some(s) = Surface::new(size as i32, size as i32) else { return Vec::new() };
    let black = crate::theme::Rgb(0, 0, 0);
    let white = crate::theme::Rgb(255, 255, 255);
    s.fill(RECT { left: 0, top: 0, right: size as i32, bottom: size as i32 }, black);
    let n = text.chars().count();
    let share = match n {
        1 => 0.62,
        2 => 0.52,
        3 => 0.42,
        _ => 0.34,
    };
    let share = if spec.shape == Shape::None { share * 1.25 } else { share };
    let mut h = (size as f64 * share).round() as i32;
    let face = "Segoe UI Semibold";
    let mut f = font(h, 600, face);
    let (w, _) = s.text_size(f, text);
    let max = (size as f64 * room(spec.shape)) as i32;
    if w > max && w > 0 {
        delete_font(f);
        h = (h as i64 * max as i64 / w as i64) as i32;
        f = font(h.max(6), 600, face);
    }
    s.text_centered(f, RECT { left: 0, top: 0, right: size as i32, bottom: size as i32 }, text, white);
    delete_font(f);
    unsafe {
        let _ = GdiFlush();
    }
    // ClearType draws each channel on its own; their average is coverage.
    s.pixels().iter().map(|p| ((((p >> 16) & 0xFF) + ((p >> 8) & 0xFF) + (p & 0xFF)) / 3) as u8).collect()
}

type D2dCreate = unsafe extern "system" fn(
    D2D1_FACTORY_TYPE,
    *const GUID,
    *const D2D1_FACTORY_OPTIONS,
    *mut *mut core::ffi::c_void,
) -> HRESULT;
type DwCreate = unsafe extern "system" fn(DWRITE_FACTORY_TYPE, *const GUID, *mut *mut core::ffi::c_void) -> HRESULT;

/// The emoji in colour, premultiplied `0xAARRGGBB`, through Direct2D.
fn emoji_layer(spec: &Spec, size: usize) -> Option<Vec<u32>> {
    let text: Vec<u16> = spec.text.trim().encode_utf16().collect();
    if text.is_empty() {
        return None;
    }
    unsafe {
        let d2d = LoadLibraryW(PCWSTR(wide("d2d1.dll").as_ptr())).ok()?;
        let dw = LoadLibraryW(PCWSTR(wide("dwrite.dll").as_ptr())).ok()?;
        // SAFETY: both are documented exports, and the types above repeat their
        // signatures. Each call succeeded before its pointer is used, and `from_raw`
        // takes over the one reference it returned.
        let make_d2d: D2dCreate = std::mem::transmute(GetProcAddress(d2d, windows::core::s!("D2D1CreateFactory"))?);
        let make_dw: DwCreate = std::mem::transmute(GetProcAddress(dw, windows::core::s!("DWriteCreateFactory"))?);
        let mut p = std::ptr::null_mut();
        make_d2d(D2D1_FACTORY_TYPE_SINGLE_THREADED, &ID2D1Factory::IID, std::ptr::null(), &mut p).ok().ok()?;
        let factory = ID2D1Factory::from_raw(p);
        let mut p = std::ptr::null_mut();
        make_dw(DWRITE_FACTORY_TYPE_SHARED, &IDWriteFactory::IID, &mut p).ok().ok()?;
        let dwf = IDWriteFactory::from_raw(p);

        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let rt = factory.CreateDCRenderTarget(&props).ok()?;
        let s = Surface::new(size as i32, size as i32)?;
        let rc = RECT { left: 0, top: 0, right: size as i32, bottom: size as i32 };
        rt.BindDC(s.dc, &rc).ok()?;
        // With a background the emoji sits inside the shape; alone, it fills
        // the icon.
        let em = if spec.shape == Shape::None { size as f32 * 0.8 } else { size as f32 * 0.56 };
        let format = dwf
            .CreateTextFormat(
                windows::core::w!("Segoe UI Emoji"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                em,
                windows::core::w!(""),
            )
            .ok()?;
        let _ = format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        let _ = format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let ink = spec.ink();
        let colour = D2D1_COLOR_F { r: ink.0 as f32 / 255.0, g: ink.1 as f32 / 255.0, b: ink.2 as f32 / 255.0, a: 1.0 };
        let brush = rt.CreateSolidColorBrush(&colour, None).ok()?;
        rt.BeginDraw();
        rt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
        let layout = D2D_RECT_F { left: 0.0, top: 0.0, right: size as f32, bottom: size as f32 };
        rt.DrawText(
            &text,
            &format,
            &layout,
            &brush,
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            DWRITE_MEASURING_MODE_NATURAL,
        );
        rt.EndDraw(None, None).ok()?;
        let _ = GdiFlush();
        Some(s.pixels())
    }
}

/// Draw `spec` and save it as a PNG (with its description beside it) in
/// the `tray-icons` folder in the settings folder; returns the PNG's
/// path from the settings folder, so that the folder can be moved.
/// Each save gets a new name, so a changed icon is never an old picture
/// held in the cache.
pub fn save(spec: &Spec, name: &str) -> std::io::Result<String> {
    const DIR: &str = "tray-icons";
    let dir = settings_dir().join(DIR);
    std::fs::create_dir_all(&dir)?;
    let slug: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).take(24).collect::<String>().to_lowercase();
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let file = format!("{}-{stamp}.png", if slug.is_empty() { "icon" } else { &slug });
    let path = dir.join(&file);
    let px = render(spec, SIZE);
    crate::files::write_atomic(&path, crate::png::encode_argb(SIZE as u32, SIZE as u32, &px))?;
    crate::files::write_atomic(path.with_extension("txt"), spec.format() + "\n")?;
    Ok(format!("{DIR}\\{file}"))
}

/// The description saved beside an icon made here, to open it again.
pub fn spec_of(png: &str) -> Option<Spec> {
    let text = std::fs::read_to_string(settings_dir().join(png).with_extension("txt")).ok()?;
    Spec::parse(text.lines().next()?)
}
