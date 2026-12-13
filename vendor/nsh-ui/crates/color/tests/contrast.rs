use nsh_ui_color::{ink_on, least, legible, ratio};

#[test]
fn reference_contrast_and_foregrounds() {
    assert_eq!(ratio(0, 0xffffff), 21.0);
    for r in (0..=255).step_by(17) {
        for g in (0..=255).step_by(17) {
            for b in (0..=255).step_by(17) {
                let fill = r << 16 | g << 8 | b;
                assert!(ratio(ink_on(fill), fill) >= 4.5, "{fill:06x}");
            }
        }
    }
}

#[test]
fn preserves_legible_colors_and_checks_every_surface_in_both_modes() {
    for (surfaces, lighter) in [([0xffffff, 0xf6f6f7], false), ([0, 0x242428], true)] {
        let text = legible(0x808080, &surfaces, 7.0, lighter);
        assert!(least(text, &surfaces) >= 7.0);
        assert_eq!(legible(text, &surfaces, 7.0, lighter), text);
    }
}

#[test]
fn fractional_channels_survive_a_round_trip() {
    let sample = [0.32145, 0.53412, 0.71234];
    let c = nsh_ui_color::from_srgb(sample);
    let result = nsh_ui_color::srgb(c.l, c.c, c.h);
    for (expected, actual) in sample.into_iter().zip(result) {
        assert!((expected - actual).abs() < 1e-6);
    }
}
