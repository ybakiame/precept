//! Presentation-only theme collection. Geometry, typography and data never vary by theme.
mod custom;
pub use custom::CustomTheme;
pub use nsh_ui_color as oklch;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeId {
    /// Neutral graphite with an iris accent: the quietest, and the default.
    #[default]
    Graphite,
    Harbor,
    Ledger,
    Instrument,
    /// The operator's own: every role derived from three seed colors.
    Custom,
}
impl ThemeId {
    /// The curated themes, each a fixed palette.
    pub const PRESETS: [Self; 4] = [Self::Graphite, Self::Harbor, Self::Ledger, Self::Instrument];
    pub const ALL: [Self; 5] = [
        Self::Graphite,
        Self::Harbor,
        Self::Ledger,
        Self::Instrument,
        Self::Custom,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Graphite => "Graphite",
            Self::Instrument => "Instrument",
            Self::Ledger => "Ledger",
            Self::Harbor => "Harbor",
            Self::Custom => "Custom",
        }
    }
    /// The stable id used by `--theme` and the saved appearance.
    pub fn id(self) -> &'static str {
        match self {
            Self::Graphite => "graphite",
            Self::Harbor => "harbor",
            Self::Ledger => "ledger",
            Self::Instrument => "instrument",
            Self::Custom => "custom",
        }
    }
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.id() == id)
    }
    /// This theme's colors; `custom` holds the seeds [`ThemeId::Custom`] derives from.
    pub fn colors(self, custom: &CustomTheme, dark: bool, contrast: bool) -> Colors {
        if contrast {
            return Colors {
                background: 0,
                sidebar: 0,
                panel: 0,
                raised: 0,
                inset: 0,
                text: 0xffffff,
                muted: 0xffffff,
                border: 0xffffff,
                hairline: 0xffffff,
                accent: 0x00ffff,
                on_accent: 0,
                warning: 0xffff00,
                error: 0xffb0b0,
                success: 0xaaffaa,
                danger: 0xff9e9e,
                danger_foreground: 0,
            };
        }
        match (self, dark) {
            (Self::Custom, dark) => custom.colors(dark),
            (Self::Graphite, true) => Colors {
                background: 0x111113,
                sidebar: 0x161618,
                panel: 0x1b1b1f,
                raised: 0x222227,
                inset: 0x29292f,
                text: 0xededf0,
                muted: 0xa3a3ad,
                border: 0x75757f,
                hairline: 0x2c2c33,
                accent: 0xb4bcff,
                on_accent: 0x1b1d48,
                warning: 0xf2c46d,
                error: 0xff9d9d,
                success: 0x8fdcae,
                danger: 0xff8f8f,
                danger_foreground: 0x2b0b0b,
            },
            (Self::Graphite, false) => Colors {
                background: 0xf6f6f7,
                sidebar: 0xeeeef1,
                panel: 0xffffff,
                raised: 0xffffff,
                inset: 0xe9e9ed,
                text: 0x18181c,
                muted: 0x50505a,
                border: 0x7f7f8a,
                hairline: 0xdedee3,
                accent: 0x4446c9,
                on_accent: 0xffffff,
                warning: 0x8a4a06,
                error: 0xb3261e,
                success: 0x17663a,
                danger: 0xb3261e,
                danger_foreground: 0xffffff,
            },
            (Self::Harbor, true) => Colors {
                background: 0x111a2c,
                sidebar: 0x152035,
                panel: 0x1a2740,
                raised: 0x21304c,
                inset: 0x293a58,
                text: 0xedf2fc,
                muted: 0xb3c2db,
                border: 0x7c91b4,
                hairline: 0x2a3a57,
                accent: 0xb5c8ff,
                on_accent: 0x182445,
                warning: 0xffd394,
                error: 0xffb4bd,
                success: 0x9ddfc1,
                danger: 0xff9e93,
                danger_foreground: 0x2a0a0a,
            },
            (Self::Harbor, false) => Colors {
                background: 0xf2f4f9,
                sidebar: 0xe9edf5,
                panel: 0xffffff,
                raised: 0xffffff,
                inset: 0xe3e9f3,
                text: 0x1d2943,
                muted: 0x4d5e79,
                border: 0x70819a,
                hairline: 0xd8dfeb,
                accent: 0x344e9c,
                on_accent: 0xffffff,
                warning: 0x7f4f00,
                error: 0xa82e3f,
                success: 0x236349,
                danger: 0xb02a30,
                danger_foreground: 0xffffff,
            },
            (Self::Ledger, true) => Colors {
                background: 0x1d1b18,
                sidebar: 0x221f1b,
                panel: 0x29251f,
                raised: 0x302b25,
                inset: 0x3a342c,
                text: 0xf7eee1,
                muted: 0xc7b69e,
                border: 0x9e8c72,
                hairline: 0x3b352d,
                accent: 0xedb095,
                on_accent: 0x28170f,
                warning: 0xf3cb86,
                error: 0xffb4ab,
                success: 0xabd2ac,
                danger: 0xff9e93,
                danger_foreground: 0x2a0a0a,
            },
            (Self::Ledger, false) => Colors {
                background: 0xf4f0e7,
                sidebar: 0xede7da,
                panel: 0xfffcf5,
                raised: 0xfffcf5,
                inset: 0xe8e1d3,
                text: 0x302b25,
                muted: 0x62584b,
                border: 0x8b7e6a,
                hairline: 0xe0d8c8,
                accent: 0x8e3e26,
                on_accent: 0xfffcf5,
                warning: 0x7a4c05,
                error: 0xa32f30,
                success: 0x3a5e34,
                danger: 0xb02a30,
                danger_foreground: 0xffffff,
            },
            (Self::Instrument, true) => Colors {
                background: 0x0f1415,
                sidebar: 0x131a1b,
                panel: 0x182122,
                raised: 0x1e292a,
                inset: 0x253233,
                text: 0xeaf2ee,
                muted: 0xa6bab2,
                border: 0x738d83,
                hairline: 0x263233,
                accent: 0x9ee6be,
                on_accent: 0x10231b,
                warning: 0xf3cc86,
                error: 0xffb4ab,
                success: 0x9ee6be,
                danger: 0xff9e93,
                danger_foreground: 0x2a0a0a,
            },
            (Self::Instrument, false) => Colors {
                background: 0xf1f5f2,
                sidebar: 0xe8efea,
                panel: 0xffffff,
                raised: 0xffffff,
                inset: 0xe0eae3,
                text: 0x1d2c25,
                muted: 0x425e4e,
                border: 0x667d6d,
                hairline: 0xd6e1d9,
                accent: 0x246046,
                on_accent: 0xffffff,
                warning: 0x7a4c05,
                error: 0xa32f30,
                success: 0x246046,
                danger: 0xb02a30,
                danger_foreground: 0xffffff,
            },
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colors {
    /// The page floor.
    pub background: u32,
    /// The sidebar and the title bar above it.
    pub sidebar: u32,
    /// Cards, lists and input fills.
    pub panel: u32,
    /// Everything that floats: dialogs, sheets, toasts, menus, popovers.
    pub raised: u32,
    /// Control fills and the selected row.
    pub inset: u32,
    pub text: u32,
    pub muted: u32,
    /// Boundaries the user interacts with (inputs, focus); at least 3:1.
    pub border: u32,
    /// Decorative edges and dividers; never the only boundary of a control.
    pub hairline: u32,
    pub accent: u32,
    pub on_accent: u32,
    pub warning: u32,
    pub error: u32,
    pub success: u32,
    /// Destructive action fill (a danger button, an armed destructive control).
    pub danger: u32,
    /// Foreground on `danger`; also the danger border/text on a surface.
    pub danger_foreground: u32,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorMode {
    /// Follows the system (the default until the operator chooses).
    #[default]
    System,
    Light,
    Dark,
}
impl ColorMode {
    /// The stable id used by `--appearance` and the saved appearance.
    pub fn id(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
    pub fn from_id(id: &str) -> Option<Self> {
        [Self::System, Self::Light, Self::Dark]
            .into_iter()
            .find(|m| m.id() == id)
    }
}

/// The window's background: solid, or a system material beneath translucent
/// window surfaces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Material {
    #[default]
    Solid,
    /// Windows 11 Mica: tinted by the desktop wallpaper.
    Mica,
    /// Mica Alt (tabbed): a stronger wallpaper tint.
    MicaAlt,
    /// Acrylic: frosted glass over what is behind the window.
    Acrylic,
}
impl Material {
    pub const ALL: [Self; 4] = [Self::Solid, Self::Mica, Self::MicaAlt, Self::Acrylic];
    /// The stable id used in the saved appearance.
    pub fn id(self) -> &'static str {
        match self {
            Self::Solid => "solid",
            Self::Mica => "mica",
            Self::MicaAlt => "mica-alt",
            Self::Acrylic => "acrylic",
        }
    }
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.id() == id)
    }
}
/// Opacity of window surfaces over a material.
/// The operator's text size: the body size in points. Every step of the type
/// scale follows it in proportion; spacing and control heights stay.
pub mod text_size {
    pub const MIN: u8 = 12;
    pub const MAX: u8 = 16;
    pub const DEFAULT: u8 = 14;
    /// The sizes offered, smallest first.
    pub const STEPS: [u8; 5] = [12, 13, 14, 15, 16];

