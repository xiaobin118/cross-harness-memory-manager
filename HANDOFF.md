# 开发交接 · 首个本地 CLI 闭环

**给 NorthhhFishSoup 和 karliar。** 当前可接手的工作是实施计划的任务 1。你们可以用第一份 adapter PR 固定一个最基础的约定：插件修改同一个 topic 文件之后，工具仍能识别它是同一条来源，并发现它产生了新版本。

## 项目现在在哪里

交接基线为 `main` 的初始文档提交 `716f655`。已有[批准的 memory-only 设计](docs/superpowers/specs/2026-12-29-cross-harness-memory-manager-design.md)和[八项 CLI 实施计划](docs/superpowers/plans/2026-12-29-local-memory-feedback-loop.md)。Rust 工程、数据库迁移、adapter 和测试均待开发。第一次加入请按[初始化指南](INITIALIZE.md)准备环境。规格中以第 19–26 节为准理解中央存储和交付顺序，第 11.1 节给出加密边界，第 17 节给出合并语义。

## 需要交付的用户体验

DSH 的项目记忆和 Claude 的目标文件最初都有内容 A。DSH 插件写入 B，Claude 端有人同时写入 C。CLI 应保存共同基线及两端内容，展示冲突，让用户选择 B 或 C。选择 B 后执行回写计划，应能恢复先前的 C。重启和重复扫描后，只看见一次有效回写，中央正文版本保持稳定。Codex 在首轮也作为只读来源接入。

| 已定约束 | 实现时的含义 |
| --- | --- |
| 中央记忆库拥有长期版本，harness 和插件会自行写文件 | 把外部变化作为事件导入。用最后共同基线判断分歧，观察到自己的回写只推进确认位置。 |
| 身份与内容分别记录 | 同一来源编辑后保持 `SourceId`；不同项目里同名的 topic 各有自己的 ID。跨来源共享 `MemoryId` 需要显式绑定。 |
| 修改目标要先预览并显式 apply | 首次回写选管理器拥有的独立 Markdown。对于其他程序可能同时修改的文件，单靠 hash 检查后 rename 仍有竞争窗口。 |
| 合并默认保留源条目 | 省略 `--into` 时新建 memory；显式给出目标时才修改已有条目。 |
| 敏感正文在首次落盘前加密 | 事件中的敏感内容载荷只含 `blob_ref` 和 `ciphertext_hash`；离线队列、备份和搜索索引也要遵守该边界。 |

## 建议认领的第一个 PR

**目标：在临时目录中登记两个项目，发现其 Markdown 记忆，并能区分首次发现、同一来源的编辑和另一个项目的同名条目。** 完整接口和路径以实施计划任务 1 为准。

1. 在 `docs/adapter-support.md` 记录每种格式对应的上游项目、版本或 commit、目录规则和已验证的读写能力。DSH 从插件的项目 topic Markdown 开始；Codex 样本标记为只读；Claude 样本记录管理器拥有的投影路径。
2. 建立最小 Cargo package，在 `tests/fixtures/` 下制作匿名样本，在 `tests/adapters.rs` 先写断言。同一文件编辑后 ID 相同且内容指纹变化；两个项目内的同名文件 ID 不同；指向根外的链接被拒绝。
3. 实现发现、稳定读取和根目录登记，补上 `chm memory root add` 与 `root list`。在 PR 里展示一次隔离环境中的 JSON 输出，以及 `cargo +stable test --test adapters` 的结果。

**验收边界。** fixture 通过可证明对该样本的解析。声称某 harness 实际加载了一条 memory，还需要该版本的加载证据。DSH 未验证的写入能力保持只读。

## 两人怎样接续

可以由一人先认领任务 1 的 crate 与 adapter 接口，另一人准备三种来源的 fixture 和兼容性证据；这是分工建议，认领前先对齐文件归属。任务 1 合入后，任务 2 负责加密快照，任务 3 负责事件和 canonical 版本。两者衔接时先对齐 `BodyRef`、快照持久化时点和幂等键，之后再进入冲突裁决与回写。

每次交接写清对应任务、分支或 PR、已通过的测试、仍缺的证据和下一个可复现动作。这样下一位接手的人能从具体命令继续。
