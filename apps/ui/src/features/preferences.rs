//! Rules → Effective: what agents receive in the active workspace, rendered as
//! one table-like hairline list grouped in resolution order (Repository rules,
//! Preferences, Built-in) with quiet state filter chips and tag filters.
use crate::*;
use precept_ui_core::builtins as builtin_catalog;
use precept_ui_core::i18n::Msg;
use precept_ui_core::presentation::sanitize;
use precept_ui_core::resolution::{self, RulesStateFilter, State, Tone};
use precept_ui_core::{Model, Preference};
use std::rc::Rc;
use tokens::{compact, palette};
use ui::{
    BadgeVariant, ButtonSize, ButtonVariant, ChipVariant, badge, button, chip, list_group_header,
    list_row, list_surface, scale,
};

const COL_SOURCE: f32 = 112.0;
const COL_ENFORCEMENT: f32 = 104.0;
const COL_TAGS: f32 = 144.0;
const COL_STATE: f32 = 104.0;
/// The rule column never collapses below this, even in the narrowest window.
const COL_RULE_MIN: f32 = 160.0;

/// Where an effective preference applies, in the operator's words.
fn scope_word(m: &Model, scope: &str) -> String {
    match scope {
        "global" => m.word(Msg::PersonalGlobal).to_owned(),
        "project" => m.word(Msg::ScopeThisProject).to_owned(),
        other => sanitize(other, 64),
    }
}

