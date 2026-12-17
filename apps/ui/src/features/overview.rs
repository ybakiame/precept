//! Dashboard (Overview): ordered attention list, "What agents receive" fact
//! strip, and a 3fr / 2fr split of Work in progress and connected Agents.
//! Unobserved counts are never shown as 0.
use crate::*;
use nsh_core::EllipsizeMode;
use precept_ui_core::agents::{AGENTS, Agent};
use precept_ui_core::memory::StateFilter;
use precept_ui_core::presentation::{relative_ms, sanitize, who};
use precept_ui_core::work::{WorkItemState, WorkSession};
use precept_ui_core::{
    OnboardingStep, SetupTab,
    i18n::Msg,
    mcp::Level,
    recommendation::{Attention, attention},
};
use shell::{Destination, target_words};
use tokens::palette;
use ui::{
    AttentionTone, BadgeVariant, Status, attention_row, badge, fact, fact_strip, list, list_row,
    progress_bar, properties, scale, section, status_dot, surface, time_label,
};

const PAIR_MIN_WIDTH: f32 = 960.0;
const MAX_DASHBOARD_SESSIONS: usize = 5;

fn note(model: Signal<Model>, value: impl Into<SharedString>) -> impl IntoElement {
    text(value.into())
        .text_size(scale::text::sized(scale::text::CAPTION))
        .text_color(move || palette(model).muted)
}

