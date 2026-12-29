# 本地 CLI 记忆反馈闭环 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 一个 harness 更新记忆后，CLI 持久化该更新、推进中央版本、报告并解决分歧，再将批准的版本写入另一个本地目标；重启和回写通知均不会重复应用决定。

**Architecture:** 单个 Rust package 同时提供库和 `chm` 二进制。源快照、采集队列和中央事件分别持久化；SQLite 事务驱动 canonical 状态和投影计划，文件系统写入通过可恢复的操作记录衔接。观察、人工编辑和回写共用同一套版本检查。

**Tech Stack:** stable Rust、clap、serde、rusqlite（bundled SQLite，启动检查 FTS5）、认证加密库、系统用户密钥库、文件通知与周期重扫。测试用临时目录、合成数据和独立 CLI 子进程。

**Spec:** [已批准的跨 harness memory manager 设计](../specs/2026-12-29-cross-harness-memory-manager-design.md)。合并语义见 §17，中央权威与离线协议见 §19–26，加密约定见 §11.1。

## Global Constraints

- 全部运行状态在本机。普通 Markdown 按 adapter 声明读写；未知格式、未验证写入语义及 managed 资源呈现 `inventory-only`。DSH 在规则验证前默认只读。
- CLI JSON 带 `schema_version: 1`。所有修改 harness 文件的操作先显示计划，再显式 apply。源端的新事实自动入库；无冲突且身份明确的编辑可自动推进 canonical。
- 敏感正文首次持久化前加密，事件正文载荷只含 `blob_ref` 和 `ciphertext_hash`。标题、diff、错误、FTS、缓存和备份遵循相同分类。
- 合并省略 `--into` 时创建新条目并保留全部源；显式目标才允许更新该条目。写文件前备份，写后读回。
- Windows、macOS、Linux 使用同一事件语义，平台差异封装在密钥和文件 I/O。当前工作区只有规格文档，尚无 Cargo 工程或 Git 仓库。实现任务按验收点分批交付，提交依用户授权。

## Review Focus

1. 插件以 rename 保存、短暂消失、连续发出多次通知。任务 1、4、7 验证稳定读、去重和重扫。
2. 两个插件从同一旧版本产生不同内容。任务 4、5、8 验证保留双方证据、暂停目标和带版本的人工裁决。
3. 写入成功后 CLI 在确认前终止。任务 6、7 验证重启只补确认以及自写事件去环。
4. 密钥锁定、密文损坏、离线时有多次变化。任务 2、3、7 验证重试位置、缺口和目标保护。
5. 大小写路径别名、符号链接和未协调的外部写入。任务 1、6 验证目标身份、写入能力降级和临界区边界。

---

## 第一条可运行链路

选用已知格式的 **DSH 插件项目 topic Markdown 作输入**，**Claude 项目记忆目录内的独立、由管理器拥有的 Markdown 作投影**。选择专用文件是为了先验证回写协议，避开对插件私有数据库或多文件索引的隐式修改。登记时指定两个根目录和同一项目 ID，首次绑定须显式选择 source ID 和相对目标路径。该选择只证明 adapter 的读写能力；harness 实际载入还需独立证据。Codex 同批提供只读发现和作为输入的用例。三个 harness 的原生格式支持按具体版本和 fixture 登记。

| 阶段 | 可观察结果 |
| --- | --- |
| DSH 写 A，首次 scan | source snapshot 存在，canonical v1=A，生成针对空目标的计划 |
| apply，连续 scan 两次 | 目标字节为 A；相同写入被确认一次，canonical 仍是 v1 |
| DSH 写 B，目标从共同基线 A 被编辑为 C | canonical 和两个来源均可追溯，产生一个开放冲突，原目标 C 保留 |
| 用户选择 C，并对 DSH 源设置只读 | 新 canonical 版本为 C；目标已一致时为 no-op；源 B 作为已处理分支保留 |
| DSH 在上述流程后又更新；用户选择新值 D 并批准投影 | 目标从 C 更新为 D；重启、重复 apply 和 scan 后结果保持一致 |

