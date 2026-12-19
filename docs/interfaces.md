# Interfaces and current conformance boundary

## Native local operator

`precept` talks to a native daemon through authenticated IPC v2. Every binary
(`preceptd`, `precept`, `precept-mcp`, `precept-hook`) addresses the daemon
with `--runtime-dir` and `--endpoint`, which default to this user's
conventional runtime: `$XDG_STATE_HOME/precept/runtime` (default
`~/.local/state/precept/runtime`) with `control.sock` in it on Unix, and
`%LOCALAPPDATA%/precept/state/runtime` with the named pipe `precept` on
Windows; the Desktop checks the same place. An explicit `--runtime-dir` needs
its `--endpoint` too. It supports Profile info, exact scoped Preference previews and typed
mutations. Use its command help for current syntax. The daemon serves one Profile,
`profile.sqlite3` in its `--state-dir` unless `--profile PATH` names another: it
creates the file when absent and selects it at start, holding its write owner for
the rest of the run. When the file holds a Profile written by the immediately
previous release line (0.6), the daemon upgrades it atomically at startup while
keeping the original file unchanged as a backup (`<file>.0.6.bak`, never
overwritten); when the default Profile is absent and `state/startup.json`
remembers a 0.6 Profile path, the daemon reads that source strictly read-only,
creates its own Profile and retires `startup.json`. Operator-only
`profile.upgrade_from {path, binding?}` upgrades a remembered 0.6 path strictly
read-only into the daemon's Profile (leaving the source untouched; replacing an
empty freshly created Profile only when `binding` matches), and
`profile.upgrade.retry` retries a failed startup upgrade. While a startup upgrade
runs, Operator `daemon.health` and `profile.info` report `upgrade: {state:
"upgrading", ...}`, then `{state: "completed", summary}` or `{state: "failed",
reason, original_path}`, and CLI `precept` commands print an "upgrading data"
line instead of failing. A file of any other schema (or one that fails safety
checks) is left untouched; the daemon then serves no Profile and `profile.info`
reports `{selected:false, path, failure}` with `failure` one of
`profile_incompatible`, `profile_unsafe`, `profile_upgrade_failed` or
`profile_refused`. Otherwise it reports `{selected:true, path, binding}`. The
Operator credential sends both reads and writes. Every mutation names the
binding `profile.info` reports (profile_id, generation, owner_epoch); the epoch
advances on every daemon start, so a request prepared for another Profile or an
earlier run is `Unauthorized`. Only the daemon invokes the private writer. No
SQL/JSON patch, Profile switching, generic bridge forwarding or direct database
fallback.

`precept init [--root DIR] [--name NAME] [--plan] [--yes] [--no-import]
[--no-builtins] [--no-agents] [--no-propose] [--gate]` sets up one checkout (the current
directory by default) over those same methods. A checkout not yet in the
project set goes through `project.check` and is added (or registered again)
after its own confirmation, because the rest reads the registered project.
Then one preview lists everything else: `project.propose` on, the
`import.scan` candidates the Profile does not hold (at most one
`import_batch`, created confirmed with operator origin on accepting the preview),
the recommended built-in rules missing from the personal defaults
(`builtins.defaults`), and
for each harness found on this computer (its user-level hook or MCP file
exists) the MCP entry and session-start hook that are not already current,
with their exact command; `--gate` adds `project.gate` on and the pre-tool
hook entries. A hook going into a file this run already wrote is applied only
if its entry still reads as previewed, against the file's new digest. One
answer applies that list exactly; end of input
is no, and `--yes` answers yes. `--plan` performs only reads and prints the
plan as JSON. Init never starts a daemon, scans for projects, confirms a rule or
claims enforcement. It ends with operator
`context.get` rendered as the session-start briefing (without an agent or path
selector) and reports its size against the 12 KiB budget.

`daemon.health` reports the daemon's product version and a separate `build`
object. The channel is `release` for a clean matching release-tag build in
the Release workflow and `development` otherwise. The full source commit
(`revision`) and Git working-tree flag (`dirty`) are null when unavailable.
These fields describe the binary, independent of any served checkout.
Doctor includes validated build metadata under `daemon.product` facts.

`precept doctor [--project NAME] [--json]` checks an installation without changing it. It never starts the daemon, creates or
selects a Profile, enables writes, registers a project, repairs an integration or
writes a report. JSON output is `format: precept-doctor`, version 1, with a redacted
summary and checks carrying stable `id`, `status`, `reason` and `remediation`
fields plus bounded diagnostic facts. Statuses are `ok`, `attention`, `problem`,
`off` and `unknown`; the overall status can also be `incomplete`. Exit codes are
0 for ok, 1 for attention, 2 for problem and 3 for incomplete. Paths, raw OS/IPC
errors, commands, Profile values, session bodies and credentials are not emitted.
Package inventory checks verify manifest metadata and file sizes, not content
hashes. Hook and gate observations describe configuration, never achieved OS-level
enforcement. An installed hook or MCP entry whose program no longer exists is a
problem (`hook_broken`, `mcp_broken`); it and an outdated entry name the
`update_agent_entries` remediation (`precept agent-entries --update`).

On Windows, `tools/portable/windows-doctor.ps1` validates one extracted package and
optionally an explicitly addressed WSL distribution/user. It bounds subprocess time
and output and re-emits only fixed redacted tokens. WSL verification needs a
matching `precept` executable available to `wsl.exe`; the script never installs one.

Preview methods `profile.preferences.list` and `profile.preferences.get` are
Operator-only, bounded and exact-scope/revision. They are not exposed to agents,
MCP.

`suggest_preference` carries `key`, `value`, `tags` and `origin`. `tags` is one to
ten canonical tags, sorted with no repeats: lowercase letters (any script), digits
and inner hyphens, 1–32 characters each. A non-canonical list is refused, never
rewritten. `origin` is exactly `operator` or `agent`. Both are part of the proposal
digest. `precept preference-suggest` normalizes `--tag` (repeatable, required) and
defaults `--origin operator`.

`author_preference` carries the same `scope`, `key`, `value`, `tags` and `rule`
plus `channel` and an optional `note`, and no `origin` or `expected` (always
`operator` and absent). In one transaction it creates the record, confirms that
exact revision with a `confirm` decision on the operator's channel and demotes
any confirmed record of the same key and scope, as a confirm does. The receipt
names revision 2. `precept preference-add` sends it; agents can only
suggest.

