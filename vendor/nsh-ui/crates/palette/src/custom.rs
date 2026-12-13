//! Four editable seeds and their light and dark semantic roles.

use crate::Color;

use super::ThemeId;
use super::assemble::{PaletteSpec, assemble_palette};
use super::oklch::{color_to_hex, foreground_on, parse_hex, rgb_hex};
use super::presets::preset_seed;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CustomPalette {
    pub primary: Color,
    pub accent: Option<Color>,
    pub background: Color,
    pub foreground: Color,
}

impl Default for CustomPalette {
    fn default() -> Self {
        let mut seed = preset_seed(ThemeId::Lanpath);
        seed.accent = None;
        seed
    }
}

impl CustomPalette {
    pub fn serialize(self) -> String {
        format!(
            "{},{},{},{}",
            color_to_hex(self.primary),
            self.accent
                .map(color_to_hex)
                .unwrap_or_else(|| "auto".into()),
            color_to_hex(self.background),
            color_to_hex(self.foreground),
        )
    }

    pub fn deserialize(raw: &str) -> Self {
        let fallback = Self::default();
        let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
        if parts.len() != 4 {
            return fallback;
        }
        Self {
            primary: parse_hex(parts[0]).unwrap_or(fallback.primary),
            accent: parse_hex(parts[1]),
            background: parse_hex(parts[2]).unwrap_or(fallback.background),
            foreground: parse_hex(parts[3]).unwrap_or(fallback.foreground),
        }
    }
}

pub(super) fn derive_custom_palette(seed: CustomPalette, dark: bool) -> Vec<(&'static str, Color)> {
    use crate::operator::{CustomTheme, oklch::pack};
    let packed = |c: Color| pack([c.r, c.g, c.b].map(f64::from));
    let theme = CustomTheme {
        accent: packed(seed.primary),
        support: seed.accent.map(packed),
        background: packed(seed.background),
        text: packed(seed.foreground),
    };
    let colors = theme.colors(dark);
    let primary = rgb_hex(colors.accent);
    let accent = rgb_hex(theme.supporting_surface(dark));
    let spec = PaletteSpec {
        background: rgb_hex(colors.background),
        sidebar: rgb_hex(colors.sidebar),
        card: rgb_hex(colors.panel),
        popover: rgb_hex(colors.raised),
        foreground: rgb_hex(colors.text),
        muted: rgb_hex(colors.inset),
        muted_foreground: rgb_hex(colors.muted),
        border: rgb_hex(colors.hairline),
        input: rgb_hex(colors.border),
        primary,
        primary_foreground: Some(rgb_hex(colors.on_accent)),
        secondary: rgb_hex(colors.inset),
        secondary_foreground: rgb_hex(colors.text),
        accent,
        accent_foreground: foreground_on(accent),
        switch_thumb: rgb_hex(0xffffff),
        charts: super::assemble::charts_from(
            primary,
            seed.accent.unwrap_or(primary),
            rgb_hex(colors.warning),
            dark,
        ),
        path_line: primary,
    };
    assemble_palette(spec, dark)
}
