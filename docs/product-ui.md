# Operator UI standards

These are the current design and interaction contracts for the Precept operator app.
Follow them together with the NSH Design Guides when changing a screen. Product
authority comes from the [charter](product.md), [architecture](architecture.md) and
[security](security.md); UI state never creates authority of its own.

The visual system (themes, tokens, type, spacing, radii, elevation, icons,
component sizes, overlay anatomy, motion tokens and every screen's motion
inventory) is defined once in the [design system](../apps/ui/DESIGN.md). This file
keeps the product and interaction contracts that design must satisfy.

Screens are composed from the app's shared `apps/ui/src/ui/` layer above NSH base
components. Features reuse shared controls and tokens rather than importing base
controls or inventing local styling. Colors come from semantic tokens, geometry
from scales and motion from motion tokens. Raw hex belongs only in theme
definitions in `apps/core/src/appearance.rs` and its `appearance/` modules.

## Visual contract

The interface is quiet, precise and information-first: a native developer inspector
with a small, explicit set of writes, not a web dashboard.

- Each surface has one focal point and at most one primary action. Accent and
  status colors are scarce; primary action, selection and next step remain
  understandable without color.
- Surfaces step by role (floor, sidebar, panel, raised, inset); hairlines separate
  regions, and strong boundaries are reserved for controls the operator types into
  and for focus. Shadows explain floating layers only.
- Visual style controls corner radii and active navigation marks. Default, Lanpath,
  Midnight and Minimal keep spacing, text sizes, hit targets and data unchanged.
  Midnight marks the active sidebar row with a leading rail and Minimal with an underline.
  Colors follow the style by default. Selecting a palette pins it across style changes.
  Follow style restores automatic colors. Mode and custom seeds remain independent.
- Desktop reads the system language at launch and on selecting System. Unsupported
  languages fall back to English. Explicit English or Simplified Chinese wins.
- Graphite, Harbor, Ledger, Instrument, Lanpath, Ocean, Teal and a custom theme derived from
  primary, optional supporting color, background and text each have light, dark and high-contrast modes,
  and every text role meets 4.5:1 on the opaque theme surfaces, whatever the seeds.
- Switching between Solid, Mica, Mica Alt and Acrylic takes effect immediately on
  Windows 11, with native rounded corners and shadow. Over a material, the floor
  uses the chosen opacity (45–100%, default 82%). The sidebar, title bar and panels
  add 6, 8 and 12 percentage points respectively, each capped at 96%. All four
  fills follow the drag preview. Floating layers, inputs and controls stay opaque.
  Text contrast on translucent surfaces depends on the material's own tint layer.
  High contrast keeps the window solid. On Linux and macOS the window stays solid
  and Settings disables the control with a reason.
- **Text size** (Settings → Appearance) sets the body size, 12–16 points (default
  14); headings, captions and control labels scale with it at once, and the choice is
  saved with the other appearance settings.
- Custom theme tiles show the primary, supporting, background and text seeds and their resolved
  colors for the current light or dark mode. A tile opens an anchored color picker.
  Hovering over a palette previews it until the pointer leaves or the window loses focus.
  The supporting color follows primary until edited and can be linked again.
  Dragging previews the window. A finished change saves the seed and selects Custom.
- Status and meaning always include text, never color, shape or motion alone.
- Spacing, radii, type and control sizes come from the shared scales.

## Shared controls and states

Use the shared button, icon button, navigation item, menu, radio group, field,
properties, input, tabs, chip, badge, status dot, progress bar, choice card, empty
state, surface, section, list and list row, fact strip, attention row, time label
(relative time with absolute UTC tooltip), dialog, sheet, notification, information
popup, tooltip, rule document, Markdown input, icon and motion components. Add a variant or size to
the shared layer when a feature needs a new reusable treatment.

Every interactive control defines rest, hover, pressed, visible focus, selected,
disabled, loading, validation and destructive states as applicable. Hover is weaker
than selection and never the only cue. Press and loading do not shift layout.
Disabled and loading controls prevent duplicate submission. Destructive actions use
the danger treatment and deliberate confirmation.

