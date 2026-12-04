//! Preferences: the project's confirmed effective preferences, narrowed by
//! tag filters and the filter text above them, in one virtualized list in the
//! page's scroll.
use crate::*;
use precept_ui_core::i18n::Msg;
use precept_ui_core::presentation::sanitize;
use precept_ui_core::resolution::{self, State, Tone};
use precept_ui_core::{Model, Preference};
use shell::*;
use std::rc::Rc;
use tokens::palette;

/// Where an effective preference applies, in the operator's words.
fn scope_word(m: &Model, scope: &str) -> String {
    match scope {
        "global" => m.word(Msg::ScopePersonal).to_owned(),
        "project" => m.word(Msg::ScopeThisProject).to_owned(),
        other => sanitize(other, 64),
    }
}

/// The tag filters: All, then every tag in use with its count. Several
/// selected tags narrow to the rows carrying all of them.
fn tag_filters(model: Signal<Model>, current: &Model) -> AnyElement {
    let counts = current.tag_counts();
    let colors = ui::button(model, "")
        .label_fn(move || model.get().word(Msg::TagColorsOpen).into())
        .size(ui::ButtonSize::Small)
        .variant(ui::ButtonVariant::Ghost)
        .icon(ui::icons::TAG)
        .on_press(move || features::tags::open(model));
    if counts.is_empty() {
        return view()
            .flex_row()
            .items_center()
            .justify_end()
            .child(colors)
            .into_element();
    }
    let mut row = view()
        .flex_1()
        .min_w_0()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_1()
        .child(
            ui::button(model, "")
                .label_fn(move || model.get().word(Msg::TagsAll).into())
                .size(ui::ButtonSize::Small)
                .variant(ui::ButtonVariant::Ghost)
                .selected(move || model.get().tag_filter.is_empty())
                .on_press(move || model.update(|m| m.clear_tags())),
        );
    for (name, count) in counts {
        let (is, toggle) = (name.clone(), name.clone());
        row = row.child(ui::tag_toggle(
            model,
            &name,
            count,
            move || model.get().tag_filter.contains(&is),
            move || model.update(|m| m.toggle_tag(&toggle)),
        ));
    }
    let several = current.tag_filter.len() > 1;
    view()
        .gap_1()
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .child(row)
                .child(colors),
        )
        .child(if several {
            text(current.word(Msg::TagFilterHelp))
                .text_size(px(ui::scale::text::CAPTION))
                .text_color(move || palette(model).muted)
                .into_element()
        } else {
            view().into_element()
        })
        .into_element()
}

/// The open details: a preference or a repository rule, as title,
/// description and Markdown.
fn open_detail(m: &Model) -> Option<(String, String, String)> {
    if let Some(r) = m.preference_detail() {
        return Some((
            sanitize(&r.key, 120),
            format!(
                "{} · {}",
                scope_word(m, &r.scope),
                precept_ui_core::presentation::hashtags(&r.tags)
            ),
            r.value.clone(),
        ));
    }
    if let Some(r) = m.rule_detail() {
        let mut text = r.text.clone();
        if !r.allowed_values.is_empty() {
            text = format!("{text}\n\n`{}`", r.allowed_values.join("` | `"));
        }
        return Some((
            sanitize(r.title.as_deref().unwrap_or(&r.key), 120),
            format!(
                "{} · {}",
                sanitize(&r.file, 120),
                precept_ui_core::presentation::hashtags(&r.tags)
            ),
            text,
        ));
    }
    let b = m.builtin_detail()?;
    let title = precept_ui_core::i18n::builtin_words(b.id)
        .map_or(b.title, |(t, _)| m.word(t))
        .to_owned();
    let tags: Vec<String> = b.tags.iter().map(|t| (*t).to_owned()).collect();
    let mut text = b.body.to_owned();
    if !b.guards.is_empty() {
        let mut guard_lines = Vec::new();
        for g in b.guards {
            match g {
                precept_ui_core::builtins::BuiltinGuard::Shell(deny) => {
                    guard_lines.push(format!("- shell deny: `{deny}`"));
                }
                precept_ui_core::builtins::BuiltinGuard::Write(paths) => {
                    guard_lines.push(format!("- write protect: `{}`", paths.join("`, `")));
                }
            }
        }
        text = format!("{text}\n\n**Guards**\n{}", guard_lines.join("\n"));
    }
    Some((
        title,
        format!(
            "{} · {}",
            m.word(Msg::RuleSourceBuiltIn),
            precept_ui_core::presentation::hashtags(&tags)
        ),
        text,
    ))
}