Every preference is a rule. `suggest_preference` also carries `rule`: `applies_to`
(`agents`, `languages`, `paths`, `task_tags`; each canonical — sorted, no repeats,
at most 16, labels lowercase without spaces, paths relative without `..`, `*`, `:`
or `\\`, a trailing `/` covering a folder; empty lists apply everywhere),
`priority` (−100..100, higher wins among one key's rules of one scope) and
`enforcement` (`advisory`, `verify`, `hard`; a declaration, never an achieved
level). All three are part of the proposal digest. Scopes are `global` and
`project`; facts about this machine are project memory, not rules.
`set_preference_enabled
{id, scope, enabled, channel, expected}` switches a confirmed rule off or on
without a new review; it records an `enable`/`disable` decision, and an off rule is
never delivered. The CLI exposes `--agent`, `--language`,
`--path`, `--task-tag` (repeatable), `--priority`, `--enforcement` and
`preference-enable` / `preference-disable`.

Confirm, reject and deprecate decisions take an optional operator note (`note`;
CLI `--note`; at most 500 characters), kept with the decision and returned in its
history. `revise_preference {id, scope, proposal_digest, key, value, tags, rule,
channel, expected, note?}` replaces a record with the operator's edited version in
one write, with origin `operator`. For a suggestion the new record is `suggested`
and still needs confirmation, and the old one becomes `rejected`. For a confirmed
rule that is switched on, the edit is the operator's reviewed change: the new
record is `confirmed` at once (other confirmed records of its key are demoted), and
the old one becomes `deprecated`, keeping the earlier text. Either way the old one
gets a `replace` decision naming `replaced_by` and the note. A switched-off rule is
switched on before it is edited. Agents have no edit path; they propose updates
(`suggest_rule` with `replaces`).
`decide_batch {decision: confirm|reject, items: [{id, scope, proposal_digest,
expected}], channel, note?}` decides 1 to 50 exact suggestions in one write, each
as its own decision with the note; any stale item, or two items touching one record
(two suggestions of one key in a confirm batch), refuses the whole batch.
`import_batch {items: [{scope, key, value, tags, origin, rule, enabled?}],
channel, note?}` creates and confirms 1 to 50 operator-accepted imported rules in
one write (with a `confirm` decision on each created revision, demoting same-key
peers, and an immediate `disable` when `enabled` is false). Duplicate
`(scope, key)` items in one batch are refused.

Operator-only `profile.review.queue` remains suggested-only, ascending-id and
bounded paging with a disclosed commit watermark. Operator-only
`profile.review.agent_confirmed {scope, after_id}` lists active confirmed rules
that agents added while an agent-maintain switch was enabled (`agent_confirmation`
carrying `agent`, optional `session`, `confirmed_at` and `switch`), sorted newest
first; the CLI/IPC also exposes Operator-only `project.agent_maintain {name,
enabled}` (`precept project agent-maintain NAME on|off`), `settings.get`
(`precept settings show`, returning `agent_maintain_personal`, active
agent-confirmed counts and `session_caps`), `settings.agent_maintain_personal
{enabled}` (`precept settings agent-maintain-personal on|off`), and
`settings.session_caps {reset?, max_sessions?, max_items?, max_claims?,
max_constraints?, max_takeovers?, max_decisions?, max_inactive_decisions?}`
(`precept settings session-caps [--sessions N] [--items N] [--claims N]
[--constraints N] [--takeovers N] [--decisions N] [--inactive-decisions N]
[--reset]`, or without flags to read current caps). `Channel::Agent` (`agent`) is
accepted only inside the daemon's `Command::AgentConfirmPreference` writer path
and is refused on Operator mutation requests. `profile.review.inspect
{scope, id, revision}` adds bounded review evidence: `related` and `related_total`
point to suggested or confirmed records in the same scope with the same key or
value. A relation is `duplicate` only when key, value, tags and rule options all
match; otherwise it is `same_key` or `same_value`. At most 12 pointers are
returned, duplicates first, and opening one still requires a fresh exact-revision
inspection. Project-scoped inspections also carry retained project evidence:
`gate_denials` and `last_gate_denial_ms` for that exact key. Global records have no
single-project gate history. Evidence covers only the retained chain, never
claims complete history, and a broken chain refuses the inspection instead of
presenting unverified counts. None of these fields grants decision authority.

Operator-only `import.scan {project}` reads a fixed inventory in the served
project's root: `AGENTS.md`, `CLAUDE.md`, `.claude/CLAUDE.md`, `.cursorrules`,
`.github/copilot-instructions.md`, direct `*.mdc` children of `.cursor/rules`,
direct `*.md` children of `.continue/rules`, direct `*.instructions.md`
children of `.github/instructions`, and direct `*.md` children of
`.claude/rules`. Root AGENTS.md and both CLAUDE.md files produce one candidate per `##`
section or `###` subsection; every other supported file produces one candidate.
Precept's pointer block and fenced headings are handled as for AGENTS.md.
`.precept/rules`, nested instruction files, unknown extensions and recursive
directory walks are never import sources.

The daemon opens the persisted expected root identity, checks every path component
with descriptor-relative no-follow traversal, refuses links and Windows reparse
points, reads regular files only and never accepts a caller-supplied root or
source. One file is at most 256 KiB; a scan reads at most 1 MiB, checks at most
64 direct entries per rule directory, takes at most 16 matching files per
directory, and returns at most 200 candidates and 255 explicit skips. Candidate
values are at most 4096 bytes. The core bounds the candidate/skip payload to
640 KiB, including per-candidate reserve for daemon-added scope and duplicate
state; the daemon refuses a final serialized reply above 640 KiB, and the
Desktop applies the same bound before parsing.

Candidates carry `source`, `kind` (`agents_md`, `claude_md`, `cursor`,
`continue`, `copilot`, `claude`), `title`, optional `description`, `key`,
`value`, tags (`imported` plus the source kind), `rule`, project `scope`, and
`exists` (the Profile already holds that exact key/value suggested or
confirmed). Cursor/Continue front matter supports `description`, `globs` and
`alwaysApply` (Continue also supports `name`); Copilot path instructions support
`description` and `applyTo`; Claude rule files support `description` and
`paths`. The parser accepts a strict scalar/list subset. Unknown fields,
malformed front matter, manual-only activation and selectors that cannot be
represented exactly are skipped. Only literal repository-relative selectors
become `applies_to.paths`; this maps source path activation to Precept's
request-selector filter and does not claim identical auto-attachment behavior.
Globs are never silently widened, narrowed or discarded. Duplicate candidate
value plus rule options keep the earliest source and report the later source as
`duplicate`.

`skipped` entries carry `source`, `title`, a closed reason (`empty`, `too_long`,
`unreadable`, `malformed_frontmatter`, `unsupported_metadata`,
`unsupported_applicability`, `duplicate`, `budget_exhausted`) and an optional
bounded detail. No raw OS error, absolute path, link target or file body is
reported as a skip detail. Nothing is written; source files are not changed.
Precept's own `.precept/rules` is never an import source. The Desktop presents
these candidates for explicit selection and imports them through `import_batch`;
accepting the preview confirms them in one transaction without creating a
repository contract.

Effective context keeps a confirmed, enabled rule unless the request's selector
definitely mismatches its `applies_to` (a dimension the request does not name
keeps it); each projected preference carries `applies_to`, `priority` and
`enforcement` when they are not the defaults. With an empty selector and without
`compact`, output remains the full backward-compatible projection. With a non-empty
`path`, `language` or `task_tags` selector (or `compact: true`), matching rules and
unconditional standing constraints keep their full `value`; non-matching general
rules become compact index entries carrying `id`, `key`, `scope`, `enforcement`,
`tags`, `applies_to` and `body_omitted: true`, readable on demand through
`explain_rule`. The session-start briefing is
index-first for repository rules: within its 12 KiB budget it lists every
applicable rule with its key, title, enforcement, check state and an explicit
full-text pointer. Rule bodies are omitted from the briefing and remain available
on demand in `get_effective_context` under `repository_rules[].text`; shortened
index metadata is marked `index cut`.

### Decision lookup

`precept session decisions <project> [--query <text>] [--all-revisions] [--cursor <token>]`
calls Operator-only `sessions.decisions {project, query?, all_revisions?, cursor?}`.
Omit the query to browse or supply a single substring of the session goal,
decision text or reason. The query must contain non-whitespace text, at most
120 characters and no control characters. Matching trims the query and
lowercases both sides. Text search cannot infer synonyms.

Only retained closed sessions without abandonment qualify. Results omit
carried copies and decisions marked superseded or landed in that session.
The record is an agent report. An independent session can contradict it.
Check the current project and any conflicting sources before acting.

By default the decision's recorded HEAD must match the registered project's
current HEAD. The CLI working directory and the session closing commit do
not select a checkout. Set `all_revisions: true` to include different and
unknown commits. A matching commit does not establish worktree equivalence.

The version 1 reply contains `project`, `level: "reported"`, nullable
`current_head`, `total` matching decisions in scope, `excluded_revisions`
matching decisions outside the revision filter, `decisions` and `next_cursor`.
Each entry has `task_id`, `session_id`, session `rev`, `goal`, `decision_id`,
`text`, nullable `reason`, `at_ms`, nullable recorded `head` and
`revision_relation` (`same`, `different` or `unknown`). Pages return up to
five entries ordered by newest decision time, then session and decision id.
Repeat the same request with `next_cursor` as `cursor` until it is null.
Restart without a cursor on `Conflict` after a result or checkout change.
A malformed cursor returns `InvalidRequest`. Exhaustion applies only to this
search of retained records. It cannot prove a decision was never made.

### AGENTS.md pointer

Operator-only `integration.pointer {project}` reports the served project's
`AGENTS.md`: `exists`, its `sha256`, `state` (`absent`, `current`, `outdated`) or
`malformed` (unbalanced markers), and the exact `block`. `integration.pointer.apply
{project, enabled, expected_sha256}` adds or updates (`enabled: true`) or removes
the block only if the file still has the previewed digest (`null` for absent),
otherwise `Conflict`. The daemon rechecks the expected bytes immediately before
replacement and creates absent files without replacing a concurrent arrival; it
does not serialize unrelated concurrent editors. The block is fixed text between `<!-- precept:begin v1 -->`
and `<!-- precept:end -->`; everything outside the markers is kept byte for byte,
a block-only file is deleted on removal, and writes are atomic and keep the file
mode. Links, non-regular and oversized (> 1 MiB) files are refused. The daemon never
commits. `precept project pointer` exposes both.

### Git exclude block

Qoder's project-local MCP file names this machine's `precept-mcp`, runtime paths
and checkout, so it must never be committed. Operator-only `integration.exclude
{project}` reports the served project's `.git/info/exclude` as the pointer reports
`AGENTS.md` (`exists`, `sha256`, `state`, `malformed`, the exact `block`), plus
`supported` (false for a linked worktree, whose exclude file lives outside the
checkout) and `files`: each covered path (`.qoder/settings.local.json`) with `git`,
how Git treats it: `tracked` (already in the index, so ignore rules no longer
apply), `ignored`, `not_ignored`, or `null` when Git cannot answer. The daemon asks
Git with bounded `ls-files` and `check-ignore` runs that execute no filters, without
the user's global Git configuration, so an exclude file named only there is not
seen. `integration.exclude.apply {project, enabled, expected_sha256}` adds or
removes the block exactly as the pointer apply does: fixed lines between `#
precept:begin v1` and `# precept:end`, each path anchored at the checkout root,
everything else kept byte for byte. `.git/info/exclude` is never committed or
shared, so the block changes only this clone. The Qoder MCP status carries the same
`git` answer for its file. `precept project git-exclude` exposes both.

### Session-start hooks in the agents' configuration

Operator-only `integration.hooks {project}` reports, for Claude Code
(`~/.claude/settings.json`), Codex (`~/.codex/hooks.json`), Kimi Code
(`~/.kimi-code/config.toml`), Antigravity (`~/.gemini/config/hooks.json`), Qoder
(`~/.qoder/settings.json`), Qoder CN (`~/.qoder-cn/settings.json`), WorkBuddy
(`~/.workbuddy/settings.json`), WorkBuddy AI (`~/.workbuddy-ai/settings.json`) and
CodeBuddy (`~/.codebuddy/settings.json`), the harnesses
Precept sets up itself, in the daemon user's home: `file`, `exists`, `sha256`, `malformed` (not the client's JSON object or Kimi TOML configuration), `installed`,
`current` (installed exactly as written now) and the exact `command`, or
`available: false` when no `precept-hook` ships beside `precept-mcp`.
`integration.hooks.apply {project, vendor, enabled, expected_sha256}` adds
(`enabled: true`) or removes the project's one Precept SessionStart handler only
if the file still has the reported digest, otherwise `Conflict`. JSON handlers use
`{"type":"command","command":…,"timeout":10}` in the vendor's event structure.
Kimi instead uses one `[[hooks]]` table with `event = "SessionStart"`, `command`
and `timeout = 10`; each edit removes only matching Precept tables and the result
must parse as TOML with exactly the intended entry. A handler is Precept's
when its command runs `precept-hook` with `--project <name>`; every other key, hook
and their order are kept, the previous file is kept as `<file>.precept.bak`,
writes are atomic, a new file is owner-only. The command passes `--root`, so the
hook prints nothing in sessions outside the project. Codex asks the user to
approve a new hook once. CodeBuddy Code snapshots its hooks at startup, so an
entry written into `settings.json` must be reviewed once in its `/hooks` menu
before it runs. WorkBuddy and WorkBuddy AI keep separate data roots
(`~/.workbuddy` and `~/.workbuddy-ai`) and are managed as separate vendors;
CodeBuddy's CN and international editions share `~/.codebuddy`, so one vendor
serves both.

The same methods take `event: "pre_tool"` (default `session_start`) for the
pre-tool gate entry: its command adds `--event pre-tool`, and its `PreToolUse`
entry carries a tool matcher (Claude Code and Kimi Code
`Bash|Write|Edit|MultiEdit|NotebookEdit`, Codex `Bash|apply_patch`,
Antigravity `run_command|write_file|edit_file|write_to_file|replace_file_content|multi_replace_file_content`,
Qoder and Qoder CN `Bash|Write|Edit|NotebookEdit`; WorkBuddy, WorkBuddy AI and
CodeBuddy `Bash|Write|Edit|MultiEdit|NotebookEdit`).
`event: "post_read"` (the Claude-shaped harnesses — Claude Code, Qoder, Qoder CN,
WorkBuddy, WorkBuddy AI and CodeBuddy; other vendors are `Unsupported`) adds the
stale-document warning: `--event post-read` under `PostToolUse` with matcher
`Read`, listed under `read_hooks`. `event: "pre_compact"` (the same Claude-shaped
harnesses; Codex, Kimi Code and Antigravity are `Unsupported`) adds the work-state reminder
before the harness compacts the conversation: `--event pre-compact` under
`PreCompact`, listed under `compact_hooks`. `event: "prompt"` (the same
Claude-shaped harnesses) adds the memory correction reminder under
`UserPromptSubmit` with `--event prompt` and no matcher, listed under
`prompt_hooks`. `event: "session_end"` (Claude Code, Codex, Kimi Code,
Antigravity, Qoder, Qoder CN and CodeBuddy; WorkBuddy and WorkBuddy AI are
`Unsupported`) adds an off-by-default work-session reminder under `Stop` with
`--event session-end`, listed under `end_hooks`. Precept uses `Stop`, not the
observational `SessionEnd` event, because only documented stop feedback can give
the agent a visible reason and one continuation. Each event can be added, removed or refreshed independently.
These lists describe the adapters Precept exposes. A host can recognize an
event and still have different matchers, input fields or output handling.
An installed entry shows configuration state; delivery depends on the host
running the hook and consuming its output.
Gate entry status is under `gate_hooks`, with `gate` for the project's switch.
Operator-only `project.gate {name, enabled}` turns the gate on or off (off by default;
persisted in daemon state; a project rejoins with it off).

- Operator `builtins.defaults {enable?, disable?}` sets the personal
  default built-in rule IDs for every current and future project. Both optional
  lists take catalog IDs. Defaults start empty. With no changes, it reads the
  current set. Reply is `{defaults: [id]}`.
- Operator `project.builtins {name, enable?, disable?, inherit?}` sets
  explicit on or off overrides or clears overrides to inherit the default.
  Each optional list takes catalog IDs and at least one list must be nonempty.
  Reply is `{name, builtins: [id], overrides: {on: [id], off: [id]}, defaults: [id]}`.
  `builtins` is the project's effective enabled set. Removing the project
  clears its overrides. Unknown IDs and IDs appearing in multiple lists are
  refused by both methods.

Operator read-only `project.list` includes `builtins`, `overrides` and
`defaults` for each project. In the CLI, `precept project builtins NAME` lists
the catalog with the project's effective activation, overrides and defaults.
Use `--enable ID`, `--disable ID`, `--inherit ID` or `--recommended` to set
project overrides. Use `precept builtins defaults` to read the personal
defaults, with `--enable ID`, `--disable ID` or `--recommended` to change them.
Both CLI commands require Profile writes for changes, and reading defaults
directly also uses the write credential. Init and `--recommended` add
`retry-memory-discipline`, `session-handoff-discipline`, `project-memory-upkeep`
and `suggest-lasting-preferences` to the target set, preserving existing
selections unless explicitly changed.

Records carry a **stamp** so review orders them by version, not by time:
`{release, head?}`, the daemon's release and the full commit id the project's
HEAD names, read by the daemon from `.git` inside the pinned root (`HEAD`, or
`.git/worktrees/<name>/HEAD` for a verified linked worktree, then its loose ref
or `packed-refs`; no Git process) and never supplied by a caller.
`head` is absent when it cannot be read exactly (an unborn branch or an
unexpected ref). Evidence entries carry `stamp` (and `activity.list`
returns it); work sessions carry `started_on`, `updated_on` and `closed_on`,
and each item `changed_on` (its creation or last state change); memory notes
carry `written_on` (the current body; each history entry keeps its own) and
`confirmed_on` (the last reaffirmation). Records kept before stamps existed
have none; old evidence entries keep their hashes.

A project's name is its identity: credentials, scoped preferences,
work sessions, memory and evidence are keyed by it. Operator
`project.relocate {name, root}` points a listed project (served or unavailable,
typically after its folder moved) at another root, which must be the canonical
root `project.check` returned and must not overlap another project. The selected
Profile's record moves with it (`relocate_project`, CAS on the project's
revision; `profile.mutate` refuses that command), then the daemon's set; an
unavailable project is served again. Another Profile keeps the old root: when it
is selected later, selection succeeds and `project.list` reports that project as
`moved`, unserved for this Profile, until operator `project.register
{name}` moves the record to the daemon's pinned root (the same CAS command;
`project.register` otherwise records a project the Profile does not name). Switches, the name and every scoped record
stay. Integration entries still carry the old `--root`: `integration.refresh`
reports them outdated until the operator applies it. Operator-only
`project.label {name, label}` sets the display name `project.list` reports as
`label` (1–64 characters, trimmed, no control characters; `null` or the name
itself clears it). It is daemon-private presentation, never an identity, and it
resets when the project is removed. Agent and operator `context.get` include the
optional `project_label` when one is set (including the context slice embedded in
`session.start`), while `project` remains the stable key. Session-start briefing
headings prefer the sanitized single-line label and otherwise use `project`.

