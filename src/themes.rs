//! Ready-made themes and built-in background pictures.

use crate::settings::ThemeMode;
use iced::widget::image::Handle;
use std::collections::HashMap;
use std::sync::OnceLock;

pub struct Preset {
    pub name: &'static str,
    pub mode: ThemeMode,
    pub accent: u32,
    /// Header and sidebar. `None` uses the window color.
    pub menu: Option<u32>,
    /// Main area and dialogs. `None` uses the light or dark default.
    pub window: Option<u32>,
    /// "builtin:<id>" or empty.
    pub background: &'static str,
}

pub const PRESETS: &[Preset] = &[
    Preset { name: "Classic gray", mode: ThemeMode::Light, accent: 0x1976D2, menu: Some(0x4B5058), window: Some(0xF1F2F4), background: "" },
    Preset { name: "Light", mode: ThemeMode::Light, accent: 0x2196F3, menu: None, window: None, background: "" },
    Preset { name: "Dark", mode: ThemeMode::Dark, accent: 0x42A5F5, menu: None, window: None, background: "" },
    Preset { name: "Black", mode: ThemeMode::Dark, accent: 0x29B6F6, menu: Some(0x000000), window: Some(0x0B0B0C), background: "" },
    Preset { name: "Slate", mode: ThemeMode::Dark, accent: 0x26A69A, menu: Some(0x222C31), window: Some(0x2C373D), background: "" },
    Preset { name: "Ocean", mode: ThemeMode::Light, accent: 0x0288D1, menu: Some(0x0D4A73), window: Some(0xF2F8FC), background: "builtin:ocean" },
    Preset { name: "Forest", mode: ThemeMode::Light, accent: 0x2E7D32, menu: Some(0x1E4D2B), window: Some(0xF3F7F1), background: "builtin:forest" },
    Preset { name: "Sunset", mode: ThemeMode::Light, accent: 0xE64A19, menu: Some(0x5A2A45), window: Some(0xFFF6F1), background: "builtin:sunset" },
    Preset { name: "Dunes", mode: ThemeMode::Light, accent: 0xA1673C, menu: Some(0x6B4A33), window: Some(0xFBF6EE), background: "builtin:dunes" },
    Preset { name: "Night sky", mode: ThemeMode::Dark, accent: 0x7C4DFF, menu: Some(0x0E1233), window: Some(0x161A3C), background: "builtin:night" },
    Preset { name: "Aurora", mode: ThemeMode::Dark, accent: 0x26C6A0, menu: Some(0x0A1A24), window: Some(0x12242F), background: "builtin:aurora" },
    Preset { name: "Lavender", mode: ThemeMode::Light, accent: 0x7E57C2, menu: Some(0x4A3585), window: Some(0xF6F3FB), background: "" },
    Preset { name: "Rose", mode: ThemeMode::Light, accent: 0xD81B60, menu: Some(0x7A1846), window: Some(0xFDF3F7), background: "" },
];

/// (id, name, full picture, small preview)
pub const BACKGROUNDS: &[(&str, &str, &[u8], &[u8])] = &[
    ("ocean", "Ocean", include_bytes!("../assets/backgrounds/ocean.jpg"), include_bytes!("../assets/backgrounds/thumbs/ocean.jpg")),
    ("forest", "Forest", include_bytes!("../assets/backgrounds/forest.jpg"), include_bytes!("../assets/backgrounds/thumbs/forest.jpg")),
    ("sunset", "Sunset", include_bytes!("../assets/backgrounds/sunset.jpg"), include_bytes!("../assets/backgrounds/thumbs/sunset.jpg")),
    ("dunes", "Dunes", include_bytes!("../assets/backgrounds/dunes.jpg"), include_bytes!("../assets/backgrounds/thumbs/dunes.jpg")),
    ("night", "Night sky", include_bytes!("../assets/backgrounds/night.jpg"), include_bytes!("../assets/backgrounds/thumbs/night.jpg")),
    ("aurora", "Aurora", include_bytes!("../assets/backgrounds/aurora.jpg"), include_bytes!("../assets/backgrounds/thumbs/aurora.jpg")),
];

fn builtin_handles() -> &'static HashMap<&'static str, Handle> {
    static H: OnceLock<HashMap<&'static str, Handle>> = OnceLock::new();
    H.get_or_init(|| BACKGROUNDS.iter().map(|(id, _, b, _)| (*id, Handle::from_bytes(b.to_vec()))).collect())
}

fn thumb_handles() -> &'static HashMap<&'static str, Handle> {
    static H: OnceLock<HashMap<&'static str, Handle>> = OnceLock::new();
    H.get_or_init(|| BACKGROUNDS.iter().map(|(id, _, _, t)| (*id, Handle::from_bytes(t.to_vec()))).collect())
}

/// A small preview, so Settings doesn't load every full-size picture.
pub fn thumb(id: &str) -> Option<Handle> {
    thumb_handles().get(id).cloned()
}

pub fn builtin(id: &str) -> Option<Handle> {
    builtin_handles().get(id).cloned()
}

/// The picture for a background setting, if it can be shown.
pub fn background(setting: &str) -> Option<Handle> {
    if setting.is_empty() {
        return None;
    }
    if let Some(id) = setting.strip_prefix("builtin:") {
        return builtin(id);
    }
    std::path::Path::new(setting).exists().then(|| Handle::from_path(setting))
}

/// Name shown for a background setting.
pub fn background_name(setting: &str) -> String {
    if let Some(id) = setting.strip_prefix("builtin:") {
        return BACKGROUNDS.iter().find(|b| b.0 == id).map(|b| crate::i18n::t(b.1).to_string()).unwrap_or_default();
    }
    std::path::Path::new(setting).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default()
}

pub fn find(name: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::style::{build_theme, luminance};

    fn contrast(a: iced::Color, b: iced::Color) -> f32 {
        let l = |c: iced::Color| {
            let u = |v: f32| (v * 255.0).round() as u32;
            luminance(u(c.r) << 16 | u(c.g) << 8 | u(c.b))
        };
        let (x, y) = (l(a), l(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn presets_are_readable_and_complete() {
        for p in PRESETS {
            if let Some(id) = p.background.strip_prefix("builtin:") {
                assert!(builtin(id).is_some() && thumb(id).is_some(), "{}: missing picture", p.name);
            }
            let dark = matches!(p.mode, ThemeMode::Dark);
            for base in [p.window, p.menu] {
                let t = build_theme(dark, p.accent, None, base);
                let pal = t.palette();
                assert!(contrast(pal.text, pal.background) >= 4.5, "{}: text hard to read", p.name);
            }
        }
        assert_eq!(background_name("builtin:night"), "Night sky");
        assert!(background("builtin:nope").is_none() && background("").is_none());
    }
}
