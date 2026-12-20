# Precept

English · [简体中文](README.zh-CN.md) · [Download](https://github.com/ybakiame/precept/releases) · [Setup](docs/setup.md) · [Changelog](CHANGELOG.md)

**Make rules clear, actions traceable, and results verifiable.**

Precept helps coding agents understand which rules to follow. It helps you see
**what an agent did, why it did it, and whether you can trust the result**.

Use it with one agent or switch tools mid-project. Your project rules, personal
preferences and work sessions stay on your machine. Your agent tool chooses
who does the work, how to split it up and when to run it. You decide what to accept.

![Precept Desktop showing pending reviews, the rules agents receive and work in progress in a demo project](docs/images/dashboard.png)

## From a project rule to a review decision

Suppose an agent says it fixed a keyboard shortcut and all tests passed.
Your project requires keyboard shortcuts to work on both Windows and Linux.
Before merging, you have four questions.

| Question | Where to look in Precept |
| --- | --- |
| **What should the agent follow?** | Check **Project rules** to see which conventions apply and where they came from. A personal preference for testing on Linux cannot override the project's two-platform requirement. |
| **What did it do?** | Open **Activity → Sessions** to see the work the agent reported, the checks it listed and any unfinished items. Compare the report with the Git diff. |
| **Why this fix?** | Look for the recorded decision and its reason. Perhaps the developer chose to keep the existing shortcut because users rely on it. Follow the decision back to its session. If no reason was recorded, that question stays open. |
| **Can I trust the result?** | Check which revision and platform the report covers. A Linux test alone leaves Windows untested. If the checkout has changed, rerun the relevant checks. |

Before merging, ask the agent to try the shortcut in the Windows app on the
current revision. A second agent with access can pick
up the open item and the original constraint without needing the chat transcript.

[Review a session and search decisions](apps/README.md#review-a-session) · [How to interpret evidence](docs/product.md#assurance-and-honesty)

## Choose what agents receive

Keep shared rules in Git and personal preferences in your local Profile.
Preview an import from existing instruction files such as `AGENTS.md` or
`CLAUDE.md`. By default, suggestions from agents wait for your review.
Project memory gives the next agent useful leads, such as a setup issue on
this machine. Those notes carry less authority than reviewed rules.

| Project rules | Review |
| --- | --- |
| ![Rules and their sources in the demo project](docs/images/rules.png) | ![Inspecting a suggested rule before deciding](docs/images/review.png) |

Precept works locally without a cloud account. It keeps structured work
records, never a full chat transcript. An agent's report, an event observed
by Precept and an independent check each tell you something different.
Optional hooks can block covered calls, but they cannot sandbox an agent.

## Try it on one project

1. [Download Precept](https://github.com/ybakiame/precept/releases) for Windows or Linux and open Desktop. [Headless Linux and WSL setup](docs/setup.md) is also available.
2. Add a Git checkout in **Project management**. In **Access control**, allow the agent to read the project and, if you want session records, to suggest rules and record work.
3. In **Agents**, preview and apply the connection for your tool. Start a new session in the checkout and ask the agent to identify the applicable rules before editing.
4. After the change, open **Activity → Sessions**. Compare the reported checks with the requirements you started with.

Prefer the terminal? With the local service running, run `precept init` in
the checkout. It asks to register a new project first, then previews the
remaining changes.

Precept can configure Codex, Claude Code, Kimi Code, Antigravity, Qoder,
Qoder CN, WorkBuddy, WorkBuddy AI and CodeBuddy. [Compare integrations](docs/agents.md)
for hook support and other MCP clients.

## Learn more

- [Product charter](docs/product.md) · [Desktop guide](apps/README.md) · [Security and privacy](docs/security.md)
- [Installation, updates and CLI](docs/setup.md) · [Build from source](docs/setup.md#build-from-source)
- [Architecture](docs/architecture.md) · [Interfaces](docs/interfaces.md) · [UI standards](docs/product-ui.md)

This README follows the development branch. Decision history was added after
0.8.2. Check the [changelog](CHANGELOG.md) for your release. During 0.x,
interfaces and the Profile schema may change between minor versions.

[Apache License 2.0](LICENSE) · Copyright 2026 ybakiame · [Notices](NOTICE)
