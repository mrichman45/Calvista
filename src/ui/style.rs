use iced::widget::{button, container};
use iced::{border, Background, Border, Color, Shadow, Theme};

/// 17 hues x 10 shades = 170 colors.
const BASES: [u32; 17] = [
    0xF44336, 0xE91E63, 0x9C27B0, 0x673AB7, 0x3F51B5, 0x2196F3, 0x03A9F4, 0x00BCD4, 0x009688, 0x4CAF50,
    0x8BC34A, 0xCDDC39, 0xFFEB3B, 0xFFC107, 0xFF9800, 0xFF5722, 0x795548,
];
const SHADES: [f32; 10] = [0.80, 0.62, 0.45, 0.28, 0.13, 0.0, -0.15, -0.30, -0.45, -0.60];

pub fn palette_170() -> Vec<u32> {
    let mut out = Vec::with_capacity(170);
    for s in SHADES {
        for b in BASES {
            out.push(shade(b, s));
        }
    }
    out
}

fn shade(c: u32, amount: f32) -> u32 {
    let ch = |v: u32| -> u32 {
        let v = v as f32;
        let r = if amount >= 0.0 {
            v + (255.0 - v) * amount
        } else {
            v * (1.0 + amount)
        };
        r.round().clamp(0.0, 255.0) as u32
    };
    (ch(c >> 16 & 0xFF) << 16) | (ch(c >> 8 & 0xFF) << 8) | ch(c & 0xFF)
}

pub fn darker(c: u32) -> Color {
    rgb(shade(c, -0.35))
}

pub fn rgb(c: u32) -> Color {
    Color::from_rgb8((c >> 16 & 0xFF) as u8, (c >> 8 & 0xFF) as u8, (c & 0xFF) as u8)
}

pub fn rgba(c: u32, a: f32) -> Color {
    Color { a, ..rgb(c) }
}

pub fn luminance(c: u32) -> f32 {
    let f = |v: u32| {
        let v = v as f32 / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(c >> 16 & 0xFF) + 0.7152 * f(c >> 8 & 0xFF) + 0.0722 * f(c & 0xFF)
}

/// Black or white, whichever reads better on the given background.
pub fn on_color(c: u32) -> Color {
    if luminance(c) > 0.42 {
        Color::from_rgb8(0x1b, 0x1b, 0x1f)
    } else {
        Color::WHITE
    }
}

pub fn is_dark(theme: &Theme) -> bool {
    theme.extended_palette().is_dark
}

pub fn surface(theme: &Theme, alpha: f32) -> Color {
    let bg = theme.palette().background;
    Color { a: alpha, ..bg }
}

pub fn divider(theme: &Theme) -> Color {
    if is_dark(theme) {
        Color::from_rgba(1.0, 1.0, 1.0, 0.09)
    } else {
        Color::from_rgba(0.0, 0.0, 0.0, 0.09)
    }
}

/// Secondary text. Mixed as an opaque color: a see-through color would be
/// blended in linear light and come out much paler than intended.
pub fn muted(theme: &Theme) -> Color {
    let p = theme.palette();
    let (t, b) = (p.text, p.background);
    let k = 0.66;
    Color::from_rgb(t.r * k + b.r * (1.0 - k), t.g * k + b.g * (1.0 - k), t.b * k + b.b * (1.0 - k))
}

pub fn panel(alpha: f32) -> impl Fn(&Theme) -> container::Style {
    move |theme| container::Style {
        background: Some(Background::Color(surface(theme, alpha))),
        ..Default::default()
    }
}

pub fn card(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(theme.palette().background)),
        border: Border {
            radius: 12.0.into(),
            width: 1.0,
            color: divider(theme),
        },
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.35),
            offset: iced::Vector::new(0.0, 8.0),
            blur_radius: 28.0,
        },
        text_color: None,
    }
}

pub fn cell_drop(today: bool, selected: bool, other_month: bool, drop: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let mut st = cell(today, selected, other_month)(theme);
        if drop {
            let p = theme.palette().primary;
            st.background = Some(Background::Color(Color { a: 0.22, ..p }));
            st.border = Border { width: 2.0, color: p, radius: 4.0.into() };
        }
        st
    }
}

