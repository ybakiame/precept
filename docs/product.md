# Precept — product charter

**Precept gives every coding agent you use reviewed, scoped engineering context —
your preferences and your project's contracts — through each agent's own
channels, and keeps an honest record of what was delivered, verified or enforced.**

Tagline: *reviewed context for coding agents, kept true.*

Its purpose is to make the right rules reach the right agent, explain why they
apply, keep them true against the real repository, preserve continuity when work
moves between agents, and never confuse delivery with verification or
enforcement. "Control" means scoped context, explicit operator decisions and
cooperative enforcement where a harness offers it; it does not mean a local
application can contain a same-user agent.

This charter defines durable product direction and boundaries. Implemented protocol
and platform details live in [architecture](architecture.md),
[interfaces](interfaces.md) and [security](security.md). A capability this charter
permits is not implemented until those documents describe it.

## User and problem

The primary user is a developer working in local Git checkouts with one or more
coding agents (Claude Code, Codex, Kimi Code, Antigravity, Qoder, WorkBuddy,
CodeBuddy and others). Rules live in
per-tool files and memories that drift apart; agents do not reliably ask for
context; documentation rots; switching agents loses the goal, the to-do list and
the constraints; an old test claim turns into a false current PASS. The developer
needs one reviewed account of what applies, delivered to every agent, with an
honest statement of what was actually checked.

The product is useful with one agent. It does not replace the user's editor or
harness, schedule a fleet or store conversations.

## The loop

Precept closes one loop. Each stage states what it achieved; none implies the next.

| Stage | What happens | Achieved claim |
| --- | --- | --- |
| Resolve | Select the rules that apply to this project, agent, path, language and task; record why each applied, lost, was filtered or disabled; surface conflicts | Explained |
| Reach | Deliver them through the agent's channels: MCP reads, session-start injection, a managed pointer in the repository's agent files | Delivered |
| Verify | Check rules and documentation claims against the real repository | Verified (only what a check covered) |
| Enforce | Where a harness has a pre-tool hook, deny calls that break a hard rule | Enforced (only calls the hook mediated) |
| Continue | Carry goal, work state, constraints and achieved levels to the next agent, which re-verifies | Historical until re-verified |

## Rules and scopes

Everything Precept delivers is a **rule** with an id, a body, a kind, tags,
applicability (agents, paths, languages, task tags), priority, an enabled state,
a declared enforcement intent (advisory, verify, hard), optional checks, an
origin and a review history.

