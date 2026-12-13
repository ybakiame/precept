use nsh_ui_palette::{
    CustomPalette, Style, ThemeId,
    oklch::{color_to_hex, color_to_oklch, contrast, oklch, rgb_hex},
    palette, resolve,
};
use std::collections::BTreeMap;

#[test]
fn paired_roles_are_unique_and_readable() {
    for id in ThemeId::ALL {
        for seed in [
            CustomPalette::default(),
            CustomPalette::deserialize("#ffffff,#ffff00,#101010,#ffffff"),
            CustomPalette::deserialize("#000000,#ff00aa,#ffffff,#cccccc"),
        ] {
            let pairs: Vec<_> = resolve(Style::Lanpath, Some(id), seed).collect();
            for dark in [false, true] {
                let raw = palette(id, seed, dark);
                let map: BTreeMap<_, _> = raw.iter().copied().collect();
                assert_eq!(map.len(), raw.len());
                assert_eq!(map.len(), pairs.len());
                for &(key, l, d) in &pairs {
                    assert_eq!(map[key], if dark { d } else { l });
                }
                assert_eq!(map["modal-scrim"].a, 0.45);
                for surface in ["background", "card", "popover", "sidebar"] {
                    for (role, min) in [
                        ("foreground", 4.5),
                        ("muted-foreground", 4.5),
                        ("ring", 3.),
                        ("input", 3.),
                    ] {
                        assert!(
                            contrast(map[role], map[surface]) >= min,
                            "{id:?} {dark} {role} {surface}"
                        );
                    }
                }
                for action in ["primary", "secondary", "accent", "destructive"] {
                    for state in ["", "-hover", "-active"] {
                        let key = format!("{action}{state}");
                        assert!(
                            contrast(map[key.as_str()], map[format!("{key}-foreground").as_str()])
                                >= 4.5,
                            "{id:?} {dark} {key}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn preset_primary_values_and_color_roundtrips() {
    for (id, light, dark) in [
        (ThemeId::Lanpath, 0x292d63, 0xa8b4f4),
        (ThemeId::Ocean, 0x245db5, 0xa9ccff),
        (ThemeId::Teal, 0x0f766e, 0x0f766e),
    ] {
        let (_, l, d) = resolve(Style::Lanpath, Some(id), Default::default())
            .find(|p| p.0 == "primary")
            .unwrap();
        assert_eq!((l, d), (rgb_hex(light), rgb_hex(dark)));
        for color in [l, d] {
            let c = color_to_oklch(color);
            assert_eq!(color_to_hex(oklch(c.l, c.c, c.h)), color_to_hex(color));
        }
    }
}

#[test]
fn style_changes_geometry_and_only_changes_automatic_colors() {
    let seed = CustomPalette::default();
    for style in Style::ALL {
        assert_eq!(Style::from_id_name(style.id_name()), style);
        for id in ThemeId::ALL {
            assert!(resolve(style, Some(id), seed).eq(resolve(Style::Lanpath, Some(id), seed)));
        }
        for dark in [false, true] {
            let map: BTreeMap<_, _> = resolve(style, None, seed)
                .map(|(key, l, d)| (key, if dark { d } else { l }))
                .collect();
            for surface in ["background", "card", "popover", "sidebar"] {
                for (role, min) in [
                    ("foreground", 4.5),
                    ("muted-foreground", 4.5),
                    ("ring", 3.),
                    ("input", 3.),
                ] {
                    assert!(
                        contrast(map[role], map[surface]) >= min,
                        "{style:?} {dark} {role} {surface}"
                    );
                }
            }
            assert!(contrast(map["primary"], map["primary-foreground"]) >= 4.5);
        }
    }
    for [a, b] in [
        [Style::Lanpath, Style::Midnight],
        [Style::Midnight, Style::Minimal],
        [Style::Lanpath, Style::Minimal],
    ] {
        assert_ne!(a.radii(), b.radii());
        assert!(!resolve(a, None, seed).eq(resolve(b, None, seed)));
    }
}

#[test]
fn custom_hex_accepts_one_optional_prefix_and_six_digits() {
    use nsh_ui_palette::oklch::parse_hex;
    for input in ["  #aBc123 ", "abc123"] {
        assert_eq!(color_to_hex(parse_hex(input).unwrap()), "#abc123");
    }
    for invalid in ["##abc123", "+12345", "#abcdef00"] {
        assert_eq!(parse_hex(invalid), None);
    }
}

#[test]
fn styles_and_operator_palettes_have_independent_stable_ids() {
    use nsh_ui_palette::{
        VisualStyle,
        operator::{CustomTheme, ThemeId, oklch::ratio},
    };
    for style in VisualStyle::ALL {
        assert_eq!(VisualStyle::from_id(style.id()), Some(style));
        let shape = style.radii();
        assert!(shape.control >= shape.small && shape.container >= 0.);
    }
    for theme in ThemeId::ALL {
        assert_eq!(ThemeId::from_id(theme.id()), Some(theme));
        for dark in [false, true] {
            let p = theme.colors(&CustomTheme::default(), dark, false);
            for surface in [p.background, p.sidebar, p.panel, p.inset, p.raised] {
                for fg in [
                    p.text, p.muted, p.accent, p.warning, p.error, p.success, p.danger,
                ] {
                    assert!(ratio(fg, surface) >= 4.5, "{theme:?} dark={dark}");
                }
                assert!(ratio(p.border, surface) >= 3.0);
            }
            assert!(
                (1.15..ratio(p.border, p.panel)).contains(&ratio(p.hairline, p.panel)),
                "{theme:?} dark={dark}"
            );
        }
    }
}

#[test]
fn automatic_support_tracks_primary_and_survives_storage() {
    use nsh_ui_palette::{CustomPalette, oklch::rgb_hex, operator::CustomTheme};
    let mut seed = CustomPalette::default();
    assert_eq!(seed.accent, None);
    assert_eq!(CustomPalette::deserialize(&seed.serialize()), seed);
    seed.accent = Some(rgb_hex(0x14b8a6));
    assert_eq!(CustomPalette::deserialize(&seed.serialize()), seed);
    let mut custom = CustomTheme::default();
    for dark in [true, false] {
        custom.support = None;
        let auto = custom.supporting_surface(dark);
        let base = custom.colors(dark);
        custom.support = Some(0x14b8a6);
        assert_ne!(auto, custom.supporting_surface(dark));
        assert_ne!(base.inset, custom.colors(dark).inset);
    }
}
