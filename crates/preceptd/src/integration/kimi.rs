//! Kimi Code's TOML hook configuration: an array of `[[hooks]]` tables with
//! `event`, `matcher` and `command`. Precept's tables are found by parsing and
//! cut out as text, so the user's other tables and comments stay verbatim.
use super::hooks::{HookEvent, ours};
use precept_core::agents::Agent;
use precept_ipc::Error;

/// Every command of `event` hooks, or `None` for text that is not TOML.
pub(super) fn commands(text: &str, event: HookEvent) -> Option<Vec<String>> {
    if text.trim().is_empty() {
        return Some(vec![]);
    }
    let config = toml::from_str::<toml::Table>(text).ok()?;
    let Some(hooks) = config.get("hooks") else {
        return Some(vec![]);
    };
    let hooks = hooks.as_array()?;
    let mut out = Vec::new();
    for hook in hooks {
        let hook = hook.as_table()?;
        if hook.get("event").and_then(toml::Value::as_str) != Some(event.key()) {
            continue;
        }
        if let Some(command) = hook.get("command") {
            out.push(command.as_str()?.to_owned());
        }
    }
    Some(out)
}

fn hooks_header(line: &str) -> bool {
    line.trim()
        .strip_prefix("[[")
        .and_then(|line| line.strip_suffix("]]"))
        .is_some_and(|name| {
            name.chars()
                .filter(|c| !c.is_whitespace())
                .eq("hooks".chars())
        })
}

fn block_command(block: &str, event: HookEvent) -> Result<Option<String>, Error> {
    let config = toml::from_str::<toml::Table>(block).map_err(|_| Error::InvalidRequest)?;
    let entry = config
        .get("hooks")
        .and_then(toml::Value::as_array)
        .and_then(|entries| entries.last())
        .and_then(toml::Value::as_table)
        .ok_or(Error::InvalidRequest)?;
    if entry.get("event").and_then(toml::Value::as_str) != Some(event.key()) {
        return Ok(None);
    }
    entry
        .get("command")
        .map(|command| {
            command
                .as_str()
                .map(str::to_owned)
                .ok_or(Error::InvalidRequest)
        })
        .transpose()
}

