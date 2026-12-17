use crate::{SliderColors, SurfacePalette};
use nsh_core::prelude::AdaptiveColor;
use nsh_ui_palette::operator::Colors;

/// Pin both appearances to a single resolved palette.
pub fn operator_palette(colors: &Colors) -> SurfacePalette {
    operator_palette_pair(colors, colors)
}

/// Preserve both appearances so NSH can switch them without rebuilding the tree.
pub fn operator_palette_pair(light: &Colors, dark: &Colors) -> SurfacePalette {
    let pair = AdaptiveColor::rgb;
    SurfacePalette {
        background: pair(light.background, dark.background),
        sidebar: pair(light.sidebar, dark.sidebar),
        panel: pair(light.panel, dark.panel),
        raised: pair(light.raised, dark.raised),
        inset: pair(light.inset, dark.inset),
        text: pair(light.text, dark.text),
        muted: pair(light.muted, dark.muted),
        border: pair(light.border, dark.border),
        hairline: pair(light.hairline, dark.hairline),
        primary: pair(light.accent, dark.accent),
        on_primary: pair(light.on_accent, dark.on_accent),
        warning: pair(light.warning, dark.warning),
        error: pair(light.error, dark.error),
        success: pair(light.success, dark.success),
        danger: pair(light.danger, dark.danger),
        on_danger: pair(light.danger_foreground, dark.danger_foreground),
    }
}

pub fn slider_colors(p: SurfacePalette) -> SliderColors {
    SliderColors {
        track: p.inset,
        border: p.border,
        primary: p.primary,
        thumb: p.raised,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_ui_palette::operator::ThemeId;

    #[test]
    fn fixed_and_paired_modes_keep_semantic_roles() {
        for id in ThemeId::ALL {
            for contrast in [false, true] {
                let [l, d] =
                    [false, true].map(|dark| id.colors(&Default::default(), dark, contrast));
                let p = operator_palette_pair(&l, &d);
                assert!(p.primary == AdaptiveColor::rgb(l.accent, d.accent));
                assert!(p.on_primary == AdaptiveColor::rgb(l.on_accent, d.on_accent));
                assert!(
                    p.on_danger == AdaptiveColor::rgb(l.danger_foreground, d.danger_foreground)
                );
                assert!(p.hairline == AdaptiveColor::rgb(l.hairline, d.hairline));
                let fixed = operator_palette(&d);
                assert!(fixed.text.light == p.text.dark && fixed.text.dark == p.text.dark);
                let slider = slider_colors(p);
                assert!(slider.track == p.inset && slider.thumb == p.raised);
                assert!(slider.primary == p.primary && slider.border == p.border);
            }
        }
    }
}