    pub fn clamp(points: u8) -> u8 {
        points.clamp(MIN, MAX)
    }

    /// How much larger or smaller than the default every text is.
    pub fn factor(points: u8) -> f32 {
        f32::from(clamp(points)) / f32::from(DEFAULT)
    }
}

pub mod opacity {
    use super::Material;

    pub const MIN: u8 = 45;
    pub const MAX: u8 = 100;
    pub const DEFAULT: u8 = 82;

    pub fn clamp(percent: u8) -> u8 {
        percent.clamp(MIN, MAX)
    }

    #[derive(Clone, Copy)]
    pub enum Layer {
        Floor,
        Sidebar,
        Chrome,
        Panel,
    }

    impl Layer {
        /// The fill's alpha, given the effective material and chosen opacity.
        pub fn alpha(self, material: Material, percent: u8) -> f32 {
            if material == Material::Solid {
                return 1.0;
            }
            let base = clamp(percent);
            let percent = match self {
                Self::Floor => base,
                Self::Sidebar => (base + 6).min(96),
                Self::Chrome => (base + 8).min(96),
                Self::Panel => (base + 12).min(96),
            };
            f32::from(percent) / 100.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::oklch::ratio;
    use super::*;

    fn assert_legible(p: &Colors, label: &str, hc: bool) {
        for bg in [p.background, p.sidebar, p.panel, p.raised, p.inset] {
            for fg in [
                p.text, p.muted, p.accent, p.warning, p.error, p.success, p.danger,
            ] {
                assert!(ratio(fg, bg) >= 4.5, "{label} text {fg:06x}/{bg:06x}");
            }
            assert!(ratio(p.border, bg) >= 3.0, "{label} boundary {bg:06x}");
        }
        assert!(ratio(p.on_accent, p.accent) >= 4.5, "{label} on_accent");
        // A hairline is visible but quieter than an interactive boundary.
        if !hc {
            assert!(ratio(p.hairline, p.panel) >= 1.15, "{label} hairline");
            assert!(
                ratio(p.hairline, p.panel) < ratio(p.border, p.panel),
                "{label} hairline/border"
            );
        }
        assert!(
            ratio(p.danger_foreground, p.danger) >= 4.5,
            "{label} danger_foreground {:06x}/danger {:06x}",
            p.danger_foreground,
            p.danger
        );
    }

    #[test]
    fn every_theme_mode_and_contrast_has_legible_semantic_pairs() {
        let custom = CustomTheme::default();
        for theme in ThemeId::ALL {
            for dark in [false, true] {
                for hc in [false, true] {
                    let p = theme.colors(&custom, dark, hc);
                    assert_legible(&p, &format!("{theme:?} dark={dark} hc={hc}"), hc);
                }
            }
        }
    }

    /// Any seeds at all, however extreme, give a legible theme.
    #[test]
    fn any_custom_seeds_give_legible_roles_in_both_modes() {
        let mut state = 0x9e37_79b9_u32;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state & 0xffffff
        };
        let mut seeds: Vec<CustomTheme> = [0, 0xffffff, 0xff0000, 0x00ff00, 0x0000ff, 0xffff00]
            .into_iter()
            .flat_map(|a| {
                [0, 0xffffff, 0x808080, 0xffff00]
                    .into_iter()
                    .flat_map(move |b| {
                        [0, 0xffffff, 0x808080].map(|t| CustomTheme {
                            accent: a,
                            background: b,
                            text: t,
                        })
                    })
            })
            .collect();
        seeds.extend((0..600).map(|_| CustomTheme {
            accent: next(),
            background: next(),
            text: next(),
        }));
        for seed in seeds {
            for dark in [false, true] {
                let p = seed.colors(dark);
                assert_legible(&p, &format!("{seed:06x?} dark={dark}"), false);
                // Surfaces keep the mode: a light theme never has a dark floor.
                let floor = super::oklch::oklch(p.background).l;
                assert!(
                    if dark { floor < 0.3 } else { floor > 0.9 },
                    "{seed:x?} floor"
                );
            }
        }
    }

