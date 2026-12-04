use super::*;

pub(super) fn word(model: Signal<Model>, key: Msg) -> impl Fn() -> SharedString + 'static {
    move || model.get().word(key).into()
}
pub(super) fn caption(
    model: Signal<Model>,
    f: impl Fn(&Model) -> Option<Msg> + 'static,
) -> impl IntoElement {
    text(move || {
        let m = model.get();
        f(&m).map(|k| m.word(k)).unwrap_or_default()
    })
    .text_size(px(scale::text::CAPTION))
    .text_color(move || palette(model).muted)
}

pub(crate) use precept_ui_core::projects::active_entry;

pub(super) fn directory(m: &Model) -> Vec<ProjectEntry> {
    m.data
        .as_ref()
        .map(|d| d.directory.clone())
        .unwrap_or_default()
}

/// Where the MCP client runs: a Windows client reaches a WSL daemon through
/// `wsl.exe`, unless the operator says the client runs inside WSL.
pub(super) fn host(m: &Model) -> Host {
    if m.connection.target == Target::Wsl && !m.agents.inside_wsl {
        Host::WindowsToWsl {
            distribution: m.connection.distribution.clone(),
            user: m.connection.user.clone(),
        }
    } else {
        Host::Same
    }
}

/// The text to copy for the current project, client and host.
pub(super) fn current_snippet(m: &Model) -> Option<String> {
    let launch = m.agents.launch.as_ref()?;
    (Some(&launch.name) == m.agents.project.as_ref())
        .then(|| snippet(m.agents.client, launch, &host(m)))
        .flatten()
}

/// Reads the project's hook states.
/// (A refusal shown by `apply_hook` stays until the next switch.)
pub(super) fn load_hooks(model: Signal<Model>, name: String) {
    let epoch = model.get_untracked().epoch;
    crate::features::profile::call(
        model,
        "integration.hooks",
        serde_json::json!({ "project": name }),
        move |_, m, r| {
            if m.epoch != epoch || m.agents.project.as_deref() != Some(name.as_str()) {
                return;
            }
            match r.and_then(|v| serde_json::from_value::<Hooks>(v).map_err(|_| "Unavailable")) {
                Ok(h) => {
                    m.agents.hooks = Some(h);
                    if m.agents.mcp.is_some() && m.epoch == epoch {
                        m.agents.levels_key = Some((epoch, name));
                    }
                }
                Err(code) => {
                    m.agents.hooks = None;
                    m.agents.levels_key = None;
                    m.agents.hooks_error = Some(code.into());
                }
            }
        },
    );
}

/// Switches one harness's event hook, guarded by the digest last read.
pub(super) fn apply_hook(
    model: Signal<Model>,
    vendor: &'static str,
    event: &'static str,
    enabled: bool,
) {
    let m = model.get();
    let Some(name) = m.agents.project.clone() else {
        return;
    };
    let expected = m
        .agents
        .hooks
        .as_ref()
        .and_then(|h| h.of(vendor, event))
        .and_then(|h| h.sha256.clone());
    model.update(|m| {
        m.agents.hook_busy = Some(vendor.into());
        m.agents.hooks_error = None;
        m.agents.levels_key = None;
        m.agents.integrations_key = None;
    });
    crate::features::profile::call(
        model,
        "integration.hooks.apply",
        serde_json::json!({ "project": name, "vendor": vendor, "event": event, "enabled": enabled, "expected_sha256": expected }),
        move |model, m, r| {
            m.agents.hook_busy = None;
            if let Err(code) = r {
                m.agents.hooks_error = Some(if code == "Conflict" {
                    m.word(Msg::HookChanged).into()
                } else {
                    code.into()
                });
            }
            let name = name.clone();
            spawn(async move {
                load_refresh(model);
                load_hooks(model, name.clone());
                load_mcp(model, name);
            });
        },
    );
}