Icons are on-demand inline Lucide 24×24 outline SVG vectors using `currentColor`
(alongside Precept's two-color `P.` mark); they supplement labels. Icon-only
controls require accessible names.

Navigation and primary actions carry static automation identifiers independent of
localized labels. Windows UI Automation exposes them as `AutomationId`; automated
lookup combines that id with the control type and treats accessible names as
localized text, not stable keys. Identifiers never contain project data, preference
values or other private runtime content.

Keyboard shortcuts come from one catalog and are shown and changed in the
Shortcuts panel (`Ctrl+/`, `F1`, the sidebar's keyboard button), never printed on
pages. Overrides are presentation settings saved in the private `settings.toml`;
they never carry authority, and a binding the platform reserves or another action
uses is refused. All commands are keyboard reachable with logical Tab order, arrows within groups,
Enter/Space activation and Escape dismissal. Focus remains visible, dialogs trap
and restore focus, and pointer-only approval is forbidden.

## Navigation and scope

While it has not been finished and not dismissed with **Don't show again**, the
independent **launch guide** opens automatically once the first live project
list loads and the connected Profile has no projects (so a Profile that already
has projects never flashes the guide open). It presents four ordered steps:
Connection, Profile, one Project and optional Agent access. The first three must
be observed complete before Finish; Agent sharing may be deferred. The guide
reuses the normal setup actions, creates nothing on its own and may be closed at
any time. Finishing the guide or choosing **Don't show again** stops automatic
opening; plain closing (**Skip setup** or Escape) does not. Runtime
offers **Reopen launch guide…** at the first incomplete required step.

The sidebar has three zones and a persistent foot. Precept wraps the shared
`nsh-ui-components` surfaces, rows, chips, callouts, switches, status and navigation
controls in its UI layer. The shell owns routing and localized automation labels.
The daemon remains the only owner of Profile and integration writes.

- **Workspace** starts with one persistent workspace switcher at the top of the sidebar
  (a 28-point rounded avatar tile with the project initial, display name,
  `"branch · clean/changes"` caption and chevron, or an explicit `Add
  project…` button when none exist), followed in daily-priority order by
  **Overview**, **To review** with a live waiting count, **Project rules** with
  **Effective**, **Conventions** and **Built-in overrides**, **Activity**
  with **Sessions** and **Checks by commit**, **Memory** and **Access control**.
  When only one scope has pending suggestions, opening **To review** selects
  that scope. Unknown counts and ties preserve the previous scope. Without a
  project the inbox opens on personal suggestions. Refreshes leave the current
  tab alone.
  Access control holds permissions and repository files for the selected project.
  Memory lets you filter by text and state, select unpinned fading or resolved
  entries and confirm batch deletion in that project. A session's sheet shows its
  constraints and its achieved levels under separate headings (reported claims
  with their currency, verified, enforced, observed) and its takeovers; a reported
  PASS never shares the success look of a verified check, on Sessions and
  Checks by commit alike. The Sessions list marks an open session nobody
  updated for more than 24 hours as **Stale** (continued sessions are excluded)
  and unfinished sessions sharing a goal as **Same goal**, each with the sentence
  that says what to do. Labels never change status by themselves or merge
  sessions; a stale session can be closed as abandoned through the operator
  workflow. **Checks by commit** shows the evidence chain's integrity, coverage, what is still
  unknown and the levels by commit. On **Overview**, the focal hierarchy leads
  with **"N things need you"** and an ordered list of attention rows (or
  **"Nothing needs you"** in one line with no empty card), followed by the
  **"What agents receive in \<project\>"** 4-fact strip (`Rules in effect`,
  `Repository rules`, `Pre-tool gate`, `Worktree`), then a `3fr / 2fr` split
  showing **Work in progress** (open sessions) beside
  connected **Agents**. There is one project switcher in the app; selected
  sidebar destinations use an `inset` fill with the icon in `primary` and no
  click outline (keeping the visible focus ring for keyboard focus only).
- **Global** has a static header above **Global rules**, **Project management**, **Agents**
  and **Personal sync**, in that order. **Global rules** contains **Personal preferences**
  and **Built-in defaults**. **Personal sync** manages encrypted Profile exchange.
  **Project management** handles registration, editing (a display name,
  and the new folder of a moved project) and removal. It leads with the
  observed registration state and one primary **Add project…**. Each
  project is one hairline row: display name, folder name only (never the
  full path), branch, registration and agent-sharing state, with register,
  edit and remove commands in a row menu. A project this Profile records at
  its old folder (moved while another Profile was selected) is listed as such,
  with **Use current folder** to move the record; clicking a project row
  never switches the active project. A display name leads wherever a project
  is shown; the row keeps the name beside its folder.
  **Agents** manages user-level MCP entries even without a selected project.
  Qoder, Qoder CN and hook changes require a project. The page links to
  **Access control** for the selected project. A warning dot beside **Agents**
  flags outdated or broken entries.
- **System** has a static header. **Runtime** and **Diagnostics** share
  the scrollable destination list. The switcher, Settings and status row stay
  pinned at small window heights. Runtime shows a check when both steps are ready
  and an `n/2` count otherwise. Diagnostics presents observed checks.
  **Runtime** unites **Connection** and **Profile** as two step
  tabs with live completion indicators and a one-line status sentence first
  (for example `Connected to archlinux · Profile selected`). The Profile tab
  shows the daemon's Profile file with **Copy path**, or, when the daemon serves
  none, why (another non-adjacent schema, an unsafe place, or a failed startup
  upgrade with **Retry** and the untouched original's path) and what to do; it
  never manually creates, selects or replaces a Profile. While the daemon is
  upgrading a 0.6 Profile at startup, the Desktop shows a full-window loading
  screen (**"Upgrading your Precept data from 0.6…"** with progress and a 4-step
  checklist, never a bare spinner), then presents a one-time dismissible
  summary (rules carried by state, registered projects, missing/refused roots,
  skipped items, and the preserved `.0.6.bak` backup location) that stays
  reachable later from the Profile tab. On upgrade failure, a full-window
  failure screen names the reason in words, shows the untouched original's
  location, and offers **Retry** and **Open Diagnostics**.
  Connection presents its target choices (**This computer** first and by
  default, then **WSL** on Windows, then **Demo data**) and checks as hairline
  lists with check icons and words for OK states (and status dots for warnings
  or errors); **Check again** (and, for WSL, **Rescan**) sits beside the Checks
  heading, **Daemon service** includes its version, **Daemon** shows its answer
  time, and each WSL distribution row shows its observed state on the right.
  Every coordinate comes from these checks; there are no manual runtime,
  endpoint, owner or helper fields. When the connection in use is this
  computer, the Desktop starts its daemon at launch unless it already answers,
  then connects; a daemon that cannot start leaves the app unreachable with the
  reason and **Start** here, never on demo data. A WSL daemon starts only from
  **Start** or **Install / Update daemon**. Each screen has at
  most one primary commitment.
- **Foot:** **Settings**, then a top hairline above one status
  row holding the daemon status dot and target name alone (for example
  `archlinux`; full state stays in its tooltip and accessible name, and pressing
  it opens Runtime → Connection) beside the **Command Palette** search
  button (`Ctrl+K`) and the keyboard shortcuts button.

Settings has three tabs. **Appearance** contains style, palettes, custom theme,
color mode, contrast, text size, language and window material. **Daemon** holds
work-session limits and a read-only trust summary with management links.
**Application** contains keyboard shortcuts and **Software updates** for a managed Windows installation (per-user
`.exe` installer or portable ZIP) and a managed user-writable Linux portable Desktop
installation. The installed version includes the Desktop build label so the
operator can distinguish local builds from releases. Checking is always an explicit action; startup never checks or installs
automatically. The fixed GitHub source and Ed25519 public key are compiled into the
app. An available update is downloaded with progress, checked for size and SHA-256,
then offered as **Install and restart**. Before replacing the binaries, the Desktop
asks the connected daemon to write a versioned, owner-only `precept-profile-export`
v3 file (`profile-export-<from_version>-<YYYYMMDDTHHMMSSZ>.json`, never
overwriting) into the daemon's state directory; if the export fails, the update does
not proceed and says why. On the first start of a newer release, when such an
older-version export exists with unimported rules and the connected Profile was
upgraded or is empty, Overview offers **Import N rules from \<version\>**
with the import preview (accepting confirms exported confirmed rules and registers
eligible projects; **Not now** keeps the file and saves the dismissal in
`settings.toml` so it is not offered again; export files are never deleted
automatically). Unknown or linked files in the installation
refuse self-update (top-level Inno Setup uninstaller files are recognized on Windows);
configuration, runtime state and the WSL daemon are not replaced. Development runs,
system packages (`.deb`, pacman) and macOS previews report self-update as
unavailable.

On Windows, selecting a WSL distribution probes the bridge, packaged unit and daemon.
If the helper or unit is missing or incompatible, Connection offers **Install / Update
daemon in WSL**. That explicit action reads the signed update manifest of this repository's GitHub
Release, verifies its signature with the app's update key, and installs only the musl
daemon archive of the Desktop's own version: a newer release asks to update the Desktop
first, while a Desktop newer than the published release asks to wait for publication. When
the active WSL connection has a selected Profile, the Desktop first asks its daemon for the
same versioned, owner-only pre-update export used by Desktop self-update. An older daemon
that does not support export does not block its own upgrade; every other export failure
aborts before binaries are replaced and says why. The archive is downloaded in WSL and
must match the signed SHA-256 before user-local binaries and the user unit are installed
and started. It never uses sudo, a package manager or a shell. The selected and active
helper paths are updated to the user-local bridge, and an active distribution reconnects
even if its previous read failed; the Profile is the daemon's own, created at its first start.

A persistent scope indicator identifies the applied daemon target and selected
project/worktree, plus the task when relevant. Personal scope is
explicit. Selecting a project never turns a personal action into a repository
write.

Desktop draws its own frame (`nsh.json` `"window"`: no system frame, a least size
of 960 × 600 so the desktop never falls back to the compact layout). The sidebar
runs from the window's top edge, its brand level with the window buttons; the page
column's top bar holds the sidebar toggle, the 15/600 page title and optional
help button on the left (omitting any scope badge, since the active project is
shown in the sidebar), **only** `Reconnect` (as a small ghost button) and the
window caption buttons on the right, and its empty space moves the window. The
persistent top bar omits user avatars, `Copy visible page` (plain-text page copy
stays available via `Ctrl+Shift+C` and Diagnostics **Copy report**) and
permanent version pills (the product version lives in **Settings → Application → Software
updates** and **Diagnostics**). `Ctrl+K` (Cmd+K on macOS, or the sidebar footer
search button) opens a global command palette indexing destinations, registered
projects, active rules and quick actions. The sidebar status button shows only the status dot and target
name on one line; its tooltip and accessible name carry the full state, target,
last read result and successful-read time, also shown on keyboard focus, and
page content does not repeat them. The sidebar hides and shows from that toggle
or `Ctrl+B`, and the choice is saved; hidden, the brand mark leads the top bar.
The active project owns one primary scroll region.
Project/target switches clear stale task and record detail and invalidate
late completions. Draft connection settings remain distinct from the applied
target.

## Main decision surfaces

### Projects and agent access

Add one existing checkout through an OS folder chooser or explicit path field. The
daemon checks the chosen path and returns a fixed reason; Check, Add and Remove are
distinct states. Add requires a selected Profile. Removing a
project is destructive confirmation and does not claim to erase its Profile
records.

Agent sharing is a separate per-project operator switch. Configuration text can be
copied, but Precept never writes another tool's configuration automatically. Credentials
are never displayed.

**Access control** lists the project's operator switches as hairline rows:
project sharing (`Read this project's context`), agent suggestions/sessions
(`suggest_rule`, disabled while unshared), the off-by-default add-only
**Agents maintain project conventions** switch (`project.agent_maintain`, labeled
**Not recommended**, showing active agent-confirmed count and requiring agent
proposals). Dependent rows are indented. The separate tool permissions section
shows the pre-tool gate (`project.gate`) and the observed count of installed
pre-tool hooks without known broken commands. Installation alone does not
establish enforcement.
**Allow suggestions & work sessions** uses inline help with no separate info button.
The launch guide reuses the permission section. **Repository files** contains the
AGENTS.md pointer and local Qoder Git exclusion. **Global rules → Personal
preferences** owns **Agents maintain my personal preferences**. Both switches
are marked **Not recommended** and show observed active counts. They cover new
advisory rules only. Replacements, hard and verify rules require review.
**Settings → Daemon → Work-session limits** edits the
daemon-held work-session caps (`settings.session_caps`) with range validation,
**Save limits**, and **Reset defaults**; the Desktop session parser reads what
the daemon serves directly.

**Agents on this computer** presents integrations as a single
**harness matrix**: one row per active or expanded harness (defaulting to Claude Code
when none are connected yet) across eight columns (**Harness**, **MCP tools**,
**Session briefing**, **Tool gate**, **Read warning**, **Compaction**, **Correction**,
**Session end**).
Each harness cell shows its status dot, name, MCP scope and live connection level (`Hooks + MCP`,
`Hooks only`, `MCP only`, `Not connected`, `Not checked`, or `Entries outdated` /
`Entries broken`). Supported integration cells render only the switch (its
accessible name and state carry on/off, while file paths and outdated/broken
explanations live in tooltips); unsupported cells show `—` (`Not supported`).
A switch reports a Precept configuration entry. Switching it opens a preview of
the affected entry. Cancelling leaves the file unchanged. Confirmation requires
the same selection (including no project), daemon epoch and observed entry. Hook delivery also depends on
the running harness accepting the entry, routing the event and consuming its
output. Unconnected harnesses stay folded
in the matrix footer's **Not set up** chip strip (`+`) and join the matrix when added:

- **Claude Code** (`~/.claude.json`, `~/.claude/settings.json`), **Qoder**
  (`~/.qoder/settings.json`), **Qoder CN** (`~/.qoder-cn/settings.json`), **WorkBuddy**
  (`~/.workbuddy/settings.json`, `~/.workbuddy/mcp.json`), **WorkBuddy AI**
  (`~/.workbuddy-ai/settings.json`, `~/.workbuddy-ai/mcp.json`), and **CodeBuddy**
  (`~/.codebuddy/settings.json`, `~/.codebuddy/mcp.json`) support the six briefing,
  gate, read, compaction and correction columns. Claude Code, Qoder, Qoder CN and
  CodeBuddy also support **Session end**; WorkBuddy and WorkBuddy AI show `—`
  there because their exact desktop stop-output contract is not established.
  **Correction reminder** checks the developer's message locally inside
  the hook and never sends it to Precept). For Qoder and Qoder CN, MCP is a shared
  project-local switch in `<project>/.qoder/settings.local.json` including the
  daemon-derived project `cwd`; enabling it previews both the project file and removal of
  any old user-level MCP entry, while preserving hooks. Pending cleanup appears in the
  outdated-entries list and is retried by **Update entries…**. While the Qoder MCP entry
  is installed and Git does not ignore the file (or it is committed), a warning under the
  matrix says so; Diagnostics shows the same as a row. The Qoder MCP switch is disabled
  for a Windows client connected to a WSL daemon.
- **Codex** (`~/.codex/config.toml`, `~/.codex/hooks.json`), **Antigravity**
  (`~/.gemini/config/mcp_config.json`, `~/.gemini/config/hooks.json`), and **Kimi Code**
  (`~/.kimi-code/mcp.json`, `~/.kimi-code/config.toml`) support MCP tools, Session
  briefing, Tool gate and Session end; unsupported columns show `—`. Kimi hooks are independent
  `[[hooks]]` TOML tables and its PreCompact return values are ignored by the client, so
  Precept does not offer a compaction reminder there.

The Agents footnote gives the command for other harnesses,
`precept skill --out <skills>/precept-connect`.

**Access control → Repository files** contains the fixed `AGENTS.md` pointer and
**Keep Qoder's file out of Git** (Precept's lines in `.git/info/exclude` with a
Git status caption). Both switches preview additions and removals before writing.

When the daemon reports outdated or broken integration entries, one **Update entries…**
action beside the matrix heading pairs with an inline warning row listing each affected
entry (agent, project, event, old and new program). The page offers no
hand-copied configuration: agents outside the matrix connect themselves with the
`precept-connect` skill.
Settings with only two states use switches, not button pairs.

Destination switching mounts only the active page inside the primary scroll
region (preserving overlays/Review outside the scroll view) and uses
stale-while-revalidate caching keyed by epoch and active project. Doctor's and
Rule lint's secondary explanatory copy lives in info popovers rather than
dense banners.

Below project sharing, the suggestion switch's info popover notes that
suggestions stay inactive until confirmed in **To review** (where they carry the
`agent` origin badge); Doctor reports the switch.

**Sessions** (under **Activity**) lists the selected project's work sessions as
hairline rows. The open and closed counts and **Show closed** sit beside the
Activity tabs. Each row shows the goal, concern and status badges, the shared segmented
progress bar (done / doing / to-do) with counts, deduplicated agent label, relative update time
(absolute UTC time in its tooltip), reported-check and decision counts, and a short
conversation-position caption (for example `1 of 4 in this conversation`) when other
sessions share a non-empty conversation; sessions without a conversation or in different
conversations are never merged. Rows highlight reported failures, unrun and skipped checks, and passes
that need rechecking because the checkout differs or its currency is unknown.
In the sheet these groups precede current reported passes. A failed report
counts only as a failure even when historical. Ordering leaves the stored
reports unchanged. Pressing a row opens a sheet with borderless,
hairline-divided sections: status and relative timing, the progress bar, work items
grouped by Doing, Blocked, Next, Deferred and Done with distinct status indicators
(check, active dot, alert, open circle) and metadata (stable id, milestone/task kind,
dependencies, owner, blocked reason), summary, constraints, **Decisions**, **Achieved
levels** (reported claims with currency, verified, enforced, observed, and takeovers),
**Same conversation** hairline rows (newest first; pressing one switches the sheet in
place), and recorded calls. The sheet footer pins **Delete session…** behind
confirmation). A stale open session's footer also pins **Close as abandoned…**, which opens a
  reason dialog and uses the displayed revision. The daemon hands it over when
  unfinished items remain or closes it done otherwise, recording operator, time
  and reason without removing any item, claim or decision; the sheet shows that
  abandonment record. **Delete session…** is destructive and confirmed separately.Nothing
  else is editable here. **Checks by commit** leads with the shared