    #[test]
    fn custom_seeds_keep_their_hue() {
        let seed = CustomTheme {
            accent: 0xd0457a,
            background: 0xf2f6ee,
            text: 0x1d2a44,
        };
        for dark in [false, true] {
            let p = seed.colors(dark);
            let hue = |c: u32| super::oklch::oklch(c).h;
            let near = |a: f64, b: f64| (a - b).abs().min(360.0 - (a - b).abs()) < 12.0;
            assert!(near(hue(p.accent), hue(seed.accent)), "accent dark={dark}");
            assert!(
                near(hue(p.background), hue(seed.background)),
                "floor dark={dark}"
            );
            assert!(near(hue(p.text), hue(seed.text)), "text dark={dark}");
        }
        let [a, b, t] = seed.to_hex();
        assert_eq!(CustomTheme::from_hex(&a, &b, &t), seed);
        assert_eq!(
            CustomTheme::from_hex("nope", &b, &t).accent,
            CustomTheme::default().accent
        );
    }

    #[test]
    fn materials_and_opacity_have_stable_ids_and_bounds() {
        for m in Material::ALL {
            assert_eq!(Material::from_id(m.id()), Some(m));
        }
        assert_eq!(Material::from_id("glass"), None);
        assert_eq!(
            (opacity::MIN, opacity::MAX, opacity::DEFAULT),
            (45, 100, 82)
        );
        assert_eq!(opacity::clamp(0), 45);
        assert_eq!(opacity::clamp(255), 100);
        assert_eq!(ThemeId::from_id("custom"), Some(ThemeId::Custom));
    }

    #[test]
    fn material_layers_follow_opacity_with_capped_lifts() {
        use opacity::Layer::*;
        let layers = [Floor, Sidebar, Chrome, Panel];
        let alphas = |material, percent| layers.map(|layer| layer.alpha(material, percent));
        for material in [Material::Mica, Material::MicaAlt, Material::Acrylic] {
            assert_eq!(alphas(material, 0), [0.45, 0.51, 0.53, 0.57]);
            assert_eq!(alphas(material, opacity::DEFAULT), [0.82, 0.88, 0.90, 0.94]);
            assert_eq!(alphas(material, 89), [0.89, 0.95, 0.96, 0.96]);
            assert_eq!(alphas(material, 255), [1.0, 0.96, 0.96, 0.96]);
        }
        let mut model = crate::Model::loading();
        assert_eq!(model.opacity, opacity::DEFAULT);
        assert_eq!(alphas(model.effective_material(true), 45), [1.0; 4]);
        model.material = Material::Acrylic;
        assert_eq!(alphas(model.effective_material(false), 45), [1.0; 4]);
        model.high_contrast = true;
        assert_eq!(alphas(model.effective_material(true), 45), [1.0; 4]);
    }
}
