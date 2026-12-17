use super::prelude::*;
pub use shared_ui::callout::CalloutTone;
pub fn callout(
    model: Signal<Model>,
    title: impl IntoReactive<SharedString>,
) -> shared_ui::callout::Callout<impl shared_ui::Palette> {
    shared_ui::callout::callout(
        move || super::tokens::surface_palette(model),
        title,
        scale::radius::control,
    )
}
