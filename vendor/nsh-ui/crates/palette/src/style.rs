//! Style geometry and recommended palette when no explicit palette is set.
use crate::{
    Color, CustomPalette, ThemeId,
    assemble::{PaletteSpec, assemble_palette, charts_from},
    oklch::rgb_hex,
    palette,
    presets::preset_spec,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Style {
    #[default]
    Lanpath,
    Midnight,
    Minimal,
}
impl Style {
    pub const ALL: [Self; 3] = [Self::Lanpath, Self::Midnight, Self::Minimal];
    pub fn id_name(self) -> &'static str {
        match self {
            Self::Lanpath => "lanpath",
            Self::Midnight => "midnight",
            Self::Minimal => "minimal",
        }
    }
    pub fn from_id_name(raw: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|s| s.id_name() == raw)
            .unwrap_or_default()
    }

    pub fn background_index(self) -> f32 {
        match self {
            Self::Lanpath => 0.,
            Self::Midnight => 1.,
            Self::Minimal => 2.,
        }
    }

    pub fn radii(self) -> [f32; 3] {
        match self {
            Self::Lanpath => [12., 8., 16.],
            Self::Midnight => [10., 6., 14.],
            Self::Minimal => [6., 4., 0.],
        }
    }
}

pub(super) fn recommended(style: Style, dark: bool) -> PaletteSpec {
    let mut s = preset_spec(ThemeId::Lanpath, dark);
    let [
        bg,
        sidebar,
        card,
        fg,
        muted,
        secondary,
        border,
        input,
        primary,
        on_primary,
        accent,
        upload,
        path,
    ] = match (style, dark) {
        (Style::Lanpath, _) => {
            if dark {
                s.charts.swap(1, 2);
            } else {
                s.charts[1] = rgb_hex(0xa34412);
            }
            return s;
        }
        (Style::Midnight, false) => [
            0xe7ecf2, 0xdfe6ef, 0xf5f7fa, 0x24344a, 0x50637c, 0xdbe5ef, 0xc7d2df, 0x647894,
            0x42678c, 0xffffff, 0xd8e4ef, 0x785c86, 0x527da9,
        ],
        (Style::Midnight, true) => [
            0x101a2e, 0x0d1628, 0x182742, 0xebf3ff, 0xb1c4df, 0x203555, 0x354965, 0x839bc2,
            0x98c8fc, 0x102039, 0x263e65, 0xc7a6ef, 0x8dbdf0,
        ],
        (Style::Minimal, false) => [
            0xfaf8f4, 0xf6f4ef, 0xfffefa, 0x261e1b, 0x695f59, 0xeeeae4, 0xded9d0, 0x877b74,
            0x392f2b, 0xffffff, 0xede8df, 0xb53716, 0xb53716,
        ],
        (Style::Minimal, true) => [
            0x1e1b19, 0x191715, 0x292521, 0xfaf2e6, 0xc8bdb1, 0x342f29, 0x4a423b, 0x968778,
            0xf5ddc2, 0x241e19, 0x40372e, 0xff915c, 0xff915c,
        ],
    }
    .map(rgb_hex);
    s.background = bg;
    s.sidebar = sidebar;
    s.card = card;
    s.popover = card;
    s.foreground = fg;
    s.muted = secondary;
    s.muted_foreground = muted;
    s.secondary = secondary;
    s.secondary_foreground = fg;
    s.border = border;
    s.input = input;
    s.primary = primary;
    s.primary_foreground = Some(on_primary);
    s.accent = accent;
    s.accent_foreground = fg;
    s.path_line = path;
    s.charts = charts_from(
        primary,
        upload,
        rgb_hex(if dark { 0x76d1c6 } else { 0x23796e }),
        dark,
    );
    s
}

pub fn resolve(
    style: Style,
    choice: Option<ThemeId>,
    seed: CustomPalette,
) -> impl Iterator<Item = (&'static str, Color, Color)> {
    let colors = |dark| match choice {
        Some(id) => palette(id, seed, dark),
        None => assemble_palette(recommended(style, dark), dark),
    };
    colors(false)
        .into_iter()
        .zip(colors(true))
        .map(|((key, light), (other, dark))| {
            debug_assert_eq!(key, other);
            (key, light, dark)
        })
}
