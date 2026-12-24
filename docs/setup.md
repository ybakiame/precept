# Install and manage Precept

[Precept](../README.md) · [Download a release](https://github.com/ybakiame/precept/releases) · [Connect agents](agents.md) · [Desktop guide](../apps/README.md)

Use the Desktop package for your operating system, or the headless package
for a Linux environment where you only need the service and command-line tools.
For a checkout in WSL2, Windows Desktop can install or update the matching
user-local daemon through the WSL bridge without sudo, a package manager,
TCP or shell forwarding. The Windows and WSL daemons have separate Profiles.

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

## First project

Open Desktop to start the local daemon. In **Project management**, add the
Git checkout you work in. Choose what agents can read and record under
**Access control**. In **Agents**, preview the changes for your tool and
apply the integrations you want. Open a new agent session in that checkout.
If an entry still points to an older installation, preview the repair in
Desktop before rewriting it.

Start with MCP and the session-start briefing. `precept init` offers both for
detected harnesses. Add `--gate` to include the cooperative pre-tool gate.
Read warnings, compaction reminders and correction reminders are separate
opt-ins where Precept offers them. An MCP-only harness can still read project
context and, where allowed, keep work sessions and project memory.
See [Connecting agents](agents.md).

## Operator CLI

With the daemon running (the Desktop starts it, or the packaged user service),
`precept` reaches it at this user's default runtime; `--runtime-dir` and
`--endpoint` address another one.

Run `precept init` inside a Git checkout. It asks to register a new project
first. It then previews agent access, instruction file imports, recommended
built-in rules and MCP and session-start entries for detected tools. Review
the list before applying it. Accepting the import confirms the selected rules.
The command ends with the briefing an agent receives and its size.

Use `precept init --plan` for a read-only preview. For an unregistered checkout
it shows only registration. Run it again after registration to see the remaining
steps. See `precept init --help` for options.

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

### Personal preference sync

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

## Profile and upgrades

The daemon keeps your Profile in its state directory (`profile.sqlite3`),
creating it on first start, and writes to it until it stops. At startup, the
daemon can upgrade only the immediately preceding supported Profile schema.
It keeps the original unchanged as a backup. If the upgrade fails, the daemon
runs without a Profile and explains why. Other unsupported files stay untouched.
See [architecture](architecture.md) for the exact upgrade boundary. To move
between machines or across non-adjacent schemas, use `precept profile export`
and `precept profile import`. Import also registers existing projects named in
the export.

### Data directories

| Kind | Unix | Windows |
| --- | --- | --- |
| Config | `$XDG_CONFIG_HOME/precept` (default `~/.config/precept`) | `%LOCALAPPDATA%\precept\config` |
| State | `$XDG_STATE_HOME/precept` (default `~/.local/state/precept`) | `%LOCALAPPDATA%\precept\state` |
| Runtime | `<state>/runtime` | `<state>/runtime` |

Config holds `connection.json` and `settings.toml`. State holds the daemon-private
project set and the Profile. Runtime holds credentials and
endpoint coordinates. Environment roots must be absolute. Durable state never
uses a cache directory.

When upgrading from 0.8.2 to 0.8.3, restart the daemon and reconnect MCP
clients. The Profile schema stays the same. If you might roll back, first
stop Desktop and the daemon and securely back up private state excluding
runtime credentials. Profile exports exclude project memory. After 0.8.3
updates memory, 0.8.2 may refuse to read it. Keep the files and restart
with 0.8.3 to recover access.

Upgrading from 0.8.0 or 0.8.1 to 0.8.2 requires no manual backup or import.
The Profile schema stays the same. Activity history from 0.8.0 upgrades
automatically on its first new event. See the [downgrade note](../CHANGELOG.md#081)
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
- Operators and agents use distinct authority. An agent capability never carries operator writes.
- Document bodies require explicit opt-in and bounded, allowlisted reads.
- Agent-reported actions, daemon observations and independent verification are
  different claims. A saved PASS is not a current PASS.
- Precept does not provide OS sandboxing, credential isolation from same-user processes,
  hidden telemetry, automatic/network synchronization or automatic repository rewriting.
  Personal preference sync is manual encrypted file exchange.
- Keep secrets, credentials, raw conversations, device identifiers and real Profile
  data out of tracked files.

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

See [architecture](architecture.md), [interfaces](interfaces.md) and
[security](security.md) for runtime details.
