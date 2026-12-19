# Threat model and privacy limitations — Rust-native validation runtime

The [product charter](product.md) defines repository authority, user-local review
and independent evidence distinctions. Current controls are native Profile v3,
scoped IPC v2 and a daemon-exclusive writer; validation evidence is not enterprise
enforcement or production activation.

## Threat model

A trusted operator runs the daemon on its own Profile and explicitly configures
trusted local clients. Repository content and agent protocol frames may be untrusted. Same-user
processes with filesystem access can bypass cooperative application controls; this
is **not an OS sandbox** or a credential isolation boundary.

## Hooks and enforcement

Session-start injection and pre-tool gates run inside the agent's harness, as
commands the harness chooses to run. They are **cooperative compliance, not a
security boundary**: an agent or harness that skips the hook, a tool call the
harness does not route through it, a same-user process editing files directly, or
an operator who disables the integration is not contained. The gate fails open
(an unreachable daemon allows the call); there is no fail-closed mode. A denial
means only that a hard rule's guard matched a call a hook actually mediated; each
decision is recorded as evidence, and enforcement is never assumed from a switch.
A proxy chokepoint that mediates tool calls outside the harness would be a
separate design with its own threat model.

## Current controls

- One Profile per daemon at a fixed private path, created only when absent;
  the daemon upgrades a Profile written by the immediately previous release line
  into the current schema at startup, keeping the original file unchanged as a
  backup beside the new one (never deleted or modified) and switching atomically
  after writing and verifying the new file; on any failure the original stays in
  place untouched, the daemon runs without a Profile and says why; the old-schema
  reader lives in one module that the next release line replaces with its own
  predecessor. Files of any other schema are left untouched, with strict complete
  v3 schema/data validation and private owner/mode/DACL/path/file-identity checks.
  For a custom path remembered from the previous release (`state/startup.json` in
  0.6, or operator-only `profile.upgrade_from` / `profile.upgrade.retry` bound
  like other operator writes), the daemon reads the source strictly read-only and
  creates its own Profile, leaving the source file untouched; agents cannot
  trigger upgrades and no directory scanning occurs.
- Only the daemon writes through typed transactions, OS lease and epoch fencing.
  The write owner is held from Profile selection until the daemon stops, and a
  daemon stop drains admitted writes. Each start advances the owner epoch, and
  a mutation bound to an earlier epoch or another Profile is refused. Same-epoch receipts/CAS prevent silently changing or duplicating a request.
- CLI/UI never receive writable SQLite or fall back to a retired runtime. A file
  at the Profile path that is neither this release's schema nor the immediately
  previous release's schema is left untouched and the daemon runs without a
  Profile, reporting why. No write token exists or is persisted: the
  local Operator credential, owner-only in the daemon's runtime directory, sends
  reads and writes alike. A same-user process that can read it could already
  read that directory, so a separate write credential protected nothing.
