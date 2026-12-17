//! Hairline lists, list rows, fact strips and attention rows.
//!
//! Built on [`super::surface::list_surface`] (`tokens::canvas_panel`, hairline
//! edge, `CONTAINER` radius) so every collection stays translucent over a
//! window material and separates items with hairlines instead of nested cards.
use super::prelude::*;
use super::surface::list_surface;
use super::tokens::{tint, wash};
use super::{ButtonVariant, Status, button};
use std::rc::Rc;

type StateFn = Rc<dyn Fn() -> bool>;
type PressFn = Rc<dyn Fn()>;
type LabelFn = Rc<dyn Fn() -> SharedString>;

#[cfg(target_os = "windows")]
fn windows_keyboard_ref(on_press: PressFn) -> ElementRef {
    let reference = element_ref();
    super::button::activate_on_keys(reference, || true, move || on_press());
    reference
}

/// One `canvas_panel` container whose rows are separated by hairlines.
pub struct List {
    model: Signal<Model>,
    rows: Vec<AnyElement>,
    test_id: Option<&'static str>,
}

/// An empty hairline list container.
pub fn list(model: Signal<Model>) -> List {
    List {
        model,
        rows: Vec::new(),
        test_id: None,
    }
}

impl List {
    /// Stable automation id on the list container.
    pub fn test_id(mut self, id: &'static str) -> Self {
        self.test_id = Some(id);
        self
    }
    /// Append one row, separated from any preceding row by a top hairline.
    pub fn row(mut self, row: impl IntoElement) -> Self {
        let divided = !self.rows.is_empty();
        let model = self.model;
        if divided {
            self.rows.push(shared_ui::chrome::hairline_h(move || {
                super::tokens::surface_palette(model)
            }));
        }
        let wrapped = row.into_element();
        self.rows.push(wrapped);
        self
    }
    /// Append a 12/600 muted group header row on a faint inset tint.
    pub fn group_header(self, label: impl Into<SharedString>) -> Self {
        let label = label.into();
        self.group_header_fn(move || label.clone())
    }
    /// Append a reactive group header row.
    pub fn group_header_fn(self, label: impl Fn() -> SharedString + 'static) -> Self {
        let model = self.model;
        self.row(list_group_header_fn(model, label, None))
    }
}

/// Standalone 12/600 muted group header row on a faint inset tint (for use
/// inside [`List`] or virtualized lists).
pub fn list_group_header(
    model: Signal<Model>,
    label: impl Into<SharedString>,
    trailing: Option<AnyElement>,
) -> AnyElement {
    let label = label.into();
    list_group_header_fn(model, move || label.clone(), trailing)
}

fn list_group_header_fn(
    model: Signal<Model>,
    label: impl Fn() -> SharedString + 'static,
    trailing: Option<AnyElement>,
) -> AnyElement {
    shared_ui::list::list_group_header(
        move || super::tokens::surface_palette(model),
        label,
        trailing,
    )
}

impl IntoElement for List {
    fn into_element(self) -> AnyElement {
        let mut container = list_surface(self.model).children(self.rows);
        if let Some(id) = self.test_id {
            container = container.test_id(id);
        }
        container.into_element()
    }
}

/// One row inside a [`List`]: 12×16 padding (or 8×16 when compact), optional
/// hover wash, selection fill (`inset`) and interactive activation.
pub struct ListRow {
    model: Signal<Model>,
    children: Vec<AnyElement>,
    align_start: bool,
    compact: bool,
    inline: bool,
    details: Option<SharedString>,
    warning_tint: bool,
    selected: StateFn,
    on_press: Option<PressFn>,
    spoken: Option<LabelFn>,
    test_id: Option<&'static str>,
}

/// A list row with default center alignment and 12×16 padding.
pub fn list_row(model: Signal<Model>) -> ListRow {
    ListRow {
        model,
        children: Vec::new(),
        align_start: false,
        compact: false,
        inline: false,
        details: None,
        warning_tint: false,
        selected: Rc::new(|| false),
        on_press: None,
        spoken: None,
        test_id: None,
    }
}

