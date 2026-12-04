//! Feature screens. Each composes the `ui` layer; none styles controls itself.
pub(crate) mod agents;
pub(crate) mod assess;
pub mod brand_preview;
pub(crate) mod builtins;
pub(crate) mod connection;
pub(crate) mod doctor;
pub(crate) mod handoff;
pub(crate) mod memory;
pub(crate) mod onboarding;
pub(crate) mod overview;
pub(crate) mod palette;
pub(crate) mod personal_sync;
pub(crate) mod preferences;
pub(crate) mod profile;
pub(crate) mod projects;
pub(crate) mod review;
pub(crate) mod rule_documents;
pub(crate) mod rule_lint;
pub(crate) mod sessions;
pub(crate) mod settings;
pub(crate) mod setup;
pub(crate) mod tags;
pub(crate) mod updates;

use crate::*;
use handoff::handoff;
use overview::{attention_section, daemon, dashboard};
use precept_ui_core::Section;
use precept_ui_core::i18n::Msg;
use preferences::preferences;
use shell::*;
use tokens::compact;

/// What each section page displays: rebuilt only when one of these fields
/// changes so unrelated updates never rebuild lists or cards.
#[derive(Clone, PartialEq, Eq)]
struct AgentLevelsKey {
    project: Option<String>,
    hooks: Option<precept_ui_core::mcp::Hooks>,
    mcp: Option<precept_ui_core::mcp::McpEntries>,
    hooks_error: Option<String>,
    mcp_error: Option<String>,
    refresh: Option<precept_ui_core::mcp::Refresh>,
    activity_project: Option<String>,
    activity_events: usize,
    activity_last_id: Option<u64>,
}

type StatusKey = (
    Option<u64>,
    Option<u64>,
    Option<&'static str>,
    bool,
    Option<&'static str>,
);

#[derive(Clone, PartialEq)]
enum PageKey {
    Rules {
        phase: Phase,
        data: usize,
        project: Option<String>,
        builtin_open: bool,
        builtin_error: Option<String>,
        filter: String,
        tags: Vec<String>,
        rules_state_filter: precept_ui_core::resolution::RulesStateFilter,
        locale: precept_ui_core::i18n::Locale,
        live: bool,
        /// How each rule resolves; the busy flag is left out so a read
        /// starting never rebuilds the page.
        resolution: (
            Option<precept_ui_core::resolution::Resolved>,
            Option<String>,
        ),
    },
    Handoff {
        phase: Phase,
        data: usize,
        project: Option<String>,
        task: String,
        queried: String,
        saved: Option<(String, Vec<precept_ui_core::operator::HandoffSummary>)>,
        locale: precept_ui_core::i18n::Locale,
        live: bool,
        epoch: u64,
        status: StatusKey,
    },
    Dashboard {
        phase: Phase,
        data: usize,
        project: Option<String>,
        locale: precept_ui_core::i18n::Locale,
        live: bool,
        profile_selected: bool,
        target: precept_ui_core::connection::Target,
        queried: String,
        review_count: Option<i64>,
        review_top: Option<(i64, String)>,
        memory_attention: (Option<String>, usize, usize),
        sessions_key: (
            Option<String>,
            Option<Vec<precept_ui_core::work::WorkSession>>,
            Option<String>,
        ),
        handoffs: Option<(String, Vec<precept_ui_core::operator::HandoffSummary>)>,
        onboarding: (bool, precept_ui_core::OnboardingStep),
        agents_levels: Box<AgentLevelsKey>,
        status: StatusKey,
    },
    Diagnostics {
        phase: Phase,
        data: usize,
        project: Option<String>,
        locale: precept_ui_core::i18n::Locale,
        live: bool,
        epoch: u64,
        status: StatusKey,
    },
    Fallback {
        section: Section,
        phase: Phase,
        locale: precept_ui_core::i18n::Locale,
        live: bool,
        status: StatusKey,
    },
    Hidden,
}

#[cfg(test)]
mod page_tests;
/// How often the section page was built, per UI thread (tests only: tests
/// run in parallel, each app on its own engine thread).
#[cfg(test)]
pub(crate) static PAGE_BUILDS: std::sync::Mutex<std::collections::BTreeMap<String, usize>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

