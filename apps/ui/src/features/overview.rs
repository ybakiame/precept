//! Overview: the current project's effective context beside agent access, the
//! resume context of the looked-up task, and the way into review (the daemon card
//! only while no project is ready). Facts are
//! label / value rows (`ui::properties`), never colon-joined strings.
use crate::*;
use precept_ui_core::presentation::sanitize;
use precept_ui_core::{OnboardingStep, SetupTab, i18n::Msg};
use shell::target_words;
use tokens::palette;
use ui::{BadgeVariant, ButtonSize, badge, button, properties, scale, surface};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Recommendation {
    Setup(OnboardingStep),
    Review(i64),
    Agents(String),
    Preference,
    Ready,
}

fn recommend(m: &Model) -> Recommendation {
    if !super::setup::step_done(m, SetupTab::Connection) {
        return Recommendation::Setup(OnboardingStep::Connection);
    }
    if !super::setup::step_done(m, SetupTab::Profile) {
        return Recommendation::Setup(OnboardingStep::Profile);
    }
    if !super::setup::step_done(m, SetupTab::Workspaces) {
        return Recommendation::Setup(OnboardingStep::Workspace);
    }
    if let Some(n) = m.review_count.filter(|n| *n > 0) {
        return Recommendation::Review(n);
    }
    if let Some(entry) = super::agents::active_entry(m)
        && !entry.agents
    {
        return Recommendation::Agents(entry.name);
    }
    if m.project().is_some_and(|project| {
        project.context.preferences.is_empty()
            && project.context.repository_rules.is_empty()
            && project.context.builtin_rules.is_empty()
    }) {
        return Recommendation::Preference;
    }
    Recommendation::Ready
}

/// The Dashboard's one recommended action, chosen from observed setup and work.
/// It is guidance only: every route opens the existing workflow and its guards.
pub(crate) fn next_step(model: Signal<Model>) -> impl IntoElement {
    let recommendation = computed(move || recommend(&model.get()));
    dynamic(move || {
        let next = recommendation.get();
        let m = model.get_untracked();
        let card = match next {
            Recommendation::Setup(_) => ui::next_action(
                model,
                icons::BRAND,
                m.word(Msg::NextStepSetupTitle),
                m.word(Msg::NextStepSetupBody),
                m.word(Msg::LaunchGuideContinue),
                move || shell::reopen_onboarding(model),
            )
            .secondary(m.word(Msg::GoToRuntimeChecks), move || {
                shell::go_setup(model, SetupTab::Connection)
            }),
            Recommendation::Review(n) => ui::next_action(
                model,
                icons::REVIEW,
                m.word(Msg::NextStepReviewTitle)
                    .replace("{n}", &n.to_string()),
                m.word(Msg::NextStepReviewBody),
                m.word(Msg::OpenReview),
                move || shell::go(model, shell::Destination::Review),
            ),
            Recommendation::Agents(name) => ui::next_action(
                model,
                icons::AGENTS,
                m.word(Msg::NextStepAgentsTitle)
                    .replace("{name}", &sanitize(&name, 64)),
                m.word(Msg::NextStepAgentsBody),
                m.word(Msg::OpenAgentsPage),
                move || shell::go(model, shell::Destination::Agents),
            ),
            Recommendation::Preference => ui::next_action(
                model,
                icons::section_path(precept_ui_core::Section::Rules),
                m.word(Msg::NextStepPreferenceTitle),
                m.word(Msg::NextStepPreferenceBody),
                m.word(Msg::OpenPreferences),
                move || shell::go(model, shell::Destination::Rules),
            ),
            Recommendation::Ready => ui::next_action(
                model,
                icons::CHECK,
                m.word(Msg::NextStepReadyTitle),
                m.word(Msg::NextStepReadyBody),
                m.word(Msg::OpenHandoff),
                move || shell::go(model, shell::Destination::Handoff),
            )
            .secondary(m.word(Msg::OpenReview), move || {
                shell::go(model, shell::Destination::Review)
            }),
        };
        card.into_element()
    })
}

fn note(model: Signal<Model>, value: impl Into<SharedString>) -> impl IntoElement {
    text(value.into())
        .text_size(px(scale::text::CAPTION))
        .text_color(move || palette(model).muted)
}

pub(crate) fn daemon(model: Signal<Model>) -> impl IntoElement {
    let m = model.get();
    let transport = match m.connection.target {
        precept_ui_core::connection::Target::Synthetic => "—",
        precept_ui_core::connection::Target::Wsl => "wsl.exe --exec → Unix IPC",
        _ => {
            if cfg!(windows) {
                "Windows named pipe"
            } else {
                "Unix IPC"
            }
        }
    };
    let mut facts = properties(model)
        .row(m.word(Msg::TargetLabel), target_words(&m))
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
    surface(model)
        .title(m.word(Msg::Daemon))
        .child(facts)
        .child(note(
            model,
            m.word(if m.live {
                Msg::HealthHelp
            } else {
                Msg::SnapshotHealth
            }),
        ))
}

