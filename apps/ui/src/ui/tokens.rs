//! Semantic colors shared by shell, cards, controls, inputs and states.
use crate::*;
use precept_ui_core::appearance::opacity::Layer;
#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    /// The page floor.
    pub background: AdaptiveColor,
    /// The base panel color. Use `canvas_panel` for content surfaces.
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
}
pub fn surface_palette(model: Signal<Model>) -> shared_ui::SurfacePalette {
    let p = palette(model);
    shared_ui::SurfacePalette {
        sidebar: canvas_sidebar(model),
        background: p.background,
        panel: p.panel,
        raised: p.raised,
        inset: p.inset,
        text: p.text,
        muted: p.muted,
        border: p.border,
        hairline: p.hairline,
        primary: p.primary,
        on_primary: p.on_primary,
        warning: p.warning,
        error: p.error,
        success: p.success,
        danger: p.danger,
        on_danger: p.on_danger,
    }
}
impl Palette {
    pub(super) fn segment_colors(self) -> shared_ui::SegmentColors {
        shared_ui::SegmentColors {
            track: self.inset,
            surface: self.panel,
        }
    }
}

use precept_ui_core::appearance::ThemeId;
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum PalettePreview {
    #[default]
    Off,
    Card(Option<ThemeId>),
}
pub(crate) fn preview_palette(choice: Option<ThemeId>) {
    global::<PalettePreview>().set(PalettePreview::Card(choice));
}
pub(crate) fn leave_palette(choice: Option<ThemeId>) {
    if global::<PalettePreview>().get_untracked() == PalettePreview::Card(choice) {
        end_palette_preview();
    }
}
pub(crate) fn end_palette_preview() {
    let preview = global::<PalettePreview>();
    if preview.get_untracked() != PalettePreview::Off {
        preview.set(PalettePreview::Off);
    }
}

type ColorKey = (
    Option<precept_ui_core::appearance::VisualStyle>,
    precept_ui_core::appearance::ThemeId,
    precept_ui_core::appearance::CustomTheme,
    Option<precept_ui_core::appearance::CustomTheme>,
    bool,
    bool,
);
thread_local! {
    static COLOR_CACHE: std::cell::Cell<Option<(ColorKey, precept_ui_core::appearance::Colors)>> =
        const { std::cell::Cell::new(None) };
}
/// Live custom-theme seed preview while dragging or picking a color (kept out
/// of `Model` so dragging does not cascade through unrelated subscribers or
/// touch `settings.toml` until the change finishes).
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct CustomPreview(Option<precept_ui_core::appearance::CustomTheme>);

/// Current uncommitted custom-theme seed preview, if any.
pub(crate) fn custom_preview() -> Option<precept_ui_core::appearance::CustomTheme> {
    global::<CustomPreview>().get().0
}

/// Updates the uncommitted custom-theme seed preview only when it changes.
pub(crate) fn set_custom_preview(next: Option<precept_ui_core::appearance::CustomTheme>) {
    let sig = global::<CustomPreview>();
    if sig.get_untracked().0 != next {
        sig.set(CustomPreview(next));
    }
}

/// Whether the window shows the dark form of its theme now.
pub fn is_dark(m: &Model) -> bool {
    match m.color_mode {
        precept_ui_core::appearance::ColorMode::System => dark(),
        precept_ui_core::appearance::ColorMode::Dark => true,
        precept_ui_core::appearance::ColorMode::Light => false,
    }
}
/// The theme resolved once per change (theme, seeds, live preview, mode,
/// contrast) for the whole surface. Every color binding reads this one
/// signal: a preview frame or an unrelated model change does not re-derive
/// the theme or convert its colors once per binding.
#[derive(Clone, Copy, Default, PartialEq)]
struct Resolved(Option<(precept_ui_core::appearance::Colors, Palette)>);

/// Keeps the resolved theme current for `model`; the app root installs it.
/// Components rendered without it (headless page tests) resolve per call.
pub(crate) fn follow_theme(model: Signal<Model>) {
    effect(move || {
        let style = model.with(|m| m.visual_style);
        let current = global::<precept_ui_core::appearance::VisualStyle>();
        if current.get_untracked() != style {
            current.set(style);
        }
        let colors = resolve_colors(model);
        let next = Resolved(Some((colors, palette_of(&colors))));
        let resolved = global::<Resolved>();
        if resolved.get_untracked() != next {
            resolved.set(next);
        }
    });
}

