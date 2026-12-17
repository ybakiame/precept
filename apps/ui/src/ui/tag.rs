//! The app's tags: short classification labels of a preference.
//!
//! - [`tag`] shows one: a neutral inset chip with a tag glyph (`#name` in a
//!   terminal), never a semantic color.
//! - [`tag_toggle`] filters by one: a small button with its count whose
//!   selected state is the button's own (fill, `selected` for screen readers,
//!   and a check glyph), never color alone.
//! - [`tag_editor`] edits a draft's tags: chips that pop in with a remove
//!   button each, an input that adds on Enter or a comma, the limit and
//!   validity in its help line, and suggestion buttons below.
use super::prelude::*;
use nsh_base::{OpenChangeReason, PopoverEvent, popover};
use precept_ui_core::i18n::Msg;
use precept_ui_core::operator::{MAX_TAGS, normalize_tag};
use std::rc::Rc;

/// One tag, as shown on a row or a record: its color as a dot and a light
/// tint behind theme text.
pub fn tag(model: Signal<Model>, name: &str) -> AnyElement {
    let key = name.to_owned();
    let label: SharedString = precept_ui_core::presentation::sanitize(name, 32).into();
    let (tint, edge, dot) = (key.clone(), key.clone(), key);
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .px_1p5()
        .py_0p5()
        .rounded(scale::radius::small)
        .border_1()
        .bg(move || mix(palette(model).inset, super::tag_color(model, &tint), 0.16))
        .border_color(move || {
            mix(
                palette(model).hairline,
                super::tag_color(model, &edge),
                0.45,
            )
        })
        .text_color(move || palette(model).text)
        .transition_colors()
        .duration(motion::ms(motion::FAST))
        .ease_out()
        .child(super::color_dot(move || super::tag_color(model, &dot), 8.0))
        .child(text(label).text_size(scale::text::sized(scale::text::CAPTION)))
        .into_element()
}

/// A row of tags that wraps; nothing when there are none.
pub fn tag_list(model: Signal<Model>, names: &[String]) -> AnyElement {
    let mut row = view().flex_row().flex_wrap().gap_1();
    for name in names {
        row = row.child(tag(model, name));
    }
    row.into_element()
}

