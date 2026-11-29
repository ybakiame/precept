//! Semantic colors shared by shell, cards, controls, inputs and states.
use crate::*;
#[derive(Clone, Copy)]
pub struct Palette {
    /// The page floor.
    pub background: AdaptiveColor,
    /// The sidebar and the title bar above it.
    pub sidebar: AdaptiveColor,
    /// Cards, lists and input fills.
    pub panel: AdaptiveColor,
    /// Floating layers: dialogs, sheets, toasts, menus, popovers.
    pub raised: AdaptiveColor,
    /// Control fills and the selected row.
    pub inset: AdaptiveColor,
    pub text: AdaptiveColor,
    pub muted: AdaptiveColor,
    /// Interactive boundaries (inputs, focus); at least 3:1.
    pub border: AdaptiveColor,
    /// Decorative edges and dividers.
    pub hairline: AdaptiveColor,
    pub primary: AdaptiveColor,
    pub on_primary: AdaptiveColor,
    pub warning: AdaptiveColor,
    pub error: AdaptiveColor,
    pub success: AdaptiveColor,
    pub danger: AdaptiveColor,
    pub on_danger: AdaptiveColor,
    /// The window floor behind the page: `background`, translucent over a
    /// window material. Only the shell draws it; content stays opaque.
    pub canvas: AdaptiveColor,
    /// The sidebar region over a window material: a little more opaque than
    /// the floor so navigation keeps its edge.
    pub canvas_sidebar: AdaptiveColor,
}
/// Whether the window shows the dark form of its theme now.
pub fn is_dark(m: &Model) -> bool {
    match m.color_mode {
        precept_ui_core::appearance::ColorMode::System => dark(),
        precept_ui_core::appearance::ColorMode::Dark => true,
        precept_ui_core::appearance::ColorMode::Light => false,
    }
}
pub fn palette(model: Signal<Model>) -> Palette {
    let m = model.get();
    let p = m.colors(is_dark(&m));
    let c = |v| AdaptiveColor::rgb(v, v);
    let shows_material = crate::material::shows_materials();
    let (canvas, canvas_sidebar) = match m.translucency().filter(|_| shows_material) {
        Some(alpha) => (
            c(p.background).opacity(alpha),
            c(p.sidebar).opacity((alpha + SIDEBAR_LIFT).min(1.0)),
        ),
        None => (c(p.background), c(p.sidebar)),
    };
    Palette {
        background: c(p.background),
        sidebar: c(p.sidebar),
        panel: c(p.panel),
        raised: c(p.raised),
        inset: c(p.inset),
        text: c(p.text),
        muted: c(p.muted),
        border: c(p.border),
        hairline: c(p.hairline),
        primary: c(p.accent),
        on_primary: c(p.on_accent),
        warning: c(p.warning),
        error: c(p.error),
        success: c(p.success),
        danger: c(p.danger),
        on_danger: c(p.danger_foreground),
        canvas,
        canvas_sidebar,
    }
}
/// How much more opaque the sidebar is than the floor over a material.
const SIDEBAR_LIFT: f32 = 0.06;
/// Neutral washes over a surface, as shares of the text color (DESIGN.md §4).
pub mod wash {
    /// A hovered row or default control.
    pub const HOVER: f32 = 0.06;
    /// A pressed row or default control.
    pub const PRESS: f32 = 0.12;
}
/// Tinted washes of a role color (a badge, an icon disc).
pub mod tint {
    pub const REST: f32 = 0.14;
}
pub fn compact() -> bool {
    window().width.0 < 900.0
}
/// Mix two semantic colors per appearance, moving `t` toward `b` (`0.0` = `a`,
/// `1.0` = `b`). Derives hover and pressed washes from tokens without
/// introducing a raw color value. NSH's `Hsla::mix(other, factor)` keeps
/// `factor` of `self`, so the weight is inverted here; passing `t` through made
/// a "7% wash" 93% text color (near-white hover fill with unreadable text).
pub fn mix(a: AdaptiveColor, b: AdaptiveColor, t: f32) -> AdaptiveColor {
    let keep = 1.0 - t.clamp(0.0, 1.0);
    AdaptiveColor::new(a.light.mix(b.light, keep), a.dark.mix(b.dark, keep))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::color::hsla;

    #[test]
    fn mix_moves_t_toward_b() {
        let dark_bg = hsla(0.6, 0.4, 0.15, 1.0);
        let light_text = hsla(0.6, 0.6, 0.9, 1.0);
        let (a, b) = (
            AdaptiveColor::new(dark_bg, dark_bg),
            AdaptiveColor::new(light_text, light_text),
        );
        let close = |x: f32, y: f32| (x - y).abs() < 1e-4;
        assert!(close(mix(a, b, 0.0).dark.l, 0.15));
        assert!(close(mix(a, b, 1.0).dark.l, 0.9));
        // A hover wash stays near the background: readable text on top of it.
        let wash = mix(a, b, 0.07);
        assert!(close(wash.dark.l, 0.15 + 0.07 * 0.75));
        assert!(close(wash.light.l, wash.dark.l));
        assert!(wash.dark.l < 0.25, "wash must stay dark under light text");
    }
}
