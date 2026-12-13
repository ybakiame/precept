//! The operator's own theme: primary, optional supporting color, floor and text from
//! which every role is derived in OKLCH, in light and dark.
//!
//! A seed gives a role its hue and character, not its exact value: the floor
//! keeps its hue and a little of its chroma at a lightness fit for the mode,
//! surfaces step from it by role, and text, muted, border, accent and status
//! colors move along the lightness axis until they read on every surface. So
//! any seeds give a theme that passes the same contrast test as the
//! presets (4.5:1 text, 3:1 border, 4.5:1 on accent and on danger).
use super::Colors;
use super::oklch::{hex, ink_on, legible, oklch, parse_hex, rgb};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CustomTheme {
    /// The one emphasized color: primary action, focus, selection.
    pub accent: u32,
    pub support: Option<u32>,
    /// The floor whose hue and tint the surfaces take.
    pub background: u32,
    /// Body text's hue and tint.
    pub text: u32,
}

impl Default for CustomTheme {
    /// Graphite's light seeds, so a first custom theme starts from the default.
    fn default() -> Self {
        Self {
            accent: 0x4446c9,
            support: None,
            background: 0xf6f6f7,
            text: 0x18181c,
        }
    }
}

/// The most chroma a surface keeps from the floor seed: a tint, not a color.
const SURFACE_CHROMA: f64 = 0.03;
/// Body text aims higher than the 4.5:1 floor.
const TEXT_RATIO: f64 = 7.0;
const MUTED_RATIO: f64 = 4.6;

impl CustomTheme {
    pub fn supporting_surface(&self, dark: bool) -> u32 {
        let a = oklch(self.support.unwrap_or(self.accent));
        rgb(
            if dark { 0.31 } else { 0.93 },
            (a.c * 0.40).clamp(0.0, 0.055),
            a.h,
        )
    }

    pub fn colors(&self, dark: bool) -> Colors {
        let floor = oklch(self.background);
        let ink = oklch(self.text);
        let accent = oklch(self.accent);
        let (sc, sh) = (floor.c.min(SURFACE_CHROMA), floor.h);
        let surface = |l: f64, c: f64| rgb(l, c, sh);

        // The floor's lightness when it suits the mode; a fixed one otherwise.
        let base = if dark {
            if floor.l < 0.5 {
                floor.l.clamp(0.13, 0.26)
            } else {
                0.17
            }
        } else if floor.l >= 0.5 {
            floor.l.clamp(0.93, 0.985)
        } else {
            0.965
        };
        // Surfaces step by role: up toward the viewer in dark, toward white in light.
        let (background, sidebar, panel, raised, hairline) = if dark {
            (
                surface(base, sc),
                surface(base + 0.02, sc),
                surface(base + 0.04, sc),
                surface(base + 0.065, sc),
                surface(base + 0.11, sc * 1.1),
            )
        } else {
            (
                surface(base, sc),
                surface(base - 0.025, sc * 1.1),
                surface((base + 0.03).min(1.0), sc * 0.4),
                surface((base + 0.03).min(1.0), sc * 0.4),
                surface(base - 0.09, sc * 1.2),
            )
        };
        let inset = self.supporting_surface(dark);
        let surfaces = [background, sidebar, panel, raised, inset];
        let lighter = dark;
        let fit = |color: u32, minimum: f64| legible(color, &surfaces, minimum, lighter);

        let text_l = if dark {
            if ink.l >= 0.5 { ink.l.max(0.88) } else { 0.93 }
        } else if ink.l < 0.5 {
            ink.l.min(0.32)
        } else {
            0.24
        };
        let text_c = ink.c.min(0.04);
        let text = fit(rgb(text_l, text_c, ink.h), TEXT_RATIO);
        let muted = fit(
            rgb(if dark { 0.72 } else { 0.5 }, text_c.min(0.03), ink.h),
            MUTED_RATIO,
        );
        let border = fit(
            surface(if dark { 0.55 } else { 0.62 }, (sc * 1.5).min(0.04)),
            3.0,
        );
        let accent_l = if dark {
            accent.l.clamp(0.68, 0.86)
        } else {
            accent.l.clamp(0.35, 0.58)
        };
        let accent = fit(rgb(accent_l, accent.c.min(0.25), accent.h), 4.5);
        // Status hues are fixed so meaning never depends on the seeds.
        let status = |light_l: f64, dark_l: f64, c: f64, h: f64| {
            fit(rgb(if dark { dark_l } else { light_l }, c, h), 4.5)
        };
        let warning = status(0.5, 0.84, 0.12, 75.0);
        let error = status(0.5, 0.8, 0.15, 25.0);
        let success = status(0.48, 0.82, 0.11, 155.0);
        let danger = status(0.5, 0.78, 0.17, 25.0);
        Colors {
            background,
            sidebar,
            panel,
            raised,
            inset,
            text,
            muted,
            border,
            hairline,
            accent,
            on_accent: ink_on(accent),
            warning,
            error,
            success,
            danger,
            danger_foreground: ink_on(danger),
        }
    }

    /// The seeds as `#rrggbb` text (accent, background, text).
    pub fn to_hex(&self) -> [String; 3] {
        [hex(self.accent), hex(self.background), hex(self.text)]
    }

    /// Seeds from `#rrggbb` text; a field that does not parse keeps the default's.
    pub fn from_hex(accent: &str, background: &str, text: &str) -> Self {
        let d = Self::default();
        Self {
            support: None,
            accent: parse_hex(accent).unwrap_or(d.accent),
            background: parse_hex(background).unwrap_or(d.background),
            text: parse_hex(text).unwrap_or(d.text),
        }
    }
}