| Scope | Lives in | Authority |
| --- | --- | --- |
| Built-in | Curated catalog compiled into Precept, with defaults and project overrides in daemon-private state | Operator opt-in, below repository rules and confirmed preferences |
| Personal | The user-local Profile | Operator review |
| Project preference | The Profile, keyed by project | Operator review |
| Project contract | The repository (reviewed rule files) | Repository review |
| Project memory (this machine's environment, cautions, lessons, attempts) | The daemon's private state, per project; never committed | Agents keep it; the operator edits or deletes it; unreviewed |

Current repository facts and project contracts outrank confirmed preferences,
which outrank enabled built-in rules; project memory and work sessions remain
descriptive context. A code/contract disagreement is surfaced for human
resolution, never silently resolved. Session constraints may narrow work but never
override contracts or grant permissions. Project memory is descriptive context:
it never supersedes a contract, preference, or enabled built-in rule.

Using advice does not verify it. Missing evidence for another platform or
version leaves the original note intact. Agents replace or dispute a wrong memory note as soon as the developer
corrects the underlying belief. Replaced and disputed notes leave routine
delivery immediately and remain available to the operator, who can restore
or delete a disputed note. Unpinned notes without reaffirmation or operator edits start
fading earlier. Search and body delivery alone never increase confidence or
extend the confirmation window. Reported adoption and verification stay distinct. A new or resumed work session suggests up to three notes
related to its goal and items for the agent to recall before relying on them.

Repository-owned contract files and reviewed engineering configuration remain the
source of truth. The Profile never holds a hidden authoritative copy of repository
contracts. Document contents are shared only through explicit, bounded reads.

## Agents: read and propose, never decide

Per project, the operator grants agents up to three capabilities: **read**
(context, explanations, conflicts, search, work sessions), **propose** (create
suggestions; record their own session work state and evidence)
and **gate** (answer pre-tool checks). No agent capability confirms, rejects,
edits, deletes, enables or disables a reviewed record, enables agent-maintained
switches, registers a project or changes an integration. By default, agent
suggestions are durable only after the operator confirms the exact record;
editing a reviewed value is a new suggestion. Optionally, the operator can turn
on one or both off-by-default, non-recommended switches — **Agents maintain
project conventions** (per project) and **Agents maintain my personal
preferences** (Profile-wide) — so `suggest_rule` creates new **advisory** rules
directly as confirmed (never hard/verify rules, never replacing or modifying
existing rules), with recorded agent/session/time provenance and one-action
revocation in Review. Proposals for updates, hard rules and verification rules
still go to Review. Turning either switch off stops future auto-confirmation
while leaving existing agent-confirmed rules active until revoked. A rule the
operator writes in Precept is saved confirmed in one step: writing it is the
review.

Automatic learning (for example, a repeated gate denial or test failure becoming a
suggested rule) may only create suggestions, never bind a rule.

An Operator can explicitly preview rules from known AGENTS.md, CLAUDE.md, Cursor,
Continue and Copilot files in one registered project. The bounded import keeps
source provenance, reports anything it cannot represent exactly and changes no
source file; accepting the preview confirms the selected rules in one transaction
with the confirm decision recorded on each created revision.

## Connecting agents

Two channels carry rules to an agent; use both where the harness allows it.

| | Hooks only | MCP only | Hooks + MCP (recommended) |
| --- | --- | --- | --- |
| How rules arrive | A briefing at session start and after compaction, without the agent asking | When the agent calls `get_effective_context`; an agent that does not call gets nothing | The briefing always; details on demand |
| What the agent reads | Confirmed preferences, a bounded index entry for every applicable repository rule (key, title, enforcement, check state and full-text pointer), work-session summaries, and a bounded project memory index | Applicable rules narrowed by path, language or task; optional documents; session summaries and a memory index with full records on demand | Both |
| Can the agent give back | No (read-only) | Yes: rule suggestions and updates, its work session, project memory | Yes |
| Continuity across agents and compaction | Sees work others left, cannot record its own | Reads sessions and records its work when granted | The full loop |
| Harnesses | Claude Code, Codex, Kimi Code, Antigravity, Qoder, Qoder CN, WorkBuddy, WorkBuddy AI and CodeBuddy, set up by Precept; others with Claude Code's hook format connect themselves through the `precept-connect` skill | Any MCP client | Claude Code, Codex, Kimi Code, Antigravity, Qoder, Qoder CN, WorkBuddy, WorkBuddy AI and CodeBuddy |

The MCP channel binds only when the harness delivers the session folder through
its launch directory or server configuration; MCP roots are a legacy supplement
(deprecated in MCP 2026-07-28, SEP-2577). Qoder and Qoder CN do not offer
roots, so Precept gives each registered project its own local
`.qoder/settings.local.json` MCP entry with `cwd` set to that project's root; the
two editions share this project-local MCP switch while their hooks stay in their
separate user configuration files.

A work session keeps one large `goal` and a flat list of milestone/task items.
Items carry explicit state, dependencies, optional owner and blocked reason;
agents update them through single-item operations with revision checks instead
of replacing whole lists. Another conversation can read the full session, resume
it explicitly, or append work without deleting unrelated items. Briefings group
items by state. An open session idle for more than 24 hours is labeled stale;
continued sessions are excluded. The operator can close a stale session as
abandoned with a reason: the daemon hands it over when unfinished items remain
or closes it done otherwise, and the full record stays readable. Agents cannot
perform that operator action.

Precept sets up and supports Claude Code, Codex, Kimi Code, Antigravity, Qoder, Qoder CN,
WorkBuddy, WorkBuddy AI and CodeBuddy. Kimi Code reads MCP from
`~/.kimi-code/mcp.json` and supports Precept's SessionStart, PreToolUse and Stop
entries in `~/.kimi-code/config.toml`. Post-read, pre-compaction and prompt hooks
use the grouped JSON adapters with the full event set; session-end reminders use
Stop where the harness documents agent-visible stop feedback (all built-in
adapters except WorkBuddy and WorkBuddy AI). WorkBuddy and WorkBuddy AI keep separate
data roots; CodeBuddy's CN and international editions share one. WorkBuddy and
WorkBuddy AI ask the operator to trust a newly written MCP server in their
connector settings; CodeBuddy Code asks for a one-time review of hooks written
directly into `settings.json` in its `/hooks` menu. Any other agent connects
itself: `precept skill` prints the `precept-connect` skill with this machine's
MCP command and hook commands, and the agent follows it with the developer's
approval. Such connections are the developer's own configuration; Precept does
not report or manage them.

Built-in harness integrations need a session-start event that can deliver a
briefing and a pre-tool event that can deny a covered tool call. The gate still
requires operator opt-in. `precept init` offers MCP and session briefing by
default and adds the gate with `--gate`. With MCP alone, an agent can call
`get_effective_context` before planning or editing and after compaction. It
can read work sessions and, where granted, update them and project memory.

The Agents page offers these add-ons independently where Precept has an adapter:

| Add-on | What it adds | When to use it | Cost |
| --- | --- | --- | --- |
| Pre-tool gate | Denies shell commands and file writes that break a hard rule's guard | Things that must not happen (force pushes, editing sensitive files), backed by committed hard rules or enabled built-in hard guards | One local question per mediated tool call; only calls routed through the hook; not a sandbox |
| Stale-document warning | After a file read, tells the agent when committed rule checks on that file fail | Documents that drift from the code, with checks committed | One local question per read; Claude Code, Qoder, Qoder CN, WorkBuddy, WorkBuddy AI and CodeBuddy; never blocks |
| Compaction reminder | Sends work-session guidance to the harness before compaction | Long sessions where the harness surfaces the guidance | One local context read. The hook does not save work or guarantee a model turn before compaction |
| Memory correction reminder | Reminds agents to replace or dispute corrected notes and to record newly stated work constraints | Keeping corrections and constraints available to later sessions | One title-only local read per detected correction. The prompt stays in the hook process. Offered to the same harnesses as the stale-document warning |
| Session-end reminder | At Stop, gives the agent one continuation to update or close its open work session | Preventing an open session from being forgotten when a turn ends | Off by default. One read-only context request and at most one continuation; suppressed when `stop_hook_active` is true. Claude Code, Codex, Kimi Code, Antigravity, Qoder, Qoder CN and CodeBuddy; WorkBuddy and WorkBuddy AI unsupported |
| AGENTS.md pointer | Tells agents that read AGENTS.md to call the `precept` MCP server | Agents without a session-start hook, or MCP-only setups | Committed: teammates without Precept see a pointer to a server they do not have; best for solo repositories or teams that all use Precept |
| Rules in Git (`.precept/rules`) | Conventions that travel with the repository, reviewed like code, for every person and machine; checks and guards | Shared conventions; checks ("verified"); repository-owned guards | Kept and committed in the repository; uncommitted files do not apply |

The gate evaluates committed hard rules first and then enabled built-in hard
guards not replaced by a repository rule of the same key: Profile conventions
never deny a call. Built-in rules never turn on automatically. The personal
defaults start empty. The operator can enable individual defaults or confirm
the recommended set for all current and future projects: retry memory, session
handoff, project memory upkeep and lasting preference suggestions. The three
hard guards remain available for explicit selection. Each project can
explicitly turn a rule on or off, or inherit its default. A built-in hard
guard requires the pre-tool gate to be on in that project. The operator can
preview and export any catalog rule into `.precept/rules/` to customize it
for a repository. The pointer matters
most without hooks; with hooks the briefing already tells the agent where its
context is.

A path that grows with need: start with hooks + MCP and rules in the Profile; commit
stable project conventions with checks when a team shares them; add guards and the
gate for what must never happen; use MCP with the AGENTS.md pointer for agents that
have no hooks.

## Integrations Precept writes

Precept may write, only on an explicit operator action with a preview, and always
revocably:

- a Precept-marked pointer block inside a repository's `AGENTS.md`, touching
  nothing outside its markers;
- Precept-owned hook groups and the one `precept` MCP server entry inside a
  harness's own configuration, touching nothing else; for Qoder and Qoder CN the
  MCP entry is instead the project-local `.qoder/settings.local.json`, with a
  daemon-derived `cwd`, written through the pinned repository writer;
- repository rule files under `.precept/rules/`, as a change the user commits
  through their own review.

It never commits, pushes, rewrites other content, scans for repositories or
installs integrations on its own. Project memory never enters a committed file.

## Assurance and honesty

A delivered rule is not a followed rule; a passing check covers only what it
checked; an enforced rule covers only the calls a hook mediated; a semantic or
model-judged assessment, if ever offered, is labelled as such and never counted
as Verified or Enforced. Hooks are cooperative compliance, not a security
boundary: an agent that does not run the hook, or a same-user process, is not
contained (see [security](security.md#hooks-and-enforcement)). Checksums and hash
chains detect alteration; they are not signatures and do not prove a reporter told
the truth.

## Primary workflows

1. **Set up a project.** Register a checkout explicitly, share it with agents,
   apply the integrations you choose from a preview, import existing rule files
   from their preview, and lint repository rules with line/column diagnostics. Rust,
   Git, security and testing templates are previewed and copied for review; Precept
   does not write them.
2. **Review.** Inspect agent suggestions and other unconfirmed proposals with their source, scope,
   tags, affected files, conservative duplicate/similar pointers and retained
   project gate evidence; confirm or reject the exact record, singly or in bulk.
   Accepting an import preview instead confirms its imported rules in one step.
3. **Work with any agent.** Agents receive the applicable rules at session start
   and on request, and propose what they learn.
4. **Keep it true.** Run contract checks and documentation claims against the
   repository; stale documentation is reported to the agent and the operator.
5. **Hand over.** Close a session with its goal, work state and achieved levels;
   the next agent compares the current repository and re-verifies.
6. **Assess.** See who reported, observed, checked and enforced what, on which
   revision, and what remains unknown.

## Ownership and platform

Personal Profiles, review state, project memory and session records belong in
user-local storage owned by the native daemon, the only writer. Project contracts
belong to the repository. Rust implements domain logic, the daemon and local IPC;
NSH Rust provides the desktop operator experience. Precept does not
launch or supervise agents; closing a UI does not stop the daemon.

## Non-goals and claims

- No replacement agent harness, agent launcher, terminal multiplexer, fleet
  scheduler, automatic worktree orchestration or autonomous repository rewriting.
- No default or unapproved rule auto-confirmation (opt-in agent-maintained advisory
  switches are off by default), chat-history mining, raw transcript ingestion, hidden
  telemetry, credential scraping or background model calls.
- No cloud account or remote service requirement. Any future team sharing keeps
  runtime state out of repositories and private data local unless the user
  explicitly exports it.
- No OS sandbox, trusted execution attestation, digital-signature claim, universal
  MCP certification or guaranteed vendor behavior.
- No platform, accessibility, device, model or clean-machine support claim inferred
  from compilation, headless tests or historical evidence.

Precept remains at validation stage. Packaging, installation, release and real-profile
activation require their own explicit decisions and current evidence.