Agent `gate.check {tool: "shell", command}` or `{tool: "write", paths}`
(repository-relative, at most 32) answers `{decision: "allow", gate: "off"}`
while the gate is off. Otherwise it reads the committed rule files first, then
evaluates enabled built-in hard guards not replaced by a repository rule of the
same key, and answers `deny` with `reason` and `rule {id, key, file}` when a
hard rule's guard matches (for a shell `deny`, repository or built-in alike: its
tokens appear consecutively in the command, or one segment between `;`, `&&`,
`||` and `|` runs the same program, after `sudo`/`env`-style wrappers and
`NAME=value` prefixes, with the guard's other words in order and each of its flags
anywhere, short flags compared as letters (`-fd` = `-df` = `-f -d`) and a long flag
also as `--flag=...`; a `deny` starting with `|` needs a piped segment; a trailing
`/` and `$HOME` are normalized and `sh -c`/`eval` scripts are matched too; for a
write, a path equal to, or under, one of its `paths`), else `allow`.
Uncommitted repository rules never deny. Each answer while the gate is on is a
`gate` entry in the project's evidence chain with outcome `allow` or `deny`; a
denial also records the rule's key. An answer while it is off mediated nothing
and is not evidence; the Desktop's Agents page and Diagnostics report a gate hook
installed while the gate is off, and Diagnostics flags enabled built-in hard
guards while `project.gate` is off. A denial
carries `repeat`, the number of this rule's denials in the project in the last
24 hours including this one; from the second, `reason` adds that the agent should
stop retrying variations and follow the rule or ask the developer. Agent and
operator `context.get` add `gate_denials` (at most five rules denied in the
last 7 days: `rule`, `count`, `last_ms`, most frequent first), which the
session-start briefing renders as **Recently blocked**; `activity.list` events
carry `rule`, and the Sessions page shows it beside a denial.

