//! The app's `Menu`: a labelled trigger and a list of choices on the app's one
//! popup surface. Built on the semantic `nsh/base` menu (WAI-ARIA menu button:
//! Return / Space / Down open it with focus on the first item, arrows move,
//! Escape and an outside press close it, choosing closes it; menu and menu
//! item roles). The popup grows from its trigger and leaves faster; a checked
//! choice carries its mark in a fixed lane so labels never shift.
use super::prelude::*;
use super::tokens::wash;
use nsh_base::{menu as base_menu, menu_item as base_menu_item};
use nsh_core::element::StyleRefinement;
use std::rc::Rc;

type LabelFn = Rc<dyn Fn() -> SharedString>;
type StateFn = Rc<dyn Fn() -> bool>;
type PressFn = Rc<dyn Fn()>;
type StateChangeFn = Rc<dyn Fn(bool)>;

struct Item {
    label: LabelFn,
    checked: Option<StateFn>,
    destructive: bool,
    disabled: StateFn,
    test_id: Option<&'static str>,
    on_select: PressFn,
}

/// A menu builder; create it with [`menu`] and add choices in reading order.
pub struct Menu {
    model: Signal<Model>,
    label: LabelFn,
    subtitle: Option<LabelFn>,
    spoken: Option<LabelFn>,
    leading: Option<AnyElement>,
    quiet: bool,
    test_id: Option<&'static str>,
    trigger_icon: Option<&'static str>,
    items: Vec<Item>,
    open: Option<(StateFn, StateChangeFn)>,
}

/// A menu whose full-width trigger shows `label` (the current choice).
pub fn menu(model: Signal<Model>, label: impl Fn() -> SharedString + 'static) -> Menu {
    Menu {
        model,
        label: Rc::new(label),
        subtitle: None,
        spoken: None,
        leading: None,
        quiet: false,
        test_id: None,
        trigger_icon: None,
        items: Vec::new(),
        open: None,
    }
}

impl Menu {
    /// A stable automation identifier for the trigger, independent of its label.
    pub fn test_id(mut self, id: &'static str) -> Self {
        self.test_id = Some(id);
        self
    }
    /// A muted caption line below the trigger's label (e.g. branch and worktree).
    pub fn subtitle(mut self, subtitle: impl Fn() -> SharedString + 'static) -> Self {
        self.subtitle = Some(Rc::new(subtitle));
        self
    }
    /// Spoken accessible name for the trigger when richer than the visible label.
    pub fn spoken(mut self, spoken: impl Fn() -> SharedString + 'static) -> Self {
        self.spoken = Some(Rc::new(spoken));
        self
    }
    /// A leading element before the label (e.g. a 28px rounded avatar tile).
    pub fn leading(mut self, leading: impl IntoElement) -> Self {
        self.leading = Some(leading.into_element());
        self
    }
    /// Quiet ghost trigger: transparent at rest with a hover wash and up/down chevron.
    pub fn quiet(mut self) -> Self {
        self.quiet = true;
        self
    }
    /// A choice: its label, whether it is the current one, and what choosing
    /// it does.
    pub fn item(
        mut self,
        label: impl Into<SharedString>,
        checked: impl Fn() -> bool + 'static,
        on_select: impl Fn() + 'static,
    ) -> Self {
        let label = label.into();
        self.items.push(Item {
            label: Rc::new(move || label.clone()),
            checked: Some(Rc::new(checked)),
            destructive: false,
            disabled: Rc::new(|| false),
            test_id: None,
            on_select: Rc::new(on_select),
        });
        self
    }

    /// Tracks the open popup so a surrounding modal can dismiss it first.
    pub(super) fn open_state(
        mut self,
        open: impl Fn() -> bool + 'static,
        change: impl Fn(bool) + 'static,
    ) -> Self {
        self.open = Some((Rc::new(open), Rc::new(change)));
        self
    }

    /// A compact icon-only trigger using the menu's label as its accessible name.
    pub fn icon_trigger(mut self, path: &'static str) -> Self {
        self.trigger_icon = Some(path);
        self
    }