为使冲突测试和演示可复现，测试控制观察顺序。具体双端更新在任务 8 另以选择中央值 B 的路径验证一次真实回写。

## 文件布局与接口约定

| 待创建路径 | 职责 |
| --- | --- |
| `Cargo.toml`、`Cargo.lock`、`src/lib.rs`、`src/main.rs`、`src/cli.rs` | 包、依赖锁定、库入口、参数和 JSON 输出 |
| `src/model.rs`、`src/adapter/{mod,claude,dsh,codex}.rs` | opaque ID、快照类型、根目录限制、版本化 adapter 能力 |
| `src/vault.rs`、`src/keys.rs` | 明密文快照存储、用户密钥和恢复错误 |
| `src/store.rs`、`migrations/{001_core,002_ingress}.sql` | 中央库及独立采集库的迁移、事务和游标 |
| `src/reconcile.rs`、`src/review.rs` | 三方比较、来源绑定、冲突裁决和合并 |
| `src/projection.rs`、`src/file_ops.rs`、`src/collector.rs` | 写入计划、备份与撤销、监听、离线和恢复 |
| `tests/{adapters,vault,events,reconcile,review,projection,recovery,cli_loop}.rs` | 每项任务对应的回归测试 |
| `tests/common/mod.rs`、`tests/fixtures/{claude,dsh,codex}/`、`docs/adapter-support.md` | 夹具、隔离环境与支持证据 |

`MemoryId` 标识中央条目，`SourceId` 标识某个 adapter、项目、根和原生条目组成的来源，`BindingId` 关联来源或目标与中央条目。内容 hash 表示版本，不能用作条目身份。以下签名均返回项目统一的 `Result<T>`，错误有稳定 code；文中省略重复的 Result 包装。

### 任务 1 — 发现真实格式并注册本地端点

- [ ] 在 `docs/adapter-support.md` 按 harness/插件、版本或 commit、上游规则链接、根目录、条目边界、读写能力建立矩阵。用上游格式制作匿名 fixture；Claude 的独立目标文件和 DSH topic 文件分别验证。Codex 对生成索引、正文和不可写摘要分别标注。无法取得真实加载证据时记录“发现文件”，把手工指定根的验证与原生兼容性分开。
- [ ] 建立最小 Cargo package 和 `tests/adapters.rs`。先运行 `cargo test --test adapters`，确认缺少发现逻辑导致失败。用例断言两项目同名 topic 对应不同 SourceId；同一文件编辑后 ID 稳定；只读输入可被发现；指向根外的链接被拒绝。
- [ ] 在 adapter 模块实现 `discover(root: &RegisteredRoot) -> Vec<Descriptor>`、`read(item: &Descriptor) -> SnapshotInput`、`render(item: &CanonicalRevision, target: &Binding) -> RenderedFile`。仅具备写能力的 adapter 提供 render。按路径组件验证实际父目录，区分“根目录不可读”和“已观察到删除”；重复路径指向同一真实文件时去重。读前后身份或状态改变则重试，耗尽后保留原游标。
- [ ] 提供 `chm memory root add --harness dsh --project demo --path PATH` 和 `root list`，所有命令支持全局 `--state-dir PATH --json`。复跑 adapters 测试并覆盖中文路径、CRLF、rename 保存及未知格式。通过条件是字节可保真且能力矩阵与返回值一致。

### 任务 2 — 加密快照与离线安全边界