/// A filter by `name` carried by `count` rows; pressing it toggles it.
pub fn tag_toggle(
    model: Signal<Model>,
    name: &str,
    count: usize,
    selected: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> super::button::Button {
    let label: SharedString = format!(
        "#{} · {count}",
        precept_ui_core::presentation::sanitize(name, 32)
    )
    .into();
    let selected = Rc::new(selected);
    let glyph = selected.clone();
    let dot = name.to_owned();
    super::button(model, label)
        .size(super::ButtonSize::Small)
        .variant(super::ButtonVariant::Ghost)
        .selected(move || selected())
        .leading(dynamic(move || {
            if glyph() {
                let pop = motion::pop();
                view()
                    .text_color(move || palette(model).primary)
                    .bind_motion(&pop)
                    .child(icon::glyph(super::icons::CHECK, scale::icon::SM))
                    .into_element()
            } else {
                let dot = dot.clone();
                view()
                    .size(px(scale::icon::SM))
                    .items_center()
                    .justify_center()
                    .child(super::color_dot(move || super::tag_color(model, &dot), 8.0))
                    .into_element()
            }
        }))
        .on_press(on_press)
}

/// A filter chip ("Tags" or "Tags · N") whose anchored popover holds all tag
/// filter toggles and the "Tag colors…" action. Escape closes the popover and
/// restores focus to the trigger chip.
pub fn tag_filter_popover(
    model: Signal<Model>,
    counts: Vec<(String, usize)>,
    on_colors: impl Fn() + 'static,
) -> AnyElement {
    let trigger_ref = element_ref();
    let on_colors = Rc::new(on_colors);
    let trigger = super::chip(model, "")
        .variant(super::ChipVariant::Filter)
        .test_id("rules.filter.tags")
        .trailing_icon(super::icons::CHEVRON_DOWN)
        .focus_ref(trigger_ref)
        .expanded(move || Some(model.get().rules_tags_open))
        .selected(move || {
            let m = model.get();
            !m.tag_filter.is_empty() || m.rules_tags_open
        })
        .label_fn(move || {
            let m = model.get();
            let base = m.word(Msg::RulesFilterTags);
            let n = m.tag_filter.len();
            if n > 0 {
                format!("{base} · {n}").into()
            } else {
                base.into()
            }
        })
        .spoken(move || {
            let m = model.get();
            let base = m.word(Msg::TagFilter);
            let n = m.tag_filter.len();
            if n > 0 {
                format!("{base}, {n}").into()
            } else {
                base.into()
            }
        });

    let toggles: AnyElement = if counts.is_empty() {
        text(move || model.with(|m| m.word(Msg::RulesNoTags)))
            .text_size(scale::text::sized(scale::text::CAPTION))
            .text_color(move || palette(model).muted)
            .into_element()
    } else {
        let mut row = view().flex_row().flex_wrap().items_center().gap_1().child(
            super::button(model, "")
                .test_id("rules.tags.all")
                .label_fn(move || model.with(|m| m.word(Msg::TagsAll)).into())
                .size(super::ButtonSize::Small)
                .variant(super::ButtonVariant::Ghost)
                .selected(move || model.get().tag_filter.is_empty())
                .on_press(move || model.update(|m| m.clear_tags())),
        );
        for (name, count) in counts {
            let (is, toggle) = (name.clone(), name.clone());
            row = row.child(tag_toggle(
                model,
                &name,
                count,
                move || model.get().tag_filter.contains(&is),
                move || model.update(|m| m.toggle_tag(&toggle)),
            ));
        }
        view()
            .gap_1p5()
            .child(row)
            .child(
                text(move || model.with(|m| m.word(Msg::TagFilterHelp)))
                    .style_when(move || model.get().tag_filter.len() <= 1, |s| s.hidden())
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .text_color(move || palette(model).muted),
            )
            .into_element()
    };

    let colors_btn = super::button(model, "")
        .test_id("rules.tag-colors")
        .label_fn(move || model.with(|m| m.word(Msg::TagColorsOpen)).into())
        .size(super::ButtonSize::Small)
        .variant(super::ButtonVariant::Ghost)
        .icon(super::icons::TAG)
        .full_width()
        .on_press(move || {
            model.update(|m| m.rules_tags_open = false);
            on_colors();
        });

    let body = view()
        .w_full()
        .gap_2()
        .child(toggles)
        .child(
            view()
                .h(px(1.0))
                .w_full()
                .bg(move || palette(model).hairline),
        )
        .child(colors_btn);

    let apply_popup = super::menu::popup(model);
    popover()
        .open(move || Some(model.get().rules_tags_open))
        .placement(Placement::Bottom)
        .align(Align::Start)
        .offset(px(4.0))
        .margin(px(8.0))
        .on_open_change(move |event: &PopoverEvent| {
            if let PopoverEvent::OpenChange(next, reason) = event {
                model.update(|m| m.rules_tags_open = *next);
                if !next && *reason == OpenChangeReason::Cancel {
                    trigger_ref.focus();
                }
            }
        })
        .popup_style(move |s| apply_popup(s).w(px(320.0)).p_3().gap_2())
        .popup_starting_style(super::menu::popup_start)
        .popup_ending_style(super::menu::popup_end)
        .trigger(trigger)
        .child(body)
        .into_element()
}

type TagsFn = Rc<dyn Fn() -> Vec<String>>;
type OpenChangeFn = Rc<dyn Fn(bool)>;

/// The draft's tags: chosen chips inline plus a `+ Add` popover that holds the
/// tag input, help/validation line and suggested tags.
pub struct TagEditor {
    model: Signal<Model>,
    reference: Option<ElementRef>,
    test_id: Option<&'static str>,
    add_test_id: Option<&'static str>,
    tags: TagsFn,
    draft: Rc<dyn Fn() -> String>,
    suggestions: TagsFn,
    on_draft: Rc<dyn Fn(&str)>,
    on_add: Rc<dyn Fn(&str) -> bool>,
    on_remove: Rc<dyn Fn(&str)>,
    disabled: Rc<dyn Fn() -> bool>,
    open: Option<(Rc<dyn Fn() -> bool>, OpenChangeFn)>,
}

/// An editor over `tags` (read each time they change).
pub fn tag_editor(
    model: Signal<Model>,
    tags: impl Fn() -> Vec<String> + 'static,
    draft: impl Fn() -> String + 'static,
) -> TagEditor {
    TagEditor {
        model,
        reference: None,
        test_id: None,
        add_test_id: None,
        tags: Rc::new(tags),
        draft: Rc::new(draft),
        suggestions: Rc::new(Vec::new),
        on_draft: Rc::new(|_| {}),
        on_add: Rc::new(|_| false),
        on_remove: Rc::new(|_| {}),
        disabled: Rc::new(|| false),
        open: None,
    }
}

impl TagEditor {
    pub fn suggestions(mut self, suggestions: impl Fn() -> Vec<String> + 'static) -> Self {
        self.suggestions = Rc::new(suggestions);
        self
    }
    pub fn on_draft(mut self, on_draft: impl Fn(&str) + 'static) -> Self {
        self.on_draft = Rc::new(on_draft);
        self
    }
    pub fn on_add(mut self, on_add: impl Fn(&str) -> bool + 'static) -> Self {
        self.on_add = Rc::new(on_add);
        self
    }
    pub fn on_remove(mut self, on_remove: impl Fn(&str) + 'static) -> Self {
        self.on_remove = Rc::new(on_remove);
        self
    }
    pub fn disabled(mut self, disabled: impl Fn() -> bool + 'static) -> Self {
        self.disabled = Rc::new(disabled);
        self
    }
    pub(super) fn test_id(mut self, id: &'static str) -> Self {
        self.test_id = Some(id);
        self
    }
    pub(super) fn add_test_id(mut self, id: &'static str) -> Self {
        self.add_test_id = Some(id);
        self
    }
    pub(super) fn open_state(
        mut self,
        open: impl Fn() -> bool + 'static,
        on_open_change: impl Fn(bool) + 'static,
    ) -> Self {
        self.open = Some((Rc::new(open), Rc::new(on_open_change)));
        self
    }

    /// The input's reference, for a shortcut that focuses it.
    pub fn element_ref(mut self, reference: &ElementRef) -> Self {
        self.reference = Some(*reference);
        self
    }
}

/// What the help line says about the draft right now.
fn help(model: Signal<Model>, tags: &[String], draft: &str) -> (SharedString, bool) {
    let m = model.get();
    let draft = draft.trim().trim_end_matches(',');
    if !draft.is_empty() && normalize_tag(draft).is_none() {
        return (m.word(Msg::TagInvalid).into(), true);
    }
    if tags.len() >= MAX_TAGS && !draft.is_empty() {
        return (m.word(Msg::TagLimit).into(), true);
    }
    let count = m
        .word(Msg::TagCount)
        .replace("{count}", &tags.len().to_string());
    (format!("{} · {count}", m.word(Msg::TagsHelp)).into(), false)
}

impl IntoElement for TagEditor {
    fn into_element(self) -> AnyElement {
        let model = self.model;
        let Self {
            tags,
            draft,
            suggestions,
            on_draft,
            on_add,
            on_remove,
            disabled,
            reference,
            test_id,
            add_test_id,
            open,
            ..
        } = self;
        let state = {
            let (tags, draft) = (tags.clone(), draft.clone());
            computed(move || help(model, &tags(), &draft()))
        };
        let input_ref = reference.unwrap_or_else(element_ref);
        let trigger_ref = element_ref();
        let local_open = signal(false);
        let (is_open, set_open): (Rc<dyn Fn() -> bool>, OpenChangeFn) = match open {
            Some(pair) => pair,
            None => (
                Rc::new(move || local_open.get()),
                Rc::new(move |next| local_open.set(next)),
            ),
        };
        let chips = {
            let (tags, on_remove, disabled) = (tags.clone(), on_remove.clone(), disabled.clone());
            dynamic(move || {
                let mut row = view().flex_row().flex_wrap().items_center().gap_1p5();
                for name in tags() {
                    let remove = on_remove.clone();
                    let spoken_name = name.clone();
                    let pressed = name.clone();
                    let pop = motion::pop();
                    let disabled = disabled.clone();
                    row = row.child(
                        view()
                            .flex_row()
                            .items_center()
                            .bind_motion(&pop)
                            .child(tag(model, &name))
                            .child(
                                super::icon_button(model, super::icons::CLOSE, move || {
                                    model
                                        .get()
                                        .word(Msg::TagRemove)
                                        .replace("{tag}", &spoken_name)
                                        .into()
                                })
                                .size(super::ButtonSize::Small)
                                .disabled(move || disabled())
                                .on_press(move || remove(&pressed)),
                            ),
                    );
                }
                row.into_element()
            })
        };
        let mut add_trigger = super::button(model, "")
            .label_fn(move || model.with(|m| m.word(Msg::RuleDocumentTagsAdd)).into())
            .size(super::ButtonSize::Small)
            .variant(super::ButtonVariant::Ghost)
            .icon(super::icons::PLUS)
            .focus_ref(trigger_ref)
            .selected({
                let is_open = is_open.clone();
                move || is_open()
            })
            .disabled({
                let disabled = disabled.clone();
                let tags = tags.clone();
                move || disabled() || tags().len() >= MAX_TAGS
            });
        if let Some(id) = add_test_id {
            add_trigger = add_trigger.test_id(id);
        }
        // Typing a comma commits what precedes it; Enter commits the rest.
        let change = {
            let (on_add, on_draft) = (on_add.clone(), on_draft.clone());
            move |value: &str| {
                if let Some((done, rest)) = value.rsplit_once(',') {
                    let mut kept = String::new();
                    for part in done.split(',') {
                        if !part.trim().is_empty() && !on_add(part) {
                            kept = part.to_owned();
                        }
                    }
                    on_draft(if kept.is_empty() { rest } else { &kept });
                } else {
                    on_draft(value);
                }
            }
        };
        let submit = {
            let (on_add, on_draft) = (on_add.clone(), on_draft.clone());
            move |value: &str| {
                if !value.trim().is_empty() && on_add(value) {
                    on_draft("");
                }
            }
        };
        let mut input = super::input(model, "")
            .label_fn(move || model.with(|m| m.word(Msg::OperatorTags)).into())
            .placeholder_fn(move || model.with(|m| m.word(Msg::TagPlaceholder)).into())
            .value({
                let draft = draft.clone();
                move || draft()
            })
            .invalid(move || state.get().1)
            .disabled({
                let disabled = disabled.clone();
                move || disabled()
            })
            .element_ref(&input_ref)
            .max_length(64)
            .on_change(change)
            .on_submit(submit);
        if let Some(id) = test_id {
            input = input.test_id(id);
        }
        let offered = {
            let (suggestions, on_add, on_draft, disabled) = (
                suggestions.clone(),
                on_add.clone(),
                on_draft.clone(),
                disabled.clone(),
            );
            let tags = tags.clone();
            dynamic(move || {
                let names = suggestions();
                if names.is_empty() || tags().len() >= MAX_TAGS {
                    return super::nothing();
                }
                let mut row = view().flex_row().flex_wrap().items_center().gap_1();
                for name in names {
                    let (add, draft, spoken) = (on_add.clone(), on_draft.clone(), name.clone());
                    let disabled = disabled.clone();
                    row = row.child(
                        super::button(model, format!("#{name}"))
                            .size(super::ButtonSize::Small)
                            .variant(super::ButtonVariant::Ghost)
                            .icon(super::icons::PLUS)
                            .spoken(move || {
                                model
                                    .get()
                                    .word(Msg::TagAdd)
                                    .replace("{tag}", &spoken)
                                    .into()
                            })
                            .disabled(move || disabled())
                            .on_press(move || {
                                if add(&name) {
                                    draft("");
                                }
                            }),
                    );
                }
                view()
                    .gap_1()
                    .child(
                        text(move || model.with(|m| m.word(Msg::TagSuggestions)))
                            .text_size(scale::text::sized(scale::text::CAPTION))
                            .text_color(move || palette(model).muted),
                    )
                    .child(row)
                    .into_element()
            })
        };
        let popover_body = view()
            .w_full()
            .gap_2()
            .child(input)
            .child(
                text(move || state.get().0)
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .text_color(move || {
                        let p = palette(model);
                        if state.get().1 { p.danger } else { p.muted }
                    }),
            )
            .child(offered);
        let apply_popup = super::menu::popup(model);
        let add_popover = popover()
            .open(move || Some(is_open()))
            .placement(Placement::Bottom)
            .align(Align::Start)
            .offset(px(4.0))
            .margin(px(8.0))
            .on_open_change(move |event: &PopoverEvent| {
                if let PopoverEvent::OpenChange(next, reason) = event {
                    set_open(*next);
                    if !next && *reason == OpenChangeReason::Cancel {
                        trigger_ref.focus();
                    }
                }
            })
            .on_open(move || input_ref.focus())
            .popup_style(move |s| apply_popup(s).w(px(300.0)).p_3().gap_2())
            .popup_starting_style(super::menu::popup_start)
            .popup_ending_style(super::menu::popup_end)
            .trigger(add_trigger)
            .child(popover_body);
        view()
            .w_full()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_1p5()
            .child(chips)
            .child(add_popover)
            .into_element()
    }
}
