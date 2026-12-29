//! Image files (.png, .ico, .jpg, .bmp, .gif, .webp) through the Windows
//! Imaging Component, for icons of the user's own. Loaded on a worker
//! and posted back, so the UI thread never waits on the disk.

use super::util::{post_box, settings_dir, wide, WM_APP_IMAGE};
use crate::icon_folder::fit;
use windows::core::PCWSTR;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};

/// The largest side kept in memory; bigger pictures are fitted inside it.
const MAX_SIDE: u32 = 512;

/// The largest side opened at all: beyond it is a mistake, not an icon.
const MAX_OPENED: u32 = 20_000;

/// Premultiplied BGRA pixels, top row first, and their size.
pub struct Image {
    pub px: Vec<u32>,
    pub w: usize,
    pub h: usize,
}

/// Load `path` on a new worker; the bar gets `(path, Option<Image>)` as
/// `WM_APP_IMAGE`.
pub fn load_async(path: String) {
    let _ = std::thread::Builder::new().name("image".into()).stack_size(256 * 1024).spawn(move || {
        let img = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            load(&path)
        };
        post_box(WM_APP_IMAGE, (path, img));
    });
}

impl Image {
    /// Fitted inside a `size` square, keeping its shape.
    pub fn square(&self, size: usize) -> Vec<u32> {
        let (w, h) = (self.w.max(1), self.h.max(1));
        let (dw, dh) = if w >= h { (size, (size * h / w).max(1)) } else { ((size * w / h).max(1), size) };
        let small = crate::resample::resize(&self.px, w, h, dw, dh);
        let mut sq = vec![0u32; size * size];
        let (ox, oy) = ((size - dw) / 2, (size - dh) / 2);
        for y in 0..dh {
            sq[(oy + y) * size + ox..(oy + y) * size + ox + dw].copy_from_slice(&small[y * dw..(y + 1) * dw]);
        }
        sq
    }
}

/// Load `paths` one after another on one worker, each only at `size`: the
/// settings window's thumbnails. `each` runs there for every picture, with
/// `None` for one that can't be opened.
pub fn thumbs(paths: Vec<String>, size: usize, each: impl Fn(String, Option<Vec<u32>>) + Send + 'static) {
    let _ = std::thread::Builder::new().name("thumbs".into()).stack_size(256 * 1024).spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        for p in paths {
            let px = unsafe { load(&p) }.map(|i| i.square(size));
            each(p, px);
        }
    });
}

/// Whether Windows can open `path` as a picture. For workers.
pub fn readable(path: &str) -> bool {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        load(path).is_some()
    }
}

/// The file's largest frame (an .ico holds several sizes), fitted inside
/// `MAX_SIDE`. A path that isn't whole starts from the settings folder.
unsafe fn load(path: &str) -> Option<Image> {
    let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
    let file = wide(&settings_dir().join(path).to_string_lossy());
    let decoder = factory
        .CreateDecoderFromFilename(PCWSTR(file.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
        .ok()?;
    let count = decoder.GetFrameCount().ok()?.min(32);
    let mut best: Option<(u32, IWICBitmapFrameDecode, u32, u32)> = None;
    for i in 0..count {
        let Ok(frame) = decoder.GetFrame(i) else { continue };
        let (mut fw, mut fh) = (0u32, 0u32);
        if frame.GetSize(&mut fw, &mut fh).is_err() || fw == 0 || fh == 0 || fw > MAX_OPENED || fh > MAX_OPENED {
            continue;
        }
        if best.as_ref().map(|b| fw * fh > b.0).unwrap_or(true) {
            best = Some((fw * fh, frame, fw, fh));
        }
    }
    let (_, frame, fw, fh) = best?;
    let (w, h) = fit(fw, fh, MAX_SIDE);
    // Converted first, then scaled: the edges of see-through pictures stay
    // clean only when the colours are premultiplied before they're mixed.
    let conv = factory.CreateFormatConverter().ok()?;
    conv.Initialize(
        &frame,
        &GUID_WICPixelFormat32bppPBGRA,
        WICBitmapDitherTypeNone,
        None,
        0.0,
        WICBitmapPaletteTypeCustom,
    )
    .ok()?;
    let stride = w * 4;
    let mut bytes = vec![0u8; (stride * h) as usize];
    if (w, h) == (fw, fh) {
        conv.CopyPixels(std::ptr::null(), stride, &mut bytes).ok()?;
    } else {
        let small = factory.CreateBitmapScaler().ok()?;
        small.Initialize(&conv, w, h, WICBitmapInterpolationModeFant).ok()?;
        small.CopyPixels(std::ptr::null(), stride, &mut bytes).ok()?;
    }
    let px = bytes.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    Some(Image { px, w: w as usize, h: h as usize })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_big_picture_is_fitted_and_a_text_file_refused() {
        let dir = std::env::temp_dir().join(format!("nimblebar-image-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (big, text) = (dir.join("big.png"), dir.join("text.png"));
        let red = vec![0xFFFF_0000u32; 1500 * 750];
        std::fs::write(&big, crate::png::encode_argb(1500, 750, &red)).unwrap();
        std::fs::write(&text, "not a picture").unwrap();
        let img = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            load(&big.to_string_lossy())
        };
        let refused = !readable(&text.to_string_lossy());
        std::fs::remove_dir_all(&dir).unwrap();
        let img = img.expect("a 1500 by 750 PNG opens");
        assert_eq!((img.w, img.h, img.px.len()), (512, 256, 512 * 256));
        assert_eq!(img.px[512 * 128 + 256], 0xFFFF_0000);
        assert!(refused);
    }
}
