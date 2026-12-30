//! NimbleBar: a replacement for the Windows 11 taskbar.
//!
//! The modules at the top level hold logic that doesn't touch Win32, so it can
//! be tested without a desktop. Everything that talks to Windows lives under
//! [`win`].

#[macro_use]
pub mod lang;

pub mod airpods;
pub mod app_dims;
pub mod autohide;
pub mod backup;
pub mod battery;
pub mod calendar;
pub mod clock;
pub mod config;
pub mod dead_zone;
pub mod devices;
pub mod edge;
pub mod entity_pick;
pub mod files;
pub mod grouping;
pub mod ha;
pub mod ha_client;
pub mod hue;
pub mod hue_client;
pub mod icon_folder;
pub mod icon_maker;
pub mod identity;
pub mod jump_list;
pub mod light_memory;
pub mod live_icon;
pub mod log;
pub mod mdi;
pub mod menu_items;
pub mod net;
pub mod net_error;
pub mod night_light;
pub mod order;
pub mod outputs;
pub mod overflow;
pub mod palettes;
pub mod parts;
pub mod pin_sets;
pub mod pin_sync;
pub mod placement;
pub mod png;
pub mod power;
pub mod progress;
pub mod razer;
pub mod resample;
pub mod rescue;
pub mod reset;
pub mod search;
pub mod settings_search;
pub mod slider;
pub mod smart;
pub mod theme;
pub mod thumb_buttons;
pub mod tray_layout;
pub mod tray_proto;
pub mod update;
pub mod versions;
pub mod wifi;
pub mod windows_tray;
pub mod ws;
pub mod zip;

#[cfg(windows)]
pub mod win;
