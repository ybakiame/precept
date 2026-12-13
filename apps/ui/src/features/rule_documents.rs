//! Desktop routing for the shared rule document and the existing write previews.
use crate::{tokens::palette, *};
use precept_ui_core::{
    i18n::Msg,
    operator::{ExportTarget, RuleExport},
    presentation::sanitize,
    rule_document::{Destination, Draft},
};
use ui::{BadgeVariant, ButtonSize, ButtonVariant, badge, button, scale};

fn word(model: Signal<Model>, message: Msg) -> impl Fn() -> SharedString + 'static {
    move || model.with(|m| m.word(message)).into()
}

pub(crate) fn open(model: Signal<Model>, destination: Destination) {
    model.update(|m| {
        m.rule_document.open(Draft {
            destination,
            ..Draft::default()
        })
    });
    if model.with(|m| m.live && m.profile_info.is_none() && m.operator.info.is_none()) {
        super::profile::read(model);
    }
}

pub(crate) fn edit(model: Signal<Model>) {
    model.update(|m| {
        if let Some(record) = m
            .operator
            .record()
            .filter(|r| precept_ui_core::operator::editable(r))
            .cloned()
        {
            m.rule_document.open(Draft::from_record(&record));
            m.rule_document.revision = Some(record);
        }
    });
}

pub(crate) fn open_export(model: Signal<Model>, source: ExportTarget) {
    model.update(|m| {
        let draft = Draft {
            destination: Destination::Repository,
            ..Default::default()
        };
        let record = if let ExportTarget::Convention(id) = source {
            let Some(record) = m
                .operator
                .record()
                .filter(|r| r.id == id && r.status == "confirmed")
            else {
                return;
            };
            Some(record.clone())
        } else {
            None
        };
        m.rule_document.open(draft);
        m.rule_document.revision = record;
        m.rule_document.export = Some(source);
    });
}

fn preview_export(model: Signal<Model>, m: &Model, source: ExportTarget) {
    let Some(project) = project(m) else { return };
    let (method, params) = match &source {
        ExportTarget::Convention(id) => {
            if m.rule_document.revision.as_ref() != m.operator.record() {
                return;
            }
            (
                "rules.export",
                serde_json::json!({"id": id, "project": project}),
            )
        }
        ExportTarget::Builtin(id) => (
            "rules.builtin.export",
            serde_json::json!({"id": id, "project": project}),
        ),
    };
    let (epoch, generation) = (m.epoch, m.rule_document.generation);
    model.update(|m| m.rule_document.busy = true);
    super::profile::call(model, method, params, move |_, m, result| {
        if m.epoch != epoch || m.rule_document.generation != generation {
            return;
        }
        m.rule_document.busy = false;
        match result.and_then(|value| {
            serde_json::from_value::<RuleExport>(value).map_err(|_| "Unavailable")
        }) {
            Ok(preview) => {
                m.rule_document.close();
                m.operator.export = Some((source, preview));
            }
            Err(code) => m.rule_document.error = Some(code),
        }
    });
}

fn export_document(model: Signal<Model>, m: &Model, source: &ExportTarget) -> AnyElement {
    let reading = match source {
        ExportTarget::Convention(_) => m.rule_document.revision.as_ref().map(ui::RuleReading::from),
        ExportTarget::Builtin(id) => {
            precept_ui_core::builtins::get(id).map(|rule| super::builtins::reading(m, rule))
        }
    };
    let Some(mut reading) = reading else {
        return crate::ui::nothing();
    };
    reading.destination = Some(Destination::Repository);
    scroll()
        .w_full()
        .flex_1()
        .min_h_0()
        .child(
            view()
                .w_full()
                .px_6()
                .py_5()
                .gap_2()
                .child(ui::rule_document(
                    model,
                    ui::RuleDocumentMode::Read(Box::new(reading)),
                ))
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
                )),
        )
        .into_element()
}

fn project(m: &Model) -> Option<String> {
    m.selected_project
        .clone()
        .or_else(|| m.project().map(|p| p.name.clone()))
}

