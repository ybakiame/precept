//! The app's `Tabs`: a tab list built on the semantic `nsh/base` tabs. The base
//! owns the WAI-ARIA tablist keyboard pattern (one Tab stop, arrows / Home / End
//! move between tabs, Space / Return activate) and a single selection indicator
//! that slides to the chosen tab natively, honoring reduced motion. The app
//! styles the indicator and each tab from tokens.
use super::prelude::*;
use std::rc::Rc;

type LabelFn = Rc<dyn Fn() -> SharedString>;
type StateFn = Rc<dyn Fn() -> bool>;
type PressFn = Rc<dyn Fn()>;
/// A disabled list's opacity, as for a disabled switch.
const DISABLED_OPACITY: f32 = 0.45;

/// A tab list builder; create it with [`tabs`] and add tabs in reading order.
pub struct Tabs {
    model: Signal<Model>,
    items: Vec<AnyElement>,
    disabled: Option<StateFn>,
    spoken: Option<LabelFn>,
    compact: bool,
}

/// An empty tab list with the app's sliding selection.
pub fn tabs(model: Signal<Model>) -> Tabs {
    Tabs {
        model,
        items: Vec::new(),
        disabled: None,
        spoken: None,
        compact: false,
    }
}

impl Tabs {
    /// Compact segmented control for dialog headers and inline property rows.
    /// Set before adding tabs.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }
    /// While `disabled` holds, no tab takes a press and the list is dimmed;
    /// the selection still shows. Set it before adding tabs.
    pub fn disabled(mut self, disabled: impl Fn() -> bool + 'static) -> Self {
        self.disabled = Some(Rc::new(disabled));
        self
    }

    /// The accessible name of a segmented group.
    pub fn spoken(mut self, spoken: impl Fn() -> SharedString + 'static) -> Self {
        self.spoken = Some(Rc::new(spoken));
        self
    }

    /// Add a tab with a static label, its selected state and its activation.
    pub fn add(
        self,
        label: impl Into<SharedString>,
        selected: impl Fn() -> bool + 'static,
        on_press: impl Fn() + 'static,
    ) -> Self {
        let label = label.into();
        self.add_inner(
            None,
            Rc::new(move || label.clone()),
            None,
            selected,
            on_press,
        )
    }

    /// Add a tab whose label stays current (a localized word).
    pub fn add_fn(
        self,
        label: impl Fn() -> SharedString + 'static,
        selected: impl Fn() -> bool + 'static,
        on_press: impl Fn() + 'static,
    ) -> Self {
        self.add_inner(None, Rc::new(label), None, selected, on_press)
    }

    /// Add a localized tab with a static automation id (never derived from
    /// its label), for navigation tabs that tests and UIA scripts drive.
    pub fn add_fn_id(
        self,
        id: impl Into<SharedString>,
        label: impl Fn() -> SharedString + 'static,
        selected: impl Fn() -> bool + 'static,
        on_press: impl Fn() + 'static,
    ) -> Self {
        self.add_inner(Some(id.into()), Rc::new(label), None, selected, on_press)
    }

    /// Add a localized tab with a static automation id and an optional live
    /// count shown beside the label (hidden when `None`, never shown as 0 when
    /// unobserved).
    pub fn add_fn_id_count(
        self,
        id: impl Into<SharedString>,
        label: impl Fn() -> SharedString + 'static,
        count: impl Fn() -> Option<i64> + 'static,
        selected: impl Fn() -> bool + 'static,
        on_press: impl Fn() + 'static,
    ) -> Self {
        self.add_inner(
            Some(id.into()),
            Rc::new(label),
            Some(Rc::new(count)),
            selected,
            on_press,
        )
    }