/// The narrowest window that sets the context and agent access side by side.
const PAIR_MIN_WIDTH: f32 = 960.0;

fn posture_segment(
    model: Signal<Model>,
    id: &'static str,
    label: Msg,
    value: String,
    subtitle: String,
    status: Option<ui::Status>,
    on_press: impl Fn() + 'static,
) -> AnyElement {
    let m = model.get();
    let mut val_row = view().flex_row().items_center().gap_2();
    if let Some(dot) = status {
        val_row = val_row.child(ui::status_dot(model, move || dot));
    }
    val_row = val_row.child(
        text(value)
            .tabular_nums()
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(scale::text::SUBTITLE)),
    );
    view()
        .p_3()
        .gap_1()
        .child(
            text(m.word(label))
                .text_size(px(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(val_row)
                .child(
                    ui::icon_button(model, icons::CHEVRON_RIGHT, move || {
                        model.get().word(label).into()
                    })
                    .test_id(id)
                    .variant(ui::ButtonVariant::Ghost)
                    .size(ButtonSize::Small)
                    .on_press(on_press),
                ),
        )
        .child(
            text(subtitle)
                .text_size(px(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
        .into_element()
}

fn quick_status_strip(model: Signal<Model>, p: &precept_ui_core::Project) -> impl IntoElement {
    let m = model.get();
    let total_active = p.context.preferences.len()
        + p.context.repository_rules.len()
        + p.context.builtin_rules.len();
    let builtin_on = super::agents::active_entry(&m)
        .map(|e| e.builtins.len())
        .unwrap_or_else(|| p.context.builtin_rules.len());
    let builtin_total = precept_ui_core::builtins::ALL.len();
    let review_n = m.review_count.unwrap_or(0);
    let gate_on = super::agents::active_entry(&m).is_some_and(|e| e.gate);

    let rules_sub = if m.locale == precept_ui_core::i18n::Locale::ZhCn {
        format!(
            "仓库 {} · 内置 {} · 偏好 {}",
            p.context.repository_rules.len(),
            builtin_on,
            p.context.preferences.len()
        )
    } else {
        format!(
            "{} repo · {} built-in · {} prefs",
            p.context.repository_rules.len(),
            builtin_on,
            p.context.preferences.len()
        )
    };
    let builtins_sub = if m.locale == precept_ui_core::i18n::Locale::ZhCn {
        format!("共 {builtin_total} 条内置防线")
    } else {
        format!("of {builtin_total} built-in guards")
    };
    let review_sub = if review_n > 0 {
        m.word(Msg::ReviewWaiting)
            .replace("{n}", &review_n.to_string())
    } else {
        m.word(Msg::ReviewQueueEmpty).to_owned()
    };
    let gate_sub = m
        .word(if gate_on { Msg::GateOn } else { Msg::GateOff })
        .to_owned();

    let rules_seg = posture_segment(
        model,
        "dashboard.stat.rules",
        Msg::DashboardStatRules,
        total_active.to_string(),
        rules_sub,
        None,
        move || shell::go(model, shell::Destination::Rules),
    );
    let builtins_seg = posture_segment(
        model,
        "dashboard.stat.builtins",
        Msg::DashboardStatBuiltins,
        format!("{builtin_on}/{builtin_total}"),
        builtins_sub,
        None,
        move || {
            shell::go(model, shell::Destination::Rules);
            model.update(|m| m.rules_builtin_open = true);
        },
    );
    let review_seg = posture_segment(
        model,
        "dashboard.stat.review",
        Msg::DashboardStatReview,
        review_n.to_string(),
        review_sub,
        (review_n > 0).then_some(ui::Status::Attention),
        move || shell::go(model, shell::Destination::Review),
    );
    let gate_seg = posture_segment(
        model,
        "dashboard.stat.gate",
        Msg::DashboardStatGate,
        m.word(if gate_on {
            Msg::DashboardGateOn
        } else {
            Msg::DashboardGateOff
        })
        .to_owned(),
        gate_sub,
        Some(if gate_on {
            ui::Status::Live
        } else {
            ui::Status::Idle
        }),
        move || shell::go(model, shell::Destination::Agents),
    );

    let container = view()
        .flex_shrink_0()
        .rounded(px(scale::radius::CONTAINER))
        .border_1()
        .border_color(move || palette(model).hairline)
        .bg(move || palette(model).panel)
        .text_color(move || palette(model).text);

    if window().width.0 < PAIR_MIN_WIDTH {
        container
            .child(
                view()
                    .flex_row()
                    .child(view().flex_1().min_w_0().child(rules_seg))
                    .child(
                        view()
                            .flex_1()
                            .min_w_0()
                            .border_l_1()
                            .border_color(move || palette(model).hairline)
                            .child(builtins_seg),
                    ),
            )
            .child(
                view()
                    .flex_row()
                    .border_t_1()
                    .border_color(move || palette(model).hairline)
                    .child(view().flex_1().min_w_0().child(review_seg))
                    .child(
                        view()
                            .flex_1()
                            .min_w_0()
                            .border_l_1()
                            .border_color(move || palette(model).hairline)
                            .child(gate_seg),
                    ),
            )
    } else {
        container.child(
            view()
                .flex_row()
                .child(view().flex_1().min_w_0().child(rules_seg))
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .border_l_1()
                        .border_color(move || palette(model).hairline)
                        .child(builtins_seg),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .border_l_1()
                        .border_color(move || palette(model).hairline)
                        .child(review_seg),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .border_l_1()
                        .border_color(move || palette(model).hairline)
                        .child(gate_seg),
                ),
        )
    }
}

pub(crate) fn dashboard(model: Signal<Model>) -> impl IntoElement {
    let m = model.get();
    let p = m.project().expect("ready project");
    let r = &p.context.repository;
    let unknown = m.word(Msg::Unknown);
    let mut context = surface(model).title(m.word(Msg::EffectiveContext)).child(
        properties(model)
            .row(
                m.word(Msg::Project),
                sanitize(&m.display_name(&p.name), 120),
            )
            .row(
                m.word(Msg::Branch),
                sanitize(r.branch.as_deref().unwrap_or(unknown), 80),
            )
            // The short commit, as everywhere else; the full id is in Copy visible page.
            .row(
                "HEAD",
                r.head.as_deref().map_or_else(
                    || unknown.to_owned(),
                    |h| sanitize(h, 80).chars().take(12).collect(),
                ),
            )
            .row(
                m.word(Msg::Worktree),
                m.word(match r.dirty {
                    Some(true) => Msg::HasChanges,
                    Some(false) => Msg::NoChanges,
                    None => Msg::Unknown,
                }),
            )
            .row(
                m.word(Msg::ConfirmedPreferences),
                p.context.preferences.len().to_string(),
            )
            .row(
                m.word(Msg::RepositoryRulesCount),
                p.context.repository_rules.len().to_string(),
            )
            .row(
                m.word(Msg::BuiltinRulesCount),
                p.context.builtin_rules.len().to_string(),
            )
            .row(
                m.word(Msg::ContractReferences),
                p.context.documents.len().to_string(),
            ),
    );
    // What the context promises and does not, behind its info button.
    let about = std::iter::once(m.word(Msg::ContextHelp).to_owned())
        .chain(
            p.context
                .warnings
                .iter()
                .take(8)
                .map(|w| precept_ui_core::presentation::warning(m.locale, w)),
        )
        .collect::<Vec<_>>()
        .join("\n\n");
    context = context.child(
        view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                button(model, "")
                    .label_fn(move || model.get().word(Msg::OpenPreferences).into())
                    .size(ButtonSize::Small)
                    .on_press(move || shell::go(model, shell::Destination::Rules)),
            )
            .child(
                button(model, "")
                    .label_fn(move || model.get().word(Msg::DashboardBuiltinAction).into())
                    .variant(ui::ButtonVariant::Ghost)
                    .size(ButtonSize::Small)
                    .on_press(move || {
                        shell::go(model, shell::Destination::Rules);
                        model.update(|m| m.rules_builtin_open = true);
                    }),
            )
            .child(ui::info(
                model,
                move || model.get().word(Msg::AboutContext).into(),
                move || about.clone().into(),
            )),
    );

    let mut resume = surface(model).child(
        view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                text(m.word(Msg::ResumeSummary))
                    .role(AccessibilityRole::Header)
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(badge(model, m.word(Msg::EarlierNotCurrent)).variant(BadgeVariant::Neutral)),
    );
    if let Some(h) = p.handoff.as_ref().filter(|h| h.task_id == m.queried_task) {
        resume = resume.child(
            properties(model)
                .row(m.word(Msg::TaskLabel), sanitize(&h.task_id, 120))
                .row(m.word(Msg::Objective), &h.objective)
                .row(m.word(Msg::NextAction), &h.next_action),
        );
        for warning in h.resume_warnings.iter().take(8) {
            resume = resume.child(note(model, sanitize(warning, 512)));
        }
    } else if m.queried_task.is_empty() {
        resume = resume.child(note(model, m.word(Msg::NoHandoff)));
    } else {
        resume = resume.child(note(
            model,
            format!(
                "{} {} {}",
                m.word(Msg::HandoffMissing),
                sanitize(&m.queried_task, 120),
                m.word(Msg::InProject)
            ),
        ));
    }
    let resume = resume.child(
        view().items_start().child(
            button(model, "")
                .label_fn(move || model.get().word(Msg::OpenHandoff).into())
                .size(ButtonSize::Small)
                .on_press(move || shell::go(model, shell::Destination::Handoff)),
        ),
    );

    let agent = surface(model)
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    text(m.word(Msg::ClientAccess))
                        .role(AccessibilityRole::Header)
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(
                    button(model, "")
                        .label_fn(move || model.get().word(Msg::OpenAgentsPage).into())
                        .variant(ui::ButtonVariant::Ghost)
                        .size(ButtonSize::Small)
                        .on_press(move || shell::go(model, shell::Destination::Agents)),
                ),
        )
        .child(super::agents::level_rows_summary(model));

    let mut review_header = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            text(m.word(Msg::ReviewSuggestions))
                .role(AccessibilityRole::Header)
                .font_weight(FontWeight::SEMIBOLD),
        );
    if let Some(n) = m.review_count.filter(|n| *n > 0) {
        review_header = review_header.child(
            badge(
                model,
                m.word(Msg::ReviewWaiting).replace("{n}", &n.to_string()),
            )
            .variant(BadgeVariant::Info),
        );
    }
    let review = surface(model)
        .child(review_header)
        .child(note(model, m.word(Msg::ReviewHelp)))
        .child(
            view().items_start().child(
                button(model, "")
                    .label_fn(move || model.get().word(Msg::OpenReview).into())
                    .size(ButtonSize::Small)
                    .on_press(move || shell::go(model, shell::Destination::Review)),
            ),
        );

    // Asymmetric split (~62% / 38%): pending review and task continuity lead on
    // the left; effective context and agent access anchor the right column.
    let primary = view().gap_4().child(review).child(resume);
    let secondary = view().gap_4().child(context).child(agent);
    let columns = if window().width.0 < PAIR_MIN_WIDTH {
        view().gap_4().child(primary).child(secondary)
    } else {
        view()
            .flex_row()
            .items_start()
            .gap_4()
            .child(view().flex_1().min_w_0().flex_grow(62.0).child(primary))
            .child(view().flex_1().min_w_0().flex_grow(38.0).child(secondary))
    };
    view()
        .flex_shrink_0()
        .gap_4()
        .child(next_step(model))
        .child(quick_status_strip(model, p))
        .child(columns)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready() -> Model {
        let mut model = Model::fixture();
        model.live = true;
        *model.profile_info = Some(precept_ui_core::operator::ProfileInfo {
            selected: true,
            ..Default::default()
        });
        std::sync::Arc::make_mut(model.data.as_mut().unwrap()).directory =
            vec![precept_ui_core::ProjectEntry {
                name: "alpha".into(),
                label: None,
                root: String::new(),
                state: "ready".into(),
                agents: true,
                propose: false,
                gate: false,
                builtins: Vec::new(),
            }];
        model
    }

    #[test]
    fn recommendations_prioritize_setup_then_review_then_agent_access() {
        let mut model = ready();
        model.review_count = Some(3);
        assert_eq!(recommend(&model), Recommendation::Review(3));

        std::sync::Arc::make_mut(model.data.as_mut().unwrap())
            .directory
            .iter_mut()
            .for_each(|entry| {
                entry.agents = false;
            });
        assert!(matches!(recommend(&model), Recommendation::Review(3)));
        model.review_count = None;
        assert!(matches!(
            recommend(&model),
            Recommendation::Agents(name) if name == "alpha"
        ));

        std::sync::Arc::make_mut(model.data.as_mut().unwrap())
            .directory
            .iter_mut()
            .for_each(|entry| {
                entry.agents = true;
            });
        let ctx = &mut std::sync::Arc::make_mut(model.data.as_mut().unwrap()).projects[0].context;
        ctx.preferences.clear();
        ctx.repository_rules.clear();
        ctx.builtin_rules.clear();
        assert_eq!(recommend(&model), Recommendation::Preference);
    }

    #[test]
    fn incomplete_setup_is_always_the_first_recommendation() {
        let mut model = ready();
        model.review_count = Some(9);
        model.live = false;
        assert_eq!(
            recommend(&model),
            Recommendation::Setup(OnboardingStep::Connection)
        );
        model.live = true;
        model.profile_info.as_mut().unwrap().selected = false;
        std::sync::Arc::make_mut(model.data.as_mut().unwrap())
            .health
            .schema = "Unselected".into();
        assert_eq!(
            recommend(&model),
            Recommendation::Setup(OnboardingStep::Profile)
        );
        model.profile_info.as_mut().unwrap().selected = true;
        std::sync::Arc::make_mut(model.data.as_mut().unwrap())
            .projects
            .clear();
        assert_eq!(
            recommend(&model),
            Recommendation::Setup(OnboardingStep::Workspace)
        );
    }
}