/// Top section of Dashboard: "N things need you" with an ordered list of
/// attention rows (only the first row's action is Primary), or "Nothing needs
/// you" with one muted sentence and no empty card.
pub(crate) fn attention_section(model: Signal<Model>) -> impl IntoElement {
    let m = model.get();
    let items = attention(&m);
    if items.is_empty() {
        return view()
            .test_id("dashboard.attention")
            .flex_shrink_0()
            .gap_0p5()
            .child(
                text(m.word(Msg::DashboardNothingNeedsTitle))
                    .role(AccessibilityRole::Header)
                    .text_size(scale::text::sized(scale::text::TITLE))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                text(m.word(Msg::DashboardNothingNeedsBody))
                    .text_size(scale::text::sized(scale::text::BODY))
                    .text_color(move || palette(model).muted),
            );
    }

    let heading = if items.len() == 1 {
        m.word(Msg::DashboardNeedsOne).to_owned()
    } else {
        m.word(Msg::DashboardNeedsMany)
            .replace("{n}", &items.len().to_string())
    };
    let summary = if matches!(items.first(), Some(Attention::Setup(_))) {
        m.word(Msg::DashboardNeedsSetupSummary)
    } else {
        m.word(Msg::DashboardNeedsSummary)
    };

    let daemon_down = m.live && m.phase == Phase::Unavailable && !m.permission_denied;
    let mut rows = list(model);
    // Keep the highest-priority item first, then preserve order within each group.
    let mut items = items;
    let runtime =
        |item: &Attention| matches!(item, Attention::Setup(_) | Attention::RefreshAgents { .. });
    let first_group = runtime(&items[0]);
    items.sort_by_key(|item| runtime(item) != first_group);
    let mut last = None;
    for (index, item) in items.into_iter().enumerate() {
        let group = match item {
            Attention::Setup(_) | Attention::RefreshAgents { .. } => Msg::RuntimeAttention,
            _ => Msg::WorkspaceAttention,
        };
        if last != Some(group) {
            rows = rows.group_header(m.word(group));
            last = Some(group);
        }
        let primary = index == 0;
        let row = match item {
            // A saved connection whose daemon does not answer is not a setup
            // step: say so, and lead to the Start action in Connection.
            Attention::Setup(OnboardingStep::Connection) => attention_row(
                model,
                icons::CONNECTION,
                AttentionTone::Accent,
                m.word(if daemon_down {
                    Msg::AttentionDaemonDownTitle
                } else {
                    Msg::AttentionSetupConnectionTitle
                }),
                m.word(if daemon_down {
                    Msg::AttentionDaemonDownBody
                } else {
                    Msg::AttentionSetupConnectionBody
                }),
                m.word(Msg::GoToConnection),
                move || shell::go_setup(model, SetupTab::Connection),
            )
            .primary(primary)
            .action_id("attention.setup"),
            Attention::Setup(OnboardingStep::Profile) => attention_row(
                model,
                icons::PROFILE,
                AttentionTone::Accent,
                m.word(Msg::AttentionSetupProfileTitle),
                m.word(Msg::AttentionSetupProfileBody),
                m.word(Msg::GoToProfile),
                move || shell::go_setup(model, SetupTab::Profile),
            )
            .primary(primary)
            .action_id("attention.setup"),
            Attention::Setup(_) => attention_row(
                model,
                icons::section_path(precept_ui_core::Section::Projects),
                AttentionTone::Accent,
                m.word(Msg::AttentionSetupWorkspaceTitle),
                m.word(Msg::AttentionSetupWorkspaceBody),
                m.word(Msg::GoToWorkspaces),
                move || shell::go_setup(model, SetupTab::Workspaces),
            )
            .primary(primary)
            .action_id("attention.setup"),
            Attention::Review(n) => {
                let title = if n == 1 {
                    m.word(Msg::AttentionReviewOneTitle).to_owned()
                } else {
                    m.word(Msg::AttentionReviewManyTitle)
                        .replace("{n}", &n.to_string())
                };
                let detail = m
                    .operator
                    .queue
                    .as_ref()
                    .and_then(|q| q.records.first())
                    .map(|record| {
                        let origin = match record.origin {
                            precept_ui_core::operator::Origin::Agent => {
                                m.word(Msg::OriginAgentShort)
                            }
                            precept_ui_core::operator::Origin::Operator => {
                                m.word(Msg::OriginOperatorShort)
                            }
                        };
                        format!("{} · {origin}", sanitize(&record.key, 80))
                    })
                    .unwrap_or_else(|| m.word(Msg::AttentionReviewBody).to_owned());
                attention_row(
                    model,
                    icons::REVIEW,
                    AttentionTone::Accent,
                    title,
                    detail,
                    m.word(Msg::AttentionReviewAction),
                    move || shell::go(model, Destination::Review),
                )
                .primary(primary)
                .action_id("attention.review")
            }
            Attention::RefreshAgents {
                count,
                broken,
                agents,
            } => {
                let title = if broken {
                    m.word(Msg::AttentionRefreshBrokenTitle).to_owned()
                } else if agents.len() == 1 {
                    m.word(Msg::AttentionRefreshAgentTitle)
                        .replace("{agent}", &sanitize(&agents[0], 48))
                } else {
                    m.word(Msg::AttentionRefreshManyTitle)
                        .replace("{n}", &count.to_string())
                };
                let detail = m.word(if broken {
                    Msg::AttentionRefreshBrokenBody
                } else {
                    Msg::AttentionRefreshBody
                });
                attention_row(
                    model,
                    icons::ALERT,
                    AttentionTone::Warning,
                    title,
                    detail,
                    m.word(Msg::AttentionRefreshAction),
                    move || shell::go(model, Destination::Agents),
                )
                .primary(primary)
                .action_id("attention.refresh-agents")
            }
            Attention::DisputedMemory(n) => {
                let title = if n == 1 {
                    m.word(Msg::AttentionDisputedOneTitle).to_owned()
                } else {
                    m.word(Msg::AttentionDisputedManyTitle)
                        .replace("{n}", &n.to_string())
                };
                attention_row(
                    model,
                    icons::MEMORY,
                    AttentionTone::Neutral,
                    title,
                    m.word(Msg::AttentionDisputedBody),
                    m.word(Msg::AttentionOpenMemory),
                    move || {
                        model.update(|m| m.memory.state_filter = StateFilter::Disputed);
                        shell::go(model, Destination::Memory);
                    },
                )
                .primary(primary)
                .action_id("attention.disputed-memory")
            }
            Attention::RepeatedAttempts(n) => {
                let title = if n == 1 {
                    m.word(Msg::AttentionAttemptsOneTitle).to_owned()
                } else {
                    m.word(Msg::AttentionAttemptsManyTitle)
                        .replace("{n}", &n.to_string())
                };
                attention_row(
                    model,
                    icons::MEMORY,
                    AttentionTone::Neutral,
                    title,
                    m.word(Msg::AttentionAttemptsBody),
                    m.word(Msg::AttentionOpenMemory),
                    move || {
                        model.update(|m| m.memory.state_filter = StateFilter::Current);
                        shell::go(model, Destination::Memory);
                    },
                )
                .primary(primary)
                .action_id("attention.repeated-attempts")
            }
            Attention::ShareWorkspace(name) => attention_row(
                model,
                icons::AGENTS,
                AttentionTone::Neutral,
                m.word(Msg::AttentionShareWorkspaceTitle)
                    .replace("{name}", &sanitize(&name, 64)),
                m.word(Msg::AttentionShareWorkspaceBody),
                m.word(Msg::OpenAgentsPage),
                move || shell::go(model, Destination::ProjectAccess),
            )
            .primary(primary)
            .action_id("attention.share-workspace"),
        };
        rows = rows.row(row);
    }

    view()
        .test_id("dashboard.attention")
        .flex_shrink_0()
        .gap_3p5()
        .child(
            view()
                .gap_0p5()
                .child(
                    text(heading)
                        .role(AccessibilityRole::Header)
                        .text_size(scale::text::sized(scale::text::TITLE))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(
                    text(summary)
                        .text_size(scale::text::sized(scale::text::BODY))
                        .text_color(move || palette(model).muted),
                ),
        )
        .child(rows)
}

pub(crate) fn daemon_properties(model: Signal<Model>, m: &Model) -> ui::Properties {
    let transport = match m.connection.target {
        precept_ui_core::connection::Target::Synthetic => "—",
        precept_ui_core::connection::Target::Wsl => m.word(Msg::TransportWsl),
        _ => m.word(if cfg!(windows) {
            Msg::TransportWindowsPipe
        } else {
            Msg::TransportUnix
        }),
    };
    let mut facts = properties(model)
        .row(m.word(Msg::TargetLabel), target_words(m))
        .row(m.word(Msg::StateLabel), m.read_label())
        .row(m.word(Msg::TransportLabel), transport)
        .row(m.word(Msg::LastReadLabel), m.read_time());
    if let Some(d) = &m.data {
        facts = facts
            .row(m.word(Msg::Version), d.health.api_version.to_string())
            .row(m.word(Msg::Schema), sanitize(&d.health.schema, 64));
    }
    if let Some(duration) = m.last_duration_ms {
        facts = facts.row(m.word(Msg::Duration), format!("{duration} ms"));
    }
    facts
}

pub(crate) fn daemon(model: Signal<Model>) -> impl IntoElement {
    let m = model.get();
    surface(model)
        .title(m.word(Msg::Daemon))
        .child(daemon_properties(model, &m))
        .child(note(
            model,
            m.word(if m.live {
                Msg::HealthHelp
            } else {
                Msg::SnapshotHealth
            }),
        ))
}

fn context_strip_section(model: Signal<Model>, p: &precept_ui_core::Project) -> impl IntoElement {
    let m = model.get();
    let workspace = sanitize(&m.display_name(&p.name), 64);
    let heading = m
        .word(Msg::DashboardContextHeading)
        .replace("{workspace}", &workspace);

    let repo_count = p.context.repository_rules.len();
    let builtin_count = p.context.builtin_rules.len();
    let pref_count = p.context.preferences.len();
    let total_rules = repo_count + builtin_count + pref_count;

    let rules_detail = if repo_count == 0 {
        m.word(Msg::DashboardFactRulesDetail)
            .replace("{builtins}", &builtin_count.to_string())
            .replace("{prefs}", &pref_count.to_string())
    } else {
        m.word(Msg::DashboardFactRulesDetailWithRepo)
            .replace("{repo}", &repo_count.to_string())
            .replace("{builtins}", &builtin_count.to_string())
            .replace("{prefs}", &pref_count.to_string())
    };
    let repo_detail = m.word(if repo_count == 0 {
        Msg::DashboardFactRepoNone
    } else {
        Msg::DashboardFactRepoCommitted
    });

    let (gate_dot, gate_value, gate_detail) = match super::agents::active_entry(&m) {
        Some(entry) if entry.gate => (
            Status::Ok,
            m.word(Msg::DashboardGateOn),
            m.word(Msg::GateOn),
        ),
        Some(_) => (
            Status::Idle,
            m.word(Msg::DashboardGateOff),
            m.word(Msg::GateOff),
        ),
        None => (
            Status::Idle,
            m.word(Msg::Unknown),
            m.word(Msg::DashboardFactGateUnknown),
        ),
    };

    let r = &p.context.repository;
    let worktree_value = m.word(match r.dirty {
        Some(false) => Msg::WorktreeCleanShort,
        Some(true) => Msg::WorktreeChangesShort,
        None => Msg::Unknown,
    });
    let branch = r.branch.as_deref().map(|b| sanitize(b, 48));
    let head = r
        .head
        .as_deref()
        .map(|h| sanitize(h, 48).chars().take(7).collect::<String>());
    let worktree_detail = match (branch, head) {
        (Some(b), Some(h)) => format!("{b} · {h}"),
        (Some(b), None) => b,
        (None, Some(h)) => h,
        (None, None) => m.word(Msg::Unknown).to_owned(),
    };

    let strip = fact_strip(model)
        .fact(
            fact(m.word(Msg::DashboardFactRules), total_rules.to_string())
                .detail(rules_detail)
                .test_id("dashboard.fact.rules")
                .on_press(move || shell::go(model, Destination::Rules)),
        )
        .fact(
            fact(m.word(Msg::RepositoryRulesCount), repo_count.to_string())
                .detail(repo_detail)
                .test_id("dashboard.fact.repo-rules")
                .on_press(move || shell::go(model, Destination::Rules)),
        )
        .fact(
            fact(m.word(Msg::DashboardFactGate), gate_value)
                .status(gate_dot)
                .detail(gate_detail)
                .test_id("dashboard.fact.gate")
                .on_press(move || shell::go(model, Destination::ProjectAccess)),
        )
        .fact(
            fact(m.word(Msg::Worktree), worktree_value)
                .detail(worktree_detail)
                .detail_mono()
                .test_id("dashboard.fact.worktree")
                .on_press(move || shell::go(model, Destination::Diagnostics)),
        );

    section(model, heading)
        .action_id(
            "dashboard.open-rules",
            move || model.with(|m| m.word(Msg::OpenPreferences)).into(),
            move || shell::go(model, Destination::Rules),
        )
        .child(strip)
}

fn session_row(model: Signal<Model>, m: &Model, session: &WorkSession) -> AnyElement {
    let mut done = 0usize;
    let mut doing = 0usize;
    let mut todo = 0usize;
    for item in &session.items {
        match item.state {
            WorkItemState::Done => done += 1,
            WorkItemState::Doing | WorkItemState::Blocked => doing += 1,
            WorkItemState::Todo | WorkItemState::Deferred => todo += 1,
        }
    }
    let actor = session
        .agent
        .as_deref()
        .map(|raw| who(raw).display(m.locale))
        .unwrap_or_else(|| m.word(Msg::SessionUnnamed).to_owned());
    let updated = relative_ms(m.locale, session.updated_ms);
    let meta = m
        .word(Msg::DashboardSessionMeta)
        .replace("{agent}", &actor)
        .replace("{time}", &updated.relative);
    let (badge_msg, badge_variant) = match session.status.as_str() {
        "handover" => (Msg::SessionHandover, BadgeVariant::Warning),
        _ => (Msg::SessionOpen, BadgeVariant::Info),
    };
    let status_word = m.word(badge_msg);

    let mut content = view().flex_1().min_w_0().gap_1p5().child(
        text(session.goal.clone())
            .font_weight(FontWeight::MEDIUM)
            .text_size(scale::text::sized(scale::text::BODY))
            .text_color(move || palette(model).text)
            .number_of_lines(2u32)
            .text_overflow(EllipsizeMode::Tail),
    );
    if done + doing + todo > 0 {
        let progress_words = m
            .word(Msg::DashboardSessionProgress)
            .replace("{done}", &done.to_string())
            .replace("{doing}", &doing.to_string())
            .replace("{todo}", &todo.to_string());
        content = content.child(
            view()
                .flex_row()
                .items_center()
                .gap_2p5()
                .child(progress_bar(model, done, doing, todo))
                .child(
                    text(progress_words)
                        .text_size(scale::text::sized(scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                ),
        );
    }
    content = content.child(
        view()
            .flex_row()
            .items_center()
            .gap_1p5()
            .child(
                text(format!("{actor} ·"))
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .text_color(move || palette(model).muted),
            )
            .child(time_label(model, updated)),
    );

    let session_id = session.id.clone();
    let spoken = format!("{} · {} · {meta}", session.goal, status_word);
    list_row(model)
        .align_start()
        .spoken(move || spoken.clone().into())
        .on_press(move || {
            let id = session_id.clone();
            model.update(|m| m.sessions.open = Some(id));
            shell::go(model, Destination::Sessions);
        })
        .child(content)
        .child(badge(model, status_word).variant(badge_variant))
        .into_element()
}

fn work_in_progress_section(
    model: Signal<Model>,
    p: &precept_ui_core::Project,
) -> impl IntoElement {
    let m = model.get();
    let mut rows = list(model);

    if m.sessions.project.as_deref() == Some(p.name.as_str())
        && let Some(sessions) = &m.sessions.list
    {
        let open: Vec<&WorkSession> = sessions
            .iter()
            .filter(|s| matches!(s.status.as_str(), "open" | "handover"))
            .take(MAX_DASHBOARD_SESSIONS)
            .collect();
        if open.is_empty() {
            rows =
                rows.row(list_row(model).child(note(model, m.word(Msg::DashboardNoOpenSessions))));
        } else {
            for s in open {
                rows = rows.row(session_row(model, &m, s));
            }
        }
    } else if !m.live {
        rows = rows.row(list_row(model).child(note(model, m.word(Msg::DashboardSessionsOffline))));
    } else if m.sessions.error.is_some() {
        rows = rows.row(list_row(model).child(note(model, m.word(Msg::DashboardSessionsError))));
    } else {
        rows = rows.row(list_row(model).child(note(model, m.word(Msg::DashboardSessionsLoading))));
    }

    section(model, m.word(Msg::DashboardWorkHeading))
        .action_id(
            "dashboard.open-activity",
            move || model.with(|m| m.word(Msg::DashboardAllActivity)).into(),
            move || shell::go(model, Destination::Sessions),
        )
        .child(rows)
}

fn agent_refresh_state(m: &Model, agent_name: &str) -> Option<bool> {
    let refresh = m.agents.refresh.as_ref()?;
    let mut found = false;
    let mut broken = false;
    for hook in &refresh.hooks {
        if hook.vendor == agent_name {
            found = true;
            broken |= hook.broken;
        }
    }
    for mcp in &refresh.mcp {
        if mcp.client == agent_name {
            found = true;
            broken |= mcp.broken;
        }
    }
    found.then_some(broken)
}

fn agent_last_read(m: &Model, project: &str, agent: &'static Agent) -> Option<u64> {
    if m.agents.activity.project.as_deref() != Some(project) {
        return None;
    }
    let page = m.agents.activity.page.as_ref()?;
    page.events
        .iter()
        .find(|event| {
            event.outcome == "ok"
                && event.kind == "context"
                && event
                    .client
                    .as_deref()
                    .is_some_and(|c| who(c).agent.is_some_and(|w| w.name == agent.name))
        })
        .map(|event| event.at_ms)
}

fn level_word(m: &Model, level: Level) -> &'static str {
    m.word(match level {
        Level::Full => Msg::LevelFull,
        Level::Hooks => Msg::LevelHooks,
        Level::Mcp => Msg::LevelMcp,
        Level::None => Msg::LevelNone,
    })
}

fn agents_section(model: Signal<Model>, p: &precept_ui_core::Project) -> impl IntoElement {
    let m = model.get();
    let mut rows = list(model);

    if m.agents.hooks.is_some() && m.agents.mcp.is_some() {
        let connected: Vec<(&'static Agent, Level)> = AGENTS
            .iter()
            .filter_map(|agent| {
                let level = m.agents.level(agent.name)?;
                (level != Level::None).then_some((agent, level))
            })
            .collect();
        if connected.is_empty() {
            rows = rows.row(list_row(model).child(note(model, m.word(Msg::DashboardAgentsNone))));
        } else {
            let activity_loaded = m.agents.activity.project.as_deref() == Some(p.name.as_str())
                && m.agents.activity.page.is_some();
            for (agent, level) in connected {
                let refresh = agent_refresh_state(&m, agent.name);
                let dot = if refresh.is_some() {
                    Status::Warning
                } else {
                    Status::Ok
                };
                let mut copy = view().flex_1().min_w_0().child(
                    text(agent.label)
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(scale::text::sized(scale::text::BODY))
                        .text_color(move || palette(model).text),
                );
                if let Some(broken) = refresh {
                    copy = copy.child(
                        text(m.word(if broken {
                            Msg::DashboardAgentBroken
                        } else {
                            Msg::DashboardAgentOutdated
                        }))
                        .text_size(scale::text::sized(scale::text::CAPTION))
                        .text_color(move || palette(model).muted)
                        .truncate(),
                    );
                } else if let Some(at_ms) = agent_last_read(&m, &p.name, agent) {
                    let t = relative_ms(m.locale, at_ms);
                    let line = m
                        .word(Msg::DashboardAgentReadAt)
                        .replace("{time}", &t.relative);
                    copy = copy.child(ui::time_text(model, line, t.absolute));
                } else if activity_loaded {
                    copy = copy.child(
                        text(m.word(Msg::DashboardAgentNoReads))
                            .text_size(scale::text::sized(scale::text::CAPTION))
                            .text_color(move || palette(model).muted)
                            .truncate(),
                    );
                }
                rows = rows.row(
                    list_row(model)
                        .child(status_dot(model, move || dot))
                        .child(copy)
                        .child(badge(model, level_word(&m, level)).variant(BadgeVariant::Neutral)),
                );
            }
        }
    } else if !m.live {
        rows = rows.row(list_row(model).child(note(model, m.word(Msg::DashboardAgentsOffline))));
    } else if m.agents.hooks_error.is_some() || m.agents.mcp_error.is_some() {
        rows = rows.row(list_row(model).child(note(model, m.word(Msg::DashboardAgentsError))));
    } else {
        rows = rows.row(list_row(model).child(note(model, m.word(Msg::DashboardAgentsLoading))));
    }

    section(model, m.word(Msg::AgentsDestination))
        .action_id(
            "dashboard.open-agents",
            move || model.with(|m| m.word(Msg::DashboardAgentsManage)).into(),
            move || shell::go(model, Destination::Agents),
        )
        .child(rows)
}

pub(crate) fn dashboard(model: Signal<Model>) -> impl IntoElement {
    let m = model.get();
    let p = m.project().expect("ready project");

    let work = work_in_progress_section(model, p);
    let agents = agents_section(model, p);
    let columns = if window().width.0 < PAIR_MIN_WIDTH {
        view().gap_6().child(work).child(agents)
    } else {
        view()
            .flex_row()
            .items_start()
            .gap_6()
            .child(view().flex_1().min_w_0().flex_grow(3.0).child(work))
            .child(view().flex_1().min_w_0().flex_grow(2.0).child(agents))
    };

    view()
        .w_full()
        .max_w(px(scale::layout::CONTENT_WIDE))
        .flex_shrink_0()
        .gap_7()
        .child(super::updates::offer_card(model))
        .child(attention_section(model))
        .child(context_strip_section(model, p))
        .child(columns)
}

/// Prominent Dashboard card shown when the connected Profile has no registered projects.
pub(crate) fn first_project_card(model: Signal<Model>) -> impl IntoElement {
    let m = model.get();
    if !m.shows_first_project_card() {
        return ui::nothing();
    }
    surface(model)
        .child(
            view()
                .test_id("dashboard.first-project-card")
                .p_5()
                .gap_4()
                .child(
                    view()
                        .flex_row()
                        .items_start()
                        .gap_4()
                        .child(
                            view()
                                .size(px(scale::disc::LG))
                                .flex_shrink_0()
                                .items_center()
                                .justify_center()
                                .rounded(px(scale::radius::PILL))
                                .bg(move || palette(model).primary.opacity(ui::tokens::tint::REST))
                                .text_color(move || palette(model).primary)
                                .child(ui::icon::glyph(ui::icons::FOLDER, scale::icon::XL)),
                        )
                        .child(
                            view()
                                .flex_1()
                                .gap_1()
                                .child(
                                    text(m.word(Msg::DashboardFirstProjectTitle))
                                        .role(AccessibilityRole::Header)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_size(scale::text::sized(scale::text::SUBTITLE)),
                                )
                                .child(
                                    text(m.word(Msg::DashboardFirstProjectBody))
                                        .text_size(scale::text::sized(scale::text::BODY))
                                        .text_color(move || palette(model).muted),
                                ),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap_3()
                        .child(
                            ui::button(model, "")
                                .test_id("dashboard.add-first-project")
                                .label_fn(move || {
                                    model.with(|m| m.word(Msg::DashboardAddFirstProject)).into()
                                })
                                .variant(ui::ButtonVariant::Primary)
                                .on_press(move || model.update(|m| m.project_add.open = true)),
                        )
                        .child(
                            ui::button(model, "")
                                .test_id("dashboard.open-launch-guide")
                                .label_fn(move || {
                                    model.with(|m| m.word(Msg::DashboardOpenLaunchGuide)).into()
                                })
                                .on_press(move || shell::reopen_onboarding(model)),
                        ),
                ),
        )
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::{EngineConfig, Root};
    use precept_ui_core::{i18n::Locale, operator::ProfileInfo};

    fn empty_connected_model() -> Model {
        let mut model = Model::fixture();
        model.live = true;
        *model.profile_info = Some(ProfileInfo {
            selected: true,
            path: Some("/tmp/state/profile.sqlite3".into()),
            ..Default::default()
        });
        let snapshot = std::sync::Arc::make_mut(model.data.as_mut().unwrap());
        snapshot.projects.clear();
        snapshot.directory.clear();
        model.project_names.clear();
        model.phase = Phase::Empty;
        model
    }

    #[component]
    fn EmptyDashboardApp() -> impl IntoElement {
        console(signal(empty_connected_model()))
    }

    #[component]
    fn EmptyThenReadyDashboardApp() -> impl IntoElement {
        let model = signal(empty_connected_model());
        set_timeout(std::time::Duration::from_millis(50), move || {
            model.update(|m| {
                let mut full = Model::fixture();
                full.live = true;
                *full.profile_info = m.profile_info.as_ref().cloned();
                *m = full;
            });
        });
        console(model)
    }

    #[component]
    fn ChineseEmptyDashboardApp() -> impl IntoElement {
        let mut m = empty_connected_model();
        m.locale = Locale::ZhCn;
        console(signal(m))
    }

    #[test]
    fn first_project_card_opens_add_project_or_launch_guide_and_hides_with_projects() {
        let mut cfg = EngineConfig::new(Root::of::<EmptyDashboardApp>());
        cfg.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();

        app.wait_for("id:dashboard.first-project-card").unwrap();
        assert!(app.screen().shows("Add your first project"));
        assert!(app.screen().shows("Open launch guide"));

        app.press("id:dashboard.add-first-project").unwrap();
        app.wait_for("id:workspace.add.confirm").unwrap();
        app.press("id:workspace.add.cancel").unwrap();

        app.press("id:dashboard.open-launch-guide").unwrap();
        app.wait_for("id:guide.skip").unwrap();
        app.press("id:guide.skip").unwrap();
        app.wait_for("id:dashboard.first-project-card").unwrap();

        // When projects exist, the first-project card disappears.
        let mut cfg = EngineConfig::new(Root::of::<EmptyThenReadyDashboardApp>());
        cfg.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        app.wait_for("What agents receive in alpha").unwrap();
        assert_eq!(
            app.screen()
                .count("id:dashboard.first-project-card")
                .unwrap(),
            0
        );
    }

    #[test]
    fn chinese_first_project_card_renders_localized_copy() {
        let mut cfg = EngineConfig::new(Root::of::<ChineseEmptyDashboardApp>());
        cfg.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        app.wait_for("添加你的第一个项目").unwrap();
        assert!(app.screen().shows("添加第一个项目"));
        assert!(app.screen().shows("打开引导设置"));
    }
}
