# Precept Desktop

[Install and add a project](../docs/setup.md#first-project) · [Connect agents](../docs/agents.md) · [Product overview](../README.md)

Select a project to see its **Overview**, **To review**, **Project rules**,
**Activity**, **Memory** and **Access control**. Use **Global** for preferences
that apply across projects, project management, agent connections and personal
sync. Desktop and the CLI use the same local service and operator permissions.

## Review a session

Open **Activity → Sessions**. Start with the goal and constraints, then compare
the reported work and remaining items with the actual changes in Git. A closed
session can still leave work for someone else.

To find why a choice was made, open **Decision history**. Search for a word
in the goal, decision or reason, such as `keyboard`. Select a result to inspect
the source session. The same search is available from the operator CLI.
Replace `PROJECT` with the registered project name.

```text
precept session decisions PROJECT --query "keyboard"
precept session decisions PROJECT --query "keyboard" --all-revisions
```

By default, the recorded commit must match the registered checkout’s current
commit. **All revisions** includes other and unknown commits. A matching commit
can still have different local edits. Search covers retained closed sessions,
excluding abandoned sessions, carried copies and decisions marked superseded
or landed. A missing result leaves the question open. See
[decision lookup](../docs/interfaces.md#decision-lookup) for details.

When judging a result, distinguish three sources of information.

- **Agent reports** describe decisions, optional reasons and check outcomes.
  Check the revision, local changes and test scope before relying on a PASS.
- **Service observations** cover requests Precept saw. Gate denials during a
  session apply to the project and can include calls from other sessions.
- **Repository checks** cover the committed rules evaluated at session close.
  A passing rule check says nothing about a platform test outside its scope.

## Manage rules and connections

Preview changes in **Agents** and grant access separately for each project.
Allow proposals to let agents record work and suggest rules. Review suggestions
under **To review**. If you opt into agent-maintained rules, new advisory rules
in the selected scope can take effect immediately. Replacements and hard or
verification rules still need review.

| Agent connections | Project memory |
| --- | --- |
| ![Preview integration choices](../docs/images/agents.png) | ![Inspect notes left by agents](../docs/images/memory.png) |

Use the rule editor to write a personal preference or project convention.
Type `/` for blocks or use Markdown shortcuts. For rules shared in Git, review
the proposed files under `.precept/rules/` and commit them yourself.

![Rule editor](../docs/images/rule-editor.png)

Desktop follows the system language with English fallback. Choose English or
Simplified Chinese, light or dark mode, a visual style and a palette in
Settings. **Follow style** restores automatic colors.

See the [UI standards](../docs/product-ui.md) and [design system](ui/DESIGN.md)
for interaction and presentation details.

## Personal sync

Open **Personal sync**, enter an encryption password and choose a new `.age` file
under **Export encrypted preferences**. On the other device choose that file,
enter its password and select **Decrypt and preview**. Inspect the contents,
resolve any conflicts and apply the selected changes. Exporting back preserves
both devices' version history. Each device keeps its own identity and local-only
preferences; pairing and identity reset are not prerequisites.

Passwords stay in memory, are masked until explicitly revealed, and must be saved
separately by the operator. Ciphertext can be selected directly from Downloads.
Only confirmed global preferences are exchanged; projects, memory, work sessions,
credentials and app settings are not included.

## Review keyboard flow

These are the default keys; every shortcut can be changed in the Shortcuts panel
(`Ctrl+/` or `F1`), and changes are kept in the private `settings.toml`.

Alt+O opens To review, which uses a record list and a detail sheet rather than
Queue/Detail/History tabs. Alt+Left/Right pages the read-only preference rows.
Load the scoped suggested queue, select a row and inspect the exact revision,
proposal fields, digest and peer-demotion disclosure before deciding.

Alt+Shift+Y/N prepares confirm/reject, W prepares deprecate, Q opens the separate
delete tier, and V applies a prepared operation. If inspection is missing or stale,
a decision chord only refreshes Detail; invoke it again after reviewing the result
to prepare. It never applies automatically.

Delete requires retyping the exact preference ID in its focused input before V.
Escape cancels consent. Profile, grant, target, project, task, scope, selection,
source or watermark drift invalidates review and delayed replies. The daemon
independently rechecks authority before every mutation.

An uncertain commit retains only the exact same-epoch request for deliberate
Alt+Shift+Z replay. Changing its authority or scope discards replay authority.
Receipts prove transactions, not reviewer identity; history channel labels and
origin claims are not authentication or independent verification.

## Platform boundaries

The Windows Desktop can operate a Windows daemon over a current-user named pipe,
or a daemon inside an explicitly selected WSL2 distribution through `precept-bridge`.
Desktop starts the local daemon at launch if needed. Starting the WSL daemon
requires an explicit Start action. The bridge carries typed requests only; it does not open SQLite, expose a network listener
or grant authority. Closing the UI or leaving the WSL target closes the helper without
stopping the daemon or changing Profile state.

Desktop behavior and platform support require actual native validation; headless
behavior is not a substitute.
