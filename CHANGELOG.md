# Changelog

Precept follows [semantic versioning](https://semver.org/). While the version is
0.x, a minor release may change the Profile schema or the local interfaces; move
data between schemas with the versioned Profile export and import.

## 0.8.3

- Search reported decisions in Activity → Sessions or with
  `precept session decisions <project>`. Results show the reasons and source
  sessions. Search starts at the current commit and can include other revisions.
- Session rows flag failures, checks left unrun or skipped, and passes that
  need another look. Open a session to see these reports first. Activity
  integrity checks cover retained records only and cannot verify test results.
- Inspect disputed project memory and its revision history. Precept separates
  use from verification and takes the checkout into account when ranking notes.
- Agents can report delegated work and model changes. Missing reports leave
  those details unknown.
- MCP uses its launch directory to select the project. Start it in the
  intended checkout and reconnect clients after upgrading the daemon.
- **Before upgrading** back up private state with Desktop and the daemon stopped
  if you might roll back. The Profile schema is unchanged, but 0.8.2 can fail
  to read project memory updated by 0.8.3. Reopen it with 0.8.3 to recover
  access. Profile exports exclude this memory.

## 0.8.2

- Desktop separates project permissions and rules from global preferences,
  project management and agent setup. Search sits beside the rule tabs, and
  the review inbox opens on the only scope with pending suggestions.
- Configure user-level MCP entries before adding a project. Desktop previews
  integration changes before applying them. Qoder, Qoder CN and hooks still
  require a selected project.
- Removing the active project no longer disconnects Desktop. Checking WSL
  again now finishes even when the rescan button disappears.
- MCP clients can find a unique open session by conversation ID. Reading
  another session no longer redirects subsequent memory or rule activity.
- Use `precept session history <project>` to inspect retained Task evidence.
  `precept stats` now distinguishes memory content reads from index lookups
  and maintenance. Closing a session with rule checks avoids redundant Git
  inspection.
- Upgrading from 0.8.1 keeps the same Profile schema. No manual backup or
  import is required.

## 0.8.1

- Windows Setup stops the matching local Precept daemon before replacing
  its files, so upgrades can finish without a manual process shutdown.
- Agents can propose changes to existing preferences and project conventions
  even with agent maintenance enabled. Replacements and new hard or verify
  rules still require your review.
- Desktop follows the system language by default, with English as a fallback.
  Choose a visual style, preview colors and link the supporting color to the
  main color or set it independently.
- Recording several checks in one session update now reads the worktree
  once. The next request checks the checkout again.
- Software updates shows the Desktop build. `precept doctor` identifies the
  daemon build. `precept stats` groups calls by build and reports more detail
  about context size, session timing and repeated calls.
- Activity history now stays within both 1,500 entries and 2 MiB per
  project. Precept stops appending if it detects a damaged or unknown file.

**Upgrading from 0.8.0** — No manual backup, export or import is required.
The Profile schema is unchanged. The first new event in each project
automatically upgrades its activity history to format 2 in one atomic
write, preserving the hashes of retained events.

**Downgrading** — Version 0.8.0 cannot read or extend format 2 history.
If you need activity history in 0.8.0 after a downgrade, keep
a separate copy of the original `evidence-*.jsonl` files before upgrading.

## 0.8.0

This release introduces first-class **Task continuity** (daemon-private session
store format v3, with automatic one-time atomic migration from v2 and a
non-overwriting `.v2.bak` backup), startup cost reductions to eliminate double
reads, stronger active-session reliability, and privacy-safe delivery telemetry
for real-world dogfooding.

- **Task continuity & Implicit Tasks.** Tasks now outlive individual sessions
  and harness switches, carrying standing constraints (`recorded`,
  `acknowledged`, `supported_by_evidence`) and optional opaque runtime
  references (`external_ref`). Short single-agent work pays zero extra
  round-trips: `start_session` without `task_id` creates an implicit Task and
  `close_session(done)` completes it automatically, while `handover` keeps the
  Task open so another session or harness can attach to the same `task_id` and
  receive Task constraints first.
- **One-time atomic v2 → v3 session migration & bounded retention.** Existing
  `sessions-<project>.json` v2 files are upgraded atomically to v3 (grouping
  continuation chains into Tasks and keeping an untouched `0600` `.v2.bak`
  backup). Active `open` Tasks and unpicked `handover` sessions are never
  silently evicted by routine LRU trimming, subject to explicit active-slot,
  100-entry completed archive, and 4 MiB file bounds.
- **Scoped first read & single-call `start_session`.** `get_effective_context`
  with a non-empty `selector` now returns full bodies for matching rules and
  compact `body_omitted: true` index entries for non-matching rules.
  `start_session` accepts optional `task_id`, `include_context: true`, and
  `selector` to return the scoped context slice in one call without a redundant
  `get_effective_context` read. Active Task constraints are surfaced first in
  SessionStart briefings.
- **Idempotent repeat session operations & handover conversation rebinding.**
  Repeating `start`, `complete`, `defer`, `block` (same normalized reason),
  `reopen`, `constrain`, or `ack_constraint` succeeds as a no-op with a warning
  instead of rejecting the whole batch. `start_session` with `resume_session_id`
  supports binding the caller's `conversation_id`.
- **Project display labels in agent context & briefings.** `context.get` and
  embedded startup context now include the operator's `project_label` when set,
  and SessionStart briefings show that label in their heading while keeping the
  internal `project` key stable.
- **Privacy-safe delivery telemetry & `precept stats`.** Hash-chained project
  evidence now records optional numeric delivery metrics (`method`,
  `request_bytes`, `response_bytes`, `task_id`, `rules_full`, `rules_omitted`)
  without breaking pre-0.8.0 hash chains or logging private values.
  `close_session` accepts optional `client_usage` (with `source` and
  `cost_estimated`). Operator-only `activity.stats` and
  `precept stats --project <name> [--since-hours <N>] [--json]` report
  short-task vs multi-session relay P50/P90 calls and delivered bytes,
  avoidable calls (`duplicate_context_reads`, `update_before_close`,
  `retry_after_error`), and explicit telemetry coverage (`unknown` when client
  usage is absent).
- **Aligned MCP instructions and contract docs.** Updated `INSTRUCTIONS` for
  single-call startup/close and opt-in agent-maintained advisory rules (within a
  2,048-byte budget) and aligned `README.md` and `docs/`.

## 0.7.2

- **Seamless Profile, project and WSL daemon refresh after updates.** Reconnecting
  or reloading now refreshes both Profile and project state together, Profile
  selection or upgrade transitions automatically reload the project list and
  effective rules without stale "Not registered in this Profile" badges, and
  **Install / Update daemon** for WSL now exports the active selected Profile
  before replacing binaries (safely skipping older daemons without
  `profile.export`), syncs the helper path and reconnects automatically.
- **Clearer WSL version mismatch guidance.** Installing or updating a WSL daemon
  now distinguishes when Desktop is older than the latest published release
  (update Desktop in **Settings → Software updates** first) from when Desktop is
  ahead of the latest published release (wait for the release to publish and
  check again).
- **Grant-scoped MCP tool exposure.** When a project's **Allow suggestions**
  (`propose`) switch is off, `tools/list` exposes only the four read-only tools
  (`get_effective_context`, `explain_rule`, `get_work_session`, `recall`),
  cutting tool-schema overhead by more than half; enabling `propose` exposes the
  full tool set.
- **Single-call work-session close.** `close_session` now accepts optional
  `operations` so agents can apply final item, claim, constraint or decision
  updates atomically in the same call as closing or handing over a session.

## 0.7.1

- **Automatic Profile export before in-app updates.** Before **Settings → Software updates** replaces managed binaries, Precept exports your Profile to an owner-only file in the daemon's state directory (never overwriting, refusing the update with the reason if export fails). On the new release's first start, if the Profile is empty or was upgraded and unimported rules exist in an older-version export, the Dashboard offers **Import N rules from \<version\>** with a preview (confirming rules and registering eligible projects on accept, or keeping the file on **Not now** without offering it again).
- **Agents page switches no longer fail twice after an external file edit.** Integration status reads carry sequence checks so out-of-order replies cannot overwrite newer digests or clear busy state prematurely.
- **Stale work sessions can be closed as abandoned.** Activity → Sessions labels
  open sessions with no update for more than 24 hours (never continued ones).
  The operator can provide a reason and close one with revision checking; the
  daemon hands it over when work remains or closes it done otherwise, recording
  the operator, time and reason while keeping every item, claim and decision.
  The CLI equivalent is `precept session close-as-abandoned`; agent capabilities
  cannot use this action.
- **Optional session-end reminders keep work sessions from being forgotten.**
  Claude Code, Codex, Kimi Code, Antigravity, Qoder, Qoder CN and CodeBuddy can
  install an off-by-default Stop hook that gives the agent one continuation to
  update or close its own open work session when it has gone 30 minutes
  without an update; a session kept current is never interrupted. It only reads
  through the daemon,
  suppresses repeats with `stop_hook_active`, and reports configuration rather
  than guaranteed delivery. WorkBuddy and WorkBuddy AI remain unsupported.
- **Activity records how each MCP session bound to its project.** Activity →
  Sessions counts `roots`, `cwd` and `config` binding sources per harness without
  recording paths. Launch directory and server configuration are now the primary
  binding contract; MCP roots are a legacy supplement after their deprecation in
  MCP 2026-07-28 (SEP-2577).

## 0.7.0

This release introduces Profile schema v3 and automatically upgrades 0.6 Profiles
at daemon startup. On startup, `preceptd` detects a 0.6 Profile (in place at
`profile.sqlite3` / `--profile`, or at a custom path remembered in 0.6's
`state/startup.json`), copies confirmed/disabled/suggested rules, scopes and
per-project settings atomically into v3, registers every project whose Git
checkout still exists under its home scope, and keeps the original 0.6 file
unchanged beside it (`.0.6.bak`, never overwriting) while showing progress in
the Desktop and CLI. For moving between machines or across non-adjacent schemas,
`precept profile import` now also automatically registers existing checkouts
named in the export.

- **Per-user Windows `.exe` installer.** Each release now builds
  `precept-<version>-windows-x86_64-setup.exe` alongside the portable ZIP,
  installing into `%LOCALAPPDATA%\Programs\Precept` without elevation, adding a
  Start menu shortcut and optional user `PATH` entry for `bin\`, keeping your
  Profile and state untouched on uninstall, and working cleanly with
  **Settings → Software updates**.
- **CI-built Linux Desktop packages.** Each release now also builds a Debian
  package (`precept_<version>_amd64.deb`) and a portable Linux Desktop archive
  (`precept-<version>-linux-x86_64.tar.gz`) with the GTK 4 Desktop, daemon,
  CLI, MCP server, hooks, WSL bridge, `.desktop` entry and icon; the portable
  archive supports **Settings → Software updates**.
- **"Workspace" is now "project" everywhere in the Desktop**, matching the
  CLI and the docs: the Projects page, **Add project…**, the project switcher
  and the launch guide (项目 in Chinese).
- **Project-aware launch guide and Dashboard first-project card.** While not
  finished and not dismissed with **Don't show again**, the launch guide now
  opens automatically only after the first live project list loads with zero
  projects (so Profiles with projects never flash it open); **Skip setup** /
  Escape closes without disabling future opens, while finishing or **Don't show
  again** stops automatic opening. When connected to a Profile with no
  projects, the Dashboard shows a prominent card with **Add your first
  project** and **Open launch guide**.
- **`precept init` replaces `precept setup`.** Run it in a Git checkout: it
  registers the checkout, then shows one plan (let agents suggest rules and keep
  work sessions, import the repository's AGENTS.md, CLAUDE.md, Cursor and Copilot
  instructions as confirmed rules, turn on the recommended built-in
  rules, connect the harnesses it finds on this computer) and applies it on one
  answer. It ends with the briefing an agent receives and its size. `--plan`
  previews, `--yes` applies without asking, and `--gate` adds the cooperative
  pre-tool gate and its hooks to the plan.
- **Imported rules are confirmed by the import itself.** Accepting the preview in
  `precept init`, Desktop rule-file import, or `precept profile import` (for
  previously confirmed rules) creates those rules confirmed in one transaction
  without a second review step. Automatically mined memory rules and agent
  suggestions still wait in Review.
- **Opt-in agent-maintained advisory rule switches (off by default, not
  recommended).** Operators can enable `Agents maintain project conventions` per
  project (`precept project agent-maintain`) and `Agents maintain my personal
  preferences` Profile-wide (`precept settings agent-maintain-personal`, or
  Desktop Settings / Agents) over the authenticated Operator capability. When
  on, `suggest_rule` creates new **advisory** rules already confirmed (never
  hard/verify rules, never editing/replacing/disabling/deleting existing rules),
  recording agent/session/time provenance and the allowing switch, with
  one-action **Revoke** and active counts in Review and Settings. Turning a
  switch off stops future auto-confirmation while leaving existing rules active
  until revoked.
- **Work-session limits are configurable in Settings.** Operators can inspect
  and adjust the daemon-held session caps (`sessions`, `items`, `claims`,
  `constraints`, `takeovers`, `decisions`, `inactive-decisions`) or restore
  defaults through **Settings → Work-session limits**, `settings.session_caps`,
  or `precept settings session-caps`. Lowering a cap keeps existing sessions
  readable while refusing new additions past the lower cap, and the Desktop
  session parser reads daemon-served counts directly instead of mirroring
  hardcoded caps.
- **Work sessions prompt agents to capture new constraints as they arise.**
  Supported prompt hooks also remind agents when they detect constraint phrasing.
  Handover lists untouched open items so the agent can reconcile them or
  explicitly carry them forward.
- **The first context read is smaller.** It includes applicable rules, open
  session constraints and unfinished items, and a project memory index. Full
  work records and note bodies are available through `get_work_session` and
  `recall`.
- **The Kimi Code tool gate recognizes file writes and edits.** It checks the
  path sent by Kimi Code’s `Write` and `Edit` tools when the gate is enabled.
- **Four built-in rules are recommended.** The set covers retry memory, session
  handoff, project memory upkeep and lasting preference suggestions. The three
  hard guards are no longer on by default when applying the recommended set.
  Existing selections stay in place, and each guard remains available to enable
  explicitly with a project's pre-tool gate.
- **`precept` finds the daemon by itself.** `--runtime-dir` and `--endpoint`
  default to this user's runtime (`~/.local/state/precept/runtime`, or
  `%LOCALAPPDATA%\precept\state\runtime` on Windows) for every Precept
  program; give both to reach another daemon.
- **The Desktop starts the daemon on this computer.** "This computer" is the
  first and default connection: when it is the connection in use, the Desktop
  starts its daemon at launch unless it already runs, then connects, and the
  daemon keeps running after the Desktop closes. If it cannot start, Runtime
  checks → Connection says why and offers Start. WSL stays available as an
  extra connection you choose, with its own Start and Install / Update daemon.
  The manual runtime, endpoint, WSL owner and helper fields are gone: every
  coordinate comes from the checks. A Windows Desktop that saved a WSL
  connection keeps it.
- **The daemon keeps and upgrades its Profile automatically.** It creates
  `profile.sqlite3` in its state directory on first start (or uses the file
  `--profile` names) and selects it at every start. When starting on a 0.6
  Profile (in place, or remembered in 0.6's `startup.json` when no 0.7 Profile
  exists yet), the daemon upgrades it atomically into schema v3 at startup,
  registers existing project checkouts automatically, and leaves the original
  0.6 file unchanged as a backup (`profile.sqlite3.0.6.bak`, never overwriting).
  During an upgrade, the Desktop shows a step-by-step loading screen, followed by
  a one-time dismissible summary (reopenable from Runtime checks → Profile), or a
  failure screen with **Retry** and **Open Diagnostics** while leaving the
  original file untouched; `precept` prints `"Upgrading Precept data from 0.6…"`.
  Creating, selecting and "Select at start" are gone from the Desktop and
  `precept`; the Profile tab shows where the file is. Files of any other
  non-adjacent schema remain untouched and reported, moving through
  `precept profile export` and `precept profile import` (which now registers
  existing projects automatically).
- **Review no longer gets stuck loading** after you leave it while a read is
  still in flight.
- **A rule you write is saved confirmed.** In the rule editor, **Save** (and
  `precept preference-add`) creates the rule and confirms it in one step, with
  the confirm decision in its history; agents receive it from their next read.
  Agent suggestions still wait in Review unless an agent-maintain switch is
  enabled, imported rules confirm on accept, and choosing "Agent" as the source
  records an idea as a suggestion as before.
- **No separate write switch.** Once a Profile is selected, the daemon writes to
  it for as long as it runs: the Profile page's Writes switch, "Enable writes
  and add", `precept profile write enable|disable` and the second credential
  file are gone. Every change still names the Profile and daemon run it was
  prepared for, so a request from before a restart is refused. Agents may
  suggest rules wherever the project allows suggestions; what they suggest
  waits for your review unless you turned on an agent-maintain switch.
- **Handoffs are gone; work sessions carry the work.** Saved Handoffs, the
  `get_handoff` MCP tool, the Activity → Handoff page, Save as Handoff and the
  `handoff`, `handoff-record` and `handoff-put` commands are removed. A work
  session already holds the goal, items, constraints, decisions and stamped
  checks, and another agent picks it up with `start_session`. An evidence log
  that recorded an old Handoff read shows as broken at that line.
- **Decisions can land.** Once a decision is written into its contract files,
  `update_work_state` with `land` marks it landed: it stays readable, frees its
  place and is not carried into a continuation. A session holds up to 24 active
  decisions by default (configurable in Settings).
- **No hand-copied agent configuration.** The Agents page's Advanced: manual
  setup is removed; Precept writes each harness's entries itself, and other
  agents connect with the `precept-connect` skill.

## 0.6.1

- **Starting the daemon reconnects.** Starting a stopped daemon from
  Connection now brings the app back at once; before, Connect stayed hidden
  and the app needed a restart. Connect also shows while the connection in
  use cannot be read, and the Dashboard says the daemon is not answering
  instead of offering setup again.
- **Layout fixes.** Long repository rule paths stay inside the Rules column,
  and the Checks by commit facts no longer run into each other in Chinese.
- **Continued sessions read as finished.** A work session that a newer one
  continued shows as Continued instead of Waiting for pickup.
- **An Intel macOS preview.** Each release run also builds an unsigned macOS
  x86_64 archive as a workflow artifact for trying Precept on macOS; it is
  not part of the Release.

## 0.6.0

- **A redesigned Desktop.** Every page is a calm list instead of a wall of
  cards. The Dashboard opens with what waits for you (each with one action),
  then what agents receive and the work in progress. Review, Rules, Agents,
  Memory, Activity and Diagnostics follow it: one decision per screen, each
  fact once, relative times with the exact time in a tooltip. IBM Plex Sans
  and JetBrains Mono are bundled, icons are Lucide, and the sidebar shows the
  workspace with its branch and worktree state.
- **One editor for every rule.** Personal and project suggestions and
  repository rules are written in the same block document (`/` for blocks,
  Markdown shortcuts), with the destination in the header and each property
  on one line.
- **Text size and a smoother theme.** Settings → Appearance offers body text
  from 12 to 16 points, and every type step follows. The custom theme's
  colour picker previews at most once per frame and the theme resolves once
  per change, so dragging stays smooth. The frosted window material now
  shows, and the manual setup guide picks its agent from one menu.
- **Linked worktrees and long tasks.** Git worktrees of a registered
  repository are served as that project, with their own branch and commit
  and the project's memory and sessions. A full work session continues into
  a linked one that carries its open items, constraints and recent
  decisions; carried decisions do not count toward the new session's cap.
  `update_work_state` answers in a few lines and collapses claims for older
  checkouts into one.
- **Memory that follows corrections.** `remember` can replace a note and
  `dispute` takes a wrong one out of briefings at once; unused notes fade
  after 30 days. An opt-in correction reminder hook spots correction
  wording in your message locally (the message never leaves the hook) and
  reminds the agent to fix its notes. Agents can find and tidy their own
  notes (`recall` with `mine`, `since_ms` and `upkeep`, the `tidy-memory`
  prompt); an agent's `forget` stays recoverable for 14 days.
- **Built-in rules for every project.** One set of enabled built-ins is
  inherited by all projects, each of which can turn a rule on or off or
  follow the default (`precept builtins defaults`, `precept project builtins
  --inherit`). New built-in: reuse-before-build.
- **Fixes.** Closing the window while the rule editor or a daemon request is
  still open no longer panics the Desktop; tab labels keep their colour in
  every theme; Settings no longer shows developer notes; Rules → Effective
  lists a rule as soon as you confirm it in Review, without a refresh.

## 0.5.1

- **Work is recorded under the agent that did it.** Precept now names the agent
  in every MCP entry it writes, so a session, check or memory note is filed
  under WorkBuddy, CodeBuddy or Codex rather than the name their MCP client
  reports for itself (WorkBuddy's reported "precept", CodeBuddy's "Copilot").
  Entries written by earlier versions show as outdated on the Agents page;
  Update all rewrites them.
- **One conversation, one work session.** An agent that does not pass its
  conversation id no longer opens a new session for every request: each MCP
  connection keeps its own conversation, and agents are told to keep the
  session open across turns and close it only when the goal is done or handed
  over.
- **Who acted, at a glance.** Sessions, checks, decisions, activity, memory and
  Assess name supported agents by their product name with the reported client
  as detail; any other agent shows as "Other agent" with its own label. A
  session that shares its conversation with others shows its place in it and
  lists the others.
- **NSH 0.8.0.** The Desktop runs on NSH 0.8.0; opening a dialog now focuses
  its first control.

## 0.5.0

- **Built-in rules.** Rules → Built-in offers a curated set of workflow and
  safety rules you turn on per project (all off until you do, or confirm the
  recommended set from a preview): failure-retry memory, honest verification,
  session and handoff tracking, project memory upkeep, suggesting lasting
  preferences, scoped changes, outward actions only on request, no secrets in
  output, and pre-tool guards against destructive Git and shell commands and
  writes to secret and Git metadata files. Repository rules and confirmed
  preferences of the same key outrank them, and any of them can be written into
  `.precept/rules/` with a preview to adapt for a repository. CLI:
  `precept project builtins`.
- **Guards catch the usual variants.** A shell guard now matches the same
  command with its flags in any order or position (`git push origin main
  --force`, `git clean -xdf`, `rm -fr ~/`), behind `sudo` or `env`, in `sh -c`
  and `eval` scripts, and a pipe into any shell, while neighbouring commands
  (`rm -rf ./build`, `| sha256sum`) still pass. This applies to repository rules
  too.
- **Write a repository rule visually.** New repository rule… is a two-step
  editor with starter presets, enforcement, tags, where it applies and guard
  inputs, then a preview of the exact file before it is written (never
  committed).
- **Find anything with Ctrl+K.** A command palette jumps to pages, workspaces,
  rules and quick actions.
- **A calmer workspace.** The Dashboard leads with one recommended next step
  and a status strip (active and built-in rules, pending review, the gate) that
  opens each surface; Sessions, Handoff and Assess share one Activity page;
  Memory filters by text and state and deletes picked notes together after
  confirming; Set up folds away once you are set up; window framing, the theme
  picker, memory cards and the session views are tidier.

## 0.4.14

- **Kimi Code is a supported agent.** Agents and the CLI set up its `precept`
  MCP entry, session-start briefing and pre-tool gate from a preview, and Doctor
  reports their connection. MCP lives in `~/.kimi-code/mcp.json`; SessionStart
  and PreToolUse hooks are independently managed `[[hooks]]` tables in
  `~/.kimi-code/config.toml`, with unrelated settings and hooks preserved.
- **WorkBuddy, WorkBuddy AI and CodeBuddy are supported agents.** Agents and the
  CLI set up their MCP server, session-start briefing, pre-tool gate,
  stale-document warning and pre-compaction reminder from a preview, as for
  Claude Code, and Doctor reports their connection. All three read Claude Code's
  hook shape. WorkBuddy and WorkBuddy AI keep separate data roots
  (`~/.workbuddy` and `~/.workbuddy-ai`); CodeBuddy's CN and international
  editions share `~/.codebuddy`, so they are one integration. Each keeps hooks in
  `settings.json` and the `precept` MCP entry in `mcp.json` inside its data root.
- **Qoder and Qoder CN are supported agents.** Agents and the CLI set up their
  MCP server, session-start briefing, pre-tool gate, stale-document warning and
  pre-compaction reminder from a preview, as for Claude Code, and Doctor reports
  their connection. Both read Claude Code's hook shape. Their hooks stay in the
  separate user settings files; because the clients do not offer MCP roots, the
  shared MCP entry is project-local (`.qoder/settings.local.json`) with a
  daemon-derived `cwd`, written through repository CAS. Enabling it also removes
  the old user-level MCP entry after a separate digest-checked cleanup; hooks and
  unrelated settings stay intact, and a cleanup conflict is reported as migration
  pending in setup, Doctor and the Agents page rather than hidden; entry refresh
  retries it with a fresh digest.
- **Qoder's project file stays out of commits.** It names paths on this machine,
  so Precept shows whether Git ignores it (Agents, Diagnostics, `precept setup`
  and `precept doctor`) and can add a marked block to the clone's own
  `.git/info/exclude`, previewed first and removable. Its backup is kept with
  Precept's private state instead of next to it in the checkout.
- **Adding an agent is one entry.** Every surface (daemon, `precept-hook`,
  `precept doctor` and setup, the Desktop's Agents page and Diagnostics) reads
  the agents from one catalog. The Agents page shows one card per agent, and
  removing Precept's Kimi Code hook keeps the comments of the section after it.
- **Writes stay on after an update.** Restarting the daemon (the WSL installer,
  a Windows update, a service restart) no longer turns Profile writes off; an
  explicit enablement is restored as before, under the same identity checks.

## 0.4.13

- **Antigravity is a supported agent.** Agents and the CLI set up its MCP
  server, session-start briefing and pre-tool gate hook from a preview, as for
  Claude Code and Codex, and Doctor reports its connection.
- **Agents is organized by agent.** Each agent has its own card with its
  connection level and only the switches it supports; project sharing,
  agent suggestions and the pre-tool gate sit together in one Project access
  card.
- **Faster page switches.** Only the page you are on is drawn, pages you
  return to show their last data while they read again, and local calls reuse
  one connection runtime. Layout and text across the app are tighter.
- **Your own theme.** Settings has a custom theme: pick an accent, a background
  and a text color, and Precept derives every surface, text and status color from
  them in OKLCH, adjusting each until it reads at WCAG AA contrast or better on
  every surface. Dragging a color previews the whole window; start from any
  theme, or reset.
- **Window materials.** On Windows 11 the window can show Mica, Mica Alt or
  Acrylic behind the page and sidebar, with an adjustable background opacity.
  Cards, lists and dialogs stay opaque, so text stays as readable as before.
  Turning a material on or off takes effect the next time Precept starts; a
  window showing one has square corners and no shadow. High contrast keeps the
  window solid.
- **Switching projects over WSL stays connected.** Switching from the Agents
  page could send more requests at once than the WSL bridge accepts, and the
  Desktop then showed the daemon as unreachable. Requests now wait for a free
  slot.
- **Connecting again keeps your project.** Connect on Runtime checks, pressed
  for the connection already in use, no longer returns to the first project.

## 0.4.12

- **The Sessions page lists every session again.** A work session with no
  recorded checks, shown beside one that had some, made the whole page read
  "Precept could not answer".
- **Taking over a session makes it yours.** An agent that takes over a session
  waiting for pickup can name its conversation; the session moves to it, and
  the conversation that handed it over no longer finds it as its own.
- **Finished means finished.** An agent can no longer close a session as done
  while items are still to do, in progress or blocked: it finishes, defers or
  removes them, or hands the session over.
- **Carried-over work is linked, not copied.** An item can name the item of
  an earlier session it carries on; the earlier session shows where its item
  continued and how far it got.
- **Checks keep the commit they ran on.** An agent recording a check after
  the code moved on can state the commit it ran on, so the check reads as
  historical instead of current.
- **Your decisions are recorded.** When you decide something during the work
  (for example, removing a screen element), the agent can record it with its
  reason and the files it changed. The session sheet and Handoffs show it as
  reported by the agent; it never grants anything.
- **Project memory in the activity list.** An agent's memory calls read as
  "Used project memory" instead of "Other request".

## 0.4.11

- **One place for rules.** Preferences & contracts and Rules are now one
  **Rules** page. Its **Effective** view shows, for every rule, whether it
  reaches agents and why not (switched off, outranked by another rule,
  replaced by a repository rule, a value not allowed, not committed), and
  lists what needs your decision first. Personal and project rules keep their
  own tabs.
- **Levels read honestly everywhere.** Assess, Handoff and Sessions show an
  agent's reported result the same way, never as verified; a check that ran
  nothing no longer reads as a pass.
- **Stale and duplicate work sessions stand out.** A session not updated for
  a day, or one with the same goal as another open session, is marked with what
  to do about it. Precept never closes or merges them for you.
- **A shorter first run.** The launch guide's steps show only their state and
  the progress says how many required steps are done.
- **Faster context reads on Windows.** Reading a project's context starts far
  fewer Git processes: about three times faster on Windows.
- **Moved projects and other Profiles.** A Profile that still has a project's
  old folder (the project moved while another Profile was selected) can be
  selected again; Workspaces shows the project as moved and **Use current
  folder** updates that Profile.
- **Memory links lessons to attempts.** An agent can record that a lesson
  resolved an attempt; the attempt leaves the briefing and the Memory page
  links the two. Each note shows how often it was reaffirmed and recalled, so
  unused notes are easy to prune.
- **A calmer Dashboard and screen.** The Dashboard sets the context and agent
  access side by side (the daemon's state is in the sidebar). Screen readers
  no longer reach hidden pages, page actions sit in the top bar, raw error
  names are gone, and switches dim when disabled and follow a color-mode change.
- **Updating the WSL daemon takes effect at once.** After Install / Update
  daemon, and whenever the daemon behind the bridge changes release, the
  Desktop restarts its WSL helper and reconnects by itself; a helper of another
  release is refused instead of half-working. Failures read as sentences that
  say what to do, not bare codes.
- **Agents see a project added or moved while they run.** An agent session
  opened before its folder was registered, or before the project was moved
  there, is served from its next tool call instead of after a restart.

## 0.4.10

- **Handover and achieved levels.** Agents record the checks they ran (or
  could not) as reported claims, stamped with the commit and worktree; closing
  a session either finishes it or hands it over to wait for pickup, and the
  next agent takes it over explicitly. At close Precept attaches what it
  observed, the gate denials it enforced and the committed rule checks it
  verified. Handoffs carry every level; the briefing tells agents when to
  record work and which session waits for them.
- **Assess.** A new page shows, by commit, who reported, observed, verified and
  enforced what, the evidence chain's integrity and what is still unknown.
- **Records say which version they happened on.** Agent activity, work
  sessions and their items, and project memory record the Precept release and
  the project's commit, so a review is not misled by the order of events.
- **A gate hook left on while the gate is off is reported.** Its answers are no
  longer kept as evidence, and Agents and Diagnostics say how to stop it.
- **Move a project without losing it.** After moving a project's folder, choose
  its new location under Workspaces → Edit…. Its name, rules, memory, sessions
  and history stay with it; then update its agent entries on the Agents page.
- **Display names for projects.** Give a project a display name for Precept's
  sidebar and pages; its name stays the identity agents and rules use.
- **Connection offers the WSL daemon update.** The checks show the installed
  version, and Install / Update daemon in WSL appears when it is not this
  Desktop's. Before, an installed older daemon looked complete.

## 0.4.9

- **Long lists stay fast.** Preferences & contracts, Review, Handoff, the tag
  colours dialog and the memory and session sheets rebuild only when what they
  show changes; the memory list is virtualized. Switching project or context
  with many rules no longer rebuilds the page dozens of times.
- **Long work session goals wrap inside their card.**
- **Windows MCP clients find projects in WSL.** A workspace folder named as
  `file://wsl.localhost/<distribution>/...` binds to its project; another
  machine's folder is ignored instead of unbinding the session.
- **The activity log names the client that started an MCP server.**
- **Read warnings recognize other spellings of a path.** A Windows short name,
  a different case or a link to the checkout no longer hides a stale document.
- **Releases are built in CI.** A version tag builds the musl archive and the
  Windows ZIP, signs one update manifest for both and drafts the Release,
  which is published after acceptance.
- **The WSL daemon installer verifies a signature.** Install / Update daemon
  in WSL now installs only the daemon archive named in the release's signed
  update manifest, for exactly this Desktop's version; a newer release asks to
  update the Desktop first. The unsigned `SHA256SUMS` is no longer trusted.
- **`precept doctor` reports broken agent entries.** An installed hook or MCP
  entry whose program is gone is a problem (`hook_broken`, `mcp_broken`) and
  points to `precept agent-entries --update`.
- **Personal sync keeps the passphrase out of daemon state.** The saved
  digest of a passphrase import no longer covers the passphrase.
- **Register says when it turns writes on**, as Add and Remove already did.
- **Disabling writes always revokes them.** If the startup record cannot be
  saved, writes are still turned off and startup restoration is forgotten.
- **Agent entries follow a moved installation.** Hook and MCP entries written
  by an earlier installation (for example the Arch package before the musl
  install) are detected; entries whose program is gone are reported as broken
  in Doctor. The Agents page lists them and **Update all** rewrites exactly
  those entries, one write per settings file with a backup (`precept
  agent-entries --update` from the CLI).

## 0.4.8

- **User-local daemon discovery:** look for the systemd user unit in the XDG
  configuration root rather than Precept's application configuration directory.
  A musl installation now reports its installed unit correctly and can complete
  Connection checks without a false missing-unit action. Install/update explicitly
  restarts the enabled service so an existing daemon cannot keep running old code.
  Binaries are moved into place from a private staging directory rather than
  truncating executables that may still be running.

## 0.4.7

- **Desktop update connectivity:** enable the platform certificate verifier used
  by the Rust update client and cover the live signed GitHub manifest with an
  opt-in native test. The update action retains its stable automation identifier.
  Version 0.4.6 cannot make update requests; install 0.4.7 manually once. Later
  updates can use Settings → Software updates.

## 0.4.6

- **Verified Desktop updates:** managed Windows portable installations can check
  the fixed GitHub Release source on demand, verify the signed manifest and archive,
  and install and restart from Settings. Unknown installation files refuse
  self-update; configuration, Profile state and the WSL daemon stay outside the
  replacement. Deployment no longer creates a shortcut.
- **WSL daemon setup:** Connection offers an explicit install/update action when
  the selected distribution has a missing or incompatible bridge or user unit.
  The verified static musl archive installs user-local binaries and a systemd user
  service without sudo, a package manager or a shell.
- **Startup authority and release engineering:** restored writes require the exact
  remembered Profile identity and generation. Windows and musl Linux release names
  are consistent, GNU builds include the GTK4 Desktop on Arch, and CI caches Rust
  builds with an optional macOS ARM64 headless check.

## 0.4.5

- **Simpler personal sync:** Desktop exports and imports standard password-encrypted
  age files without requiring device pairing. Independently initialized devices
  preview exact changes and resolve conflicts before applying them; signatures and
  sync metadata stay inside the encrypted payload, and recipient-key pairing remains
  available through the CLI.
- **Recovery and credential continuity:** deleting an imported preference no longer
  makes the Profile fail startup validation. Long-lived MCP sessions reload the
  current project credential after a daemon restart instead of requiring a new
  agent session, without replaying requests automatically.
- **Persistent write choice:** a remembered startup Profile restores writes after
  explicit operator enablement, with a fresh epoch-bound credential on every run.
  Disabling writes or forgetting startup clears restoration; no write token is
  persisted. Desktop copy now describes this behavior.

## 0.4.4

- **Guided Desktop launch:** a skippable first-launch guide walks through the
  existing Connection, Profile and Workspace workflows, then offers optional
  Agent access. Required steps stay locked until their results are observed;
  finishing or skipping records presentation state only and never grants write
  authority. Runtime checks can reopen the guide, and the Dashboard presents one
  recommended next action from observed setup, review, agent and preference state.
- **Desktop navigation and motion polish:** Agents now follows Workspaces under
  Set up, matching the launch-guide order. Review rows and empty states remain
  stable during reads and paging, while the sidebar indicator ignores stale layout
  measurements and does not replay motion for an unchanged selection.
- **Desktop automation identity:** the Desktop now builds on pinned NSH 0.7.0.
  Navigation, setup steps and primary controls expose stable English automation
  identifiers that Windows UI Automation reports as `AutomationId`, independent of
  localized labels and runtime data; accessible names remain localized.
- **Pinned repository isolation:** registered projects retain their root identity
  across restarts. Inventory, selector probes, checked files and fixed import
  sources traverse pinned directory handles with no-follow semantics on Unix and
  Windows; missing, legacy or replaced roots stay listed but unavailable without
  automatic repair. Repository writes use private temporary files, recheck
  expected bytes before replacement, refuse no-replace collisions and preserve
  existing Windows DACLs. This narrows same-user races but is not an OS sandbox.
- **Manual personal sync:** confirmed global preferences can move between paired
  devices through age-encrypted files with per-device keys or a passphrase.
  Sender signatures, owner-fingerprint pairing, vector clocks, explicit delete
  tombstones, selective import and conflict resolutions prevent silent overwrite.
  The daemon keeps private per-Profile sync state and applies content through its
  typed writer with pending/receipt recovery; no listener or automatic sync runs.
  The CLI provides fingerprint-checked pairing, encrypted file export/preview,
  selective conflict resolutions, immutable prepared apply templates, exact
  retries, revocation, rotation, reset and receipt-proven abort.
- **Review evidence:** the queue marks possible duplicates in loaded records
  without reordering or auto-selecting them. Detail shows source, affected files,
  bounded same-scope duplicate/same-key/same-value pointers, and retained project
  gate-denial count and last hit; exact-record and exact-revision decisions are
  unchanged.
- **Index-first briefings:** session-start briefings now list every applicable
  repository rule with its key, title, enforcement, check state and an explicit
  full-text pointer instead of spending the 12 KiB budget on rule bodies. Full
  text remains available on demand through `get_effective_context`, and shortened
  index metadata is marked explicitly.
- **Rule authoring diagnostics:** Operator-only `precept lint-rules PROJECT` and
  the Desktop Rules page report bounded, redacted syntax and semantic diagnostics
  with stable codes and line/column positions. Duplicate keys, identical canonical
  applicability plus priority, and currently missing path selectors are
  conservative warnings; reports never expose source snippets, values or absolute
  paths. Rust, Git, security and testing templates are previewed and copied for
  repository review, never written automatically.

## 0.4.3

- **Structured work sessions:** one goal now coordinates flat milestone/task
  items with explicit state, session-wide acyclic dependencies, owner and blocked
  reason. Agents add, start, complete, defer, block, reopen, update or remove one
  item at a time with required CAS, read full state with `get_work_session`, and
  resume an open session from another conversation. Briefings, the Sessions page
  and Handoffs preserve item metadata; validation errors name the exact field.
- **Source modularization:** daemon IPC dispatch, MCP protocol/binding/session
  handling, daemon session model/store/API, CLI diagnostics/transfer, UI domains
  and native acceptance stages now live in cohesive modules instead of oversized
  entrypoint files; every maintained Rust source is below 800 lines.
- **Native acceptance:** the harness no longer pulls the unused `unicode-width`
  dependency.
- **Multi-source rule import:** Review can preview known AGENTS.md, CLAUDE.md,
  Cursor, Continue and Copilot rule files from one registered project. The
  daemon uses fixed non-recursive paths, refuses links, bounds reads and output,
  preserves source provenance, and reports malformed metadata, unsupported
  glob/manual activation, duplicates and budget exhaustion explicitly. Selected
  items remain suggestions until exact operator confirmation; source files are
  never changed.

## 0.4.2

- **Guided activation and diagnostics:** `precept setup --plan` previews the
  first-activation steps, and `precept setup` asks before each change.
  `precept doctor --json` and the Windows package verifier report redacted,
  read-only installation diagnostics with stable reasons and remediation.
- **Safer Profile transfer:** `precept profile import FILE --preflight` reports
  duplicates, skips, omissions and destination state without writing. Apply
  rechecks the destination and still creates only suggestions for exact review.
- **Bounded repository checks:** one context resolution shares checked-file and
  parsed TOML/JSON reads, with 256 KiB per file, 64 files and 1 MiB in aggregate.
  Exhausted checks are unavailable, never verified, and `check_io` reports usage.
- **Separated Windows data directories:** configuration uses
  `%LOCALAPPDATA%\precept\config`, daemon state uses `precept\state`, and runtime
  uses `precept\state\runtime`. Unix keeps XDG config/state defaults. Old data is
  never moved automatically; see the README for the manual upgrade steps.
- **Desktop and tooling fixes:** Doctor accepts equivalent Windows path separator
  spellings without widening scope; Personal records no longer remain stuck
  loading when a workspace snapshot completes during the first Profile read;
  MCP metadata matches the package version; pull requests run both workspace
  quality gates on Windows and Linux.
- Doctor distinguishes credentials that a stopped daemon has not issued from
  unsafe existing credentials, so a cleanly stopped runtime reports incomplete
  rather than a credential problem.

## 0.4.1

- **Two harnesses, done well.** Precept sets up and supports Claude Code and
  Codex. The integrations for Antigravity, Cursor, Qoder, Qoder CN, CodeBuddy
  and WorkBuddy are removed; remove their Precept entries from those tools'
  settings by hand if they were added.
- **Other agents connect themselves** with the `precept-connect` skill:
  `precept skill [--out DIR]` prints it with this machine's MCP command and each
  shared project's hook commands; `precept-hook --client NAME` names such a
  harness in the activity log.
- Memory recall gains an index mode and per-id fetch; notes idle a week or more
  carry a verify-before-relying notice. Session todo items gain ids,
  dependencies and a revision guard. Claude Code gets a reminder before
  compaction to keep its work session current.
- Windows: integration reads and hook paths use the Windows home; hook
  commands quote for cmd; MCP roots parse Windows drive URIs.
- Operator: recognize and explicitly start a local daemon on Windows or Linux;
  allow up to ten tags per rule and remove the agent-suggestion queue caps.
  Review pending suggestions separately from reviewed Rules, keep Workspaces
  independent, align list content, and consolidate daemon details in Diagnostics.
  Deprecated records are hidden until enabled, and destructive preference deletion
  displays and copies the exact ID.

## 0.4.0

The first published release. Everything below is new relative to earlier private
builds; their Profiles move here only through `precept profile export` and
`precept profile import` (environment records are skipped).

### Agents get the rules without asking
- **Session-start briefings** for Claude Code, Codex, Antigravity and Cursor:
  confirmed rules, repository rules, open work, recently blocked rules and
  project memory, again after compaction.
- **One `precept` MCP server** for every registered project, bound to the
  session's folder; nothing is served outside a registered project.
- **Why a rule applies, or not**: `explain_rule`, `precept explain` and
  `context.explain` list every rule of a key with its outcome and reason.

### Agents give back, you decide
- Where you allow it, agents **suggest rules** and updates of existing ones;
  suggestions wait in Review, where an update shows its change as a diff.
- **Edit confirmed rules**: the new version applies at once and the earlier text
  stays in the record's history.
- **Import from AGENTS.md** as suggestions, and the AGENTS.md pointer section.

### Memory and continuity
- **Project memory** that agents keep with `remember`, `recall`, `reaffirm` and
  `forget`: this machine's environment, cautions, lessons and attempts. It is
  unreviewed and below rules, weighted (environment first, pins, confirmations,
  fading) and yours to pin, edit, restore, delete or propose as a rule on the
  Memory page. A note that keeps holding is filed once as a suggested rule.
  Search matches words in any order and parts of Chinese phrases.
- **Work sessions and evidence**: what agents did per session, kept as a
  tamper-evident chain; a session can be saved as a Handoff, and the Handoff
  page lists the saved ones.
- `precept profile export --with-memory [--with-environment]` carries project
  memory (export format v3).

### Rules in the repository, and enforcement
- **Repository rules** in `.precept/rules/*.md`: committed files apply to every
  agent, carry checks against the repository (verified or failing), and can be
  written from a confirmed convention and updated from it later.
- **Opt-in pre-tool gate**: hard rules with guards deny matching shell commands
  and file writes (Cursor: shell commands only); every decision is recorded, and
  a repeated denial tells the agent to stop retrying variations.
- **Stale-document warning** in Claude Code: after reading a file whose committed
  claims fail, the agent is told which no longer hold.

### Desktop and tools
- **Doctor** checks every link an agent needs, including how each agent is
  connected and the state of repository rules and the gate.
- The sidebar can be hidden (Ctrl+B), the window has a least size, and the
  version shows in the top bar.
- The operator interfaces are the desktop app and the `precept` CLI; there is no
  terminal UI or web preview.