3-column fact strip (**Evidence chain**, **Coverage**, **Still unknown**), followed by
**By commit** and **Still unknown** hairline lists.

**Memory** (in the Project group, after Activity) uses one toolbar with counted
**Current**, **Disputed**, **Fading** and **History** state tabs. **Unstable** and
**Pinned** appear when they have matches. The filter input and **Select…** sit beside
the tabs. Row checkboxes appear in selection mode. The actions menu offers
**Select fading & resolved**, **Refresh** and **Clear all…**, with confirmation for
clearing notes. The intro names the project by its display name.

The virtualized hairline list groups notes by kind (**Cautions**, **Environment**,
**Lessons**, **Attempts**), with an unresolved count on Attempts. Within each kind,
disputed notes lead, then notes stay in weight order. A row shows the title and the
first sentence of the note, followed by the author and usage. Disputed rows have a
**Disputed** badge and inline **Keep it** and **Forget…** actions. **History** shows
replaced and resolved notes. The **Replaced by** link switches an open sheet to the
newer note. A note's sheet shows its full Markdown body, badges, relative timestamps
with tooltips, the full objection, reported basis, delivery eligibility, recent revision and Task
evidence, weight explanation (kind, pin, confirmations, your edit, fading), stamps,
linked lessons/attempts, a **Pinned** switch, history diffs with
**Restore**, and a pinned footer (**Edit…**, **Propose as a rule…**, **Keep it** when
disputed, and **Forget…** / **Delete…**).