pub fn cell(today: bool, selected: bool, other_month: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let p = theme.palette();
        let mut bg = surface(theme, 0.0);
        if other_month {
            bg = if is_dark(theme) {
                Color::from_rgba(0.0, 0.0, 0.0, 0.18)
            } else {
                Color::from_rgba(0.0, 0.0, 0.0, 0.035)
            };
        }
        if selected {
            bg = Color { a: 0.12, ..p.primary };
        }
        container::Style {
            background: Some(Background::Color(bg)),
            border: Border {
                width: if today { 2.0 } else { 1.0 },
                color: if today { p.primary } else { divider(theme) },
                radius: 0.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn chip(color: u32, solid: bool, declined: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let (bg, fg) = if solid {
            let a = if declined { 0.45 } else if hover { 1.0 } else { 0.92 };
            (Some(Background::Color(rgba(color, a))), on_color(color))
        } else {
            (
                if hover {
                    Some(Background::Color(rgba(color, 0.18)))
                } else {
                    None
                },
                theme.palette().text,
            )
        };
        button::Style {
            background: bg,
            text_color: if declined { Color { a: 0.6, ..fg } } else { fg },
            border: border::rounded(4),
            shadow: Shadow::default(),
        }
    }
}

pub fn flat(theme: &Theme, status: button::Status) -> button::Style {
    let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: hover.then(|| Background::Color(divider(theme))),
        text_color: theme.palette().text,
        border: border::rounded(6),
        shadow: Shadow::default(),
    }
}

pub fn segment(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let p = theme.palette();
        let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: if active {
                Some(Background::Color(p.primary))
            } else if hover {
                Some(Background::Color(divider(theme)))
            } else {
                None
            },
            text_color: if active { Color::WHITE } else { p.text },
            border: border::rounded(6),
            shadow: Shadow::default(),
        }
    }
}

pub fn day_number(today: bool, selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let p = theme.palette();
        let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: if today {
                Some(Background::Color(p.primary))
            } else if selected || hover {
                Some(Background::Color(Color { a: 0.2, ..p.primary }))
            } else {
                None
            },
            text_color: if today { Color::WHITE } else { p.text },
            border: border::rounded(100),
            shadow: Shadow::default(),
        }
    }
}

pub fn swatch(color: u32, selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(rgb(color))),
            text_color: on_color(color),
            border: Border {
                radius: 4.0.into(),
                width: if selected || hover { 2.0 } else { 0.0 },
                color: theme.palette().text,
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn color_box(color: u32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(rgb(color))),
        border: border::rounded(3),
        ..Default::default()
    }
}

/// `base` replaces the default background; its brightness then decides
/// whether the theme is light or dark.
pub fn build_theme(dark: bool, accent: u32, text: Option<u32>, base: Option<u32>) -> Theme {
    let dark = base.map(|b| luminance(b) < 0.22).unwrap_or(dark);
    let light_fg = Color::from_rgb8(0xe8, 0xe8, 0xec);
    let dark_fg = Color::from_rgb8(0x1b, 0x1b, 0x1f);
    let (bg, fg) = if dark {
        (base.map(rgb).unwrap_or(Color::from_rgb8(0x1e, 0x1f, 0x24)), light_fg)
    } else {
        (base.map(rgb).unwrap_or(Color::from_rgb8(0xfb, 0xfb, 0xfd)), dark_fg)
    };
    // A custom text color is kept only if it can be read on this background.
    let text = text.filter(|t| {
        let (a, b) = (luminance(*t), base.map(luminance).unwrap_or(if dark { 0.015 } else { 0.96 }));
        (a.max(b) + 0.05) / (a.min(b) + 0.05) >= 3.0
    });
    let palette = iced::theme::Palette {
        background: bg,
        text: text.map(rgb).unwrap_or(fg),
        primary: rgb(accent),
        success: Color::from_rgb8(0x2e, 0x7d, 0x32),
        danger: Color::from_rgb8(0xd3, 0x2f, 0x2f),
    };
    Theme::custom(if dark { "Calvista Dark" } else { "Calvista Light" }.to_string(), palette)
}

/// Follows the desktop's light/dark preference (KDE Plasma or GNOME).
pub fn system_prefers_dark() -> bool {
    if let Some(cfg) = dirs::config_dir() {
        if let Ok(s) = std::fs::read_to_string(cfg.join("kdeglobals")) {
            for line in s.lines() {
                if let Some(v) = line.strip_prefix("ColorScheme=") {
                    return v.to_ascii_lowercase().contains("dark");
                }
                if let Some(v) = line.strip_prefix("LookAndFeelPackage=") {
                    if v.to_ascii_lowercase().contains("dark") {
                        return true;
                    }
                }
            }
        }
    }
    if let Ok(out) = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "color-scheme"])
        .output()
    {
        return String::from_utf8_lossy(&out.stdout).contains("dark");
    }
    false
}

