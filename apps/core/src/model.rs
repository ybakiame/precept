use super::*;

impl Model {
    pub fn loading() -> Self {
        Self {
            operator: Default::default(),
            epoch: 0,
            refresh_epoch: 0,
            context_refresh_due: false,
            connection_epoch: 0,
            profile_epoch: 0,
            profile_read_epoch: 0,
            connection: Default::default(),
            connection_draft: Default::default(),
            connection_invalid: false,
            settings: false,
            setup_open: false,
            setup_tab: SetupTab::Connection,
            onboarding_open: false,
            onboarding_step: OnboardingStep::Connection,
            launch_guide_dismissed: false,
            launch_guide_eligible: false,
            launch_guide_auto_decided: false,
            sync_open: false,
            sync: Default::default(),
            agents_page: false,
            project_access_page: false,
            global_rules_tab: Default::default(),
            settings_tab: Default::default(),
            rules_scope_filter: Default::default(),
            sessions_page: false,
            memory_page: false,
            assess_page: false,
            assess: Default::default(),
            resolution: Default::default(),
            memory: Default::default(),
            sessions: Default::default(),
            agents: Default::default(),
            daemon_settings: Default::default(),
            distributions: None,
            distribution_notes: BTreeMap::new(),
            probe: Probe::Idle,
            probe_epoch: 0,
            probe_duration_ms: None,
            project_add: Default::default(),
            project_remove: None,
            project_edit: None,
            profile_info: Default::default(),
            upgrade_status: None,
            upgrade_summary_open: false,
            upgrade_summary_dismissed: None,
            upgrade_failure_dismissed: false,
            upgrade_retrying: false,
            update_export: None,
            update_export_picked: Vec::new(),
            update_export_open: false,
            update_export_busy: false,
            update_export_error: None,
            update_export_read: 0,
            update_export_dismissed: None,
            review_count: None,
            review_count_personal: None,
            review_count_project: None,
            keymap: Default::default(),
            shortcuts_open: false,
            shortcut_recording: None,
            save_failure: None,
            theme: Default::default(),
            follow_style: true,
            visual_style: Default::default(),
            color_mode: appearance::ColorMode::System,
            locale: Default::default(),
            system_language: true,
            last_duration_ms: None,
            project_names: Vec::new(),
            last_read_ms: None,
            section: Section::Dashboard,
            high_contrast: false,
            custom_theme: Default::default(),
            material: Default::default(),
            opacity: appearance::opacity::DEFAULT,
            text_size: appearance::text_size::DEFAULT,
            sidebar_collapsed: false,
            palette_open: false,
            palette_query: String::new(),
            palette_index: 0,
            selected_preference: None,
            selected_rule: None,
            selected_builtin: None,
            rules_builtin_open: false,
            rules_state_filter: Default::default(),
            builtin_busy: false,
            builtin_error: None,
            builtin_recommend_preview: Vec::new(),
            rule_document: Default::default(),
            rule_lint: Default::default(),
            detail_page: 0,
            copied: false,
            data: None,
            phase: Phase::Loading,
            selected: 0,
            dark: false,
            detail_focus: false,
            filter: String::new(),
            tag_filter: Vec::new(),
            rules_tags_open: false,
            tag_colors: BTreeMap::new(),
            tag_colors_open: false,
            live: false,
            page: 0,
            permission_denied: false,
            read_failure: None,
            wsl_link: None,
            selected_project: None,
        }
    }
    pub fn fixture() -> Self {
        let mut m = Self::loading();
        m.receive(Ok(Snapshot::fixture()));
        m
    }
    pub fn target_label(&self) -> &'static str {
        self.word(match self.connection.target {
            connection::Target::Synthetic => i18n::Msg::SyntheticTarget,
            connection::Target::Local => i18n::Msg::LocalTarget,
            connection::Target::Wsl => i18n::Msg::WslTarget,
        })
    }
    pub fn follow_style_palette(&mut self) {
        self.follow_style = true;
        self.theme = appearance::ThemeId::Graphite;
    }
    pub fn select_theme(&mut self, theme: appearance::ThemeId) {
        self.follow_style = false;
        self.theme = theme;
    }
    pub fn word(&self, key: i18n::Msg) -> &'static str {
        i18n::tr(self.locale, key)
    }
    /// The chosen theme's colors in `dark` or light, with contrast applied.
    pub fn colors(&self, dark: bool) -> appearance::Colors {
        if self.follow_style && !self.high_contrast {
            return nsh_ui_palette::operator::recommended(self.visual_style, dark);
        }
        self.theme
            .colors(&self.custom_theme, dark, self.high_contrast)
    }
    /// The backdrop the platform can show in this appearance.
    pub fn effective_material(&self, supported: bool) -> appearance::Material {
        if supported && !self.high_contrast {
            self.material
        } else {
            appearance::Material::Solid
        }
    }
    /// Starts a discovery check (or the explicit daemon start) for the current
    /// draft; returns the epoch its result must carry.
    pub fn begin_probe(&mut self, starting: bool) -> u64 {
        self.probe_epoch = self.probe_epoch.wrapping_add(1);
        self.probe_duration_ms = None;
        self.probe = if starting {
            Probe::Starting
        } else {
            Probe::Checking
        };
        self.probe_epoch
    }
    /// Records the observed round-trip duration for a probe epoch.
    pub fn record_probe_duration(&mut self, epoch: u64, duration_ms: u64) {
        if epoch == self.probe_epoch {
            self.probe_duration_ms = Some(duration_ms);
        }
    }
    /// Whether the last check found a running daemon for the connection in
    /// use: a start just made it reachable, so the app may connect. This
    /// computer has one daemon, so any local draft is the local connection in
    /// use; a WSL draft must be exactly the connection in use.
    pub fn started_connection_in_use(&self) -> bool {
        let same = match self.connection.target {
            connection::Target::Local => self.connection_draft.target == connection::Target::Local,
            _ => self.connection_draft == self.connection,
        };
        self.live
            && same
            && matches!(
                &self.probe,
                Probe::Found(d) if matches!(d.daemon, connection::DaemonStatus::Ready { .. })
            )
    }
    /// A discovery result. Ignored if a newer check started since; a valid
    /// report fills the draft's coordinates for its target.
    pub fn finish_probe(
        &mut self,
        epoch: u64,
        result: Result<connection::Discovery, &'static str>,
    ) {
        if epoch != self.probe_epoch {
            return;
        }
        let wsl = self.connection_draft.target == connection::Target::Wsl;
        let distribution = self.connection_draft.distribution.clone();
        self.probe = match result {
            Ok(d) if d.validate(wsl) => {
                if wsl {
                    d.fill_wsl(&mut self.connection_draft, &distribution);
                    if !distribution.is_empty() {
                        let note = if d.unit_installed {
                            DistributionNote::Daemon(d.release.clone())
                        } else {
                            DistributionNote::NoDaemon
                        };
                        self.distribution_notes.insert(distribution, note);
                    }
                } else {
                    d.fill_local(&mut self.connection_draft);
                }
                self.connection_invalid = false;
                Probe::Found(d)
            }
            Ok(_) => Probe::Failed(connection::discovery_status::INVALID_REPORT),
            Err(e) => {
                if wsl
                    && !distribution.is_empty()
                    && matches!(
                        e,
                        connection::discovery_status::NO_UNIT
                            | connection::discovery_status::NO_EXECUTABLE
                            | connection::wsl_status::HELPER_MISSING
                    )
                {
                    self.distribution_notes
                        .insert(distribution, DistributionNote::NoDaemon);
                }
                Probe::Failed(e)
            }
        };
    }
    /// Selecting another target or distribution forgets the previous check.
    pub fn select_target(&mut self, target: connection::Target, distribution: Option<&str>) {
        self.connection_draft.target = target;
        if let Some(d) = distribution {
            self.connection_draft.distribution = d.into();
        }
        self.connection_invalid = false;
        self.probe_epoch = self.probe_epoch.wrapping_add(1);
        self.probe = Probe::Idle;
        self.probe_duration_ms = None;
    }
    /// A target transition invalidates pending reads, scope, evidence and timestamps together.
    pub fn apply_connection(&mut self) -> bool {
        if !self.connection_draft.validate() {
            self.connection_invalid = true;
            return false;
        }
        self.epoch = self.epoch.checked_add(1).expect("request epoch exhausted");
        self.connection_epoch = self
            .connection_epoch
            .checked_add(1)
            .expect("connection epoch exhausted");
        self.profile_epoch = self
            .profile_epoch
            .checked_add(1)
            .expect("Profile epoch exhausted");
        self.profile_read_epoch = self
            .profile_read_epoch
            .checked_add(1)
            .expect("Profile read epoch exhausted");
        self.operator.invalidate();
        self.sync.clear();
        self.agents.levels_key = None;
        self.agents.integrations_key = None;
        self.agents.activity_key = None;
        self.agents.refresh = None;
        self.agents.hook_busy = None;
        self.agents.mcp_busy = None;
        self.agents.next_hooks_read();
        self.agents.next_mcp_read();
        self.daemon_settings = Default::default();
        self.sessions.loaded_key = None;
        self.sessions.history.clear();
        self.memory.loaded_key = None;
        self.assess.loaded_key = None;
        self.resolution.loaded_key = None;
        self.profile_info = Default::default();
        self.upgrade_status = None;
        self.upgrade_summary_open = false;
        self.upgrade_failure_dismissed = false;
        self.upgrade_retrying = false;
        self.update_export = None;
        self.update_export_picked.clear();
        self.update_export_open = false;
        self.update_export_busy = false;
        self.update_export_error = None;
        self.update_export_read = self.update_export_read.wrapping_add(1);
        self.builtin_busy = false;
        self.builtin_error = None;
        self.builtin_recommend_preview.clear();
        self.project_add.profile_selected = None;
        // Connecting again to the connection in use keeps the chosen project:
        // only another target or daemon starts from its first project.
        let same = self.live && self.connection == self.connection_draft;
        self.connection = self.connection_draft.clone();
        self.connection_invalid = false;
        self.live = self.connection.target != connection::Target::Synthetic;
        self.data = None;
        self.project_names.clear();
        if !same {
            self.selected_project = None;
        }
        self.selected = 0;
        self.filter.clear();
        self.page = 0;
        self.detail_page = 0;
        self.selected_preference = None;
        self.selected_rule = None;
        self.rule_lint.invalidate();
        self.memory.selected.clear();
        self.memory.delete_batch_open = false;
        self.palette_open = false;
        self.rule_document.close();
        self.copied = false;
        self.last_read_ms = None;
        self.last_duration_ms = None;
        self.permission_denied = false;
        self.phase = Phase::Loading;
        true
    }
    /// Invalidating a request also invalidates every older in-flight completion.
    pub fn begin_read(&mut self) -> Result<ReadRequest, &'static str> {
        self.epoch = self.epoch.checked_add(1).expect("request epoch exhausted");
        self.context_refresh_due = false;
        self.operator.invalidate();
        self.data = None;
        self.selected_preference = None;
        self.selected_rule = None;
        self.rule_lint.invalidate();
        self.memory.selected.clear();
        self.memory.delete_batch_open = false;
        self.palette_open = false;
        self.rule_document.close();
        self.copied = false;
        self.permission_denied = false;
        self.read_failure = None;
        self.phase = Phase::Loading;
        Ok(ReadRequest {
            epoch: self.epoch,
            project: self.selected_project.clone(),
        })
    }
    /// A quiet re-read of the effective context after a confirmed write: the
    /// current read's project and task, without the reset a full read does
    /// (Review keeps its exact record, an open editor stays open). None while
    /// nothing has been read or while Review has a request in flight (it
    /// stays due); a full read started since wins.
    pub fn begin_context_refresh(&mut self) -> Option<(u64, ReadRequest)> {
        if self.phase != Phase::Ready || self.data.is_none() {
            self.context_refresh_due = false;
            return None;
        }
        if self.operator.busy {
            self.context_refresh_due = true;
            return None;
        }
        self.context_refresh_due = false;
        self.refresh_epoch = self.refresh_epoch.checked_add(1)?;
        Some((
            self.refresh_epoch,
            ReadRequest {
                epoch: self.epoch,
                project: self.selected_project.clone(),
            },
        ))
    }
    /// Takes a quiet refresh's snapshot when it is still the latest one and
    /// serves the same projects; anything else leaves the shown data as it is.
    pub fn complete_context_refresh(
        &mut self,
        refresh: u64,
        request: &ReadRequest,
        result: Result<Snapshot, &'static str>,
    ) -> bool {
        if refresh != self.refresh_epoch
            || request.epoch != self.epoch
            || request.project != self.selected_project
            || self.phase != Phase::Ready
        {
            return false;
        }
        // Review started a request meanwhile: keep its snapshot, retry later.
        if self.operator.busy {
            self.context_refresh_due = true;
            return false;
        }
        let Ok(snapshot) = result else { return false };
        if snapshot.validate().is_err()
            || snapshot
                .projects
                .iter()
                .map(|p| &p.name)
                .ne(self.project_names.iter())
        {
            return false;
        }
        // A full read clears this too: it reads everything again.
        let rows = |m: &Self| m.matching_preferences().count();
        let before = rows(self);
        self.data = Some(Arc::new(snapshot));
        if rows(self) != before {
            self.selected_preference = None;
        }
        true
    }
    pub fn complete_read(
        &mut self,
        request: &ReadRequest,
        result: Result<Snapshot, &'static str>,
        now_ms: u64,
    ) -> bool {
        if request.epoch != self.epoch || request.project != self.selected_project {
            return false;
        }
        let result = result.and_then(|snapshot| {
            snapshot.validate()?;
            if let Some(name) = &request.project
                && !snapshot.projects.iter().any(|p| &p.name == name)
            {
                return Err("Permission denied");
            }
            Ok(snapshot)
        });
        self.receive(result);
        if matches!(self.phase, Phase::Ready | Phase::Empty) {
            if let Some(name) = &request.project
                && let Some(index) = self.project_names.iter().position(|p| p == name)
            {
                self.select(index);
            }
            // Bind the initially chosen allowlisted project for later reads;
            // a daemon list reordering must not silently move an exact task lookup.
            if self.phase == Phase::Ready && request.project.is_none() {
                self.select(self.selected);
            }
            if self.live {
                self.last_read_ms = Some(now_ms);
            }
            self.decide_launch_guide();
        }
        true
    }
    pub fn receive(&mut self, result: Result<Snapshot, &'static str>) {
        self.permission_denied = result.as_ref().is_err_and(|e| *e == "Permission denied");
        self.read_failure = result.as_ref().err().copied();
        if result.is_ok() {
            self.wsl_link = None;
        }
        match result {
            Ok(s) if s.validate().is_ok() => {
                self.project_names = s.projects.iter().map(|p| p.name.clone()).collect();
                self.selected = self.selected.min(s.projects.len().saturating_sub(1));
                self.phase = if s.projects.is_empty() {
                    Phase::Empty
                } else {
                    Phase::Ready
                };
                let upgrade = s.health.upgrade.clone();
                self.data = Some(Arc::new(s));
                self.page = 0;
                if upgrade.is_some() {
                    self.sync_upgrade_status(upgrade);
                }
            }
            _ => {
                self.data = None;
                self.project_names.clear();
                self.phase = Phase::Unavailable;
            }
        }
    }
    /// Whether a 0.6 -> 0.7 Profile upgrade is currently running on the daemon.
    pub fn upgrade_in_progress(&self) -> bool {
        matches!(
            self.upgrade_status,
            Some(operator::UpgradeStatus::Upgrading { .. })
        )
    }

    /// Whether the daemon reported a failed 0.6 upgrade that still blocks normal navigation.
    pub fn upgrade_failed_blocking(&self) -> bool {
        !self.upgrade_failure_dismissed
            && matches!(
                self.upgrade_status,
                Some(operator::UpgradeStatus::Failed { .. })
            )
    }

    /// The completed 0.6 upgrade summary, if the daemon has one for this Profile.
    pub fn upgrade_summary(&self) -> Option<&operator::UpgradeSummary> {
        match self.upgrade_status.as_ref()? {
            operator::UpgradeStatus::Completed { summary } => Some(summary),
            _ => None,
        }
    }

    /// Dismisses the one-time upgrade summary and records its stamp so it does not auto-open again.
    pub fn dismiss_upgrade_summary(&mut self) {
        self.upgrade_summary_open = false;
        if let Some(summary) = self.upgrade_summary() {
            self.upgrade_summary_dismissed = Some(summary.completed_at.clone());
        }
        self.decide_launch_guide();
    }

    /// Pending older-version pre-update export that should currently be offered.
    pub fn update_export_offer(&self) -> Option<&precept_core::operator::export::PendingExport> {
        if !self.live
            || !self.profile_info.as_ref().is_some_and(|i| i.selected)
            || self.upgrade_in_progress()
            || self.upgrade_failed_blocking()
        {
            return None;
        }
        let export = self.update_export.as_ref()?;
        if export.importable_count() == 0
            || self.update_export_dismissed.as_deref() == Some(export.file.as_str())
        {
            return None;
        }
        Some(export)
    }

    /// Stores the latest `profile.export.pending` result and picks all non-existing rules.
    pub fn set_pending_export(
        &mut self,
        pending: Option<precept_core::operator::export::PendingExport>,
    ) {
        self.update_export_picked = pending
            .as_ref()
            .map(|export| {
                export
                    .rules
                    .iter()
                    .filter(|r| !r.exists)
                    .map(|r| r.file_index)
                    .collect()
            })
            .unwrap_or_default();
        self.update_export = pending;
        self.update_export_error = None;
        if self.update_export_offer().is_none() {
            self.update_export_open = false;
        }
    }

    /// Dismisses or finishes the pending pre-update export offer and records its
    /// filename in Desktop settings so it is not offered again.
    pub fn dismiss_update_export(&mut self) {
        if let Some(export) = self.update_export.as_ref() {
            self.update_export_dismissed = Some(export.file.clone());
        }
        self.update_export_open = false;
        self.update_export_error = None;
        self.decide_launch_guide();
    }

    /// Toggles selection of one rule in the pre-update export import preview.
    pub fn toggle_update_export_rule(&mut self, file_index: usize) {
        match self.update_export_picked.binary_search(&file_index) {
            Ok(pos) => {
                self.update_export_picked.remove(pos);
            }
            Err(pos) => {
                self.update_export_picked.insert(pos, file_index);
            }
        }
        self.update_export_error = None;
    }

    /// Decides once whether to automatically open the launch guide after the
    /// first live project list loads (never flashing open before data arrives).
    pub fn decide_launch_guide(&mut self) {
        if !self.live
            || !self.launch_guide_eligible
            || self.launch_guide_auto_decided
            || !matches!(self.phase, Phase::Ready | Phase::Empty)
            || self.upgrade_in_progress()
            || self.upgrade_failed_blocking()
            || self.upgrade_summary_open
            || self.update_export_offer().is_some()
        {
            return;
        }
        self.launch_guide_auto_decided = true;
        let no_projects = self
            .data
            .as_ref()
            .is_some_and(|d| d.projects.is_empty() && d.directory.is_empty());
        if no_projects && !self.launch_guide_dismissed {
            self.onboarding_open = true;
            self.onboarding_step = OnboardingStep::Connection;
            self.setup_tab = SetupTab::Connection;
        }
    }

    /// Whether the Dashboard should show the prominent first-project card.
    pub fn shows_first_project_card(&self) -> bool {
        self.live
            && self.phase == Phase::Empty
            && self.profile_info.as_ref().is_some_and(|i| i.selected)
            && self
                .data
                .as_ref()
                .is_some_and(|d| d.projects.is_empty() && d.directory.is_empty())
    }

    /// Reconciles daemon-reported 0.6 startup upgrade status into Desktop UI state.
    pub fn sync_upgrade_status(&mut self, status: Option<operator::UpgradeStatus>) {
        match &status {
            Some(operator::UpgradeStatus::Upgrading { .. }) => {
                self.upgrade_failure_dismissed = false;
                self.upgrade_summary_open = false;
            }
            Some(operator::UpgradeStatus::Completed { summary }) => {
                self.upgrade_retrying = false;
                self.upgrade_failure_dismissed = false;
                if self.upgrade_summary_dismissed.as_deref() != Some(summary.completed_at.as_str())
                {
                    self.upgrade_summary_open = true;
                }
            }
            Some(operator::UpgradeStatus::Failed { .. }) => {
                let was_failed = matches!(
                    self.upgrade_status,
                    Some(operator::UpgradeStatus::Failed { .. })
                );
                if !was_failed || self.upgrade_retrying {
                    self.upgrade_failure_dismissed = false;
                }
                self.upgrade_retrying = false;
                self.upgrade_summary_open = false;
            }
            None => {
                self.upgrade_retrying = false;
                self.upgrade_summary_open = false;
                self.upgrade_failure_dismissed = false;
            }
        }
        self.upgrade_status = status;
    }

    /// A failure as the operator reads it: a known request or connection
    /// code in words; anything else (already worded) as it is.
    pub fn failure_words(&self, code: &str) -> String {
        use crate::connection::{discovery_status, wsl_status};
        let key = match code {
            "Unsupported" => Some(crate::i18n::Msg::RequestUnsupported),
            "Unavailable" => Some(crate::i18n::Msg::RequestUnavailable),
            "Unauthorized" => Some(crate::i18n::Msg::RequestUnauthorized),
            other => wsl_status::message(other).or_else(|| discovery_status::message(other)),
        };
        key.map_or_else(|| code.to_owned(), |k| self.word(k).to_owned())
    }
    /// How a project is shown: the operator's display name, else its name.
    pub fn display_name(&self, name: &str) -> String {
        self.data
            .as_ref()
            .and_then(|d| d.directory.iter().find(|e| e.name == name))
            .and_then(|e| e.label.clone())
            .unwrap_or_else(|| name.to_owned())
    }
    pub fn project(&self) -> Option<&Project> {
        if self.phase != Phase::Ready {
            return None;
        }
        self.data.as_ref()?.projects.get(self.selected)
    }
    pub fn select(&mut self, index: usize) {
        if let Some(name) = self.project_names.get(index).cloned() {
            self.operator.invalidate();
            self.selected = index;
            self.selected_project = Some(name);
            self.page = 0;
            self.selected_preference = None;
            self.selected_rule = None;
            self.selected_builtin = None;
            self.rule_lint.invalidate();
            self.memory.selected.clear();
            self.memory.delete_batch_open = false;
            self.rule_document.close();
            self.detail_page = 0;
        }
    }
    pub fn next(&mut self) {
        if !self.project_names.is_empty() {
            self.select((self.selected + 1) % self.project_names.len());
        }
    }
    /// The confirmed rows the Preferences page shows: every selected tag
    /// carried, and the filter text in the key, value, scope or a tag (a
    /// leading `#` matches tags only).
    pub fn rows(&self) -> Vec<&Preference> {
        self.matching_preferences().map(|(_, row)| row).collect()
    }

    /// Source indices and rows in display order, relative to this project snapshot.
    pub fn matching_preferences(&self) -> impl Iterator<Item = (usize, &Preference)> {
        let query = self.filter.trim().to_lowercase();
        let tags_only = query.starts_with('#');
        self.project()
            .into_iter()
            .flat_map(|p| p.context.preferences.iter().enumerate())
            .filter(move |(_, r)| {
                let needle = query.strip_prefix('#').unwrap_or(&query);
                self.rules_scope_filter.matches("profile", Some(&r.scope))
                    && self.tag_filter.iter().all(|t| r.tags.contains(t))
                    && (needle.is_empty()
                        || r.tags.iter().any(|t| t.contains(needle))
                        || (!tags_only
                            && [&r.key, &r.value, &r.scope]
                                .iter()
                                .any(|v| v.to_lowercase().contains(needle))))
            })
    }
    /// Every tag on the project's confirmed rows with how many carry it, most
    /// used first (ties by name): the Preferences page's tag filters.
    pub fn tag_counts(&self) -> Vec<(String, usize)> {
        let mut counts = BTreeMap::<String, usize>::new();
        for r in self.project().map_or(&[][..], |p| &p.context.preferences) {
            for t in &r.tags {
                *counts.entry(t.clone()).or_default() += 1;
            }
        }
        let mut counts: Vec<_> = counts.into_iter().collect();
        counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        counts
    }
    /// Narrows the Preferences page to `tag` too, or stops narrowing to it.
    pub fn toggle_tag(&mut self, tag: &str) {
        if let Some(at) = self.tag_filter.iter().position(|t| t == tag) {
            self.tag_filter.remove(at);
        } else {
            self.tag_filter.push(tag.to_owned());
            self.tag_filter.sort();
        }
        self.page = 0;
        self.selected_preference = None;
        self.selected_rule = None;
        self.detail_page = 0;
    }
    pub fn clear_tags(&mut self) {
        self.tag_filter.clear();
        self.page = 0;
        self.selected_preference = None;
        self.selected_rule = None;
        self.detail_page = 0;
    }
    /// Tags offered while a preference's tags are edited: the ones already in
    /// use here (most used first), then the starter set, without those chosen
    /// and narrowed to what `draft` starts with.
    pub fn tag_suggestions(&self, chosen: &[String], draft: &str) -> Vec<String> {
        let draft = precept_core::operator::normalize_tag(draft).unwrap_or_default();
        let mut seen = std::collections::BTreeSet::new();
        let operator = self
            .operator
            .page
            .iter()
            .flat_map(|p| &p.records)
            .chain(self.operator.queue.iter().flat_map(|q| &q.records))
            .flat_map(|r| r.tags.iter().cloned());
        self.tag_counts()
            .into_iter()
            .map(|(t, _)| t)
            .chain(operator)
            .chain(STARTER_TAGS.iter().map(|t| (*t).to_owned()))
            .filter(|t| !chosen.contains(t) && t.starts_with(&draft))
            .filter(|t| seen.insert(t.clone()))
            .take(8)
            .collect()
    }
    pub fn status(&self) -> String {
        if self.locale == i18n::Locale::ZhCn {
            return format!(
                "{} · {} · {}",
                self.source_label(),
                self.read_label(),
                self.read_time()
            );
        }
        let source = if self.live {
            "LIVE_READ_ONLY"
        } else {
            "OFFLINE_SYNTHETIC"
        };
        let history = self
            .last_read_ms
            .map(|t| {
                format!(
                    " · Last successful read {:02}:{:02}:{:02} UTC",
                    (t / 3_600_000) % 24,
                    (t / 60_000) % 60,
                    (t / 1000) % 60
                )
            })
            .unwrap_or_default();
        presentation::sanitize(
            &format!("{source} · {}{history}", self.connection_status()),
            512,
        )
    }
    /// For a WSL target: the live link problem, else the last read failure.
    pub fn wsl_reason(&self) -> Option<i18n::Msg> {
        if self.connection.target != connection::Target::Wsl {
            return None;
        }
        self.wsl_link
            .or(if self.phase == Phase::Unavailable {
                self.read_failure
            } else {
                None
            })
            .and_then(connection::wsl_status::message)
    }
    pub(super) fn connection_status(&self) -> String {
        match self.phase {
            Phase::Loading => "Loading — read-only query in progress".into(),
            Phase::Empty => "Empty — no projects yet".into(),
            Phase::Error => {
                "Error — invalid task ID; use 1–120 characters without control characters".into()
            }
            Phase::Unavailable => {
                if let Some(msg) = self.wsl_reason() {
                    format!("Unavailable — {}", self.word(msg))
                } else if self.permission_denied {
                    "Permission denied — check the private operator capability; reconnect manually"
                        .into()
                } else {
                    "Unavailable — local daemon refused access or could not be reached".into()
                }
            }
            Phase::Ready => match &self.data {
                Some(d) if d.health.ready => format!(
                    "{} · {} · schema {} · read-only",
                    if self.live {
                        "Last read succeeded (Reconnect refreshes)"
                    } else {
                        "Offline synthetic snapshot (captured health)"
                    },
                    d.health.service,
                    d.health.schema
                ),
                _ => "Not ready".into(),
            },
        }
    }
    pub fn set_filter(&mut self, value: &str) {
        self.filter = value
            .chars()
            .filter(|c| !c.is_control())
            .take(120)
            .collect();
        self.page = 0;
        self.selected_preference = None;
        self.selected_rule = None;
        self.detail_page = 0;
    }
    pub fn page_by(&mut self, delta: isize) {
        let last = self.matching_preferences().count().saturating_sub(1) / PAGE_SIZE;
        self.page = self.page.saturating_add_signed(delta).min(last);
        self.selected_preference = None;
        self.selected_rule = None;
        self.detail_page = 0;
    }
    pub fn page_label(&self) -> String {
        let count = self.matching_preferences().count();
        if self.locale == i18n::Locale::ZhCn {
            return format!(
                "{} 条已确认记录 · 第 {}/{} 页",
                count,
                self.page + 1,
                count.div_ceil(PAGE_SIZE).max(1)
            );
        }
        format!(
            "{} confirmed rows · page {}/{}",
            count,
            self.page + 1,
            count.div_ceil(PAGE_SIZE).max(1)
        )
    }
    pub fn cancel_read(&mut self) {
        self.rule_lint.invalidate();
        if self.phase == Phase::Loading {
            self.epoch += 1;
            self.phase = Phase::Unavailable;
            self.data = None;
        }
    }
    pub fn select_rule(&mut self, index: usize) {
        self.selected_preference = None;
        self.selected_builtin = None;
        self.selected_rule = self
            .project()
            .is_some_and(|p| index < p.context.repository_rules.len())
            .then_some(index);
    }
    pub fn rule_detail(&self) -> Option<&RepositoryRule> {
        self.project()?
            .context
            .repository_rules
            .get(self.selected_rule?)
    }
    pub fn select_builtin(&mut self, id: &str) {
        self.selected_preference = None;
        self.selected_rule = None;
        self.selected_builtin = builtins::get(id).map(|b| b.id.to_owned());
    }
    pub fn builtin_detail(&self) -> Option<&'static builtins::BuiltinRule> {
        builtins::get(self.selected_builtin.as_deref()?)
    }
    pub fn select_preference(&mut self, index: usize) {
        self.selected_rule = None;
        self.selected_builtin = None;
        let exists = self.matching_preferences().nth(index).is_some();
        self.selected_preference = exists.then_some(index);
        self.detail_page = 0;
        self.copied = false;
    }
    pub fn preference_detail(&self) -> Option<&Preference> {
        self.matching_preferences()
            .nth(self.selected_preference?)
            .map(|(_, row)| row)
    }
    pub fn detail_chunk(&self) -> String {
        self.preference_detail()
            .map(|row| {
                presentation::sanitize(
                    &row.value
                        .chars()
                        .skip(self.detail_page * 512)
                        .take(512)
                        .collect::<String>(),
                    512,
                )
            })
            .unwrap_or_default()
    }
    pub fn detail_pages(&self) -> usize {
        self.preference_detail()
            .map_or(1, |p| p.value.chars().count().div_ceil(512).max(1))
    }
    pub fn detail_by(&mut self, delta: isize) {
        self.detail_page = self
            .detail_page
            .saturating_add_signed(delta)
            .min(self.detail_pages() - 1);
    }
    /// Compatibility entry point for the pinned optional desktop benchmark.
    pub fn detail_lines(&self) -> Vec<String> {
        self.visible_lines()
    }
}

