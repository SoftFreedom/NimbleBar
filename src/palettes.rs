//! The palettes. This file is their source: edit it to change a theme or to
//! add one. Each has an id (what the settings file stores), the name the
//! settings window shows, and the group it is listed under.
//!
//! "Solarized dark" is built on Solarized by Ethan Schoonover
//! (https://ethanschoonover.com/solarized/, MIT licence: the notice is in
//! licenses/THIRD-PARTY-NOTICES.md). Its background, text, accent and green are
//! Solarized's; its border, warning and error colours are not.

use crate::theme::{Rgb, Theme};

#[rustfmt::skip] // A table: one theme to four lines.
pub const THEMES: &[Theme] = &[
    Theme { id: "dark", name: n!("Dark~a colour theme"), group: "Dark", dark: true,
        bg: Rgb::hex(0x000000), elev: Rgb::hex(0x0A0A0C), border: Rgb::hex(0x1C1C22), fg: Rgb::hex(0xE6E6E6), fg_dim: Rgb::hex(0x8A8A92),
        accent: Rgb::hex(0x7C9BFF), on_accent: Rgb::hex(0x0E0E14), ok: Rgb::hex(0x46C46E), warn: Rgb::hex(0xE0B341), bad: Rgb::hex(0xFF6B6B) },
    Theme { id: "graphite", name: n!("Graphite~a colour theme"), group: "Dark", dark: true,
        bg: Rgb::hex(0x0B0D10), elev: Rgb::hex(0x14171C), border: Rgb::hex(0x262B33), fg: Rgb::hex(0xC6CAD1), fg_dim: Rgb::hex(0x8B909A),
        accent: Rgb::hex(0x8AA4D6), on_accent: Rgb::hex(0x0E0E14), ok: Rgb::hex(0x57C97F), warn: Rgb::hex(0xD7A63F), bad: Rgb::hex(0xF0666F) },
    Theme { id: "slate", name: n!("Slate~a colour theme"), group: "Dark", dark: true,
        bg: Rgb::hex(0x11141A), elev: Rgb::hex(0x191D25), border: Rgb::hex(0x2C323D), fg: Rgb::hex(0xB8BFC9), fg_dim: Rgb::hex(0x7D848F),
        accent: Rgb::hex(0x8FA3BF), on_accent: Rgb::hex(0x0E0E14), ok: Rgb::hex(0x63C98A), warn: Rgb::hex(0xD3A24A), bad: Rgb::hex(0xEE6B74) },
    Theme { id: "monolith", name: "Monolith", group: "Dark", dark: true,
        bg: Rgb::hex(0x000000), elev: Rgb::hex(0x0A0A0C), border: Rgb::hex(0x1C1C22), fg: Rgb::hex(0xCDD0D4), fg_dim: Rgb::hex(0x8A8A92),
        accent: Rgb::hex(0x9A9AA2), on_accent: Rgb::hex(0x0E0E14), ok: Rgb::hex(0x8FBF94), warn: Rgb::hex(0xC9B47A), bad: Rgb::hex(0xD68B8B) },
    Theme { id: "phosphor", name: "Phosphor", group: "Dark", dark: true,
        bg: Rgb::hex(0x000000), elev: Rgb::hex(0x060A06), border: Rgb::hex(0x182818), fg: Rgb::hex(0xA4D98C), fg_dim: Rgb::hex(0x4E8F39),
        accent: Rgb::hex(0xAAE390), on_accent: Rgb::hex(0x0E0E14), ok: Rgb::hex(0x7CC85F), warn: Rgb::hex(0xE0C46A), bad: Rgb::hex(0xFF7A6B) },
    Theme { id: "red", name: n!("Red~a colour theme"), group: "Dark", dark: true,
        bg: Rgb::hex(0x000000), elev: Rgb::hex(0x120708), border: Rgb::hex(0x33181B), fg: Rgb::hex(0xE6DCDD), fg_dim: Rgb::hex(0xA89093),
        accent: Rgb::hex(0xE05561), on_accent: Rgb::hex(0x0E0E14), ok: Rgb::hex(0x46C46E), warn: Rgb::hex(0xE8B34A), bad: Rgb::hex(0xFF7B84) },
    Theme { id: "green", name: n!("Green~a colour theme"), group: "Dark", dark: true,
        bg: Rgb::hex(0x000000), elev: Rgb::hex(0x06100A), border: Rgb::hex(0x16301F), fg: Rgb::hex(0xD9E5DC), fg_dim: Rgb::hex(0x8FA896),
        accent: Rgb::hex(0x46C46E), on_accent: Rgb::hex(0x0E0E14), ok: Rgb::hex(0x6FDD92), warn: Rgb::hex(0xE8B34A), bad: Rgb::hex(0xFF6B6B) },
    Theme { id: "nightpaper", name: n!("Night Paper~a colour theme"), group: "Warm dark", dark: true,
        bg: Rgb::hex(0x141009), elev: Rgb::hex(0x1D1810), border: Rgb::hex(0x332B1E), fg: Rgb::hex(0xD8C9B0), fg_dim: Rgb::hex(0x9A8D74),
        accent: Rgb::hex(0xC89F5A), on_accent: Rgb::hex(0x0E0E14), ok: Rgb::hex(0x8FC472), warn: Rgb::hex(0xE0B356), bad: Rgb::hex(0xE57A72) },
    Theme { id: "ember", name: n!("Ember~a colour theme"), group: "Warm dark", dark: true,
        bg: Rgb::hex(0x000000), elev: Rgb::hex(0x0D0906), border: Rgb::hex(0x2A2010), fg: Rgb::hex(0xE0AD6A), fg_dim: Rgb::hex(0x9A7848),
        accent: Rgb::hex(0xF0C583), on_accent: Rgb::hex(0x0E0E14), ok: Rgb::hex(0xA8B06A), warn: Rgb::hex(0xF0B453), bad: Rgb::hex(0xE8654A) },
    Theme { id: "light", name: n!("Light~a colour theme"), group: "Light", dark: false,
        bg: Rgb::hex(0xF7F7F5), elev: Rgb::hex(0xEFEFEC), border: Rgb::hex(0xDBDBD6), fg: Rgb::hex(0x1B1B1F), fg_dim: Rgb::hex(0x5B5B63),
        accent: Rgb::hex(0x3860FF), on_accent: Rgb::hex(0xFFFFFF), ok: Rgb::hex(0x2E7D32), warn: Rgb::hex(0xA56A00), bad: Rgb::hex(0xC62828) },
    Theme { id: "paper", name: n!("Paper~a colour theme"), group: "Light", dark: false,
        bg: Rgb::hex(0xF5F1E6), elev: Rgb::hex(0xEDE8DA), border: Rgb::hex(0xD5CDB8), fg: Rgb::hex(0x2B2620), fg_dim: Rgb::hex(0x6B6252),
        accent: Rgb::hex(0xA8631F), on_accent: Rgb::hex(0xFFFFFF), ok: Rgb::hex(0x3F6B2F), warn: Rgb::hex(0x96601A), bad: Rgb::hex(0xB3341F) },
    Theme { id: "fog", name: n!("Fog~a colour theme"), group: "Light", dark: false,
        bg: Rgb::hex(0xE9EAE8), elev: Rgb::hex(0xE0E1DF), border: Rgb::hex(0xC6C9C5), fg: Rgb::hex(0x2C2E30), fg_dim: Rgb::hex(0x5C6064),
        accent: Rgb::hex(0x3F6BD6), on_accent: Rgb::hex(0xFFFFFF), ok: Rgb::hex(0x2F6B45), warn: Rgb::hex(0x8A6412), bad: Rgb::hex(0xB32D2D) },
    Theme { id: "sepia", name: n!("Sepia~a colour theme"), group: "Light", dark: false,
        bg: Rgb::hex(0xF4ECD8), elev: Rgb::hex(0xECE1C8), border: Rgb::hex(0xD8C8A0), fg: Rgb::hex(0x3B2F1E), fg_dim: Rgb::hex(0x6B5A3E),
        accent: Rgb::hex(0xA8631F), on_accent: Rgb::hex(0xFFFFFF), ok: Rgb::hex(0x4A6B23), warn: Rgb::hex(0x8A5A12), bad: Rgb::hex(0xA3301C) },
    Theme { id: "highcontrast", name: n!("High contrast~a colour theme"), group: "Other", dark: true,
        bg: Rgb::hex(0x000000), elev: Rgb::hex(0x0D0D0D), border: Rgb::hex(0x2A2A2A), fg: Rgb::hex(0xFFFFFF), fg_dim: Rgb::hex(0xD0D0D0),
        accent: Rgb::hex(0xFFD400), on_accent: Rgb::hex(0x0E0E14), ok: Rgb::hex(0x00FF7F), warn: Rgb::hex(0xFFD400), bad: Rgb::hex(0xFF4D4D) },
    Theme { id: "solarized", name: n!("Solarized dark~a colour theme"), group: "Other", dark: true,
        bg: Rgb::hex(0x002B36), elev: Rgb::hex(0x073642), border: Rgb::hex(0x0E4D5E), fg: Rgb::hex(0xEEE8D5), fg_dim: Rgb::hex(0x93A1A1),
        accent: Rgb::hex(0xB58900), on_accent: Rgb::hex(0x0E0E14), ok: Rgb::hex(0x859900), warn: Rgb::hex(0xCB9A00), bad: Rgb::hex(0xE4655F) },
];
