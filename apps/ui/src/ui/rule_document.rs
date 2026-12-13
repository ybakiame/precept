//! Shared editable and read-only rule documents.
use super::{
    prelude::*,
    properties::{compact_property_row, property_row},
};
use nsh_base::{OpenChangeReason, PopoverEvent, popover};
use precept_ui_core::{
    i18n::Msg,
    operator::{AppliesTo, Enforcement, Origin, PreferenceRecord, canonical_tags},
    presentation::sanitize,
    rule_document::{
        AppliesKind, Destination, Draft, PRIORITY_MAX, PRIORITY_MIN, RuleDocument, record_title,
    },
};
use std::rc::Rc;

fn word(model: Signal<Model>, message: Msg) -> impl Fn() -> SharedString + 'static {
    move || model.with(|m| m.word(message)).into()
}

fn destination_label(destination: Destination) -> Msg {
    match destination {
        Destination::Personal => Msg::RuleDocumentPersonal,
        Destination::Project => Msg::RuleDocumentProject,
        Destination::Repository => Msg::RuleDocumentRepository,
    }
}

fn enforcement_label(enforcement: Enforcement) -> Msg {
    match enforcement {
        Enforcement::Advisory => Msg::EnforcementAdvisory,
        Enforcement::Verify => Msg::EnforcementVerify,
        Enforcement::Hard => Msg::EnforcementHard,
    }
}

fn enforcement_meaning(enforcement: Enforcement) -> Msg {
    match enforcement {
        Enforcement::Advisory => Msg::RuleDocumentEnforcementAdvisory,
        Enforcement::Verify => Msg::RuleDocumentEnforcementVerify,
        Enforcement::Hard => Msg::RuleDocumentEnforcementHard,
    }
}

fn applies_kind_label(kind: AppliesKind) -> Msg {
    match kind {
        AppliesKind::Path => Msg::RuleDocumentAppliesKindPath,
        AppliesKind::Language => Msg::RuleDocumentAppliesKindLanguage,
        AppliesKind::Agent => Msg::RuleDocumentAppliesKindAgent,
        AppliesKind::TaskTag => Msg::RuleDocumentAppliesKindTaskTag,
    }
}

fn applies_kind_hint(kind: AppliesKind) -> Msg {
    match kind {
        AppliesKind::Path => Msg::RuleDocumentAppliesPathHint,
        AppliesKind::Language => Msg::RuleDocumentAppliesLanguageHint,
        AppliesKind::Agent => Msg::RuleDocumentAppliesAgentHint,
        AppliesKind::TaskTag => Msg::RuleDocumentAppliesTaskTagHint,
    }
}

fn workspace_name(m: &Model) -> Option<String> {
    m.project()
        .map(|p| sanitize(&m.display_name(&p.name), 48))
        .or_else(|| {
            m.selected_project
                .as_deref()
                .map(|name| sanitize(&m.display_name(name), 48))
        })
}

fn scope_caption(m: &Model) -> SharedString {
    let destination = m.rule_document.draft.destination;
    let label = m.word(destination_label(destination));
    match destination {
        Destination::Personal => label.into(),
        Destination::Project | Destination::Repository => match workspace_name(m) {
            Some(workspace) if !workspace.is_empty() => format!("{label} · {workspace}").into(),
            _ => label.into(),
        },
    }
}

fn priority_display(m: &Model, draft: &Draft) -> (SharedString, Option<String>) {
    match draft.priority() {
        Some(value) => {
            let level = if value < 0 {
                m.word(Msg::RuleDocumentPriorityLow)
            } else if value > 0 {
                m.word(Msg::RuleDocumentPriorityHigh)
            } else {
                m.word(Msg::RuleDocumentPriorityNormal)
            };
            (level.into(), Some(format!("· {value}")))
        }
        None => (sanitize(&draft.priority, 16).into(), None),
    }
}

pub(crate) fn rule_document_action(document: &RuleDocument) -> Msg {
    if document.draft.destination == Destination::Repository {
        Msg::RuleDocumentPreview
    } else if document
        .revision
        .as_ref()
        .is_some_and(|r| r.status == "confirmed")
    {
        Msg::SaveRuleEdit
    } else if document.revision.is_none() && document.draft.origin == Origin::Operator {
        Msg::RuleDocumentSave
    } else {
        Msg::RuleDocumentSuggest
    }
}