/// The selected rule in a dialog: its Markdown rendered, where it lives and
/// its tags; Copy puts the text on the clipboard. Mounted by the shell.
pub(crate) fn detail_dialog(model: Signal<Model>) -> impl IntoElement {
    let selected = move || open_detail(&model.get());
    ui::dialog(model, "")
        .size(ui::DialogSize::Large)
        .title_fn(move || selected().map(|d| d.0).unwrap_or_default().into())
        .description_fn(move || selected().map(|d| d.1).unwrap_or_default().into())
        .content_fn(move || {
            let value = selected().map(|d| d.2).unwrap_or_default();
            scroll()
                .max_h(px(440.0))
                .w_full()
                .child(ui::markdown_view(model, value))
                .into_element()
        })
        .cancel_fn(move || model.get().word(Msg::CloseDialog).into())
        .confirm_fn(move || model.get().word(Msg::CopyRule).into())
        .open(move || selected().is_some())
        .on_cancel(move || {
            model.update(|m| {
                m.selected_preference = None;
                m.selected_rule = None;
                m.selected_builtin = None;
            })
        })
        .on_confirm(move || {
            if let Some(d) = selected() {
                drop(set_clipboard(d.2));
                ui::notify(ui::Tone::Success, model.get().word(Msg::CopiedShort));
            }
        })
}

/// One confirmed row: key and Details, the value's first line, then where it
/// applies and its tags.
fn row(model: Signal<Model>, r: &Preference, index: usize) -> AnyElement {
    // Untracked: a row is rebuilt with the page (locale, data), never by an
    // unrelated update of the model.
    let m = model.get_untracked();
    let key = sanitize(&r.key, 64);
    let spoken = format!("{} · {key}", m.word(Msg::Details));
    let (resolved_mark, why) = resolution_of(
        model,
        &m,
        r.id.and_then(|id| m.resolution.data.as_ref()?.profile(id)),
    );
    view()
        .px_4()
        .py_2p5()
        .gap_0p5()
        .bg(move || ui::tokens::canvas_panel(model))
        .hover(move |s| {
            s.bg(ui::tokens::mix(
                ui::tokens::canvas_panel(model),
                palette(model).text,
                0.04,
            ))
        })
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    text(key)
                        .font_weight(FontWeight::SEMIBOLD)
                        .flex_1()
                        .min_w_0(),
                )
                .child(resolved_mark)
                .child(
                    ui::button(model, "")
                        .label_fn(move || model.get().word(Msg::Details).into())
                        .spoken(move || spoken.clone().into())
                        .size(ui::ButtonSize::Small)
                        .variant(ui::ButtonVariant::Ghost)
                        .on_press(move || model.update(|m| m.select_preference(index))),
                ),
        )
        .child(text(sanitize(
            &precept_ui_core::presentation::preview_line(&r.value, 160),
            170,
        )))
        .child(why.unwrap_or_else(|| view().into_element()))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(
                    text(scope_word(&m, &r.scope))
                        .text_size(px(ui::scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                )
                .child(ui::tag_list(model, &r.tags))
                .child(match r.enforcement.as_deref() {
                    Some(e @ ("verify" | "hard")) => ui::badge(
                        model,
                        m.word(if e == "hard" {
                            Msg::EnforcementHard
                        } else {
                            Msg::EnforcementVerify
                        }),
                    )
                    .variant(ui::BadgeVariant::Info)
                    .into_element(),
                    _ => view().into_element(),
                })
                .child(
                    text(
                        r.applies_to
                            .as_ref()
                            .and_then(|a| precept_ui_core::presentation::applies_words(&m, a))
                            .unwrap_or_default(),
                    )
                    .text_size(px(ui::scale::text::CAPTION))
                    .text_color(move || palette(model).muted),
                ),
        )
        .into_element()
}

