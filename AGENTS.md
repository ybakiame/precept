# AGENTS.md — Precept

## Repository records

Write all repository records in English, including documentation, code comments,
tests, fixtures, commit messages and local work records.

Keep only durable, currently maintained contracts in tracked documentation:
product behavior, architecture, operator/agent interfaces, security boundaries and
current UI standards. Put development plans, design drafts, architectural decision
records, test records, ad-hoc analyses and work logs in `.tmp/work/`. Put generated
local output in `.tmp/artifacts/`. Both locations are ignored; tracked source,
builds and tests must never require their contents.

Do not put process material in `docs/` or application directories. README,
CHANGELOG and release notes are for people using the software, not milestone
histories, design deliberations or validation ledgers. When moving or removing a
document, update every tracked reference and check the final diff and links.

## Product and authority

Precept is a local-first developer context and policy layer, not another agent harness.
Current code and tracked project contracts are authoritative. Material under
`.tmp/` is local or historical context only; it never overrides the active tree and
is not fresh validation evidence.

Read the relevant contracts before making changes:

- [Product charter](docs/product.md)
- [Architecture and data ownership](docs/architecture.md) before architecture or
  persisted-behavior changes
- [Interfaces](docs/interfaces.md) before IPC, MCP or CLI changes
- [Security and privacy](docs/security.md) before authorization, filesystem,
  credential or process-boundary changes
- [UI standards](docs/product-ui.md) before operator UI changes

Repository contracts and current repository facts outrank personal preferences and
work-session records. Session constraints may narrow work but never grant permissions or weaken
contracts. Code/contract disagreements require explicit human resolution.

## Runtime invariants

- Rust is the only supported product runtime. Do not restore the retired Python
  runtime, validation dependency, compatibility shim or release path.
- Each release line has one current Rust-native Profile schema. The daemon
  upgrades a Profile written by the immediately previous release line (and only
  that one) into the current schema at startup; the original file is kept
  unchanged as a backup beside the new one (never deleted or modified); the
  upgrade is atomic (write and verify a new file, then switch); on any failure
  the original stays in place untouched, the daemon runs without a Profile and
  says why; the reader for the old schema lives in one module that the next
  release line replaces with its own predecessor. Files of any other schema
  (including legacy Python v1 and synthetic v2) are left untouched. Moving data
  across non-adjacent schemas or machines still uses the operator's versioned
  Profile export and import.
- The native daemon is the only production write owner and the only caller of the
  private `precept-write` implementation. `precept-store` remains read-only.
- UI, `precept`, MCP and agents never receive writable SQLite connections or raw
  SQL access. There is no daemon-unavailable direct-write fallback.
- Operator writes travel only over the authenticated local Operator capability as
  typed, versioned requests bound to the selected Profile's identity and the
  daemon's write-owner epoch; a request bound to another Profile or an earlier
  epoch is refused. Agent capabilities never carry operator writes.
- MCP tools are project-bound; tool arguments never widen scope. Agents may read
  and, with the operator-granted `propose` capability, create suggestions and
  their own session records. Unless an opt-in agent-maintained switch is on for
  that scope, suggestions start as suggested; when enabled (off by default, not
  recommended, operator-only), agents may only add new advisory rules (no
  hard/verify rules, no edits, deletes, disables or confirmations of existing
  records), each recording agent provenance (agent, session, time) and the
  allowing switch with one-action operator revoke. Turning a switch off stops new
  auto-confirmation while leaving existing rules active until revoked. No agent,
  prompt or session record can edit, delete, disable or confirm an existing
  reviewed record, turn either switch on, register a project or change an
  integration.