    /// A command in a menu.
    pub(super) fn action(
        self,
        test_id: &'static str,
        label: impl Into<SharedString>,
        disabled: bool,
        on_select: impl Fn() + 'static,
    ) -> Self {
        let label = label.into();
        self.command(
            test_id,
            move || label.clone(),
            move || disabled,
            false,
            on_select,
        )
    }

    /// An ordinary command with a stable automation id on its menu item.
    pub fn command_fn_id(
        self,
        id: &'static str,
        label: impl Fn() -> SharedString + 'static,
        on_select: impl Fn() + 'static,
    ) -> Self {
        self.command(id, label, || false, false, on_select)
    }

    /// A destructive command with a stable automation id. Confirmation remains
    /// the caller's responsibility.
    pub fn destructive_command_fn_id(
        self,
        id: &'static str,
        label: impl Fn() -> SharedString + 'static,
        on_select: impl Fn() + 'static,
    ) -> Self {
        self.command(id, label, || false, true, on_select)
    }

    /// A command with explicit availability and danger treatment.
    pub fn command(
        mut self,
        id: &'static str,
        label: impl Fn() -> SharedString + 'static,
        disabled: impl Fn() -> bool + 'static,
        destructive: bool,
        on_select: impl Fn() + 'static,
    ) -> Self {
        self.items.push(Item {
            label: Rc::new(label),
            checked: None,
            destructive,
            disabled: Rc::new(disabled),
            test_id: Some(id),
            on_select: Rc::new(on_select),
        });
        self
    }
}

/// The popup surface shared by every anchored popup of the app.
pub(super) fn popup(model: Signal<Model>) -> impl Fn(StyleRefinement) -> StyleRefinement + 'static {
    move |s| {
        s.min_w(px(scale::layout::POPUP))
            .p_1()
            .gap_0p5()
            .rounded(scale::radius::container)
            .border_1()
            .border_color(move || palette(model).hairline)
            .bg(move || palette(model).raised)
            .shadow_lg()
            .transition()
            .duration(motion::ms(motion::SLOW))
            .ease_out()
    }
}

const CHEVRON: &str = "M7 10L12 15L17 10";
const CHECK: &str = "M5 12.5L10 17L19 7";

pub(super) fn popup_start(style: StyleRefinement) -> StyleRefinement {
    if reduce_motion() {
        style
    } else {
        style.opacity(0.0).scale(motion::ENTER)
    }
}

pub(super) fn popup_end(style: StyleRefinement) -> StyleRefinement {
    if reduce_motion() {
        style
    } else {
        style.opacity(0.0).duration(motion::BASE).ease_in()
    }
}