/// Quiet tag indicators inside the table's Tags column (dot + muted name).
fn inline_tags(model: Signal<Model>, tags: &[String]) -> AnyElement {
    let mut row = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_x_2()
        .gap_y_0p5();
    for name in tags.iter().take(3) {
        let dot_key = name.clone();
        let label = sanitize(name, 24);
        row = row.child(
            view()
                .flex_row()
                .items_center()
                .gap_1()
                .child(ui::color_dot(move || ui::tag_color(model, &dot_key), 6.0))
                .child(
                    text(label)
                        .text_size(scale::text::sized(scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                ),
        );
    }
    row.into_element()
}

/// Explains whether an active built-in rule is enabled by the Personal
/// default or by this project's override.
fn builtin_enable_source(m: &Model, id: &str) -> Option<Msg> {
    let entry = precept_ui_core::projects::active_entry(m)?;
    if entry.overrides.choice(id) == precept_ui_core::BuiltinOverride::On {
        Some(Msg::BuiltinEnabledByProject)
    } else if entry.defaults.iter().any(|d| d == id) {
        Some(Msg::BuiltinEnabledByDefault)
    } else {
        None
    }
}

/// The open details: a preference, a repository rule, or a built-in rule.
fn open_detail(m: &Model) -> Option<(ui::RuleReading, Option<String>)> {
    use precept_ui_core::operator::Enforcement;
    use precept_ui_core::rule_document::Destination;
    if let Some(r) = m.preference_detail() {
        return Some((
            ui::RuleReading {
                key: r.key.clone(),
                destination: Some(if r.scope == "global" {
                    Destination::Personal
                } else {
                    Destination::Project
                }),
                applies: r.applies_to.clone().unwrap_or_default(),
                tags: r.tags.clone(),
                priority: r.priority.unwrap_or_default(),
                enforcement: r
                    .enforcement
                    .as_deref()
                    .and_then(Enforcement::parse)
                    .unwrap_or_default(),
                body: r.value.clone(),
                ..Default::default()
            },
            None,
        ));
    }
    if let Some(r) = m.rule_detail() {
        let mut body = r.text.clone();
        if !r.allowed_values.is_empty() {
            body = format!("{body}\n\n`{}`", r.allowed_values.join("` | `"));
        }
        return Some((
            ui::RuleReading {
                title: r.title.clone(),
                key: r.key.clone(),
                destination: Some(Destination::Repository),
                applies: r
                    .applies_to
                    .as_ref()
                    .and_then(|value| serde_json::from_value(value.clone()).ok())
                    .unwrap_or_default(),
                tags: r.tags.clone(),
                priority: r.priority,
                guards: (r.guards > 0)
                    .then(|| {
                        m.word(Msg::RuleGuards)
                            .replace("{count}", &r.guards.to_string())
                    })
                    .into_iter()
                    .collect(),
                enforcement: r
                    .enforcement
                    .as_deref()
                    .and_then(Enforcement::parse)
                    .unwrap_or_default(),
                body,
                ..Default::default()
            },
            Some(sanitize(&r.file, 120)),
        ));
    }
    let builtin = m.builtin_detail()?;
    let detail_source = match builtin_enable_source(m, builtin.id) {
        Some(why) => format!("{} · {}", m.word(Msg::RuleSourceBuiltIn), m.word(why)),
        None => m.word(Msg::RuleSourceBuiltIn).into(),
    };
    Some((super::builtins::reading(m, builtin), Some(detail_source)))
}

/// The selected rule in a shared read-only document with its Copy action.
pub(crate) fn detail_dialog(model: Signal<Model>) -> impl IntoElement {
    let selected = move || open_detail(&model.get());
    ui::dialog(model, "")
        .size(ui::DialogSize::Document)
        .title_in_content()
        .title_fn(move || model.with(|m| m.word(Msg::RuleDocumentTitle)).into())
        .description_fn(move || {
            selected()
                .and_then(|(_, source)| source)
                .unwrap_or_default()
                .into()
        })
        .content_fn(move || {
            selected()
                .map(|(rule, _)| {
                    ui::rule_document(model, ui::RuleDocumentMode::Read(Box::new(rule)))
                })
                .unwrap_or_else(|| view().into_element())
        })
        .cancel_fn(move || model.with(|m| m.word(Msg::CloseDialog)).into())
        .confirm_fn(move || model.with(|m| m.word(Msg::CopyRule)).into())
        .open(move || selected().is_some())
        .on_cancel(move || {
            model.update(|m| {
                m.selected_preference = None;
                m.selected_rule = None;
                m.selected_builtin = None;
            })
        })
        .on_confirm(move || {
            if let Some((rule, _)) = selected() {
                drop(set_clipboard_text(rule.body));
                ui::notify(ui::Tone::Success, model.with(|m| m.word(Msg::CopiedShort)));
            }
        })
}

/// A rule's title on one line and its key below it, both cut with an
/// ellipsis so a long title never runs into the next column.
fn title_and_key(
    model: Signal<Model>,
    title: impl Into<SharedString>,
    key: Option<String>,
) -> View {
    // Each line is a row whose text may shrink below its content: a text
    // directly in a column lays out at zero width in the headless engine, and
    // one in a row without shrink runs into the next column on Windows.
    let line = |label: Text| {
        view()
            .flex_row()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .child(label.truncate().min_w_0().flex_1())
    };
    let mut cell = view()
        .w_full()
        .min_w_0()
        .child(line(text(title.into()).font_weight(FontWeight::MEDIUM)));
    if let Some(key) = key {
        cell = cell.child(line(
            text(key)
                .font_family(crate::ui::fonts::UI_MONO)
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        ));
    }
    cell
}

/// One table row layout shared by Repository, Preference, Built-in, and
/// non-delivered rules: Rule | Source | Enforcement | Tags | State.
#[allow(clippy::too_many_arguments)]
fn table_row(
    model: Signal<Model>,
    rule_col: AnyElement,
    source_col: String,
    enforcement_col: AnyElement,
    tags_col: AnyElement,
    state_col: AnyElement,
    spoken: Option<String>,
    on_press: Option<Box<dyn Fn()>>,
) -> AnyElement {
    let is_compact = compact();
    let mut row = list_row(model).compact();
    if let Some(label) = spoken {
        row = row.spoken(move || label.clone().into());
    }
    if let Some(cb) = on_press {
        row = row.on_press(cb);
    }
    row = row
        // The Rule column clips what is still wider than it (long paths and
        // keys truncate inside it) instead of running under Source.
        .child(
            view()
                .flex_1()
                .min_w(px(COL_RULE_MIN))
                .overflow_hidden()
                .child(rule_col),
        )
        .child(
            view()
                .w(px(COL_SOURCE))
                .flex_shrink_0()
                .child(badge(model, source_col)),
        )
        .child(
            view()
                .w(px(COL_ENFORCEMENT))
                .flex_shrink_0()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_1()
                .child(enforcement_col),
        );
    if !is_compact {
        row = row.child(view().w(px(COL_TAGS)).flex_shrink_0().child(tags_col));
    }
    row.child(
        view()
            .w(px(COL_STATE))
            .flex_shrink_0()
            .items_end()
            .child(state_col),
    )
    .into_element()
}

/// The column header row at the top of the unified Rules table.
fn table_header(model: Signal<Model>, m: &Model) -> AnyElement {
    let is_compact = compact();
    let col = |label: Msg| {
        text(m.word(label))
            .text_size(scale::text::sized(scale::text::CAPTION))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(move || palette(model).muted)
    };
    let mut row = view()
        .w_full()
        .flex_row()
        .items_center()
        .gap_3()
        .px_4()
        .py_2()
        .child(view().flex_1().min_w_0().child(col(Msg::RulesColRule)))
        .child(
            view()
                .w(px(COL_SOURCE))
                .flex_shrink_0()
                .child(col(Msg::RulesColSource)),
        )
        .child(
            view()
                .w(px(COL_ENFORCEMENT))
                .flex_shrink_0()
                .child(col(Msg::RulesColEnforcement)),
        );
    if !is_compact {
        row = row.child(
            view()
                .w(px(COL_TAGS))
                .flex_shrink_0()
                .child(col(Msg::RulesColTags)),
        );
    }
    row.child(
        view()
            .w(px(COL_STATE))
            .flex_shrink_0()
            .items_end()
            .child(col(Msg::RulesColState)),
    )
    .into_element()
}

fn enforcement_cell(
    model: Signal<Model>,
    m: &Model,
    enforcement: Option<&str>,
    guards: u64,
    gate_on: bool,
) -> AnyElement {
    let mut col = view().flex_row().flex_wrap().items_center().gap_1();
    match enforcement {
        Some("hard") => {
            col = col.child(badge(model, m.word(Msg::EnforcementHard)).variant(BadgeVariant::Info));
        }
        Some("verify") => {
            col =
                col.child(badge(model, m.word(Msg::EnforcementVerify)).variant(BadgeVariant::Info));
        }
        _ => {
            col = col.child(caption(model, m.word(Msg::EnforcementAdvisory).into()));
        }
    }
    if guards > 0 {
        col = col.child(
            badge(
                model,
                m.word(if gate_on {
                    Msg::RuleGateOn
                } else {
                    Msg::RuleGateOff
                }),
            )
            .variant(if gate_on {
                BadgeVariant::Info
            } else {
                BadgeVariant::Neutral
            }),
        );
    }
    col.into_element()
}

/// One confirmed preference row inside the unified Effective table.
fn pref_row(model: Signal<Model>, r: &Preference, index: usize) -> AnyElement {
    let m = model.get_untracked();
    let key = sanitize(&r.key, 64);
    let preview = precept_ui_core::presentation::preview_line(&r.value, 96);
    let (resolved_mark, why) = resolution_of(
        model,
        &m,
        r.id.and_then(|id| m.resolution.data.as_ref()?.profile(id)),
    );
    let state_col = if r.id.is_some_and(|id| {
        m.resolution
            .data
            .as_ref()
            .and_then(|d| d.profile(id))
            .is_some()
    }) {
        resolved_mark
    } else {
        mark(model, &m, State::Applies, None)
    };
    let mut rule_col = view().w_full().gap_0p5().min_w_0().child(title_and_key(
        model,
        sanitize(&preview, 96),
        Some(key.clone()),
    ));
    if let Some(why) = why {
        rule_col = rule_col.child(why);
    }
    if let Some(applies) = r
        .applies_to
        .as_ref()
        .and_then(|a| precept_ui_core::presentation::applies_words(&m, a))
    {
        rule_col = rule_col.child(caption(model, applies));
    }
    let spoken = format!("{} · {key}", m.word(Msg::Details));
    table_row(
        model,
        rule_col.into_element(),
        scope_word(&m, &r.scope),
        enforcement_cell(model, &m, r.enforcement.as_deref(), 0, false),
        inline_tags(model, &r.tags),
        state_col,
        Some(spoken),
        Some(Box::new(move || {
            model.update(|m| m.select_preference(index))
        })),
    )
}

/// What a repository rule's checks found now, as a badge.
fn check_badge(model: Signal<Model>, m: &Model, checks: &serde_json::Value) -> Option<AnyElement> {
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
            BadgeVariant::Success,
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
            BadgeVariant::Danger,
        ),
        Some("unavailable") => (
            m.word(Msg::CheckUnavailable).to_owned(),
            BadgeVariant::Warning,
        ),
        _ => return None,
    };
    Some(badge(model, label).variant(variant).into_element())
}