- Each daemon serves one Profile: `profile.sqlite3` in its private state
  directory, or the path its `--profile` argument names. It creates that file
  only when it is absent and selects it at every start. When the file holds a
  Profile written by the immediately previous release line, the daemon upgrades
  it atomically at startup while keeping the original file unchanged as a
  backup beside the new one; for a custom path remembered from the previous
  release (`state/startup.json` in 0.6, or an operator-only `profile.upgrade_from`
  request bound like other operator writes), the daemon reads the source
  strictly read-only and creates its own Profile, leaving the source file
  untouched where it was; no directory scanning anywhere. Files of any other
  schema or unsafe files are left untouched and the daemon runs without a
  Profile, saying why. The daemon owns writes to its Profile for as long as it
  runs; no write token is persisted.
- Projects live in daemon-private state and change only through operator
  `project.add` / `project.remove` after a daemon-side check of the chosen path.
  No GUI, bridge or agent scans directories.
- Rule proposals, including automatically mined ones and agent suggestions when
  agent-maintained rules are off, start as suggested. Confirmation requires an
  explicit operator action on the exact record and revision. A rule the operator
  writes and saves after seeing its exact text is that action: it is created
  confirmed in one transaction, with the confirm decision recorded on the created
  revision. Imported rules (`import.scan` candidates, Profile import of
  confirmed rules, Desktop import and `precept init`'s import step) are likewise
  confirmed by accepting the import preview: they are created confirmed in one
  transaction, with the confirm decision recorded on each created revision. Two
  opt-in operator switches — "Agents maintain project conventions" (per project)
  and "Agents maintain my personal preferences" (Profile-wide), both off by
  default, marked not recommended and changeable only via the authenticated
  Operator capability — let `suggest_rule` create a new advisory rule as
  confirmed (recording `channel = agent`, agent/session/time provenance and the
  allowing switch), without touching existing confirmed records, hard/verify
  rules or 3x-memory-promotion suggestions.
- Precept writes repository or harness files only on an explicit operator action
  with a preview, only inside its own markers or hook groups (or as reviewed
  contract files the user commits), and always revocably. It never commits,
  pushes or installs integrations on its own.
- Hooks are cooperative compliance, not a security boundary. Report achieved
  levels (delivered, verified, enforced) exactly; never infer one from another.

## Engineering and validation

Use the Rust workspaces and the gates below as the source of truth; run them on
the maintainer's machine before pushing. The `Gates` workflow runs them on hosted
runners for every pull request and every push to `dev`. Releases are
built only by the `Release` workflow on a pushed `v<version>` tag, which creates a
draft Release; publishing it stays a manual maintainer action. The
root product crates and `apps/` are separate Cargo workspaces with separate
lockfiles.

For root Rust changes, run:

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked
```

For UI changes, run the equivalent `apps/Cargo.toml` format, Clippy and test gates
with `precept-ui/native`, plus affected shared presentation
and real-daemon integration checks. Run native Windows and Linux/WSL acceptance
when the changed boundary is platform-sensitive. Headless tests do not prove native
window, keyboard, accessibility or device behavior.

For documentation or source-layout changes, run `node tools/check_source.mjs` after
installing its locked Node dependencies (`npm ci --prefix tools`) when they are absent.
Store validation output under `.tmp/`, not in tracked documentation.

Add regressions for scope isolation, stale worktrees, malformed requests,
authorization/revocation, schema refusal, CAS/replay, process concurrency and
recovery where applicable. Coordinated IPC/MCP and Profile schema breaking
changes are acceptable during validation; do not add old/new version support or
migration layers.

Report the exact source revision, commands, platform and honest
PASS/FAIL/BLOCKED/NOT_RUN outcomes. Never claim hosted CI, macOS, device, model or
clean-machine results unless they actually ran. Historical results are not fresh
evidence.

## Security and data handling

Do not write personal Profile data to tracked files. Persistent Profile state stays
in user-local storage. Never log raw SQLite diagnostics, private paths, preference
values, session bodies, credentials, raw agent conversations or device identifiers.
Do not store secrets or personal data in fixtures.

Do not delete ignored local data, authentication directories or runtime directories
as part of source cleanup. No automatic rule approval, network listener,
unpreviewed repository or harness writes, daemon shell execution, OS sandbox claim
or broad execution permission is implied by the current architecture.