#[cfg(test)]
mod launch_guide_tests {
    use super::*;

    fn live_snapshot(with_project: bool) -> Snapshot {
        let mut s = Model::fixture().data.unwrap().as_ref().clone();
        if !with_project {
            s.projects.clear();
            s.directory.clear();
        }
        s
    }

    #[test]
    fn guide_auto_opens_only_after_empty_project_list_loads() {
        let mut m = Model::loading();
        m.live = true;
        m.launch_guide_eligible = true;
        assert!(!m.onboarding_open);

        let req = m.begin_read().unwrap();
        assert!(!m.onboarding_open);
        assert!(m.complete_read(&req, Ok(live_snapshot(false)), 100));
        assert!(m.onboarding_open);
        assert_eq!(m.onboarding_step, OnboardingStep::Connection);
        assert!(m.launch_guide_auto_decided);

        // Plain close leaves launch_guide_dismissed false so next launch opens again.
        m.onboarding_open = false;
        let mut next_launch = Model::loading();
        next_launch.live = true;
        next_launch.launch_guide_eligible = true;
        next_launch.launch_guide_dismissed = m.launch_guide_dismissed;
        let req2 = next_launch.begin_read().unwrap();
        assert!(next_launch.complete_read(&req2, Ok(live_snapshot(false)), 200));
        assert!(next_launch.onboarding_open);
    }

