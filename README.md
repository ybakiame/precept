# Precept

Precept is a local-first context and policy layer for coding agents. It combines current repository rules, confirmed personal preferences and
agents' work sessions while preserving the difference between current facts,
historical claims and independent verification. It is not an agent harness or an OS
sandbox.

Precept is early (0.x) software: interfaces and the Profile schema may still change
between minor versions. It is written in Rust: a native daemon, the `precept` CLI,
an MCP server, harness hooks and an NSH desktop operator app.

![Precept Desktop: the Dashboard lists what waits for a decision, what agents receive and the work in progress](docs/images/dashboard.png)

## A look at the Desktop

These Windows screenshots show a demo project (`orbit-notes`). Desktop supports
light and dark modes, English and Simplified Chinese. It follows your system
language and falls back to English. In Settings, choose one of four visual
styles. Colors follow the style until you select one of seven palettes or
create your own. Choose **Follow style** to restore automatic colors.

| | |
| --- | --- |
| ![Review: an agent's suggestion opened for an exact-record decision](docs/images/review.png) | ![Rules: everything agents receive, in the order Precept resolves it](docs/images/rules.png) |
| **Review.** Agents only suggest; each suggestion waits for your decision on the exact record, with checks for duplicates and conflicts. | **Rules.** Repository rules, your preferences and built-in rules in one list, in the order Precept resolves them for this project. |
| ![Memory: one-line notes agents keep about the project](docs/images/memory.png) | ![Agents: one switch per harness and integration](docs/images/agents.png) |
| **Memory.** Environment facts, cautions, lessons and attempts that agents record, recall, dispute and tidy themselves. | **Agents.** What agents may do in this project, and one switch per harness and integration, each previewed and revocable. |

Rules are written in one block editor (`/` for blocks, Markdown shortcuts) that
saves a personal or project suggestion or a reviewed `.precept/rules/` file:

![The rule editor](docs/images/rule-editor.png)

## What it provides

- Explicit project registration and bounded inspection of repository facts and
  contract sources.
- Personal preferences with global or project scope, provenance and exact-record
  human review.
- Bounded, read-only import from known AGENTS.md, CLAUDE.md, Cursor, Continue and
  Copilot rule files, with source provenance and explicit skips; selected rules
  become suggestions and still require exact review.
- Effective context that explains applicable, masked, conflicting and unknown rules
  without letting personal or session state override repository contracts.
- One `precept` MCP server for every registered project, bound to the session's
  folder: `get_effective_context` and `explain_rule` (why a rule applies or not),
  and, where you allow it, `suggest_rule` (suggestions and updates
  for your review), work-session tools and project memory (`remember`, `recall`,
  `reaffirm`, `forget`). Work sessions use one goal plus structured milestone/task
  items, single-item CAS updates and full-state reads for parallel agents.
- In Desktop, open **Activity → Sessions → Decision history** to search reported
  decisions and inspect their source sessions. From the CLI, find a decision with `precept session decisions <project> --query "keyboard"`.
  Omit the query to browse. Results show reported reasons and source sessions
  for the registered checkout's current commit. Use `--all-revisions` to include
  other and unknown commits. [Decision lookup](docs/interfaces.md#decision-lookup)
  explains pagination and coverage.
- Session-start briefings with a bounded index entry for every applicable
  repository rule and enabled built-in rule, full rule text on demand through
  MCP, an opt-in pre-tool gate and stale-document warning through harness hooks,
  curated built-in workflow and safety rules with personal defaults and project
  overrides, and repository rules (`.precept/rules/`) with checks.
  Precept sets up Claude Code, Codex, Kimi Code, Antigravity, Qoder, Qoder CN,
  WorkBuddy, WorkBuddy AI and CodeBuddy; other agents connect themselves with
  the [`precept-connect` skill](skills/precept-connect/SKILL.md) (`precept skill`
  fills in this machine's values).
- Project memory that agents keep themselves (this machine's environment,
  cautions, lessons, attempts), unreviewed and below rules, which survives a
  change of agent, harness or model. Agents can find and tidy their own notes
  (`recall` with `mine`, `since_ms` and `upkeep`, a `tidy-memory` prompt); an
  agent's `forget` stays recoverable for 14 days.
- Linked Git worktrees of a registered project are served as that project, so
  parallel agents in separate worktrees read the same rules and memory with
  their own branch and commit. Long work sessions continue into a linked
  session (`continues_session`) that carries open items, constraints and
  decisions; update replies stay a few lines long.
- Repository-rule diagnostics with line/column positions and Rust, Git, security
  and testing templates to copy for review.
- Manual, encrypted personal preference sync between devices (one `.age` file,
  previewed, with conflicts resolved explicitly).
- Redacted, read-only diagnostics (`precept doctor` and the Desktop's
  Diagnostics) and guided first activation with a preview of every change.
- Agent entries that follow the installation: entries left by an older install
  location are detected, reported as broken when their program is gone and
  rewritten together from one preview.
- A Desktop that starts the daemon on this computer when it opens and connects
  to it, with no connection fields to fill in.
- A Windows desktop workflow that operates a daemon inside WSL2 through the typed
  `precept-bridge` helper, without TCP or shell forwarding. Connection installs or
  updates the user-local WSL daemon from the release (no sudo, no package
  manager), and Settings installs signed Desktop updates; both verify the
  release's signed update manifest.

## Platforms and releases

| Platform | Released | Contents |
| --- | --- | --- |
| Windows x86_64 | Per-user `.exe` installer and portable ZIP | Desktop, daemon, CLI, MCP server, hooks (both support self-update via Settings) |
| Linux Desktop x86_64 | `.deb` package (Ubuntu/Debian) and portable `.tar.gz` | GTK 4 Desktop, daemon, CLI, MCP server, hooks, WSL bridge, desktop entry & icon (portable `.tar.gz` supports self-update; `.deb` updates via `apt`) |
| Linux x86_64 (headless / WSL) | Static musl `.tar.gz` | Daemon, CLI, MCP server, hooks, WSL bridge (no Desktop) |
| macOS x86_64 | Preview artifact | An ad hoc signed `Precept.app` (daemon and tools inside) each Release run builds as a workflow artifact, not attached to the Release; no update, notarization or support claim |

Releases are built by the `Release` workflow from a version tag and published
after acceptance. The Desktop updates itself only to a release whose manifest
verifies with its built-in key; the WSL installer installs only the daemon of the
Desktop's own version.

### Install and uninstall

- **Windows installer (`precept-<version>-windows-x86_64-setup.exe`):** installs
  per-user without elevation into `%LOCALAPPDATA%\Programs\Precept`, adds a
  Start menu shortcut, optionally adds `bin\` to your user `PATH`, and registers
  an entry in **Installed apps**. Requires the Microsoft Visual C++ v14
  Redistributable (x64); current binaries are unsigned, so SmartScreen may warn.
  In-app **Software updates** exports your Profile to the daemon's state directory
  before replacing managed files (stopping with the reason if export fails), keeps
  the uninstaller intact, updates the installed version, and on the first start of a
  newer release offers to import unimported rules from that export when the Profile
  is empty or upgraded (exports are never deleted automatically). Uninstalling removes
  only Precept-owned files, the Start menu shortcut, notification/startup keys
  and the user `PATH` entry; `%LOCALAPPDATA%\precept` (your Profile, config and
  state) is never removed.
- **Windows portable ZIP (`precept-<version>-windows-x86_64.zip`):** unpack into
  a new private folder; supports **Settings → Software updates** without
  touching registry or `PATH`.
- **Linux Desktop `.deb` (`precept_<version>_amd64.deb`):** install with
  `sudo apt install ./precept_<version>_amd64.deb` (installs binaries to
  `/usr/bin`, the systemd user unit to `/usr/lib/systemd/user/preceptd.service`,
  and the desktop entry and icon under `/usr/share`). Update or remove with
  `apt`; removing the package never deletes `~/.config/precept` or
  `~/.local/state/precept`.
- **Linux Desktop portable `.tar.gz` (`precept-<version>-linux-x86_64.tar.gz`):**
  unpack into a user-writable directory such as `~/.local/opt/Precept` (requires
  distribution GTK 4 libraries listed in `README.txt`); supports **Settings →
  Software updates**. Remove only the files listed in `runtime/manifest.json`.

Start with MCP and the session-start briefing. `precept init` offers both for
detected harnesses. Add `--gate` to include the cooperative pre-tool gate.
Read warnings, compaction reminders and correction reminders are separate
opt-ins where Precept offers them. An MCP-only harness can still read project
context and, where allowed, keep work sessions and project memory.
See [Connecting agents](docs/product.md#connecting-agents).

## Build from source

Install the pinned Rust toolchain from `rust-toolchain.toml`, then build the product
binaries:

```text
cargo build --workspace --bins --locked
```

The operator app is a separate Cargo workspace. Build the desktop app with:

```text
cargo build --manifest-path apps/Cargo.toml --workspace \
  --features precept-ui/native --bins --locked
```


## Operator CLI

With the daemon running (the Desktop starts it, or the packaged user service),
`precept` reaches it at this user's default runtime; `--runtime-dir` and
`--endpoint` address another one.

In a Git checkout, `precept init` sets it up from one previewed plan: it
registers the checkout as a project, then lists everything else it would do
(let agents suggest rules and keep work sessions, import the repository's
instruction files from their preview, turn on the recommended built-in
rules, add the MCP entry and session-start hook of each harness found on this
computer) and applies that list on one answer. It ends with the briefing an
agent receives and its size. `--plan` prints the plan without changing
anything, `--gate` adds the cooperative pre-tool gate, and `precept init --help`
lists the choices.

`precept doctor --json` reports redacted, read-only installation diagnostics. Add
`--project NAME` to check a bound project. Exit codes are 0 (ok), 1 (attention), 2
(problem) and 3 (incomplete); it never starts the daemon or changes state. The
Windows package verifier `tools/portable/windows-doctor.ps1` additionally supports
bounded native and optional WSL checks.

`precept profile import FILE --preflight` reports a redacted, read-only import plan.
The actual `--operation-prefix` import creates exported confirmed rules as confirmed
in one step, while pending suggestions arrive as suggestions for exact operator review.

`precept builtins defaults` manages curated workflow and safety rules inherited
by all projects (`--enable`, `--disable`, `--recommended`). The recommended
set covers retry memory, session handoff, project memory upkeep and lasting
preference suggestions. Enable hard guards individually alongside the
project's pre-tool gate.
`precept project builtins PROJECT` lists the rule catalog and sets project
overrides (`--enable`, `--disable`, `--inherit`).
`precept lint-rules PROJECT` reports redacted, read-only repository-rule diagnostics
with stable codes and line/column positions. It uses the registered project root
and is also available to the Desktop Rules page.

For manual personal sync, the Desktop exports one password-encrypted `.age` file
and imports it by selecting the file and entering its password. Preview the exact
changes and resolve conflicts before applying. Independently initialized devices
can merge personal preferences without resetting identity or pairing first.
The file preserves version relationships for changes made on either device;
import never treats a missing entry as deletion or silently trusts the sender.

For headless use, run `precept sync export
--out PREFERENCES.age --passphrase-file PASSWORD.txt` and `precept sync preview
PREFERENCES.age --passphrase-file PASSWORD.txt --out PREPARED.json`. The password
file must be private. Export and first import initialize missing device sync state
through the daemon, preserving existing identity and preferences. Conflicts are
skipped unless explicitly accepted or resolved. Apply the exact template with
`precept sync apply PREPARED.json --operation-id ID --passphrase-file PASSWORD.txt`;
after an unknown outcome, retry the identical command and password. Recipient-key
exchange remains available through `init`, `invitation`, `pair`, `trust` and
`export --recipient`. `status`, `revoke`, `rotate`, `reset` and receipt-proven
`abort` cover advanced operation and recovery. Output files are never overwritten;
passwords are never embedded in prepared templates.


## Operator model

The daemon keeps your Profile in its state directory (`profile.sqlite3`),
creating it on first start, and writes to it until it stops. At startup, the
daemon automatically upgrades a Profile written by the immediately previous
release line (`0.6`) into the current schema atomically, registers existing
checkouts, and keeps the original file untouched as a backup beside it (or leaves
a remembered `startup.json` path untouched read-only). Files of any other
non-adjacent schema are left untouched without fallback; to move across
non-adjacent schemas or between machines, run `precept profile export` and
`precept profile import` (which also registers existing projects named in the
export).

Add a project by choosing one checkout. The daemon validates that path and owns the
registered project set; the UI and agents do not scan for repositories. Sharing a
project with agents is a separate operator action.

Preferences begin as **suggested**. Inspect the exact value, scope, source and
revision before confirming or rejecting them. Project-scoped personal preferences
mask compatible global preferences, but neither can override repository contracts.
Work-session claims remain historical and must be revalidated against the
current checkout.

The desktop sidebar groups Overview, To review, Project rules, Activity,
Memory and Access control under the selected project. **Global** contains
Global rules, Project management, Agents and Personal sync. **System** contains
Runtime and Diagnostics. Settings stays in the footer. See the [operator app guide](apps/README.md) for its review
workflow.

## Data and trust

### Data directories

| Kind | Unix | Windows |
| --- | --- | --- |
| Config | `$XDG_CONFIG_HOME/precept` (default `~/.config/precept`) | `%LOCALAPPDATA%\precept\config` |
| State | `$XDG_STATE_HOME/precept` (default `~/.local/state/precept`) | `%LOCALAPPDATA%\precept\state` |
| Runtime | `<state>/runtime` | `<state>/runtime` |

Config holds `connection.json` and `settings.toml`. State holds daemon-private
project set and the Profile; runtime holds credentials and
endpoint coordinates. Environment roots must be absolute. Durable state never
uses a cache directory.

Upgrading from 0.8.0 or 0.8.1 to 0.8.2 requires no manual backup or import.
The Profile schema stays the same. Activity history from 0.8.0 upgrades
automatically on its first new event. See the [downgrade note](CHANGELOG.md#081)
if you plan to return to 0.8.0.

Only Windows installations still using the `Precept-state` layout from
before 0.4.2 need a manual directory move. Precept does not search for
that directory. Stop the Desktop and daemon and keep a backup. Move `connection.json`
and `settings.toml` into `precept\config`, move daemon state into `precept\state`,
and update any explicit GUI, shortcut or MCP `--runtime-dir` arguments to
`precept\state\runtime`. Validate the new layout before removing the backup.

### Authority and privacy

- Only the native daemon writes Profile state, through typed local IPC requests
  bound to the selected Profile and its write-owner epoch. CLI and UI clients never open writable
  SQLite connections.
- Operators and agents use distinct authority; an agent capability never carries operator writes.
- Document bodies require explicit opt-in and bounded, allowlisted reads.
- Agent-reported actions, daemon observations and independent verification are
  different claims. A saved PASS is not a current PASS.
- Precept does not provide OS sandboxing, credential isolation from same-user processes,
  hidden telemetry, automatic/network synchronization or automatic repository rewriting.
  Personal preference sync is manual encrypted file exchange.
- Keep secrets, credentials, raw conversations, device identifiers and real Profile
  data out of tracked files.

## Documentation

- [Changelog](CHANGELOG.md)
- [Product charter](docs/product.md)
- [Architecture and data ownership](docs/architecture.md)
- [Interfaces and conformance boundary](docs/interfaces.md)
- [Security and privacy limitations](docs/security.md)
- [Operator UI standards](docs/product-ui.md)

## License

Licensed under the [Apache License, Version 2.0](LICENSE). Copyright 2026 ybakiame;
see [NOTICE](NOTICE). Third-party dependencies retain their own licenses.
