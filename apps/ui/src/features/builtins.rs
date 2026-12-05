//! Built-in defaults and overrides for the selected workspace, presented as
//! hairline list rows grouped by category. Committed repository rules and
//! confirmed preferences of the same key outrank them.
use crate::*;
use precept_ui_core::builtins::{self, BuiltinRule, Category};
use precept_ui_core::i18n::{Msg, builtin_words};
use precept_ui_core::operator::{Enforcement, ExportTarget};
use precept_ui_core::presentation::sanitize;
use precept_ui_core::projects::active_entry;
use precept_ui_core::{BuiltinOverride, ProjectEntry};
use serde_json::{Value, json};
use tokens::palette;
use ui::{BadgeVariant, ButtonSize, ButtonVariant, badge, button, list, list_row, scale, section};

fn word(model: Signal<Model>, key: Msg) -> impl Fn() -> SharedString + 'static {
    move || model.get().word(key).into()
}

fn localized_title(m: &Model, rule: &BuiltinRule) -> String {
    builtin_words(rule.id)
        .map_or(rule.title, |(title, _)| m.word(title))
        .to_owned()
}

pub(super) fn reading(m: &Model, rule: &BuiltinRule) -> ui::RuleReading {
    let guards = rule
        .guards
        .iter()
        .map(|guard| match guard {
            builtins::BuiltinGuard::Shell(pattern) => (*pattern).to_owned(),
            builtins::BuiltinGuard::Write(paths) => paths.join(", "),
        })
        .collect();
    ui::RuleReading {
        title: Some(localized_title(m, rule)),
        key: rule.key.into(),
        tags: rule.tags.iter().map(|tag| (*tag).to_owned()).collect(),
        enforcement: rule.enforcement,
        guards,
        body: rule.body.into(),
        ..Default::default()
    }
}

fn localized_summary(m: &Model, rule: &BuiltinRule) -> String {
    builtin_words(rule.id)
        .map_or(rule.summary, |(_, summary)| m.word(summary))
        .to_owned()
}

fn writes_ready(m: &Model) -> bool {
    m.live && m.project_add.write_enabled == Some(true) && !m.builtin_busy
}

fn apply_builtins(model: Signal<Model>, method: &'static str, params: Value, toast: String) {
    let (connection_epoch, profile_epoch) = {
        let m = model.get();
        if !writes_ready(&m) {
            return;
        }
        (m.connection_epoch, m.profile_epoch)
    };
    model.update(|m| {
        m.builtin_busy = true;
        m.builtin_error = None;
    });
    features::profile::call(model, method, params, move |model, m, result| {
        if m.connection_epoch != connection_epoch {
            return;
        }
        m.builtin_busy = false;
        m.builtin_recommend_preview.clear();
        if m.profile_epoch != profile_epoch {
            return;
        }
        match result {
            Ok(_) => {
                m.resolution.loaded_key = None;
                ui::notify(ui::Tone::Success, toast);
                spawn(async move { crate::load(model) });
            }
            Err(code) => m.builtin_error = Some(code.into()),
        }
    });
}

fn toggle_default(model: Signal<Model>, rule: &BuiltinRule, enabled: bool) {
    let m = model.get();
    let (field, message) = if enabled {
        ("enable", Msg::ToastBuiltinDefaultOn)
    } else {
        ("disable", Msg::ToastBuiltinDefaultOff)
    };
    let toast = m
        .word(message)
        .replace("{name}", &localized_title(&m, rule));
    apply_builtins(
        model,
        "builtins.defaults",
        json!({(field): [rule.id]}),
        toast,
    );
}

fn set_override(model: Signal<Model>, rule: &BuiltinRule, choice: BuiltinOverride) {
    let m = model.get();
    let Some(project) = m.project() else { return };
    let (field, message) = match choice {
        BuiltinOverride::Inherit => ("inherit", Msg::ToastBuiltinInherit),
        BuiltinOverride::On => ("enable", Msg::ToastBuiltinOn),
        BuiltinOverride::Off => ("disable", Msg::ToastBuiltinOff),
    };
    let toast = m
        .word(message)
        .replace("{name}", &localized_title(&m, rule));
    apply_builtins(
        model,
        "project.builtins",
        json!({"name": project.name, (field): [rule.id]}),
        toast,
    );
}