    #[test]
    fn guide_does_not_open_when_projects_exist_or_dismissed() {
        let mut with_projects = Model::loading();
        with_projects.live = true;
        with_projects.launch_guide_eligible = true;
        let req = with_projects.begin_read().unwrap();
        assert!(with_projects.complete_read(&req, Ok(live_snapshot(true)), 100));
        assert!(!with_projects.onboarding_open);
        assert!(with_projects.launch_guide_auto_decided);

        let mut dismissed = Model::loading();
        dismissed.live = true;
        dismissed.launch_guide_eligible = true;
        dismissed.launch_guide_dismissed = true;
        let req2 = dismissed.begin_read().unwrap();
        assert!(dismissed.complete_read(&req2, Ok(live_snapshot(false)), 100));
        assert!(!dismissed.onboarding_open);
        assert!(dismissed.launch_guide_auto_decided);
    }

    #[test]
    fn first_project_card_requires_live_selected_profile_and_no_projects() {
        let mut m = Model::loading();
        m.live = true;
        let req = m.begin_read().unwrap();
        assert!(m.complete_read(&req, Ok(live_snapshot(false)), 100));
        assert!(!m.shows_first_project_card());

        *m.profile_info = Some(operator::ProfileInfo {
            selected: true,
            ..Default::default()
        });
        assert!(m.shows_first_project_card());

        let req2 = m.begin_read().unwrap();
        assert!(m.complete_read(&req2, Ok(live_snapshot(true)), 200));
        assert!(!m.shows_first_project_card());
    }
}
