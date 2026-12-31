# 项目内检索与上下文导出 Implementation Plan

> 供开发代理执行时使用。按任务选择 `superpowers:subagent-driven-development` 或 `superpowers:executing-plans`，通过 `- [ ]` 跟踪每步验收。

**目标** 用户可以在指定项目中搜到中文词组，检查候选记忆是否可用，按明确选择导出带版本和来源的本地 Markdown 或 JSON。

**架构** 沿用 Rust 单包、SQLite 事件库、FTS5 和快照库。检索与诊断返回元数据，只有显式执行 `context` 才输出通过检查的普通正文。所有判断针对本机已采集状态，未扫描的磁盘变化无法推断。

**技术栈** stable Rust、rusqlite、SQLite FTS5、serde、clap、tempfile。第一轮使用现有依赖和数据表。

**设计依据** [批准设计 §6.3、§8–9、§11.1、§26](https://github.com/xiaobin118/cross-harness-memory-manager/blob/28e83dc/docs/superpowers/specs/2026-12-29-cross-harness-memory-manager-design.md) · [检索实验与架构评审](https://github.com/xiaobin118/cross-harness-memory-manager/blob/28e83dc/docs/agent-memory-architecture-review.md)

## 基线与实施结果

基线为 [main 合并提交 28e83dc](https://github.com/xiaobin118/cross-harness-memory-manager/commit/28e83dceaa086cffb114882abcdec8068fe67768)。任务 1–8 已完成。Windows x64 合并验收为 147 项通过，fmt 和 Clippy 通过。已验证采集、版本、离线恢复、冲突裁决、显式发布、撤销和审计。DSH 存储模块生成的文件通过，Claude 只验证独占目标，Codex 只验证只读合成数据。三个 harness 的原生会话加载均未验证。参见[兼容性矩阵](https://github.com/xiaobin118/cross-harness-memory-manager/blob/28e83dc/docs/adapter-support.md)。

本次交付的演示是 `search → diagnose → context`。先让用户选对一条可追溯的项目记忆，再让其他 agent 使用明确选中的内容。任务 9–12 已在开发分支完成，复现步骤与 Windows 验收记录见[交接文档](../../../handoff.md)。

| 实施前 release CLI 实测 | demo | other |
| --- | --- | --- |
| 文本 | 在发布前检查构建缓存是否过期，另起一行写入 check the cache before publishing a release | 缓存 cache cache cache |
| 搜索 cache | 1 | 1 |
| 搜索 缓存 | 0 | 1 |
| 搜索 构建缓存 | 0 | 0 |
| 搜索完整中文句子 | 1 | 0 |
| 搜索 quartz | 0 | 0 |

两个临时根分别登记为不同项目，文件均为 `caching.md`。原有 `src/store/query.rs` 用 FTS5 短语匹配。修复后的结果见[检索对照](../../retrieval-baseline.md)。这个样本能证明句中子串漏检，不能推导总体召回率或性能。

## Global Constraints

- 沿用 `--state-dir`、`--json` 和 `schema_version: 1`。项目参数沿用 root add 的标签，使用 `project_scope` 匹配。项目标签只划分命名空间，不能证明混合来源中每段内容的归属。
- 本机处理。只用临时根、合成 Markdown 和合成密钥。密封内容、Codex 聚合数据、未识别格式和无归属证据的内容不导出正文。禁用自动注入、模型调用和网络同步。
- 新命令不调用 scan、recover 或 apply，不改变来源、投影、事件、版本、确认游标或 outbox。使用现有状态目录，测试不接触个人配置。只读指业务状态，SQLite 打开和锁文件可能产生本地文件。
- 以已有 CLI 的普通检索输出为兼容基线。检索、诊断、错误信息不附正文、明文摘要指纹、标题、路径、密钥、裁决令牌或快照引用。
- 每项先记录预期失败，再实现和复测。执行时从最新干净 main 切工作分支，保留协作者修改。由集成人员检查差异并提交，发布和合并另行安排。

## Review Focus

1. 两个项目同名同内容，另一项目命中更强。限定项目先于排序和截断，见任务 9。
2. 短中文、引号、百分号和通配符不能造成漏检或查询语义扩张，见任务 9。
3. 冲突、丢失、待投递、未确认写入和密封状态可能同时存在。给出可复核的阻断原因，见任务 10。
4. 选择后版本变化、快照丢失、身份或分类变化时，不输出半份正文，见任务 11。
5. 多字节文本、超长单项和伪装成操作指令的 Markdown 不能突破预算或触发写入，见任务 12。

---

## 任务 9 · 让中文子串在当前项目中可检索

**文件** 修改 `src/store/query.rs`，新建 `tests/search_scoped.rs`。复用 `tests/common/mod.rs` 中的临时进程驱动。

**接口** 保持 `Store::search_summaries(&self, project: &str, query: &str) -> Result<Vec<MemorySummary>>` 及现有 CLI 参数不变。库接口 `Store::search` 继续复用该结果。

- [x] 写 `embedded_han_terms_are_scoped`，重建上表两个项目，用真实 CLI 断言下列结果。另测重扫后旧版本消失、密封版本不可搜索、同一 ID 在两条匹配路径中只返回一次。
```rust
assert_eq!(hits("demo", "缓存"), vec![demo_id.clone()]);
assert_eq!(hits("demo", "构建缓存"), vec![demo_id.clone()]);
assert_eq!(hits("other", "缓存"), vec![other_id]);
assert!(hits("other", "构建缓存").is_empty());
assert!(hits("demo", "quartz").is_empty());
```
- [x] 执行 `cargo +stable test --locked --test search_scoped`，确认失败来自 demo 中文子串漏检。保留原始 0 条的对照。
- [x] 在同一读快照内保留现有 FTS 命中和排名。对包含汉字的查询补充参数化 `instr(body, ?)` 字面匹配，仅读取该 scope 下仍在 FTS 的当前版本。用 memory_id 去重，补充结果按 ID 排序。补测 `缓存%_"` 只按完整字面值命中，英文短语顺序、空串拒绝和错误码不变。
- [x] 执行 `cargo +stable test --locked --test search_scoped --test scan_cli --test events`。用相同的 1,000 和 10,000 条合成语料分别记录旧查询与新查询的 p50/p95，记录机器、样本数、命中数和索引大小。字面查询可能线性扫描，先量化，再决定是否增加索引。
- [x] 在 `docs/retrieval-baseline.md` 记录前后对照与复现命令。提交 `Improve project-scoped Chinese literal search`。

## 任务 10 · 解释哪些条目应暂停导出

**文件** 新建 `src/store/diagnose.rs`、`tests/diagnose.rs`，修改 `src/store.rs` 和 `src/cli.rs`。复用 `src/collector.rs` 的状态锁与待投递检查。

**接口** 新增 `Store::diagnose(&self, project: &str) -> Result<Vec<Diagnosis>>` 和 `chm memory diagnose --project demo`。JSON 顶层为 `items`。每项含 `memory_id, version, status, reasons, duplicate_ids`。状态只使用 `candidate`、`unresolved`，不承诺 harness 实际加载。

- [x] 写 `reports_known_blockers_without_writes` 与 `duplicates_stay_in_scope`。创建冲突、缺失、不可读、prepared 和待投递样本。比较前后审计、目标字节及队列确认数。
```rust
assert_eq!(conflicted["status"], "unresolved");
assert!(reasons.contains("open-conflict"));
assert_eq!(before_audit, after_audit);
assert_eq!(before_pending, after_pending);
```
- [x] 执行 `cargo +stable test --locked --test diagnose`，先确认缺少命令或接口。
- [x] 实现共享的 `pub(super) fn diagnosis(db: &Connection, scope: &str) -> Result<Vec<Diagnosis>>`。按 scope 和当前版本查询 revisions、bindings、conflicts、operations 与 plans。检查所有已绑定来源，不因一个来源正常而掩盖其他阻断项。对待投递检查只将 `Error::Unstable` 映射为 `pending-input`，存储错误保留为错误。
- [x] 输出稳定排序的原因码 `open-conflict`、`missing`、`unreadable`、`review`、`prepared`、`pending-input`、`restricted`、`unverified-source`。仅在同项目、同已确认根内，对普通非阻断条目按完整字节摘要分组，输出其他 ID，不输出摘要。重复只提示，禁止自动绑定、合并、关闭冲突或推断替代关系。
- [x] 在库服务内按状态目录获取 `collector::lock(state)`，再开启中央读事务。内部共享查询只使用调用方传入的连接，不重复加锁。诊断仅使用已有元数据，不解密正文。执行 `cargo +stable test --locked --test diagnose --test recovery --test review_group`。通过后提交 `Report project memory conflicts and export blockers`。

## 任务 11 · 构建有来源、可复核的上下文

**文件** 新建 `src/store/context.rs` 和 `tests/context.rs`，修改 `src/store.rs`，在 `src/vault.rs` 以 crate 内可见性复用 `requires_sealing`。

**接口** 新增 `Store::context(&self, project: &str, ids: &[String]) -> Result<ContextPack>`。第一版只接受显式 ID。输出 `items` 和 `warnings`，每个正文项含 `memory_id, version, source_id, harness, rule_version, observed_at, status, body`。来源时间取该版本对应的 events.observed_at，代表中央记录时间。

- [x] 写 `foreign_and_unknown_ids_are_indistinguishable`、`sealed_and_unresolved_bodies_never_leave_the_vault`、`changed_head_requires_retry`。用可控屏障在取快照与复核之间提交变更，覆盖版本推进、仅绑定位置改变及新增冲突。
```rust
assert_eq!(foreign_error.code(), "item-missing");
assert_eq!(unknown_error.code(), foreign_error.code());
assert_eq!(changed_error.code(), "stale-version");
assert!(!serialized.contains("synthetic-private-marker"));
```
- [x] 执行 `cargo +stable test --locked --test context`，确认接口尚缺。
- [x] 先持有 `registry::read_lock(state)`，再按任务 10 的锁顺序操作，对输入按首次出现去重。空选择报 `invalid-input`。先在项目内解析全部 ID，再提取普通候选的精确 BodyRef、版本、来源、绑定位置和阻断原因。跨项目或未知 ID 整批失败，不回显 ID。受限或有阻断项的本项目记录只给元数据警告。
- [x] 使用 `Vault::snapshot` 核实普通快照的来源、scope、规则及当前敏感分类。核对来源与登记根及绑定一致。第一版仅允许证据完整的直接 DSH topic 与 Claude 独占样本。Codex、未验证的派生条目及未知角色仅报告无法导出的原因。不要把整个内部快照序列化。快照缺失或校验失败时不输出部分正文。
- [x] 在新读事务中复核头版本、引用、绑定位置和诊断结果，发生变化则返回 `stale-version`。输出只代表复核时的视图。执行 `cargo +stable test --locked --test context --test vault --test event_privacy`，通过后提交 `Build verified context from selected project revisions`。

## 任务 12 · 用发行 CLI 验收 Markdown 和 JSON

**文件** 新建 `src/context_output.rs`、`tests/context_cli.rs`，修改 `src/main.rs`、`src/cli.rs`、`README.md`、`handoff.md` 和 `INITIALIZE.md`。将仍指向任务 1 的接手说明更新到实际基线。

**接口** 增加 `chm memory context --project demo --ids ID1,ID2 [--format md|json] [--max-items N] [--max-bytes N]`。输出只写 stdout。渲染函数 `render(pack: &ContextPack, format: Format, max_items: usize, max_bytes: usize) -> Result<Vec<u8>>` 先生成完整缓冲区。

- [x] 用临时目录和真实二进制写 `context_is_bounded_and_inert`。输入中嵌入多字节字符、反引号围栏和“自动覆盖目标”的文字。核对无正文进入 stderr，无额外事件和文件写入。
```rust
assert!(out.stdout.len() <= 1024);
assert_eq!(json["schema_version"], 1);
assert_eq!(json["items"][0]["version"], 2);
assert_eq!(before_audit, after_audit);
assert_eq!(before_target, after_target);
```
- [x] 执行 `cargo +stable test --locked --test context_cli`，确认缺少 `context`。
- [x] 默认 Markdown。全局 `--json` 或 `--format json` 输出版本化 JSON。显式 `--json --format md` 报 `invalid-input`。Markdown 以比正文最长连续反引号更长的围栏引用内容，标出未经验证的外部文本及版本。任何正文都不得触发工具调用或变更授权。
- [x] 建议默认 5 条、16,384 个 UTF-8 字节。正整数限制覆盖最终序列化结果，包含元数据、转义、警告和换行。按选择顺序保留完整条目，超限时停止并标记 `truncated`，预算连最小报告都放不下时返回 `invalid-input` 且 stdout 为空。测试边界为恰好容纳、少 1 字节、首项超限、重复 ID、零条可导出和重启后相同输出。
- [x] 用 `cargo +stable build --release --locked` 构建。下列 ID 从本轮 scan 的实际 JSON 获得，所有根均临时登记。检查 demo 中 B 的一段正文、版本和来源。再制造冲突并重扫，确认相同 ID 仅产生警告。源文件和操作记录在每次只读命令前后保持一致。
```sh
chm --state-dir STATE --json memory search 缓存 --project demo
chm --state-dir STATE --json memory diagnose --project demo
chm --state-dir STATE --json memory context --project demo --ids MEM
chm --state-dir STATE memory context --project demo --ids MEM --format md
```
- [x] 运行 `cargo +stable fmt --check`、`cargo +stable clippy --locked --all-targets -- -D warnings`、`cargo +stable test --locked --all-targets`。原 147 项与新增测试全部通过。在文档保留合成输入、脱敏输出、平台和未运行项。提交 `Expose bounded Markdown and JSON context in chm`。

## 并行安排与完成条件

- 第一轮由检索负责人执行任务 9，诊断负责人执行任务 10，验收负责人独立准备任务 12 的临时数据和失败用例。共享入口及公共测试驱动由集成人员统一修改。
- 第二轮在任务 10 的原因码稳定后执行任务 11。任务 12 可同时编写渲染测试，待任务 11 接口通过再接线。最后独立复查跨项目、密封数据、审计与字节预算。
- 交付标准为上表两条中文漏检均得到正确的 demo ID，跨项目与敏感正文泄漏均为零，冲突条目只产生警告，重复导出不产生业务变更，Markdown 与 JSON 都满足字节预算。性能结果和样本规模单列，不能从两个文件推导通用性能。

## 后续工作

1. 独立验证真实加载。在隔离配置中记录 harness 版本、受控匿名样本、新会话加载证据。缺少环境时标记未运行。另补 Linux/macOS 测试和系统密钥库恢复验证。
2. 基于检索基线再评估主题选择、引用定位、已确认的替代关系和过期诊断。向量召回需要有真实漏检和可重复的效果对照。
3. 归档、恢复和跨 harness 迁移单列计划，先验证备份、授权及失败恢复。桌面 UI、消息中间件和多 agent 运行时继续按原设计分阶段评估。
