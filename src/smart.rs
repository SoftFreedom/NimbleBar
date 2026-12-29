//! Smart home: one handle over the systems that are set up, so the bar's
//! buttons and sliders don't need to know which one an entity lives in.
//! An entity starting `hue.` goes to the Hue bridge; any
//! other to Home Assistant. Another system plugs in the same way: a client
//! that takes the same calls and reports Home Assistant-style updates, and
//! an entity prefix here.

use serde_json::Value;

#[derive(Clone, Default)]
pub struct Handle {
    pub ha: Option<crate::ha_client::Handle>,
    pub hue: Option<crate::hue_client::Handle>,
}

/// Which system an entity belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    HomeAssistant,
    Hue,
}

pub fn source(entity: &str) -> Source {
    if crate::hue::is_hue(entity) {
        Source::Hue
    } else {
        Source::HomeAssistant
    }
}

impl Handle {
    pub fn call(&self, entity: &str, service: &str, data: Option<Value>) {
        match source(entity) {
            Source::Hue => {
                if let Some(h) = &self.hue {
                    h.call(entity, service, data);
                }
            }
            Source::HomeAssistant => {
                if let Some(h) = &self.ha {
                    h.call(entity, service, data);
                }
            }
        }
    }

    /// From the clock tick: check Home Assistant's connection, read Hue's
    /// state again.
    pub fn ping(&self) {
        if let Some(h) = &self.ha {
            h.ping();
        }
        if let Some(h) = &self.hue {
            h.refresh();
        }
    }

    pub fn is_empty(&self) -> bool {
        self.ha.is_none() && self.hue.is_none()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn routing() {
        assert_eq!(super::source("hue.light.1"), super::Source::Hue);
        assert_eq!(super::source("light.living_room"), super::Source::HomeAssistant);
        assert!(super::Handle::default().is_empty());
    }
}