fn enable_recommended(model: Signal<Model>) {
    let m = model.get();
    if !m.builtin_recommend_preview.is_empty() {
        let toast = m.word(Msg::ToastBuiltinRecommended).to_owned();
        apply_builtins(
            model,
            "builtins.defaults",
            json!({"enable": m.builtin_recommend_preview}),
            toast,
        );
    }
}

fn rule_row(
    model: Signal<Model>,
    m: &Model,
    rule: &'static BuiltinRule,
    entry: Option<&ProjectEntry>,
) -> AnyElement {
    let title = localized_title(m, rule);
    let summary = localized_summary(m, rule);
    let key = sanitize(rule.key, 64);
    let spoken_toggle = m.word(Msg::BuiltinToggleSpoken).replace("{title}", &title);
    let spoken_override = m
        .word(Msg::BuiltinOverrideSpoken)
        .replace("{title}", &title);
    let enabled = entry.is_some_and(|entry| entry.builtins.iter().any(|id| id == rule.id));
    let default_on = entry.is_some_and(|entry| entry.defaults.iter().any(|id| id == rule.id));
    let choice = entry.map_or(BuiltinOverride::Inherit, |entry| {
        entry.overrides.choice(rule.id)
    });
    let has_project = entry.is_some() && m.project().is_some();
    let project_choice = ui::tabs(model)
        .spoken(move || spoken_override.clone().into())
        .disabled(move || !has_project || !writes_ready(&model.get()))
        .add_fn_id(
            format!("rules.builtin.inherit.{}", rule.id),
            word(
                model,
                if default_on {
                    Msg::BuiltinDefaultOn
                } else {
                    Msg::BuiltinDefaultOff
                },
            ),
            move || choice == BuiltinOverride::Inherit,
            move || {
                if choice != BuiltinOverride::Inherit {
                    set_override(model, rule, BuiltinOverride::Inherit);
                }
            },
        )
        .add_fn_id(
            format!("rules.builtin.on.{}", rule.id),
            word(model, Msg::BuiltinOn),
            move || choice == BuiltinOverride::On,
            move || {
                if choice != BuiltinOverride::On {
                    set_override(model, rule, BuiltinOverride::On);
                }
            },
        )
        .add_fn_id(
            format!("rules.builtin.off.{}", rule.id),
            word(model, Msg::BuiltinOff),
            move || choice == BuiltinOverride::Off,
            move || {
                if choice != BuiltinOverride::Off {
                    set_override(model, rule, BuiltinOverride::Off);
                }
            },
        );
    let spoken_details = format!("{} · {key}", m.word(Msg::Details));
    let mut header = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_x_2()
        .gap_y_0p5()
        .child(text(title.clone()).font_weight(FontWeight::MEDIUM))
        .child(
            text(key.clone())
                .font_family(crate::ui::fonts::UI_MONO)
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        );
    let enforcement = match rule.enforcement {
        Enforcement::Hard => Some((Msg::EnforcementHard, BadgeVariant::Info)),
        Enforcement::Verify => Some((Msg::EnforcementVerify, BadgeVariant::Info)),
        Enforcement::Advisory => None,
    };
    if let Some((msg, variant)) = enforcement {
        header = header.child(badge(model, m.word(msg)).variant(variant));
    }
    if !rule.guards.is_empty() {
        header = header.child(
            text(
                m.word(Msg::RuleGuards)
                    .replace("{count}", &rule.guards.len().to_string()),
            )
            .text_size(scale::text::sized(scale::text::CAPTION))
            .text_color(move || palette(model).muted),
        );
    }
    let resolved = enabled
        .then(|| m.resolution.data.as_ref().and_then(|d| d.builtin(rule.id)))
        .flatten();
    let (resolved_badge, resolved_why) = match resolved {
        Some((k, r)) => (
            Some(features::preferences::mark(
                model,
                m,
                precept_ui_core::resolution::State::of(&r.reason),
                None,
            )),
            m.resolution_reason(k, r),
        ),
        None => (None, None),
    };
    if let Some(b) = resolved_badge {
        header = header.child(b);
    }

    let toggle_id = format!("rules.builtin.default.{}", rule.id);
    let detail_id = rule.id.to_owned();
    let export_id = rule.id.to_owned();

    let mut row_body = view()
        .flex_1()
        .min_w_0()
        .gap_2()
        .child(
            view()
                .flex_row()
                .items_start()
                .justify_between()
                .gap_3()
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .role(AccessibilityRole::Button)
                        .label(spoken_details)
                        .rounded(px(scale::radius::SMALL))
                        .focus_visible(move |s| {
                            s.ring(px(2.0))
                                .ring_color(palette(model).primary.opacity(0.55))
                        })
                        .on_press(move || model.update(|m| m.select_builtin(&detail_id)))
                        .gap_0p5()
                        .child(header)
                        .child(
                            text(summary)
                                .text_size(scale::text::sized(scale::text::CAPTION))
                                .text_color(move || palette(model).muted),
                        ),
                )
                .child(
                    button(model, "")
                        .test_id("rules.builtin.export")
                        .label_fn(word(model, Msg::ExportRule))
                        .size(ButtonSize::Small)
                        .variant(ButtonVariant::Ghost)
                        .disabled(move || {
                            !has_project || !model.get().live || model.get().operator.export_busy
                        })
                        .on_press(move || {
                            features::rule_documents::open_export(
                                model,
                                ExportTarget::Builtin(export_id.clone()),
                            )
                        }),
                ),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_x_4()
                .gap_y_2()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            text(m.word(Msg::BuiltinAllProjects))
                                .text_size(scale::text::sized(scale::text::CAPTION))
                                .text_color(move || palette(model).muted),
                        )
                        .child(ui::switch_id(
                            model,
                            toggle_id,
                            move || spoken_toggle.clone().into(),
                            move || default_on,
                            move || !writes_ready(&model.get()),
                            move |next| toggle_default(model, rule, next),
                        )),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            text(m.word(Msg::BuiltinThisProject))
                                .text_size(scale::text::sized(scale::text::CAPTION))
                                .text_color(move || palette(model).muted),
                        )
                        .child(project_choice),
                )
                .children((!rule.tags.is_empty()).then(|| {
                    ui::tag_list(
                        model,
                        &rule
                            .tags
                            .iter()
                            .map(|t| (*t).to_owned())
                            .collect::<Vec<_>>(),
                    )
                })),
        );
    if let Some(why) = resolved_why {
        row_body = row_body.child(
            text(why)
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        );
    }

    list_row(model).align_start().child(row_body).into_element()
}