/// Top chrome bar for the document dialog: breadcrumb + scope caption on the
/// left, destination switch (or locked destination) and close button on the right.
pub(crate) fn rule_document_header(
    model: Signal<Model>,
    on_close: impl Fn() + 'static,
) -> AnyElement {
    let m = model.get();
    let locked = m.rule_document.revision.is_some();
    let is_export = m.rule_document.export.is_some();
    let previewing = computed(move || model.with(|m| m.rule_document.preview.is_some()));

    let crumb = view()
        .flex_row()
        .items_center()
        .gap_1p5()
        .min_w_0()
        .child(
            view()
                .flex_shrink_0()
                .text_color(move || palette(model).muted)
                .child(icon::glyph(super::icons::SLIDERS, scale::icon::SM)),
        )
        .child(
            text(move || {
                model.with(|m| {
                    if let Some(record) = &m.rule_document.revision {
                        if m.rule_document.export.is_some() {
                            m.word(Msg::RuleDocumentRepository).into()
                        } else {
                            m.word(Msg::RuleDocumentCrumbEdit)
                                .replace("{id}", &record.id.to_string())
                                .into()
                        }
                    } else if m.rule_document.export.is_some() {
                        m.word(Msg::RuleDocumentRepository).into()
                    } else {
                        SharedString::from(m.word(Msg::RuleDocumentCrumbNew))
                    }
                })
            })
            .text_size(scale::text::sized(scale::text::CAPTION))
            .text_color(move || palette(model).muted),
        )
        .child(
            text("/")
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
        .child(
            text(move || model.with(scope_caption))
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).text)
                .truncate(),
        );

    let destination = when(
        move || !previewing.get() && !is_export,
        move || {
            if locked {
                view()
                    .test_id("rule-document.destination.locked")
                    .px_2p5()
                    .py_0p5()
                    .rounded(px(scale::radius::SMALL))
                    .bg(move || palette(model).inset)
                    .child(
                        text(move || {
                            model.with(|m| {
                                SharedString::from(
                                    m.word(destination_label(m.rule_document.draft.destination)),
                                )
                            })
                        })
                        .text_size(scale::text::sized(scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                    )
                    .into_element()
            } else {
                let mut tabs = super::tabs(model)
                    .compact()
                    .spoken(word(model, Msg::RuleDocumentDestination))
                    .disabled(move || disabled(model));
                for (choice, id) in [
                    (Destination::Personal, "rule-document.destination.personal"),
                    (Destination::Project, "rule-document.destination.project"),
                    (
                        Destination::Repository,
                        "rule-document.destination.repository",
                    ),
                ] {
                    tabs = tabs.add_fn_id(
                        id,
                        word(model, destination_label(choice)),
                        move || model.with(|m| m.rule_document.draft.destination == choice),
                        move || update(model, |draft| draft.destination = choice),
                    );
                }
                tabs.into_element()
            }
        },
    );

    let close = super::icon_button(model, super::icons::CLOSE, word(model, Msg::CloseDialog))
        .size(super::ButtonSize::Small)
        .test_id("rule-document.close")
        .disabled(move || disabled(model))
        .on_press(on_close);

    view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2p5()
        .child(crumb)
        .child(view().flex_1().min_w(px(8.0)))
        .child(destination)
        .child(close)
        .into_element()
}

/// One-line note on the left of the document dialog footer explaining what
/// saving does for the current destination and mode.
pub(crate) fn rule_document_footer_note(model: Signal<Model>) -> AnyElement {
    text(move || {
        model.with(|m| {
            let msg = if m.rule_document.preview.is_some() {
                Msg::RuleDocumentGitNotice
            } else if m.rule_document.export.is_some()
                || m.rule_document.draft.destination == Destination::Repository
            {
                Msg::RuleDocumentFooterRepository
            } else if m
                .rule_document
                .revision
                .as_ref()
                .is_some_and(|r| r.status == "confirmed")
            {
                Msg::RuleDocumentFooterConfirmedEdit
            } else if m.rule_document.revision.is_some() {
                Msg::RuleDocumentFooterSuggestedEdit
            } else if m.rule_document.draft.origin == Origin::Operator {
                Msg::RuleDocumentFooterAuthored
            } else {
                Msg::RuleDocumentFooterProfile
            };
            SharedString::from(m.word(msg))
        })
    })
    .text_size(scale::text::sized(scale::text::CAPTION))
    .text_color(move || palette(model).muted)
    .into_element()
}

#[derive(Clone, Copy)]
pub(crate) struct Errors {
    title: bool,
    key: bool,
    applies: bool,
    tags: bool,
    priority: bool,
    body: bool,
    paths: bool,
    shell_patterns: bool,
}

impl Errors {
    pub(crate) fn any(self) -> bool {
        self.title
            || self.key
            || self.applies
            || self.tags
            || self.priority
            || self.body
            || self.paths
            || self.shell_patterns
    }
}

pub(crate) fn rule_document_errors(draft: &Draft) -> Errors {
    let repository = draft.destination == Destination::Repository;
    Errors {
        title: !draft.valid_title(),
        key: !draft.valid_key(),
        applies: draft.applies_to().is_none(),
        tags: !(repository && draft.tags.is_empty()) && canonical_tags(&draft.tags).is_none(),
        priority: draft.priority().is_none(),
        body: !draft.valid_body(),
        paths: !draft.valid_write_paths(),
        shell_patterns: !draft.valid_shell_patterns(),
    }
}

fn error(
    model: Signal<Model>,
    message: Msg,
    invalid: impl Fn(Errors) -> bool + 'static,
) -> AnyElement {
    when(
        move || {
            model.with(|m| {
                m.rule_document.attempted && invalid(rule_document_errors(&m.rule_document.draft))
            })
        },
        move || {
            text(word(model, message))
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).danger)
        },
    )
    .into_element()
}