/// One committed repository rule row inside the unified Effective table.
fn repo_rule_row(
    model: Signal<Model>,
    m: &Model,
    r: &precept_ui_core::RepositoryRule,
    index: usize,
    gate_on: bool,
) -> AnyElement {
    let key = sanitize(&r.key, 64);
    let name = r
        .title
        .as_deref()
        .map_or_else(|| key.clone(), |t| sanitize(t, 80));
    let (resolved_mark, why) = resolution_of(
        model,
        m,
        m.resolution.data.as_ref().and_then(|d| d.repository(&r.id)),
    );
    let state_col = if m
        .resolution
        .data
        .as_ref()
        .and_then(|d| d.repository(&r.id))
        .is_some()
    {
        resolved_mark
    } else {
        mark(model, m, State::Applies, None)
    };
    let top = title_and_key(model, name.clone(), (name != key).then(|| key.clone()));
    // The path shrinks and truncates within the Rule column; badges keep
    // their size beside it.
    let mut sub = view()
        .flex_row()
        .w_full()
        .min_w_0()
        .items_center()
        .gap_2()
        .child(
            text(sanitize(&r.file, 120))
                .font_family(crate::ui::fonts::UI_MONO)
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).muted)
                .truncate()
                .min_w_0()
                .flex_shrink(1.0),
        );
    if let Some(chk) = check_badge(model, m, &r.checks) {
        sub = sub.child(chk);
    }
    if r.guards > 0 {
        sub = sub.child(caption(
            model,
            m.word(Msg::RuleGuards)
                .replace("{count}", &r.guards.to_string()),
        ));
    }
    let mut rule_col = view().w_full().gap_0p5().min_w_0().child(top).child(sub);
    if let Some(why) = why {
        rule_col = rule_col.child(why);
    }
    let spoken = format!("{} · {key}", m.word(Msg::Details));
    table_row(
        model,
        rule_col.into_element(),
        m.word(Msg::RuleSourceRepository).to_owned(),
        enforcement_cell(model, m, r.enforcement.as_deref(), r.guards, gate_on),
        inline_tags(model, &r.tags),
        state_col,
        Some(spoken),
        Some(Box::new(move || model.update(|m| m.select_rule(index)))),
    )
}

