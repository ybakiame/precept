//! The app's motion tokens and the helpers that build control motion from them.
//!
//! Motion explains a change; it is never ambient decoration. Durations,
//! easings, distances and scales live here, beside the theme, so every control
//! moves with one character. Every helper honors `reduce_motion()`: durations
//! collapse to zero and scales rest at 1, so each state stays understandable
//! with all motion off.
use nsh_core::prelude::*;

pub use shared_ui::motion::{
    BASE_MS as BASE, DIALOG_RISE_PT as RISE, FAST_MS as FAST, ICON_PRESS, INSTANT_MS as INSTANT,
    PRESS, SLOW_MS as SLOW,
};
use shared_ui::motion::{duration, press_scale};

/// The soft settle curve for presses (`cubic-bezier(0.22, 1, 0.36, 1)`), an
/// ease-out family that also suits a hover wash coming to rest.
pub const SETTLE: (f32, f32, f32, f32) = (0.22, 1.0, 0.36, 1.0);

/// A popup's entrance scale.
pub const ENTER: f32 = 0.97;

/// A transition duration that collapses to zero under reduced motion.
pub fn ms(token: f32) -> impl Fn() -> f32 {
    move || duration(token, reduce_motion())
}

/// A press scale that rests at 1 under reduced motion.
pub fn press() -> impl Fn() -> f32 {
    move || press_scale(PRESS, true, reduce_motion())
}

/// An icon button's press scale; rests at 1 under reduced motion.
pub fn icon_press() -> impl Fn() -> f32 {
    move || press_scale(ICON_PRESS, true, reduce_motion())
}

/// Layered pointer feedback for a control: its hover wash, press scale and
/// focus ring animate on the soft settle. Colors, opacity and transforms move;
/// layout never does.
pub fn feedback<S: Styled>(s: S) -> S {
    s.transition()
        .duration(ms(FAST))
        .ease_bezier(SETTLE.0, SETTLE.1, SETTLE.2, SETTLE.3)
}

/// A popup growing from where it belongs: scale up from [`ENTER`], rise
/// [`RISE`] points and fade in, on `slow` ease-out. Lands at rest under
/// reduced motion. Create it once in a component body and bind it with
/// `bind_motion`.
pub fn grow() -> Motion {
    motion().entering(
        MotionSpec::new(KeyframeTiming::new(SLOW).easing(Easing::EaseOut))
            .values(MotionChannel::Scale, [ENTER, 1.0])
            .values(MotionChannel::TranslateY, [RISE, 0.0])
            .values(MotionChannel::Opacity, [0.0, 1.0]),
    )
}

/// A scrim fading in on `fast` ease-out. Lands at rest under reduced motion.
pub fn scrim() -> Motion {
    motion().entering(
        MotionSpec::new(KeyframeTiming::new(FAST).easing(Easing::EaseOut))
            .values(MotionChannel::Opacity, [0.0, 1.0]),
    )
}

/// A small acknowledgement growing in (a step's done check): scale from a
/// quarter and fade in on `base`, the soft settle. Lands at rest under reduced
/// motion. Create it when the element appears and bind it with `bind_motion`.
pub fn pop() -> Motion {
    motion().entering(
        MotionSpec::new(KeyframeTiming::new(BASE).easing(Easing::EaseOut))
            .values(MotionChannel::Scale, [0.25, 1.0])
            .values(MotionChannel::Opacity, [0.0, 1.0]),
    )
}

/// A page title arriving when the destination changes: a short rise, so a
/// page change reads as one. Movement only, like [`arrive`]. Lands at rest
/// under reduced motion.
pub fn page() -> Motion {
    motion().entering(
        MotionSpec::new(KeyframeTiming::new(FAST).easing(Easing::EaseOut))
            .values(MotionChannel::TranslateY, [4.0, 0.0]),
    )
}

/// A result arriving in place (a check's outcome): fade in rising 4 points,
/// `base`, ease-out. Lands at rest under reduced motion. Create it when the
/// result is built (in the `dynamic` that rebuilds it), so it plays once per
/// new result.
pub fn reveal() -> Motion {
    motion().entering(
        MotionSpec::new(KeyframeTiming::new(BASE).easing(Easing::EaseOut))
            .values(MotionChannel::Opacity, [0.0, 1.0])
            .values(MotionChannel::TranslateY, [4.0, 0.0]),
    )
}