- The daemon's project set and its Profile live in its private `--state-dir`
  (0700/0600, strict JSON, bounded to 256 projects, written atomically); a damaged
  file refuses start and is never repaired. Each project stores a persistent root
  identity (Unix device/inode or Windows volume/file index). Adding a project is an
  operator action on one chosen path, checked daemon-side (Git root inside the
  daemon user's home; system and control paths refused). Unix also requires the
  home's filesystem and the daemon uid; Windows does not claim token-owner or
  cross-volume enforcement. Startup, Profile selection, reads and write admission verify that identity;
  missing or changed identity makes the entry unavailable without automatic adoption
  or repair. GUIs and the Windows bridge never list or scan directories; agents cannot
  check or add.
- Windows Desktop configuration uses `%LOCALAPPDATA%/precept/config`, daemon
  state uses `%LOCALAPPDATA%/precept/state`, and runtime coordinates and
  credentials use `state/runtime`. Unix configuration/state follow XDG
  config/state with `~/.config/precept` and `~/.local/state/precept` defaults,
  and runtime uses `state/runtime`. Roots must be absolute, durable state never
  uses a cache directory, and no old-name fallback or automatic data move is allowed.
- A managed Windows installation (per-user `.exe` installer or portable ZIP) or a
  managed user-writable Linux portable Desktop installation updates only after an
  explicit Settings action. Its compiled configuration names the GitHub repository and
  Ed25519 manifest key; HTTPS redirects cannot downgrade, older/equal versions are
  refused, and archive size and SHA-256 are verified before NSH stages the directory
  replacement. Downloads stay in the private `state/updates` directory. On Windows,
  top-level Inno Setup uninstaller files (`uninsNNN.{exe,dat,msg}`) are preserved
  during replacement, and `HKCU` `DisplayVersion` is updated only when its recorded
  `InstallLocation` matches the updated root. The app refuses an installation with
  unknown, unlisted or linked files rather than letting replacement remove them, and
  system packages (`.deb`, pacman), development runs and read-only locations report
  self-update as unavailable. Failure during replacement keeps the old installation.
  Restart affects the Desktop, not the WSL daemon, and gives no Profile or write
  authority. There is no automatic startup check, background install, downgrade or
  caller-selected update URL.
- During an explicit Windows Setup upgrade, the installer checks the full
  process image path against the selected installation's `bin/preceptd.exe`.
  It keeps the process handle open, requires a console shared only with Setup,
  and sends Ctrl+Break only to the matching nonzero process group. It never
  broadcasts, forces termination, or invokes WSL to stop a daemon. An
  unconfirmed stop or remaining lock blocks replacement.
- Personal preference sync is manual encrypted file exchange, not a network
  service. Per-Profile identity secrets, trusted-device public keys, clocks,
  tombstones and recovery records live in an owner-only daemon sidecar capped at
  4 MiB; preference values are not copied into routine clock records. Pairing
  requires a signed invitation plus independently checked owner and complete-
  invitation fingerprints; the latter binds the device id and both public keys,
  so a self-signed substitution cannot inherit the owner fingerprint.
  Export supports per-device age encryption or a user passphrase, and every
  file contains its versioned bundle and Ed25519 signature entirely inside age
  encryption. Recipient-key imports require a trusted, non-revoked sender for the
  same owner. Passphrase imports permit independent owners and require the
  operator to review and explicitly apply the exact decrypted contents; they
  never establish persistent trust or claim authenticated sender identity.
  Known revoked senders and changed signing keys remain refused. Apply reopens
  the signed encrypted payload instead of trusting submitted plaintext.
  External ciphertext accepts ordinary file permissions through bounded regular-
  file reads that refuse links and reparse points. Private state and CLI password
  files retain strict owner checks. Identity, trust, rotation, reset and export
  are Operator writes. Missing device identity is initialized only as part of
  an explicit export or import action.
  Apply requires the same current grant, persists pending state before the
  daemon-owned Profile write, and uses exact writer-request receipt lookup plus
  identical retry for crash recovery. A committed receipt can settle after
  write-disable/restart; a proven-uncommitted request is rebound only while the
  destination commit is unchanged. Explicit abort uses the same receipt proof,
  so a lost envelope or passphrase cannot force a blind rollback. Revocation
  prevents new imports while allowing an already admitted pending operation to
  settle. Same-user access to daemon state remains outside the cooperative
  security boundary.
- External agent access is switched per project by the operator
  (`project.agents`): an unshared project has no agent credential, and a held
  token is refused. `precept-mcp` is stdio-only (no port); the GUI shows client
  configuration to copy and never writes other tools' files.
- The daemon admits agent folders under the registered checkout or a verified
  linked Git worktree. It checks up to 64 entries in the registered checkout's
  `.git/worktrees` registry. The candidate entry's `gitdir` and checkout's
  `.git` file must point to each other, and `commondir` must point to the
  registered checkout's Git directory. A bare repository, submodule, mismatched
  pointer, symlink or reparse point cannot establish a linked checkout. Nested
  Git markers end the enclosing checkout's scope, and a linked checkout
  cannot overlap another registered root. Each request from a linked checkout
  rechecks its entry. Repository reads and claim stamps use the verified
  checkout. Grants and daemon-private records stay on the registered project.
- Agent activity is recorded per project as an evidence chain in the daemon's
  private state (`evidence-<project>.jsonl`, 0600). The limits are 1,500 entries
  and 2 MiB. Compaction retains a recent suffix of up to 1,000 events with
  the last dropped hash as its base. Missing build metadata stays unknown.
  Damaged, oversized or unrecognized files block further appends. The daemon
  checks the file against its cached snapshot before writing. Each entry holds
  the daemon build identity, method kind, outcome, counts, the client's
  self-reported label and an optional work session id (from the daemon's
  successful session response or the MCP attribution label for other calls),
  the exact IPC method, serialized request
  parameter and successful response byte counts, an optional eight-hex Task
  correlation id, full/omitted
  preference-entry counts, optional context section byte counts and a scoped-read
  flag, the result mode and entry count of successful memory searches
  (no query, note ids, titles or bodies), bounded session phase timings and a fixed work-state error category
  (never field paths or reasons), for a gate denial the key of the
  committed rule that denied, a stamp (the daemon's release and the commit the
  verified checkout's HEAD names, read by the daemon, never supplied by the
  caller), and for an MCP start its `binding_source` (`cwd` or
  `config`), never values, selectors, paths,
  commands, file contents, session bodies, raw conversations or tokens, plus the SHA-256 of the entry before: an edit or a
  removal in the middle is detected and reported, which is integrity, not a
  signature (whoever can write the daemon's state can rewrite the whole file).
  Refused handshakes, which carry no project, stay in daemon memory. Readable by
  the Operator alone.
- The session-start hook is read-only, uses the project's agent capability,
  stays silent outside a served checkout and fails open. Its entry in Claude Code's,
  Codex's, Kimi Code's, Antigravity's, Qoder's, Qoder CN's, WorkBuddy's,
  WorkBuddy AI's or CodeBuddy's user configuration is added or removed by the daemon only on an
  Operator request carrying the reported file digest, touching only Precept's
  entry and keeping a backup. The same holds for the one `precept` MCP server
  entry in those clients' user configuration, except Qoder and Qoder CN: their
  MCP entry is project-local (`.qoder/settings.local.json`). The daemon derives `cwd` from the registered root,
  writes through the pinned repository writer with no-follow traversal and an
  expected-byte recheck, then removes the old user-level entry only if its
  separate previewed digest still matches. Hooks and unrelated settings are
  preserved. The two files are not an atomic transaction; a cleanup conflict
  leaves the project entry installed and is reported as migration pending. That
  pending state remains visible in status, Doctor and the Agents page, and the
  normal entry-refresh action retries only with a fresh previewed digest. The
  server uses only the capability of the registered project that holds the
  session's folder, so a session never sees another project's tools or context.
  Project-local Qoder MCP is same-host only. Its file names this machine's paths,
  so Precept reports whether Git ignores it, keeps its backup in the daemon's
  private state rather than the checkout, and offers a Precept-marked block in
  the clone's own `.git/info/exclude` (never committed), written like the pointer
  below. The AGENTS.md pointer is written by the daemon only on an Operator
  request carrying the previewed file digest, only between Precept's markers, in a
  served project's root, never through links; Precept never commits. Repository
  writes use private temporary files (0600 on Unix and an owner-only protected DACL
  on Windows), recheck expected bytes before replacement, and never replace a
  concurrent arrival when preview expected absence. This is not a content-CAS lock
  against unrelated concurrent editors.
- The pre-tool gate is off until the Operator turns it on per project
  (`project.gate`). It judges committed hard rules' guards and enabled built-in
  hard guards (using token-boundary shell segment matching and the project's
  effective set from `builtins.defaults` and `project.builtins`), answers through
  the project's agent capability, fails open (an unreachable daemon, a timeout or an unknown tool
  allows the call) and records each decision in the evidence chain. It mediates
  only the calls a harness routes through its hook.
- The optional prompt hook reads the developer's message inside its process
  for a supported harness working inside a served checkout. For a
  possible correction, it requests only the project's note identifiers, kinds
  and titles, then matches titles locally. The prompt and its terms never
  leave the hook process and are never logged, persisted or added to evidence.
- The optional session-end hook is read-only and off by default. Where the
  harness documents agent-visible Stop feedback, it reads the open work session
  and returns at most one continuation asking the agent to update or close it;
  `stop_hook_active` suppresses repeats. WorkBuddy and WorkBuddy AI make no
  request. Delivery is cooperative, never guaranteed, and not an enforcement level.
- Project-bound MCP tools: read-only context and explain tools, and,
  where the operator allows agent writes, `suggest_rule`, work-session and
  project-memory tools; no
  administrative previews, decisions, context-driven approval or tool-supplied
  project selector. `suggest_rule` is accepted only for a project whose agents
  the operator allowed to suggest (`project.propose`, off by default, persisted in
  daemon state) and only while a Profile is selected; normally it
  creates only a `suggested` record with origin `agent` in its own
  project or the personal scope, with duplicates refused. Only when the operator
  explicitly enabled the matching add-only trust switch (`project.agent_maintain`
  for project conventions or `settings.agent_maintain_personal` for personal
  preferences; both off by default, changeable only via Operator capability,
  never by an agent/MCP/prompt) may `suggest_rule` create a **new advisory** rule
  already `confirmed` with `channel = agent`, agent/session/time provenance and
  the allowing switch. Valid replacements and hard or verify proposals create
  separate suggestions for operator review regardless of the switch. Agents
  cannot edit, delete, disable or confirm existing records. Turning a
  switch off stops new auto-confirmation while leaving existing rules active
  until the operator revokes them. Automatically promoted memory suggestions
  always remain `suggested`. There is no separate per-run or waiting-queue count
  limit. Nothing is queued without a Profile.
- Work sessions are agents' own coordination notes: one goal plus a bounded,
  flat list of milestone/task items with explicit state, dependencies, owner and
  blocked reason. Single-item operations and required revision checks prevent
  parallel agents from silently replacing each other's work. They are written
  only where the operator allows agent writes for the project, kept in the
  daemon's private state directory (`sessions-<project>.json`, 0600, never in the
  Profile or the repository) and deleted by the operator at will. Per-project
  and per-session counts (`session_caps`: sessions, items, claims, constraints,
  takeovers, active decisions, inactive decisions) are bounded within
  daemon-enforced hard upper bounds and configurable only through the
  authenticated Operator capability (`settings.session_caps`), never by agents or
  MCP tools; lowering a cap keeps existing sessions readable while refusing new
  additions past the lower cap. `max_sessions` also bounds active open Tasks and
  hot sessions. When every active Task slot is occupied, a fresh start is refused
  explicitly; routine retention never evicts an open Task or its sessions.
  Completed and abandoned Tasks compact into at most 100 `archived_tasks` summaries,
  oldest close first, and the serialized format 3 session file has a hard 4 MiB
  ceiling. Format 2 upgrades atomically to format 3 after complete in-memory
  validation, preserving a non-overwritten owner-only `.v2.bak` sibling; a failure
  before atomic rename leaves the original untouched. Other formats, including the
  retired format 1 reader, are not accepted. Profile data is never migrated by this
  path and Profile export does not back up Tasks or sessions. Sessions are read back by the project's agents as context, never as
  rules, and grant nothing. Validation errors name the field and reason.
  Work-state transition errors may also name stored item ids and states.
  Continuation uses the predecessor's revision and persists both session
  links in a single write. The predecessor stays readable and cannot reopen.
  Only the Operator capability can close a stale open session as abandoned,
  using its expected revision and a bounded reason. The daemon chooses handover
  when unfinished items remain and done otherwise, records operator, time and
  reason, and preserves every item, claim and decision; agent capabilities are
  refused and continued sessions cannot be abandoned. Evidence records the error
  code alone. A Task `external_ref` is only an opaque bounded runtime reference
  (`acp`, `herdr` or `other` plus an id); Precept never mirrors runtime chat
  history or raw transcripts into it. Task constraint acknowledgement is an
  agent-reported state transition inside an existing work-state or close batch:
  `acknowledged` remains level `reported`, never `verified`, and only independent
  evidence may support `supported_by_evidence`. Optional close-time `client_usage`
  stores an initial model label and up to 16 subsequent labels (80 characters each),
  an inclusive-usage flag, numeric token/cost fields, a bounded
  printable-ASCII usage-source label and an estimated-cost flag, all explicitly
  client-reported and unverified. A delegation reference requires an open parent
  in the same project and Task at creation. It grants no rights, proves no
  invocation and never starts a process. Operator `activity.stats` returns only aggregate
  counts (including Task history and memory reuse), byte volumes, error rates, coverage, avoidable-call counts and
  workload/usage totals and percentiles; it does not return model labels,
  usage-source labels, preference values, private paths, session bodies or
  transcripts. Operator-only `sessions.history` exposes project-local Task and
  session ids, timestamps, statuses, revisions, constraint states and counts.
  It omits goals, summaries, claims text, client labels and checkout stamps.
  A separate Operator read, `sessions.decisions`, returns goals, decision
  text, reasons and source metadata on explicit request. Treat the output as
  private, untrusted reports. Avoid sensitive query terms in shell history.
  The daemon reads the selected project's retained records on each call.
  It stores no search index, query log or result cache. Agent capabilities
  cannot call this method.
