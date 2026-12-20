# Precept — product charter

**Precept helps coding agents understand which rules to follow and helps
developers see what agents did, why they did it, and whether to trust the result.**

*Make rules clear, actions traceable, and results verifiable.*

Developers set the rules and decide whether to accept the work. Agent tools
choose who does it, split it into tasks, schedule it and run it. Precept
provides the applicable guidance and keeps evidence for review across tools.

This charter defines durable product direction and boundaries. Implemented protocol
and platform details live in [architecture](architecture.md),
[interfaces](interfaces.md) and [security](security.md). A capability this charter
permits is not implemented until those documents describe it.

## User and problem

A developer can switch coding tools in the middle of a change and lose the
reason for an earlier decision. Even with one tool, a test report may describe
a checkout that has since changed. Developers need to see which rules apply
now and which parts of a previous report still need checking.

## Four questions guide product decisions

| Question | What a developer should be able to inspect |
| --- | --- |
| What should the agent follow? | The applicable rule, its source and scope, and any conflict that needs a human decision. |
| What did the agent do? | The work it reported, the events Precept observed and the changes a reviewer can check in Git. |
| Why did it do that? | A recorded choice and its stated reason, with the source session and any relevant requirements, files or experiments. |
| Can I trust the result? | Who reported or checked what, on which revision, and what remains untested or uncertain. |

A reason is an explanation someone recorded for review. Never infer one from
event order or try to reconstruct private model reasoning. Missing evidence
leaves a question open. A human accepting a change is a separate decision
from a check passing.

For a proposed feature, identify the question it answers, the evidence it
needs and the limits a user should see. Prefer connecting existing records
over collecting more data. Keep the meaning of a record consistent across
tools even when their capabilities differ. Recording a handoff and why it
happened helps a reviewer. Choosing the next agent belongs to the agent tool.

## What Precept can establish

Each stage makes a separate claim. Delivery alone establishes no compliance.

| Stage | What happens | Achieved claim |
| --- | --- | --- |
| Resolve | Select the rules that apply to this project, agent, path, language and task, explain the selection and surface conflicts | Explained |
| Reach | Deliver them through the agent's channels: MCP reads, session-start injection, a managed pointer in the repository's agent files | Delivered |
| Record | Keep session progress, reported decisions, reasons when supplied and check outcomes | Reported |
| Verify | Check rules and documentation claims against the real repository | Verified (only what a check covered) |
| Enforce | Where a harness has a pre-tool hook, deny calls that break a hard rule | Enforced (only calls the hook mediated) |
| Continue | Carry goal, work state, constraints and achieved levels to the next agent, which re-verifies | Historical until re-verified |

## Rules and scopes

Each **rule** is a record with an id, a body, a kind, tags,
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

Session-start hooks deliver a briefing. MCP lets an agent ask for details and,
with permission, record work. The optional pre-tool gate covers only calls
the tool routes through it. See [Connecting agents](agents.md) for supported
tools, setup choices, work sessions and optional integrations.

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
6. **Understand a decision.** Inspect a reported choice and any reason in its
   [source session](../apps/README.md#review-a-session). Check it against current
   requirements and repository changes before relying on it.
7. **Assess.** See who reported, observed, checked and enforced what, on which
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