fn submit(model: Signal<Model>) {
    let m = model.get();
    let document = &m.rule_document;
    if document.busy || !document.open {
        return;
    }
    if let Some(export) = document.export.clone() {
        if ready(&m) {
            preview_export(model, &m, export);
        }
        return;
    }
    if ui::rule_document_errors(&document.draft).any() {
        model.update(|m| m.rule_document.attempted = true);
        return;
    }
    if document.draft.destination != Destination::Repository {
        if !ready(&m) {
            return;
        }
        if super::review::prepare_document(model) {
            model.update(|m| m.rule_document.close());
        } else {
            model.update(|m| m.rule_document.error = Some("Conflict"));
        }
        return;
    }
    if !m.rule_lint_ready() {
        return;
    }
    let Some(params) = project(&m).and_then(|project| document.draft.repository_params(&project))
    else {
        return;
    };
    let (epoch, generation) = (m.epoch, document.generation);
    model.update(|m| {
        m.rule_document.busy = true;
        m.rule_document.error = None;
    });
    super::profile::call(
        model,
        "rules.author.preview",
        params.clone(),
        move |_, m, result| {
            if m.epoch != epoch || m.rule_document.generation != generation {
                return;
            }
            m.rule_document.busy = false;
            match result
                .and_then(|v| serde_json::from_value::<RuleExport>(v).map_err(|_| "Unavailable"))
            {
                Ok(preview) => m.rule_document.preview = Some((preview, params)),
                Err(code) => m.rule_document.error = Some(code),
            }
        },
    );
}

fn apply_write(model: Signal<Model>) {
    let m = model.get();
    if m.rule_document.busy || !m.rule_lint_ready() {
        return;
    }
    let Some((preview, mut params)) =
        m.rule_document.preview.clone().filter(|(preview, params)| {
            preview.valid
                && matches!(preview.state.as_str(), "absent" | "different")
                && params["project"].as_str() == project(&m).as_deref()
        })
    else {
        return;
    };
    params["enabled"] = serde_json::json!(true);
    params["expected_sha256"] = serde_json::json!(preview.sha256);
    let (epoch, generation) = (m.epoch, m.rule_document.generation);
    model.update(|m| {
        m.rule_document.busy = true;
        m.rule_document.error = None;
    });
    super::profile::call(
        model,
        "rules.author.apply",
        params,
        move |model, m, result| {
            if m.epoch != epoch || m.rule_document.generation != generation {
                return;
            }
            m.rule_document.busy = false;
            match result {
                Ok(_) => {
                    m.rule_document.close();
                    ui::notify(
                        ui::Tone::Success,
                        m.word(Msg::ToastRuleWritten)
                            .replace("{path}", &sanitize(&preview.path, 120)),
                    );
                    crate::reconnect(model);
                    super::rule_lint::check(model);
                }
                Err(code) => m.rule_document.error = Some(code),
            }
        },
    );
}

fn ready(m: &Model) -> bool {
    if m.rule_document.export.is_some() {
        return m.live && m.project().is_some() && !m.operator.export_busy;
    }
    match m.rule_document.draft.destination {
        Destination::Repository => m.rule_lint_ready(),
        destination => {
            !m.operator.busy
                && !m.operator.outcome_unknown
                && (destination != Destination::Project || m.selected_project.is_some())
                && m.profile_info
                    .as_ref()
                    .or(m.operator.info.as_ref())
                    .is_some_and(|info| info.selected)
        }
    }
}