/// Reads the project's MCP entry in each client's user configuration.
pub(super) fn load_mcp(model: Signal<Model>, name: String) {
    let epoch = model.get_untracked().epoch;
    crate::features::profile::call(
        model,
        "integration.mcp",
        serde_json::json!({ "project": name }),
        move |_, m, r| {
            if m.agents.project.as_deref() != Some(name.as_str()) {
                return;
            }
            match r.and_then(|v| serde_json::from_value::<McpEntries>(v).map_err(|_| "Unavailable"))
            {
                Ok(e) => {
                    m.agents.mcp = Some(e);
                    m.agents.mcp_error = None;
                    if m.agents.hooks.is_some() && m.epoch == epoch {
                        m.agents.levels_key = Some((epoch, name));
                    }
                }
                // Shown on the tiles, in words: never a bare code.
                Err(code) => {
                    m.agents.mcp = None;
                    m.agents.levels_key = None;
                    m.agents.mcp_error = Some(code.into());
                }
            }
        },
    );
}

/// Switches one client's MCP entry, guarded by the digest last read.
pub(super) fn apply_mcp(model: Signal<Model>, client: &'static str, enabled: bool) {
    let m = model.get();
    if matches!(client, "qoder" | "qoder_cn") && matches!(host(&m), Host::WindowsToWsl { .. }) {
        return;
    }
    let Some(name) = m.agents.project.clone() else {
        return;
    };
    let expected = m
        .agents
        .mcp
        .as_ref()
        .and_then(|e| e.get(client))
        .and_then(|e| e.sha256.clone());
    let legacy: serde_json::Map<String, serde_json::Value> = m
        .agents
        .mcp
        .as_ref()
        .and_then(|e| e.get(client))
        .map(|entry| {
            entry
                .legacy_users
                .iter()
                .map(|(name, user)| (name.clone(), serde_json::json!(user.sha256)))
                .collect()
        })
        .unwrap_or_default();
    model.update(|m| {
        m.agents.mcp_busy = Some(client.into());
        m.agents.hooks_error = None;
        m.agents.levels_key = None;
        m.agents.integrations_key = None;
    });
    crate::features::profile::call(
        model,
        "integration.mcp.apply",
        serde_json::json!({
            "client": client,
            "project": name,
            "enabled": enabled,
            "expected_sha256": expected,
            "legacy_expected_sha256": legacy,
        }),
        move |model, m, r| {
            m.agents.mcp_busy = None;
            if let Err(code) = r {
                m.agents.hooks_error = Some(if code == "Conflict" {
                    m.word(Msg::HookChanged).into()
                } else {
                    code.into()
                });
            }
            let name = name.clone();
            // Qoder's migration removes the old user-level MCP entry from the
            // same file that holds hooks, so both views are read again.
            spawn(async move {
                load_refresh(model);
                load_mcp(model, name.clone());
                load_hooks(model, name);
            });
        },
    );
}

pub(super) fn mcp_detail(m: &Model, client: &str) -> String {
    let Some(entries) = m.agents.mcp.as_ref() else {
        return m
            .word(match m.agents.mcp_error.as_deref() {
                Some("Unsupported") => Msg::McpNeedsDaemon,
                Some(_) => Msg::McpReadFailed,
                None => Msg::TileOff,
            })
            .into();
    };
    if !entries.available {
        return m.word(Msg::McpUnavailable).into();
    }
    if precept_ui_core::agents::agent(client).is_some_and(|a| a.mcp == McpFormat::QoderProject)
        && matches!(host(m), Host::WindowsToWsl { .. })
    {
        return m.word(Msg::McpSameHostOnly).into();
    }
    match entries.get(client) {
        Some(e) if e.malformed => m.word(Msg::HookMalformed).replace("{file}", &e.file),
        Some(e) if e.installed && !e.current => m.word(Msg::HookOutdated).into(),
        Some(e) if e.installed && e.migration.as_deref() == Some("pending") => {
            m.word(Msg::McpMigrationPending).into()
        }
        Some(e) if e.installed => m.word(Msg::McpOn).replace("{file}", &e.file),
        _ => m.word(Msg::TileOff).into(),
    }
}

