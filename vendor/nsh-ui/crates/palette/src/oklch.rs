//! Floating-point color adapters and contrast-corrected interaction states.

use crate::Color;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklch {
    pub l: f32,
    pub c: f32,
    pub h: f32,
}

fn channels(color: Color) -> [f64; 3] {
    [color.r, color.g, color.b].map(f64::from)
}

fn srgb_to_color(r: f32, g: f32, b: f32) -> Color {
    Color {
        r: r.clamp(0.0, 1.0),
        g: g.clamp(0.0, 1.0),
        b: b.clamp(0.0, 1.0),
        a: 1.0,
    }
}

pub fn oklch(l: f32, c: f32, h_deg: f32) -> Color {
    let [r, g, b] = nsh_ui_color::srgb(l.into(), c.into(), h_deg.into());
    srgb_to_color(r as f32, g as f32, b as f32)
}

/// Keep full channel precision when deriving palettes from custom colors.
pub fn color_to_oklch(color: Color) -> Oklch {
    let c = nsh_ui_color::from_srgb(channels(color));
    Oklch {
        l: c.l as f32,
        c: c.c as f32,
        h: c.h as f32,
    }
}

pub fn rgb_hex(value: u32) -> Color {
    let [r, g, b] = nsh_ui_color::channels(value);
    srgb_to_color(r as f32, g as f32, b as f32)
}

pub fn color_to_hex(color: Color) -> String {
    nsh_ui_color::hex(nsh_ui_color::pack(channels(color)))
}

pub fn parse_hex(raw: &str) -> Option<Color> {
    let value = raw.trim();
    nsh_ui_color::parse_digits(value.strip_prefix('#').unwrap_or(value)).map(rgb_hex)
}

pub fn luminance(color: Color) -> f32 {
    nsh_ui_color::srgb_luminance(channels(color)) as f32
}

pub fn contrast(a: Color, b: Color) -> f32 {
    nsh_ui_color::contrast(channels(a), channels(b)) as f32
}

pub fn foreground_on(bg: Color) -> Color {
    let white = oklch(0.995, 0.0, 0.0);
    let dark = oklch(0.18, 0.01, color_to_oklch(bg).h);
    let white_cr = contrast(white, bg);
    let dark_cr = contrast(dark, bg);
    if white_cr >= 4.5 && white_cr >= dark_cr {
        return white;
    }
    if dark_cr >= 4.5 && dark_cr >= white_cr {
        return dark;
    }
    let pure_white = rgb_hex(0xffffff);
    let pure_black = rgb_hex(0x000000);
    if contrast(pure_white, bg) >= contrast(pure_black, bg) {
        pure_white
    } else {
        pure_black
    }
}

pub fn meet_contrast(color: Color, backgrounds: &[Color], minimum: f32, lighter: bool) -> Color {
    if backgrounds.iter().all(|bg| contrast(color, *bg) >= minimum) {
        return color;
    }
    let mut c = color_to_oklch(color);
    let step = if lighter { 0.015 } else { -0.015 };
    for _ in 0..70 {
        c.l = (c.l + step).clamp(0.0, 1.0);
        let candidate = oklch(c.l, c.c, c.h);
        if backgrounds
            .iter()
            .all(|bg| contrast(candidate, *bg) >= minimum)
        {
            return candidate;
        }
    }
    if lighter {
        rgb_hex(0xffffff)
    } else {
        rgb_hex(0x000000)
    }
}

pub fn action_states(
    base: Color,
    preferred_fg: Color,
    dark: bool,
) -> ((Color, Color), (Color, Color)) {
    let base_ok = color_to_oklch(base);

    let lighter = if dark {
        base_ok.l < 0.86
    } else {
        base_ok.l < 0.26
    };
    let dir = if lighter { 1.0_f32 } else { -1.0_f32 };
    let make = |delta: f32| {
        let l = (base_ok.l + dir * delta).clamp(0.05, 0.96);
        let bg = oklch(l, base_ok.c, base_ok.h);
        let fg = if contrast(preferred_fg, bg) >= 4.5 {
            preferred_fg
        } else {
            foreground_on(bg)
        };
        (bg, fg)
    };
    (make(0.045), make(0.09))
}