**Decision history** on the Sessions toolbar switches the session list to a
read-only search of the selected project. The first page covers the registered
checkout's current commit. **All revisions** includes other and unknown commits.
Type a goal, decision or reason and press Enter or **Search**. Each page shows
up to five reported decisions with the source goal, recorded time, commit
relation and reason when present. A row opens its source session in the existing
sheet. Refresh when the source is unavailable. Changing projects or connections
clears the search. No query is sent to a model or stored in preferences.

The evidence chain describes the integrity of retained activity records.
Show how many earlier entries were dropped when present. A failed check
identifies the first unreliable entry without assigning cause. Integrity
does not establish test success.

**Activity → Sessions** shows recent agent activity
below the work sessions. Each hairline row shows relative time, what happened, the
agent and source, and any exception outcome. The event tooltip includes absolute
UTC time, agent details, release and commit when available. The section header
reports evidence-chain integrity, shows the most recent read in its tooltip, and
offers one **Refresh** for both sessions and recent activity. A compact MCP
  binding line counts started sessions per recognized harness and source
  (`roots`, `cwd`, `config`), without paths or guesses for older records. A session's sheet
lists its recorded calls.

### Personal sync

**Personal sync** is Profile-scoped. It leads with one sentence naming the
connection, Profile and write state. Its default page has two persistent,
full-width forms in reading order: **Export encrypted preferences**, then
**Import and merge preferences**, followed by the import comparison and the
latest operation outcome. Only the current decision has primary emphasis:
Export on the default forms, or Apply while a preview is open. In the launch
guide, embedded setup commits are ordinary actions and the footer owns primary
emphasis. Devices may initialize independently; the default password-based
workflow never requires an invitation, matching owner
identity, key rotation or identity reset. Advanced recipient-key pairing and
recovery remain available through the native CLI.