- [ ] 在 `tests/vault.rs` 写 `sensitive_round_trip`、`locked_key_keeps_cursor`、`tampered_blob_is_rejected`。断言恢复字节等于输入、加密记录可见字段恰为引用/hash、模拟密钥锁定后无明文临时文件。运行 `cargo test --test vault` 观察失败。
- [ ] 在 `src/vault.rs` 实现 `put(input: SnapshotInput) -> BodyRef` 和 `get(reference: &BodyRef) -> Vec<u8>`。分类包括用户显式标记和检测规则；敏感快照将路径、标题和原文 hash 一起封装。采用现成 AEAD 库；随机 nonce、认证绑定快照 ID 与格式版本。密文落盘并确认持久化后才允许返回引用。普通 blob 和敏感 blob 使用分离类型。
- [ ] 在 `src/keys.rs` 定义 `KeyProvider::unlock(key_id) -> DataKey`，生产使用 OS 用户密钥保护，测试注入临时 provider。区分锁定、永久不可用和认证失败。索引器只能接收允许索引的结构，回写备份调用同一 vault。重复提交靠事件身份去重，不能假定同一明文再次加密得到同一密文 hash。
- [ ] 复跑 vault 测试。关闭进程后检查普通日志、临时目录和元数据中无合成敏感标记。真实系统密钥往返在目标 OS 单独记录结果；测试 provider 的通过只证明调用契约。

### 任务 3 — 事务事件、canonical 版本和可重建索引

- [ ] 在 `tests/events.rs` 写 `duplicate_delivery_is_idempotent`、`stale_expected_version_fails` 和 `rebuild_matches_live_state`。同 event ID 与同 payload 返回原确认，同 ID 不同内容报错；两个写者预期 v1 时至多一个推进 v2。运行 `cargo test --test events` 观察失败。
- [ ] `001_core.sql` 建立 events（全局整数位置、唯一 event_id、schema_version）、revisions（唯一 memory_id/version）、bindings、conflicts、plans、operations、consumer_cursors 和普通正文 FTS5。事件信封含 correlation、causation 和来源序号。观察、冲突和回写确认可推进事件位置；只有正文或明确的 canonical 状态决定推进 canonical 版本。
- [ ] `src/store.rs` 实现 `commit(expected: Option<Revision>, batch: DecisionBatch) -> Receipt`。同一 SQLite 写事务执行幂等校验、版本检查、追加事件、更新物化表和中央消费游标。FTS 同事务维护或以持久游标明确标示落后。重放使用纯 reducer，禁止触发文件 I/O。vault 引用入库前检查可用；重放版本元数据可在锁定时完成。
- [ ] 用同一组事件从空物化表重建，在库中查询 revision、开放冲突及 FTS 命中并逐项对比。复跑 events 测试，包含事务回滚后游标不动、明文标记在 SQLite/WAL/FTS 中均不可见的用例。

### 任务 4 — 接收插件自更新并执行三方比较

- [ ] 在 `tests/reconcile.rs` 固定共同基线 A、中央 B、本地 C，先运行 `cargo test --test reconcile`。测试覆盖仅本地改、仅中央改、两侧同改、两侧异改、A→B→A、重复通知以及缺失文件。
- [ ] `src/reconcile.rs` 实现 `observe(binding: &Binding, snapshot: &ObservedSnapshot, head: &CanonicalRevision) -> DecisionBatch`。绑定保存共同基线版本与该端点的渲染指纹、最后处理的本地版本。首次未绑定观察创建独立 aggregate；显式绑定才共享 MemoryId。用 adapter 规范化后的正文比较语义，用原字节判断回写前置条件。无法无损映射的修改进入 review。
- [ ] 决策表：本地等于基线且中央变更→生成投影候选；中央等于基线且来源有新编辑→采纳并推进版本；双方新值一致→确认绑定；双方不同→保留 base/ours/theirs 引用并开一个冲突。只读源允许贡献更新，写回能力单独判断。删除记录来源事件并进入审阅。已否决的同一分支记录处理水位，后续扫描不重开。
- [ ] `scan` 通过同一观察入口工作；`list/show/search` 返回 ID、版本、作用域及索引状态。复跑 reconcile 测试，确认每个外部编辑只决定一次、同名条目不误合并、不同 scope 不隐式传播。

### 任务 5 — CLI 冲突裁决与 merge