Hook and MCP statuses also carry `broken` (the installed entry starts a program
that no longer exists) and, for hooks, `installed_command`. Operator-only
`integration.refresh {}` lists every Precept entry, across served projects,
vendors and events, that is installed but not what this installation writes now
(typically after the programs moved): hooks as `{vendor, project, event, file,
from, to, broken}` with `hook_files` (each vendor file's digest) and MCP entries as
`{client, project?, file, broken, sha256, legacy_user_sha256?}`. Qoder and Qoder CN
MCP entries are project-local, so `project` names their registered root and
`file` is project-relative. Operator-only `integration.refresh.apply {hooks:
{vendor: sha256}, mcp: [{client, project?, sha256, legacy_user_sha256?}]}`
rewrites exactly those entries, one write per physical file with
`<file>.precept.bak`, if every file still has its previewed digest (otherwise
`Conflict`), and answers `{updated}`, the number of previewed entries that
changed. A shared project file is written once even when both Qoder clients appear
in the batch, and a Qoder user settings file whose hooks are rewritten drops its
old MCP entry in that same write. CLI: `precept agent-entries
[--update]`.

Operator-only `integration.mcp {project?}` reports, for Claude Code
(`~/.claude.json`, `mcpServers`), Codex (`~/.codex/config.toml`,
`[mcp_servers."precept"]`), Kimi Code (`~/.kimi-code/mcp.json`, `mcpServers`),
Antigravity
(`~/.gemini/config/mcp_config.json`, `mcpServers`), Qoder and Qoder CN
(`<project>/.qoder/settings.local.json`, `mcpServers`), WorkBuddy
(`~/.workbuddy/mcp.json`, `mcpServers`), WorkBuddy AI
(`~/.workbuddy-ai/mcp.json`, `mcpServers`) and CodeBuddy
(`~/.codebuddy/mcp.json`, `mcpServers`): `file`, `project?`, `cwd?`, `server`,
`exists`, `sha256`, `malformed`, `installed` and `current` (the entry starts this
daemon's `precept-mcp` exactly, including `--agent <client>` on user-level entries
and `cwd` without `--agent` on Qoder's shared project-local entry) and `legacy` (older
per-project `precept-<name>` entries launching `precept-mcp`), or `available:
false` without `precept-mcp`. Qoder and Qoder CN require `project`; they share one
physical `precept` entry in that project's `.qoder/settings.local.json`, with
`cwd` set by the daemon to the canonical registered root and no `--agent`. Their status also
carries `legacy_users` (keyed by `qoder` and `qoder_cn`, each with `file`,
`sha256`, `installed`, `malformed`, `legacy` and optional `error`) for the old
user-level entries in `~/.qoder/settings.json` and `~/.qoder-cn/settings.json`.
`migration` is `pending` while any old entry or unreadable user config remains,
and `migration_errors` names the failed cleanup. Refresh includes current Qoder
entries whose migration is pending so the normal update action can retry it.
WorkBuddy and WorkBuddy AI require the operator to trust a newly written MCP
server in their connector settings; Precept writes only the entry. CodeBuddy Code
prefers `~/.codebuddy/.mcp.json` over `~/.codebuddy/mcp.json` when the former
exists; Precept manages `mcp.json` only, so an existing `.mcp.json` has to be
merged by hand.
`integration.mcp.apply {client, project?, enabled, expected_sha256,
legacy_expected_sha256?}` adds, updates in place or removes the one `precept`
entry, and removes the legacy entries, if the file still has the reported digest,
otherwise `Conflict`; an exact entry with no legacy entries is left untouched.
JSON files keep every other key and their order. Codex's TOML is edited as text:
only Precept's own table goes or comes, other tables and their comments stay, and
the result must parse with exactly the intended entry, else nothing is written
(an inline `mcp_servers = {…}` is refused). Backups and atomic writes as for
hooks, except that the replaced Qoder project file is kept in the daemon's private
state (`qoder-mcp-<project>.json.precept.bak`), never as a file in the checkout.
Qoder's project file is written through the pinned repository writer with
an expected-byte recheck and no-follow traversal; only then is the old user-level
`precept` entry removed, guarded by `legacy_expected_sha256` (a map keyed by
`qoder` and/or `qoder_cn` to the previewed digest or `null`), while hooks and
unrelated settings stay. The two files are not one transaction: if that cleanup
conflicts, the project change remains and the answer reports `migration:
"pending"` with the cleanup error. A later status read keeps that pending state,
and `migration_written` names only user files this apply actually changed; a
failed cleanup never contributes a reusable digest. Project-local Qoder MCP is
same-host only; a Windows client connected to a WSL daemon cannot use a Linux
`cwd`.

### Profile export and import

`precept profile export --out FILE` writes every preference of the selected Profile
(personal scope and each served project) and the served projects (`name`, `root`)
to a new owner-only file (never
overwritten): versioned JSON `precept-profile-export` v3 with scope, key, value,
rule options, enabled state,
tags, origin and source status per record. With `--with-memory` it also carries
the served projects' memory (project, kind, title, body, pinned), cautions,
lessons and attempts only; `--with-environment` adds this machine's environment
notes. Export omits replaced and disputed notes. Work sessions are not carried.
`precept profile import FILE --preflight` is a
read-only, redacted plan. It reports source format/version,
destination Profile binding/schema and commit watermark, planned project
registrations (existing `unregistered` projects or `export.projects` roots that
pass `project.check`, omitting paths), every record's original
`file_index` and planned action, duplicates/other skips, unserved projects,
retired `environment`-scope omissions, environment-memory omission and
per-note memory changes. It exposes no preference values, memory bodies, paths, credentials or raw errors. The plan is not a transaction: operation
receipts are not readable by preflight, and apply-time authority/capacity/storage
refusals remain authoritative.

`precept profile import FILE --operation-prefix P` first registers any projects
named by the export whose roots pass `project.check` (or that are already listed
as `unregistered`) and lists missing or refused roots in `projects_skipped`, then
imports each entry through
one write per record (`<P>-<file_index>` operation ids, so an uncertain write
can be retried exactly): exported `confirmed` rules are created confirmed in one
transaction via `import_batch` (preserving `enabled: false` as an immediate
disable), while exported `suggested` rules remain suggestions for review. Import
reruns preflight and refuses a changed destination binding, project set, records,
memory or commit watermark before its first write. It skips other statuses,
records the Profile already holds (same scope, key, value and tags) and project
records whose project is not served.
Records of the retired `environment` scope are skipped (`file_index`, reason
`environment`). Memory notes go to the projects the daemon serves through
`memories.import` (reported per project; a project it does not serve is
`not_served`), never through review. Version 1 files (before rule options) still
import, with the defaults.
This explicit versioned export/import moves preferences across non-adjacent
Profile schemas or machines; the daemon automatically upgrades the immediately
previous release line's Profile at startup.

Before an in-app Desktop update replaces binaries, the Desktop requests
operator-only `profile.export {}` from the running daemon. The daemon writes an
owner-only `precept-profile-export` v3 JSON file (personal and served-project
preferences and served projects) into its private state directory named
`profile-export-<from_version>-<YYYYMMDDTHHMMSSZ>.json` (with `-<n>` if needed,
never overwriting) and returns `{file, from_version, created_at, rules,
projects}` without exposing absolute paths. On startup, operator-only
`profile.export.pending {}` checks whether the selected Profile was upgraded or
is empty and an older-version export with unimported rules exists in the state
directory, returning `{export}` (or `{export: null}`). Operator-only
`profile.export.import {file, binding, operation_id, selected_indexes}` verifies
the Profile binding, registers eligible projects, confirms selected exported
`confirmed` rules via `import_batch` (preserving `enabled: false`), suggests
exported `suggested` rules, leaves the export file on disk, and returns
`{file, confirmed, suggested, skipped, projects_registered, projects_skipped}`.

### Personal preference sync

Personal sync moves only confirmed `global` preferences, including disabled
records, through manual encrypted files. It never carries project preferences,
repository rules, memory, work sessions, credentials, Desktop settings or local numeric
preference ids. There is no listener, account, cloud service, folder watcher or
automatic retry.

Operator `profile.sync.status` and `profile.sync.invitation` read the selected
Profile's private sidecar. `profile.sync.preview {envelope, passphrase?,
expected_binding}` also requires the expected Profile id and generation; the
daemon checks them before decrypting. `profile.sync.init`, `profile.sync.pair`,
`profile.sync.trust {invitation, expected_owner_fingerprint,
expected_invitation_fingerprint}`, `profile.sync.revoke {device_id}`,
`profile.sync.rotate`, `profile.sync.reset {confirm}`,
`profile.sync.export {recipient?, passphrase?, keys?}`,
`profile.sync.abort {operation_id}` and `profile.sync.apply` are Operator writes
bound to the selected Profile (`expected_binding`, or the selected one when
omitted). A request bound to another Profile is refused, so a stale request is not
sent to a newly selected Profile. These operations change identity, trust or clock
state; abort does not require the original envelope or passphrase.
Pairing verifies the invitation signature and the operator's out-of-band owner
and complete-invitation fingerprints. The invitation fingerprint binds the
owner, device id, age recipient and signing key; the owner fingerprint alone is
not device authentication. Only the public age recipient and signing key are
shared; private identity material stays daemon-side and passphrases remain
user-supplied.
Reset is an explicit replacement of sync identity, trust, clocks and tombstones;
it does not change Profile preferences. Rotation keeps the device id; peers must
explicitly revoke the old invitation before trusting its replacement keys.

`profile.sync.export` returns a typed `precept-personal-sync` v1 envelope containing
only standard armored age ciphertext. The encrypted payload contains the versioned
bundle, sender header and its Ed25519 signature; no sender metadata or signature
is written outside the age file. Clients save the age bytes directly as `.age`,
without a JSON envelope or archive layer. Import accepts bounded standard binary
or armored age files and refuses JSON files. Automatic
mode encrypts to the chosen paired device; passphrase mode uses scrypt and still
requires a valid signature under the enclosed signing key. Recipient-key imports
additionally authenticate that key against established trust. Files are written by the client,
never implicitly overwritten by the daemon. At most 50 keys are exported per
bundle; larger sets require an explicit key selection. The sidecar tracks at most
500 keys, 15 trusted devices, 5000 applied-entry records and 4096 operation
records, and is capped at 4 MiB.

`profile.sync.preview` decrypts with the local daemon-held age identity or the
supplied passphrase and verifies the enclosed signature and bundle consistency.
Recipient-key mode requires owner/device/signing-key trust. Password mode permits
an independently initialized sender and owner without creating persistent trust;
the operator must review and explicitly apply the exact decrypted contents. A
signature under an enclosed key is integrity evidence, not authenticated sender
identity. Known revoked devices or changed signing keys are refused in either
mode. Preview returns the
bounded comparison, selectable entries, conflict resolutions, exact local
versions and destination commit. Equal-clock drift and concurrent edits are
conflicts; absence never means deletion. Only explicit tombstones delete.
Keeping local or merging manually creates a clock that dominates both inputs.

`profile.sync.apply` is an Operator write and accepts an
immutable operation id, the original signed envelope and optional passphrase,
plus compact previewed local version references, selections and destination
commit. The daemon reopens the age ciphertext and verifies the enclosed signature on
every new apply and pending retry, then rechecks the applicable recipient-trust
or explicitly reviewed password-import boundary; plaintext bundle substitution is not accepted.
It persists a pending record before calling the writer, rechecks destination
state, and commits compact typed `apply_personal_sync` changes only when Profile
content changes. A writer receipt finalizes the sidecar. Recovery first looks up
the exact original writer request digest: a committed receipt settles across
restart epochs, while a proven-uncommitted request may be rebound
only when the destination commit is unchanged. Uncertain results still require
an identical retry; a changed destination safely abandons the pending operation.
Revocation blocks new imports but permits an already admitted pending operation
to settle. Clock-only/no-op applications are Operator writes but do not invent
a Profile receipt. Direct `profile.mutate` use of the internal sync command is refused. A
stale destination commit or local digest refuses the whole apply. Partial
selection is recorded per `(bundle_id, key, digest)`, so skipped entries can be
imported later.

The Windows→WSL bridge carries these typed Control/ProjectWrite operations with
a 1 MiB client→helper frame limit, matching native IPC. Tokens never cross the
bridge, and the helper does not decrypt files or approve mutations.

The `precept sync` CLI exposes `status`, `init`, `invitation`, `pair`, `trust`,
`revoke`, `rotate`, `reset`, `export`, `preview`, `apply` and `abort`. Invitation
files use `precept-personal-sync-invitation` v1 and contain only public identity
material plus the complete-invitation fingerprint. Pair/trust refuse a file whose
embedded fingerprint, supplied fingerprint or owner fingerprint does not match.
An explicit export initializes missing sync identity as part of that write; the
CLI and Desktop also initialize missing identity through an Operator write before the
first import preview. Existing identity and Profile preferences are preserved.
The default Desktop workflow enters passwords directly in masked native fields;
the headless CLI retains private `--passphrase-file` inputs. Decryption, preview
and apply have a 25-second server computation budget and a 30-second client
response budget, without weakening the password work factor.

Export accepts exactly one of `--recipient DEVICE_ID` or
`--passphrase-file FILE`; preview/apply read passphrases only from private files,
strip one trailing line ending and preserve other whitespace. Output files are
new private files and existing paths are refused before a mutating export/init.
Preview selects non-conflicting entries by default. Repeatable `--key` narrows
that set; conflicts require `--accept-conflicts` or a versioned per-key resolution
file (`accept`, `keep_local`, or `manual` with complete content). Unknown and
duplicate keys are refused.

`precept sync preview ENVELOPE --out PREPARED.json` writes the client-side
`precept-personal-sync-prepared` v1 template. It preserves the original signed
envelope, expected Profile binding, compact local versions, sender/device ids,
destination commit and exact selections; it never stores a passphrase. A prepared
file cannot be applied to another Profile. `precept sync apply PREPARED.json
--operation-id ID [--passphrase-file FILE]` submits those immutable inputs. An
uncertain result is retried with the identical template, operation id and
passphrase. The CLI includes the operation id in mutation error output.

## MCP stdio

The Rust `precept-mcp` binary uses newline-delimited UTF-8 JSON-RPC; stdout contains only
protocol output and failures are sanitized. One `precept` server, started with
the runtime directory, endpoint and optional `--agent NAME` (a wire name in the
agent catalog), serves every registered project: it binds to the
project whose registered root—or a daemon-verified linked Git worktree of it—holds
the session's folder. The server captures its launch directory once.
A project-local server configuration can supply that directory as `cwd`.
Changing folders requires a new server process. Client roots, notifications
and tool arguments cannot select a project. Unbound calls retry resolution
of the original directory so registration can take effect without a restart.
To find the project it asks each published agent capability `project.worktree
{path}` and then uses only the matching capability. The reply is `{served:
false}` or `{served: true, project, kind, root_depth, worktree?}`. `kind` is
`main` or `worktree`, and `root_depth` is the number of parents between the
supplied folder and the checkout root.
Linked worktrees are verified strictly from the registered root's
`.git/worktrees/<name>/gitdir` registry (bounded to 64 entries) and the
worktree's `.git` file pointing back to `<main>/.git/worktrees/<name>`. The
entry's `commondir` must resolve to the registered checkout's `.git` directory.
Links, reparse points, mismatched entries, bare repositories and submodules
are refused. A nested Git marker ends the enclosing checkout's scope. When bound to a
linked worktree, `precept-mcp` attaches that canonical worktree path on every
daemon request and the daemon re-verifies it on every request (`ScopeMismatch`
once removed, causing `precept-mcp` to return the unbound error on each call).
In a linked worktree, briefings, `get_effective_context`, repository
rules and contracts, HEAD/branch/worktree-clean facts and claim stamps come from
the worktree's checkout—with `context.get` reporting `worktree {folder, branch}`
(folder name only, no private path)—while memory, work sessions,
suggestions and grants remain shared on the project. Unbound, every tool answers
that the folder is not part of a registered project (or linked Git worktree of
one). Tool arguments cannot change scope. Each tool call reloads
only the bound project's currently published agent capability, so a daemon
restart does not require a new MCP stdio session. Requests are never replayed
automatically; a call made during the restart can fail and be retried explicitly.

Binding therefore requires the harness to deliver the session folder through its
launch directory or server configuration. Successful `daemon.health` starts
record `binding_source` as `cwd` or `config` without the folder. Activity
retains historical `roots` counts and leaves absent sources unknown.
Precept writes the Qoder and Qoder CN MCP entry at project scope
with `cwd` set to the registered root; Qoder then starts `precept-mcp` in that
folder. The entry is project-local and the
`cwd` is derived by the daemon, never supplied by a tool call. Hooks still receive
the project and root explicitly and read the session `cwd` from their input.

Tools: `get_effective_context` and `explain_rule` (read-only), and `suggest_rule
{scope: project|personal, key, value, tags?, applies_to?, enforcement?,
replaces?}`, which calls agent `preference.suggest`. Agent-only read-only RPC
`project.capabilities {}` returns `{propose}` for the credential's own project;
Operator credentials and all fields are refused. Discovery reloads the current
project credential. With `propose`, all 12 tools and the `tidy-memory` prompt
are available. Without it, or if the capability cannot be established, only
`get_effective_context` and `explain_rule` are listed. Memory and session reads
also require `propose`. Refresh the list after permission changes or late
registration. Clients that cache the list may need to reconnect. Tool order is
stable within a grant. The daemon authorizes each call independently. Capability
queries do not count as agent activity or work-session evidence.

With `replaces` (the id of a
confirmed rule of that scope, from `get_effective_context`; else `NotFound`) the
suggestion is an update of that rule: it takes its key and, when not given, its
tags, where it applies, priority and enforcement; `key` may be left out.
Confirming it demotes the rule it updates. The daemon accepts it only when the
operator allowed suggestions for the project (`project.propose {name, enabled}`,
Operator; `precept project suggestions NAME on|off`; off by default, listed as
`propose` in `project.list`) and a Profile is selected; otherwise
`Unauthorized` or `Unavailable`, and nothing is queued. By default the record is
created as `suggested` with origin `agent` (an untagged one is tagged `agent`;
priority 0). When the operator also turned on the matching opt-in switch
(`project.agent_maintain` for `scope = project`, or
`settings.agent_maintain_personal` for `scope = personal`; both off by default,
not recommended), a **new** **advisory** rule (not `replaces`, no `hard`/`verify`
enforcement, and not sharing a key with an existing confirmed rule in that
scope) is created directly `confirmed` (`channel = agent`) with agent, session,
timestamp and switch provenance (`{"status":"confirmed","id":...,"switch":...}`).
Valid `replaces`, `hard` and `verify` proposals always go to operator review
as `suggested`, even with the switch enabled. Automatic confirmation of a new
advisory rule on an existing confirmed key returns `Conflict`. The same scope,
key and value already suggested
or confirmed is `Conflict`. There is no separate per-run or waiting-queue count
limit. The tool's reply says whether the rule is confirmed under the opt-in
setting or waiting as a suggestion, and whether to retry. Each call is in the
activity log as `suggested` with its outcome.

`explain_rule {key, selector?}` calls agent `context.explain` (also operator
`context.explain {project, key, selector?}`, CLI `precept explain PROJECT KEY
[--agent --path --language --task-tag]`): every Profile rule of that key in the
project's scopes, any status, and every repository rule file of that key, each
with `outcome` (`delivered` or `not_delivered`), `reason` (`delivered`,
`constrains_values`, `not_confirmed`, `switched_off`, `does_not_apply`,
`replaced_by_repository_rule`, `value_not_allowed`, `conflict`, `outranked`,
`uncommitted`) and a short `detail`, computed from the same projection
`context.get` serves. A key on `context.get`, or documents on
`context.explain`, is `InvalidRequest`.

Operator `context.resolve {project}` answers the same question for every key
the project's agents could receive at once, without a request's selector: each
key that has a confirmed Profile rule in the project's scopes, a repository rule
file, or an enabled built-in rule (`source: "built_in"`), as `{key, rules}` with
each rule worded as `context.explain` words it but without its `value`, plus
`contract_status` and `complete` (false once the reply would describe more than
2000 rules). It is read-only and operator-only; an agent credential gets
`Unsupported`, and any other field is `InvalidRequest`.

Work sessions: `start_session {goal?, conversation_id?, task_id?, delegated_by?, resume_session_id?,
continues_session?, expected_rev?, items?, constraints?, include_context?, selector?}`,
`update_work_state {session_id, expected_rev, goal?, operations?}`, `close_session {session_id,
expected_rev, outcome?, summary?, claims?, operations?, carry_open_items?, client_usage?}` and `get_work_session {session_id}`
call agent `session.start` / `session.update` / `session.close` / `session.get`.
They are accepted only where the operator allows the project's agents to write
(`project.propose`) and never touch the Profile. Each
`precept-mcp` process generates one random conversation key (`mcp-<16 lowercase
hex>`) at start and sends it as `conversation` on `start_session` and
`get_effective_context` whenever the caller omits `conversation_id` (an explicit
`conversation_id` always wins). For recovery, pass the original conversation id
to `get_effective_context` (1–128 characters, no control characters).
The read returns a hint for a unique open match in `work_hint.conversation_session`
without changing ownership. Missing or ambiguous matches yield null. Inspect the matching session with `get_work_session`
before retrying a failed write. A missing hint does not authorize switching to
a different session. A start with a conversation id returns the
agent's open session for it. `resume_session_id` explicitly resumes an open or
waiting-for-pickup session in the same project and requires its `expected_rev`. With a
conversation id it also binds the session to that conversation. Omitting the
goal on explicit resume preserves that session’s current goal.
`continues_session` (with `expected_rev`; `goal` optional, defaulting to the old
session's goal) atomically closes the old open or handed-over session as
`handover`, starts a new open session carrying its open items (as `continues`
links, with completed dependencies filtered out and unfinished dependencies
retained), its constraints
and its most recent active decisions (at most `max_decisions`, default 24, marked `carried: true`; older,
superseded and landed ones stay readable in the old session), and sets mutual `continues_session` /
`continued_by` pointers on the two sessions. Carried decisions stay active and
can be superseded but do not count toward the new session's active cap. A stale `expected_rev` returns `Conflict`.
An already-continued session stays readable and cannot be resumed or continued
again. A fresh start without `task_id`, `resume_session_id` or `continues_session` creates
an implicit open Task with the session goal and initial constraints, attaches the
session to it and returns its `task_id`. `task_id` attaches a new session to an
existing open Task; continuation and in-place resume stay on the owning Task and
surface its constraints first. Closing the only remaining open session of an
implicit Task as `done` completes that Task in the same write; `handover` keeps it
open. Operator stale-session abandonment abandons an implicit Task when the closed
session was its only open session. Tasks are coordination records. MCP has
no standalone Task creation, delegation or Task lookup tool.

For work spanning conversations, use handover and explicit continuation while
the problem remains open. For parallel delegated work pass the open parent's
session id as `delegated_by` together with its `task_id` and a distinct conversation.
This records a reported relationship on a fresh session. It cannot reparent
an existing session, resume or continue one. Closing a child does not close
an open parent. Deleting or evicting the parent clears the reference.

`include_context: true` adds the scoped applicable context slice to the start reply:
matching full rule bodies, compact indices for other rules, active Task constraints
and the memory index. Its optional `selector` has the same meaning as on
`get_effective_context`. This is the single-call startup path for multi-step work;
read-only work without a session calls `get_effective_context(selector)` directly.

Each
start replies with `relevant_notes`, up to
three `{id, kind, title}` entries matched against the goal and item text using
lowercase ASCII words and overlapping CJK character pairs. Matching titles
count double, with ties ordered by note weight. The list excludes fading,
resolved, replaced and disputed notes. The MCP reply tells the agent to recall
any candidate it intends to rely on. An open session lasts across the turns of one
conversation: record progress with `update_work_state` at the end of a turn that
leaves the goal open, and call `close_session` when the goal is finished (`done`) or
another agent or conversation should continue (`handover`). Record new user
constraints with `constrain` as the user states them. Optional fields may be omitted, not
explicitly `null`. The session's `goal` is the large objective; work is a flat
list of at most `max_items` (default 36) items, not a parent/child tree.

A work item is `{id, text, kind, state, depends_on?, owner?, blocked_reason?,
continues?}`. `continues` (`<session id>/<item id>`) names an item of another
session in the project that this one carries on, instead of a copy; that item's
answers then list it under `continued_in` (`[{session, item, state}]`). An
unknown or own-session target is refused.
`kind` is `milestone` or `task` (default `task`); `state` is `todo`, `doing`,
`blocked`, `deferred` or `done` (default `todo`). Ids are stable lowercase labels
(letters, digits and hyphens, at most 24 characters; assigned when omitted),
unique within the session. Text and blocked reasons are at most 200 characters;
owners are at most 64. Dependencies may name items in any state of the same
session, never the item itself, and must form an acyclic graph. A blocked item
requires a reason; other states reject one.

`update_work_state` and optional `close_session` `operations` apply ordered single-item operations atomically instead of
replacing whole lists: `add {item}`, `update {id, text?, kind?, depends_on?,
owner?, blocked_reason?}`, `start {id}`, `complete {id}`, `defer {id}`,
`block {id, reason}`, `reopen {id}`, `remove {id}` and `ack_constraint {text}`.
`ack_constraint` records the calling agent and time on the matching Task constraint,
is idempotent once acknowledged, and never promotes it beyond agent-reported
`acknowledged`; `constrain {text}` also acknowledges an identical existing Task
constraint. Neither operation asserts independent verification. Repeating a transition
when the item is already in the requested state is an idempotent no-op with a
change note and warning: this covers `complete` on done, `start` on doing,
`defer` on deferred, `reopen` on todo, and `block` on blocked with the same
normalized reason. It does not bypass validation or revision checks. Otherwise
`start` accepts todo,
blocked or deferred items; `complete` accepts any non-done item; `defer` and
`block` reject done items until reopened; `reopen` accepts done, blocked or
deferred items. Initial and added items inherit the calling client as owner when
one is known and no owner is supplied; an explicit owner is preserved. Starting
an unowned item also claims it for the calling client. Outcome `done` is refused
while any item is todo, doing or blocked (`InvalidWorkState` at `items`, naming
their ids and states). Finish, defer or remove them, or hand over. A handover returns doing
items to todo and keeps the unfinished work waiting. It refuses with
`InvalidWorkState` at `items` if any todo, doing or blocked item has had no
item operation since session start or the latest explicit takeover. The error
lists those item IDs and states, and the refusal leaves the revision intact.
Update the items that need changes, then close with the latest `expected_rev`.
Set `carry_open_items: true` on that handover to acknowledge the remaining
untouched items at that revision. Adding or updating an item reconciles it;
changing a constraint, recording a claim or updating the goal does not. The
explicit acknowledgement can also accompany the initial handover request.
On close, `operations` and final `claims` are applied before the done/handover
checks and before attached evidence is computed. Any operation validation
failure or stale `expected_rev` leaves the open session and its revision
unchanged; otherwise the close and all final updates persist in one write.

Updates, closes and explicit resumes require `expected_rev`; a mismatch is
`Conflict`, never a silent overwrite. Work-state validation failures are
`InvalidWorkState {field, reason}` with a redacted field path such as
`operations[0].id` or `items[2].depends_on`. A refused item transition identifies
the item and its current state, plus allowed destination states or the unfinished
dependencies to complete. The MCP tool reports this guidance in its error text.
Bounds:
goal 500 characters, summary 1000, and operator-configurable `session_caps`
(kept in daemon-private state via `settings.session_caps`, with defaults and
inclusive ranges): `max_sessions` 1–200 (default 20; closed or continued ones are
dropped oldest `updated_ms` first, with deterministic id tie-breaking, before any
active session; routine retention never drops an open session or an unpicked
handover, and a fresh start is refused with `InvalidWorkState` at `max_sessions`
when every slot is active). A continuation at a full cap remains valid because
its predecessor becomes continued and therefore eligible for eviction. `max_items` 1–200
(default 36 items per session), `max_claims` 1–200 (default 24 distinct checks
per session), `max_constraints` 1–64 (default 8 per session), `max_takeovers`
1–64 (default 16 per session), `max_decisions` 1–200 (default 24 active
decisions per session), and `max_inactive_decisions` 0–200 (default 24
superseded or landed decisions retained). Lowering a cap keeps existing
persisted sessions above that cap readable while refusing new additions past
the lower cap; updates to existing items, replacing an existing check's claim,
and superseding or landing an active decision remain allowed. A
closed or handed-over session takes no updates (`InvalidTransition`). The
MCP error explains how to resume a handed-over session or start a new one.
An unknown id is
`NotFound`. The daemon-private
`sessions-<project>.json` store uses format 3 with `tasks`, `sessions` and
`archived_tasks`. A format 2 file is completely parsed and validated in memory,
then upgraded once: continuation chains become one Task each, unlinked sessions
become implicit Tasks, a non-overwritten owner-only `.v2.bak` sibling is created,
and fsynced format 3 output atomically replaces the original. Any failure before
rename leaves the original format 2 untouched. Format 1 and other formats are
refused. Active open Tasks are capped by `max_sessions`; a fresh Task/Session is
refused when all active slots are occupied. Hot sessions are also capped by
`max_sessions`, with closed or continued sessions evicted oldest-first and their
completed or abandoned Tasks compacted into `archived_tasks` (at most 100, oldest
`closed_ms` dropped first). Active open Tasks and their sessions are never silently
evicted. If trimming the oldest summaries alone lets the file fit the 4 MiB
limit, the daemon does so before evicting another detailed session.
This is not a Profile schema
migration, and Profile export does not back up Tasks or sessions.

**Handover, constraints and claims.** A conversation works in one session at a
time; a session spans conversations and clients only by explicit takeover.
States: `open`, `handover` (waiting for pickup) and `closed`. A handed-over
session that a newer one continued (`continued_by`) waits for no one: it is not
resumable or offered as a candidate, and the Desktop shows it as Continued,
finished like a closed one. `close_session`
takes `outcome` `done` (default; final) or `handover`; a handed-over session
takes no updates until an explicit resume (`resume_session_id` with
`expected_rev`), which reopens it and appends a takeover `{by, at_ms, on, from,
conversation?}` (at most `max_takeovers`, default 16). A resume with a conversation id rebinds the session
to that conversation, so the one that handed it over no longer finds it as its
own; it is refused while that conversation has another open session. A resume
without one keeps the binding. A start without a resume target replies with `candidates`: up to
five sessions waiting for pickup or open in other conversations, newest first;
the agent chooses, nothing is merged. `constraints` (at most `max_constraints`, default 8, 200 characters
each; set at start, changed by `constrain {text}` / `unconstrain {text}`) say
what the work must not do or must keep; they are descriptive and never
enforced or granted. Repeating an identical active constraint after trimming is
an idempotent no-op with a change note and warning rather than a duplicate or an
error. `claim {claim}` records a check as it happens, and
`close_session` takes final `claims`: `{id?, check (120), status (PASS, FAIL,
SKIPPED, NOT_RUN), reason? (200; required for SKIPPED and NOT_RUN), item?,
scope? (120), reverifies? (<session id>/<claim id>), ran_on? (lowercase commit
hash, 7 to 64 characters)}`, at most `max_claims` (default 24) distinct checks per session. Recording a
claim whose `check` text equals an existing claim's replaces that claim in place
and increments `runs`. Its id stays stable for `reverifies` references.
A claim is always level `reported`; there is no argument that sets a level. The
daemon stamps it with the release, HEAD and the worktree (`clean`, or `dirty:`
and the bounded fingerprint) at that moment. `ran_on` is the agent's statement
of the commit the check ran on, for a check recorded after HEAD moved; it is not
checked against Git. `decide {decision}` records a decision the developer made
during the work: `{id?, text (200), reason? (200), files? (at most 8
repository-relative paths, no `..`), item?, supersedes? (<decision id>)}`, at
most `max_decisions` (default 24) active decisions per session, stamped with the release and HEAD.
Passing `supersedes` marks an earlier active decision in the same session as
superseded (`status: superseded`, `superseded_by`) and no longer counts toward
the active cap. `land {id, files?}` reports that an active decision now lives
in its contract files (`status: landed`, `landed {at_ms, on}`): `files` adds to
the ones it named, at least one in total, at most 8; a landed decision leaves the
active set, frees its place and is not carried into a continuation, and it can
be neither landed again nor superseded. Up to `max_inactive_decisions` (default 24) superseded or landed decisions
stay readable; the oldest drop beyond that. Superseding or landing a carried
decision does not free a place under the cap. Errors at any session cap (items, constraints, claims,
decisions) state the configured cap and name `start_session` `continues_session`.
`session.update` (`update_work_state`) returns a compact reply containing only
the session and Task correlation IDs, new revision, one line per change (`changes`), and warnings (`warnings`):
one summary for earlier claims that are no longer current, individual stale
claims touched by this update, and caps near—preserving the first sentence
format (`Session \`id\` (status, rev N).`) without repeating the full session JSON.
`start_session`, `close_session` and `get_work_session` keep returning the full
session state, including the correlation keys `id`, `task_id`, `conversation`,
`started_ms`, `closed_ms` and `agent`. `close_session` also accepts an optional
`client_usage` object with `model` (at most 80 characters, no controls),
`input_tokens`, `cached_input_tokens`, `output_tokens` and `cost_usd_micros`
(non-negative integers), optional `source` (at most 48 printable ASCII
characters, naming client-side provenance such as `claude_otel`, `codex_json` or
`self_reported`) and optional boolean `cost_estimated` (distinguishing an
API-equivalent subscription estimate from billed cost); it is client-reported,
persisted on the session for offline correlation and never independently
verified by Precept.

