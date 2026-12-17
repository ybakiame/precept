use super::access::entry_shared;
use super::state::{set_gate, word};
use super::*;

pub(super) fn hook_detail(m: &Model, vendor: &str, event: &str) -> String {
    if m.selected_project.is_none() {
        return m.word(Msg::AgentsNeedsProject).into();
    }
    let Some(hooks) = m.agents.hooks.as_ref() else {
        return m.word(Msg::DoctorNotRead).into();
    };
    if !hooks.available {
        return m.word(Msg::HookUnavailable).into();
    }
    let Some(h) = hooks.of(vendor, event) else {
        return m.word(Msg::DoctorNotRead).into();
    };
    if h.malformed {
        return m.word(Msg::HookMalformed).replace("{file}", &h.file);
    }
    if !h.installed {
        return m.word(Msg::TileOff).into();
    }
    if event == "prompt" && h.broken {
        return m.word(Msg::HookBroken).into();
    }
    if !h.current {
        return m.word(Msg::HookOutdated).into();
    }
    if event == "pre_tool" && !active_entry(m).is_some_and(|e| e.gate) {
        return m.word(Msg::GateHookNeedsGate).into();
    }
    m.word(if vendor == "codex" {
        Msg::HookOnCodex
    } else if event == "post_read" {
        Msg::ReadHookOn
    } else if event == "pre_compact" {
        Msg::CompactHookOn
    } else if event == "session_end" {
        Msg::SessionEndHookOn
    } else if event == "prompt" {
        Msg::PromptHookOn
    } else if event == "pre_tool" {
        Msg::GateHookOn
    } else {
        Msg::HookOn
    })
    .replace("{file}", &h.file)
}

pub(super) fn hook_cell(
    model: Signal<Model>,
    agent: &'static Agent,
    event: &'static str,
    width: f32,
    pending: preview::Pending,
) -> AnyElement {
    let vendor = agent.name;
    let installed = move || {
        model
            .get()
            .agents
            .hooks
            .as_ref()
            .and_then(|h| h.of(vendor, event))
            .is_some_and(|h| h.installed)
    };
    let spoken = match event {
        "pre_tool" => Msg::GateHookSpoken,
        "post_read" => Msg::ReadHookSpoken,
        "pre_compact" => Msg::CompactHookSpoken,
        "session_end" => Msg::SessionEndHookSpoken,
        "prompt" => Msg::PromptHookSpoken,
        _ => Msg::HookSpoken,
    };
    let label = move || {
        let m = model.get();
        m.word(spoken).replace("{name}", agent.label).into()
    };
    let disabled = move || {
        let m = model.get();
        !has_project(&m)
            || m.selected_project != m.agents.project
            || m.agents.hook_busy.is_some()
            || m.agents.mcp_busy.is_some()
            || m.agents.refresh_busy
            || m.agents
                .hooks
                .as_ref()
                .is_none_or(|h| !h.available || h.of(vendor, event).is_none_or(|s| s.malformed))
    };
    let change = move |on| {
        pending.set(preview::Change::prepare(
            &model.get_untracked(),
            agent,
            Some(event),
            spoken,
            on,
        ))
    };
    let slug = vendor.replace('_', "-");
    let event_slug = match event {
        "session_start" => "session",
        "pre_tool" => "gate",
        "post_read" => "read",
        "pre_compact" => "compact",
        "prompt" => "prompt",
        other => other,
    };
    let control_id = format!("agents.{event_slug}.{slug}");
    let cell = view()
        .w(px(width))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .child(ui::switch_id(
            model, control_id, label, installed, disabled, change,
        ));
    ui::with_tooltip(model, cell, move || {
        let m = model.get();
        let detail = hook_detail(&m, vendor, event);
        if event == "prompt" {
            format!("{detail} · {}", m.word(Msg::PromptHookHelp)).into()
        } else {
            detail.into()
        }
    })
}