- [ ] 在 `tests/review.rs` 写 `resolve_requires_current_inputs`、`merge_creates_new_memory`、`merge_into_preserves_other_sources`。运行 `cargo test --test review` 观察失败。
- [ ] 在 `src/review.rs` 实现 `resolve(id: ConflictId, expected: ReviewVersion, choice: Choice) -> Receipt` 和 `plan_merge(sources: &[MemoryId], into: Option<MemoryId>) -> PlanId`。ReviewVersion 绑定观察快照集合和当前 canonical 版本。选择 central、source 或用户提供的合并文本时记录 actor、输入引用和裁决；已变化的输入要求刷新。裁决、开放冲突关闭和后续投影意图在同一事务提交。
- [ ] 增加 `conflicts list/show`、`conflicts resolve ID --take central|source --expected TOKEN`。多个来源时必须给出 source ID。实现规格中的 `merge SOURCE_ID... [--into TARGET_ID]` 及显式 apply。默认新建合并条目，保存来源关系；敏感输入的合并结果继承敏感级别。冲突期间阻止相关绑定回写。
- [ ] 复跑 review 测试，确认过期 review 令牌失败且无写入、重复提交不会产生第二次裁决、普通 JSON/diff 仅展示脱敏信息。

### 任务 6 — 可恢复且可撤销的 projection writer

- [ ] 在 `tests/projection.rs` 写 `apply_then_observe_once`、`reject_changed_target`、`crash_after_replace`、`undo_rejects_newer_edit`。运行 `cargo test --test projection`，核对失败来自预期行为缺失。
- [ ] 在 `src/projection.rs` 实现 `plan(binding: BindingId, version: Revision) -> PlanId`、`apply(id: PlanId) -> Receipt`、`undo(id: OperationId) -> PlanId`。计划固定目标身份、scope、canonical 版本、基线、期待字节和策略版本；缺失目标是显式状态。写入前重验版本、策略、父目录身份和目标基线。敏感明文投影按目标策略授权。
- [ ] `src/file_ops.rs` 为不存在的目标使用排他创建/不可覆盖发布；对现有目标，仅在 adapter 声明的管理器独占目标或上游提供协作锁/条件写时执行原位替换。普通 hash 检查加 rename 无法防住未协作的第三方在检查后写入。此类活动文件返回冲突或导出到新路径；对管理器拥有的目标仍要检测手工漂移并备份。临时文件同目录、限制权限、flush、原子发布，按平台确认持久性。
- [ ] 顺序固定为备份持久化 → 数据库记录 prepared（含预期结果和 correlation ID）→ 写入 → 读回 → 事务确认。重启碰到 prepared 时比较当前字节：等于预期则补确认；等于基线且计划仍有效则重试；第三种内容进入冲突。若目标已是目标值则 no-op。observer 依据绑定、计划、结果指纹识别回声；由 `ProjectionObserved` 更新水位，保持正文版本。撤销生成反向计划并检查后续外部编辑。
- [ ] 复跑 projection 测试并模拟两个 apply 进程。验证同一计划只持久确认一次，原文件权限和备份可恢复，外部漂移仍可审阅。记录各 OS 的原子替换和文件占用行为。

### 任务 7 — 监听、离线 outbox 和重启恢复

- [ ] 在 `tests/recovery.rs` 写 `offline_ack_loss`、`rescan_after_overflow`、`repeated_restart` 和 `missing_intermediate_versions_report_gap`。运行 `cargo test --test recovery` 观察失败。测试通过可控通知源和故障点推进状态，避免依赖固定 sleep。
- [ ] `002_ingress.sql` 用于独立 collector SQLite：记录 collector ID、本地递增 seq、稳定 event ID、快照引用及确认状态。中央库锁定或不可用时 collector 仍可持久化。重试沿用原 event ID；按同来源 seq 和依赖递交，跨来源时间戳只供展示。中央提交后才确认 outbox，崩溃重复投递由任务 3 消化。
- [ ] `src/collector.rs` 提供 `capture(root: RootId) -> CaptureReport`、`drain() -> ReconcileReport` 和 `recover() -> RecoveryReport`。前台 `watch` 执行初始全扫、通知合并及周期重扫；队列溢出标记根为 dirty。无通知机制时支持重复 `scan`。忽略内部临时文件与状态目录。两次观察之间丢失的中间版本用 gap 报告，停机后的当前值仍导入。
- [ ] `recover` 先检查准备中写入并与尚未消费的观察协调，再重放 outbox、全扫和报告未决计划。确认、自写、外部漂移均走同一去重入口。复跑 recovery 测试，包含采集进程存活而中央库不可用、两个进程都停止、密钥解锁后重试三种情形。