Export takes a masked password (12 characters minimum), a password generator,
an explicit show/hide action and a new `.age` output path. The user saves the
password separately. Import takes an operator-selected `.age` file and a masked
password entered directly in the app, then **Decrypt and preview**. The app reads
only bounded ciphertext; the daemon decrypts it. Ordinary Downloads permissions
are accepted for ciphertext, while private state and CLI password files retain
their owner-only checks. File selection is bound to the originating Profile,
connection, page and picker generation. No existing output is overwritten.

The first explicit export or import may initialize a device's daemon-owned sync
identity through an Operator write. It never creates or changes the selected Profile.
An existing identity, its trust list and local preferences are preserved. Password
imports may cross independent owners, but successful decryption and an enclosed
signature are not claims of sender identity. The preview explains that the
operator is authorizing this file's exact contents, without granting persistent
trust to its source. Known revoked senders and changed keys remain refused.

The bounded comparison shows incoming contents, unchanged and older entries,
explicit deletions and conflicts. Already-applied entries stay excluded.
Non-conflicting updates start selected; every conflict requires an explicit
Accept remote, Keep local or Manual merge choice. Manual content is inspected
before Apply. Partial selection is named by key and count. Absence is never
shown as deletion; only an explicit tombstone is described as a delete. Version
clocks survive a round trip so independent edits can merge in both directions.

Apply names the selected keys and their conflict choices before one Profile-
scoped Operator request. Exact operation ids and destination versions remain
in the guarded request and CLI templates rather than the ordinary form. Passwords remain transient,
are masked in native accessibility, and are never persisted in settings, templates,
logs or the app's clipboard. Form passwords are cleared on success, page exit or
Profile/connection change. Preview/retry secrets live only for that guarded
operation and are cleared on its terminal outcome. An uncertain apply retains
its exact encrypted file, local versions, selections, commit, operation id and
password for deliberate identical retry. New file imports are disabled until it
settles or is explicitly aborted. Changed inputs require a fresh preview. Abort
reports whether a receipt settled or a proven-uncommitted operation was discarded.

