use super::prelude::*;
pub use shared_ui::status::StatusTone as Status;
pub fn status_dot(model: Signal<Model>, status: impl Fn() -> Status + 'static) -> impl IntoElement {
    shared_ui::status::status_dot(
        status,
        move || super::tokens::surface_palette(model),
        reduce_motion,
    )
}