### 任务 8 — 用发行入口验收闭环

- [ ] 建立 `tests/cli_loop.rs` 和 `tests/common/mod.rs`。每个命令启动真实二进制，隔离 state-dir 和所有 harness 根；通过 JSON 读取实际生成的 ID。先跑 `cargo test --test cli_loop` 并记录首个缺失的连接点。实现 `projection bind/plan`、`apply`、`audit`、`recover` 到已有应用服务的最后接线。
- [ ] 按以下脚本契约构造测试。ROOT、SRC、MEM、TARGET、PLAN、CONFLICT、TOKEN 均来自临时目录或前一步 JSON；命令共用全局参数。bind 输出 BindingId，plan 输出 PlanId。fixture driver 原子写入 A、B、C，并验证每个命令的退出状态和磁盘字节。

```text
chm --state-dir STATE --json memory root add --harness dsh --project demo --path ROOT_D
chm --state-dir STATE --json memory root add --harness claude --project demo --path ROOT_C
# DSH 插件夹具写入 A；scan 返回 SRC、MEM 及 v1。
chm --state-dir STATE --json memory scan
chm --state-dir STATE --json memory projection bind MEM --root ROOT_C_ID --path shared.md
chm --state-dir STATE --json memory projection plan TARGET
chm --state-dir STATE --json memory apply PLAN
# 扫描确认 A；DSH 改为 B，scan 采纳 v2；Claude 目标由 A 改为 C。
chm --state-dir STATE --json memory scan
chm --state-dir STATE --json memory conflicts list
chm --state-dir STATE --json memory conflicts show CONFLICT
chm --state-dir STATE --json memory conflicts resolve CONFLICT --take central --expected TOKEN
chm --state-dir STATE --json memory projection plan TARGET
chm --state-dir STATE --json memory apply NEW_PLAN
chm --state-dir STATE --json memory recover
chm --state-dir STATE --json memory audit
```

- [ ] 断言目标为 B、旧内容 C 可恢复、冲突已关闭、审计可沿 correlation ID 追到观察与裁决。重复 scan 两次，再启动新进程 apply 同一计划，要求正文版本、目标字节、有效回写次数保持不变。增加一轮选择 source C 的参数化用例，以及 Codex 只读源流入相同管线的测试。
- [ ] 运行 `cargo fmt --check`、`cargo clippy --locked --all-targets -- -D warnings`、`cargo test --locked --all-targets`。记录 Rust、SQLite、OS、adapter 规则来源与测试结果。在可用 OS 上再用匿名真实插件样本执行同一 CLI 流程；矩阵分别标记 fixture 通过、真实文件兼容、真实 harness 加载、阻塞或未运行。

## 完成门槛和后续范围

本轮结束的证据是任务 8 的 CLI 输出、projection 前后字节、同一操作的审计链、重启后的 canonical 版本和各平台结果。单元测试通过只能覆盖相应模块。实际 harness 未安装时保留 fixture 报告，真实加载状态单列。

该切片落实规格的领域模型、显式合并、敏感存储和 §19–24 的闭环。context pack 排序、广泛的插件格式、独立归档/迁移命令、Tauri、Redis/RabbitMQ 和运行时编排按规格在后续切片交付。SQLite/outbox 和进程内有界队列足以验收此次故障恢复协议。