fn disabled(model: Signal<Model>) -> bool {
    model.with(|m| m.rule_document.busy)
}

fn update(model: Signal<Model>, change: impl FnOnce(&mut Draft)) {
    model.update(|m| {
        if !m.rule_document.busy && m.rule_document.preview.is_none() {
            change(&mut m.rule_document.draft);
            m.rule_document.error = None;
        }
    });
}

fn field(
    model: Signal<Model>,
    id: &'static str,
    label: Msg,
    get: fn(&Draft) -> &String,
    set: fn(&mut Draft, String),
) -> super::input::Input {
    super::input(model, "")
        .test_id(id)
        .label_fn(word(model, label))
        .value(move || model.with(|m| get(&m.rule_document.draft).clone()))
        .on_change(move |value| update(model, |draft| set(draft, value.to_owned())))
        .disabled(move || disabled(model))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActivePopover {
    None,
    Applies,
    Tags,
    Priority,
}

pub(crate) enum RuleDocumentMode {
    Edit {
        title: ElementRef,
        escape: super::markdown::EscapeHandler,
    },
    Read(Box<RuleReading>),
}

pub(crate) fn rule_document(model: Signal<Model>, mode: RuleDocumentMode) -> AnyElement {
    match mode {
        RuleDocumentMode::Edit { title, escape } => edit_document(model, &title, escape),
        RuleDocumentMode::Read(rule) => read_document(model, *rule),
    }
}

fn applies_row_value(
    model: Signal<Model>,
    active_popover: Signal<ActivePopover>,
    trigger_ref: ElementRef,
) -> AnyElement {
    let kind = signal(AppliesKind::Path);
    let draft_input = signal(String::new());
    let invalid_input = signal(false);
    let input_ref = element_ref();

    let commit_applies = move || {
        let raw = draft_input.get_untracked();
        if raw.trim().is_empty() {
            return;
        }
        let chosen = kind.get_untracked();
        let mut added = false;
        update(model, |draft| added = draft.add_applies(chosen, &raw));
        if added {
            draft_input.set(String::new());
            invalid_input.set(false);
            active_popover.set(ActivePopover::None);
            trigger_ref.focus();
        } else {
            invalid_input.set(true);
        }
    };

    let chips = dynamic(move || {
        let entries = model.with(|m| m.rule_document.draft.applies_entries());
        if entries.is_empty() {
            return view()
                .px_2()
                .py_0p5()
                .rounded(px(scale::radius::SMALL))
                .bg(move || palette(model).inset)
                .child(
                    text(word(model, Msg::RuleDocumentAllAgents))
                        .text_size(scale::text::sized(scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                )
                .into_element();
        }
        let mut row = view().flex_row().flex_wrap().items_center().gap_1p5();
        for (entry_kind, value) in entries {
            let pop = motion::pop();
            let remove_value = value.clone();
            let spoken_value = value.clone();
            let display_value = sanitize(&value, 64);
            let mut pill = view()
                .flex_row()
                .items_center()
                .gap_1()
                .pl_2()
                .pr_0p5()
                .py_0p5()
                .rounded(px(scale::radius::SMALL))
                .bg(move || palette(model).inset);
            if entry_kind != AppliesKind::Path {
                pill = pill.child(
                    text(word(model, applies_kind_label(entry_kind)))
                        .text_size(scale::text::sized(scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                );
            }
            let mut val_text = text(display_value)
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).text);
            if entry_kind == AppliesKind::Path {
                val_text = val_text.font_family(super::fonts::UI_MONO);
            }
            pill = pill.child(val_text).child(
                super::icon_button(model, super::icons::CLOSE, move || {
                    let m = model.get();
                    m.word(Msg::RuleDocumentAppliesRemove)
                        .replace("{kind}", m.word(applies_kind_label(entry_kind)))
                        .replace("{value}", &spoken_value)
                        .into()
                })
                .size(super::ButtonSize::Small)
                .disabled(move || disabled(model))
                .on_press(move || {
                    update(model, |draft| {
                        draft.remove_applies(entry_kind, &remove_value)
                    })
                }),
            );
            row = row.child(pill.bind_motion(&pop));
        }
        row.into_element()
    });

    let trigger = super::button(model, "")
        .test_id("rule-document.applies.add")
        .label_fn(word(model, Msg::RuleDocumentAppliesAdd))
        .size(super::ButtonSize::Small)
        .variant(super::ButtonVariant::Ghost)
        .icon(super::icons::PLUS)
        .focus_ref(trigger_ref)
        .selected(move || active_popover.get() == ActivePopover::Applies)
        .disabled(move || disabled(model));

    let mut kind_tabs = super::tabs(model)
        .compact()
        .spoken(word(model, Msg::RuleDocumentAppliesKind))
        .disabled(move || disabled(model));
    for (choice, id) in [
        (AppliesKind::Path, "rule-document.applies.kind.path"),
        (AppliesKind::Language, "rule-document.applies.kind.language"),
        (AppliesKind::Agent, "rule-document.applies.kind.agent"),
        (AppliesKind::TaskTag, "rule-document.applies.kind.task-tag"),
    ] {
        kind_tabs = kind_tabs.add_fn_id(
            id,
            word(model, applies_kind_label(choice)),
            move || kind.get() == choice,
            move || {
                kind.set(choice);
                invalid_input.set(false);
            },
        );
    }
    let applies_input = super::input(model, "")
        .test_id("rule-document.applies.input")
        .label_fn(move || model.get().word(applies_kind_label(kind.get())).into())
        .placeholder_fn(move || model.get().word(applies_kind_hint(kind.get())).into())
        .value(move || draft_input.get())
        .invalid(move || invalid_input.get())
        .disabled(move || disabled(model))
        .element_ref(&input_ref)
        .max_length(160)
        .on_change(move |value| {
            draft_input.set(value.to_owned());
            invalid_input.set(false);
        })
        .on_submit(move |_| commit_applies());
    let applies_confirm = super::button(model, "")
        .test_id("rule-document.applies.confirm")
        .label_fn(word(model, Msg::RuleDocumentAppliesConfirm))
        .size(super::ButtonSize::Medium)
        .variant(super::ButtonVariant::Default)
        .disabled(move || disabled(model) || draft_input.get().trim().is_empty())
        .on_press(commit_applies);
    let applies_popover_body = view()
        .w_full()
        .gap_2()
        .child(kind_tabs)
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap_2()
                .child(view().flex_1().min_w_0().child(applies_input))
                .child(applies_confirm),
        )
        .child(when(
            move || invalid_input.get(),
            move || {
                text(word(model, Msg::RuleDocumentInvalidApplies))
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .text_color(move || palette(model).danger)
            },
        ));

    let apply_popup = super::menu::popup(model);
    let add_popover = popover()
        .open(move || Some(active_popover.get() == ActivePopover::Applies))
        .placement(Placement::Bottom)
        .align(Align::Start)
        .offset(px(4.0))
        .margin(px(8.0))
        .on_open_change(move |event: &PopoverEvent| {
            if let PopoverEvent::OpenChange(next, reason) = event {
                if *next {
                    invalid_input.set(false);
                    active_popover.set(ActivePopover::Applies);
                } else if active_popover.get_untracked() == ActivePopover::Applies {
                    active_popover.set(ActivePopover::None);
                    if *reason == OpenChangeReason::Cancel {
                        trigger_ref.focus();
                    }
                }
            }
        })
        .on_open(move || input_ref.focus())
        .popup_style(move |s| apply_popup(s).w(px(340.0)).p_3().gap_2())
        .popup_starting_style(super::menu::popup_start)
        .popup_ending_style(super::menu::popup_end)
        .trigger(trigger)
        .child(applies_popover_body);

    view()
        .w_full()
        .gap_1()
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_1p5()
                .child(chips)
                .child(add_popover),
        )
        .child(error(model, Msg::RuleDocumentInvalidApplies, |e| e.applies))
        .into_element()
}

fn priority_row_value(
    model: Signal<Model>,
    active_popover: Signal<ActivePopover>,
    trigger_ref: ElementRef,
) -> AnyElement {
    let input_ref = element_ref();
    let trigger = super::button(model, "")
        .test_id("rule-document.priority.trigger")
        .label_fn(move || {
            model.with(|m| {
                let (level, number) = priority_display(m, &m.rule_document.draft);
                match number {
                    Some(number) => format!("{level} {number}").into(),
                    None => level,
                }
            })
        })
        .spoken(move || {
            model.with(|m| {
                let (level, number) = priority_display(m, &m.rule_document.draft);
                let combined = match number {
                    Some(number) => format!("{level} {number}"),
                    None => level.to_string(),
                };
                m.word(Msg::RuleDocumentPriorityEdit)
                    .replace("{value}", &combined)
                    .into()
            })
        })
        .size(super::ButtonSize::Small)
        .variant(super::ButtonVariant::Ghost)
        .focus_ref(trigger_ref)
        .selected(move || active_popover.get() == ActivePopover::Priority)
        .disabled(move || disabled(model));

    let dec = super::icon_button(
        model,
        super::icons::DIVIDER,
        word(model, Msg::RuleDocumentPriorityDecrease),
    )
    .test_id("rule-document.priority.dec")
    .size(super::ButtonSize::Small)
    .disabled(move || {
        disabled(model)
            || model.with(|m| {
                m.rule_document
                    .draft
                    .priority()
                    .is_some_and(|v| v <= PRIORITY_MIN)
            })
    })
    .on_press(move || update(model, |draft| draft.step_priority(-10)));
    let inc = super::icon_button(
        model,
        super::icons::PLUS,
        word(model, Msg::RuleDocumentPriorityIncrease),
    )
    .test_id("rule-document.priority.inc")
    .size(super::ButtonSize::Small)
    .disabled(move || {
        disabled(model)
            || model.with(|m| {
                m.rule_document
                    .draft
                    .priority()
                    .is_some_and(|v| v >= PRIORITY_MAX)
            })
    })
    .on_press(move || update(model, |draft| draft.step_priority(10)));
    let number_input = field(
        model,
        "rule-document.priority",
        Msg::PriorityLabel,
        |d| &d.priority,
        |d, v| d.priority = v,
    )
    .invalid(move || model.with(|m| m.rule_document.draft.priority().is_none()))
    .element_ref(&input_ref)
    .max_length(8)
    .on_submit(move |_| {
        if model.with(|m| m.rule_document.draft.priority().is_some()) {
            active_popover.set(ActivePopover::None);
            trigger_ref.focus();
        }
    });
    let presets = view().flex_row().flex_wrap().gap_1().children(
        [
            (Msg::RuleDocumentPriorityLow, -50_i64),
            (Msg::RuleDocumentPriorityNormal, 0_i64),
            (Msg::RuleDocumentPriorityHigh, 50_i64),
        ]
        .into_iter()
        .map(move |(label, value)| {
            super::button(model, "")
                .label_fn(move || format!("{} · {value}", model.with(|m| m.word(label))).into())
                .size(super::ButtonSize::Small)
                .variant(super::ButtonVariant::Ghost)
                .selected(move || model.with(|m| m.rule_document.draft.priority() == Some(value)))
                .disabled(move || disabled(model))
                .on_press(move || {
                    update(model, |draft| draft.set_priority_value(value));
                    active_popover.set(ActivePopover::None);
                    trigger_ref.focus();
                })
        }),
    );
    let priority_popover_body = view()
        .w_full()
        .gap_2()
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap_1p5()
                .child(dec)
                .child(view().flex_1().min_w_0().child(number_input))
                .child(inc),
        )
        .child(presets)
        .child(
            text(move || {
                let invalid = model.with(|m| m.rule_document.draft.priority().is_none());
                model.get().word(if invalid {
                    Msg::RuleDocumentInvalidPriority
                } else {
                    Msg::RuleDocumentPriorityRange
                })
            })
            .text_size(scale::text::sized(scale::text::CAPTION))
            .text_color(move || {
                let p = palette(model);
                if model.with(|m| m.rule_document.draft.priority().is_none()) {
                    p.danger
                } else {
                    p.muted
                }
            }),
        );

    let apply_popup = super::menu::popup(model);
    let edit_popover = popover()
        .open(move || Some(active_popover.get() == ActivePopover::Priority))
        .placement(Placement::Bottom)
        .align(Align::Start)
        .offset(px(4.0))
        .margin(px(8.0))
        .on_open_change(move |event: &PopoverEvent| {
            if let PopoverEvent::OpenChange(next, reason) = event {
                if *next {
                    active_popover.set(ActivePopover::Priority);
                } else if active_popover.get_untracked() == ActivePopover::Priority {
                    active_popover.set(ActivePopover::None);
                    if *reason == OpenChangeReason::Cancel {
                        trigger_ref.focus();
                    }
                }
            }
        })
        .on_open(move || input_ref.focus())
        .popup_style(move |s| apply_popup(s).w(px(268.0)).p_3().gap_2())
        .popup_starting_style(super::menu::popup_start)
        .popup_ending_style(super::menu::popup_end)
        .trigger(trigger)
        .child(priority_popover_body);

    view()
        .w_full()
        .gap_1()
        .child(edit_popover)
        .child(error(model, Msg::RuleDocumentInvalidPriority, |e| {
            e.priority
        }))
        .into_element()
}

