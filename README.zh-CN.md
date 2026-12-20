# Precept

[English](README.md) · 简体中文 · [下载](https://github.com/ybakiame/precept/releases) · [安装指南](docs/setup.md) · [更新日志](CHANGELOG.md)

**让规则清晰，让行为可追溯，让结果可验证。**

Precept 让 Agent 知道应该遵守什么，让你知道 **Agent 做过什么、为什么这样做，以及结果是否可信**。

无论你一直使用同一个编程 Agent，还是在项目中途切换工具，都可以在本机查阅项目规则、个人偏好和工作记录。由谁执行、如何拆分、如何调度，交给你使用的 Agent 工具。是否接受结果，由你决定。

![Precept 桌面端概览，展示示例项目中的待审阅事项、Agent 收到的规则和进行中的工作](docs/images/dashboard.png)

## 从一条项目规则到一次合并决定

假设 Agent 说「快捷键已修复，测试全部通过」。项目要求这个快捷键在 Windows 和 Linux 上都能用。合并前，你可以在 Precept 里核对四件事。

| 你想知道什么 | 去哪里看 |
| --- | --- |
| **Agent 应该遵守什么？** | 打开「项目规则」，查看哪些规范适用、来自哪里。即使你平时习惯在 Linux 上测试，项目要求的双平台验证仍然有效。 |
| **Agent 做过什么？** | 在「活动 → 会话」中查看 Agent 报告的工作、列出的检查和未完成事项，再对照 Git 中的实际改动。 |
| **为什么这样改？** | 查看记录的决策和理由。例如，开发者考虑到用户已习惯原来的按键组合，决定保留它。你可以回到原会话核对背景。如果没人记录理由，这一点就仍待确认。 |
| **结果可信吗？** | 看测试覆盖了哪个版本、哪个平台。只在 Linux 上测过，Windows 的表现就还不清楚。如果工作区有变化，还要重新运行相关检查。 |

这样，合并前要补的验证就很具体了——在 Windows 上打开当前版本的应用，实际试一次快捷键。即使换一个有权限的 Agent 接手，它也能看到未完成事项和原始约束，无需翻阅之前的聊天记录。

[查看会话与搜索决策](apps/README.md#review-a-session) · [如何判断证据的适用范围](docs/product.md#assurance-and-honesty)

## 决定 Agent 能收到哪些信息

团队共享的规则可以随代码一起提交到 Git，个人偏好保存在本机。已有的 `AGENTS.md`、`CLAUDE.md` 等指令文件可以先预览再导入。默认情况下，Agent 提出的规则建议需要你审阅。项目记忆可以提醒下一个 Agent 留意本机的环境问题，这些笔记的优先级低于已审阅的规则。

| 项目规则 | 待审阅 |
| --- | --- |
| ![示例项目中的规则及其来源](docs/images/rules.png) | ![审阅 Agent 提出的规则建议](docs/images/review.png) |

Precept 在本机运行，无需云端账号。它保存结构化的工作记录，不收集完整聊天内容。审查结果时，可以区分 Agent 的报告、Precept 观察到的事件和独立检查的结果。可选的钩子能拦截经过它的违规调用，无法提供系统级沙箱隔离。

## 从一个项目开始

1. [下载 Windows 或 Linux 版](https://github.com/ybakiame/precept/releases)，打开桌面端。使用无桌面的 Linux 或 WSL 时，请参阅[安装指南](docs/setup.md)。
2. 在「项目管理」中添加一个 Git 工作区。在「访问控制」中允许 Agent 读取项目。如果希望保留会话记录，还需允许 Agent 提交规则建议并记录工作。
3. 在「智能体」中预览并应用接入配置。在该工作区开启新会话，让 Agent 先说明适用的规则，再开始修改。
4. 改动完成后，打开「活动 → 会话」，对照最初的要求，看看 Agent 报告的检查覆盖了哪些内容。

习惯使用终端的话，启动本地服务后，在项目目录运行 `precept init`。首次接入时，它会先询问是否注册项目，再预览其余改动。

Precept 可为 Codex、Claude Code、Kimi Code、Antigravity、Qoder、Qoder CN、WorkBuddy、WorkBuddy AI 和 CodeBuddy 配置接入。各工具的钩子支持情况和其他 MCP 客户端的连接方式见[接入指南](docs/agents.md)。

## 延伸阅读（英文）

- [产品章程](docs/product.md) · [桌面端指南](apps/README.md) · [安全与隐私](docs/security.md)
- [安装、升级与命令行](docs/setup.md) · [从源码构建](docs/setup.md#build-from-source)
- [架构](docs/architecture.md) · [接口](docs/interfaces.md) · [界面规范](docs/product-ui.md)

本页介绍开发分支的功能。「决策历史」在 0.8.2 之后加入，已发布版本的功能请查阅[更新日志](CHANGELOG.md)。在 0.x 阶段，次版本升级可能改变接口和本地 Profile 的数据结构。

[Apache 2.0 许可证](LICENSE) · 版权所有 2026 ybakiame · [声明](NOTICE)
