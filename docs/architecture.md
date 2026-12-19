# Architecture and data ownership

The [product charter](product.md) defines purpose and authority. This document
describes the current Rust-native architecture and its durable target boundaries;
[interfaces](interfaces.md) defines wire-level behavior and
[security](security.md) defines the threat model.

## Topology

```mermaid
flowchart LR
    Operator["Operator"]
    Clients["NSH desktop<br/>native precept"]
    Daemon["Rust daemon"]
    Core["precept-core"]
    Writer["precept-write"]
    Store["precept-store<br/>read-only"]
    Profile[("Daemon-private<br/>Rust-native Profile v3")]
    Agent["Trusted agent"]
    MCP["precept-mcp<br/>reads + permitted agent writes"]

    Operator --> Clients
    Clients -->|"Operator IPC"| Daemon
    Daemon --> Core
    Daemon --> Writer
    Daemon --> Store
    Writer --> Profile
    Store --> Profile
    Agent -->|"MCP stdio"| MCP
    MCP -->|"Project capability"| Daemon
```

The daemon is the only production write owner. Clients exchange typed data and
requests with it; they do not open writable SQLite connections or duplicate domain
resolution.

## Components

| Component | Responsibility | Must not own |
| --- | --- | --- |
| `crates/precept-core` | Curated built-in rule catalog (`precept_core::builtins`), preference resolution, typed context and conflict resolution, token-boundary shell/path gate evaluation, bounded repository document and fingerprint adapters, the agent catalog | SQLite connections, UI, process execution, protocol transport or authorization grants |
| `crates/precept-store` | Explicit-path, strict read-only access to fresh Rust-native Profile v3 | Writes, schema migration or legacy compatibility |
| `crates/precept-ipc`, `preceptd` | Local transport, peer/capability checks, scoped reads, project state, leases and daemon-owned writes | TCP listener or caller-selected wider scope |
| `crates/precept-mcp` | Project-bound stdio bridge for context reads and permitted rule proposals, work sessions and memory | Direct Profile writes, operator decisions or caller-selected scope |
| `crates/precept-write` | Private Profile v3 creation, single-module predecessor startup upgrade and typed transactions with lease/epoch fencing, CAS and receipts | Direct UI/CLI access, arbitrary existing-path writers or generic SQL |
| `crates/precept` | Native operator reads and typed writes through authenticated daemon IPC | Direct database access or a second writer |
| `crates/precept-test-support` | Test-only temporary directories (root from `PRECEPT_TEST_TMPDIR`, refusing any `.git` ancestor) for both workspaces' tests | Anything a product binary links |
| `apps/core`, `apps/client`, `apps/ui` | Pure operator state/presentation; native IPC and Windows→WSL2 bridge; NSH desktop surface | Direct database access, duplicate resolution logic or independent authority |

The root product crates and operator app are separate Cargo workspaces with separate
lockfiles. NSH dependencies do not enter the daemon's dependency closure.

### Agent integrations