fn category_section(
    model: Signal<Model>,
    m: &Model,
    title: Msg,
    category: Category,
    entry: Option<&ProjectEntry>,
) -> AnyElement {
    let mut rows = list(model);
    for rule in builtins::ALL.iter().filter(|r| r.category == category) {
        rows = rows.row(rule_row(model, m, rule, entry));
    }
    section(model, m.word(title)).child(rows).into_element()
}

/// Preview dialog listing recommended built-in rules before enabling them.
pub(crate) fn recommend_dialog(model: Signal<Model>) -> impl IntoElement {
    ui::dialog(model, "")
        .size(ui::DialogSize::Medium)
        .title_fn(word(model, Msg::BuiltinRecommendTitle))
        .description_fn(word(model, Msg::BuiltinRecommendBody))
        .content_fn(move || {
            let m = model.get();
            let mut items = list(model);
            for rule in m
                .builtin_recommend_preview
                .iter()
                .filter_map(|id| builtins::get(id))
            {
                items = items.row(
                    list_row(model).compact().child(
                        view()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(text(localized_title(&m, rule)).font_weight(FontWeight::MEDIUM))
                            .child(
                                text(localized_summary(&m, rule))
                                    .text_size(scale::text::sized(scale::text::CAPTION))
                                    .text_color(move || palette(model).muted),
                            ),
                    ),
                );
            }
            items.into_element()
        })
        .cancel_fn(word(model, Msg::Cancel))
        .confirm_fn(move || {
            let m = model.get();
            m.word(Msg::BuiltinRecommendApply)
                .replace("{count}", &m.builtin_recommend_preview.len().to_string())
                .into()
        })
        .confirm_disabled(move || !writes_ready(&model.get()))
        .open(move || !model.get().builtin_recommend_preview.is_empty())
        .on_cancel(move || model.update(|m| m.builtin_recommend_preview.clear()))
        .on_confirm(move || enable_recommended(model))
}

