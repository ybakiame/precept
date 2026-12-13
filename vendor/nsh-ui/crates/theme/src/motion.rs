//! Shared desktop motion. Each host resolves its effective preference.
pub const INSTANT_MS: f32 = 120.0;
pub const FAST_MS: f32 = 180.0;
pub const BASE_MS: f32 = 240.0;
pub const SLOW_MS: f32 = 360.0;
pub const DIALOG_RISE_PT: f32 = 8.0;
pub const PRESS: f32 = 0.97;
pub const ICON_PRESS: f32 = 0.95;

pub fn duration(ms: f32, reduced: bool) -> f32 {
    if reduced { 0.0 } else { ms }
}

pub fn press_scale(scale: f32, pressed: bool, reduced: bool) -> f32 {
    if pressed && !reduced { scale } else { 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduced_motion_removes_transitions_and_press_transforms() {
        for ms in [INSTANT_MS, FAST_MS, BASE_MS, SLOW_MS] {
            assert_eq!(duration(ms, false), ms);
            assert_eq!(duration(ms, true), 0.0);
        }
        for scale in [PRESS, ICON_PRESS] {
            assert_eq!(press_scale(scale, true, false), scale);
            assert_eq!(press_scale(scale, true, true), 1.0);
            assert_eq!(press_scale(scale, false, false), 1.0);
        }
    }
}