/// One active built-in rule row inside the unified Effective table.
fn builtin_rule_row(
    model: Signal<Model>,
    m: &Model,
    b: &precept_ui_core::BuiltinRule,
) -> AnyElement {
    let key = sanitize(&b.key, 64);
    let name = precept_ui_core::i18n::builtin_words(&b.id)
        .map_or_else(|| sanitize(&b.title, 80), |(t, _)| m.word(t).to_owned());
    let (resolved_mark, why) = resolution_of(
        model,
        m,
        m.resolution.data.as_ref().and_then(|d| d.builtin(&b.id)),
    );
    let state_col = if m
        .resolution
        .data
        .as_ref()
        .and_then(|d| d.builtin(&b.id))
        .is_some()
    {
        resolved_mark
    } else {
        mark(model, m, State::Applies, None)
    };
    let entry = precept_ui_core::projects::active_entry(m);
    let gate_on = entry.as_ref().is_some_and(|e| e.gate);
    let enabled_by = builtin_enable_source(m, &b.id);
    let mut rule_col = view().w_full().gap_0p5().min_w_0().child(title_and_key(
        model,
        name.clone(),
        Some(key.clone()),
    ));
    if let Some(why) = why {
        rule_col = rule_col.child(why);
    }
    let detail_id = b.id.clone();
    let spoken = match enabled_by {
        Some(why) => format!("{} · {key} · {}", m.word(Msg::Details), m.word(why)),
        None => format!("{} · {key}", m.word(Msg::Details)),
    };
    let row = table_row(
        model,
        rule_col.into_element(),
        m.word(Msg::RuleSourceBuiltIn).to_owned(),
        enforcement_cell(model, m, Some(b.enforcement.as_str()), b.guards, gate_on),
        inline_tags(model, &b.tags),
        state_col,
        Some(spoken),
        Some(Box::new(move || {
            model.update(|m| m.select_builtin(&detail_id))
        })),
    );
    match enabled_by {
        Some(why) => ui::with_tooltip(model, row, move || {
            let m = model.get();
            format!("{} · {}", m.word(Msg::RuleSourceBuiltIn), m.word(why)).into()
        }),
        None => row,
    }
}

