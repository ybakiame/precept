//! Visual `.precept/rules/<id>.md` repository rule authoring wizard.
//! Validates fields, previews exact generated content (or diff against an
//! existing file) via `rules.author.preview`, and writes only on explicit
//! confirmation via `rules.author.apply`. Never commits to Git.
use crate::*;
use precept_ui_core::{
    i18n::Msg,
    operator::RuleExport,
    presentation::sanitize,
    rule_author::{AuthorPreset, AuthorStep, slug_id},
};
use tokens::palette;
use ui::{BadgeVariant, ButtonSize, ButtonVariant, badge, button, scale};

fn word(model: Signal<Model>, key: Msg) -> impl Fn() -> SharedString + 'static {
    move || model.get().word(key).into()
}

pub(crate) fn open(model: Signal<Model>) {
    model.update(|m| m.rule_author.reset_for_open());
}

fn request_preview(model: Signal<Model>) {
    let m = model.get();
    if m.rule_author.busy {
        return;
    }
    if let Err(err_msg) = m.rule_author.validate() {
        model.update(|m| m.rule_author.error = Some(m.word(err_msg).to_owned()));
        return;
    }
    let Some(project) = m
        .selected_project
        .clone()
        .or_else(|| m.project().map(|p| p.name.clone()))
    else {
        return;
    };
    let params = m.rule_author.to_rpc_params(&project);
    let epoch = m.epoch;
    model.update(|m| {
        m.rule_author.busy = true;
        m.rule_author.error = None;
    });
    super::profile::call(model, "rules.author.preview", params, move |_, m, res| {
        if m.epoch != epoch || !m.rule_author.open {
            return;
        }
        m.rule_author.busy = false;
        match res.and_then(|v| serde_json::from_value::<RuleExport>(v).map_err(|_| "Unavailable")) {
            Ok(preview) => {
                m.rule_author.preview = Some(preview);
                m.rule_author.step = AuthorStep::Preview;
            }
            Err(code) => {
                m.rule_author.error = Some(m.failure_words(code));
            }
        }
    });
}

fn apply_write(model: Signal<Model>) {
    let m = model.get();
    if m.rule_author.busy {
        return;
    }
    let Some(preview) = m.rule_author.preview.clone() else {
        return;
    };
    let Some(project) = m
        .selected_project
        .clone()
        .or_else(|| m.project().map(|p| p.name.clone()))
    else {
        return;
    };
    let mut params = m.rule_author.to_rpc_params(&project);
    params["enabled"] = serde_json::Value::Bool(true);
    params["expected_sha256"] = preview
        .sha256
        .map(serde_json::Value::String)
        .unwrap_or(serde_json::Value::Null);
    let path = preview.path;
    let epoch = m.epoch;
    model.update(|m| {
        m.rule_author.busy = true;
        m.rule_author.error = None;
    });
    super::profile::call(model, "rules.author.apply", params, move |model, m, res| {
        if m.epoch != epoch || !m.rule_author.open {
            return;
        }
        m.rule_author.busy = false;
        match res {
            Ok(_) => {
                let notice = m
                    .word(Msg::ToastRuleWritten)
                    .replace("{path}", &sanitize(&path, 120));
                m.rule_author.close();
                ui::notify(ui::Tone::Success, notice);
                crate::reconnect(model);
                super::rule_lint::check(model);
            }
            Err(code) => {
                m.rule_author.error = Some(m.failure_words(code));
            }
        }
    });
}