Report only known values. With a known initial `model`, optional `model_changes`
lists up to 16 subsequent model labels in order, each nonempty, trimmed,
at most 80 characters without controls and different from its predecessor.
Returning to a previous model is valid. A report replaces the previous report
for that session on another close. Provide whole-session totals for this
session alone. Set `includes_children: true` if the numbers include descendants.
These inclusive reports are excluded from sums to prevent double counting.
Omit numbers when scope is unknown. No model calls or transcript reads are
performed. A decision is the agent's report, level `reported`:
it records a choice and authorizes nothing; the contract files it names are
where the decision actually lands. At close (either outcome) the
daemon attaches `attached {at_ms, on, observed, enforced, verified}`: the
session's own requests in the evidence chain by kind (observed), the project's
gate denials by rule since the session started (enforced; the hook names no
session), and the committed rule checks evaluated at that commit (verified,
`{rule, status, passed, total}`). Session answers mark every claim with
`level` and `currency` against the checkout now: `current`, `moved` (another
commit), `worktree_changed` or `unknown`. A claim whose `ran_on` differs from the
commit it was recorded on is `moved` while HEAD differs from `ran_on` and
`unknown` when HEAD is that commit again (its worktree then was never read);
`historical` in `levels` uses `ran_on` the same way. Decisions are marked
`level: reported`.

Agent `context.get` takes an optional `conversation` (the session-start and
pre-compaction hooks pass the harness's conversation id, and `precept-mcp` passes
its per-process conversation key) and adds `work_hint
{may_record, conversation_session?, waiting}`: whether the project's agents may
record work, this conversation's open session, and up to three sessions
waiting for pickup. Each listed work session adds `levels`: reported counts by
status, `historical` when a claim was made on another commit than HEAD, the
verified rule count and passes at close, and enforced denials. The briefing
renders both: one instruction to start, keep or take over a session, and each
session's constraints and levels named separately. When an open or handover Task
exists, its standing constraints render first, above general rules and preferences;
acknowledged constraints remain agent-reported, not verified.

Operator `assess.get {project}` aggregates, read-only: the evidence chain's
integrity, `coverage` (MCP connections started and sessions kept), and per
commit (newest first; `unknown` for records without one) the releases seen,
time span, reported counts, observed requests, gate allows, enforced denials by
rule, the latest verified checks and the sessions involved; plus `unknown`:
done items no claim supports, NOT_RUN and SKIPPED claims with their reasons,
and claims made on another commit that no later claim re-verified.

