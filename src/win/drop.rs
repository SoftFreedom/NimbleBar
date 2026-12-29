//! Dragging a file onto an app button brings that app's window forward, so
//! the file can be dropped into it, as on Windows' own taskbar
//! (`drag_to_app`). The bar and its trigger strip take part in
//! OLE drag and drop only to watch: they accept nothing. Over the trigger
//! strip a drag reveals the bar; resting 600 ms on an app button shows its
//! window. OLE calls these on the UI thread, outside any other work.

use super::util::hval;
use super::with_app;
use std::cell::Cell;
use windows::core::{implement, Ref, Result};
use windows::Win32::Foundation::{HWND, POINTL};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, OleInitialize, RegisterDragDrop, DROPEFFECT, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;

#[implement(IDropTarget)]
struct Watch {
    /// The app button under the drag and since when.
    over: Cell<Option<(usize, std::time::Instant)>>,
    done: Cell<bool>,
}

const REST_MS: u128 = 600;

impl Watch {
    fn moved(&self, pt: &POINTL, effect: *mut DROPEFFECT) {
        if !effect.is_null() {
            unsafe { *effect = DROPEFFECT_NONE };
        }
        let Some(Some(task)) = with_app(|a| a.drag_over(pt.x, pt.y)) else {
            self.over.set(None);
            self.done.set(false);
            return;
        };
        match self.over.get() {
            Some((i, since)) if i == task => {
                if !self.done.get() && since.elapsed().as_millis() >= REST_MS {
                    self.done.set(true);
                    with_app(|a| a.drag_show(task));
                }
            }
            _ => {
                self.over.set(Some((task, std::time::Instant::now())));
                self.done.set(false);
            }
        }
    }
}

impl IDropTarget_Impl for Watch_Impl {
    fn DragEnter(
        &self,
        _: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        self.moved(pt, effect);
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.moved(pt, effect);
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        self.over.set(None);
        self.done.set(false);
        with_app(|a| a.drag_left());
        Ok(())
    }
    fn Drop(&self, _: Ref<'_, IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        if !effect.is_null() {
            unsafe { *effect = DROPEFFECT_NONE };
        }
        self.over.set(None);
        with_app(|a| a.drag_left());
        Ok(())
    }
}

/// Watch drags over the bar and its trigger strip.
pub fn register(bar: HWND, trigger: HWND) {
    unsafe {
        let _ = OleInitialize(None);
    }
    for h in [bar, trigger] {
        let t: IDropTarget = Watch { over: Cell::new(None), done: Cell::new(false) }.into();
        if unsafe { RegisterDragDrop(h, &t) }.is_err() {
            with_app(|a| a.log.info(format!("drag and drop onto the bar isn't available (window {:#x})", hval(h))));
        }
    }
}