`precept_core::agents` lists every harness Precept connects as data: its wire name
(the `--vendor` and IPC value), label, hook and MCP files, how each file is edited
(grouped or named JSON hooks, Kimi TOML hooks; Claude Code JSON, Codex TOML, plain
`mcpServers` JSON or Qoder's project-local entry), the events its hooks accept
(including documented Stop feedback for the optional session-end reminder), its
gate matcher and its hook output shape. The daemon's integration requests, the
entry refresh, `precept-hook`, `precept doctor` and `init`, and the Desktop's
Agents page and Diagnostics all iterate this list. A new harness is one entry;
only a configuration format no entry uses yet needs a new edit module in
`preceptd/src/integration` or `mcp_config`, plus its translated how-to note.

## Windows GUI → WSL2

The Windows-native Desktop can also operate a daemon inside one explicitly
selected WSL2 distribution. WSL owns Linux project paths, daemon and Profile/runtime state. The GUI starts one long-lived `precept-bridge` helper per
connection through `wsl.exe --exec`, without a shell, TCP, port forwarding or
mirrored networking.

The helper loads operator capabilities inside WSL and forwards only typed requests
to the same daemon authority used by local clients. Tokens never cross the stdio
boundary. It cannot validate or approve mutations, open SQLite or start agents. The framing, allowlists and uncertainty behavior are defined
in [interfaces](interfaces.md#windows-gui--wsl2-bridge).

The secondary WSLg Linux GUI path connects directly to the same WSL daemon over
Unix IPC and does not use the bridge. WSLg evidence is not standalone Linux support
evidence.

By default a Windows Desktop connects to the daemon on this computer over its
current-user named pipe; WSL is an extra target the operator chooses, needed by
agents that run inside WSL, which reach only the WSL daemon. The two daemons
keep separate Profiles. Its conventional local check uses
`%LOCALAPPDATA%/precept/state/runtime` and endpoint `precept`. When the
connection in use is this computer, the Desktop starts its daemon at launch
unless it already answers (and **Start** does the same): the `preceptd.exe`
beside the Desktop with the matching private daemon state directory. The daemon
then serves its own Profile; the Desktop never chooses one. The daemon outlives
the Desktop. On Windows, the Desktop ships as a per-user `.exe` installer (defaulting
to `%LOCALAPPDATA%\Programs\Precept`) and a portable ZIP, both keeping the daemon and
CLI tools in `bin/`. On Linux and macOS the local check uses
`$XDG_STATE_HOME/precept/runtime` (default `~/.local/state`); the start uses the
packaged systemd user unit when it is installed, otherwise the `preceptd` beside the Desktop (inside `Precept.app` on
macOS) or in `~/.local/bin`, run in its own process group with the unit's
state, runtime and endpoint arguments. Linux Desktop releases ship a `.deb` package
(installing binaries in `/usr/bin`, the user unit in `/usr/lib/systemd/user/preceptd.service`,
and desktop integration in `/usr/share`) and a portable `.tar.gz` archive. The macOS
app is an ad hoc signed preview built as a workflow artifact, not a release.

Before replacing a busy `bin/preceptd.exe`, Windows Setup requests a graceful
stop of the native daemon started by Desktop in that installation. Setup waits
up to ten seconds for exit and checks the file again before managed cleanup.
If it cannot confirm both exit and availability, installation stops for retry.
The normal post-install Desktop launch remains optional.

On Windows, Desktop configuration (`connection.json`, `settings.toml`) lives in
`%LOCALAPPDATA%/precept/config` and daemon state (the project set and the
Profile) in `%LOCALAPPDATA%/precept/state`; runtime coordinates and
credentials live in `state/runtime`. On Unix, configuration uses
`$XDG_CONFIG_HOME/precept` (default `~/.config/precept`) and state uses
`$XDG_STATE_HOME/precept` (default `~/.local/state/precept`), with runtime in
`state/runtime`. Environment roots must be absolute; durable state never uses a
cache directory. The app does not fall back to the retired `Precept-state` name
or move existing data automatically.

## Data ownership

| Data | Authority / source of truth | State and change path |
| --- | --- | --- |
| Personal preferences, including project-scoped choices | Human-reviewed user-local SQLite | Explicit operator action; never tracked Profile files |
| Project switches (`propose`, `gate`, `agent_maintain`) | Daemon-private `projects.json` | Explicit operator action per project (`project.propose`, `project.gate`, `project.agent_maintain`). All three default off |
| Daemon rule-trust and session-cap settings (`agent_maintain_personal`, `session_caps`) | Daemon-private `projects.json` | Explicit operator action (`settings.agent_maintain_personal` defaults off; `settings.session_caps` defaults to standard per-project/per-session caps) |
| Built-in rule activation | Daemon-private `projects.json` | Operator `builtins.defaults` and `project.builtins` set personal defaults and project overrides |
| Personal sync identity, trust, clocks, tombstones and apply recovery | Daemon-private per-Profile sidecar (`personal-sync-<profile_id>.json`, format 1) | Explicit operator pairing/trust/export; preference changes go through the daemon-owned writer |
| Project contracts | Repository-owned AGENTS/docs and reviewed engineering configuration | Bounded live reads; no automatic prose interpretation or file creation |
| Tasks and work sessions | Daemon-private state (`sessions-<project>.json`, format 3) | A project-scoped `Task` outlives its sessions and owns standing constraints with `recorded`, agent-`acknowledged` or `supported_by_evidence` states, timestamps and provenance; every session names its `task_id`. A fresh `start_session` creates an implicit open Task, continuation or `task_id` attaches to the existing Task, handover keeps it open, the last done session completes an implicit Task, and operator abandonment abandons an implicit Task with its only open session. Completed and abandoned Tasks compact into bounded `archived_tasks` summaries; active Tasks and their sessions are never routinely evicted. Sessions retain flat structured items, single-item operations and required CAS; open, handover (waiting for pickup) and closed, with explicit takeover and continuation (`continues_session` carrying open items as `continues` links, constraints and recent active decisions as `carried`); compact update replies (`rev`, changes, warnings); claims and decisions stay reported and daemon-stamped, while observed, enforced and verified levels are attached at close; stale-session operator abandonment, `sessions.delete` and `assess.get` remain available |
| Project memory (environment, cautions, lessons, attempts) | Daemon-private state (`memory-<project>.json`); agents' notes, unreviewed, below rules and code | Agent `memory.*` where the operator allows agent writes, with `mine`/`since_ms`/`upkeep` recall filters, a 14-day recoverable agent `forget`, and a read-only `memory.index` for correction hooks; operator `memories.*` edits, restores, pins, deletes, clears and manages recently forgotten notes (`memories.forgotten.*`); confirmed environment notes move in by one operator write |
| Project registration | User-local Profile plus daemon-private project state | Operator `project.add` / `project.remove` after checking one chosen path; `project.register` records a listed project in a newly selected Profile at its pinned root, or moves a record that Profile kept at a project's old root (listed `moved`); `project.relocate` moves a listed project to another checked root, keeping its name and everything scoped to it; the operator's display name (`project.label`) is daemon-private presentation, never an identity |
| Suggestions and reviews | User-local SQLite proposal/review records | Approval binds exact content, revision and scope; repository changes still need repository review |
| Effective context | Derived from current sources and review state | Any cache requires source versions and invalidation; never outranks sources |
| Session constraints and claims | Historical local records | Frozen references/content versions describe history, not live policy or execution authority |
| Provenance/evidence | Minimal local records with reporter/observer/verifier attribution | No raw transcript or credential store; export requires explicit selection |

Tasks and sessions are not Profile records. Profile export does not back them up.
On the first load or write of a format 2 session file, the daemon parses and
validates the complete file in memory, follows `continues_session` / `continued_by`
links to group each chain into one Task (using the root goal, union of constraints
and latest acknowledgement state), and gives every unlinked session an implicit
Task. It then creates a non-overwriting owner-only `sessions-<project>.v2.bak`
sibling (adding a timestamp when needed), writes and fsyncs format 3 to a sibling
temporary file, and atomically renames it over the original. A parse, validation,
backup or pre-rename write failure leaves the original format 2 file untouched;
temporary files are removed. Format 1 and all other session formats are refused.

An optional session `delegated_by` edge records a client's attribution to an
open parent within the same Task at creation. It has no effect on ownership,
authorization or scheduling. Removing the parent clears the edge. Model changes
and usage are optional close reports on the retained session. Neither these
reports nor decision bodies survive compaction into a Task summary.

The daemon bounds active Tasks by `max_sessions`, hot sessions by `max_sessions`,
archived Task summaries by 100 and the serialized file by 4 MiB. It compacts only
completed or abandoned Tasks during routine retention, never silently evicting an
open Task or one of its sessions. When trimming the oldest summaries is
sufficient to meet the byte limit, the daemon preserves full session details.

The daemon's private state contains the registered project set and its Profile
(`profile.sqlite3`). Each project entry stores its canonical root and persistent filesystem
identity (Unix device/inode or Windows volume/file index). Registration is not
permission to discover or share every project. The daemon checks only the path chosen
by the operator and refuses system, control and otherwise ineligible roots; Unix
also enforces the daemon uid and home filesystem. Entries without identity, or whose
current root does not match the stored
identity, stay listed but unavailable; the daemon never adopts or repairs them
automatically. The operator can explicitly remove and re-add such a project. GUI,
bridge and agent clients never scan directories.

The project state stores one initially empty set of built-in defaults for all
projects. Each project stores explicit on and off overrides. The daemon
resolves enabled built-ins as the defaults plus the project's on overrides,
minus its off overrides. Removing a project clears both override sets. The
pre-tool gate remains an independent per-project switch.

## Profile and write ownership

Only fresh Rust-native Profile v3 (`PRAGMA user_version=3`) is served. The daemon
upgrades a Profile written by the immediately previous release line (0.6,
`user_version=1`) into the current schema at startup; the original file is kept
unchanged as a backup beside the new one (never deleted or modified); the upgrade
is atomic (write and verify a new file, then switch); on any failure the original
stays in place untouched, the daemon runs without a Profile and says why; the
reader for the old schema lives in one module (`crates/precept-write/src/upgrade_v06.rs`)
that the next release line replaces with its own predecessor. Files of any other
schema (including legacy Python v1 and synthetic v2) are left untouched. Moving
data across non-adjacent schemas or machines still uses the operator's versioned
Profile export and import; accepting the import confirms its previously confirmed
rules in one transaction and registers projects whose roots still exist.

The daemon creates its Profile only when the file is absent, never overwrites an
existing current-schema file, and selects it at every start. When its default
Profile path is absent and a previous-release custom path was remembered
(`state/startup.json` in 0.6, or an operator-only `profile.upgrade_from` request
bound like other operator writes), the daemon reads that source strictly read-only
and creates its own Profile, leaving the source file untouched where it was; no
directory scanning anywhere. A file that is neither this release's schema nor the
immediately previous release's schema, or that fails a safety check, is left
untouched; the daemon then serves no Profile and `profile.info` names the reason.
Selecting the Profile takes its write owner for the rest of the run and advances
the owner epoch; mutations bind the Profile id, generation and that epoch.

Only the daemon links and invokes `precept-write`. The Operator capability sends
reads and writes; agent capabilities never carry operator writes. Transactions use exact typed commands, expected
revisions or absence, immutable operation IDs, request digests, same-epoch receipts
and strict preference transitions. Disabling writes drains admitted work and
prevents new admission. An uncertain transport result may already have committed;
only an explicit identical retry can settle it.

During validation, coordinated wire-schema and Profile-schema breaking changes are
acceptable. Do not introduce dual-version support or migration layers.

## Repository contracts and context resolution

Repository rules are current project sources, not personal Profile values. They
live in `.precept/rules/<id>.md`: one rule per file, TOML front matter between `+++`
lines (`key`, optional `title`, `allowed`, `tags`, `priority`, `enforcement`,
`[applies_to]`, `[[check]]`, `[[guard]]`; unknown fields refuse the file) and the
rule's Markdown text below. At most 64 files of 16 KiB each are read through a pinned
root handle and descriptor-relative no-follow traversal; links and Windows reparse
points are never followed. A file Git tracks with no uncommitted change is reviewed through
the repository and served; any other file is listed as pending (id and key only)
and masks nothing. Any invalid file refuses the whole source, naming the file.

A served rule replaces Profile preferences and enabled built-in rules of its key
where it applies; one with `allowed` values keeps preferences whose value it
allows and reports unresolved conflicts. Confirmed preferences outrank enabled
built-in rules on the same key. Shell guards match a command's tokens, not raw
substrings: consecutively, or as the same program with the guard's words in order
and its flags in any order within one segment (`;`, `&&`, `||`, `|`); see
[Interfaces](interfaces.md). Checks
(a file exists, contains or lacks a substring, or a TOML/JSON
value equals an expected one) run read-only against the repository on every read.
One resolution shares a pinned-root checked-file cache, including parsed TOML/JSON,
across all applicable rules. Each file is at most 256 KiB; a resolution
reads at most 64 distinct files and 1 MiB of checked-file content in aggregate.
Exhaustion marks the affected checks `unavailable` with `budget_exhausted`, never
`verified`, and `contract_resolution.check_io` reports reads, bytes, cache size
and exhaustion. Each served rule carries `verified`, `failing` (with the first failure),
`unchecked` or `unavailable`. Existing allowlisted documents remain valid document
sources. Ordinary repository prose is not automatically parsed into rules. The
only prose-import path is an explicit Operator `import.scan` over the fixed,
bounded agent-rule inventory in [interfaces](interfaces.md); it remains a read,
and accepting the previewed selection creates those rules confirmed in one
transaction. Onboarding never scans, scaffolds or rewrites AGENTS.md or
rule files.

The resolver binds one registered project, rechecks registration and reads live
Git/allowlisted metadata. A compatible project preference masks a global preference
for the same key; within one scope/key, the newest confirmed ID wins. Suggested,
rejected and deprecated records are excluded. Document bodies are explicit opt-in.

Typed resolution represents applicability, masking, conflicts and unknown inputs
explicitly. Caller-supplied selector labels affect applicability only; they never
grant authorization. Repository claims outrank personal confirmation. Missing or
malformed source data refuses or narrows affected output rather than widening it.
Private resolution explanations are not exposed wholesale to agents.

Memory recall diagnostics add an optional result mode and count to new
events. Older events retain their original hashes. An older daemon with a
strict diagnostics reader can reject an activity file containing newer
fields on downgrade. The Profile schema is unchanged.

Memory revisions and bounded usage events live with the note under the same
daemon lock and atomic file replacement. Older notes start at revision 1 for
the retained text, with unknown earlier revision numbers. Strict older readers
can reject memory files after new fields are written. Delivery changes neither
weight nor the confirmation window. Duplicate bodies preserve evidence.
The daemon checks report revisions and existing evidence scope under the
same lock as the mutation. Only explicit reaffirmation samples the
bounded Git checkout fingerprint for memory. The stamp describes the checkout
at report time. It cannot prove that the reported check ran.

Evidence uses a format 2 header. On the first append to a valid format 1
file the daemon atomically writes the new header and retained chain together.
Existing event hashes remain valid. A format 1 reader rejects the new header,
so downgrading binaries alone cannot resume evidence collection. Preserve a
pre-upgrade copy separately when rollback is needed. Failed writes never
advance the cached sequence. A partial final record requires recovery before
recording can resume.

A work-session claim is stamped with the HEAD and bounded worktree
fingerprint it ran on. A single update or close uses one checkout observation
for its batch of claims and its reply. Later requests resample the checkout.
A claim reads as historical once the checkout moves. Missing
observations remain unknown. Historical claims and source labels do not constitute
fresh verification or a complete provenance engine.

## Trust

MCP is project-bound: one server binds to the registered project whose root—or
a daemon-verified linked Git worktree of that repository—holds the session's
folder, and serves nothing elsewhere. The process captures its launch directory
once, including a configured working directory. Client roots cannot rebind it.
Started activity records only `cwd` or `config`, never a path. Historical
`roots` values remain readable. Linked worktrees are verified strictly
from the registered repository's own `.git/worktrees/<name>/gitdir` registry.
The worktree's `.git` file must point back to that exact entry and the entry's
`commondir` must point to the registered Git directory. Registry enumeration
is bounded to 64 entries. Links, reparse points, bare and submodule layouts
are refused. In a linked worktree, briefings, `get_effective_context`,
repository rules and contracts, HEAD/branch/worktree-clean facts and claim
stamps come from the worktree's checkout (exposing only the worktree's folder
name and branch, never a private absolute path), while memory, work sessions,
suggestions and grants remain shared across the project. Local IPC
separates operator and project-bound agent capabilities; OS
user identity alone does not grant an operator role. Unix sockets and Windows
named pipes remain local, without a browser gateway.

Agent-reported actions, daemon observations and independent verification are
separate claims. Checksums detect specified content differences, not reporter
identity or event truth. Same-user filesystem access bypasses cooperative protocol
boundaries; see [security](security.md).