- Project memory follows the same boundary: agents' notes written only where
  the operator allows agent writes, bounded, kept in `memory-<project>.json`
  (0600) in the daemon's private state, never in the Profile or the repository,
  labelled unreviewed wherever it is delivered, and edited, deleted or cleared
  by the operator at will. Agents may add, correct, replace, dispute, reaffirm
  and forget notes. Replaced and disputed notes are withheld from briefings
  and routine recall searches. Only the operator may settle a dispute. Agent
  forgetting moves an unprotected note into a private list of up to 64 notes.
  The daemon excludes expired entries after 14 days and discards them on the
  next memory access. Forgotten notes are invisible to agents. Only the operator
  authorizes restoration or permanent deletion from that list. Agents cannot
  forget pinned or operator-edited notes. Usage events inherit note deletion
  and recovery. A report may include toolchain, package, platform and mode.
  The daemon records the branch and checkout state where available.
  Matching labels cannot prove the agent tested the target or reported honestly.
  Usage events contain bounded metadata and no query, body, raw command
  or private path. Session references are resolved within the project and
  are attribution hints only. Event history is withheld from agents. Nothing in memory confirms, enables
  or outranks a rule.
- Preference confirmation binds the exact record/revision/scope. Only confirmed
  applicable values reach effective context; repository contracts remain authoritative.
