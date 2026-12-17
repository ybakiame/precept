//! Adaptive surfaces and interaction colors shared by NSH controls.
mod surface;
pub use surface::{SurfacePalette, tint, wash};
pub mod motion;
use nsh_core::prelude::AdaptiveColor;

/// Interpolate toward the second color. NSH weights the first operand.
pub fn mix(a: AdaptiveColor, b: AdaptiveColor, amount: f32) -> AdaptiveColor {
    let keep = 1.0 - amount.clamp(0.0, 1.0);
    AdaptiveColor::new(a.light.mix(b.light, keep), a.dark.mix(b.dark, keep))
}

#[derive(Clone, Copy)]
pub struct SegmentColors {
    pub track: AdaptiveColor,
    pub surface: AdaptiveColor,
}

#[derive(Clone, Copy)]
pub enum Selection {
    /// A separate sliding indicator paints the selected surface.
    Indicator,
    /// The selected control paints its own surface.
    Inline,
}

impl SegmentColors {
    pub fn fill(self, selection: Selection, selected: bool, pressed: bool) -> AdaptiveColor {
        if selected {
            match selection {
                Selection::Indicator => self.surface.opacity(0.0),
                Selection::Inline => self.surface,
            }
        } else {
            mix(self.track, self.surface, if pressed { 0.8 } else { 0.5 })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_appearances_keep_selection_and_ordered_interaction_strength() {
        let colors = SegmentColors {
            track: AdaptiveColor::rgb(0, 0xffffff),
            surface: AdaptiveColor::rgb(0xffffff, 0),
        };
        for pressed in [false, true] {
            let overlay = colors.fill(Selection::Indicator, true, pressed);
            assert_eq!((overlay.light.a, overlay.dark.a), (0.0, 0.0));
            assert!(colors.fill(Selection::Inline, true, pressed) == colors.surface);
        }
        let hover = colors.fill(Selection::Indicator, false, false);
        let press = colors.fill(Selection::Indicator, false, true);
        assert!(hover.light.l < press.light.l && press.light.l < 1.0);
        assert!(hover.dark.l > press.dark.l && press.dark.l > 0.0);
    }
}