/// One resolved rule that is off, overridden, or waiting for a decision.
fn resolved_table_row(
    model: Signal<Model>,
    m: &Model,
    key: &resolution::Key,
    rule: &resolution::Rule,
) -> AnyElement {
    let source = match (rule.source.as_str(), rule.scope.as_deref()) {
        ("repository", _) => m.word(Msg::RuleSourceRepository),
        ("built_in", _) => m.word(Msg::RuleSourceBuiltIn),
        ("profile", Some("personal" | "global")) => m.word(Msg::PersonalGlobal),
        ("profile", Some("project")) => m.word(Msg::ScopeThisProject),
        _ => m.word(Msg::Unknown),
    }
    .to_owned();
    let mut rule_col = view().w_full().min_w_0().gap_0p5().child(
        view()
            .flex_row()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .child(
                text(sanitize(&key.key, 64))
                    .font_family(crate::ui::fonts::UI_MONO)
                    .font_weight(FontWeight::MEDIUM)
                    .truncate()
                    .min_w_0()
                    .flex_1(),
            ),
    );
    if let Some(why) = m.resolution_reason(key, rule) {
        rule_col = rule_col.child(caption(model, why));
    }
    table_row(
        model,
        rule_col.into_element(),
        source,
        caption(model, "—".into()),
        view().into_element(),
        mark(model, m, State::of(&rule.reason), None),
        None,
        None,
    )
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
    badge(
        model,
        match count {
            Some(n) => format!("{word} {n}"),
            None => word.to_owned(),
        },
    )
    .variant(match (state, state.tone()) {
        (State::Conflict, _) => BadgeVariant::Danger,
        (_, Tone::Attention) => BadgeVariant::Warning,
        (_, Tone::Reached) => BadgeVariant::Success,
        (_, Tone::Quiet) => BadgeVariant::Neutral,
    })
    .into_element()
}

fn caption(model: Signal<Model>, line: String) -> AnyElement {
    text(line)
        .text_size(scale::text::sized(scale::text::CAPTION))
        .text_color(move || palette(model).muted)
        .into_element()
}