impl ListRow {
    /// Align row children to the top (for multi-line rows).
    pub fn align_start(mut self) -> Self {
        self.align_start = true;
        self
    }
    /// Tighter vertical padding (`py_2`) for dense one-line table/list rows.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }
    /// A row's main button beside independent controls in another list row.
    pub fn inline(mut self) -> Self {
        self.inline = true;
        self
    }
    /// Supplementary text shown in a tooltip and read by assistive technology.
    pub fn details(mut self, text: impl Into<SharedString>) -> Self {
        self.details = Some(text.into());
        self
    }
    /// Subtle warning tint background (for disputed notes or items needing review).
    pub fn warning_tint(mut self) -> Self {
        self.warning_tint = true;
        self
    }
    /// Mark this row selected (`inset` fill).
    pub fn selected(mut self, selected: impl Fn() -> bool + 'static) -> Self {
        self.selected = Rc::new(selected);
        self
    }
    /// Make the whole row an interactive button with hover wash and keyboard focus.
    pub fn on_press(mut self, on_press: impl Fn() + 'static) -> Self {
        self.on_press = Some(Rc::new(on_press));
        self
    }
    /// Accessible name for an interactive row.
    pub fn spoken(mut self, spoken: impl Fn() -> SharedString + 'static) -> Self {
        self.spoken = Some(Rc::new(spoken));
        self
    }
    /// Stable automation id.
    pub fn test_id(mut self, id: &'static str) -> Self {
        self.test_id = Some(id);
        self
    }
    /// Add a child to the horizontal row layout.
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_element());
        self
    }
    /// Add a non-shrinking trailing element to the row.
    pub fn trailing(mut self, trailing: impl IntoElement) -> Self {
        self.children
            .push(view().flex_shrink_0().child(trailing).into_element());
        self
    }
}

impl IntoElement for ListRow {
    fn into_element(self) -> AnyElement {
        let model = self.model;
        let selected = self.selected;
        let align_start = self.align_start;
        let compact = self.compact;
        let inline = self.inline;
        let warning_tint = self.warning_tint;
        if let Some(on_press) = self.on_press {
            let selected_bg = selected.clone();
            let press_cb = on_press.clone();
            #[cfg(target_os = "windows")]
            let keyboard_ref = windows_keyboard_ref(on_press);
            let mut row = base_button();
            if let Some(id) = self.test_id {
                row = row.test_id(id);
            }
            if let Some(spoken) = self.spoken {
                row = row.accessibility_label(move || Some(spoken()));
            }
            if let Some(detail) = self.details {
                row = row
                    .accessibility_description(detail.clone())
                    .tooltip(super::tooltip(
                        model,
                        text(detail).text_size(scale::text::sized(scale::text::CAPTION)),
                    ));
            }
            let row = row
                .min_w_0()
                .flex_row()
                .gap_3()
                .style_when(move || inline, |s| s.flex_1().py_1())
                .style_when(move || !inline, |s| s.w_full().px_4())
                .style_when(move || !inline && compact, |s| s.py_2())
                .style_when(move || !inline && !compact, |s| s.py_3())
                .style_when(move || align_start, |s| s.items_start())
                .style_when(move || !align_start, |s| s.items_center())
                .selected(move || selected())
                .bg(move || {
                    let p = palette(model);
                    if selected_bg() {
                        p.inset
                    } else if warning_tint {
                        p.warning.opacity(0.06)
                    } else {
                        p.panel.opacity(0.0)
                    }
                })
                .hover(move |s| s.bg(move || palette(model).text.opacity(wash::HOVER)))
                .active(move |s| s.bg(move || palette(model).text.opacity(wash::PRESS)))
                .focus_visible(move |s| {
                    s.ring(px(2.0))
                        .ring_color(move || palette(model).primary.opacity(0.55))
                })
                .on_press(move || press_cb());
            #[cfg(target_os = "windows")]
            let row = row.element_ref(&keyboard_ref);
            return motion::feedback(row).children(self.children).into_element();
        }
        if self.details.is_none() {
            let mut row = shared_ui::list::list_row(move || super::tokens::surface_palette(model))
                .selected(move || selected());
            if compact {
                row = row.compact();
            }
            if align_start {
                row = row.align_start();
            }
            if warning_tint {
                row = row.warning_tint();
            }
            if let Some(id) = self.test_id {
                row = row.test_id(id);
            }
            for child in self.children {
                row = row.child(child);
            }
            return row.into_element();
        }
        let mut row = view()
            .w_full()
            .min_w_0()
            .flex_row()
            .gap_3()
            .px_4()
            .style_when(move || compact, |s| s.py_2())
            .style_when(move || !compact, |s| s.py_3())
            .style_when(move || align_start, |s| s.items_start())
            .style_when(move || !align_start, |s| s.items_center())
            .bg(move || {
                let p = palette(model);
                if selected() {
                    p.inset
                } else if warning_tint {
                    p.warning.opacity(0.06)
                } else {
                    p.panel.opacity(0.0)
                }
            });
        if let Some(id) = self.test_id {
            row = row.test_id(id);
        }
        if let Some(detail) = self.details {
            row = row
                .focusable(true)
                .focus_visible(move |s| s.ring(px(2.0)).ring_color(palette(model).primary))
                .accessibility_description(detail.clone())
                .tooltip(super::tooltip(
                    model,
                    text(detail).text_size(scale::text::sized(scale::text::CAPTION)),
                ));
        }
        row.children(self.children).into_element()
    }
}