pub(super) fn mcp_cell(model: Signal<Model>, agent: &'static Agent, width: f32) -> AnyElement {
    let client = agent.name;
    let project_local = agent.mcp == McpFormat::QoderProject;
    let installed = move || {
        model
            .get()
            .agents
            .mcp
            .as_ref()
            .and_then(|e| e.get(client))
            .is_some_and(|e| e.installed)
    };
    let control_id = format!("agents.mcp.{}", client.replace('_', "-"));
    let status = computed(move || {
        let m = model.get();
        let Some(entries) = m.agents.mcp.as_ref() else {
            return (ui::Status::Idle, Msg::AgentsMatrixStatusOff);
        };
        match entries.get(client) {
            Some(e) if e.malformed => (ui::Status::Down, Msg::AgentsMatrixStatusMalformed),
            Some(e) if e.installed && (!e.current || e.migration.as_deref() == Some("pending")) => {
                (ui::Status::Warning, Msg::AgentsMatrixStatusOutdated)
            }
            Some(e) if e.installed => (ui::Status::Ok, Msg::AgentsMatrixStatusOn),
            _ => (ui::Status::Idle, Msg::AgentsMatrixStatusOff),
        }
    });
    let cell = view()
        .w(px(width))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .gap_1()
        .child(ui::switch_id(
            model,
            control_id,
            move || {
                let m = model.get();
                m.word(Msg::McpSpoken).replace("{name}", agent.label).into()
            },
            installed,
            move || {
                let m = model.get();
                m.agents.mcp_busy.is_some()
                    || (project_local && matches!(host(&m), Host::WindowsToWsl { .. }))
                    || m.agents
                        .mcp
                        .as_ref()
                        .is_none_or(|e| !e.available || e.get(client).is_none_or(|s| s.malformed))
            },
            move |on| apply_mcp(model, client, on),
        ))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_1()
                .child(ui::status_dot(model, move || status.get().0))
                .child(
                    text(move || model.get().word(status.get().1))
                        .text_size(px(scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                ),
        );
    ui::with_tooltip(model, cell, move || mcp_detail(&model.get(), client).into())
}

/// Reads the project's AGENTS.md pointer status.
pub(super) fn load_pointer(model: Signal<Model>, name: String) {
    model.update(|m| {
        m.agents.pointer_busy = true;
        m.agents.pointer_error = None;
        m.agents.integrations_key = None;
    });
    crate::features::profile::call(
        model,
        "integration.pointer",
        serde_json::json!({ "project": name }),
        move |_, m, r| {
            if m.agents.project.as_deref() != Some(name.as_str()) {
                return;
            }
            m.agents.pointer_busy = false;
            match r.and_then(|v| serde_json::from_value::<Pointer>(v).map_err(|_| "Unavailable")) {
                Ok(p) => m.agents.pointer = Some(p),
                Err(code) => {
                    m.agents.pointer = None;
                    m.agents.pointer_error = Some(code.into());
                }
            }
        },
    );
}

/// Writes (`add`) or removes the pointer, guarded by the digest shown.
pub(super) fn apply_pointer(model: Signal<Model>, add: bool) {
    let m = model.get();
    let (Some(name), Some(p)) = (m.agents.project.clone(), m.agents.pointer.clone()) else {
        return;
    };
    model.update(|m| {
        m.agents.pointer_busy = true;
        m.agents.pointer_error = None;
        m.agents.integrations_key = None;
    });
    crate::features::profile::call(
        model,
        "integration.pointer.apply",
        serde_json::json!({ "project": name, "enabled": add, "expected_sha256": p.sha256 }),
        move |model, m, r| {
            m.agents.pointer_busy = false;
            m.agents.pointer_dialog = None;
            match r.and_then(|v| serde_json::from_value::<Pointer>(v).map_err(|_| "Unavailable")) {
                Ok(p) => {
                    ui::notify(
                        ui::Tone::Success,
                        m.word(if add {
                            Msg::ToastPointerAdded
                        } else {
                            Msg::ToastPointerRemoved
                        }),
                    );
                    m.agents.pointer = Some(p);
                }
                Err(code) => {
                    m.agents.pointer_error = Some(if code == "Conflict" {
                        m.word(Msg::PointerChanged).into()
                    } else {
                        code.into()
                    });
                    let name = name.clone();
                    spawn(async move { load_pointer(model, name) });
                }
            }
        },
    );
}

/// Reads the project's Git exclude block and how Git treats Qoder's file.
pub(super) fn load_exclude(model: Signal<Model>, name: String) {
    model.update(|m| {
        m.agents.exclude_busy = true;
        m.agents.exclude_error = None;
    });
    crate::features::profile::call(
        model,
        "integration.exclude",
        serde_json::json!({ "project": name }),
        move |_, m, r| {
            if m.agents.project.as_deref() != Some(name.as_str()) {
                return;
            }
            m.agents.exclude_busy = false;
            match r.and_then(|v| serde_json::from_value::<Exclude>(v).map_err(|_| "Unavailable")) {
                Ok(e) => m.agents.exclude = Some(e),
                Err(code) => {
                    m.agents.exclude = None;
                    m.agents.exclude_error = Some(code.into());
                }
            }
        },
    );
}

/// Writes (`add`) or removes the exclude block, guarded by the digest shown.
pub(super) fn apply_exclude(model: Signal<Model>, add: bool) {
    let m = model.get();
    let (Some(name), Some(e)) = (m.agents.project.clone(), m.agents.exclude.clone()) else {
        return;
    };
    model.update(|m| {
        m.agents.exclude_busy = true;
        m.agents.exclude_error = None;
    });
    crate::features::profile::call(
        model,
        "integration.exclude.apply",
        serde_json::json!({ "project": name, "enabled": add, "expected_sha256": e.sha256 }),
        move |model, m, r| {
            m.agents.exclude_busy = false;
            m.agents.exclude_dialog = None;
            match r.and_then(|v| serde_json::from_value::<Exclude>(v).map_err(|_| "Unavailable")) {
                Ok(e) => {
                    ui::notify(
                        ui::Tone::Success,
                        m.word(if add {
                            Msg::ToastExcludeAdded
                        } else {
                            Msg::ToastExcludeRemoved
                        }),
                    );
                    m.agents.exclude = Some(e);
                }
                Err(code) => {
                    m.agents.exclude_error = Some(if code == "Conflict" {
                        m.word(Msg::HookChanged).into()
                    } else {
                        code.into()
                    });
                    let name = name.clone();
                    spawn(async move { load_exclude(model, name) });
                }
            }
        },
    );
}

/// Reads every outdated Precept entry across projects.
pub(super) fn load_refresh(model: Signal<Model>) {
    model.update(|m| m.agents.refresh_read += 1);
    let snapshot = model.get_untracked();
    let (connection_epoch, read) = (snapshot.connection_epoch, snapshot.agents.refresh_read);
    crate::features::profile::call(
        model,
        "integration.refresh",
        serde_json::json!({}),
        move |_, m, r| {
            if (m.connection_epoch, m.agents.refresh_read) != (connection_epoch, read) {
                return;
            }
            m.agents.refresh = r
                .and_then(|v| {
                    serde_json::from_value::<precept_ui_core::mcp::Refresh>(v)
                        .map_err(|_| "Unavailable")
                })
                .ok();
        },
    );
}

/// Rewrites exactly the entries last read, each file guarded by its digest.
pub(super) fn apply_refresh(model: Signal<Model>) {
    let Some(r) = model.get().agents.refresh.clone() else {
        return;
    };
    let mcp: Vec<serde_json::Value> = r
        .mcp
        .iter()
        .map(|entry| {
            serde_json::json!({
                "client": entry.client,
                "project": entry.project,
                "sha256": entry.sha256,
                "legacy_user_sha256": entry.legacy_user_sha256,
            })
        })
        .collect();
    model.update(|m| {
        m.agents.refresh_busy = true;
        m.agents.refresh_error = None;
        m.agents.levels_key = None;
        m.agents.integrations_key = None;
    });
    crate::features::profile::call(
        model,
        "integration.refresh.apply",
        serde_json::json!({ "hooks": r.hook_files, "mcp": mcp }),
        move |model, m, result| {
            m.agents.refresh_busy = false;
            match result {
                Ok(v) => ui::notify(
                    ui::Tone::Success,
                    m.word(Msg::RefreshDone)
                        .replace("{n}", &v["updated"].as_u64().unwrap_or(0).to_string()),
                ),
                Err("Conflict") => {
                    m.agents.refresh_error = Some(m.word(Msg::RefreshChanged).into())
                }
                Err(code) => m.agents.refresh_error = Some(code.into()),
            }
            let project = m.agents.project.clone();
            spawn(async move {
                load_refresh(model);
                if let Some(name) = project {
                    load_hooks(model, name.clone());
                    load_mcp(model, name);
                }
            });
        },
    );
}

/// Lightweight fetch for Dashboard: only reads hooks + MCP connection levels
/// when `(epoch, name)` is not already cached.
pub(crate) fn fetch_levels(model: Signal<Model>, name: String) {
    let m = model.get_untracked();
    if m.agents.levels_key.as_ref() == Some(&(m.epoch, name.clone())) {
        return;
    }
    model.update(|m| {
        m.agents.project = Some(name.clone());
        m.agents.hooks_error = None;
        m.agents.mcp_error = None;
    });
    load_hooks(model, name.clone());
    load_mcp(model, name);
}

pub(crate) fn fetch(model: Signal<Model>, name: String) {
    let epoch = model.get_untracked().epoch;
    model.update(|m| {
        m.agents.project = Some(name.clone());
        m.agents.busy = true;
        m.agents.error = None;
        m.agents.copied = false;
        m.agents.levels_key = None;
        m.agents.integrations_key = None;
    });
    ensure_activity(model, name.clone());
    load_pointer(model, name.clone());
    load_exclude(model, name.clone());
    model.update(|m| m.agents.hooks_error = None);
    load_hooks(model, name.clone());
    load_mcp(model, name.clone());
    load_refresh(model);
    let project_name = name.clone();
    crate::features::profile::call(
        model,
        "project.mcp",
        serde_json::json!({ "name": name }),
        move |_, m, r| {
            m.agents.busy = false;
            match r.and_then(|v| serde_json::from_value::<Launch>(v).map_err(|_| "Unavailable")) {
                Ok(launch) => {
                    m.agents.launch = Some(launch);
                    if m.epoch == epoch
                        && m.agents.project.as_deref() == Some(project_name.as_str())
                    {
                        m.agents.integrations_key = Some((epoch, project_name));
                    }
                }
                Err(code) => {
                    m.agents.launch = None;
                    m.agents.integrations_key = None;
                    m.agents.error = Some(code.into());
                }
            }
        },
    );
}

pub(crate) fn ensure_activity(model: Signal<Model>, name: String) {
    let m = model.get_untracked();
    if m.agents.activity_key.as_ref() == Some(&(m.epoch, name.clone())) {
        return;
    }
    load_activity(model, name);
}

/// Reads the recent agent activity of `name` (the daemon's memory since it
/// started; counts and outcomes only).
pub(crate) fn load_activity(model: Signal<Model>, name: String) {
    let epoch = model.get_untracked().epoch;
    model.update(|m| {
        let a = &mut m.agents.activity;
        if a.project.as_deref() != Some(name.as_str()) {
            a.page = None;
        }
        a.project = Some(name.clone());
        a.busy = true;
        a.error = None;
        m.agents.activity_key = None;
    });
    let project_name = name.clone();
    crate::features::profile::call(
        model,
        "activity.list",
        serde_json::json!({ "project": name }),
        move |_, m, r| {
            let a = &mut m.agents.activity;
            if a.project.as_deref() != Some(project_name.as_str()) {
                return;
            }
            a.busy = false;
            match r.and_then(precept_ui_core::activity::Page::parse) {
                Ok(page) => {
                    a.page = Some(page);
                    if m.epoch == epoch {
                        m.agents.activity_key = Some((epoch, project_name));
                    }
                }
                Err(code) => {
                    m.agents.activity_key = None;
                    a.error = Some(code.into());
                }
            }
        },
    );
}

pub(super) fn set_gate(model: Signal<Model>, name: String, enabled: bool) {
    model.update(|m| m.agents.busy = true);
    crate::features::profile::call(
        model,
        "project.gate",
        serde_json::json!({ "name": name, "enabled": enabled }),
        move |model, m, r| {
            m.agents.busy = false;
            match r {
                Ok(_) => ui::notify(
                    ui::Tone::Success,
                    m.word(if enabled {
                        Msg::ToastGateOn
                    } else {
                        Msg::ToastGateOff
                    })
                    .replace("{name}", &name),
                ),
                Err(code) => m.agents.error = Some(code.into()),
            }
            spawn(async move { load(model) });
        },
    );
}

pub(super) fn set_propose(model: Signal<Model>, name: String, enabled: bool) {
    model.update(|m| m.agents.busy = true);
    crate::features::profile::call(
        model,
        "project.propose",
        serde_json::json!({ "name": name, "enabled": enabled }),
        move |model, m, r| {
            m.agents.busy = false;
            match r {
                Ok(_) => ui::notify(
                    ui::Tone::Success,
                    m.word(if enabled {
                        Msg::ToastSuggestOn
                    } else {
                        Msg::ToastSuggestOff
                    })
                    .replace("{name}", &name),
                ),
                Err(code) => m.agents.error = Some(code.into()),
            }
            spawn(async move { load(model) });
        },
    );
}

pub(super) fn set_shared(model: Signal<Model>, name: String, enabled: bool) {
    model.update(|m| {
        m.agents.busy = true;
        m.agents.levels_key = None;
        m.agents.integrations_key = None;
    });
    crate::features::profile::call(
        model,
        "project.agents",
        serde_json::json!({ "name": name, "enabled": enabled }),
        move |model, m, r| {
            m.agents.busy = false;
            match r {
                Ok(_) => ui::notify(
                    ui::Tone::Success,
                    m.word(if enabled {
                        Msg::ToastShared
                    } else {
                        Msg::ToastUnshared
                    })
                    .replace("{name}", &name),
                ),
                Err(code) => m.agents.error = Some(code.into()),
            }
            spawn(async move {
                load(model);
                fetch(model, name);
            });
        },
    );
}

/// Keeps this page (and Doctor / Dashboard, which share integrations or
/// levels) aligned with the active workspace without refetching cached epochs.
pub(crate) fn watch(model: Signal<Model>) {
    let ready = computed(move || {
        let m = model.get();
        let dest = shell::current(&m);
        let full = matches!(
            dest,
            shell::Destination::Agents | shell::Destination::Diagnostics
        ) || (m.onboarding_open
            && m.onboarding_step == precept_ui_core::OnboardingStep::Agents);
        let levels = dest == shell::Destination::Dashboard;
        (
            (full || levels) && m.live && m.data.is_some(),
            full,
            m.epoch,
            m.selected_project.clone(),
        )
    });
    effect(move || {
        let (shown, full, epoch, _) = ready.get();
        if !shown {
            return;
        }
        untracked(|| {
            let m = model.get();
            if !full {
                load_refresh(model);
            }
            if let Some(entry) = active_entry(&m) {
                if full {
                    if m.agents.integrations_key.as_ref() != Some(&(epoch, entry.name.clone())) {
                        fetch(model, entry.name);
                    }
                } else {
                    fetch_levels(model, entry.name.clone());
                    ensure_activity(model, entry.name);
                }
            }
        });
    });
}