fn presets_row(model: Signal<Model>) -> impl IntoElement {
    let mut row = view().flex_row().flex_wrap().items_center().gap_2();
    for preset in AuthorPreset::ALL {
        let test_id = match preset {
            AuthorPreset::Blank => "rules.author.preset.blank",
            AuthorPreset::Convention => "rules.author.preset.convention",
            AuthorPreset::SafetyGuard => "rules.author.preset.safety",
            AuthorPreset::DocWorkflow => "rules.author.preset.docs",
        };
        row = row.child(
            button(model, "")
                .test_id(test_id)
                .label_fn(word(model, preset.label()))
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Small)
                .on_press(move || {
                    let locale = model.get().locale;
                    model.update(|m| m.rule_author.apply_preset(preset, locale));
                }),
        );
    }
    view()
        .gap_1()
        .child(
            text(word(model, Msg::RuleAuthorPresetLabel))
                .text_size(px(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
        .child(row)
}

fn edit_view(model: Signal<Model>) -> AnyElement {
    let enforcement_tabs =
        ["advisory", "verify", "hard"]
            .into_iter()
            .fold(ui::tabs(model), |group, level| {
                let msg = match level {
                    "advisory" => Msg::RuleAuthorEnfAdvisory,
                    "verify" => Msg::RuleAuthorEnfVerify,
                    _ => Msg::RuleAuthorEnfHard,
                };
                group.add_fn(
                    word(model, msg),
                    move || {
                        let cur = model.get().rule_author.enforcement;
                        cur == level || (cur.is_empty() && level == "advisory")
                    },
                    move || model.update(|m| m.rule_author.enforcement = level.to_owned()),
                )
            });

    view()
        .w_full()
        .gap_3()
        .child(presets_row(model))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_3()
                .child(
                    view().flex_1().min_w(px(200.0)).child(ui::field(
                        model,
                        word(model, Msg::RuleAuthorKey),
                        ui::input(model, "")
                            .test_id("rules.author.key")
                            .label_fn(word(model, Msg::RuleAuthorKey))
                            .placeholder_fn(word(model, Msg::RuleAuthorKeyHint))
                            .value(move || model.get().rule_author.key)
                            .on_change(move |v: &str| {
                                model.update(|m| {
                                    m.rule_author.key = v.chars().take(120).collect();
                                    if !m.rule_author.id_manual {
                                        m.rule_author.id = slug_id(&m.rule_author.key);
                                    }
                                    m.rule_author.error = None;
                                });
                            }),
                    )),
                )
                .child(
                    view().flex_1().min_w(px(200.0)).child(ui::field(
                        model,
                        word(model, Msg::RuleAuthorId),
                        ui::input(model, "")
                            .test_id("rules.author.id")
                            .label_fn(word(model, Msg::RuleAuthorId))
                            .value(move || model.get().rule_author.id)
                            .on_change(move |v: &str| {
                                model.update(|m| {
                                    m.rule_author.id_manual = !v.trim().is_empty();
                                    m.rule_author.id = v.chars().take(120).collect();
                                    m.rule_author.error = None;
                                });
                            }),
                    )),
                ),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(
                    text(word(model, Msg::RuleAuthorPathPreview))
                        .text_size(px(scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                )
                .child(
                    text(move || {
                        format!(
                            ".precept/rules/{}.md",
                            model.get().rule_author.effective_id()
                        )
                    })
                    .font_family(crate::ui::fonts::UI_MONO)
                    .text_size(px(scale::text::CAPTION)),
                ),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_3()
                .child(
                    view().flex_1().min_w(px(220.0)).child(ui::field(
                        model,
                        word(model, Msg::RuleAuthorTitleField),
                        ui::input(model, "")
                            .test_id("rules.author.title")
                            .label_fn(word(model, Msg::RuleAuthorTitleField))
                            .value(move || model.get().rule_author.title)
                            .on_change(move |v: &str| {
                                model.update(|m| {
                                    m.rule_author.title = v.chars().take(160).collect();
                                });
                            }),
                    )),
                )
                .child(
                    view().w(px(140.0)).child(ui::field(
                        model,
                        word(model, Msg::RuleAuthorPriority),
                        ui::input(model, "")
                            .test_id("rules.author.priority")
                            .label_fn(word(model, Msg::RuleAuthorPriority))
                            .value(move || model.get().rule_author.priority)
                            .on_change(move |v: &str| {
                                model.update(|m| {
                                    m.rule_author.priority = v.chars().take(8).collect();
                                    m.rule_author.error = None;
                                });
                            }),
                    )),
                ),
        )
        .child(ui::field(
            model,
            word(model, Msg::RuleAuthorEnforcement),
            enforcement_tabs,
        ))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_3()
                .child(
                    view().flex_1().min_w(px(200.0)).child(ui::field(
                        model,
                        word(model, Msg::RuleAuthorTags),
                        ui::input(model, "")
                            .label_fn(word(model, Msg::RuleAuthorTags))
                            .value(move || model.get().rule_author.tags)
                            .on_change(move |v: &str| {
                                model
                                    .update(|m| m.rule_author.tags = v.chars().take(240).collect());
                            }),
                    )),
                )
                .child(
                    view().flex_1().min_w(px(200.0)).child(ui::field(
                        model,
                        word(model, Msg::RuleAuthorPaths),
                        ui::input(model, "")
                            .label_fn(word(model, Msg::RuleAuthorPaths))
                            .value(move || model.get().rule_author.paths)
                            .on_change(move |v: &str| {
                                model.update(|m| {
                                    m.rule_author.paths = v.chars().take(400).collect()
                                });
                            }),
                    )),
                ),
        )
        .child(when(
            move || model.get().rule_author.enforcement == "hard",
            move || {
                view()
                    .gap_3()
                    .child(ui::field(
                        model,
                        word(model, Msg::RuleAuthorShellDeny),
                        ui::input(model, "")
                            .multiline(2)
                            .label_fn(word(model, Msg::RuleAuthorShellDeny))
                            .value(move || model.get().rule_author.shell_deny)
                            .on_change(move |v: &str| {
                                model.update(|m| {
                                    m.rule_author.shell_deny = v.chars().take(1024).collect();
                                });
                            }),
                    ))
                    .child(ui::field(
                        model,
                        word(model, Msg::RuleAuthorWritePaths),
                        ui::input(model, "")
                            .multiline(2)
                            .label_fn(word(model, Msg::RuleAuthorWritePaths))
                            .value(move || model.get().rule_author.write_paths)
                            .on_change(move |v: &str| {
                                model.update(|m| {
                                    m.rule_author.write_paths = v.chars().take(1024).collect();
                                });
                            }),
                    ))
                    .into_element()
            },
        ))
        .child(ui::field(
            model,
            word(model, Msg::RuleAuthorBody),
            ui::input(model, "")
                .test_id("rules.author.body")
                .multiline(4)
                .label_fn(word(model, Msg::RuleAuthorBody))
                .value(move || model.get().rule_author.body)
                .on_change(move |v: &str| {
                    model.update(|m| {
                        m.rule_author.body = v.chars().take(8000).collect();
                        m.rule_author.error = None;
                    });
                }),
        ))
        .child(
            text(move || model.get().rule_author.error.unwrap_or_default())
                .text_size(px(scale::text::CAPTION))
                .text_color(move || palette(model).danger),
        )
        .into_element()
}

fn preview_view(model: Signal<Model>) -> AnyElement {
    let m = model.get();
    let Some(preview) = m.rule_author.preview.clone() else {
        return view().into_element();
    };
    let (state_msg, state_variant) = match (preview.valid, preview.state.as_str()) {
        (false, _) | (_, "invalid") => (Msg::RuleAuthorStateInvalid, BadgeVariant::Danger),
        (_, "same") => (Msg::RuleAuthorStateSame, BadgeVariant::Neutral),
        (_, "different") => (Msg::RuleAuthorStateDifferent, BadgeVariant::Info),
        _ => (Msg::RuleAuthorStateAbsent, BadgeVariant::Success),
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
                                .text_size(px(scale::text::CAPTION)),
                        )
                        .child(badge(model, m.word(state_msg)).variant(state_variant)),
                )
                .child(
                    button(model, "")
                        .test_id("rules.author.back")
                        .label_fn(word(model, Msg::RuleAuthorBack))
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Small)
                        .disabled(move || model.get().rule_author.busy)
                        .on_press(move || {
                            model.update(|m| {
                                m.rule_author.step = AuthorStep::Edit;
                                m.rule_author.error = None;
                            })
                        }),
                ),
        )
        .child(
            text(m.word(Msg::RuleAuthorGitNotice))
                .text_size(px(scale::text::CAPTION))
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
                        .text_size(px(scale::text::CAPTION)),
                ),
        );
    }
    body.child(
        text(move || model.get().rule_author.error.unwrap_or_default())
            .text_size(px(scale::text::CAPTION))
            .text_color(move || palette(model).danger),
    )
    .into_element()
}