/// The tone of an [`AttentionRow`]'s 32px tinted icon disc.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AttentionTone {
    Accent,
    Warning,
    Neutral,
}

/// One row of the Dashboard's attention list: 32px tinted icon disc, title +
/// one detail line, and one trailing action button.
pub struct AttentionRow {
    model: Signal<Model>,
    icon: &'static str,
    tone: AttentionTone,
    title: SharedString,
    detail: SharedString,
    action_label: SharedString,
    on_action: PressFn,
    primary: bool,
    action_id: Option<&'static str>,
}

/// Create an attention row ready to place inside [`list`].
pub fn attention_row(
    model: Signal<Model>,
    icon: &'static str,
    tone: AttentionTone,
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    action_label: impl Into<SharedString>,
    on_action: impl Fn() + 'static,
) -> AttentionRow {
    AttentionRow {
        model,
        icon,
        tone,
        title: title.into(),
        detail: detail.into(),
        action_label: action_label.into(),
        on_action: Rc::new(on_action),
        primary: false,
        action_id: None,
    }
}

impl AttentionRow {
    /// Promote this row's action to Primary (only the first attention row).
    pub fn primary(mut self, primary: bool) -> Self {
        self.primary = primary;
        self
    }
    /// Stable automation id on the trailing action button.
    pub fn action_id(mut self, id: &'static str) -> Self {
        self.action_id = Some(id);
        self
    }
}

