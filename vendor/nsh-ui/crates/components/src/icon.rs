//! Decorative Lucide outlines. Give the parent action its accessible name.
use nsh_core::{element::ImageSrc, prelude::*};

pub mod icons;

/// Wrap trusted SVG children or a bare path in the shared outline style.
pub fn lucide_svg(body: &str) -> String {
    let mut svg = String::from(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='currentColor' stroke-width='1.6' stroke-linecap='round' stroke-linejoin='round'>",
    );
    if body.trim_start().starts_with('<') {
        svg.push_str(body);
    } else {
        svg.push_str("<path d='");
        svg.push_str(body);
        svg.push_str("'/>");
    }
    svg.push_str("</svg>");
    svg
}

fn outline(path: &str, size: f32) -> impl Styled + IntoElement {
    view()
        .size(px(size))
        .flex_shrink_0()
        .accessibility_elements_hidden(true)
        .child(svg(ImageSrc::svg_markup(&lucide_svg(path))).size(px(size)))
}

pub fn glyph(path: &str, size: f32) -> AnyElement {
    outline(path, size).into_element()
}

pub fn spinner(size: f32, reduced: impl Fn() -> bool + 'static) -> AnyElement {
    outline("M12 3A9 9 0 1 0 21 12", size)
        .animate_spin()
        .style_when(reduced, |s| s.animate_none())
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_and_multi_part_bodies_share_one_outline() {
        let path = lucide_svg("M1 2L3 4");
        assert!(path.ends_with("<path d='M1 2L3 4'/></svg>"));
        let body = lucide_svg(&format!("  {}", icons::SEARCH));
        assert!(body.contains(icons::SEARCH));
        assert!(!body.contains("<path d='  <"));
        for svg in [path, body] {
            for attr in [
                "viewBox='0 0 24 24'",
                "fill='none'",
                "stroke='currentColor'",
                "stroke-width='1.6'",
                "stroke-linecap='round'",
                "stroke-linejoin='round'",
            ] {
                assert!(svg.contains(attr));
            }
        }
    }
}