pub(crate) fn dialog(model: Signal<Model>) -> impl IntoElement {
    ui::dialog(model, "")
        .size(ui::DialogSize::Large)
        .icon(icons::FILE, ui::DialogTone::Accent)
        .title_fn(word(model, Msg::RuleAuthorTitle))
        .description_fn(word(model, Msg::RuleAuthorHelp))
        .content_fn(move || {
            let step = computed(move || model.get().rule_author.step);
            dynamic(move || match step.get() {
                AuthorStep::Edit => edit_view(model),
                AuthorStep::Preview => preview_view(model),
            })
            .into_element()
        })
        .cancel_fn(word(model, Msg::Cancel))
        .confirm_fn(move || {
            let m = model.get();
            match m.rule_author.step {
                AuthorStep::Edit => m.word(Msg::RuleAuthorPreviewBtn).into(),
                AuthorStep::Preview => m
                    .word(
                        if m.rule_author
                            .preview
                            .as_ref()
                            .is_some_and(|p| p.state == "different")
                        {
                            Msg::RuleAuthorUpdateBtn
                        } else {
                            Msg::RuleAuthorWriteBtn
                        },
                    )
                    .into(),
            }
        })
        .confirm_disabled(move || {
            let m = model.get();
            if m.rule_author.busy || !m.rule_lint_ready() {
                return true;
            }
            match m.rule_author.step {
                AuthorStep::Edit => false,
                AuthorStep::Preview => m.rule_author.preview.as_ref().is_none_or(|p| {
                    !p.valid || !matches!(p.state.as_str(), "absent" | "different")
                }),
            }
        })
        .open(move || model.get().rule_author.open)
        .on_cancel(move || model.update(|m| m.rule_author.close()))
        .on_confirm(move || match model.get().rule_author.step {
            AuthorStep::Edit => request_preview(model),
            AuthorStep::Preview => apply_write(model),
        })
}
