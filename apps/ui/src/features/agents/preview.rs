//! A matrix switch prepares one change. Only a current, explicitly accepted
//! preview can invoke the existing digest-bound Operator request.
use super::*;
use precept_ui_core::mcp::{HookState, McpEntry};

#[derive(Clone, PartialEq, Eq)]
enum Entry {
    Hook(&'static str, HookState),
    Mcp(McpEntry),
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Change {
    epoch: u64,
    project: Option<String>,
    label: String,
    enabled: bool,
    vendor: &'static str,
    entry: Entry,
}
pub(super) type Pending = Signal<Option<Change>>;

impl Change {
    pub(super) fn prepare(
        m: &Model,
        agent: &'static Agent,
        event: Option<&'static str>,
        label: Msg,
        enabled: bool,
    ) -> Option<Self> {
        let vendor = agent.name;
        let entry = match event {
            Some(event) => Entry::Hook(event, m.agents.hooks.as_ref()?.of(vendor, event)?.clone()),
            None => Entry::Mcp(m.agents.mcp.as_ref()?.get(vendor)?.clone()),
        };
        let change = Self {
            epoch: m.epoch,
            project: m.agents.project.clone(),
            label: m.word(label).replace("{name}", agent.label),
            enabled,
            vendor,
            entry,
        };
        change.current(m).then_some(change)
    }
    fn current(&self, m: &Model) -> bool {
        let a = &m.agents;
        m.live
            && m.epoch == self.epoch
            && m.selected_project == self.project
            && a.project == self.project
            && !a.refresh_busy
            && a.mcp_busy.is_none()
            && a.hook_busy.is_none()
            && match &self.entry {
                Entry::Hook(event, h) => {
                    self.project.is_some()
                        && !h.malformed
                        && h.installed != self.enabled
                        && a.hooks.as_ref().is_some_and(|list| {
                            list.available && list.of(self.vendor, event) == Some(h)
                        })
                }
                Entry::Mcp(e) => {
                    (!matches!(self.vendor, "qoder" | "qoder_cn") || self.project.is_some())
                        && !e.malformed
                        && !e.needs_project
                        && e.installed != self.enabled
                        && a.mcp
                            .as_ref()
                            .is_some_and(|list| list.available && list.get(self.vendor) == Some(e))
                }
            }
    }
    fn details(&self, m: &Model) -> String {
        let scope = if matches!(self.entry, Entry::Mcp(_))
            && !matches!(self.vendor, "qoder" | "qoder_cn")
        {
            m.word(Msg::UserMcp).to_owned()
        } else {
            self.project
                .as_deref()
                .map(|p| m.display_name(p))
                .unwrap_or_default()
        };
        let mut lines = vec![self.label.clone(), scope];
        match &self.entry {
            Entry::Hook(_, h) => {
                lines.push(h.file.clone());
                if self.enabled {
                    lines.push(h.command.clone());
                } else if let Some(command) = &h.installed_command {
                    lines.push(command.clone());
                }
            }
            Entry::Mcp(e) => {
                lines.extend([e.file.clone(), e.server.clone()]);
                lines.extend(e.cwd.clone());
                if self.enabled {
                    for user in e.legacy_users.values().filter(|u| u.installed) {
                        lines.push(format!("{} · {}", m.word(Msg::RemoveConfirm), user.file));
                    }
                }
            }
        }
        lines.join("\n")
    }
}

pub(super) fn dialog(model: Signal<Model>, pending: Pending) -> impl IntoElement {
    ui::dialog(model, "")
        .title_fn(move || {
            model
                .get()
                .word(if pending.get().is_some_and(|c| c.enabled) {
                    Msg::HarnessEnable
                } else {
                    Msg::HarnessRemove
                })
                .into()
        })
        .content_fn(move || {
            let Some(change) = pending.get() else {
                return ui::nothing();
            };
            let m = model.get();
            if !change.current(&m) {
                return ui::callout(model, m.word(Msg::HookChanged))
                    .tone(ui::CalloutTone::Warning)
                    .into_element();
            }
            text(change.details(&m))
                .text_size(scale::text::sized(scale::text::BODY))
                .into_element()
        })
        .action_ids("agents.preview.cancel", "agents.preview.apply")
        .cancel_fn(word(model, Msg::Cancel))
        .confirm_fn(word(model, Msg::HarnessApply))
        .open(move || pending.get().is_some())
        .confirm_disabled(move || pending.get().is_none_or(|c| !c.current(&model.get())))
        .on_cancel(move || pending.set(None))
        .on_confirm(move || {
            let Some(change) = pending.get_untracked() else {
                return;
            };
            pending.set(None);
            if !change.current(&model.get_untracked()) {
                return;
            }
            match change.entry {
                Entry::Hook(event, _) => {
                    state::apply_hook(model, change.vendor, event, change.enabled)
                }
                Entry::Mcp(_) => state::apply_mcp(model, change.vendor, change.enabled),
            }
        })
}

#[test]
fn preview_requires_the_same_project_epoch_and_entry_digest() {
    let mut m = Model::fixture();
    m.live = true;
    m.select(0);
    m.agents.project = m.selected_project.clone();
    m.agents.mcp = Some(McpEntries {
        available: true,
        clients: vec![McpEntry {
            client: "claude".into(),
            installed: true,
            ..Default::default()
        }],
    });
    let change = Change::prepare(
        &m,
        precept_ui_core::agents::agent("claude").unwrap(),
        None,
        Msg::McpSpoken,
        false,
    )
    .unwrap();
    m.selected_project = None;
    assert!(!change.current(&m));
    m.selected_project = m.agents.project.clone();
    m.epoch += 1;
    assert!(!change.current(&m));
    m.epoch -= 1;
    assert!(change.current(&m));
    m.agents.mcp.as_mut().unwrap().clients[0].sha256 = Some("changed".into());
    assert!(!change.current(&m));
}

#[test]
fn user_mcp_preview_without_selection_excludes_project_clients_and_expires_on_select() {
    let mut m = Model::fixture();
    m.live = true;
    m.selected_project = None;
    m.agents.project = None;
    m.agents.mcp = Some(McpEntries {
        available: true,
        clients: ["codex", "qoder", "qoder_cn"]
            .into_iter()
            .map(|client| McpEntry {
                client: client.into(),
                ..Default::default()
            })
            .collect(),
    });
    let prepare = |name| {
        Change::prepare(
            &m,
            precept_ui_core::agents::agent(name).unwrap(),
            None,
            Msg::McpSpoken,
            true,
        )
    };
    assert!(prepare("qoder").is_none());
    assert!(prepare("qoder_cn").is_none());
    let change = prepare("codex").unwrap();
    assert!(change.details(&m).contains(m.word(Msg::UserMcp)));
    m.select(0);
    assert!(!change.current(&m));
}
