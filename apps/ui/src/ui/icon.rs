//! One icon family: Lucide 24×24 outline vectors (stroke 1.6, round caps and
//! joins, `currentColor`), plus Precept's own two-color `P.` mark. Icons
//! supplement labels and never replace an unfamiliar action. Sizes come from
//! [`scale::icon`].
use super::prelude::*;
use nsh_core::element::ImageSrc;

pub(crate) fn markup(body: &str) -> String {
    if body.trim_start().starts_with('<') {
        format!(
            "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='currentColor' stroke-width='1.6' stroke-linecap='round' stroke-linejoin='round'>{body}</svg>"
        )
    } else {
        format!(
            "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'><path d='{body}' fill='none' stroke='currentColor' stroke-width='1.6' stroke-linecap='round' stroke-linejoin='round'/></svg>"
        )
    }
}

/// The Precept mark in its two colors: the P in the accent, the stop in the
/// success color (the rule reaching the agent), in the heavier small-size
/// drawing (`design/icon/app-small.svg`) since it shows at 16 to 20 points. The two layers are separate
/// `currentColor` drawings, each tinted by the theme. One-color places use
/// [`crate::ui::icons::BRAND`] through [`glyph`].
pub fn brand(model: Signal<Model>, size: f32) -> impl IntoElement {
    const P: &str = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'><path d='M7 21V3.5h5.5a5.25 5.25 0 0 1 0 10.5H7' fill='none' stroke='currentColor' stroke-width='2.6' stroke-linecap='round' stroke-linejoin='round'/></svg>";
    const STOP: &str = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'><circle cx='18.5' cy='19.5' r='2.6' fill='currentColor'/></svg>";
    let layer = move |markup: &'static str| {
        view()
            .absolute()
            .inset_0()
            .child(svg(ImageSrc::svg_markup(markup)).w(px(size)).h(px(size)))
    };
    view()
        .relative()
        .w(px(size))
        .h(px(size))
        .flex_shrink_0()
        .child(layer(P).text_color(move || palette(model).primary))
        .child(layer(STOP).text_color(move || palette(model).success))
}

/// An outline glyph at `size` points.
pub fn glyph(path: &str, size: f32) -> impl IntoElement {
    let markup = markup(path);
    view().child(svg(ImageSrc::svg_markup(&markup)).w(px(size)).h(px(size)))
}

/// A loading spinner: an arc that turns while work is in flight. It rests
/// (still drawn, not turning) under reduced motion.
pub fn spinner(size: f32) -> impl IntoElement {
    let markup = markup("M12 3A9 9 0 1 0 21 12");
    view().child(
        svg(ImageSrc::svg_markup(&markup))
            .w(px(size))
            .h(px(size))
            .animate_spin()
            .style_when(reduce_motion, |s| s.animate_none()),
    )
}
