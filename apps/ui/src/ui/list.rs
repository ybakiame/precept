//! Hairline lists, list rows, fact strips and attention rows.
//!
//! Built on [`super::surface::list_surface`] (`tokens::canvas_panel`, hairline
//! edge, `CONTAINER` radius) so every collection stays translucent over a
//! window material and separates items with hairlines instead of nested cards.
use super::prelude::*;
use super::surface::list_surface;
use super::tokens::{tint, wash};
use super::{ButtonVariant, Status, button, status_dot};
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
        let wrapped = if divided {
            view()
                .border_t_1()
                .border_color(move || palette(model).hairline)
                .child(row)
                .into_element()
        } else {
            row.into_element()
        };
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
    let mut header = view()
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
        .px_4()
        .py_2()
        .bg(move || palette(model).inset.opacity(0.45))
        .child(
            text(label)
                .role(AccessibilityRole::Header)
                .text_size(scale::text::sized(scale::text::CAPTION))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || palette(model).muted),
        );
    if let Some(trailing) = trailing {
        header = header.child(trailing);
    }
    header.into_element()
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

const STRIP_WIDE_MIN: f32 = 960.0;

fn render_fact(model: Signal<Model>, f: Fact) -> AnyElement {
    // A value longer than its column truncates rather than running into the
    // next one; facts keep values short and put sentences in the detail.
    let mut val_row = view().flex_row().items_center().gap_2().w_full().min_w_0();
    if let Some(dot) = f.status {
        val_row = val_row.child(status_dot(model, move || dot));
    }
    val_row = val_row.child(
        text(f.value.clone())
            .tabular_nums()
            .text_size(scale::text::sized(scale::text::TITLE))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(move || palette(model).text)
            .min_w_0()
            .truncate(),
    );
    let mut detail_text = text(f.detail.clone())
        .text_size(scale::text::sized(scale::text::CAPTION))
        .text_color(move || palette(model).muted)
        .truncate();
    if f.detail_mono {
        detail_text = detail_text.font_family(super::fonts::UI_MONO);
    }
    let body = view()
        .w_full()
        .gap_0p5()
        .child(
            text(f.label.clone())
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
        .child(val_row)
        .child(detail_text);

    if let Some(on_press) = f.on_press {
        let spoken: SharedString = if f.detail.is_empty() {
            format!("{}: {}", f.label, f.value).into()
        } else {
            format!("{}: {}, {}", f.label, f.value, f.detail).into()
        };
        let press_cb = on_press.clone();
        #[cfg(target_os = "windows")]
        let keyboard_ref = windows_keyboard_ref(on_press);
        let mut cell = base_button();
        if let Some(id) = f.test_id {
            cell = cell.test_id(id);
        }
        let cell = cell
            .accessibility_label(move || Some(spoken.clone()))
            .w_full()
            .h_full()
            .px_4()
            .py(px(14.0))
            .items_start()
            .bg(move || palette(model).panel.opacity(0.0))
            .hover(move |s| s.bg(move || palette(model).text.opacity(wash::HOVER)))
            .active(move |s| s.bg(move || palette(model).text.opacity(wash::PRESS)))
            .focus_visible(move |s| {
                s.ring(px(2.0))
                    .ring_color(move || palette(model).primary.opacity(0.55))
            })
            .on_press(move || press_cb())
            .child(body);
        #[cfg(target_os = "windows")]
        let cell = cell.element_ref(&keyboard_ref);
        return motion::feedback(cell).into_element();
    }

    let mut cell = view().w_full().h_full().px_4().py(px(14.0)).child(body);
    if let Some(id) = f.test_id {
        cell = cell.test_id(id);
    }
    cell.into_element()
}

impl IntoElement for FactStrip {
    fn into_element(self) -> AnyElement {
        let model = self.model;
        let container = list_surface(model);
        let facts: Vec<AnyElement> = self
            .facts
            .into_iter()
            .map(|f| render_fact(model, f))
            .collect();
        if window().width.0 < STRIP_WIDE_MIN && facts.len() > 2 {
            let mut body = container;
            let mut iter = facts.into_iter();
            let mut row_idx = 0usize;
            while let Some(left) = iter.next() {
                let mut row = view()
                    .flex_row()
                    .items_stretch()
                    .child(view().flex_1().min_w_0().child(left));
                if let Some(right) = iter.next() {
                    row = row.child(
                        view()
                            .flex_1()
                            .min_w_0()
                            .border_l_1()
                            .border_color(move || palette(model).hairline)
                            .child(right),
                    );
                }
                if row_idx > 0 {
                    row = row
                        .border_t_1()
                        .border_color(move || palette(model).hairline);
                }
                body = body.child(row);
                row_idx += 1;
            }
            return body.into_element();
        }
        let mut row = view().flex_row().items_stretch();
        for (idx, cell) in facts.into_iter().enumerate() {
            let mut col = view().flex_1().min_w_0().child(cell);
            if idx > 0 {
                col = col
                    .border_l_1()
                    .border_color(move || palette(model).hairline);
            }
            row = row.child(col);
        }
        container.child(row).into_element()
    }
}

const MAX_PROGRESS_SEGMENTS: usize = 24;

/// A segmented work-session progress bar (`done` in `success`, `doing` in
/// `primary`, `todo` in `inset`), shared by Dashboard and Activity → Sessions.
/// Decorative to screen readers; pair with the counts caption beside it.
pub fn progress_bar(model: Signal<Model>, done: usize, doing: usize, todo: usize) -> AnyElement {
    let total = done + doing + todo;
    if total == 0 {
        return super::nothing();
    }
    let (s_done, s_doing, s_todo) = if total <= MAX_PROGRESS_SEGMENTS {
        (done, doing, todo)
    } else {
        let scale = |n: usize| (n * MAX_PROGRESS_SEGMENTS).div_ceil(total);
        let d = scale(done).min(MAX_PROGRESS_SEGMENTS);
        let a = scale(doing).min(MAX_PROGRESS_SEGMENTS.saturating_sub(d));
        let t = MAX_PROGRESS_SEGMENTS.saturating_sub(d + a);
        (d, a, t)
    };
    let seg = |color: fn(super::tokens::Palette) -> AdaptiveColor| {
        view()
            .flex_1()
            .h_full()
            .rounded(px(2.0))
            .bg(move || color(palette(model)))
            .into_element()
    };
    view()
        .flex_row()
        .gap(px(3.0))
        .h(px(4.0))
        .w(px(120.0))
        .flex_shrink_0()
        .accessibility_elements_hidden(true)
        .children((0..s_done).map(|_| seg(|p| p.success)))
        .children((0..s_doing).map(|_| seg(|p| p.primary)))
        .children((0..s_todo).map(|_| seg(|p| p.inset)))
        .into_element()
}

/// The visual role of a [`Chip`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ChipVariant {
    /// Pill filter chip (e.g. Rules `Applies · 10` / `Off · 7` / `Overridden · 0`).
    Filter,
    /// Quiet bordered add/action chip (e.g. Agents `Not set up` harness chips).
    Add,
}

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
        let variant = self.variant;
        let selected = self.selected;
        let (sel_bg, sel_border, sel_text, sel_a11y) = (
            selected.clone(),
            selected.clone(),
            selected.clone(),
            selected,
        );
        let label_text = self.label.clone();
        let spoken = self.spoken.unwrap_or(self.label);
        let press_cb = self.on_press.clone();
        #[cfg(target_os = "windows")]
        let keyboard_ref = match (self.focus_ref, self.on_press) {
            (Some(reference), Some(press)) => {
                super::button::activate_on_keys(reference, || true, move || press());
                Some(reference)
            }
            (Some(reference), None) => Some(reference),
            (None, Some(press)) => Some(windows_keyboard_ref(press)),
            (None, None) => None,
        };
        #[cfg(not(target_os = "windows"))]
        let focus_ref = self.focus_ref;

        let mut btn = base_button();
        if let Some(id) = self.test_id {
            btn = btn.test_id(&id);
        }
        if let Some(expanded) = self.expanded {
            btn = btn.expanded(move || expanded());
        }
        let radius = move || match variant {
            ChipVariant::Filter => px(scale::radius::PILL).into(),
            ChipVariant::Add => scale::radius::control(),
        };
        let mut content = view()
            .flex_row()
            .items_center()
            .gap_1p5()
            .child(text(move || label_text()));
        if let Some(path) = self.trailing_icon {
            content = content.child(
                view()
                    .text_color(move || palette(model).muted)
                    .child(icon::glyph(path, scale::icon::SM)),
            );
        }
        let btn = btn
            .accessibility_label(move || Some(spoken()))
            .selected(move || sel_a11y())
            .border_1()
            .rounded(radius)
            .px_2p5()
            .py_0p5()
            .min_h(px(26.0))
            .justify_center()
            .text_size(scale::text::sized(scale::text::CAPTION))
            .bg(move || {
                let p = palette(model);
                match variant {
                    ChipVariant::Filter if sel_bg() => p.primary.opacity(0.10),
                    ChipVariant::Filter => p.panel.opacity(0.0),
                    ChipVariant::Add => p.panel,
                }
            })
            .border_color(move || {
                let p = palette(model);
                match variant {
                    ChipVariant::Filter if sel_border() => p.primary,
                    _ => p.hairline,
                }
            })
            .text_color(move || {
                let p = palette(model);
                match variant {
                    ChipVariant::Filter if !sel_text() => p.muted,
                    _ => p.text,
                }
            })
            .hover(move |s| {
                s.bg(move || palette(model).text.opacity(wash::HOVER))
                    .text_color(move || palette(model).text)
            })
            .active(move |s| {
                let press = motion::press();
                s.scale(press)
                    .bg(move || palette(model).text.opacity(wash::PRESS))
            })
            .focus_visible(move |s| {
                s.border_color(move || palette(model).primary)
                    .ring(px(2.0))
                    .ring_color(move || palette(model).primary.opacity(0.55))
            })
            .on_press(move || {
                if let Some(cb) = &press_cb {
                    cb();
                }
            })
            .child(content);
        #[cfg(target_os = "windows")]
        let btn = if let Some(r) = &keyboard_ref {
            btn.element_ref(r)
        } else {
            btn
        };
        #[cfg(not(target_os = "windows"))]
        let btn = if let Some(r) = &focus_ref {
            btn.element_ref(r)
        } else {
            btn
        };
        motion::feedback(btn).into_element()
    }
}
