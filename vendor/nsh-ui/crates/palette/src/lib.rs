//! Semantic palettes and visual styles shared across platform renderers.

mod assemble;
mod custom;
pub mod oklch;
mod presets;
pub use custom::CustomPalette;
pub use presets::preset_seed;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}
impl Color {
    fn alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ThemeId {
    Lanpath,
    Ocean,
    Teal,
    Custom,
}

impl ThemeId {
    pub const PRESETS: [ThemeId; 3] = [ThemeId::Lanpath, ThemeId::Ocean, ThemeId::Teal];

    pub const ALL: [ThemeId; 4] = [
        ThemeId::Lanpath,
        ThemeId::Ocean,
        ThemeId::Teal,
        ThemeId::Custom,
    ];

    pub fn id_name(self) -> &'static str {
        match self {
            ThemeId::Lanpath => "lanpath",
            ThemeId::Ocean => "ocean",
            ThemeId::Teal => "teal",
            ThemeId::Custom => "custom",
        }
    }

    pub fn from_id_name(name: &str) -> Self {
        ThemeId::ALL
            .into_iter()
            .find(|id| id.id_name() == name)
            .unwrap_or(ThemeId::Lanpath)
    }
}

pub fn palette(id: ThemeId, seed: CustomPalette, dark: bool) -> Vec<(&'static str, Color)> {
    match id {
        ThemeId::Custom => custom::derive_custom_palette(seed, dark),
        _ => assemble::assemble_palette(presets::preset_spec(id, dark), dark),
    }
}

mod style;
pub use style::{Style, resolve};

pub mod operator;

/// Shape is independent of the palette and system appearance.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisualStyle {
    #[default]
    Precept,
    Styled(Style),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Radii {
    pub control: f32,
    pub small: f32,
    pub container: f32,
    pub overlay: f32,
}

impl VisualStyle {
    pub const ALL: [Self; 4] = [
        Self::Precept,
        Self::Styled(Style::Lanpath),
        Self::Styled(Style::Midnight),
        Self::Styled(Style::Minimal),
    ];
    pub fn id(self) -> &'static str {
        match self {
            Self::Precept => "precept",
            Self::Styled(style) => style.id_name(),
        }
    }
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|style| style.id() == id)
    }
    pub fn radii(self) -> Radii {
        let [control, small, container, overlay] = match self {
            Self::Precept => [6., 4., 10., 12.],
            Self::Styled(style) => {
                let [control, small, container] = style.radii();
                [control, small, container, container]
            }
        };
        Radii {
            control,
            small,
            container,
            overlay,
        }
    }
}