    fn add_inner(
        mut self,
        id: Option<SharedString>,
        label: LabelFn,
        count: Option<Rc<dyn Fn() -> Option<i64>>>,
        selected: impl Fn() -> bool + 'static,
        on_press: impl Fn() + 'static,
    ) -> Self {
        let model = self.model;
        let selected: StateFn = Rc::new(selected);
        let on_press: PressFn = Rc::new(on_press);
        let color_sel = selected.clone();
        let label_sel = selected.clone();
        // The label carries its own color binding instead of inheriting the
        // tab's: inherited text color did not reach labels inside a revealed
        // collapsible region (they drew in the default dark color).
        let label_color = move || {
            let p = palette(model);
            if label_sel() { p.text } else { p.muted }
        };
        let weight_sel = selected.clone();
        let a11y_label = label.clone();
        let a11y_count = count.clone();
        let compact = self.compact;
        let mut tab = base_tab()
            .selected(move || selected())
            .accessibility_label(move || {
                let name = a11y_label();
                match a11y_count.as_ref().and_then(|c| c()) {
                    Some(n) => Some(format!("{name}, {n}").into()),
                    None => Some(name),
                }
            })
            .on_press(move || on_press())
            .style_when(
                move || compact,
                |s| {
                    s.px_2p5()
                        .py_0p5()
                        .min_h(px(scale::control::SM))
                        .text_size(scale::text::sized(scale::text::CAPTION))
                },
            )
            .style_when(
                move || !compact,
                |s| {
                    s.px_3()
                        .py_1()
                        .text_size(scale::text::sized(scale::text::BODY))
                },
            )
            .rounded(px(scale::radius::SMALL))
            .transition_colors()
            .duration(motion::ms(motion::INSTANT))
            .text_color(move || {
                let p = palette(model);
                if color_sel() { p.text } else { p.muted }
            })
            .style_when(
                move || compact && weight_sel(),
                |s| s.font_weight(FontWeight::MEDIUM),
            )
            // The label colors itself, so hover is a wash on the tab.
            .hover(move |s| s.bg(mix(palette(model).background, palette(model).text, 0.05)));
        tab = if let Some(count) = count {
            let count_vis = count.clone();
            tab.child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_1p5()
                    .child(text(move || label()).text_color(label_color))
                    .child(
                        text(move || count().map(|n| n.to_string()).unwrap_or_default())
                            .tabular_nums()
                            .text_size(scale::text::sized(scale::text::CAPTION))
                            .text_color(move || palette(model).muted)
                            .style_when(move || count_vis().is_none(), |s| s.hidden()),
                    ),
            )
        } else {
            tab.child(text(move || label()).text_color(label_color))
        };
        let tab = match id {
            Some(id) => tab.test_id(&id),
            None => tab,
        };
        let tab = match self.disabled.clone() {
            Some(disabled) => tab.disabled(move || disabled()),
            None => tab,
        };
        self.items.push(tab.into_element());
        self
    }
}

impl IntoElement for Tabs {
    fn into_element(self) -> AnyElement {
        let model = self.model;
        let dimmed = self.disabled.clone();
        let compact = self.compact;
        // One silhouette: a segmented container, its inner radius concentric
        // (CONTROL − 2 ≈ SMALL), and one selection background sliding to
        // the chosen tab natively.
        base_tabs()
            .accessibility_label(move || self.spoken.as_ref().map(|spoken| spoken()))
            .flex_row()
            .flex_wrap()
            .self_start()
            .gap_0p5()
            .p_0p5()
            .rounded(px(scale::radius::CONTROL))
            .border_1()
            .border_color(move || palette(model).hairline)
            .bg(move || {
                let p = palette(model);
                if compact { p.inset } else { p.panel }
            })
            .style_when(
                move || dimmed.as_ref().is_some_and(|d| d()),
                |s| s.opacity(DISABLED_OPACITY),
            )
            .indicator_style(move |s| {
                s.top_0p5()
                    .bottom_0p5()
                    .rounded(px(scale::radius::SMALL))
                    .bg(move || {
                        let p = palette(model);
                        if compact { p.panel } else { p.inset }
                    })
                    .shadow_xs()
            })
            .children(self.items)
            .into_element()
    }
}