/// `current` with `project`'s `[[hooks]]` table of `event` removed (any
/// version) and, when `enabled`, the new one appended.
pub(super) fn edit(
    agent: &Agent,
    current: &str,
    project: &str,
    command: &str,
    enabled: bool,
    event: HookEvent,
) -> Result<String, Error> {
    commands(current, event).ok_or(Error::InvalidRequest)?;
    let lines: Vec<&str> = current.lines().collect();
    let mut out = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        if !hooks_header(lines[index]) {
            out.push(lines[index]);
            index += 1;
            continue;
        }
        let start = index;
        index += 1;
        while index < lines.len() && !lines[index].trim_start().starts_with('[') {
            index += 1;
        }
        // Comments and blank lines before the next table belong to it, not
        // to this one: a removed table gives them back.
        let mut own = index;
        while own > start + 1 && {
            let line = lines[own - 1].trim_start();
            line.is_empty() || line.starts_with('#')
        } {
            own -= 1;
        }
        let block = lines[start..own].join("\n");
        let remove =
            block_command(&block, event)?.is_some_and(|installed| ours(&installed, project, event));
        if remove {
            out.extend(&lines[own..index]);
        } else {
            out.extend(&lines[start..index]);
        }
    }

    if enabled {
        while out.last().is_some_and(|line| line.trim().is_empty()) {
            out.pop();
        }
    }
    let mut next = out.join("\n");
    if enabled {
        if !next.is_empty() {
            next.push_str("\n\n");
        }
        let quote = |value: &str| toml::Value::String(value.to_owned()).to_string();
        next.push_str(&format!("[[hooks]]\nevent = {}\n", quote(event.key())));
        if let Some(matcher) = event.matcher(agent) {
            next.push_str(&format!("matcher = {}\n", quote(matcher)));
        }
        next.push_str(&format!("command = {}\ntimeout = 10\n", quote(command)));
    } else if current.ends_with('\n') && !next.is_empty() {
        next.push('\n');
    }

    let mine = commands(&next, event)
        .ok_or(Error::InvalidRequest)?
        .into_iter()
        .filter(|installed| ours(installed, project, event))
        .collect::<Vec<_>>();
    if (enabled && (mine.len() != 1 || mine[0] != command)) || (!enabled && !mine.is_empty()) {
        return Err(Error::InvalidRequest);
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::super::{HookLaunch, command, config_file, hook_apply, hook_refresh, hook_status};
    use super::*;
    use precept_core::{agents::named, pointer};
    use std::fs;

    fn launch() -> HookLaunch {
        HookLaunch {
            hook: "/usr/bin/precept-hook".into(),
            runtime_dir: "/run/precept".into(),
            endpoint: "/run/precept/control.sock".into(),
            capability: "/run/precept/agent-alpha.cap".into(),
            root: "/work/alpha".into(),
        }
    }

    #[test]
    fn toml_hooks_preserve_other_configuration_and_refresh_one_entry() {
        let temp = precept_test_support::tempdir().unwrap();
        let home = temp.path();
        let file = config_file(home, named("kimi"));
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let theirs = r#"default_model = "keep/model"

# The user's existing hook stays verbatim.
[[hooks]]
event = "SessionStart"
command = "echo other"
timeout = 5

[providers."managed:kimi-code"]
type = "kimi"
"#;
        fs::write(&file, theirs).unwrap();
        let start = command(&launch(), named("kimi"), "alpha", HookEvent::SessionStart);
        let gate = command(&launch(), named("kimi"), "alpha", HookEvent::PreTool);
        assert!(start.contains("--vendor kimi"));
        let status = hook_status(
            home,
            named("kimi"),
            "alpha",
            &start,
            HookEvent::SessionStart,
        )
        .unwrap();
        assert_eq!(status["file"], "~/.kimi-code/config.toml");
        assert_eq!(status["installed"], false);
        assert_eq!(status["malformed"], false);

        let on = hook_apply(
            home,
            named("kimi"),
            "alpha",
            &start,
            true,
            status["sha256"].as_str(),
            HookEvent::SessionStart,
        )
        .unwrap();
        assert_eq!(on["action"], "added");
        assert_eq!(on["current"], true);
        let gated = hook_apply(
            home,
            named("kimi"),
            "alpha",
            &gate,
            true,
            on["sha256"].as_str(),
            HookEvent::PreTool,
        )
        .unwrap();
        assert_eq!(gated["current"], true);
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("# The user's existing hook stays verbatim."));
        assert!(text.contains("command = \"echo other\""));
        assert!(text.contains("[providers.\"managed:kimi-code\"]"));
        assert!(text.contains("matcher = \"Bash|Write|Edit|MultiEdit|NotebookEdit\""));
        let parsed = toml::from_str::<toml::Table>(&text).unwrap();
        assert_eq!(parsed["default_model"].as_str(), Some("keep/model"));
        assert_eq!(parsed["hooks"].as_array().unwrap().len(), 3);

        let stale = gate.replace("/usr/bin/precept-hook", "/old/precept-hook");
        let stale_text = text.replace(&gate, &stale);
        fs::write(&file, &stale_text).unwrap();
        let refreshed = hook_refresh(
            home,
            named("kimi"),
            &[("alpha".into(), HookEvent::PreTool, gate.clone())],
            Some(&pointer::digest(stale_text.as_bytes())),
            None,
        )
        .unwrap();
        assert_eq!(refreshed.0, 1);
        let current = hook_status(home, named("kimi"), "alpha", &gate, HookEvent::PreTool).unwrap();
        assert_eq!(current["current"], true);

        let off = hook_apply(
            home,
            named("kimi"),
            "alpha",
            &start,
            false,
            refreshed.1.as_deref(),
            HookEvent::SessionStart,
        )
        .unwrap();
        assert_eq!(off["installed"], false);
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("echo other"));
        assert!(text.contains("--event pre-tool"));
        assert!(file.with_file_name("config.toml.precept.bak").exists());
    }

    #[test]
    fn removing_a_table_keeps_the_next_sections_comments() {
        let temp = precept_test_support::tempdir().unwrap();
        let home = temp.path();
        let kimi = named("kimi");
        let file = config_file(home, kimi);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let start = command(&launch(), kimi, "alpha", HookEvent::SessionStart);
        let added = hook_apply(
            home,
            kimi,
            "alpha",
            &start,
            true,
            None,
            HookEvent::SessionStart,
        )
        .unwrap();
        let mut text = fs::read_to_string(&file).unwrap();
        text.push_str(
            "\n# The providers below are the user's.\n[providers.local]\ntype = \"kimi\"\n",
        );
        fs::write(&file, &text).unwrap();
        let digest = pointer::digest(text.as_bytes());
        assert_ne!(added["sha256"].as_str(), Some(digest.as_str()));
        hook_apply(
            home,
            kimi,
            "alpha",
            &start,
            false,
            Some(&digest),
            HookEvent::SessionStart,
        )
        .unwrap();
        let after = fs::read_to_string(&file).unwrap();
        assert!(!after.contains("precept-hook"));
        assert!(after.contains("# The providers below are the user's.\n[providers.local]"));
    }

    #[test]
    fn malformed_toml_and_stale_previews_never_write() {
        let temp = precept_test_support::tempdir().unwrap();
        let home = temp.path();
        let file = config_file(home, named("kimi"));
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "[[hooks").unwrap();
        let command = command(&launch(), named("kimi"), "alpha", HookEvent::SessionStart);
        let status = hook_status(
            home,
            named("kimi"),
            "alpha",
            &command,
            HookEvent::SessionStart,
        )
        .unwrap();
        assert_eq!(status["malformed"], true);
        assert_eq!(
            hook_apply(
                home,
                named("kimi"),
                "alpha",
                &command,
                true,
                status["sha256"].as_str(),
                HookEvent::SessionStart,
            ),
            Err(Error::InvalidRequest)
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), "[[hooks");
        fs::write(&file, "").unwrap();
        assert_eq!(
            hook_apply(
                home,
                named("kimi"),
                "alpha",
                &command,
                true,
                None,
                HookEvent::SessionStart,
            ),
            Err(Error::Conflict)
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), "");
    }
}