Agent and operator `context.get` add up to five `work_sessions` summaries.
The caller's open session comes first when identified, then sessions waiting
for pickup, other open sessions and recent history, newest first within each
group. Summaries carry the session ID, revision, goal, status and any handover
summary. Open and waiting sessions also carry constraints and unfinished
items with their IDs, kind, dependencies, owners and blocked reasons. The
session-start briefing groups those items by state. Completed items, claim
and decision details, takeovers and attached evidence are available through
`get_work_session`, which returns the full current record for conflict
recovery and cross-conversation resume. Operator `sessions.list {project}`
returns every session and `sessions.delete {project, id}` removes one.
Operator-only `sessions.history {project}` (`precept session history <project>`)
returns a version 1 JSON index of Tasks. Each entry includes id, status,
creation and closure times and constraint count. For `detail: retained`,
`constraint_states` and the retained `sessions` are available. Each session
lists id, status, revision, reported claim count, observed call count, total
and passed rule checks and the number of rules marked unavailable at close.
Missing or unread evidence yields null for the affected counts. A check
without a recorded pass may have been unavailable. For `detail: summary_only`,
both arrays are null. The index contains no work text and cannot resume a Task.

An open session is stale when its last update is more than 24 hours old; this is
a label only, never an automatic status change, and continued sessions are never
stale. Operator-only `sessions.abandon {project, id, expected_rev, reason}` closes
a stale open session with revision CAS. The daemon chooses `handover` when any
item is todo, doing or blocked, otherwise `closed` (done); it records
`abandoned {by: "operator", at_ms, on, reason}` and keeps every item, claim and
decision readable. A non-stale, closed or continued session is
`InvalidTransition`; an agent capability is `Unauthorized`. CLI equivalent:
`precept session close-as-abandoned PROJECT ID --expected-rev N --reason TEXT`.
Agent session calls
are in the activity log as `session`.

Context and briefings carry a bounded memory index with counts, note IDs,
titles, kinds and flags. The selection is independent of the current task.
For work that depends on prior results, search beyond the briefing with
`recall {index: true, query: "widget@2 Android release runtime"}`, adapting
the terms to the task. Check the reported scope and use `recall {id}` for
the selected note's text and evidence.

Project memory: `remember {kind, title, body, resolves?, replaces?}`, `recall
{query?, kind?, limit?, index?, mine?, since_ms?, upkeep?}` (or `recall {id}`
alone, which fetches one note's full text through agent `memory.get {id}`
without counting a recall), `reaffirm {id, revision, use_only, basis?, scope?}`, `dispute {id, revision, reason, scope?}` and
`forget {id}` call agent `memory.remember` / `memory.recall` / `memory.get` /
`memory.reaffirm` / `memory.dispute` / `memory.forget`. Kinds: `environment`
(facts about this machine), `caution`, `lesson`, `attempt`. Memory is agents'
own notes, unreviewed: accepted only where the operator allows the project's
agents to write (`project.propose`), kept in the
daemon's private state (`memory-<project>.json`) and never in the Profile.
MCP search and index accept a query of up to 200 characters and a limit of
1–20 (default 8). Upkeep accepts 1–50 (default 50) without a query or index.
Invalid limits return a tool error with both ranges.

Bounds: title 120 characters, body 2000, 300 notes per project (past it the
lightest unpinned, undisputed note eligible for eviction goes). `remember` with a kind and title (compared without
case or repeated spaces) already kept updates that note: the same body
leaves it unchanged (`unchanged`, including on import). Another body corrects it (the earlier
body joins its history, at most five; confirmations restart; a pin stays).
When the developer corrects a belief, use `replaces` with the wrong note's id
and a distinct kind or title for the new note. The daemon stores the new note
and marks the old note with `replaced_by` in one write. The old note's history
records the replacement and the agent label, when known. A target already
replaced or the same note is refused as `MemoryReplaced` or
`MemorySelfReplacement`.

If the correction is unsettled, `dispute` keeps the note's text and sets
`disputed: {by, at_ms, reason}`. The reason is trimmed, whitespace is collapsed
and the result must be printable and at most 240 characters. Disputed and
replaced notes leave briefings and recall searches immediately. Agents can
inspect them by id. Agent reaffirmation, edits, replacement and forgetting
of a disputed note are refused as `MemoryDisputed` until the operator restores
it or deletes it.

A `lesson` may name the `attempt` it `resolves` (that attempt's id; another
kind or target is `InvalidRequest`, a missing one `NotFound`): the attempt
records it as `resolved_by`, leaves the context's memory (its lesson carries
what was learned) and stays findable by `recall`; when the lesson is forgotten
or deleted, the attempt is open again.
Weight: environment 100, caution 60, lesson 40, attempt 20; pinned +1000; +4
per confirmation (at most 10); +10 while the last
correction is the operator's. Weight fades by 0.5 per day of inactivity past
the confirmation window, up to the base weight. The window is 30 days for a
note without reaffirmation. Reaffirmed, pinned and
operator-edited notes use 60 days. Three changes in seven days mark a note `unstable` (shown, never
weighted).

`recall` splits the query into lowercase words (at most 32 distinct terms).
A run of more than two CJK characters also gives its overlapping pairs.
Search includes the current title, body and reported scope. A term scores
two points for a title match or an exact scope word, one for a body-only
match. Scope words include check kind, platform, mode, toolchain and
dependency. A dependency such as `@org/widget@2` also matches the name
`@org/widget` and version `2` separately. In prose, terms starting with a
digit or containing `@` match whole tokens to avoid matching a longer
version. Other words use substring matching. Ties favor more scope matches,
then more distinct matched terms, then note weight. Matching a reported
scope does not verify the advice.

With a query, at least one term must match. For default body searches
where one note's scope matches every term of a multi-term query, only notes
matching all terms across the searchable fields are returned. Supply a
`limit` or use `index: true` to include partial matches. Normal searches
default to eight results and return at most 20. Each returned note counts
one recall. Index summaries include `id`, `revision`, `kind`, `title`,
`weight`, `confirmations`, `recalls` including this read, reported `scope`
when present, and `resolved_by` on resolved attempts. Agents can select
a note and fetch its full text by id. `mine: true` filters to notes written or last updated
by this agent label; `since_ms` filters to notes updated at or after that Unix
millisecond timestamp. With `upkeep: true` (cannot combine with `query` or
`index`; does not count recalls; `limit` up to 50), `recall` returns an ordered
upkeep index listing candidates in this priority order: notes written in the
current work session, possible duplicates (same kind and near-identical title),
notes never recalled or reaffirmed and older than 14 days, fading notes,
unresolved attempts, and disputed notes—each line naming the id, flags (`pinned`,
`operator-edited`) and why it is listed. Agent `forget` is recoverable: instead
of immediate deletion, the note moves to a bounded recently-forgotten list (at
most 64 notes, retained for 14 days and purged on the next memory access),
hidden from agents in briefings, searches and `memory.get`. Agents cannot
forget pinned or operator-edited notes. Operator deletes
(`memories.delete`, `memories.delete_batch`, `memories.clear`) remain immediate.
Full reads include `unverified_days`, measured from the latest confirmation
or the current text's creation if none exists. At seven days a `notice` asks the agent
to verify the note against the current code before relying on it. `reaffirm`
requires an explicit choice. Verification (`use_only: false`) requires a fresh
`basis` of up to 300 characters. Creation, duplicate writes, imports and
corrections never count as confirmations.

Full reads include a positive integer `revision` for the note text. MCP recall
by ID also shows the last reported evidence when available. Passing the
required revision back on reaffirmation or dispute detects changes to the title or body and
returns `Conflict` for stale reports. For adoption without a
verification claim use `use_only: true` with the revision and no basis or scope.
This neither promotes nor confirms. A verification may include `scope` with
a revision, basis, required `check` (source, build, test or runtime) and optional
`toolchain`, `dependency`, `platform` and `mode` labels (1–64 ASCII letters,
digits, spaces or `._@+-`). Scoped package names such as `@org/name@1.0` may
contain one separator. Omit paths. All are agent reports.
When text changes, operator history preserves the previous revision’s last
confirmation and any associated scope and basis. Restoring a body starts
a fresh revision without carrying confirmation forward.
The daemon samples the commit, branch, linked checkout flag and bounded
worktree fingerprint at explicit reaffirmation. The optional `checked_in`
also indicates whether the caller supplied a revision. A missing field
means unknown. The report does not establish applicability to another tree.
After a note has scoped evidence, verification and dispute require the same
structured scope, including check kind and all supplied labels. A dispute on
an unscoped note omits scope. A mismatch returns `Conflict` without changing
the note. Different targets and missing evidence alone do not justify a
dispute. The daemon makes no inference of adoption.

For example, after reading revision 2, an agent that used the advice can
call `reaffirm` with `{"id":"0123456789abcdef","revision":2,"use_only":true}`.
If it actually tested the advice, it can report the supporting evidence.

```json
{
  "id": "0123456789abcdef",
  "revision": 2,
  "use_only": false,
  "basis": "The fixture rendered on the test device.",
  "scope": {
    "check": "runtime",
    "platform": "Android",
    "dependency": "@example/widget@1.0",
    "mode": "debug"
  }
}
```

Operator listings include up to eight recent events per note, newest first,
with revision, time, kind and available project session and Task references.
Search index and body results, direct body fetches, writes, disputes,
reported adoption and reaffirmation are distinct. Passive context, correction
hooks and upkeep do not count. Events represent daemon results before transport,
with no guarantee of model consumption. Reads cannot displace reports.

A caution, lesson or attempt confirmed three times is filed once
as a suggested project rule through the agent-suggestion path (key from its
title, its text as the value, tags `<kind>` and `memory`; only where agents may
suggest; never confirmed); the note records it as `proposed`.
Agent and operator `context.get` add `memory`: counts by kind, every
environment note (at most 8) and the five heaviest others that are not fading,
at most 2.5 KiB of text, resolved attempts left out; the session-start briefing renders it as **Project
memory** in its own budget of at most 3 KiB after the rules. Operator `memories.list {project}` returns every note with its weight and flags;
`memories.edit {project, id, title?, body?, pinned?}` (a title or body change is
an operator correction; a taken title is `Conflict`), `memories.restore
{project, id, index?}`, `memories.delete {project, id}`, `memories.delete_batch
{project, ids}` and `memories.clear
{project}` change it; `memories.forgotten.list {project}` lists non-expired
agent-forgotten notes (with `forgotten_ms`, `forgotten_by`, `expires_ms`),
`memories.forgotten.restore {project, id}` restores one back to active memory
(`Conflict` if the same kind and normalized title already exists, `Capacity` if
at 300), and `memories.forgotten.delete {project, id}` removes one permanently.
Both are Operator writes. Operator
`memories.import {project, entries:[{kind, title, body,
pinned?}]}` (at most 300) keeps each note as `remember` would, author `import`,
pins kept. Agent calls are in the activity log as `memory`.
Restore without an index clears a dispute while keeping the current body.
With an index it restores that earlier body and clears any dispute.

The prompt hook uses the read-only agent IPC method `memory.index {}` (with
the usual optional client label). It returns `{entries:[{id, kind, title}]}`
for current notes that are neither resolved nor fading. It needs only the
project's agent read capability, accepts no search terms and does not count
recalls.

Other harnesses connect themselves: `precept skill [--project NAME] [--out DIR]`
(operator; reads `project.list` and `project.mcp`) prints the `precept-connect`
skill (`skills/precept-connect/SKILL.md`) with this installation's MCP command
and, for each shared project (or `--project`), its hook commands in Claude
Code's shape (`--vendor claude --client <harness>`); with `--out` it writes
`DIR/SKILL.md` once (`Conflict` if it exists). The skill tells the agent to
change its own configuration only with the developer's approval, to use hooks
only where its harness documents Claude Code's hook format, and otherwise to
connect MCP only. Precept does not report or manage such connections.

`initialize` returns `instructions` telling the agent to start multi-step work with
one `start_session(include_context: true, selector: ...)` call (adding `task_id` when
continuing a Task), to use `get_effective_context(selector: ...)` for read-only work,
to re-read context after compaction, and that repository files and contracts outrank
preferences.

