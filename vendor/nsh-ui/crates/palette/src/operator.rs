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
    Lanpath,
    Ocean,
    Teal,
    /// The operator's own: every role derived from primary, optional supporting color, background and text.
    Custom,
}
impl ThemeId {
    /// The curated themes, each a fixed palette.
    pub const PRESETS: [Self; 7] = [
        Self::Graphite,
        Self::Harbor,
        Self::Ledger,
        Self::Instrument,
        Self::Lanpath,
        Self::Ocean,
        Self::Teal,
    ];
    pub const ALL: [Self; 8] = [
        Self::Graphite,
        Self::Harbor,
        Self::Ledger,
        Self::Instrument,
        Self::Lanpath,
        Self::Ocean,
        Self::Teal,
        Self::Custom,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Graphite => "Graphite",
            Self::Teal => "Teal",
            Self::Ocean => "Ocean",
            Self::Lanpath => "Lanpath",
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
            Self::Teal => "teal",
            Self::Ocean => "ocean",
            Self::Lanpath => "lanpath",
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
            (Self::Lanpath, dark) => imported(crate::ThemeId::Lanpath, dark),
            (Self::Ocean, dark) => imported(crate::ThemeId::Ocean, dark),
            (Self::Teal, dark) => imported(crate::ThemeId::Teal, dark),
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

/// Use the original mode-specific surfaces and brand hues. Fit the operator's
/// text and status roles against all five surfaces, including floating layers.
fn imported(id: crate::ThemeId, dark: bool) -> Colors {
    use std::sync::OnceLock;
    static PAIRS: [[OnceLock<Colors>; 2]; 3] = [const { [const { OnceLock::new() }; 2] }; 3];
    let index = match id {
        crate::ThemeId::Lanpath => 0,
        crate::ThemeId::Ocean => 1,
        crate::ThemeId::Teal => 2,
        crate::ThemeId::Custom => unreachable!("custom palettes depend on operator seeds"),
    };
    *PAIRS[index][usize::from(dark)].get_or_init(|| derive_imported(id, dark))
}

fn derive_imported(id: crate::ThemeId, dark: bool) -> Colors {
    from_spec(crate::presets::preset_spec(id, dark), dark)
}

pub fn recommended(style: crate::VisualStyle, dark: bool) -> Colors {
    match style {
        crate::VisualStyle::Precept => ThemeId::Graphite.colors(&Default::default(), dark, false),
        crate::VisualStyle::Styled(style) => {
            from_spec(crate::style::recommended(style, dark), dark)
        }
    }
}
fn from_spec(spec: crate::assemble::PaletteSpec, dark: bool) -> Colors {
    let rgb = |c: crate::Color| oklch::pack([c.r, c.g, c.b].map(f64::from));
    let background = rgb(spec.background);
    let sidebar = rgb(spec.sidebar);
    let panel = rgb(spec.card);
    let raised = rgb(spec.popover);
    let inset = rgb(spec.muted);
    let surfaces = [background, sidebar, panel, raised, inset];
    let fit = |c, minimum| oklch::legible(c, &surfaces, minimum, dark);
    let accent = fit(rgb(spec.primary), 4.5);
    let status = CustomTheme::default().colors(dark);
    let danger = fit(status.danger, 4.5);
    Colors {
        background,
        sidebar,
        panel,
        raised,
        inset,
        text: fit(rgb(spec.foreground), 4.5),
        muted: fit(rgb(spec.muted_foreground), 4.5),
        border: fit(rgb(spec.input), 3.0),
        hairline: rgb(spec.border),
        accent,
        on_accent: oklch::ink_on(accent),
        warning: fit(status.warning, 4.5),
        error: fit(status.error, 4.5),
        success: fit(status.success, 4.5),
        danger,
        danger_foreground: oklch::ink_on(danger),
    }
}
