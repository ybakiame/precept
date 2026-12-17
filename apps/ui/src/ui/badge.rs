//! The app's `Badge`: a short state, count or classification for rapid scanning.
//! Most badges stay neutral; semantic colors are reserved for states that truly
//! carry success, warning, destructive or informational meaning. The label text
//! always carries the state, so meaning never rests on color alone.
use super::prelude::*;

pub use shared_ui::status::BadgeTone as BadgeVariant;
/// A badge builder; create it with [`badge`].
pub struct Badge {
    model: Signal<Model>,
    label: SharedString,
    variant: BadgeVariant,
}

/// A neutral badge with a static label.
pub fn badge(model: Signal<Model>, label: impl Into<SharedString>) -> Badge {
    Badge {
        model,
        label: label.into(),
        variant: BadgeVariant::Neutral,
    }
}

impl Badge {
    /// Its meaning (neutral, info, success, warning, danger).
    pub fn variant(mut self, variant: BadgeVariant) -> Self {
        self.variant = variant;
        self
    }
}

impl IntoElement for Badge {
    fn into_element(self) -> AnyElement {
        shared_ui::status::badge(
            self.label,
            self.variant,
            move || super::tokens::surface_palette(self.model),
            scale::radius::small,
        )
    }
}