impl IntoElement for Menu {
    fn into_element(self) -> AnyElement {
        let model = self.model;
        let label = self.label.clone();
        let subtitle = self.subtitle;
        let spoken = self.spoken;
        let leading = self.leading;
        let quiet = self.quiet;
        let test_id = self.test_id;

        let mut text_col = view().flex_1().min_w_0().child(
            text(move || label())
                .font_weight(if quiet || subtitle.is_some() {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .truncate(),
        );
        if let Some(sub) = subtitle {
            text_col = text_col.child(
                text(move || sub())
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .text_color(move || palette(model).muted)
                    .truncate(),
            );
        }

        let mut trigger = view()
            .flex_row()
            .items_center()
            .gap_2p5()
            .w_full()
            .p_2()
            .min_h(px(scale::control::MD))
            .rounded(move || {
                if quiet {
                    px(8.0).into()
                } else {
                    scale::radius::control()
                }
            })
            .border_1()
            .border_color(move || {
                if quiet {
                    palette(model).panel.opacity(0.0)
                } else {
                    palette(model).hairline
                }
            })
            .bg(move || {
                if quiet {
                    palette(model).panel.opacity(0.0)
                } else {
                    palette(model).panel
                }
            })
            .text_color(move || palette(model).text)
            .text_size(scale::text::sized(scale::text::BODY))
            .transition_colors()
            .duration(motion::ms(motion::INSTANT))
            .hover(move |s| {
                s.bg(move || {
                    if quiet {
                        palette(model).text.opacity(wash::HOVER)
                    } else {
                        palette(model).inset
                    }
                })
            })
            .active(move |s| {
                s.bg(move || {
                    if quiet {
                        palette(model).text.opacity(wash::PRESS)
                    } else {
                        mix(palette(model).inset, palette(model).text, wash::PRESS)
                    }
                })
            })
            .focus_visible(move |s| {
                s.border_color(move || palette(model).primary)
                    .ring(px(2.0))
                    .ring_color(move || palette(model).primary.opacity(0.55))
            });
        if let Some(spoken) = spoken {
            trigger = trigger.label(move || spoken());
        }
        if let Some(leading) = leading {
            trigger = trigger.child(leading);
        }
        trigger = trigger.child(text_col).child(
            view()
                .flex_shrink_0()
                .text_color(move || palette(model).muted)
                .child(icon::glyph(
                    if quiet {
                        super::icons::CHEVRONS_UP_DOWN
                    } else {
                        CHEVRON
                    },
                    scale::icon::SM,
                )),
        );
        let trigger = if let Some(id) = test_id {
            trigger.test_id(id)
        } else {
            trigger
        };
        let items: Vec<AnyElement> = self
            .items
            .into_iter()
            .map(|item| {
                let on_select = item.on_select.clone();
                let label = item.label.clone();
                let destructive = item.destructive;
                let disabled = item.disabled;
                let mut row = base_menu_item()
                    .role(Some(if item.checked.is_some() {
                        AccessibilityRole::MenuItemRadio
                    } else {
                        AccessibilityRole::Menuitem
                    }))
                    .disabled(move || disabled())
                    .on_select(move || on_select())
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .min_h(px(scale::control::MD))
                    .rounded(scale::radius::control)
                    .text_size(scale::text::sized(scale::text::BODY))
                    .text_color(move || {
                        if destructive {
                            palette(model).danger
                        } else {
                            palette(model).text
                        }
                    })
                    .hover(move |s| s.bg(move || palette(model).inset))
                    .active(move |s| {
                        s.bg(move || mix(palette(model).inset, palette(model).text, 0.07))
                    })
                    .focus(move |s| s.bg(move || palette(model).inset));
                if let Some(id) = item.test_id {
                    row = row.test_id(id);
                }
                if let Some(checked) = item.checked {
                    let mark = checked.clone();
                    row = row.checked(move || Some(checked())).child(
                        view()
                            .size(px(scale::icon::SM))
                            .items_center()
                            .justify_center()
                            .child(
                                view()
                                    .style_when(move || !mark(), |s| s.hidden())
                                    .child(icon::glyph(CHECK, scale::icon::SM)),
                            ),
                    );
                }
                row.child(text(move || label())).into_element()
            })
            .collect();
        if let Some(glyph) = self.trigger_icon {
            let label = self.label;
            let (open, change) = self.open.unwrap_or_else(|| {
                let show = signal(false);
                (
                    Rc::new(move || show.get()),
                    Rc::new(move |next| show.set(next)),
                )
            });
            let showing = open.clone();
            let mut button = super::icon_button(model, glyph, move || label())
                .size(super::ButtonSize::Small)
                .selected(move || showing());
            if let Some(id) = test_id {
                button = button.test_id(id);
            }
            return base_menu()
                .offset(px(4.0))
                .open(move || Some(open()))
                .popup_style(popup(model))
                .popup_starting_style(popup_start)
                .popup_ending_style(popup_end)
                .on_open_change(move |event: &nsh_base::MenuEvent| {
                    if let nsh_base::MenuEvent::OpenChange(next, _) = event {
                        change(*next);
                    }
                })
                .trigger(button)
                .children(items)
                .into_element();
        }
        base_menu()
            .offset(px(4.0))
            .popup_style(popup(model))
            .popup_starting_style(popup_start)
            .popup_ending_style(popup_end)
            .trigger(motion::feedback(trigger))
            .children(items)
            .into_element()
    }
}
