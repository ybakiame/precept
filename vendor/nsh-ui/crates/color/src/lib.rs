//! OKLCH, the perceptually even color space custom themes are derived in, and
//! the WCAG 2.1 contrast checks every derived role is held to.
//!
//! Colors are `0xRRGGBB` like the preset themes. Lightness `l` is 0..=1,
//! chroma `c` is 0 and up, hue `h` is degrees. A color outside sRGB keeps its
//! lightness and hue and loses chroma until it fits, so a derived role never
//! shifts hue the way clipping would.
//!
//! ```
//! use nsh_ui_color::{ink_on, ratio};
//! let fill = 0x4446c9;
//! assert!(ratio(ink_on(fill), fill) >= 4.5);
//! ```

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Oklch {
    pub l: f64,
    pub c: f64,
    pub h: f64,
}

fn to_linear(v: f64) -> f64 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn to_gamma(v: f64) -> f64 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.003_130_8 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// Decode packed RGB into normalized sRGB channels.
pub fn channels(rgb: u32) -> [f64; 3] {
    [16, 8, 0].map(|shift| f64::from((rgb >> shift) & 255) / 255.0)
}

fn linear_rgb(l: f64, c: f64, h: f64) -> [f64; 3] {
    let (a, b) = (c * h.to_radians().cos(), c * h.to_radians().sin());
    let l_ = (l + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
    let m_ = (l - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
    let s_ = (l - 0.089_484_177_5 * a - 1.291_485_548 * b).powi(3);
    [
        4.076_741_662_1 * l_ - 3.307_711_591_3 * m_ + 0.230_969_929_2 * s_,
        -1.268_438_004_6 * l_ + 2.609_757_401_1 * m_ - 0.341_319_396_5 * s_,
        -0.004_196_086_3 * l_ - 0.703_418_614_7 * m_ + 1.707_614_701 * s_,
    ]
}

fn in_gamut(rgb: [f64; 3]) -> bool {
    rgb.iter().all(|v| (-1e-6..=1.0 + 1e-6).contains(v))
}

/// The sRGB color nearest `l c h` at the same lightness and hue.
pub fn rgb(l: f64, c: f64, h: f64) -> u32 {
    pack(srgb(l, c, h))
}

/// Round normalized sRGB to the nearest byte per channel.
pub fn pack(channels: [f64; 3]) -> u32 {
    channels
        .map(|v| (v * 255.0).round() as u32)
        .into_iter()
        .fold(0, |acc, v| (acc << 8) | v.min(255))
}

/// Gamut-mapped sRGB channels without 8-bit quantization.
pub fn srgb(l: f64, c: f64, h: f64) -> [f64; 3] {
    let (l, c, h) = (l.clamp(0.0, 1.0), c.max(0.0), h.rem_euclid(360.0));
    let mut linear = linear_rgb(l, c, h);
    if !in_gamut(linear) {
        let (mut lo, mut hi) = (0.0, c);
        for _ in 0..24 {
            let mid = 0.5 * (lo + hi);
            if in_gamut(linear_rgb(l, mid, h)) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        linear = linear_rgb(l, lo, h);
    }
    linear.map(to_gamma)
}

pub fn oklch(rgb: u32) -> Oklch {
    from_srgb(channels(rgb))
}

/// Convert normalized sRGB channels to OKLCH.
pub fn from_srgb(channels: [f64; 3]) -> Oklch {
    let [r, g, b] = channels.map(|v| to_linear(v.clamp(0.0, 1.0)));
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    let lightness = 0.210_454_255_3 * l + 0.793_617_785 * m - 0.004_072_046_8 * s;
    let a = 1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s;
    let b = 0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s;
    let chroma = a.hypot(b);
    Oklch {
        l: lightness.clamp(0.0, 1.0),
        c: chroma,
        h: if chroma < 1e-4 {
            0.0
        } else {
            b.atan2(a).to_degrees().rem_euclid(360.0)
        },
    }
}

/// WCAG 2.1 relative luminance.
pub fn luminance(rgb: u32) -> f64 {
    srgb_luminance(channels(rgb))
}

pub fn srgb_luminance(channels: [f64; 3]) -> f64 {
    let [r, g, b] = channels.map(|v| to_linear(v.clamp(0.0, 1.0)));
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// WCAG 2.1 contrast ratio, 1..=21.
pub fn ratio(a: u32, b: u32) -> f64 {
    contrast(channels(a), channels(b))
}

/// WCAG contrast between two opaque, normalized sRGB colors.
pub fn contrast(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (a, b) = (srgb_luminance(a), srgb_luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The lowest contrast of `fg` over any of `surfaces`.
pub fn least(fg: u32, surfaces: &[u32]) -> f64 {
    surfaces
        .iter()
        .map(|bg| ratio(fg, *bg))
        .fold(f64::INFINITY, f64::min)
}

/// `color`, moved along the lightness axis (hue kept, chroma as the gamut
/// allows) until it reaches `minimum` over every surface: lighter on dark
/// surfaces, darker on light ones. White or black when nothing earlier does.
pub fn legible(color: u32, surfaces: &[u32], minimum: f64, lighter: bool) -> u32 {
    if least(color, surfaces) >= minimum {
        return color;
    }
    let mut c = oklch(color);
    let step = if lighter { 0.01 } else { -0.01 };
    for _ in 0..100 {
        c.l = (c.l + step).clamp(0.0, 1.0);
        let candidate = rgb(c.l, c.c, c.h);
        if least(candidate, surfaces) >= minimum {
            return candidate;
        }
    }
    if lighter { 0xffffff } else { 0 }
}

/// Text for a fill of `fill`: a near-white or a deep ink of the fill's hue,
/// whichever reads better; pure white or black when neither reaches 4.5:1.
pub fn ink_on(fill: u32) -> u32 {
    let hue = oklch(fill).h;
    let (paper, ink) = (rgb(0.995, 0.005, hue), rgb(0.22, 0.04, hue));
    let best = if ratio(paper, fill) >= ratio(ink, fill) {
        paper
    } else {
        ink
    };
    if ratio(best, fill) >= 4.5 {
        best
    } else if ratio(0xffffff, fill) >= ratio(0, fill) {
        0xffffff
    } else {
        0
    }
}

pub fn parse_hex(text: &str) -> Option<u32> {
    parse_digits(text.trim().strip_prefix('#')?)
}

/// Parse exactly six ASCII hex digits with no prefix or whitespace.
pub fn parse_digits(hex: &str) -> Option<u32> {
    (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(hex, 16).ok())
        .flatten()
}

pub fn hex(rgb: u32) -> String {
    format!("#{:06x}", rgb & 0xffffff)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_keeps_hue_when_out_of_gamut() {
        for color in [0x4446c9, 0xf6f6f7, 0x18181c, 0x9ee6be, 0x8e3e26, 0xff0000] {
            let c = oklch(color);
            let back = rgb(c.l, c.c, c.h);
            let close = |shift: u32| ((back >> shift) & 255).abs_diff((color >> shift) & 255) <= 1;
            assert!(
                close(16) && close(8) && close(0),
                "{color:06x} -> {back:06x}"
            );
        }
        // A chroma no sRGB color has at this lightness: same hue, less chroma.
        let vivid = oklch(rgb(0.6, 0.5, 250.0));
        assert!((vivid.h - 250.0).abs() < 2.0, "{vivid:?}");
        assert!((vivid.l - 0.6).abs() < 0.01, "{vivid:?}");
    }

    #[test]
    fn legible_reaches_the_ratio_or_ends_at_black_or_white() {
        let surfaces = [0xffffff, 0xeeeeee];
        let fixed = legible(0xaaaaff, &surfaces, 4.5, false);
        assert!(least(fixed, &surfaces) >= 4.5);
        assert_eq!(legible(0x777777, &[0x777777], 21.0, true), 0xffffff);
        assert!(ratio(ink_on(0x4446c9), 0x4446c9) >= 4.5);
        assert!(ratio(ink_on(0x9ee6be), 0x9ee6be) >= 4.5);
        assert!(ratio(ink_on(0x767676), 0x767676) >= 4.5);
    }

    #[test]
    fn channel_encoding_round_trips() {
        for byte in 0..=255 {
            let value = (byte << 16) | ((255 - byte) << 8) | byte;
            assert_eq!(pack(channels(value)), value);
        }
        assert_eq!(pack([-1.0, 0.5, 1.5]), 0x0080ff);
        assert_eq!(parse_digits("aB0123"), Some(0xab0123));
        for invalid in ["+abcde", "#abcde", " abcd ", "1234567", "１２３"] {
            assert_eq!(parse_digits(invalid), None);
        }
    }

    #[test]
    fn hex_text_is_strict() {
        assert_eq!(parse_hex("#4446C9"), Some(0x4446c9));
        assert_eq!(parse_hex("4446c9"), None);
        assert_eq!(parse_hex("#4446c"), None);
        assert_eq!(parse_hex("#+446c9"), None);
        assert_eq!(hex(0x0a0b0c), "#0a0b0c");
    }
}