### Preferences and review

Adding a preference is two explicit steps: save it as suggested, then inspect and
confirm the exact new record. The add dialog also takes the rule's options: where it
applies (languages, paths, agents, task tags; optional), its priority and its
declared enforcement. Record rows show them; a confirmed
rule's sheet has a **Delivered to agents** switch that takes it out of what agents
receive without a new review. A preference carries one to ten tags (lowercase
letters of any script, digits and inner hyphens, up to 32 characters) and an origin
that is exactly `operator` (typed by the operator) or `agent` (an agent's suggestion
the operator records). Tags and origin belong to the reviewed proposal: changing
either is a new suggestion. Origin is the operator's claim, not verified authorship.

A suggestion's sheet has **Edit…**: the add dialog opens with the suggestion's
content, and saving prepares one write that files the edit as a new suggestion
(origin `operator`) and closes the old one as replaced; the new one then opens to
be confirmed. Above the decisions, an optional **Note** (at most 500 characters)
is kept with the next confirm, reject, retire or edit and shown in the record's
history, with "replaced by #N" for edits. A confirmed rule that is on has
**Edit…** too ("Edit rule #N", **Save the new version**): the new version takes
effect at once and the old record keeps the earlier text. Agents cannot edit: an
agent's correction is a suggestion. When a suggestion would replace a confirmed
rule of its key, its sheet starts with **Updates #N** and the change: the rule's
text against the suggestion's in a unified diff (changed words marked and long
lines wrapped), plus changed tags or options.

