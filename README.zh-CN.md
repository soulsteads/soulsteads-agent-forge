# Soulsteads Agent Forge

🌐 [English](README.md) · [简体中文](README.zh-CN.md) · [Español](README.es.md) · [Português (Brasil)](README.pt-BR.md) · [日本語](README.ja.md) · [Deutsch](README.de.md) · [Bahasa Indonesia](README.id.md) · [Русский](README.ru.md) · [Français](README.fr.md)

[英文 README](README.md) 是权威版本；译文可能滞后于更新。

<!-- English source: README.md at f10fad150aef1a01b49a3ae4dde4721b686d5b33 (blob 9c6534ae6c0ec835234356f40d1a73589100311f). -->

![Agent Forge 产品标识](assets/masthead.svg)

<p align="center">
  <strong>将智能体的周期性工作变成可重复执行的工作流，查看每次运行的结果。</strong>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache%202.0-blue" alt="许可证：Apache 2.0" /></a>
  <a href="docs/support.md#requirements"><img src="https://img.shields.io/badge/Rust-1.97%2B-informational?logo=rust" alt="需要 Rust 1.97 或更高版本" /></a>
  <a href="docs/support.md#tested-preview-path"><img src="https://img.shields.io/badge/status-early%20preview-yellow" alt="状态：早期预览" /></a>
</p>

<p align="center">
  <a href="#quick-start">快速入门</a> ·
  <a href="docs/flows.md">工作流指南</a> ·
  <a href="docs/operations.md">运维</a> ·
  <a href="docs/recovery.md">备份和恢复</a> ·
  <a href="docs/guide.md">全部指南</a>
</p>

Forge 是一个开源、自托管的工作流自动化工具。只需定义一次周期性任务的步骤，即可按需或按计划执行，并查看每次运行的记录。如果某个步骤失败或外部操作结果不确定，你有记录可供调查，无需盲目重头开始。

[![Agent Forge 的 Runs 视图展示两个已完成的示例步骤及其最终报告](docs/images/forge-run-steps.png)](docs/images/forge-run-steps.png)

*已完成的两步示例运行，截图来自 Forge v0.3.0。使用独立的空 PostgreSQL 数据库[试用此可选演示](docs/first-workflow.md#run-the-optional-example-with-bash)。*

**例如：** [Rust PR 审查示例](examples/rust-pr-review/README.md)会记录补丁标识、审查发现以及对引用的检查结果。如何处理报告由人决定，示例不会批准或合并 PR。

<a id="why-agent-forge"></a>

## 为什么选择 Agent Forge？

使用 [Agent Workboard](https://github.com/soulsteads/soulsteads-agent-workboard) 分配任务、查看负责人并审查提交内容；使用 Forge 执行周期性流程的各个步骤并记录结果。

- **只需定义一次工作。** 编写包含明确步骤和输入的工作流。按需执行或按所选时区的计划执行。
- **查看执行结果。** 从计划触发记录查看对应运行，阅读步骤输出，了解哪些失败或不确定的影响需要处理。
- **使用你喜欢的操作界面。** 使用本地 Web 控制台或 CLI，或通过经过身份验证的 HTTP API、stdio MCP 或可选的 Streamable HTTP MCP 集成。它们使用相同的操作主体权限。

<a id="what-you-can-do"></a>

### 使用场景

**每天早晨获取发布就绪报告。** 针对自己的项目定义检查内容，设置计划，打开每次运行查看报告及相关步骤。

**通过可重复流程审查 Rust 补丁。** 使用已配置的智能体生成与修改行关联的发现，将它们与运行记录一同保留，并在行动前确认审查的限制。

**查明中断原因，而非盲目重来。** 如果任务被中断，请先查看已完成步骤。如果任务可能改变了外部服务，请在重试前检查该服务。Forge 能显示结果从何处变得不确定，但不能撤销变更。

**早期预览。** Forge 将工作流历史保存在持久化的本地 home
和专用 PostgreSQL 数据库中。控制台只监听 localhost。

<a id="quick-start"></a>

## 快速入门

无需克隆或构建 Forge，直接安装已发布的 CLI：

```bash
curl -fsSL https://raw.githubusercontent.com/soulsteads/soulsteads-agent-forge/main/install.sh | bash
```

请等安装程序显示 `Installed forge v0.4.0` 后再继续。验证已安装的可执行文件（预期版本为 `0.4.0`），并将其添加到当前终端的 PATH：

```bash
"$HOME/.soulsteads/bin/soulsteads-forge" --version
export PATH="$HOME/.soulsteads/bin:$PATH"
```

然后[初始化并启动自己的工作区](docs/install.md#2-set-up-your-home-and-start-forge)。
你需要专供 Forge 使用的 PostgreSQL 数据库。设置时会获得控制台的私有操作员令牌。重新启动时使用同一个 home
和数据库，以保留工作和运行历史。

设置不会导入或运行示例，启动 Forge 不需要其他 Soulsteads 产品
或模型账户。

<a name="1-install-and-start-forge"></a><a name="2-run-a-two-step-workflow"></a><a name="3-put-it-on-a-schedule"></a>
<a name="start-with-one-bash-script"></a><a name="manual-setup-from-source"></a>
[安装和登录](docs/install.md) · [注册用户服务](docs/install.md#install-a-user-service-on-linux) · [编写工作流](docs/flows.md)

<a name="how-forge-works"></a>
[执行和恢复详情](docs/first-workflow.md#how-forge-works)

<a id="documentation"></a>

## 文档

| 我想…… | 从这里开始 |
| --- | --- |
| 了解 Forge 执行、状态和扩展边界 | [架构](docs/ARCHITECTURE.md) |
| 编写工作流、传递参数或查看结果 | [工作流指南](docs/flows.md) |
| 为特定工作流步骤配置凭据 | [工作流凭据](docs/flows.md#workflow-credentials) |
| 配置服务、操作主体权限、CLI、API 或 MCP | [运维指南](docs/operations.md) |
| 从中断中恢复、备份或恢复 home | [备份和恢复](docs/recovery.md) |
| 连接智能体 harness 或扩展 Forge | [Harness](docs/harness.md) · [插件](docs/plugins.md) · [智能体操作技能](skills/forge-operations/SKILL.md) |
| 检查要求、验证构建或导出源码 | [要求和验证](docs/support.md) · [源码快照](docs/source-release.md) |

<a name="debian-package"></a><a name="release-packages"></a>
[下载发布版本](https://github.com/soulsteads/soulsteads-agent-forge/releases/latest) · [原生归档和 Debian 软件包](docs/first-workflow.md#release-packages) · [贡献指南](CONTRIBUTING.md)

*属于 [Soulsteads 团队智能体基础设施](https://github.com/soulsteads/soulsteads)。Forge 可独立运行；每个工作流及其智能体或其他步骤均由你自行配置。*

<a id="license"></a>

## 许可证

采用 [Apache-2.0](LICENSE) 许可证。有关依赖清单，请参阅[第三方许可证](THIRD_PARTY_NOTICES.md)。

<!-- Soulsteads project concept and direction: Scott Glover (scottgl@gmail.com). -->