/// Whether the pre-tool gate answers for the project (`project.gate`).
pub(super) fn gate_row(model: Signal<Model>) -> impl IntoElement {
    let m = model.get_untracked();
    let Some(entry) = active_entry(&m) else {
        return crate::ui::nothing();
    };
    let on = entry.gate;
    let name = entry.name.clone();
    let spoken = entry.label.clone().unwrap_or_else(|| entry.name.clone());
    ui::setting_row(
        model,
        word(model, Msg::GateRowTitle),
        ui::switch_id(
            model,
            "agents.access.gate",
            move || {
                model
                    .get()
                    .word(Msg::GateSwitch)
                    .replace("{name}", &spoken)
                    .into()
            },
            move || on,
            move || model.get().agents.busy || !entry_shared(&model.get()),
            move |enabled| set_gate(model, name.clone(), enabled),
        ),
    )
    .help(move || {
        let m = model.get();
        let coverage = m
            .agents
            .hooks
            .as_ref()
            .filter(|h| {
                h.available
                    && m.selected_project == m.agents.project
                    && !h.gate_hooks.is_empty()
                    && !h.gate_hooks.iter().any(|x| x.malformed)
            })
            .map(|h| {
                m.word(Msg::GateCoverage).replace(
                    "{n}",
                    &AGENTS
                        .iter()
                        .filter(|a| {
                            h.of(a.name, "pre_tool")
                                .is_some_and(|x| x.installed && !x.broken)
                        })
                        .count()
                        .to_string(),
                )
            })
            .unwrap_or_else(|| m.word(Msg::DoctorNotRead).to_owned());
        format!(
            "{} · {coverage}",
            m.word(if on { Msg::GateOn } else { Msg::GateOff })
        )
        .into()
    })
    .into_element()
}

pub(super) fn pointer_tile(model: Signal<Model>) -> impl IntoElement {
    let state = move || {
        model
            .get()
            .agents
            .pointer
            .as_ref()
            .and_then(|p| p.state.clone())
            .unwrap_or_default()
    };
    ui::list_row(model)
        .child(
            view()
                .flex_1()
                .min_w(px(160.0))
                .gap_0p5()
                .child(text(word(model, Msg::FeatureAgentsMd)).font_weight(FontWeight::MEDIUM))
                .child(
                    text(move || {
                        let m = model.get();
                        let key = match m.agents.pointer.as_ref() {
                            Some(p) if p.malformed => Msg::PointerMalformed,
                            Some(p) if p.state.as_deref() == Some("current") => Msg::PointerTileOn,
                            Some(p) if p.state.as_deref() == Some("outdated") => {
                                Msg::PointerTileOutdated
                            }
                            None => Msg::DoctorNotRead,
                            _ => Msg::TileOff,
                        };
                        m.word(key)
                    })
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .text_color(move || palette(model).muted),
                ),
        )
        .child(ui::switch_id(
            model,
            "agents.repo.pointer",
            word(model, Msg::PointerSpoken),
            move || state() != "absent" && !state().is_empty(),
            move || {
                let m = model.get();
                m.agents.pointer_busy || m.agents.pointer.as_ref().is_none_or(|p| p.malformed)
            },
            move |on| {
                model.update(|m| m.agents.pointer_dialog = Some(on));
            },
        ))
}

/// Precept's lines in `.git/info/exclude` that keep Qoder's project file
/// (it names this machine's paths) out of commits.
pub(super) fn exclude_tile(model: Signal<Model>) -> impl IntoElement {
    let on = move || {
        model
            .get()
            .agents
            .exclude
            .as_ref()
            .and_then(|e| e.state.clone())
            .is_some_and(|state| state != "absent")
    };
    ui::list_row(model)
        .child(
            view()
                .flex_1()
                .min_w(px(160.0))
                .gap_0p5()
                .child(text(word(model, Msg::FeatureGitExclude)).font_weight(FontWeight::MEDIUM))
                .child(
                    text(move || {
                        let m = model.get();
                        let key = match m.agents.exclude.as_ref() {
                            Some(e) if !e.supported => Msg::ExcludeUnsupported,
                            Some(e) if e.malformed => Msg::ExcludeMalformed,
                            Some(e) if e.git() == Some("tracked") => Msg::ExcludeTileTracked,
                            Some(e) if e.state.as_deref() == Some("current") => Msg::ExcludeTileOn,
                            Some(e) if e.state.as_deref() == Some("outdated") => {
                                Msg::PointerTileOutdated
                            }
                            Some(e) if e.git() == Some("ignored") => Msg::ExcludeTileIgnored,
                            Some(e) if e.git() == Some("not_ignored") => Msg::ExcludeTileExposed,
                            None => Msg::DoctorNotRead,
                            _ => Msg::TileOff,
                        };
                        m.word(key)
                    })
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .text_color(move || palette(model).muted),
                ),
        )
        .child(ui::switch_id(
            model,
            "agents.repo.exclude",
            word(model, Msg::ExcludeSpoken),
            on,
            move || {
                let m = model.get();
                m.agents.exclude_busy
                    || m.agents
                        .exclude
                        .as_ref()
                        .is_none_or(|e| e.malformed || !e.supported)
            },
            move |on| {
                if on {
                    model.update(|m| m.agents.exclude_dialog = Some(true));
                } else {
                    model.update(|m| m.agents.exclude_dialog = Some(false));
                }
            },
        ))
}
