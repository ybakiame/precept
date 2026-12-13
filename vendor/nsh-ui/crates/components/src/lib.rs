//! Shared NSH presentation. The underlying tab or radio retains keyboard and accessibility semantics.
use nsh_core::element::ComponentBuilder;
use nsh_core::prelude::Styled;
pub use nsh_ui_theme::{SegmentColors, Selection, mix};

/// Center the contents and resolve pointer states from the live palette.
pub fn segment<C: Styled + ComponentBuilder>(
    control: C,
    selection: Selection,
    selected: impl Fn() -> bool + Clone + 'static,
    colors: impl Fn() -> SegmentColors + Clone + 'static,
) -> C {
    let hover_selected = selected.clone();
    let hover_colors = colors.clone();
    control
        .items_center()
        .justify_center()
        .transition_colors()
        .hover(move |s| s.bg(move || hover_colors().fill(selection, hover_selected(), false)))
        .active(move |s| s.bg(move || colors().fill(selection, selected(), true)))
}