`precept-hook --vendor claude|codex|kimi|antigravity|qoder|qoder_cn|workbuddy|workbuddy_ai|codebuddy --project NAME --capability-file FILE
[--root DIR] [--client NAME]` takes the same `--runtime-dir` and `--endpoint`
location arguments as `precept-mcp` and is the read-only session-start hook. It
reads the harness's hook input (`source`, or Antigravity `workspacePaths` /
`conversationId`; `compact` adds a resume note), calls agent `context.get`
with the client label `<vendor> hook` (`<NAME> hook` with `--client`, for a
harness that reads Claude Code's hook shape), and prints a bounded (12 KiB)
Markdown briefing of the effective contracts and confirmed preferences (in
`hookSpecificOutput.additionalContext`, or Antigravity `injectSteps`). With `--root`, the hook asks the daemon (`project.worktree`) whether any
session working directory (the input's `cwd`/`workspacePaths`, else the hook's)
lies inside the project's main checkout or a verified linked Git worktree; a
session outside both gets nothing at all. Inside a linked worktree, briefings,
gate checks, stale-document checks, pre-compaction reminders and correction
prompt hooks all operate on that worktree's checkout while sharing the
project's memory, sessions and grants. Any refusal or a 4 s
timeout prints nothing on stdout, exits 0 and writes one sanitized line to
stderr (fail-open).

`precept-hook --event pre-tool` reads the PreToolUse input (`tool_name` /
`tool_input` with `Bash` `command`, `Write`/`Edit`/`MultiEdit` `file_path`,
`NotebookEdit` `notebook_path`, Kimi Code `Write`/`Edit` `path`,
Codex `apply_patch` file headers, or
Antigravity `toolCall.name` / `args`), makes written paths relative to the
verified checkout root (dropping paths outside it) and asks `gate.check`. A denial prints
`hookSpecificOutput.permissionDecision: "deny"` (or Antigravity
`decision: "deny"`) with the reason; anything else prints nothing (fail-open).

`precept-hook --event post-read` reads a PostToolUse input for `Read`
(`tool_input.file_path`), makes the path relative to the verified checkout root (dropping
paths outside it) and asks agent `doc.check {paths}` (1–32 repository-relative
paths, no `..`, not absolute; not recorded in the evidence chain): the checks of
committed, unchanged rule files on those files that fail now, each `{rule, key,
file, failure}`. When there are any, it prints
`hookSpecificOutput.additionalContext` (event `PostToolUse`): the file may be
out of date, with each failing claim. Otherwise, and on any error, it prints
nothing.

`precept-hook --event pre-compact` (the Claude-shaped harnesses) calls agent
`context.get` and prints `hookSpecificOutput.additionalContext` (event
`PreCompact`), asking the agent to read the open
session with `get_work_session`, then bring it current with single-item
`update_work_state` operations and its `expected_rev`, or record one with
`start_session` (`goal`, structured `items`). Call `get_effective_context` again
after compaction. The harness determines whether this output reaches the model,
the user interface or the compaction summary. The hook does not write session
state or guarantee a turn before compaction. On any error it prints nothing
(fail-open); unsupported vendors print nothing.

`precept-hook --event session-end` answers a `Stop` input for Claude Code,
Codex, Kimi Code, Antigravity, Qoder, Qoder CN or CodeBuddy. It reads through
agent `context.get` (no write) and considers only the open work session of the
calling conversation, never another agent's; when that session has not been
updated for 30 minutes it asks the agent to update it with
`update_work_state` or close it with `close_session`. Claude Code and Codex get
`{"decision":"block","reason":...}`; Antigravity gets
`{"decision":"continue","reason":...}`; Kimi Code, Qoder, Qoder CN and
CodeBuddy get the reason on stderr with exit 2, their documented agent-feedback
form. Otherwise, or with a true `stop_hook_active` (preventing loops), it prints
nothing, so an agent that keeps its session current across turns is never
interrupted.
WorkBuddy and WorkBuddy AI are unsupported and make no daemon request. This is
one cooperative continuation, not guaranteed delivery or saved state; errors
produce no reminder and exit 0.

`precept-hook --event prompt` reads the `prompt` field of `UserPromptSubmit`
only for a supported harness in a served checkout.
A local phrase check recognizes possible corrections and constraints in
English and Chinese. Unmatched prompts produce no output or daemon request.
A possible constraint prompts the agent to use `constrain` in its session;
only corrections trigger a memory lookup. For a possible
correction, the hook reads the project's `memory.index`, matches prompt words
against note titles locally, and emits `hookSpecificOutput.additionalContext`
with the event name `UserPromptSubmit`. It tells the agent to replace or
dispute the wrong note and record the correction, with up to three matching
notes. If the read fails, it prints the reminder alone. The hook sends no
prompt content or derived search terms to the daemon and never logs or
persists them.

| Tool | Inputs | Outputs | Side effects |
| --- | --- | --- | --- |
| `get_effective_context` | optional booleans `include_documents`, `compact`, optional `conversation_id` and `selector` | compatible confirmed preferences, effective repository contracts, explicit resolution status, work-session summaries, memory index and opt-in allowlisted documents; scoped calls return matching full bodies and `body_omitted` indices for other rules | Read-only |
| `explain_rule` | string `key`; optional `selector` | every rule of the key with outcome and reason | Read-only |
| `suggest_rule` | `scope`, `key`, `value`, optional `tags`, `applies_to`, `enforcement`, `replaces` | the rule's id and status (`suggested`, or `confirmed` when the matching opt-in maintain switch is on) | A `suggested` record, or a new `confirmed` advisory rule with provenance when the matching add-only switch is enabled |
| `start_session`, `update_work_state`, `close_session`, `get_work_session` | goal (optional with `resume_session_id`, `continues_session` or `task_id`), optional `task_id`, `delegated_by`, `include_context` and `selector`; structured `items` (with `continues`) and `constraints`; `resume_session_id` or `continues_session` with `expected_rev`; ordered single-item `operations` including `claim`, `decide`, `constrain`, `unconstrain` and `ack_constraint`; required `expected_rev` for update/close/resume/continue; close `outcome` (`done`/`handover`), `summary`, final `claims`, optional final `operations`, handover-only `carry_open_items` and optional `client_usage`; session id | `start_session`, `close_session` and `get_work_session` return full session state including `task_id`, `rev`, claims with `level`, `runs` and `currency`, active/superseded decisions, `continues_session`/`continued_by`, `attached`, takeovers; requested starts also return scoped context; `update_work_state` replies compactly with only `rev`, one line per change and warnings | Daemon-private Task/session record, where allowed; a stale `expected_rev` is `Conflict` |
| `remember`, `recall`, `reaffirm`, `dispute`, `forget` | kind, title, body and optional ids of the note replaced or attempt resolved; query/kind/`mine`/`since_ms`/`upkeep` or note id alone; revision and explicit adoption or verification with basis, or revision and dispute reason, with matching scope for scoped evidence | the note(s), index lines, upkeep index (id + reason) or status | Daemon-private project memory, where allowed (`recall` counts recalls; fetch by id and `upkeep` do not; agent `forget` is recoverable for 14 days) |

The optional `selector` contains only `agent_id`, `path`, `language`, `task_tags`.
These are caller-supplied applicability labels, never authentication or permission
grants. Missing labels are unknown for populated contract selectors; malformed
queries fail rather than widen applicability. Project/root/session overrides are
refused. Operator `context.get` supplies its authorized project separately; Agent
`context.get` derives it from the capability and accepts the same optional selector.

The [repository rule boundary](architecture.md#repository-contracts-and-context-resolution)
specifies `.precept/rules/`. It is enforced even when `include_documents` is false.
`repository_rules` lists the committed rules that apply (id, key, text, file,
sha256, tags, enforcement, optional title, allowed values, priority, applies_to,
guard count, and `checks`); `builtin_rules` lists the enabled built-in rules
not outranked by a repository rule or confirmed preference (`id`, `key`, `title`,
`text`, `tags`, `category`, `enforcement`, `source`, optional `guards`);
`pending_rules` lists uncommitted files by id and key.
`contract_resolution.status` distinguishes `ready`, `partial`, `not_configured`,
`invalid_source` (with `invalid_files`), `source_unavailable`, `source_changed`.
For a parsed rule source, `contract_resolution.check_io` reports `reads`, `bytes`,
`cached_files`, `max_reads` (64), `max_bytes` (1 MiB) and `exhausted`. Checks share
one per-resolution cache of validated paths, file content and parsed TOML/JSON;
each checked file is at most 256 KiB. A check that cannot read a file, including
because the aggregate budget is exhausted, is `unavailable`; budget exhaustion
also sets `budget_exhausted` and an `unavailable` count on that rule's checks and
is never reported as `verified`.
Whole-source refusal returns empty `preferences`, `repository_rules` and
`builtin_rules`; partial resolution suppresses affected unresolved keys only. Absence does not mean ordinary
AGENTS/ADRs have no authority. Each projected preference carries its `tags`, so an
agent can find the ones relevant to a task; tags never remove a confirmed preference
from the context. Agent projections omit origin, review history, losing values and
raw typed explanations. No repository files are
created or modified by this read path.

Operator-only `rules.lint {project}` (CLI `precept lint-rules PROJECT`) reads the
registered project's `.precept/rules` and returns the
versioned `precept-rules-lint` report. It accepts no caller-supplied root, path,
source text or selector. The daemon opens only the persisted expected project-root
identity, uses the same bounded descriptor-relative no-follow inventory as context
resolution, and never starts
a daemon, changes a file or exposes the method to agents/MCP.

The report contains `status` (`ok`, `issues`, `not_configured` or `unavailable`),
`summary {files, errors, warnings}` and per-file diagnostics. Each diagnostic has
a stable `code`, `severity`, fixed English `message`, 1-based `line` / `column`
and exclusive `end_line` / `end_column`; cross-file findings may name one related
repository-relative rule file. Reports never contain source lines, field values,
rule keys, absolute roots, commands, link targets or raw parser errors. Invalid
file names are represented by deterministic `.precept/rules/invalid-<hash>.md`
entries without the original name; a numeric suffix is added only when needed to
avoid a collision with a real rule path or another sanitized entry. Each file
returns at most 32 diagnostics; if
more were found, `diagnostics.truncated` explicitly reports that additional
findings were omitted. Syntax and semantic errors identify what to fix; duplicate
keys and identical canonical applicability plus priority are warnings, not claims
of semantic contradiction or partial-scope overlap. A path selector with no current
repository entry is a warning that explicitly allows future matches, never proof
that the rule can never match. Lint does not change strict parsing, rule review,
delivery or enforcement. The bounded read stays on the expected pinned root handle;
the serialized report is capped at 768 KiB, with a larger report returned as
`TooLarge` rather than an oversized or partial IPC frame. Root identity is not a
same-user filesystem sandbox; see the security limitations for identity reuse and
Git subprocess races.

Operator `rules.export` previews writing one confirmed convention of a served
project as `.precept/rules/<id>.md`: path, exact text (key, `title` from the text's
first heading, tags, options, the text), the current text, its digest, and
`absent`, `same`, `different` (an update) or `invalid` (a file that does not parse).
`rules.export.apply` with `enabled` writes it, guarded by the previewed digest: a
new file, or an update of a file that parses, keeping the allowed values, checks
and guards only the file declares; an invalid file is never touched. Expected bytes
are rechecked immediately before replacement and absent-file creation is no-replace;
unrelated concurrent editors are not serialized. Disabled, it takes back a file still exactly as Precept would write it.
`rules.builtin.export {project, id}` and `rules.builtin.export.apply {project,
id, enabled, expected_sha256?}` provide the same preview and digest-checked export
for an enabled or catalog built-in rule. `rules.author.preview {project, id,
key, title?, enforcement?, priority?, tags?, applies_to?, shell_deny?,
write_paths?, body}` and `rules.author.apply` (adding `enabled` and
`expected_sha256?`) validate, round-trip parse, preview, and write or revoke an
operator-authored `.precept/rules/<id>.md` contract, preserving existing
`allowed` values and `checks` when updating a valid file. Nothing is committed;
agents cannot call any of them.

### Agent activity

The daemon keeps an in-memory log of agent requests for the operator (the newest
500 events, emptied on restart, never written to disk): `precept-mcp` starting
(`daemon.health`, with `binding_source` when known) and `context.get` with their
project, arrival (`mcp`), duration and outcome code, plus refused handshakes
without a project. A context read records only counts (preferences, contracts, documents)
and the contract-resolution status. Successful replies also record the exact IPC
`method`, serialized `request_bytes` (the request parameters) and `response_bytes`,
an associated eight-hex `task_id`, and the numbers of full and `body_omitted`
preference entries (`rules_full` and `rules_omitted`); refused replies omit
`response_bytes` but retain `request_bytes`. Never values, selectors,
paths, tokens or response bodies. `precept-mcp` sends an optional `client` label on agent
requests (bounded to 64 characters, printable, never authentication):
`<agent> · <clientInfo>` when both `--agent` and `clientInfo` are known (truncating
only the `clientInfo` part), `<agent>` without `clientInfo`, or the `clientInfo`
name and version without `--agent`. `precept-mcp` also attaches the id of the
work session selected by its latest successful `start_session` (including
resume or continuation) as `session` for attribution only. Inspecting another
session does not redirect memory or rule suggestions. Closing the selected
session clears the label. Closing another session leaves it intact. The bridge omits this
label when looking up an explicit conversation or targeting another session.
Successful session operations record the session id returned by the daemon.
A failed operation never supplies a new session label from its request id.
Operator-only `activity.list` takes optional `project` and `before`
(an entry number). With a project it returns that project's persisted evidence
(up to 200 entries newest first, each with `session` when known, plus recent
refused handshakes from memory), `more`, and `chain {ok, entries, dropped,
broken_at}` from verifying the whole chain; without one, the in-memory log since
the daemon started. `precept activity` prints it.

Operator-only read-only `activity.stats {project, since_ms?}` refuses Agent
credentials and aggregates the project's retained evidence plus v3 Tasks and
sessions started in the optional window. It returns `project`, `since_ms`, numeric
`totals` (`calls`, `ok`, `errors`, integer `error_rate_bps`, `request_bytes`,
`response_bytes`, `context_bytes`, `session_bytes`, `memory_bytes`, `rules_full`,
`rules_omitted`), `by_method` and `by_client` call/error/request-byte/response-byte
maps with nearest-rank `duration_ms_p50` and `duration_ms_p90` over all recorded
calls in each group (including errors), and `workloads` split into `short_single_session` (an implicit one-session
Task without a handover or takeover) and `multi_session_relay`. Each workload
reports tasks, sessions, sessions with client usage, integer `avg_rev_tenths`,
claims, constraints, evidence calls and response bytes correlated by direct Task
id or by a session belonging to that Task, and numeric sums of optional
client-reported token/cost usage. Each sum is null when no eligible session reported that field. `calls_p50`/`calls_p90` and
`delivered_bytes_p50`/`delivered_bytes_p90` are nearest-rank percentiles of the
per-Task call and response-byte totals in that bucket (zero for an empty bucket).

`memory_reads` counts results of successful explicit reads in the retained
event window. `by_id` counts one body per successful `memory.get`, including
repeated fetches. For `memory.recall`, `search_bodies`, `index_entries` and
`upkeep_entries` count returned entries by mode. Empty results add zero.
`unclassified_calls` counts successful recall calls without recorded result
counts, including calls from 0.8.1. These are separate from briefing and
hook delivery. Counts do not identify distinct notes or establish use by a model.

Two additional operator-only aggregates use an inclusive creation cutoff
(`since_ms`), independent of the event window.

- `task_history` counts `retained_tasks` and summary-only `archived_tasks`. Only
  retained Tasks contribute to `recorded_constraints`, `acknowledged_constraints`
  and `supported_constraints` by current state. Summaries contribute only
  `archived_constraints` totals and never enter workload percentiles.
- `memory_reuse` counts current undisputed, unreplaced `notes`, including
  `lessons`, and notes ever `recalled` by search (including index matches),
  `reaffirmed`, or `neither`.
  Recall and reaffirmation can overlap. These lifetime signals include earlier
  revisions and do not prove a note influenced work. Reading a note by ID does
  not increment search counts. Unreadable memory yields null.
  The separate `retained` breakdown counts events dated in the window across
  all remaining notes including disputes and earlier revisions, excluding
  forgotten notes. It includes Task and Session link coverage. Four reads
  and four other events per note survive at most, fewer under file pressure.
  These totals are lower bounds, with no backfill for older notes.

Each new persisted activity event includes the recording daemon's `build`.
`by_build` uses the same aggregates as `by_method`, grouped by channel,
12-character source revision and dirty state. Events without a recorded
build use `unknown`. A dirty label can cover multiple local edits.

Operator `diagnostics` aggregates only instrumented events in the window.
`contexts` counts successful context reads including nested start contexts.
`scoped` counts those with a path, language or task-tag selector. The byte
totals for preferences, built-ins, repository rules, memory and work (tasks,
session summaries and work hint) measure serialized JSON values inside
`context_bytes` (the whole context object). These overlap response totals.
`phases` gives sample counts and cumulative microseconds for checkout safety
checks, status, dirty fingerprint, session save and close attachment during
updates and closes. Missing phases have no samples. `work_errors` counts
InvalidWorkState by fixed field family. Earlier events contribute no samples.
The CLI prints scoped coverage, section sizes, phase means with sample counts
and error categories when measured.

`starts_with_context` reports the count (`calls`) and whole response size
(`response_bytes`) of successful `session.start` calls with recorded rule counts,
including zero counts. These bytes overlap `session_bytes`. They include session
data and do not measure model tokens.

`avoidable_calls` counts retained evidence patterns: `duplicate_context_reads`
for consecutive same-HEAD `context.get` calls by one client/session without an
intervening session/memory/preference call, plus a `context.get` immediately
followed by a `session.start` that also delivered rules;
`update_before_close` for a session's `session.update` immediately before its
`session.close`; and `retry_after_error` for a non-`ok` call immediately followed
by the same client/session's call with the same method (or kind on older entries
without methods). These are candidates for review. A shared HEAD or client
label cannot establish a shared conversation, worktree or identical context.
For adjacent successful update and close pairs in the same session,
`successful_update_close_pairs` counts pairs with nondecreasing timestamps and
`update_close_gap_ms_p50` gives their nearest-rank median elapsed milliseconds
(null without samples). Other sessions may interleave.
`coverage` reports `total_sessions`,
`sessions_with_client_usage`, `sessions_linked_to_task`, `total_events`,
`events_with_response_bytes` and `events_with_request_bytes`. Only reports with at least one numeric field and without
`includes_children: true` count toward `sessions_with_client_usage`.
`sessions_with_token_pair` requires both input and output, and
`sessions_with_cost` requires a reported cost. Coverage also reports
`inclusive_reports`, `sessions_with_model`, `model_switches` (within sessions),
`delegated_sessions`, `decisions` and `decisions_with_reason` (both exclude carried copies).
`multi_model_tasks` and `multi_client_tasks` count Tasks with multiple distinct
reported models or client labels respectively. Parallel work and client version
changes can contribute to these counts without a sequential model switch.
These counts use retained sessions in the time window, including handovers.
Missing optional
telemetry is therefore distinguishable from zero. Model names, usage-provenance
labels and session content are not included. `precept stats --project NAME
[--since-hours N] [--json]` calls this method; without `--json` it prints concise
workload and per-client summaries with request/delivered KB, percentiles,
patterns to review, full/omitted rule counts, starts with context and duration
percentiles for context reads and session starts, updates and closes. Its Coverage line names usage and
byte coverage; overall and per-workload client usage displays `unknown` when no
sessions reported usage instead of displaying zero tokens.

`precept-mcp` writes one sanitized line per failure to stderr (refused arguments,
calls before initialization, daemon errors by code), which MCP clients show in
their own server logs. Stdout stays protocol-only.

The 2025-11-25 stdio subset uses initialize/initialized and supports ping.
For 2026-07-28, send `io.modelcontextprotocol/protocolVersion` and an object
`io.modelcontextprotocol/clientCapabilities` in each request's `params._meta`.
Optional `io.modelcontextprotocol/clientInfo` labels that request only.
`server/discover` returns supported versions, capabilities and startup guidance
without a handshake. Unsupported versions return `-32022` with the requested and
supported versions. Complete results carry server metadata and `resultType`.
Discovery is private with a one-hour TTL. The permission-dependent tools and
prompts lists are private with zero TTL. Both versions support tools/list,
tools/call, prompts/list and prompts/get.

For troubleshooting, start `precept-mcp` with `--trace-mcp` to report protocol
stages, tool counts, successful daemon methods and recall result counts on
stderr. No arguments, paths, note contents or client labels are included.
A listing does not prove tool approval. A returned note does not prove adoption.
If a client lists tools but sends no call, check its deferred-tool and approval
logs before changing project permissions.

Every tool carries MCP `annotations`.
`get_effective_context`, `explain_rule`, `recall` and
`get_work_session` advertise `readOnlyHint: true`. Recall searches may count
usage, so `recall` advertises `idempotentHint: false`. Additive and read tools
advertise `destructiveHint: false`, and all tools advertise `openWorldHint: false`. The
`prompts` capability exposes `tidy-memory`, which guides an agent through
tidying project memory via the `recall` upkeep index without forgetting
developer-confirmed or unverifiable notes. This is not universal MCP
certification. There are no operator or administration tools, resources, HTTP
API, subscriptions, batching or task augmentation.
The suggestion, work-session and project-memory mutations above remain bound to the
project and its granted agent capability. Independent Rust
process tests cover both supported versions, malformed calls, notifications and
project-bound negative cases. Historical client/model trials are separate evidence.

## Profile schema and claim evidence

Only the fresh Profile v3 schema (`PRAGMA user_version=3`) is accepted. There is
no legacy reader, migration or nullable-column upgrade at startup. Recognized
check states are PASS/FAIL/SKIPPED/NOT_RUN; a recorded PASS is not a current PASS.

Fingerprint v1 detects bounded content drift alongside separate
HEAD/branch/dirty warnings. It stores a digest rather than
raw diffs, filenames or content. Missing data or exceeded bounds remain unverified.
Ignored files, submodule internals and external/device state are not attested.

## Retired interfaces

Retired prototype interfaces exist only in Git history and local historical
material. Current build and setup instructions are in the [README](../README.md).

## Windows GUI → WSL2 bridge

One long-lived `precept-bridge` process serves each active WSL connection,
started only by an explicit user action (connect, Reconnect, navigation, or an
Operator action) as `wsl.exe --distribution D --user U --exec /abs/precept-bridge
--runtime-dir R --endpoint E`. The distribution, user and three paths are validated
explicit inputs; project, task and request data never appear in argv.

- **Framing:** u32 big-endian length + JSON. Client→helper frames ≤ 1 MiB;
  helper→client ≤ 5 MiB. Empty or oversized frames end the stream.
- **Hello:** the helper's first frame is `{"version":1,"id":0,"ok":{"bridge":"precept-bridge","version":1,"release":"<package release>"}}`;
  any other identity, protocol version or release (including a helper of an
  earlier release, which sends none) refuses the connection as an
  incompatible helper. A Desktop talks only to the helper of its own release.
- **Restarts:** after Install / Update daemon succeeds the Desktop closes the
  running bridge (it is the replaced helper) and reads again through a new one.
  When the live-status health read reports a daemon release other than the
  Desktop's (files replaced while the bridge kept running), the Desktop restarts
  the bridge once per release seen and reads again; nothing waits for a click.
- **Requests:** `{"version":1,"id":N,"op":{...}}`, strict fields, `id` ≥ 1, at most
  8 in flight. `op.type` is exactly one of `snapshot`, `control` (the shared
  `precept_ipc::operator::CONTROL_METHODS` Operator read/control allowlist, including
  Profile review, project/integration reads, `rules.lint`, import, personal-sync
  control/preview and session/memory reads), `mutate` (one Operator `Mutation`), `project_write`
  (`project.add|register|relocate|remove` and personal-sync
  init/pair/trust/revoke/rotate/reset/export/abort/apply), `health` (daemon health with the Operator
  credential, for the GUI's live WSL status) or `cancel` (abandon an in-flight id;
  no reply of its own). Anything else is `Unsupported`/`InvalidRequest`. There is
  no generic IPC forwarding or shell.
- **Replies:** `{"version":1,"id":N,"ok":…}` or `{"version":1,"id":N,"error":"Code"}`,
  exactly one of the two. Error codes are a fixed vocabulary; the Windows side maps
  anything else to `Unavailable` and never displays helper text verbatim. An
  unsolicited, mismatched or ambiguous reply ends the bridge.
- **Authority:** capabilities load inside WSL; the Operator credential never
  crosses the bridge. A mutation stays bound to its Profile/generation/owner
  epoch, which the daemon checks. The helper never validates or approves a mutation, opens SQLite or links the Writer.
- **Uncertainty:** a mutation whose bridge times out or is lost after the request
  may have been delivered is `OutcomeUnknown`. Nothing is retried automatically.
  Only the explicit identical retry (same operation ID, binding and epoch) settles
  it; a retry that cannot be submitted keeps the uncertainty.
- **Status:** launch failures are classified from the launcher's exit status
  (`wsl.exe` -1: distribution or user, decided by `wsl.exe --list --quiet` only after
  a failure; 1: helper not executable; 2: helper argument refusal), plus incompatible
  hello, no response, daemon unreachable and runtime refused. The GUI shows the exact
  cause. A 2 s watcher reports a lost bridge or unreachable daemon without starting a
  bridge or process and without changing page data or Operator guards.
- **Lifecycle:** page reads, the status watcher and Operator calls reuse the live bridge; polling
  never starts one, so a stopped distribution or lost helper is an explicit
  unavailable state. Closing the GUI or leaving the WSL target closes the helper
  (stdin EOF; in-flight work finishes briefly) without stopping the WSL daemon or
  touching Profile, auth or runtime files.
- **Non-goals:** no implicit daemon start, agent
  launch or authentication by the bridge; no MCP writes.