/// What a rule's checks found now, as a badge (`None` when it has none).
fn check_badge(model: Signal<Model>, m: &Model, checks: &serde_json::Value) -> AnyElement {
    let n = |k: &str| {
        checks
            .get(k)
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0)
    };
    let (label, variant) = match checks.get("status").and_then(serde_json::Value::as_str) {
        Some("verified") => (
            m.word(Msg::CheckVerified)
                .replace("{passed}", &n("passed").to_string())
                .replace("{total}", &n("total").to_string()),
            ui::BadgeVariant::Success,
        ),
        Some("failing") => (
            m.word(Msg::CheckFailing).replace(
                "{file}",
                &sanitize(
                    checks
                        .pointer("/failure/file")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("?"),
                    80,
                ),
            ),
            ui::BadgeVariant::Danger,
        ),
        Some("unavailable") => (
            m.word(Msg::CheckUnavailable).to_owned(),
            ui::BadgeVariant::Warning,
        ),
        _ => return view().into_element(),
    };
    ui::badge(model, label).variant(variant).into_element()
}

/// One committed repository rule: key and Details, its first line, then its
/// file, check result, enforcement and tags.
fn rule_row(model: Signal<Model>, r: &precept_ui_core::RepositoryRule, index: usize) -> AnyElement {
    let m = model.get();
    let key = sanitize(&r.key, 64);
    // A rule with a title is named by it; its key follows, quietly.
    let name = r
        .title
        .as_deref()
        .map_or_else(|| key.clone(), |t| sanitize(t, 80));
    let preview = match &r.title {
        Some(t) => precept_ui_core::presentation::preview_after_title(&r.text, t, 160),
        None => precept_ui_core::presentation::preview_line(&r.text, 160),
    };
    let spoken = format!("{} · {key}", m.word(Msg::Details));
    let (resolved_mark, why) = resolution_of(
        model,
        &m,
        m.resolution.data.as_ref().and_then(|d| d.repository(&r.id)),
    );
    let mut meta = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(
            text(sanitize(&r.file, 120))
                .text_size(px(ui::scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
        .child(check_badge(model, &m, &r.checks))
        .child(ui::tag_list(model, &r.tags));
    if let Some(e @ ("verify" | "hard")) = r.enforcement.as_deref() {
        meta = meta.child(
            ui::badge(
                model,
                m.word(if e == "hard" {
                    Msg::EnforcementHard
                } else {
                    Msg::EnforcementVerify
                }),
            )
            .variant(ui::BadgeVariant::Info),
        );
    }
    if r.guards > 0 {
        meta = meta.child(
            text(
                m.word(Msg::RuleGuards)
                    .replace("{count}", &r.guards.to_string()),
            )
            .text_size(px(ui::scale::text::CAPTION))
            .text_color(move || palette(model).muted),
        );
        // Whether the gate is switched on, never a claim that it enforced.
        let gate_on = m.project().is_some_and(|p| {
            m.data
                .as_ref()
                .and_then(|d| d.directory.iter().find(|e| e.name == p.name))
                .is_some_and(|e| e.gate)
        });
        meta = meta.child(
            ui::badge(
                model,
                m.word(if gate_on {
                    Msg::RuleGateOn
                } else {
                    Msg::RuleGateOff
                }),
            )
            .variant(if gate_on {
                ui::BadgeVariant::Info
            } else {
                ui::BadgeVariant::Neutral
            }),
        );
    }
    view()
        .px_4()
        .py_2p5()
        .gap_0p5()
        .style_when(move || index > 0, |s| s.border_t_1())
        .border_color(move || palette(model).hairline)
        .hover(move |s| {
            s.bg(ui::tokens::mix(
                ui::tokens::canvas_panel(model),
                palette(model).text,
                0.04,
            ))
        })
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap_x_2()
                        .child(text(name.clone()).font_weight(FontWeight::SEMIBOLD))
                        .child(
                            text(if name == key {
                                String::new()
                            } else {
                                key.clone()
                            })
                            .text_size(px(ui::scale::text::CAPTION))
                            .text_color(move || palette(model).muted),
                        ),
                )
                .child(resolved_mark)
                .child(
                    ui::button(model, "")
                        .label_fn(move || model.get().word(Msg::Details).into())
                        .spoken(move || spoken.clone().into())
                        .size(ui::ButtonSize::Small)
                        .variant(ui::ButtonVariant::Ghost)
                        .on_press(move || model.update(|m| m.select_rule(index))),
                ),
        )
        .child(text(sanitize(&preview, 170)))
        .child(meta)
        .child(why.unwrap_or_else(|| view().into_element()))
        .into_element()
}

/// The repository's committed rules: what outranks preferences of their key.
/// Read-only; uncommitted and invalid files are named, not shown.
fn contracts(model: Signal<Model>, current: &Model) -> impl IntoElement {
    let context = current.project().map(|p| p.context.clone());
    let rules = context
        .as_ref()
        .map(|c| c.repository_rules.clone())
        .unwrap_or_default();
    let note = |s: String| {
        text(s)
            .text_size(px(ui::scale::text::CAPTION))
            .text_color(move || palette(model).muted)
            .into_element()
    };
    let mut section = view()
        .gap_2()
        .child(text(current.word(Msg::ContractsHeading)).font_weight(FontWeight::SEMIBOLD));
    if rules.is_empty() {
        section = section.child(
            view()
                .px_3()
                .py_2p5()
                .rounded(px(ui::scale::radius::CONTROL))
                .border_1()
                .border_color(move || palette(model).hairline)
                .bg(move || ui::tokens::canvas_panel(model))
                .gap_0p5()
                .child(note(current.word(Msg::ContractsNone).into()))
                .child(note(current.word(Msg::ContractsSource).into())),
        );
    } else {
        let mut list = ui::list_surface(model);
        for (i, r) in rules.iter().take(50).enumerate() {
            list = list.child(rule_row(model, r, i));
        }
        section = section
            .child(list)
            .child(note(current.word(Msg::ContractsSource).into()));
    }
    if let Some(c) = &context {
        let pending = c.pending_rules.len();
        if pending > 0 {
            section = section.child(note(
                current
                    .word(Msg::RulesPending)
                    .replace("{count}", &pending.to_string()),
            ));
        }
        match c
            .contract_resolution
            .get("status")
            .and_then(serde_json::Value::as_str)
        {
            Some("invalid_source") => {
                let files: Vec<String> = c
                    .contract_resolution
                    .get("invalid_files")
                    .and_then(serde_json::Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(serde_json::Value::as_str)
                    .map(|f| sanitize(f, 120))
                    .collect();
                section = section.child(
                    ui::badge(
                        model,
                        current
                            .word(Msg::RulesInvalid)
                            .replace("{files}", &files.join(", ")),
                    )
                    .variant(ui::BadgeVariant::Danger),
                );
            }
            Some("source_unavailable") => {
                section = section.child(note(current.word(Msg::RulesUnreadable).into()));
            }
            _ => {}
        }
    }
    section
}

/// A resolution state as a mark: its word, toned by what it asks of the
/// operator (a decision, nothing, or a quiet fact).
pub(crate) fn mark(
    model: Signal<Model>,
    m: &Model,
    state: State,
    count: Option<usize>,
) -> AnyElement {
    let word = m.word(state.word());
    ui::badge(
        model,
        match count {
            Some(n) => format!("{word} {n}"),
            None => word.to_owned(),
        },
    )
    .variant(match (state, state.tone()) {
        (State::Conflict, _) => ui::BadgeVariant::Danger,
        (_, Tone::Attention) => ui::BadgeVariant::Warning,
        (_, Tone::Reached) => ui::BadgeVariant::Success,
        (_, Tone::Quiet) => ui::BadgeVariant::Neutral,
    })
    .into_element()
}

fn caption(model: Signal<Model>, line: String) -> AnyElement {
    text(line)
        .text_size(px(ui::scale::text::CAPTION))
        .text_color(move || palette(model).muted)
        .into_element()
}

/// A rule's resolution and, when it does not simply apply, why.
fn resolution_of(
    model: Signal<Model>,
    m: &Model,
    found: Option<(&resolution::Key, &resolution::Rule)>,
) -> (AnyElement, Option<AnyElement>) {
    match found {
        Some((key, rule)) => (
            mark(model, m, State::of(&rule.reason), None),
            m.resolution_reason(key, rule)
                .map(|why| caption(model, why)),
        ),
        None => (view().into_element(), None),
    }
}

/// How many rules end in each state, as one row of marks; or the reading,
/// refused or incomplete state of the resolution.
fn summary(model: Signal<Model>, m: &Model) -> Option<AnyElement> {
    let r = &m.resolution;
    if let Some(code) = &r.error {
        return Some(
            text(m.failure_words(code))
                .text_size(px(ui::scale::text::CAPTION))
                .text_color(move || palette(model).error)
                .into_element(),
        );
    }
    let Some(data) = &r.data else {
        // Only a live daemon resolves rules; a preview has nothing to read.
        return m
            .live
            .then(|| caption(model, m.word(Msg::ResolveLoading).into()));
    };
    let mut row = view().flex_row().flex_wrap().items_center().gap_2();
    for (state, n) in data.counts() {
        row = row.child(mark(model, m, state, Some(n)));
    }
    if !data.complete {
        row = row.child(caption(model, m.word(Msg::ResolveIncomplete).into()));
    }
    Some(row.into_element())
}

/// One rule that does not reach agents, or waits for a decision: its key,
/// where it comes from, its mark and why.
fn resolved_row(
    model: Signal<Model>,
    m: &Model,
    key: &resolution::Key,
    rule: &resolution::Rule,
) -> AnyElement {
    let source = match (rule.source.as_str(), rule.scope.as_deref()) {
        ("repository", _) => format!(
            "{} · {}",
            m.word(Msg::RuleSourceRepository),
            rule.file.clone().unwrap_or_default()
        ),
        ("built_in", _) => m.word(Msg::RuleSourceBuiltIn).to_owned(),
        (_, Some("personal")) => format!(
            "#{} · {}",
            rule.profile_id().unwrap_or_default(),
            m.word(Msg::ScopePersonal)
        ),
        _ => format!(
            "#{} · {}",
            rule.profile_id().unwrap_or_default(),
            m.word(Msg::ScopeThisProject)
        ),
    };
    let mut body = view().flex_1().min_w_0().gap_0p5().child(
        view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_x_2()
            .child(text(sanitize(&key.key, 64)).font_weight(FontWeight::SEMIBOLD))
            .child(caption(model, source)),
    );
    if let Some(why) = m.resolution_reason(key, rule) {
        body = body.child(caption(model, why));
    }
    view()
        .flex_row()
        .items_start()
        .gap_3()
        .py_2()
        .border_t_1()
        .border_color(move || palette(model).hairline)
        .child(body)
        .child(
            view()
                .flex_shrink_0()
                .child(mark(model, m, State::of(&rule.reason), None)),
        )
        .into_element()
}

/// A titled group of resolved rows (nothing when it has none).
fn resolved_section(
    model: Signal<Model>,
    m: &Model,
    title: Msg,
    keep: impl Fn(State) -> bool,
) -> Option<AnyElement> {
    let data = m.resolution.data.as_ref()?;
    let rows: Vec<AnyElement> = data
        .keys
        .iter()
        .flat_map(|k| k.rules.iter().map(move |r| (k, r)))
        .filter(|(_, r)| keep(State::of(&r.reason)))
        .take(200)
        .map(|(k, r)| resolved_row(model, m, k, r))
        .collect();
    if rows.is_empty() {
        return None;
    }
    Some(
        view()
            .gap_2()
            .child(
                text(m.word(title))
                    .role(AccessibilityRole::Header)
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(ui::surface(model).child(view().children(rows)))
            .into_element(),
    )
}

fn builtin_row(
    model: Signal<Model>,
    m: &Model,
    b: &precept_ui_core::BuiltinRule,
    index: usize,
) -> AnyElement {
    let key = sanitize(&b.key, 64);
    let name = precept_ui_core::i18n::builtin_words(&b.id)
        .map_or_else(|| sanitize(&b.title, 80), |(t, _)| m.word(t).to_owned());
    let preview = precept_ui_core::i18n::builtin_words(&b.id).map_or_else(
        || precept_ui_core::presentation::preview_after_title(&b.text, &b.title, 160),
        |(_, s)| m.word(s).to_owned(),
    );
    let spoken = format!("{} · {key}", m.word(Msg::Details));
    let (resolved_mark, why) = resolution_of(
        model,
        m,
        m.resolution.data.as_ref().and_then(|d| d.builtin(&b.id)),
    );
    let entry = precept_ui_core::projects::active_entry(m);
    let source = entry.as_ref().map_or(Msg::RuleSourceBuiltIn, |entry| {
        if entry.overrides.choice(&b.id) == precept_ui_core::BuiltinOverride::On {
            Msg::BuiltinThisProject
        } else if entry.defaults.contains(&b.id) {
            Msg::BuiltinAllProjects
        } else {
            Msg::RuleSourceBuiltIn
        }
    });
    let mut meta = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(
            text(m.word(source))
                .text_size(px(ui::scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
        .child(ui::tag_list(model, &b.tags));
    if b.enforcement == "hard" {
        meta = meta
            .child(ui::badge(model, m.word(Msg::EnforcementHard)).variant(ui::BadgeVariant::Info));
    }
    if b.guards > 0 {
        let gate_on = entry.is_some_and(|e| e.gate);
        meta = meta
            .child(
                text(
                    m.word(Msg::RuleGuards)
                        .replace("{count}", &b.guards.to_string()),
                )
                .text_size(px(ui::scale::text::CAPTION))
                .text_color(move || palette(model).muted),
            )
            .child(
                ui::badge(
                    model,
                    m.word(if gate_on {
                        Msg::RuleGateOn
                    } else {
                        Msg::RuleGateOff
                    }),
                )
                .variant(if gate_on {
                    ui::BadgeVariant::Info
                } else {
                    ui::BadgeVariant::Neutral
                }),
            );
    }
    let detail_id = b.id.clone();
    view()
        .px_4()
        .py_2p5()
        .gap_0p5()
        .style_when(move || index > 0, |s| s.border_t_1())
        .border_color(move || palette(model).hairline)
        .hover(move |s| {
            s.bg(ui::tokens::mix(
                ui::tokens::canvas_panel(model),
                palette(model).text,
                0.04,
            ))
        })
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap_x_2()
                        .child(text(name.clone()).font_weight(FontWeight::SEMIBOLD))
                        .child(
                            text(if name == key {
                                String::new()
                            } else {
                                key.clone()
                            })
                            .text_size(px(ui::scale::text::CAPTION))
                            .text_color(move || palette(model).muted),
                        ),
                )
                .child(resolved_mark)
                .child(
                    ui::button(model, "")
                        .label_fn(move || model.get().word(Msg::Details).into())
                        .spoken(move || spoken.clone().into())
                        .size(ui::ButtonSize::Small)
                        .variant(ui::ButtonVariant::Ghost)
                        .on_press(move || model.update(|m| m.select_builtin(&detail_id))),
                ),
        )
        .child(text(sanitize(&preview, 170)))
        .child(meta)
        .child(why.unwrap_or_else(|| view().into_element()))
        .into_element()
}

fn builtins_section(model: Signal<Model>, current: &Model) -> Option<AnyElement> {
    let rules = current
        .project()
        .map(|p| &p.context.builtin_rules)
        .filter(|r| !r.is_empty())?;
    let mut list = ui::list_surface(model);
    for (i, b) in rules.iter().take(50).enumerate() {
        list = list.child(builtin_row(model, current, b, i));
    }
    Some(
        view()
            .gap_2()
            .child(
                text(current.word(Msg::BuiltinEffectiveHeading))
                    .role(AccessibilityRole::Header)
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(list)
            .into_element(),
    )
}

pub(crate) fn preferences(model: Signal<Model>) -> impl IntoElement {
    let current = model.get();
    let rows: Rc<Vec<Preference>> = Rc::new(current.rows().into_iter().cloned().collect());
    let mut body = view()
        .w_full()
        .max_w(px(ui::scale::layout::CONTENT_WIDE))
        .gap_4()
        .child(summary(model, &current))
        .child(resolved_section(
            model,
            &current,
            Msg::RulesDecisionHeading,
            |s| s.tone() == Tone::Attention,
        ))
        .child(features::rule_lint::panel(model))
        .child(contracts(model, &current))
        .children(builtins_section(model, &current));
    let mut list = view().gap_3().child(
        view()
            .flex_row()
            .items_center()
            .gap_2()
            .child(
                text(move || model.get().word(Msg::PreferencesHeading))
                    .role(AccessibilityRole::Header)
                    .font_weight(FontWeight::SEMIBOLD)
                    .flex_1(),
            )
            .child(caption(
                model,
                current
                    .word(Msg::ConfirmedCount)
                    .replace("{count}", &rows.len().to_string()),
            )),
    );
    list = list.child(tag_filters(model, &current));
    if rows.is_empty() {
        list = list.child(card(
            model,
            current.word(Msg::NoMatching),
            vec![
                current.word(Msg::EmptyPreferences).into(),
                current.word(Msg::FilterRecovery).into(),
            ],
        ));
    } else {
        list = list.child(
            ui::list_surface(model).child(
                virtual_list(rows.len(), {
                    let rows = rows.clone();
                    move |at: Position| {
                        let rows = rows.clone();
                        dynamic(move || {
                            let index = at.index();
                            match rows.get(index) {
                                Some(r) => row(model, r, index),
                                None => view().into_element(),
                            }
                        })
                    }
                })
                .viewport(ListViewport::Parent)
                .estimated_item_size(px(104.0))
                .separator(move || view().h(px(1.0)).bg(move || palette(model).hairline)),
            ),
        );
    }
    body = body.child(list).child(resolved_section(
        model,
        &current,
        Msg::RulesNotReceivedHeading,
        |s| {
            matches!(
                s,
                State::Outranked | State::Replaced | State::Off | State::Elsewhere
            )
        },
    ));
    body
}

/// Reads how every rule of `project` resolves (`context.resolve`).
pub(crate) fn load_resolution(
    model: Signal<Model>,
    project: String,
    key: Option<(usize, String, Option<i64>)>,
) {
    model.update(|m| {
        let r = &mut m.resolution;
        if r.project.as_deref() != Some(project.as_str()) {
            r.data = None;
        }
        r.project = Some(project.clone());
        r.busy = true;
        r.error = None;
        r.loaded_key = None;
    });
    super::profile::call(
        model,
        "context.resolve",
        serde_json::json!({ "project": project }),
        move |_, m, r| {
            if m.resolution.project.as_deref() != Some(project.as_str()) {
                return;
            }
            m.resolution.busy = false;
            match r.and_then(precept_ui_core::resolution::Resolved::parse) {
                Ok(data) => {
                    m.resolution.data = Some(data);
                    m.resolution.loaded_key = key;
                }
                Err(code) => {
                    m.resolution.loaded_key = None;
                    m.resolution.error = Some(code.into());
                }
            }
        },
    );
}

/// Keeps the resolution aligned with the project's rules while Rules is
/// shown: a new context read (a refresh or a project change) or an applied
/// decision (a new commit) reads it again.
pub(crate) fn watch(model: Signal<Model>) {
    let ready = computed(move || {
        let m = model.get();
        (
            shell::current(&m) == shell::Destination::Rules && m.live,
            m.data.as_ref().map(|d| std::sync::Arc::as_ptr(d) as usize),
            m.selected_project.clone(),
            m.operator.receipt.as_ref().map(|r| r.commit_sequence),
        )
    });
    effect(move || {
        let (shown, data, project, commit_seq) = ready.get();
        if !shown {
            return;
        }
        let (Some(data_ptr), Some(project)) = (data, project) else {
            return;
        };
        let key = (data_ptr, project.clone(), commit_seq);
        untracked(|| {
            if model.get_untracked().resolution.loaded_key.as_ref() != Some(&key) {
                load_resolution(model, project, Some(key));
            }
        });
    });
}
