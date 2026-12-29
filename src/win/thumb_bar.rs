//! The buttons an app has for its window's preview, with their pictures made
//! ready to draw (`crate::thumb_buttons` has the form they arrive in).

use crate::thumb_buttons::{apply, image_list, Button, Picture, Said};
use windows::Win32::UI::Controls::{ImageList_Destroy, ImageList_GetIcon, ImageList_Read, HIMAGELIST, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::HICON;

/// One window's. What it holds is freed with it.
#[derive(Default)]
pub struct ThumbBar {
    buttons: Vec<Button>,
    images: HIMAGELIST,
    /// The picture of each button, in their order.
    icons: Vec<HICON>,
}

impl ThumbBar {
    pub fn is_empty(&self) -> bool {
        self.buttons.is_empty() && self.images.is_invalid()
    }

    /// The buttons to show, with their pictures.
    pub fn shown(&self) -> impl Iterator<Item = (&Button, HICON)> {
        self.buttons.iter().zip(self.icons.iter().copied()).filter(|(b, _)| !b.hidden())
    }

    /// The app's buttons, or changes to them. Icons in `said` are now this
    /// one's to destroy.
    pub fn say(&mut self, said: Vec<Said>, new_set: bool) {
        self.drop_made();
        for i in apply(&mut self.buttons, said, new_set) {
            super::icons::destroy(HICON(i as *mut _));
        }
        self.make();
    }

    /// The pictures the buttons take theirs from.
    pub fn set_images(&mut self, bytes: &[u8]) {
        let read = image_list(bytes).and_then(|b| unsafe {
            let from = SHCreateMemStream(Some(b))?;
            Some(ImageList_Read(&from)).filter(|l| !l.is_invalid())
        });
        let Some(images) = read else { return };
        self.drop_made();
        self.drop_images(images);
        self.make();
    }

    fn make(&mut self) {
        let images = self.images;
        let icon = |b: &Button| match b.picture {
            Some(Picture::Own(i)) => HICON(i as *mut _),
            Some(Picture::Listed(n)) if !images.is_invalid() => unsafe {
                ImageList_GetIcon(images, n as i32, ILD_TRANSPARENT)
            },
            _ => HICON::default(),
        };
        self.icons = self.buttons.iter().map(icon).collect();
    }

    /// Destroy the icons made from the list. An app's own stay its button's.
    fn drop_made(&mut self) {
        for (b, i) in self.buttons.iter().zip(self.icons.drain(..)) {
            if matches!(b.picture, Some(Picture::Listed(_))) {
                super::icons::destroy(i);
            }
        }
    }

    fn drop_images(&mut self, new: HIMAGELIST) {
        let old = std::mem::replace(&mut self.images, new);
        if !old.is_invalid() {
            unsafe {
                let _ = ImageList_Destroy(Some(old));
            }
        }
    }
}

impl Drop for ThumbBar {
    fn drop(&mut self) {
        self.drop_made();
        for i in apply(&mut self.buttons, Vec::new(), true) {
            super::icons::destroy(HICON(i as *mut _));
        }
        self.drop_images(HIMAGELIST::default());
    }
}
