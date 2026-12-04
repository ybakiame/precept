//! Shared editable and read-only rule documents.
use super::{prelude::*, properties::property_row};
use precept_ui_core::{
    i18n::Msg,
    operator::{AppliesTo, Enforcement, Origin, PreferenceRecord, canonical_tags},
    presentation::sanitize,
    rule_document::{Destination, Draft, RuleDocument, record_title},
};

fn word(model: Signal<Model>, message: Msg) -> impl Fn() -> SharedString + 'static {
    move || model.get().word(message).into()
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

pub(crate) fn rule_document_action(document: &RuleDocument) -> Msg {
    if document.draft.destination == Destination::Repository {
        Msg::RuleDocumentPreview
    } else if document
        .revision
        .as_ref()
        .is_some_and(|r| r.status == "confirmed")
    {
        Msg::SaveRuleEdit
    } else {
        Msg::RuleDocumentSuggest
    }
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
                .text_size(px(scale::text::CAPTION))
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
    let key_ref = element_ref();
    let body_ref = element_ref();
    let tags_ref = element_ref();
    for (id, reference) in [
        ("review.field.key", key_ref),
        ("review.field.value", body_ref),
        ("review.field.tags", tags_ref),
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
    let destination = if locked {
        text(word(
            model,
            destination_label(m.rule_document.draft.destination),
        ))
        .test_id("rule-document.destination.locked")
        .into_element()
    } else {
        let mut tabs = super::tabs(model)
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
    };
    let title = field(
        model,
        "rule-document.title",
        Msg::RuleDocumentHeading,
        |d| &d.title,
        |d, value| d.set_title(&value),
    )
    .placeholder_fn(word(model, Msg::RuleDocumentHeading))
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
    .element_ref(&key_ref)
    .max_length(120);

    let mut enforcement = super::tabs(model)
        .spoken(word(model, Msg::EnforcementLabel))
        .disabled(move || disabled(model));
    for (choice, id) in [
        (Enforcement::Advisory, "rule-document.enforcement.advisory"),
        (Enforcement::Verify, "rule-document.enforcement.verify"),
        (Enforcement::Hard, "rule-document.enforcement.hard"),
    ] {
        enforcement = enforcement.add_fn_id(
            id,
            word(model, enforcement_label(choice)),
            move || model.with(|m| m.rule_document.draft.enforcement == choice),
            move || update(model, |draft| draft.enforcement = choice),
        );
    }
    let selector = |id, label, get, set| {
        view().flex_1().min_w_0().child(super::field(
            model,
            word(model, label),
            field(model, id, label, get, set),
        ))
    };
    let apply_fields = view()
        .gap_2()
        .child(
            view()
                .flex_row()
                .gap_2()
                .child(selector(
                    "rule-document.agents",
                    Msg::AppliesAgents,
                    |d| &d.agents,
                    |d, v| d.agents = v,
                ))
                .child(selector(
                    "rule-document.languages",
                    Msg::AppliesLanguages,
                    |d| &d.languages,
                    |d, v| d.languages = v,
                )),
        )
        .child(
            view()
                .flex_row()
                .gap_2()
                .child(selector(
                    "rule-document.paths",
                    Msg::AppliesPaths,
                    |d| &d.paths,
                    |d, v| d.paths = v,
                ))
                .child(selector(
                    "rule-document.task-tags",
                    Msg::AppliesTaskTags,
                    |d| &d.task_tags,
                    |d, v| d.task_tags = v,
                )),
        )
        .child(error(model, Msg::RuleDocumentInvalidApplies, |e| e.applies));
    let tags = super::tag_editor(
        model,
        move || model.with(|m| m.rule_document.draft.tags.clone()),
        move || model.with(|m| m.rule_document.draft.tag_input.clone()),
    )
    .element_ref(&tags_ref)
    .test_id("rule-document.tags")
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
    let properties = view()
        .gap_3()
        .child(property_row(
            model,
            m.word(Msg::EnforcementLabel),
            enforcement,
        ))
        .child(property_row(model, m.word(Msg::AppliesTitle), apply_fields))
        .child(property_row(
            model,
            m.word(Msg::OperatorTags),
            view()
                .gap_1()
                .child(tags)
                .child(error(model, Msg::RuleDocumentInvalidTags, |e| e.tags)),
        ))
        .child(property_row(
            model,
            m.word(Msg::RuleDocumentPriority),
            view()
                .gap_1()
                .child(
                    field(
                        model,
                        "rule-document.priority",
                        Msg::PriorityLabel,
                        |d| &d.priority,
                        |d, v| d.priority = v,
                    )
                    .max_length(8),
                )
                .child(error(model, Msg::RuleDocumentInvalidPriority, |e| {
                    e.priority
                })),
        ))
        .child(when(
            move || !locked && !repository(),
            move || {
                property_row(
                    model,
                    model.get().word(Msg::OriginQuestion),
                    super::radio_group(model, word(model, Msg::OriginQuestion))
                        .option(
                            model.get().word(Msg::OriginOperator),
                            move || {
                                model.with(|m| m.rule_document.draft.origin == Origin::Operator)
                            },
                            move || update(model, |draft| draft.origin = Origin::Operator),
                        )
                        .option(
                            model.get().word(Msg::OriginAgent),
                            move || model.with(|m| m.rule_document.draft.origin == Origin::Agent),
                            move || update(model, |draft| draft.origin = Origin::Agent),
                        ),
                )
            },
        ))
        .child(when(
            move || model.with(|m| m.rule_document.draft.enforcement == Enforcement::Hard),
            move || {
                property_row(
                    model,
                    model.get().word(Msg::RuleDocumentGuards),
                    dynamic(move || {
                        if !repository() {
                            return text(word(model, Msg::RuleDocumentRepositoryGuards))
                                .text_color(move || palette(model).muted)
                                .into_element();
                        }
                        view()
                            .gap_2()
                            .child(super::field(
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
                            ))
                            .child(super::field(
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
                            ))
                            .child(error(model, Msg::RuleDocumentInvalidShellPattern, |e| {
                                e.shell_patterns
                            }))
                            .child(error(model, Msg::RuleDocumentInvalidGuardPath, |e| e.paths))
                            .into_element()
                    }),
                )
            },
        ));

    view()
        .gap_4()
        .test_id("rule-document.editable")
        .child(
            view()
                .gap_2()
                .child(title)
                .child(error(model, Msg::RuleDocumentInvalidTitle, |e| e.title))
                .child(key)
                .child(error(model, Msg::RuleDocumentInvalidKey, |e| e.key))
                .child(when(
                    move || repository() && model.with(|m| m.rule_document.draft.valid_key()),
                    move || {
                        text(move || {
                            model.with(|m| {
                                format!(
                                    ".precept/rules/{}.md",
                                    m.rule_document.draft.repository_id()
                                )
                            })
                        })
                        .font_family(super::fonts::UI_MONO)
                        .text_size(px(scale::text::CAPTION))
                        .text_color(move || palette(model).muted)
                    },
                ))
                .child(destination),
        )
        .child(properties)
        .child(
            super::section_fn(model, word(model, Msg::RuleDocumentBody))
                .child(super::markdown::edit_markdown(
                    model,
                    "rule-document.body",
                    word(model, Msg::RuleDocumentBody),
                    m.rule_document.draft.body.clone(),
                    move || !disabled(model),
                    move |value| update(model, |draft| draft.body = value),
                    Some((escape, body_ref)),
                ))
                .child(error(model, Msg::RuleDocumentInvalidBody, |e| e.body)),
        )
        .child(
            text(move || {
                model.with(|m| {
                    m.rule_document
                        .error
                        .map(|code| m.failure_words(code))
                        .unwrap_or_default()
                })
            })
            .text_size(px(scale::text::CAPTION))
            .text_color(move || palette(model).danger),
        )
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
                .text_size(px(scale::text::TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .selectable(true),
        )
        .child(
            text(sanitize(&rule.key, 120))
                .font_family(super::fonts::UI_MONO)
                .text_size(px(scale::text::CAPTION))
                .text_color(move || palette(model).muted)
                .selectable(true),
        );
    if let Some(destination) = rule.destination {
        header = header.child(
            text(m.word(destination_label(destination)))
                .text_size(px(scale::text::CAPTION))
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