fn edit_document(
    model: Signal<Model>,
    title_ref: &ElementRef,
    escape: super::markdown::EscapeHandler,
) -> AnyElement {
    let m = model.get();
    let locked = m.rule_document.revision.is_some();
    let is_repository = computed(move || {
        model.with(|m| m.rule_document.draft.destination == Destination::Repository)
    });
    let repository = move || is_repository.get();
    let active_popover = signal(ActivePopover::None);
    let key_ref = element_ref();
    let body_ref = element_ref();
    let tags_ref = element_ref();
    let applies_trigger_ref = element_ref();
    let priority_trigger_ref = element_ref();
    let markdown_escape: super::markdown::EscapeHandler =
        signal_with(None::<Rc<dyn Fn() -> bool>>, SignalEquals::Never);

    escape.set(Some(Rc::new(move || {
        match active_popover.get_untracked() {
            ActivePopover::Applies => {
                active_popover.set(ActivePopover::None);
                applies_trigger_ref.focus();
                return true;
            }
            ActivePopover::Tags => {
                active_popover.set(ActivePopover::None);
                return true;
            }
            ActivePopover::Priority => {
                active_popover.set(ActivePopover::None);
                priority_trigger_ref.focus();
                return true;
            }
            ActivePopover::None => {}
        }
        markdown_escape
            .get_untracked()
            .is_some_and(|dismiss| dismiss())
    })));
    // The dialog that owns `escape` may be disposed first.
    cleanup(move || {
        escape.try_set(None);
    });

    for (id, reference) in [
        ("review.field.key", key_ref),
        ("review.field.value", body_ref),
    ] {
        crate::shortcuts::bind(
            model,
            id,
            KeyOptions {
                when: nsh_core::keymap::When::Always,
                ..Default::default()
            },
            move || reference.focus(),
        );
    }
    crate::shortcuts::bind(
        model,
        "review.field.tags",
        KeyOptions {
            when: nsh_core::keymap::When::Always,
            ..Default::default()
        },
        move || {
            active_popover.set(ActivePopover::Tags);
            tags_ref.focus();
        },
    );

    let title = field(
        model,
        "rule-document.title",
        Msg::RuleDocumentHeading,
        |d| &d.title,
        |d, value| d.set_title(&value),
    )
    .placeholder_fn(word(model, Msg::RuleDocumentHeading))
    .invalid(move || {
        model.with(|m| {
            m.rule_document.attempted && rule_document_errors(&m.rule_document.draft).title
        })
    })
    .document_title()
    .element_ref(title_ref)
    .max_length(200);

    let key = field(
        model,
        "rule-document.key",
        Msg::RuleDocumentKey,
        |d| &d.key,
        |d, value| d.set_key(&value),
    )
    .placeholder_fn(word(model, Msg::RuleDocumentKey))
    .invalid(move || {
        model
            .with(|m| m.rule_document.attempted && rule_document_errors(&m.rule_document.draft).key)
    })
    .inline_mono()
    .element_ref(&key_ref)
    .max_length(120);

    let keyline = view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_1p5()
        .child(
            text(word(model, Msg::RuleDocumentKeyShort))
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
        .child(view().min_w(px(140.0)).max_w(px(240.0)).flex_1().child(key))
        .child(when(
            move || repository() && model.with(|m| m.rule_document.draft.valid_key()),
            move || {
                view()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_1p5()
                    .child(
                        text("·")
                            .text_size(scale::text::sized(scale::text::CAPTION))
                            .text_color(move || palette(model).muted),
                    )
                    .child(
                        text(word(model, Msg::RuleDocumentWrittenTo))
                            .text_size(scale::text::sized(scale::text::CAPTION))
                            .text_color(move || palette(model).muted),
                    )
                    .child(
                        text(move || {
                            model.with(|m| {
                                format!(
                                    ".precept/rules/{}.md",
                                    m.rule_document.draft.repository_id()
                                )
                            })
                        })
                        .font_family(super::fonts::UI_MONO)
                        .text_size(scale::text::sized(scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                    )
            },
        ));

    let mut enforcement_tabs = super::tabs(model)
        .compact()
        .spoken(word(model, Msg::EnforcementLabel))
        .disabled(move || disabled(model));
    for (choice, id) in [
        (Enforcement::Advisory, "rule-document.enforcement.advisory"),
        (Enforcement::Verify, "rule-document.enforcement.verify"),
        (Enforcement::Hard, "rule-document.enforcement.hard"),
    ] {
        enforcement_tabs = enforcement_tabs.add_fn_id(
            id,
            word(model, enforcement_label(choice)),
            move || model.with(|m| m.rule_document.draft.enforcement == choice),
            move || update(model, |draft| draft.enforcement = choice),
        );
    }
    let enforcement = view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2p5()
        .child(enforcement_tabs)
        .child(
            text(move || {
                model.with(|m| {
                    SharedString::from(
                        m.word(enforcement_meaning(m.rule_document.draft.enforcement)),
                    )
                })
            })
            .text_size(scale::text::sized(scale::text::CAPTION))
            .text_color(move || palette(model).muted),
        );

    let applies = applies_row_value(model, active_popover, applies_trigger_ref);

    let tags = super::tag_editor(
        model,
        move || model.with(|m| m.rule_document.draft.tags.clone()),
        move || model.with(|m| m.rule_document.draft.tag_input.clone()),
    )
    .element_ref(&tags_ref)
    .test_id("rule-document.tags")
    .add_test_id("rule-document.tags.add")
    .open_state(
        move || active_popover.get() == ActivePopover::Tags,
        move |next| {
            if next {
                active_popover.set(ActivePopover::Tags);
            } else if active_popover.get_untracked() == ActivePopover::Tags {
                active_popover.set(ActivePopover::None);
            }
        },
    )
    .suggestions(move || {
        model.with(|m| {
            m.tag_suggestions(
                &m.rule_document.draft.tags,
                &m.rule_document.draft.tag_input,
            )
        })
    })
    .on_draft(move |value| {
        update(model, |draft| {
            draft.tag_input = value.chars().take(64).collect()
        })
    })
    .on_add(move |value| {
        let mut added = false;
        update(model, |draft| added = draft.add_tag(value));
        added
    })
    .on_remove(move |value| update(model, |draft| draft.tags.retain(|tag| tag != value)))
    .disabled(move || disabled(model));

    let priority = priority_row_value(model, active_popover, priority_trigger_ref);

    let properties = view()
        .w_full()
        .gap_0p5()
        .pb_3()
        .mb_3()
        .border_b_1()
        .border_color(move || palette(model).hairline)
        .child(compact_property_row(
            model,
            super::icons::SHIELD,
            word(model, Msg::EnforcementLabel),
            enforcement,
        ))
        .child(compact_property_row(
            model,
            super::icons::FOLDER,
            word(model, Msg::RuleDocumentApplies),
            applies,
        ))
        .child(compact_property_row(
            model,
            super::icons::TAG,
            word(model, Msg::OperatorTags),
            view().w_full().gap_1().child(tags).child(error(
                model,
                Msg::RuleDocumentInvalidTags,
                |e| e.tags,
            )),
        ))
        .child(compact_property_row(
            model,
            super::icons::ARROW_UP_DOWN,
            word(model, Msg::RuleDocumentPriority),
            priority,
        ))
        .child(when(
            move || !locked && !repository(),
            move || {
                let mut source_tabs = super::tabs(model)
                    .compact()
                    .spoken(word(model, Msg::OriginQuestion))
                    .disabled(move || disabled(model));
                for (choice, id, label) in [
                    (
                        Origin::Operator,
                        "rule-document.origin.operator",
                        Msg::OriginOperator,
                    ),
                    (
                        Origin::Agent,
                        "rule-document.origin.agent",
                        Msg::OriginAgent,
                    ),
                ] {
                    source_tabs = source_tabs.add_fn_id(
                        id,
                        word(model, label),
                        move || model.with(|m| m.rule_document.draft.origin == choice),
                        move || update(model, |draft| draft.origin = choice),
                    );
                }
                compact_property_row(
                    model,
                    super::icons::PERSON,
                    word(model, Msg::RuleDocumentSource),
                    source_tabs,
                )
            },
        ))
        .child(when(
            move || model.with(|m| m.rule_document.draft.enforcement == Enforcement::Hard),
            move || {
                compact_property_row(
                    model,
                    super::icons::LOCK,
                    word(model, Msg::RuleDocumentGuards),
                    dynamic(move || {
                        if !repository() {
                            return text(word(model, Msg::RuleDocumentRepositoryGuards))
                                .text_size(scale::text::sized(scale::text::CAPTION))
                                .text_color(move || palette(model).muted)
                                .into_element();
                        }
                        view()
                            .w_full()
                            .gap_1p5()
                            .child(
                                view()
                                    .w_full()
                                    .flex_row()
                                    .gap_2()
                                    .style_when(compact, |s| s.flex_col())
                                    .child(
                                        view().flex_1().min_w_0().child(super::field(
                                            model,
                                            word(model, Msg::RuleDocumentShellDeny),
                                            field(
                                                model,
                                                "rule-document.shell-deny",
                                                Msg::RuleDocumentShellDeny,
                                                |d| &d.shell_deny,
                                                |d, v| d.shell_deny = v,
                                            )
                                            .multiline(2),
                                        )),
                                    )
                                    .child(
                                        view().flex_1().min_w_0().child(super::field(
                                            model,
                                            word(model, Msg::RuleDocumentWritePaths),
                                            field(
                                                model,
                                                "rule-document.write-paths",
                                                Msg::RuleDocumentWritePaths,
                                                |d| &d.write_paths,
                                                |d, v| d.write_paths = v,
                                            )
                                            .multiline(2),
                                        )),
                                    ),
                            )
                            .child(error(model, Msg::RuleDocumentInvalidShellPattern, |e| {
                                e.shell_patterns
                            }))
                            .child(error(model, Msg::RuleDocumentInvalidGuardPath, |e| e.paths))
                            .into_element()
                    }),
                )
            },
        ));

    // Align the title, keyline and properties with the editor's `pl-10` content
    // edge so block handles sit cleanly in the left margin.
    let document_top = view()
        .w_full()
        .flex_shrink_0()
        .pl_10()
        .style_when(compact, |s| s.pl_0())
        .child(
            view()
                .w_full()
                .gap_1()
                .mb_3()
                .child(title)
                .child(error(model, Msg::RuleDocumentInvalidTitle, |e| e.title))
                .child(keyline)
                .child(error(model, Msg::RuleDocumentInvalidKey, |e| e.key)),
        )
        .child(properties);

    let body = super::markdown::edit_markdown(
        model,
        "rule-document.body",
        word(model, Msg::RuleDocumentBody),
        m.rule_document.draft.body.clone(),
        move || !disabled(model),
        move |value| update(model, |draft| draft.body = value),
        Some((markdown_escape, body_ref)),
        true,
    );

    let status_errors = view()
        .w_full()
        .flex_shrink_0()
        .pl_10()
        .style_when(compact, |s| s.pl_0())
        .child(error(model, Msg::RuleDocumentInvalidBody, |e| e.body))
        .child(when(
            move || model.with(|m| m.rule_document.error.is_some()),
            move || {
                text(move || {
                    model.with(|m| {
                        m.rule_document
                            .error
                            .map(|code| m.failure_words(code))
                            .unwrap_or_default()
                    })
                })
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).danger)
            },
        ));

    view()
        .test_id("rule-document.editable")
        .w_full()
        .flex_1()
        .min_h_0()
        .pl_4()
        .pr_10()
        .pt_5()
        .pb_3()
        .style_when(compact, |s| s.px_3().pt_3().pb_2())
        .child(document_top)
        .child(body)
        .child(status_errors)
        .into_element()
}

#[derive(Default)]
pub(crate) struct RuleReading {
    pub title: Option<String>,
    pub key: String,
    pub destination: Option<Destination>,
    pub applies: AppliesTo,
    pub tags: Vec<String>,
    pub priority: i64,
    pub enforcement: Enforcement,
    pub guards: Vec<String>,
    pub body: String,
    pub literal: Option<Vec<String>>,
}

impl From<&PreferenceRecord> for RuleReading {
    fn from(record: &PreferenceRecord) -> Self {
        Self {
            key: record.key.clone(),
            destination: Some(Destination::for_scope(&record.scope)),
            applies: record.rule.applies_to.clone(),
            tags: record.tags.clone(),
            priority: record.rule.priority,
            enforcement: record.rule.enforcement,
            body: record.value.clone(),
            ..Self::default()
        }
    }
}

fn read_document(model: Signal<Model>, rule: RuleReading) -> AnyElement {
    let m = model.get();
    let heading = sanitize(
        &rule
            .title
            .unwrap_or_else(|| record_title(&rule.key, &rule.body)),
        200,
    );
    let applies = precept_ui_core::presentation::applies_words(&m, &rule.applies)
        .unwrap_or_else(|| m.word(Msg::ReviewEverywhere).to_owned());
    let properties = super::properties(model)
        .row(
            m.word(Msg::EnforcementLabel),
            m.word(enforcement_label(rule.enforcement)),
        )
        .row(m.word(Msg::AppliesTitle), applies);
    let mut remaining =
        super::properties(model).row(m.word(Msg::RuleDocumentPriority), rule.priority.to_string());
    if !rule.guards.is_empty() {
        remaining = remaining.row(m.word(Msg::RuleDocumentGuards), rule.guards.join("\n"));
    }
    let mut header = view()
        .gap_1()
        .child(
            text(heading)
                .role(AccessibilityRole::Header)
                .text_size(scale::text::sized(scale::text::TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .selectable(true),
        )
        .child(
            text(sanitize(&rule.key, 120))
                .font_family(super::fonts::UI_MONO)
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).muted)
                .selectable(true),
        );
    if let Some(destination) = rule.destination {
        header = header.child(
            text(m.word(destination_label(destination)))
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        );
    }
    let body = if let Some(lines) = rule.literal {
        view()
            .gap_1()
            .children(lines.into_iter().map(|line| {
                text(line)
                    .font_family(super::fonts::UI_MONO)
                    .selectable(true)
            }))
            .into_element()
    } else {
        super::markdown_view(model, rule.body).into_element()
    };
    view()
        .gap_4()
        .test_id("rule-document.read-only")
        .child(header)
        .child(properties)
        .child(property_row(
            model,
            m.word(Msg::OperatorTags),
            super::tag_list(model, &rule.tags),
        ))
        .child(remaining)
        .child(super::section_fn(model, word(model, Msg::RuleDocumentBody)).child(body))
        .into_element()
}