- Document bodies are opt-in, narrowly allowlisted, bounded and contained. Native
  Git commands are shell-free and bounded; configured external filters/submodules
  are refused before status/fingerprint. No repository rewriting or credential scraping.
- Operator rule import reads only the fixed project-relative inventory in
  [interfaces](interfaces.md). The daemon opens the expected root identity, traverses
  each component descriptor-relative with no-follow semantics, refuses links and
  Windows reparse points, never recurses, bounds entries/files/bytes/output, and
  reports only closed skip reasons without OS errors, absolute paths or link
  targets. Agents cannot scan. Imported text is untrusted:
  front matter is strictly bounded, unsupported activation/applicability is
  disclosed rather than guessed, and accepting the previewed import creates the
  selected rules confirmed in one transaction, with the confirm decision recorded
  on each created revision.
- Operator rule lint uses the same project-bound, bounded no-follow rule inventory.
  It accepts no caller root, path or source text, opens only the
  persisted expected root identity, and is unavailable to agents/MCP. Diagnostics carry
  only repository-relative filenames, stable codes, fixed messages and positions;
  source lines, values, rule keys, absolute roots, commands, link targets and raw
  parser errors never leave the daemon. Duplicate/scope and missing-path findings
  are conservative warnings, not semantic proof or enforcement claims.