fn hairline(model: Signal<Model>) -> AnyElement {
    view()
        .h(px(1.0))
        .w_full()
        .bg(move || palette(model).hairline)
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

/// Count rules for the three state filter chips (Applies / Off / Overridden).
fn filter_counts(m: &Model, active_total: usize) -> (usize, usize, usize) {
    let Some(data) = &m.resolution.data else {
        return (active_total, 0, 0);
    };
    let mut applies = 0usize;
    let mut off = 0usize;
    let mut overridden = 0usize;
    for k in &data.keys {
        for r in &k.rules {
            if !m.rules_scope_filter.includes(r) || r.reason == "not_confirmed" {
                continue;
            }
            match State::of(&r.reason) {
                State::Applies | State::Limits => applies += 1,
                State::Off => off += 1,
                State::Outranked | State::Replaced | State::Elsewhere => overridden += 1,
                _ => {}
            }
        }
    }
    (applies.max(active_total), off, overridden)
}

pub(crate) fn preferences(model: Signal<Model>) -> impl IntoElement {
    let current = model.get();
    let context = current.project().map(|p| &p.context);
    use resolution::RulesScopeFilter as Scope;
    let scope = current.rules_scope_filter;
    let show_repo = matches!(scope, Scope::All | Scope::Repository);
    let show_builtin = matches!(scope, Scope::All | Scope::Builtin);
    let show_prefs = matches!(scope, Scope::All | Scope::Personal | Scope::Project);
    let scope_bar = view().flex_row().flex_wrap().gap_2().children(
        [
            (Scope::All, "rules.scope.all", Msg::TagsAll),
            (
                Scope::Repository,
                "rules.scope.repository",
                Msg::RuleSourceRepository,
            ),
            (Scope::Project, "rules.scope.project", Msg::ScopeThisProject),
            (Scope::Personal, "rules.scope.personal", Msg::ScopePersonal),
            (
                Scope::Builtin,
                "rules.scope.builtin",
                Msg::RuleSourceBuiltIn,
            ),
        ]
        .into_iter()
        .map(move |(filter, id, key)| {
            chip(model, model.get_untracked().word(key))
                .test_id(id)
                .selected(move || filter == scope)
                .on_press(move || {
                    model.update(|m| {
                        m.rules_scope_filter = filter;
                        m.page = 0;
                        m.selected_preference = None;
                        m.selected_rule = None;
                        m.selected_builtin = None;
                        m.detail_page = 0;
                    })
                })
        }),
    );
    let repo_rules = context
        .filter(|_| show_repo)
        .map_or(&[][..], |c| c.repository_rules.as_slice());
    let builtin_rules = context
        .filter(|_| show_builtin)
        .map_or(&[][..], |c| c.builtin_rules.as_slice());
    // Keep source indices tied to the immutable snapshot that produced them.
    // Selection still uses the filtered position, including after recycling.
    let pref_rows: Vec<usize> = current.matching_preferences().map(|(i, _)| i).collect();
    let active_total = repo_rules.len() + pref_rows.len() + builtin_rules.len();
    let (applies_n, off_n, overridden_n) = filter_counts(&current, active_total);
    let active_filter = current.rules_state_filter;
    let count = |n: usize| {
        if current.resolution.data.is_some() {
            format!(" · {n}")
        } else {
            String::new()
        }
    };
    let off_n = count(off_n);
    let overridden_n = count(overridden_n);

    let workspace = current
        .project()
        .map(|p| sanitize(&current.display_name(&p.name), 48))
        .unwrap_or_default();

    // Filter chip strip + resolution caption
    let chip_bar = view()
        .w_full()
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
                    chip(
                        model,
                        format!("{} · {applies_n}", current.word(Msg::RulesFilterApplies)),
                    )
                    .variant(ChipVariant::Filter)
                    .test_id("rules.filter.applies")
                    .selected(move || active_filter == RulesStateFilter::Applies)
                    .on_press(move || {
                        model.update(|m| m.rules_state_filter = RulesStateFilter::Applies)
                    }),
                )
                .child(
                    chip(
                        model,
                        format!("{}{off_n}", current.word(Msg::RulesFilterOff)),
                    )
                    .variant(ChipVariant::Filter)
                    .test_id("rules.filter.off")
                    .selected(move || active_filter == RulesStateFilter::Off)
                    .on_press(move || {
                        model.update(|m| m.rules_state_filter = RulesStateFilter::Off)
                    }),
                )
                .child(
                    chip(
                        model,
                        format!("{}{overridden_n}", current.word(Msg::RulesFilterOverridden)),
                    )
                    .variant(ChipVariant::Filter)
                    .test_id("rules.filter.overridden")
                    .selected(move || active_filter == RulesStateFilter::Overridden)
                    .on_press(move || {
                        model.update(|m| m.rules_state_filter = RulesStateFilter::Overridden)
                    }),
                )
                .child(ui::tag_filter_popover(
                    model,
                    current.tag_counts(),
                    move || features::tags::open(model),
                )),
        )
        .child(if let Some(code) = &current.resolution.error {
            text(current.failure_words(code))
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).error)
                .into_element()
        } else if current.resolution.data.is_none() && current.live {
            caption(model, current.word(Msg::ResolveLoading).into())
        } else {
            let note = current
                .word(Msg::RulesEffectiveCaption)
                .replace("{workspace}", &workspace);
            let note = if current
                .resolution
                .data
                .as_ref()
                .is_some_and(|d| !d.complete)
            {
                format!("{note} · {}", current.word(Msg::ResolveIncomplete))
            } else {
                note
            };
            caption(model, note)
        });

    let gate_on = precept_ui_core::projects::active_entry(&current).is_some_and(|e| e.gate);

    // Build one unified table-like list
    let mut table = list_surface(model).child(table_header(model, &current));

    // Waiting decisions (always shown first when any exist)
    if let Some(data) = &current.resolution.data {
        let attention_rules: Vec<(&resolution::Key, &resolution::Rule)> = data
            .keys
            .iter()
            .flat_map(|k| k.rules.iter().map(move |r| (k, r)))
            .filter(|(_, r)| scope.includes(r))
            .filter(|(_, r)| State::of(&r.reason).tone() == Tone::Attention)
            .take(50)
            .collect();
        if !attention_rules.is_empty() {
            table = table.child(hairline(model)).child(list_group_header(
                model,
                format!(
                    "{} · {}",
                    current.word(Msg::RulesDecisionHeading),
                    attention_rules.len()
                ),
                None,
            ));
            for (k, r) in attention_rules {
                table = table
                    .child(hairline(model))
                    .child(resolved_table_row(model, &current, k, r));
            }
        }
    }

    match active_filter {
        RulesStateFilter::Applies => {
            if show_repo {
                let repo_trailing = if repo_rules.is_empty() {
                    Some(caption(model, current.word(Msg::RulesRepoNoneNote).into()))
                } else {
                    None
                };
                table = table.child(hairline(model)).child(list_group_header(
                    model,
                    format!(
                        "{} · {}",
                        current.word(Msg::RepositoryRulesCount),
                        repo_rules.len()
                    ),
                    repo_trailing,
                ));
                for (i, r) in repo_rules.iter().take(50).enumerate() {
                    table = table
                        .child(hairline(model))
                        .child(repo_rule_row(model, &current, r, i, gate_on));
                }
                if let Some(c) = context {
                    if !c.pending_rules.is_empty() {
                        table = table.child(hairline(model)).child(
                            list_row(model).compact().child(caption(
                                model,
                                current
                                    .word(Msg::RulesPending)
                                    .replace("{count}", &c.pending_rules.len().to_string()),
                            )),
                        );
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
                            table = table.child(hairline(model)).child(
                                list_row(model).compact().child(
                                    badge(
                                        model,
                                        current
                                            .word(Msg::RulesInvalid)
                                            .replace("{files}", &files.join(", ")),
                                    )
                                    .variant(BadgeVariant::Danger),
                                ),
                            );
                        }
                        Some("source_unavailable") => {
                            table = table.child(hairline(model)).child(
                                list_row(model).compact().child(caption(
                                    model,
                                    current.word(Msg::RulesUnreadable).into(),
                                )),
                            );
                        }
                        _ => {}
                    }
                }
            }
            if show_prefs {
                table = table.child(hairline(model)).child(list_group_header(
                    model,
                    format!(
                        "{} · {}",
                        current.word(Msg::RulesGroupPreferences),
                        pref_rows.len()
                    ),
                    None,
                ));
                if pref_rows.is_empty() {
                    table = table.child(hairline(model)).child(
                        list_row(model).compact().child(
                            view()
                                .gap_0p5()
                                .child(
                                    text(current.word(Msg::NoMatching))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_size(scale::text::sized(scale::text::BODY)),
                                )
                                .child(caption(model, current.word(Msg::FilterRecovery).into())),
                        ),
                    );
                } else {
                    table = table.child(hairline(model)).child(
                        nsh_core::element::list(pref_rows.len(), {
                            let rows = Rc::new(pref_rows);
                            let snapshot = current.data.clone();
                            let project = current.selected;
                            move |at: Position| {
                                let rows = rows.clone();
                                let snapshot = snapshot.clone();
                                dynamic(move || {
                                    let index = at.index();
                                    let row = snapshot
                                        .as_ref()
                                        .and_then(|s| s.projects.get(project))
                                        .and_then(|p| p.context.preferences.get(*rows.get(index)?));
                                    match row {
                                        Some(r) => pref_row(model, r, index),
                                        None => view().into_element(),
                                    }
                                })
                            }
                        })
                        .viewport(ListViewport::Parent)
                        .estimated_item_size(px(48.0))
                        .separator(move || view().h(px(1.0)).bg(move || palette(model).hairline)),
                    );
                }
            }
            if show_builtin {
                let manage = button(model, "")
                    .test_id("rules.manage-builtins")
                    .label_fn(move || model.with(|m| m.word(Msg::RulesManageBuiltins)).into())
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Small)
                    .on_press(move || {
                        shell::go(model, shell::Destination::Rules);
                        model.update(|m| m.rules_builtin_open = true);
                    })
                    .into_element();
                table = table.child(hairline(model)).child(list_group_header(
                    model,
                    current
                        .word(Msg::RulesBuiltinGroup)
                        .replace("{on}", &builtin_rules.len().to_string())
                        .replace("{total}", &builtin_catalog::ALL.len().to_string()),
                    Some(manage),
                ));
                if builtin_rules.is_empty() {
                    table = table
                        .child(hairline(model))
                        .child(list_row(model).compact().child(caption(
                            model,
                            current.word(Msg::BuiltinNoneEffective).into(),
                        )));
                } else {
                    for b in builtin_rules.iter().take(50) {
                        table = table
                            .child(hairline(model))
                            .child(builtin_rule_row(model, &current, b));
                    }
                }
            }
        }
        RulesStateFilter::Off | RulesStateFilter::Overridden => {
            let matching: Vec<(&resolution::Key, &resolution::Rule)> = current
                .resolution
                .data
                .as_ref()
                .map(|data| {
                    data.keys
                        .iter()
                        .flat_map(|k| k.rules.iter().map(move |r| (k, r)))
                        .filter(|(_, r)| scope.includes(r))
                        .filter(|(_, r)| {
                            let s = State::of(&r.reason);
                            match active_filter {
                                RulesStateFilter::Off => s == State::Off,
                                RulesStateFilter::Overridden => {
                                    matches!(
                                        s,
                                        State::Outranked | State::Replaced | State::Elsewhere
                                    )
                                }
                                RulesStateFilter::Applies => false,
                            }
                        })
                        .take(200)
                        .collect()
                })
                .unwrap_or_default();
            if current.resolution.data.is_none() {
                table = table.child(caption(model, current.word(Msg::DoctorNotRead).into()));
            } else if matching.is_empty() {
                table = table.child(hairline(model)).child(
                    list_row(model)
                        .compact()
                        .child(caption(model, current.word(Msg::RulesNoneInFilter).into())),
                );
            } else {
                for (k, r) in matching {
                    table = table
                        .child(hairline(model))
                        .child(resolved_table_row(model, &current, k, r));
                }
            }
        }
    }

    view()
        .w_full()
        .max_w(px(scale::layout::CONTENT_WIDE))
        .gap_4()
        .child(
            ui::callout(model, current.word(Msg::RulesPrecedence)).tone(ui::CalloutTone::Neutral),
        )
        .child(scope_bar)
        .child(chip_bar)
        .child(table)
        .child(features::rule_lint::panel(model))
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
