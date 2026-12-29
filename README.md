# Cross-Harness Memory Manager

面向 Claude Code、DeepSeek Harness 和 Codex 的本地记忆管理器。各 harness 可以继续更新自己的记忆。管理器采集变更，将版本、来源和冲突存入中央记忆库，再把批准的内容投影到目标 harness。

**当前分支已实现任务 1。** Rust 库可发现和稳定读取三种来源的样本，CLI 提供 `chm memory root add` 与 `chm memory root list`。参见[适配器支持矩阵](docs/adapter-support.md)。加密快照、SQLite 事件库、检索和回写仍待实现。

## 从哪里开始

新协作者先看[初始化指南](INITIALIZE.md)和[开发交接](HANDOFF.md)，了解文档基线和首个任务的验收条件。当前分支可运行 `cargo +stable test --test adapters`。

1. 阅读[已批准的记忆管理架构](docs/superpowers/specs/2026-12-29-cross-harness-memory-manager-design.md)。第 19–26 节描述中央存储、Mermaid 架构、事件日志、冲突、回写和离线恢复；第 11.1 节规定敏感快照的加密边界。
2. 按[本地 CLI 实施计划](docs/superpowers/plans/2026-12-29-local-memory-feedback-loop.md)开发。任务 1 从匿名夹具和 adapter 能力矩阵开始。任务 8 给出了端到端验收命令和预期结果。
3. [早期通用管理器草案](docs/superpowers/specs/2026-12-29-cross-harness-manager-design.md)保留了范围演进的背景。当前开发以记忆管理架构和 CLI 计划为准。

开始任务 2 前可参考[跨 agent 记忆架构评审](docs/agent-memory-architecture-review.md)。其中有来源隐私、重复投递和项目隔离的建议，以及可复现的中文检索与乱序回放实验。评审中的建议尚未修改批准设计。

## 第一条端到端验收用例（待实现）

两个 harness 从相同的记忆 A 分别编辑出 B 和 C。CLI 保留三方内容，列出冲突，接受开发者的裁决，并在备份后更新目标文件。重启 CLI、再次扫描并重复应用同一计划后，中央版本和有效回写次数应保持稳定。

协作时可以用实施计划中的任务号标识 issue 或 PR，并附上对应测试结果。测试数据使用临时目录和合成记忆。