fn preview_view(model: Signal<Model>) -> AnyElement {
    let m = model.get();
    let Some(preview) = m
        .rule_document
        .preview
        .as_ref()
        .map(|(preview, _)| preview.clone())
    else {
        return crate::ui::nothing();
    };
    let (state_msg, state_variant) = match (preview.valid, preview.state.as_str()) {
        (false, _) | (_, "invalid") => (Msg::RuleDocumentFileInvalid, BadgeVariant::Danger),
        (_, "same") => (Msg::RuleDocumentFileSame, BadgeVariant::Neutral),
        (_, "different") => (Msg::RuleDocumentFileDifferent, BadgeVariant::Info),
        _ => (Msg::RuleDocumentFileAbsent, BadgeVariant::Success),
    };
    let mut body = view()
        .w_full()
        .gap_3()
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            text(sanitize(&preview.path, 160))
                                .font_family(crate::ui::fonts::UI_MONO)
                                .text_size(scale::text::sized(scale::text::CAPTION)),
                        )
                        .child(badge(model, m.word(state_msg)).variant(state_variant)),
                )
                .child(
                    button(model, "")
                        .test_id("rules.author.back")
                        .label_fn(word(model, Msg::RuleDocumentBack))
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Small)
                        .disabled(move || model.get().rule_document.busy)
                        .on_press(move || {
                            model.update(|m| {
                                m.rule_document.preview = None;
                                m.rule_document.error = None;
                            })
                        }),
                ),
        )
        .child(
            text(m.word(Msg::RuleDocumentGitNotice))
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        );
    if preview.state == "different"
        && let Some(current) = preview.current
    {
        body = body.child(ui::text_diff(model, current, preview.text));
    } else {
        body = body.child(
            scroll()
                .max_h(px(320.0))
                .w_full()
                .rounded(px(scale::radius::CONTROL))
                .bg(move || palette(model).inset)
                .child(
                    text(preview.text)
                        .p_3()
                        .selectable(true)
                        .font_family(crate::ui::fonts::UI_MONO)
                        .text_size(scale::text::sized(scale::text::CAPTION)),
                ),
        );
    }
    scroll()
        .w_full()
        .flex_1()
        .min_h_0()
        .child(body.px_6().py_5().child(when(
            move || model.with(|m| m.rule_document.error.is_some()),
            move || {
                text(move || {
                    model
                        .get()
                        .rule_document
                        .error
                        .map(|code| model.get().failure_words(code))
                        .unwrap_or_default()
                })
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).danger)
            },
        )))
        .into_element()
}

pub(crate) fn dialog(model: Signal<Model>) -> impl IntoElement {
    let previewing = computed(move || model.get().rule_document.preview.is_some());
    let title_ref = element_ref();
    let escape = signal_with(None::<std::rc::Rc<dyn Fn() -> bool>>, SignalEquals::Never);
    let open = computed(move || model.get().rule_document.open);
    effect(move || {
        if open.get() {
            on_key_with(
                "Escape",
                KeyOptions {
                    when: nsh_core::keymap::When::Always,
                    over_focused: nsh_core::keymap::OverFocused::Always,
                    ..Default::default()
                },
                move |_| {
                    let dismissed = escape.get_untracked().is_some_and(|dismiss| dismiss());
                    if !dismissed {
                        model.update(|m| {
                            if !m.rule_document.busy {
                                m.rule_document.close();
                            }
                        });
                    }
                },
            );
        }
    });
    let close_dialog = move || {
        model.update(|m| {
            if !m.rule_document.busy {
                m.rule_document.close();
            }
        });
    };
    ui::dialog(model, "")
        .size(ui::DialogSize::Document)
        .document_layout()
        .title_in_content()
        .close_on_escape(false)
        .title_fn(word(model, Msg::RuleDocumentTitle))
        .header_fn(move || ui::rule_document_header(model, close_dialog))
        .footer_note_fn(move || ui::rule_document_footer_note(model))
        .initial_focus(&title_ref)
        .confirm_id("rule-document.primary")
        .content_fn(move || {
            view()
                .w_full()
                .flex_1()
                .min_h_0()
                .child(dynamic(move || {
                    let previewing = previewing.get();
                    untracked(|| {
                        if previewing {
                            preview_view(model)
                        } else {
                            let m = model.get_untracked();
                            if let Some(source) = &m.rule_document.export {
                                export_document(model, &m, source)
                            } else {
                                ui::rule_document(
                                    model,
                                    ui::RuleDocumentMode::Edit {
                                        title: title_ref,
                                        escape,
                                    },
                                )
                            }
                        }
                    })
                }))
                .into_element()
        })
        .cancel_fn(word(model, Msg::Cancel))
        .confirm_fn(move || {
            let m = model.get();
            m.word(if let Some((preview, _)) = &m.rule_document.preview {
                if preview.state == "different" {
                    Msg::RuleDocumentUpdateFile
                } else {
                    Msg::RuleDocumentWriteFile
                }
            } else {
                ui::rule_document_action(&m.rule_document)
            })
            .into()
        })
        .confirm_disabled(move || {
            let m = model.get();
            m.rule_document.busy
                || !ready(&m)
                || m.rule_document
                    .preview
                    .as_ref()
                    .is_some_and(|(preview, _)| {
                        !preview.valid || !matches!(preview.state.as_str(), "absent" | "different")
                    })
        })
        .open(move || open.get())
        .on_cancel(close_dialog)
        .on_confirm(move || {
            if previewing.get() {
                apply_write(model)
            } else {
                submit(model)
            }
        })
}