fn base_colors(model: Signal<Model>) -> precept_ui_core::appearance::Colors {
    match global::<Resolved>().get().0 {
        Some((colors, _)) => colors,
        None => resolve_colors(model),
    }
}

fn resolve_colors(model: Signal<Model>) -> precept_ui_core::appearance::Colors {
    let live_custom = custom_preview();
    model.with(|m| {
        let dark_mode = is_dark(m);
        let hovered = global::<PalettePreview>().get();
        let choice = match hovered {
            PalettePreview::Off => (!m.follow_style).then_some(m.theme),
            PalettePreview::Card(choice) => choice,
        };
        let key = (
            choice.is_none().then_some(m.visual_style),
            choice.unwrap_or_default(),
            m.custom_theme,
            live_custom,
            dark_mode,
            m.high_contrast,
        );
        if let Some((cached_key, colors)) = COLOR_CACHE.get()
            && cached_key == key
        {
            return colors;
        }
        let colors = if let Some(preview) = live_custom {
            precept_ui_core::appearance::ThemeId::Custom.colors(
                &preview,
                dark_mode,
                m.high_contrast,
            )
        } else if let PalettePreview::Card(choice) = hovered
            && !m.high_contrast
        {
            match choice {
                None => precept_ui_core::appearance::recommended(m.visual_style, dark_mode),
                Some(theme) => theme.colors(&m.custom_theme, dark_mode, false),
            }
        } else {
            m.colors(dark_mode)
        };
        COLOR_CACHE.set(Some((key, colors)));
        colors
    })
}
pub fn palette(model: Signal<Model>) -> Palette {
    match global::<Resolved>().get().0 {
        Some((_, palette)) => palette,
        None => palette_of(&resolve_colors(model)),
    }
}

fn palette_of(p: &precept_ui_core::appearance::Colors) -> Palette {
    let c = |v| AdaptiveColor::rgb(v, v);
    Palette {
        background: c(p.background),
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
    }
}
fn canvas_layer(model: Signal<Model>, color: u32, layer: Layer) -> AdaptiveColor {
    let material = crate::material::effective_material(model);
    let opacity = crate::material::effective_opacity(model);
    AdaptiveColor::rgb(color, color).opacity(layer.alpha(material, opacity))
}

/// The page floor, following the live opacity preview over a material.
pub fn canvas(model: Signal<Model>) -> AdaptiveColor {
    canvas_layer(model, base_colors(model).background, Layer::Floor)
}

/// The sidebar, with a small opacity lift over a material.
pub fn canvas_sidebar(model: Signal<Model>) -> AdaptiveColor {
    canvas_layer(model, base_colors(model).sidebar, Layer::Sidebar)
}

/// The title bar, slightly more opaque than the sidebar over a material.
pub fn canvas_chrome(model: Signal<Model>) -> AdaptiveColor {
    canvas_layer(model, base_colors(model).panel, Layer::Chrome)
}

/// The common panel fill for surfaces, cards and lists.
pub fn canvas_panel(model: Signal<Model>) -> AdaptiveColor {
    canvas_layer(model, base_colors(model).panel, Layer::Panel)
}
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
pub use shared_ui::mix;

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::color::hsla;

    #[test]
    fn segment_fills_preserve_selection_and_label_contrast() {
        use precept_ui_core::appearance::{CustomTheme, ThemeId};
        for theme in ThemeId::ALL {
            for dark in [false, true] {
                for high in [false, true] {
                    let p = palette_of(&theme.colors(&CustomTheme::default(), dark, high));
                    for pressed in [false, true] {
                        assert_eq!(
                            p.segment_colors()
                                .fill(shared_ui::Selection::Indicator, true, pressed)
                                .light
                                .a,
                            0.0
                        );
                        let fill = p
                            .segment_colors()
                            .fill(shared_ui::Selection::Indicator, false, pressed)
                            .light;
                        assert!(
                            p.muted.light.contrast_ratio(fill) >= 4.5,
                            "{theme:?}, dark={dark}, high={high}"
                        );
                    }
                }
            }
        }
    }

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