Suggested rows (in **To review** and in a scope's list) have a checkbox. While any are
picked, a bar above the list shows the count, an optional note and **Confirm N…**
/ **Reject N…** / **Clear**; the prepared operation lists every picked record (id,
key, digest prefix) before one write decides them all, each as its own decision.
If any picked record changed since it was listed, nothing is written. Switching
tab or scope clears the selection. Possible duplicates in the loaded queue are
marked without reordering records or selecting them implicitly.

Detail names the record's source and affected files, then shows conservative
duplicate/similar pointers from the same scope. Exact content duplicates are
distinguished from same-key and same-value records; the preview is bounded and
never replaces exact inspection. Project-scoped Detail also shows retained gate
denial count and last denial for the key, explicitly scoped to retained evidence;
global records say that no single project history applies.

**Import rule files…** in **To review** reads the selected project's fixed AGENTS.md,
CLAUDE.md, Cursor, Continue and Copilot inventory. Each candidate shows a
checkbox, source-kind badge, relative path, title, description (or first body
line), key and project scope. New ones start picked; ones already in Precept are
marked and cannot be picked. Skipped entries name the source and fixed reason,
with bounded detail for duplicates, unsupported metadata or applicability, and
budget exhaustion. The dialog says that reads are non-recursive, links are not
followed, source files are unchanged and unsupported glob/manual activation is
not guessed. Literal source paths are shown as Precept path filters, not as a
claim of identical source-tool auto-attachment. Saving prepares one write that
imports and confirms the picks in one transaction. Loading, empty, partial-skip
and over-batch states use the existing dialog motion and do not introduce a
separate import workflow.

Project rules → **Effective** reads operator `context.resolve` for the active project and
presents rules in one unified table-like hairline list (**Rule**, **Source**,
**Enforcement**, **Tags**, **State**) in the daemon's resolution order: **Applies**,
**Limits values**, **Outranked** (naming the rule that wins the key), **Replaced by
repository**, **Off**, **Applies elsewhere**, and the states that wait for the operator:
**Conflict**, **Uncommitted**, and **Value not allowed**. Quiet filter chips (**Applies**,
**Off**, **Overridden**) sit beside one **Tags** filter chip whose anchored popover
holds tag filter toggles and **Tag colors…** (the search input also accepts `#tag`). Under **Applies**,
**Needs a decision** (when present), **Repository rules** (committed `.precept/rules`
files with path, check result, enforcement, guard count, and uncommitted/invalid file
notes), virtualized **Preferences**, and **Built-in · on of total** (showing source
**Built-in**, with whether it comes from the personal default or this project in the
row tooltip and detail dialog, plus a trailing **Manage overrides** link) share one hairline surface. Pressing any rule row opens its
detail dialog (rendered Markdown, where it applies, tags, **Copy text**, **Close**).
Without a request the resolution has no selector, so a rule limited to some agents,
languages, paths or tasks counts as reaching them. Resolution is read again when the
context is re-read or a decision is applied; a preview has none. In the Personal and
Project conventions lists, a confirmed record shows its state for the active project in
place of "Confirmed", and Project conventions offers **Write to repository…** on confirmed
records.

Effective shows source badges and scope filters for repository, project,
personal and built-in rules. Its precedence notice lists those scopes in descending
order. State and scope filters work together. Conventions and overrides name the
project they affect. Personal preferences and project conventions place search
at the trailing edge of the tab row. The next row groups the deprecated filter
on the left and refresh, applicable import and add actions on the right. The
rows wrap when space runs out. **To review** explains the selected confirmation scope below its toolbar.

**Project rules → Built-in overrides** offers **Default · on/off**, **On**, **Off**
and **Write to repository…**, which previews the exact file or diff. A gate
warning opens Access control. **Edit global defaults** opens **Global rules →
Built-in defaults**. Only this tab offers **Default for all projects**.
**Enable recommended** previews the recommended rules that will be added to the
defaults for current and future projects: retry memory, session handoff,
project memory upkeep and lasting preference suggestions. The launch guide
connects agents without enabling built-ins. Changing defaults or overrides requires
the daemon's Profile.  A
project must also turn on its pre-tool gate for an enabled built-in hard guard to
apply.

**To review** lists waiting suggestions as hairline rows grouped by scope, with a segmented
scope switcher (**This project** / **Personal**, each carrying its observed count) and filter input. Each row shows its
key, number/revision, value preview, tags, origin and relative updated time. Selecting a
row opens a single trailing decision sheet showing **Updates #N** diff or **Rule text**,
**Where it applies**, **Checks** (peer demotions, duplicates/similar records, retained
gate denials with relative time), **Provenance and digest**, optional **Note**,
**History**, and a pinned footer presenting **Reject** and **Confirm** as the primary
decision pair alongside **Edit…** and **Delete…**. Tag filters narrow to rows carrying
every selected tag; filter text matches key, value, scope or tag, and a leading `#`
matches tags only. Lists align footers to the leading edge and load further batches near
the end, with a visible Load more control for keyboard use. The queue loads when **To review**
opens and Refresh reads it again; a Profile change since it loaded is named ("The Profile
changed N time(s)…"). Below the queue, **Agent-confirmed rules** lists any active
rules confirmed automatically while an agent-maintain switch was enabled, showing an
**Agent-confirmed** warning badge, provenance (agent, session, relative time and
allowing switch) and a one-action **Revoke** button (which also replaces Deprecate in the
record sheet for confirmed agent-confirmed rules).

**Check rules** runs the Operator-only, read-only lint report for the selected
repository. It shows loading, waiting-for-project, connection-error, clean,
not-configured, issue and unavailable states; issue rows name the
repository-relative file, stable code, severity and line/column, with the daemon's
fixed message and any related rule file. The report can be copied; copy output is
bounded and explicitly discloses count- or size-based omissions.
A missing current path is described as a warning that future files may still match,
not proof that a rule can never apply. **Templates…** opens Rust, Git, security and
testing starting points in a keyboard-navigable tab group: the operator selects
one, reads the exact target path and text, and copies it for repository review.
Templates and the empty editor hint encourage a concrete trigger, an action
or check and a permitted alternative when useful. Markdown remains free-form.
Precept never writes a template. **New repository rule…** opens the rule document
with **Repository** selected. **To review**’s **New preference…** and the scoped lists'
**Add preference** and **Add convention** open the same document with their Profile destination selected.
The document header carries the scope caption (for example `Repository · <project>`), the destination switch (**Personal** / **This project** / **Repository**, locked on edits) and the close button. Below it sit a borderless heading-size title input and one caption line holding the inline monospace rule key (derived from the title until edited) and, for Repository rules, the target `.precept/rules/<key>.md` path.
Properties appear as compact one-line rows in order: **Enforcement** (segmented control plus one muted line stating what it means), **Applies to** (removable scope chips or `All agents` when none, plus one add popover to add a path, language, agent or task tag), **Tags** (removable tag chips plus an add popover holding the tag input and suggested tags), **Priority** (a compact summary such as `Normal · 0` edited in a stepper/input popover), **Source** (`I wrote it` / `An agent suggested it` as a compact segmented control for new Profile suggestions only), and **Hard guards** (only when Enforcement is Hard; repository rules expose blocked shell commands and protected write paths).

The body is Markdown, placed directly beneath the properties and filling the remaining height of the document dialog (minimum 240 pt) while scrolling inside; the dialog keeps its size and the footer stays visible with a one-line note of what saving does on the left and **Cancel** and the primary action on the right. At the start of a paragraph, type `/` to choose a heading,
bulleted or numbered list, checklist, quote, code block or divider. Markdown
prefixes also transform a block while typing. Select text to format it with bold,
italic, inline code or a link; Tab enters the formatting toolbar and Left/Right
move between its actions. Block handles expose conversion, movement and deletion.
The keyboard shortcuts panel lists the shortcut for the current block menu.
Escape dismisses any active popover or editor menu before closing the document.

**Save** prepares the Profile review and Apply step for a new personal or
project rule; applying it saves the rule confirmed, since writing it is the
review. Edits keep their
original destination. Confirmed-rule edits retain their explicit Apply step and
take effect when applied. Profile record headings use the leading Markdown heading
when available, or the key. **Preview file…** shows the exact file or diff before
the digest-checked working-tree write. Precept never commits the file. **Write to
repository…** opens the read-only source document before previewing a confirmed
convention or built-in rule. Review sheets and Rules details share the read-only
document layout.

Overview leads with a prominent **"Add your first project"** card whenever
the connected Profile has no registered projects (offering **Add your first
project** to open the Add project dialog and **Open launch guide**), followed by
**"N things need you"** (20/600) and one muted sentence above a hairline list of
observed attention rows grouped into **Runtime & setup** (setup steps and
outdated or broken harness entries) and **Workspace decisions** (pending suggestions, disputed
notes, repeated attempts and sharing). The group with the highest-priority item
comes first. Each group preserves priority order and only the first action is
Primary. The gate and sharing actions open Access control. Refresh and Manage
open Agents. When nothing is waiting, the heading reads
**"Nothing needs you"** with one muted sentence and no empty card. Below it,
**"What agents receive in \<project\>"**
presents a 4-fact strip (**Rules in effect**, **Repository rules**, **Pre-tool
gate**, **Worktree** — each opening its page, never showing unobserved counts
as zero), followed by a `3fr / 2fr` split when wide: **Work in progress** (open
work sessions with two-line clamped goals, a segmented done/doing/to-do bar and
words, agent and update time)
beside **Agents** (connected harnesses with status dot, last context read or
"Entries outdated", neutral level badge and a ghost **Manage** action). The
daemon's state is the sidebar's status row; target, transport, versions and
timing are in Diagnostics. Overview never infers success from unread data
and every action opens the existing guarded workflow. Diagnostics lists the repository's documents as path, state and size.

Each tag has one color wherever it appears, kept per tag in the private
`settings.toml` (never in the Profile, never sent to agents). A tag without a
chosen color shows a color generated from its name as CSS `oklch()`; a tag first
used by a suggestion keeps that generated color. The operator changes a color in the
Tag colors sheet with the same anchored color picker used for custom theme seeds.
A color is a dot and a light tint behind
theme text; the tag's name carries its meaning. Queue absence means not yet read, not an empty queue. The
sidebar's count of suggestions waiting is the daemon's exact count for the personal
scope and the selected project; an unknown or refused count is hidden, never shown
as zero.
Pages expose their observed watermark and do not pretend to share one snapshot.

The records list selects; Detail is the immutable-content inspector and owns the
confirm/reject/deprecate/delete actions. Personal and project lists hide deprecated
records by default; a **Show deprecated** switch reveals them for inspection and
deletion. Show exact value, scope, project, tags,
origin, revision, proposal digest and peer effects before a decision. Stale or missing
inspection only triggers a fresh read, never an automatic mutation.

Delete requires a separate destructive tier and retyping the exact preference ID.
The dialog shows that ID beside a **Copy ID** command so the operator does not have
to find it elsewhere. Escape cancels consent. Profile, grant, target, project, task, scope, selection,
record content or watermark drift invalidates prepared work and delayed replies. The daemon
independently rechecks authority at mutation admission.

An uncertain commit retains only the exact same-epoch request for deliberate replay.
Changing its bytes, authority or scope discards replay authority. Receipts prove
transactions, not reviewer identity; channel and origin labels are not
authentication or independent verification.

### Evidence

Evidence displays result, origin, source revision/platform, reporter,
observer/verifier, method and limitations together. Agent-reported,
daemon-observed and independently verified claims must not share an unexplained
success badge. Historical PASS remains labeled historical.

### Diagnostics (Doctor)

Diagnostics opens with the observed connection and last read, followed by the
Doctor check summary. **Checks** is a single hairline list with one row per link an
agent needs to receive the selected project's context, in the order a fix usually
has to happen (daemon,
Profile, project registration and agent sharing, preferences
delivered and waiting, disputed memory notes waiting for a decision, repository rules (invalid files, failing checks, files not
committed) and the pre-tool gate (switch, gate hooks; reported as set up, never as
enforcement achieved), each harness's session-start hook and every supported
correction reminder, connection by agent (OK when one agent has the session-start
hook and MCP), the AGENTS.md section,
agent reads since the daemon started). Each row shows what was observed, with a
status dot beside OK, Look, Problem, Off or Not read. A row that can be fixed has
**Fix…**, which opens the page where the change is made. The disputed memory row opens Memory with **Disputed** selected. Doctor
itself writes nothing. **Check again** and **Copy report** sit in the Checks header.
The report copies the checks as text without paths, preference values, commands or
credentials. **Connection details** and **Project contracts** follow as properties
sections. Long document lists open from a disclosure.

## Overlays and feedback

Use a sheet for record detail/history beside a list, a dialog for a short focused
form or Apply decision, and an alert dialog for destructive confirmation. Dialog
width follows the decision and its content always fits inside the panel at every
window size. Notifications float in the window's overlay layer and never take,
move or resize page layout. Avoid
stacked panels for one job. Notifications report outcomes but never replace an
inline uncertain outcome or a required decision. Longer page explanations belong
behind an information control rather than obscuring the primary workflow.

Native modals remain mounted for one open interval; label and validation updates do
not restart entrance motion. Initial focus is requested after the input and modal
focus scope exist. Hidden controls cannot receive focus.

## Motion

Use shared motion tokens and helpers, and keep each screen's motion inventory in
the [design system](../apps/ui/DESIGN.md#9-motion) current. Animate opacity and transform rather than
layout where possible; state feedback is lighter than entrances, and exits are
faster than entrances. Do not animate frequently updating data or routine list
refreshes as decorative entrances.

Every motion honors reduced-motion settings: durations collapse, scale/translation
rests and state remains understandable. Spinner motion rests while its loading
label remains. Motion never confirms a mutation, focus, connection or rendered
result by itself.

## Platform and honest states

The operator app is a desktop app (Windows, and Linux under Wayland). There is no
terminal or web interface; the `precept` CLI covers headless use. Mobile is not
a target.

Keep review (`Suggested`, `Confirmed`, `Rejected`, `Deprecated`), resolution
(`Applies`, `Masked`, `Conflict`, `Unknown`), connection, lease and evidence origin
as separate textual dimensions. Empty, unavailable, refused and not implemented
are different states. Never fabricate agent presence, infer health from an old
read, turn unknown into zero or relabel an unknown fingerprint as clean.

Reuse shared theme, localization and content bounds. Project data remains in its
original language. Validate affected behavior with shared headless tests and real
IPC integration, then inspect the running desktop app for visual and input
behavior. Headless success is not proof of a mapped window, physical keyboard,
IME, screen reader or platform support.