- Work-session claims are historical. Bounded Fingerprint v1 stores only a digest,
  not raw diffs/files; overflow or missing observations remain unverified.
- No product network listener, remote telemetry, automatic model call, history
  ingestion, credential import or remote synchronization. Local delivery telemetry
  is operator-only and contains only the bounded metadata and aggregates above.

## Limitations

- Native capabilities protect cooperative local protocol admission, not arbitrary
  same-user file access or an agent's independent execution/network behavior.
- An uncertain response may already have committed. Retry must preserve the exact
  immutable request/ID/binding in the same epoch; UI retention is in memory only.
- SQLite sidecars/backups may retain deleted content; deletion is not forensic erasure.
- Selected documents can contain sensitive material. Only attach trusted clients
  and explicitly selected repositories; a historical session record does not authorize actions.
- Fingerprints are bounded, can race concurrent edits and do not attest ignored
  files, submodule internals, builds, devices or complete repository state.
- Rule inventory, selector probes, checked files and fixed import sources use a
  pinned root handle with descriptor-relative no-follow traversal. Persistent root
  identity detects ordinary path replacement while the original root is absent.
  It cannot detect a swap-and-restore completed between requests. This is not an
  OS sandbox: identity is not cryptographic and can be reused after deletion,
  same-user processes can still race Git subprocesses and non-repository files,
  and a process with daemon-state access can rewrite identity.
- No production activation, automatic Profile-at-rest
  encryption, full review/provenance, retention/recovery or release guarantee follows from this validation stage. Only the immediately previous release's Profile schema is upgraded automatically at startup; older schemas remain unsupported.

Never persist secrets, raw transcripts or private identifiers in tracked fixtures.
Source retirement does not delete real databases, local auth or runtime directories.
