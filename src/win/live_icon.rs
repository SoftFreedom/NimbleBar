//! Drawing live icons (`crate::live_icon`) at the size they're shown,
//! cached by their values so the bar only draws one again when a value
//! moves by a whole percent.

use crate::live_icon::{rings, share, LiveIcon, Style, Values};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

type Key = (String, usize, [i16; 4], Style);

thread_local! {
    static CACHE: RefCell<HashMap<Key, Rc<Vec<u32>>>> = RefCell::new(HashMap::new());
}

/// The icon's values now. `state` answers a value's name: today Home
/// Assistant's entity states; another source answers the
/// same way.
pub fn values(icon: &LiveIcon, state: &dyn Fn(&str) -> Option<String>) -> Values {
    let read = |e: &Option<String>| e.as_deref().and_then(state).and_then(|s| share(&s));
    Values {
        inner: read(&icon.inner),
        inner_elapsed: read(&icon.inner_elapsed),
        outer: read(&icon.outer),
        outer_elapsed: read(&icon.outer_elapsed),
    }
}

/// The icon drawn at `size`, premultiplied, ready to blend.
pub fn pixels(icon: &LiveIcon, v: &Values, size: usize, style: &Style) -> Rc<Vec<u32>> {
    // By its whole line, so a colour changed in settings draws anew.
    let key = (icon.line(), size, v.key(), *style);
    if let Some(hit) = CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return hit;
    }
    // The letter is drawn larger and scaled down with the rings, so it's as
    // smooth as they are at tray sizes.
    // Large ones (the settings preview) need less: twice is smooth there.
    let big = if size >= 48 { size * 2 } else { (size * 4).max(64) };
    let room = crate::live_icon::letter_room(big as f64);
    let letter = super::icon_maker::letter_coverage(&icon.letter, big, room / big as f64 * 0.95, room);
    let px = rings(big, icon, v, &letter, style);
    let small = crate::resample::resize(&crate::icon_maker::premultiply(&px), big, big, size, size);
    let rc = Rc::new(small);
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        // Old values are no use once they've moved on.
        if c.len() > 64 {
            c.clear();
        }
        c.insert(key, rc.clone());
    });
    rc
}
