//! Operator appearance and independent platform settings.
pub use nsh_ui_palette::VisualStyle;
pub use nsh_ui_palette::operator::{Colors, CustomTheme, ThemeId, oklch, recommended};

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
                            support: None,
                            accent: a,
                            background: b,
                            text: t,
                        })
                    })
            })
            .collect();
        seeds.extend((0..600).map(|_| CustomTheme {
            support: Some(next()),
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
            support: None,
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