impl IntoElement for AttentionRow {
    fn into_element(self) -> AnyElement {
        let model = self.model;
        let tone = self.tone;
        let disc = view()
            .size(px(scale::disc::ROW))
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .rounded(px(scale::radius::PILL))
            .bg(move || {
                let p = palette(model);
                match tone {
                    AttentionTone::Accent => p.primary.opacity(tint::REST),
                    AttentionTone::Warning => p.warning.opacity(tint::REST),
                    AttentionTone::Neutral => p.inset,
                }
            })
            .text_color(move || {
                let p = palette(model);
                match tone {
                    AttentionTone::Accent => p.primary,
                    AttentionTone::Warning => p.warning,
                    AttentionTone::Neutral => p.muted,
                }
            })
            .child(icon::glyph(self.icon, scale::icon::MD));

        let copy = view()
            .flex_1()
            .min_w_0()
            .gap_0p5()
            .child(
                text(self.title)
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(scale::text::sized(scale::text::BODY))
                    .text_color(move || palette(model).text),
            )
            .child(
                text(self.detail)
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .text_color(move || palette(model).muted),
            );

        let on_action = self.on_action;
        let mut act = button(model, self.action_label)
            .variant(if self.primary {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Default
            })
            .on_press(move || on_action());
        if let Some(id) = self.action_id {
            act = act.test_id(id);
        }

        list_row(model)
            .child(disc)
            .child(copy)
            .child(view().flex_shrink_0().child(act))
            .into_element()
    }
}

/// One cell of a [`FactStrip`]: caption label, 20/600 value (optional status
/// dot), caption detail (optional mono), and optional press action.
pub struct Fact {
    label: SharedString,
    value: SharedString,
    detail: SharedString,
    detail_mono: bool,
    status: Option<Status>,
    on_press: Option<PressFn>,
    test_id: Option<&'static str>,
}

/// Create a fact with its caption label and 20/600 value.
pub fn fact(label: impl Into<SharedString>, value: impl Into<SharedString>) -> Fact {
    Fact {
        label: label.into(),
        value: value.into(),
        detail: SharedString::default(),
        detail_mono: false,
        status: None,
        on_press: None,
        test_id: None,
    }
}

impl Fact {
    /// Muted caption detail line under the value.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = detail.into();
        self
    }
    /// Render the detail line in monospace (e.g. branch and short commit).
    pub fn detail_mono(mut self) -> Self {
        self.detail_mono = true;
        self
    }
    /// Render a status dot beside the value (e.g. Pre-tool gate On/Off).
    pub fn status(mut self, status: Status) -> Self {
        self.status = Some(status);
        self
    }
    /// Make this fact a button opening its page.
    pub fn on_press(mut self, on_press: impl Fn() + 'static) -> Self {
        self.on_press = Some(Rc::new(on_press));
        self
    }
    /// Stable automation id.
    pub fn test_id(mut self, id: &'static str) -> Self {
        self.test_id = Some(id);
        self
    }
}

/// N equal facts in one list container separated by vertical hairlines.
pub struct FactStrip {
    model: Signal<Model>,
    facts: Vec<Fact>,
}

/// Create an empty fact strip.
pub fn fact_strip(model: Signal<Model>) -> FactStrip {
    FactStrip {
        model,
        facts: Vec::new(),
    }
}

impl FactStrip {
    /// Append one fact column.
    pub fn fact(mut self, fact: Fact) -> Self {
        self.facts.push(fact);
        self
    }
}

impl IntoElement for FactStrip {
    fn into_element(self) -> AnyElement {
        let model = self.model;
        let mut strip = shared_ui::data::fact_strip(
            move || shared_ui::SurfacePalette {
                panel: super::tokens::canvas_panel(model),
                ..super::tokens::surface_palette(model)
            },
            scale::radius::container,
        );
        for f in self.facts {
            let mut fact = shared_ui::data::fact(f.label, f.value).detail(f.detail);
            if f.detail_mono {
                fact = fact.detail_mono();
            }
            if let Some(tone) = f.status {
                fact = fact.status(tone);
            }
            if let Some(id) = f.test_id {
                fact = fact.test_id(id);
            }
            if let Some(press) = f.on_press {
                #[cfg(target_os = "windows")]
                {
                    fact = fact.focus_ref(windows_keyboard_ref(press.clone()));
                }
                fact = fact.on_press(move || press());
            }
            strip = strip.fact(fact);
        }
        strip.into_element()
    }
}
pub fn progress_bar(model: Signal<Model>, done: usize, doing: usize, todo: usize) -> AnyElement {
    shared_ui::data::progress_bar(
        move || super::tokens::surface_palette(model),
        done,
        doing,
        todo,
    )
}
pub use shared_ui::chip::ChipVariant;
/// A compact interactive chip button built on `nsh/base` button with theme
/// tokens, hover/press feedback, keyboard focus and Windows Enter/Space support.
pub struct Chip {
    model: Signal<Model>,
    label: LabelFn,
    variant: ChipVariant,
    selected: StateFn,
    trailing_icon: Option<&'static str>,
    spoken: Option<LabelFn>,
    test_id: Option<SharedString>,
    expanded: Option<Rc<dyn Fn() -> Option<bool>>>,
    focus_ref: Option<ElementRef>,
    on_press: Option<PressFn>,
}