/// The current section's page, rebuilt only when what it shows changes. On
/// Rules, Dashboard, Handoff, and Diagnostics, unrelated updates (e.g. a busy
/// flag or background read on another tab) never rebuild the page.
pub(crate) fn section_page(model: Signal<Model>) -> impl IntoElement {
    let key = computed(move || {
        let m = model.get();
        if !crate::shell::copyable_destination(crate::shell::current(&m)) {
            return PageKey::Hidden;
        }
        let status = (
            m.last_read_ms,
            m.last_duration_ms,
            m.read_failure,
            m.permission_denied,
            m.wsl_link,
        );
        let data = m
            .data
            .as_ref()
            .map_or(0, |d| std::sync::Arc::as_ptr(d) as usize);
        if m.section == Section::Rules && m.phase == Phase::Ready {
            PageKey::Rules {
                phase: m.phase.clone(),
                data,
                project: m.selected_project.clone(),
                builtin_open: m.rules_builtin_open,
                builtin_error: m.builtin_error.clone(),
                filter: m.filter.clone(),
                tags: m.tag_filter.clone(),
                rules_state_filter: m.rules_state_filter,
                locale: m.locale,
                live: m.live,
                resolution: (m.resolution.data.clone(), m.resolution.error.clone()),
            }
        } else if m.section == Section::Handoff && m.phase == Phase::Ready {
            PageKey::Handoff {
                phase: m.phase.clone(),
                data,
                project: m.selected_project.clone(),
                task: m.task_id.clone(),
                queried: m.queried_task.clone(),
                saved: m.handoff_list.clone(),
                locale: m.locale,
                live: m.live,
                epoch: m.epoch,
                status,
            }
        } else if m.section == Section::Dashboard {
            PageKey::Dashboard {
                phase: m.phase.clone(),
                data,
                project: m.selected_project.clone(),
                locale: m.locale,
                live: m.live,
                profile_selected: m.profile_info.as_ref().is_some_and(|i| i.selected),
                target: m.connection.target,
                queried: m.queried_task.clone(),
                review_count: m.review_count,
                review_top: m
                    .operator
                    .queue
                    .as_ref()
                    .and_then(|q| q.records.first().map(|r| (r.id, r.key.clone()))),
                memory_attention: (
                    m.memory.project.clone(),
                    m.memory.disputed_count(),
                    m.memory.repeated_attempts_count(),
                ),
                sessions_key: (
                    m.sessions.project.clone(),
                    m.sessions.list.clone(),
                    m.sessions.error.clone(),
                ),
                handoffs: m.handoff_list.clone(),
                onboarding: (m.onboarding_open, m.onboarding_step),
                agents_levels: Box::new(AgentLevelsKey {
                    project: m.agents.project.clone(),
                    hooks: m.agents.hooks.clone(),
                    mcp: m.agents.mcp.clone(),
                    hooks_error: m.agents.hooks_error.clone(),
                    mcp_error: m.agents.mcp_error.clone(),
                    refresh: m.agents.refresh.clone(),
                    activity_project: m.agents.activity.project.clone(),
                    activity_events: m
                        .agents
                        .activity
                        .page
                        .as_ref()
                        .map_or(0, |page| page.events.len()),
                    activity_last_id: m
                        .agents
                        .activity
                        .page
                        .as_ref()
                        .and_then(|page| page.events.first().map(|e| e.id)),
                }),
                status,
            }
        } else if m.section == Section::Diagnostics {
            PageKey::Diagnostics {
                phase: m.phase.clone(),
                data,
                project: m.selected_project.clone(),
                locale: m.locale,
                live: m.live,
                epoch: m.epoch,
                status,
            }
        } else {
            PageKey::Fallback {
                section: m.section,
                phase: m.phase.clone(),
                locale: m.locale,
                live: m.live,
                status,
            }
        }
    });
    dynamic(move || match key.get() {
        PageKey::Hidden => view().into_element(),
        _ => untracked(|| page(model).into_element()),
    })
}

/// The current section's page (Dashboard, Preferences, Handoff, Diagnostics).
pub(crate) fn page(model: Signal<Model>) -> impl IntoElement {
    #[cfg(test)]
    {
        *PAGE_BUILDS
            .lock()
            .unwrap()
            .entry(format!("{:?}", std::thread::current().id()))
            .or_default() += 1;
    }
    let current = model.get();
    let body = view()
        .flex_shrink_0()
        .gap_3()
        .style_when(compact, |s| s.gap_2())
        .on_layout(move |_: &Bounds<Points>| {
            if model.get().phase == Phase::Ready && std::env::var_os("PRECEPT_UI_PROBE").is_some() {
                eprintln!("PRECEPT_NSH_LAYOUT_READY elapsed={:.6}", probe_elapsed());
            }
        });
    if current.phase != Phase::Ready {
        if current.section == Section::Dashboard
            && matches!(current.phase, Phase::Empty | Phase::Unavailable)
        {
            return body.child(attention_section(model)).child(daemon(model));
        }
        return body.child(daemon(model)).child(card(
            model,
            current.read_label(),
            vec![current.status(), current.word(Msg::RetryHelp).into()],
        ));
    }
    if current.section == Section::Dashboard {
        return body.child(dashboard(model));
    }
    if current.section == Section::Rules {
        if current.rules_builtin_open {
            return body.child(builtins::page(model));
        }
        return body.child(preferences(model));
    }
    if current.section == Section::Handoff {
        return body.child(handoff(model));
    }
    let mut lines = current.visible_lines();
    if current.section == Section::Diagnostics {
        lines.extend(super::runtime_lines(current.locale));
        return body.child(
            view()
                .w_full()
                .max_w(px(ui::scale::layout::CONTENT_WIDE))
                .flex_row()
                .items_stretch()
                .gap_3()
                .style_when(compact, |s| s.flex_col().gap_2())
                .child(view().flex_1().min_w_0().child(daemon(model)))
                .child(view().flex_1().min_w_0().child(diagnostics_card(
                    model,
                    current.word(Msg::Diagnostics),
                    lines,
                ))),
        );
    }
    let title = match current.section {
        Section::Dashboard => "Selected project / repository snapshot",
        Section::Handoff => current.word(Msg::ResumeSummary),
        _ => current.word(Msg::Diagnostics),
    };
    body.child(card(model, title, lines))
}

fn diagnostics_card(
    model: Signal<Model>,
    title: &'static str,
    lines: Vec<String>,
) -> impl IntoElement {
    let mut props = ui::properties(model);
    let mut has_props = false;
    let mut plain = Vec::new();
    for line in lines {
        if let Some((label, value)) = line.split_once(": ") {
            props = props.row(label.to_owned(), value);
            has_props = true;
        } else {
            plain.push(line);
        }
    }
    let mut card = ui::surface(model).title(title);
    if has_props {
        card = card.child(props);
    }
    if !plain.is_empty() {
        card = card.child(view().gap_1().children(plain.into_iter().map(move |line| {
            text(line)
                .text_size(px(ui::scale::text::BODY))
                .text_color(move || tokens::palette(model).muted)
        })));
    }
    card
}
