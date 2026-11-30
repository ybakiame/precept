//! The JSON hook configurations: Claude Code's grouped `hooks.<Event>` shape
//! (Claude Code, Codex and every harness that copies it) and Antigravity's
//! named hooks. Every other key keeps its place and order.
use super::hooks::{HookEvent, ours};
use crate::ojson::{self, J};
use precept_core::agents::{Agent, HookFormat};
use precept_ipc::Error;

fn parse(text: Option<&str>) -> Option<J> {
    match text {
        None => Some(J::Obj(vec![])),
        Some(t) if t.trim().is_empty() => Some(J::Obj(vec![])),
        Some(t) => ojson::parse(t).filter(|j| matches!(j, J::Obj(_))),
    }
}

/// Every command of `event` handlers, or `None` for text that is not a JSON
/// object.
pub(super) fn commands(agent: &Agent, text: &str, event: HookEvent) -> Option<Vec<String>> {
    let config = parse(Some(text))?;
    Some(match agent.hooks {
        HookFormat::Named => named_commands(&config, event),
        _ => grouped_commands(&config, event),
    })
}

/// `current` with `project`'s entry of `event` replaced (`enabled`) or removed.
pub(super) fn edit(
    agent: &Agent,
    current: Option<&str>,
    project: &str,
    cmd: &str,
    enabled: bool,
    event: HookEvent,
) -> Result<String, Error> {
    let mut config = parse(current).ok_or(Error::InvalidRequest)?;
    match agent.hooks {
        HookFormat::Named => edit_named(&mut config, agent, project, cmd, enabled, event)?,
        _ => edit_grouped(&mut config, agent, project, cmd, enabled, event)?,
    }
    Ok(ojson::pretty(&config))
}

/// The commands of `event` handlers in a Claude-shaped hooks object.
fn grouped_commands(config: &J, event: HookEvent) -> Vec<String> {
    let Some(J::Arr(groups)) = config.get("hooks").and_then(|h| h.get(event.key())) else {
        return vec![];
    };
    groups
        .iter()
        .filter_map(|g| match g.get("hooks") {
            Some(J::Arr(hs)) => Some(hs),
            _ => None,
        })
        .flatten()
        .filter_map(|h| h.get("command").and_then(|c| c.as_str()).map(str::to_owned))
        .collect()
}

/// The commands of `event` handlers in Antigravity's named hooks: each
/// top-level value's event list holds handlers directly (`SessionStart`) or,
/// as tool events do, groups with `hooks` (`PreToolUse`).
fn named_commands(config: &J, event: HookEvent) -> Vec<String> {
    let J::Obj(entries) = config else {
        return vec![];
    };
    let mut out = Vec::new();
    for (_, hook) in entries {
        let Some(J::Arr(items)) = hook.get(event.key()) else {
            continue;
        };
        for item in items {
            if let Some(c) = item.get("command").and_then(J::as_str) {
                out.push(c.to_owned());
            }
            if let Some(J::Arr(hs)) = item.get("hooks") {
                out.extend(
                    hs.iter()
                        .filter_map(|h| h.get("command").and_then(J::as_str).map(str::to_owned)),
                );
            }
        }
    }
    out
}

/// Removes `project`'s Precept handlers of `event` from Antigravity's named
/// hooks (any version, under any name), drops what that empties, then adds
/// the handler to Precept's own named hook (`precept-<project>`) when `enabled`.
fn edit_named(
    config: &mut J,
    agent: &Agent,
    project: &str,
    cmd: &str,
    enabled: bool,
    event: HookEvent,
) -> Result<(), Error> {
    let mine = |h: &J| {
        h.get("command")
            .and_then(J::as_str)
            .is_some_and(|c| ours(c, project, event))
    };
    let name = format!("precept-{project}");
    let key = event.key();
    let J::Obj(entries) = config else {
        return Err(Error::InvalidRequest);
    };
    for (_, hook) in entries.iter_mut() {
        let J::Obj(events) = hook else {
            continue;
        };
        let Some((_, J::Arr(items))) = events.iter_mut().find(|(k, _)| k == key) else {
            continue;
        };
        let before = items.len();
        let mut touched = false;
        items.retain(|i| !mine(i));
        for i in items.iter_mut() {
            if let J::Obj(fields) = i
                && let Some((_, J::Arr(hs))) = fields.iter_mut().find(|(k, _)| k == "hooks")
            {
                let n = hs.len();
                hs.retain(|h| !mine(h));
                touched |= hs.len() != n;
            }
        }
        if touched {
            items.retain(|i| !matches!(i.get("hooks"), Some(J::Arr(hs)) if hs.is_empty()));
        }
        if (touched || items.len() != before) && items.is_empty() {
            events.retain(|(k, _)| k != key);
        }
    }
    entries.retain(|(_, hook)| !matches!(hook, J::Obj(events) if events.is_empty()));
    if enabled {
        let handler = J::Obj(vec![
            ("type".into(), J::str("command")),
            ("command".into(), J::str(cmd)),
            ("timeout".into(), J::Num(10.into())),
        ]);
        let item = match event.matcher(agent) {
            Some(m) => J::Obj(vec![
                ("matcher".into(), J::str(m)),
                ("hooks".into(), J::Arr(vec![handler])),
            ]),
            None => handler,
        };
        let entry = config
            .entry(&name, J::Obj(vec![]))
            .ok_or(Error::InvalidRequest)?;
        if !matches!(entry, J::Obj(_)) {
            return Err(Error::InvalidRequest);
        }
        let items = entry
            .entry(key, J::Arr(vec![]))
            .ok_or(Error::InvalidRequest)?;
        let J::Arr(list) = items else {
            return Err(Error::InvalidRequest);
        };
        list.push(item);
    }
    Ok(())
}

/// Claude Code's grouped `hooks.<Event>` shape: groups of handlers (a tool
/// event's group names its matcher).
fn edit_grouped(
    config: &mut J,
    agent: &Agent,
    project: &str,
    cmd: &str,
    enabled: bool,
    event: HookEvent,
) -> Result<(), Error> {
    let hooks = config
        .entry("hooks", J::Obj(vec![]))
        .ok_or(Error::InvalidRequest)?;
    if !matches!(hooks, J::Obj(_)) {
        return Err(Error::InvalidRequest);
    }
    let start = hooks
        .entry(event.key(), J::Arr(vec![]))
        .ok_or(Error::InvalidRequest)?;
    let J::Arr(groups) = start else {
        return Err(Error::InvalidRequest);
    };
    // Drop this project's Precept handlers (any version), then empty groups.
    for g in groups.iter_mut() {
        if let J::Obj(fields) = g
            && let Some((_, J::Arr(hs))) = fields.iter_mut().find(|(k, _)| k == "hooks")
        {
            hs.retain(|h| {
                !h.get("command")
                    .and_then(J::as_str)
                    .is_some_and(|c| ours(c, project, event))
            });
        }
    }
    groups.retain(|g| !matches!(g.get("hooks"), Some(J::Arr(hs)) if hs.is_empty()));
    if enabled {
        let mut group = vec![];
        if let Some(m) = event.matcher(agent) {
            group.push(("matcher".into(), J::str(m)));
        }
        group.push((
            "hooks".into(),
            J::Arr(vec![J::Obj(vec![
                ("type".into(), J::str("command")),
                ("command".into(), J::str(cmd)),
                ("timeout".into(), J::Num(10.into())),
            ])]),
        ));
        groups.push(J::Obj(group));
    }
    if groups.is_empty() {
        hooks.remove(event.key());
    }
    Ok(())
}