/// Create a filter chip with a static label.
pub fn chip(model: Signal<Model>, label: impl Into<SharedString>) -> Chip {
    let label = label.into();
    Chip {
        model,
        label: Rc::new(move || label.clone()),
        variant: ChipVariant::Filter,
        selected: Rc::new(|| false),
        trailing_icon: None,
        spoken: None,
        test_id: None,
        expanded: None,
        focus_ref: None,
        on_press: None,
    }
}

impl Chip {
    pub fn variant(mut self, variant: ChipVariant) -> Self {
        self.variant = variant;
        self
    }
    pub fn label_fn(mut self, label: impl Fn() -> SharedString + 'static) -> Self {
        self.label = Rc::new(label);
        self
    }
    pub fn selected(mut self, selected: impl Fn() -> bool + 'static) -> Self {
        self.selected = Rc::new(selected);
        self
    }
    pub fn trailing_icon(mut self, path: &'static str) -> Self {
        self.trailing_icon = Some(path);
        self
    }
    pub fn spoken(mut self, spoken: impl Fn() -> SharedString + 'static) -> Self {
        self.spoken = Some(Rc::new(spoken));
        self
    }
    pub fn test_id(mut self, id: impl Into<SharedString>) -> Self {
        self.test_id = Some(id.into());
        self
    }
    pub fn expanded(mut self, expanded: impl Fn() -> Option<bool> + 'static) -> Self {
        self.expanded = Some(Rc::new(expanded));
        self
    }
    pub(crate) fn focus_ref(mut self, reference: ElementRef) -> Self {
        self.focus_ref = Some(reference);
        self
    }
    pub fn on_press(mut self, on_press: impl Fn() + 'static) -> Self {
        self.on_press = Some(Rc::new(on_press));
        self
    }
}

impl IntoElement for Chip {
    fn into_element(self) -> AnyElement {
        let model = self.model;
        let label = self.label;
        let selected = self.selected;
        let mut chip = shared_ui::chip::chip(
            move || super::tokens::surface_palette(model),
            "",
            scale::radius::control,
        )
        .variant(self.variant)
        .label_fn(move || label())
        .selected(move || selected());
        if let Some(f) = self.spoken {
            chip = chip.spoken(move || f());
        }
        if let Some(f) = self.expanded {
            chip = chip.expanded(move || f());
        }
        if let Some(id) = self.test_id {
            chip = chip.test_id(id);
        }
        if let Some(icon) = self.trailing_icon {
            chip = chip.trailing_icon(icon);
        }
        #[cfg(target_os = "windows")]
        let focus = match (self.focus_ref, self.on_press.clone()) {
            (Some(reference), Some(press)) => {
                super::button::activate_on_keys(reference, || true, move || press());
                Some(reference)
            }
            (None, Some(press)) => Some(windows_keyboard_ref(press)),
            (reference, None) => reference,
        };
        #[cfg(not(target_os = "windows"))]
        let focus = self.focus_ref;
        if let Some(reference) = focus {
            chip = chip.focus_ref(reference);
        }
        if let Some(press) = self.on_press {
            chip = chip.on_press(move || press());
        }
        chip.into_element()
    }
}