pub fn tooltip_style(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(theme.palette().background)),
        border: Border {
            radius: 6.0.into(),
            width: 1.0,
            color: divider(theme),
        },
        text_color: Some(theme.palette().text),
        ..Default::default()
    }
}


/// A selectable tile (themes, pictures); the chosen one gets an accent ring.
pub fn tile(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let p = theme.palette();
        let ring = if selected {
            Border { width: 2.5, color: p.primary, radius: 8.0.into() }
        } else if matches!(status, button::Status::Hovered) {
            Border { width: 1.5, color: Color { a: 0.6, ..p.primary }, radius: 8.0.into() }
        } else {
            Border { width: 1.0, color: divider(theme), radius: 8.0.into() }
        };
        button::Style { background: None, text_color: p.text, border: ring, shadow: Shadow::default() }
    }
}


fn oklab(c: u32) -> [f32; 3] {
    let lin = |v: u32| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    let (r, g, b) = (lin(c >> 16 & 0xFF), lin(c >> 8 & 0xFF), lin(c & 0xFF));
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

/// The allowed color that looks closest to `c` (or `c` when any color is allowed).
pub fn nearest_allowed(c: u32, allowed: &[u32]) -> u32 {
    if allowed.is_empty() || allowed.contains(&c) {
        return c;
    }
    let a = oklab(c);
    // Hue matters more than lightness when telling colors apart.
    let dist = |x: &u32| {
        let b = oklab(*x);
        0.5 * (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
    };
    *allowed.iter().min_by(|x, y| dist(x).total_cmp(&dist(y))).unwrap()
}

#[cfg(test)]
mod color_tests {
    use super::nearest_allowed;
    #[test]
    fn greens_and_reds_find_their_closest_allowed_color() {
        let light_blue = 0x4FC3F7;
        let purple = 0x9C27B0;
        let allowed = [light_blue, purple];
        assert_eq!(nearest_allowed(0x4CAF50, &allowed), light_blue, "green");
        assert_eq!(nearest_allowed(0x0B8043, &allowed), light_blue, "Google basil green");
        assert_eq!(nearest_allowed(0x33B679, &allowed), light_blue, "Google sage");
        assert_eq!(nearest_allowed(0x2196F3, &allowed), light_blue, "blue");
        assert_eq!(nearest_allowed(0xE91E63, &allowed), purple, "pink");
        assert_eq!(nearest_allowed(0x8E24AA, &allowed), purple, "Google grape");
        assert_eq!(nearest_allowed(0xD50000, &allowed), purple, "Google tomato");
        assert_eq!(nearest_allowed(0x123456, &[]), 0x123456);
    }
}


/// The built-in symbol font (★ ⚠ ✓ ← …), for symbols some systems lack.
pub const SYMBOLS: iced::Font = iced::Font::with_name("Calvista Symbols");

fn is_symbol(c: char) -> bool {
    "‹›←↑→↓★☆☐☑☒⚠✓✔✕✗✘▾▸▴◂⚙☰❐".contains(c)
}

/// Text whose symbols (arrows, ✓, ⚠, ▾ …) are drawn with the built-in symbol
/// font, so they show even where the system's font lacks them.
pub fn sym_text<'a, M: Clone + 'static>(s: impl Into<String>) -> iced::widget::text::Rich<'a, M, Theme, iced::Renderer> {
    let s: String = s.into();
    let mut spans: Vec<iced::widget::text::Span<'a, M, iced::Font>> = Vec::new();
    let mut run = String::new();
    let mut run_sym = false;
    for c in s.chars() {
        let sym = is_symbol(c);
        if sym != run_sym && !run.is_empty() {
            let part = std::mem::take(&mut run);
            spans.push(if run_sym { iced::widget::span(part).font(SYMBOLS) } else { iced::widget::span(part) });
        }
        run_sym = sym;
        run.push(c);
    }
    if !run.is_empty() {
        spans.push(if run_sym { iced::widget::span(run).font(SYMBOLS) } else { iced::widget::span(run) });
    }
    iced::widget::rich_text(spans)
}