pub(crate) fn page(model: Signal<Model>) -> impl IntoElement {
    let m = model.get();
    let entry = active_entry(&m);
    let enabled_ids = entry
        .as_ref()
        .map_or(&[][..], |entry| entry.builtins.as_slice());
    let enabled_count = enabled_ids.len();
    let has_hard_enabled = enabled_ids
        .iter()
        .filter_map(|id| builtins::get(id))
        .any(|rule| rule.enforcement == Enforcement::Hard);
    let gate_off = entry.as_ref().is_some_and(|e| !e.gate);
    let recommended: Vec<_> = builtins::recommended_ids()
        .into_iter()
        .filter(|id| {
            !entry
                .as_ref()
                .is_some_and(|entry| entry.defaults.iter().any(|enabled| enabled == id))
        })
        .collect();
    let rec_pending = !recommended.is_empty();

    let status_bar = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            view()
                .flex_1()
                .min_w(px(200.0))
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(
                    badge(
                        model,
                        m.word(Msg::BuiltinCount)
                            .replace("{on}", &enabled_count.to_string())
                            .replace("{total}", &builtins::ALL.len().to_string()),
                    )
                    .variant(if enabled_count > 0 {
                        BadgeVariant::Info
                    } else {
                        BadgeVariant::Neutral
                    }),
                )
                .child(
                    text(move || {
                        let m = model.get();
                        m.word(if !m.live {
                            Msg::BuiltinOfflineHelp
                        } else if m.project_add.write_enabled != Some(true) {
                            Msg::BuiltinWritesOff
                        } else {
                            Msg::BuiltinIntro
                        })
                    })
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .text_color(move || palette(model).muted),
                ),
        )
        .child(
            button(model, "")
                .test_id("rules.builtin.enable-recommended")
                .label_fn(word(model, Msg::BuiltinEnableRecommended))
                .size(ButtonSize::Small)
                .variant(ButtonVariant::Primary)
                .disabled(move || !rec_pending || !writes_ready(&model.get()))
                .on_press(move || {
                    model.update(|m| m.builtin_recommend_preview = recommended.clone())
                }),
        );

    let mut out = view()
        .w_full()
        .max_w(px(scale::layout::CONTENT_WIDE))
        .gap_5()
        .child(status_bar);

    if let Some(err) = &m.builtin_error {
        out = out.child(
            text(m.failure_words(err))
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).error),
        );
    }

    if has_hard_enabled && gate_off {
        out = out.child(
            list(model).row(
                list_row(model)
                    .warning_tint()
                    .child(
                        text(m.word(Msg::BuiltinGateOffHint))
                            .flex_1()
                            .min_w(px(200.0))
                            .text_size(scale::text::sized(scale::text::CAPTION))
                            .text_color(move || palette(model).warning),
                    )
                    .child(
                        button(model, "")
                            .label_fn(word(model, Msg::OpenAgentsPage))
                            .size(ButtonSize::Small)
                            .on_press(move || shell::go(model, shell::Destination::Agents)),
                    ),
            ),
        );
    }

    out.child(category_section(
        model,
        &m,
        Msg::BuiltinCatWorkflow,
        Category::Workflow,
        entry.as_ref(),
    ))
    .child(category_section(
        model,
        &m,
        Msg::BuiltinCatSafety,
        Category::Safety,
        entry.as_ref(),
    ))
}
