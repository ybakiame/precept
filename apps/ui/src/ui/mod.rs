//! The app's `ui` layer: styled, reusable controls built on the semantic
//! `nsh/base` components. Every color comes from `palette(model)`, every
//! geometry from `scale`, every motion from `motion`. Features compose these
//! controls; they do not restyle base components or write colors, radii or
//! fonts. A look a feature needs becomes a new variant or size here first.
//!
//! `gallery` is a debug-only surface (mounted with `PRECEPT_UI_GALLERY`, never in
//! normal navigation) showing every control in its variants and states, in
//! light and dark.
mod prelude;

pub mod fonts;
pub mod icon;
pub(crate) mod icons;
pub mod motion;
pub mod scale;
mod status;
pub(crate) mod tokens;

mod alert_dialog;
mod badge;
mod callout;
pub use callout::{CalloutTone, callout};
mod button;
mod checkbox;
mod choice;
pub mod color;
mod diff;
mod disclosure;
mod empty;
mod field;
mod info;
mod input;
mod keycap;
mod list;
mod markdown;
mod menu;
mod nav;
mod properties;
mod radio;
mod rule_document;
mod section;
mod sheet;
mod slider;
mod surface;
mod switch;
mod tabs;
mod tag;
pub mod toast;

pub mod gallery;
mod guidance;

pub use alert_dialog::{DialogSize, DialogTone, alert_dialog, dialog};
pub use badge::{BadgeVariant, badge};
pub use button::{ButtonSize, ButtonVariant, button, copy_button, icon_button};
pub use checkbox::{CHECKBOX_SIZE, checkbox, checkbox_id};
pub use choice::choice_card;
pub use color::{color_dot, color_picker, tag_color};
pub use diff::text_diff;
pub use disclosure::disclosure;
pub use empty::empty;
pub use field::{field, setting_row};
pub use guidance::guide_step;
pub use info::{info, time_label, time_text, tooltip, with_tooltip};
pub use input::input;
pub use keycap::{key_parts, keycaps};
pub use list::{
    AttentionTone, ChipVariant, ListRow, attention_row, chip, fact, fact_strip, list,
    list_group_header, list_row, progress_bar,
};
pub use markdown::{markdown_input, markdown_view};
pub use menu::menu;
pub use nav::{
    NavIdentity, Slide, nav_group_header, nav_item, nav_item_counted, nav_item_trailing, step_item,
};
pub use properties::{Properties, properties};
pub use radio::radio_group;
pub(crate) use rule_document::{
    RuleDocumentMode, RuleReading, rule_document, rule_document_action, rule_document_errors,
    rule_document_footer_note, rule_document_header,
};
pub use section::{section, section_fn};
pub use sheet::sheet;
pub use slider::slider;
pub use status::{Status, status_dot};
pub use surface::{card, list_surface, surface};
pub use switch::{labeled_switch, quick_tile, switch, switch_id, tile_spacer};
pub use tabs::tabs;
pub use tag::{tag_editor, tag_filter_popover, tag_list};
pub use toast::{Tone, notify, toaster};

/// What a conditional part renders when it has nothing to show: not laid
/// out, so a parent's gap does not count it (an empty view would leave a
/// blank gap in every column with spacing).
pub fn nothing() -> nsh_core::prelude::AnyElement {
    use nsh_core::prelude::*;
    view().hidden().into_element()
}
