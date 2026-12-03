//! Bundled typography assets and fallback lists.
//!
//! Ships Latin weights of IBM Plex Sans (`400`/`500`/`600`) and JetBrains Mono
//! (`400`/`500`) as WOFF2 files (SIL OFL-1.1) and relies on the platform font
//! fallback chain for CJK glyphs so the binary stays lean without sacrificing
//! crisp UI typography across Windows, Linux, and macOS.

/// Default UI font family stack: bundled IBM Plex Sans with CJK system fallbacks.
pub const UI_SANS: &str =
    "IBM Plex Sans, 'Microsoft YaHei UI', 'PingFang SC', 'Noto Sans CJK SC', sans-serif";

/// Monospace font family stack: bundled JetBrains Mono with system fallbacks.
pub const UI_MONO: &str = "JetBrains Mono, 'Cascadia Mono', 'Noto Sans Mono CJK SC', monospace";

const IBM_PLEX_SANS_REGULAR: &[u8] = include_bytes!("../../assets/fonts/IBMPlexSans-Regular.woff2");
const IBM_PLEX_SANS_MEDIUM: &[u8] = include_bytes!("../../assets/fonts/IBMPlexSans-Medium.woff2");
const IBM_PLEX_SANS_SEMIBOLD: &[u8] =
    include_bytes!("../../assets/fonts/IBMPlexSans-SemiBold.woff2");
const JETBRAINS_MONO_REGULAR: &[u8] =
    include_bytes!("../../assets/fonts/JetBrainsMono-Regular.woff2");
const JETBRAINS_MONO_MEDIUM: &[u8] =
    include_bytes!("../../assets/fonts/JetBrainsMono-Medium.woff2");

const EMBEDDED_FONTS: [&[u8]; 5] = [
    IBM_PLEX_SANS_REGULAR,
    IBM_PLEX_SANS_MEDIUM,
    IBM_PLEX_SANS_SEMIBOLD,
    JETBRAINS_MONO_REGULAR,
    JETBRAINS_MONO_MEDIUM,
];

/// Registers all embedded WOFF2 font faces with the active NSH engine process.
/// Calling this multiple times is safe and idempotent.
pub fn install() {
    for bytes in EMBEDDED_FONTS {
        drop(nsh_core::prelude::register_font(bytes.to_vec()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_fonts_decode_with_expected_families() {
        for bytes in [
            IBM_PLEX_SANS_REGULAR,
            IBM_PLEX_SANS_MEDIUM,
            IBM_PLEX_SANS_SEMIBOLD,
        ] {
            assert_eq!(nsh_core::font_family(bytes).as_deref(), Ok("IBM Plex Sans"));
        }
        for bytes in [JETBRAINS_MONO_REGULAR, JETBRAINS_MONO_MEDIUM] {
            assert_eq!(
                nsh_core::font_family(bytes).as_deref(),
                Ok("JetBrains Mono")
            );
        }
    }
}
