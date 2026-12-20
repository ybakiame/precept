# Connecting agents

[Setup](setup.md#first-project) · [Product charter](product.md) · [Integration changes](product.md#integrations-precept-writes)

Two channels carry rules to an agent; use both where the harness allows it.

| | Hooks only | MCP only | Hooks + MCP (recommended) |
| --- | --- | --- | --- |
| How rules arrive | A briefing at session start and after compaction, without the agent asking | When the agent calls `get_effective_context`; an agent that does not call gets nothing | The briefing always; details on demand |
| What the agent reads | Confirmed preferences, a bounded index entry for every applicable repository rule (key, title, enforcement, check state and full-text pointer), work-session summaries, and a bounded project memory index | Applicable rules narrowed by path, language or task; optional documents; session summaries and a memory index with full records on demand | Both |
| Can the agent give back | No (read-only) | Yes: rule suggestions and updates, its work session, project memory | Yes |
| Continuity across agents and compaction | Sees work others left, cannot record its own | Reads sessions and records its work when granted | The full loop |
| Harnesses | Claude Code, Codex, Kimi Code, Antigravity, Qoder, Qoder CN, WorkBuddy, WorkBuddy AI and CodeBuddy, set up by Precept; others with Claude Code's hook format connect themselves through the [`precept-connect` skill](../skills/precept-connect/SKILL.md) | Any MCP client | Claude Code, Codex, Kimi Code, Antigravity, Qoder, Qoder CN, WorkBuddy, WorkBuddy AI and CodeBuddy |

## Project binding

The MCP channel binds only when the harness delivers the session folder through
its launch directory or server configuration. A process stays with that
directory for its lifetime. For Qoder and Qoder CN each registered project has a local
`.qoder/settings.local.json` MCP entry with `cwd` set to that project's root; the
two editions share this project-local MCP switch while their hooks stay in their
separate user configuration files.

Linked Git worktrees share the registered project’s rules and memory. Each
worktree has its own checkout state. Check the branch, commit and local changes
before relying on a previous result.

## Work sessions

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

## Tool setup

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

## Optional integrations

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
