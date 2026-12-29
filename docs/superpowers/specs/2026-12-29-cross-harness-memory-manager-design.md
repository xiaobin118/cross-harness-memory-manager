# Cross-Harness Memory Manager 设计文档

## 1. 意图

Cross-Harness Memory Manager 是一个本地优先、CLI 优先的 memory 管理工具，面向 Claude Code、DeepSeek Harness（DSH）和 Codex CLI。它读取三个 harness 已产生的 memory 文件、记忆条目和可验证的 session 记忆产物，为用户提供统一的检索、对照、编辑、去重、归档、迁移和恢复能力。

项目不重复建设通用配置中心。Claude Code、DSH、Codex 的本地配置、skills、agents、hooks、MCP 配置和会话元数据可以继续由 CC Switch 或其他专门工具管理。本项目只在需要理解 memory 来源、作用域和关联任务时读取少量元数据，并避免修改这些非 memory 资源。

## 2. GitHub 调研结论

[Cross-Code Organizer](https://github.com/mcpware/cross-code-organizer) 已提供跨 Claude Code、Codex CLI、OpenCode 和 DSH 的 inventory、All Memories、正文搜索、重复项修复、Markdown 编辑、Session Distiller 和跨 harness skill migration。它的 adapter 和 inventory-only 设计值得复用为兼容性参考。

[CC Switch](https://github.com/farion1231/cc-switch) 已覆盖多种 coding tool 的 provider、配置、skills、prompts、workspace、会话和部分 memory 编辑。它更适合作为通用桌面管理器参考，而本项目聚焦 memory 的内容语义、历史关联和跨 harness 迁移。

[Project Memory Manager](https://github.com/AtLanTiJ/project-memory-manager) 采用 Markdown 加本地 SQLite，提供任务生命周期、定向检索、长期记忆、周度总结、原子写入、恢复和敏感信息拒写。这些机制适合作为本项目的 memory persistence 参考。

## 3. 用户和成功标准

用户是同时使用 Claude Code、DSH 和 Codex CLI 的开发者。用户希望在不手工遍历隐藏目录的情况下回答以下问题：

- 三个 harness 各自保存了哪些 memory
- 哪些记忆属于同一个项目、任务、主题或决定
- 某条记忆当前是否仍然有效，来自哪个 harness 和文件
- 哪些记忆重复、冲突、过期、孤立或已经被更具体的记忆覆盖
- 如何编辑、合并、归档、恢复或迁移一条记忆
- 新任务开始前，怎样检索少量相关记忆并生成可审阅的 context pack

第一阶段达到以下标准时可视为可用：

1. 能在 Windows、macOS 和 Linux 发现三个 harness 的 memory 根目录，并允许用户显式指定根目录。
2. 每条 memory 都有稳定 ID、来源、harness、项目、作用域、类型、时间、hash、解析状态和可写状态。
3. 能按正文、标题、主题、项目、文件、harness、日期和状态检索，并返回行号和来源。
4. 能把多个 harness 的 memory 聚合到同一项目或主题下，展示重复、冲突和来源链。
5. 编辑、合并、归档、删除、恢复和迁移都先生成计划，默认 dry-run，写入前校验 hash，并保留备份和审计。
6. 能生成只包含选定条目的 context pack，保留来源和证据，不默认把全部 memory 注入任何 harness。
7. 无法确认某 harness 的加载规则或 memory 语义时，明确标记为 `inventory-only` 或 `unresolved`。
8. 完全本地运行，不上传 memory 正文、项目路径、session 内容或凭据。

## 4. 范围

### 4.1 目标

- Rust 核心库和 CLI
- Claude Code、DSH、Codex 三个 memory adapter
- 统一 memory item、source、scope、project、topic 和 evidence 模型
- 全文和结构化检索
- 记忆状态、重复、冲突和过期诊断
- Markdown 和已验证格式的编辑、合并、归档、恢复
- 跨 harness 的 preview-first memory migration
- context pack 导出为 Markdown、JSON 和可选 harness-specific target
- 本地 SQLite 索引、文件指纹、备份、审计和恢复
- 为后续 Tauri UI 提供稳定 JSON schema

### 4.2 非目标

- 不重新实现 CC Switch 已覆盖的通用配置、provider、skills、agents、hooks、MCP 或完整 session 管理
- 不启动或托管 Claude、DSH、Codex 进程
- 不实现模型调用、provider 路由、任务调度、swarm 或远程同步
- 不自动把 session transcript 全量转成长期 memory
- 不在没有证据时推断某条 memory 一定会被 harness 加载
- 不默认删除或覆盖用户原始 memory
- 不把相似度评分当作事实或安全认证

### 4.3 失败条件

- 把不同 harness 的 memory 规则强行当成相同格式
- 把一个项目中的冲突决定自动合并成一个结论
- 丢失原始来源、时间、作用域或内容 hash
- 让一次清理、合并或迁移无法恢复
- 把敏感信息复制到索引、日志、context pack 或备份元数据
- 把搜索结果误报为 effective memory

## 5. 选择的技术路线

采用 CLI 优先的核心库，再接入 Tauri。第一阶段用 Rust 实现 memory domain、三个 adapter、索引、搜索、计划执行和审计。CLI 输出版本化 JSON，第二阶段 Tauri 复用同一应用服务，不直接读写 harness 文件。

第一阶段采用单个 Rust workspace 或单 crate 模块化实现均可。实现者必须保留以下边界：

```text
chm-model       # memory、source、scope、evidence、plan、audit
chm-adapter     # MemoryAdapter trait 和通用发现能力
chm-claude      # Claude Code memory adapter
chm-dsh         # DeepSeek Harness memory adapter
chm-codex       # Codex memory adapter
chm-index       # SQLite schema、FTS5、fingerprint
chm-ops         # backup、atomic write、restore、audit
chm-app         # scan、search、diagnose、pack、mutate、migrate
chm-cli         # clap commands 和 human/JSON output
```

## 6. Memory 领域模型

### 6.1 Memory item

```rust
struct MemoryItem {
    id: MemoryId,
    harness: HarnessId,
    source: MemorySource,
    scope: MemoryScope,
    project: Option<ProjectRef>,
    kind: MemoryKind,
    title: Option<String>,
    body: String,
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
    tags: Vec<String>,
    status: MemoryStatus,
    parse_status: ParseStatus,
    writable: bool,
    content_hash: String,
}
```

`MemorySource` 保存原始路径、规范化路径、文件内 offset/line、发现方式、规则版本和可读性。`MemoryScope` 至少包括 `Global`、`Project`、`AncestorProject`、`Session`、`Daily`、`Topic`、`Managed` 和 `Unknown`。`MemoryKind` 区分长期记忆、项目记忆、任务记录、session 摘要、daily log、decision、lesson、environment note 和未知类型。

`MemoryStatus` 区分 `Active`、`Candidate`、`Superseded`、`Conflict`、`Stale`、`Archived` 和 `Unresolved`。状态由来源和用户操作产生，不能仅凭文本相似度把一条记忆标记为事实失效。

### 6.2 Evidence 和关联

每条 memory 可以关联项目、文件、任务、commit、session、主题和其他 memory。关联必须带 evidence type、证据值、来源位置和置信状态。初始版本只自动建立可直接从路径、frontmatter、时间、显式 ID 或结构化字段得到的关联。模型推断的关系只能作为候选，不能直接写入 active memory。

```rust
struct MemoryRelation {
    from: MemoryId,
    to: MemoryTarget,
    relation: RelationKind,
    evidence: Evidence,
    confidence: Confidence,
}
```

### 6.3 Effective memory

本项目不把“有效 memory”定义为简单的最后写入项。`EffectiveMemoryView` 对每个项目和主题展示：

- 当前候选 memory
- 来源和作用域
- 更具体或更新的条目
- 已确认的 superseded 关系
- 内容冲突
- 未验证的 harness 加载规则

只有 adapter 有明确规则，或用户明确确认了 superseded 关系时，才显示 `effective`。其余结果显示 `candidate` 或 `unresolved`。

## 7. Adapter 合约

```rust
trait MemoryAdapter {
    fn id(&self) -> HarnessId;
    fn discover(&self, request: MemoryDiscoveryRequest) -> Result<Vec<MemorySource>>;
    fn parse(&self, source: &MemorySource) -> Result<Vec<MemoryItem>>;
    fn explain_scope(&self, item: &MemoryItem) -> ScopeExplanation;
    fn capabilities(&self) -> MemoryCapabilities;
    fn validate_edit(&self, request: &MemoryEditRequest) -> Result<ValidatedEdit>;
    fn export(&self, item: &MemoryId) -> Result<PortableMemory>;
    fn import(&self, memory: &PortableMemory, target: MemoryTarget) -> Result<MigrationCandidate>;
}
```

每个 adapter 必须声明 memory 根目录、文件模式、解析格式、项目归属规则、scope 规则、可写类型、只读类型、迁移支持、规则版本和 unresolved 条件。adapter 不负责启动 harness，也不负责管理非 memory 配置。

### 7.1 Claude Code

首版扫描 Claude Code 已知的 memory 文件和目录，以及与 memory 直接关联的项目路径和 session 摘要元数据。具体目录、文件格式和加载规则必须由当前版本 fixture 验证。解析失败时保留原文件 inventory，并标记 `InventoryOnly`。

### 7.2 Codex

首版扫描 `CODEX_HOME` 和项目范围内的 local memory artifacts、session memory、历史摘要或其他已验证的 memory 产物。`CODEX_HOME` 支持 CLI 参数和环境变量显式指定。AGENTS、skills、hooks、MCP 和完整 session 配置只作为关联来源显示，不进入本项目的 mutation 范围。

### 7.3 DeepSeek Harness

首版扫描 `$DSH_HOME`、`$DSH_AGENTS_HOME` 和项目 memory roots。由于 DSH memory 目录和加载规则可能随版本变化，adapter 必须带规则来源和版本。无法验证的资源只支持 inventory、正文搜索和 context pack 复制，不支持原地编辑、合并或删除。

## 8. CLI 设计

```text
chm memory scan [--harness all|claude|dsh|codex] [--project PATH] [--refresh]
chm memory list [--project PATH] [--kind KIND] [--scope SCOPE] [--status STATUS]
chm memory show MEMORY_ID [--raw]
chm memory search QUERY [--project PATH] [--harness ID] [--kind KIND]
chm memory context --project PATH [--topic TOPIC] [--ids ID,...] [--format md|json]
chm memory diagnose [--project PATH] [--duplicates] [--conflicts] [--stale]
chm memory edit MEMORY_ID [--editor CMD]
chm memory merge SOURCE_ID... [--into TARGET_ID] [--dry-run]
chm memory archive MEMORY_ID [--dry-run]
chm memory restore OPERATION_ID
chm memory migrate MEMORY_ID... --to HARNESS --target SCOPE [--dry-run]
chm memory apply PLAN_ID [--yes]
chm memory undo OPERATION_ID
chm memory audit [--since DATE]
```

默认输出人类可读文本，`--json` 输出带 `schema_version: 1` 的版本化 JSON。`scan`、`list`、`show`、`search` 和 `diagnose` 不修改文件。所有 mutation 先产生计划，`apply` 才执行。`--yes` 只跳过确认，不跳过 hash、备份、冲突和审计检查。

## 9. 搜索、诊断和 context pack

SQLite 保存 memory item、source、relation、项目、状态、hash、解析状态、规则版本和操作记录。SQLite FTS5 负责正文和标题搜索，结构化列负责过滤。搜索返回 memory ID、harness、路径、行号、标题、匹配片段和状态。

诊断只自动标记低风险、可证实的问题：

- 同一来源范围内内容 hash 相同的重复项
- 索引中已不存在原文件的 orphan record
- 明确标记为 superseded 的旧条目
- 文件 hash 变化导致的 stale index
- 同一项目中存在直接文本冲突的 candidate 条目

语义相似但内容不同的条目只进入 review queue。工具不会自动断言它们重复或冲突。

`context` 生成 context pack，包含选定 memory 的正文、来源、更新时间、关系和 unresolved 警告。默认限制条目数和总字节数，优先选择用户显式指定、项目直接相关、状态 active 且 evidence 较强的条目。context pack 是导出产物，不会自动写入 harness。

## 10. 编辑、合并、归档和迁移

每次变更先生成 `OperationPlan`，包含源 hash、目标路径、变更摘要、备份位置、冲突、预期 hash 和可逆步骤。执行前重新读取源文件并检查 hash。执行时创建备份、写临时文件、flush、原子替换、重新读取验证，再写入 audit event。

编辑保留未知 frontmatter 字段和未修改的正文格式。无法可靠解析的格式只允许 raw edit，并要求用户显式确认。Markdown 是首版主要写入格式。

合并必须生成可审阅 diff。默认保留两个原始条目并把合并结果写入新条目或用户指定 target，只有用户明确选择 archive 才归档源条目。合并结果保存 source IDs、合并时间和用户选择，便于追溯。

归档先移动到本地 archive store 或 adapter 认可的 archive 位置，保留原路径、hash 和 restore metadata。只有 adapter 明确支持安全删除时，才暴露删除命令。

迁移分为 export、normalize、map、conflict check、preview、apply 和 verify。首版优先支持 Markdown memory、project notes、decision、lesson 和 environment note。目标已有同名或同 ID 条目时默认停止，不能覆盖。迁移报告列出字段映射、丢失字段、来源、目标 scope、冲突和验证结果。

## 11. 隐私和安全

默认无网络。memory 正文、项目路径、session 内容、凭据和索引不离开本机。敏感信息检测在扫描、索引、context pack、日志和备份元数据阶段运行。命中 API key、密码、私钥或 token 时，正文不进入索引或输出，只显示脱敏摘要和来源位置。

写入只允许在用户选择的 harness memory 根目录和本地 `.chm` 操作目录内进行。检查符号链接、路径穿越、特殊文件、权限错误和 managed/read-only 资源。日志不记录命令行中的 secret 值。

### 11.1 敏感快照与重放

敏感分类发生在首次持久化之前。已标记的敏感源、其备份和包含其正文的合并结果均走加密路径。第 6 节中的 body 表示解析时的内存视图。持久化 canonical 版本、outbox 和审计记录只持有敏感快照引用。FTS、查询缓存、消息队列、日志以及默认 context pack 只接收允许公开的元数据。路径、标题和冲突 diff 同样受分类约束。

```mermaid
flowchart LR
    A["采集敏感版本"] --> B["内存中加密"]
    K["本机用户密钥库"] --> B
    B --> V[("不可变密文快照")]
    V --> E["提交事件或离线 outbox：引用 + 密文 hash"]
    E --> C["重放 canonical 版本和投影状态"]
    C --> R["按策略恢复指定目标"]
    V --> R
    K --> R
```

- **存储与提交。** 建议使用成熟库的认证加密。快照封装记录格式版本、key ID、nonce 和含认证标签的密文，以快照 ID 及版本作为关联数据。事件记录整个封装的 SHA-256；回写比较所需的原文指纹位于加密快照内。先持久化快照，再事务提交事件和消费游标；离线采集先提交本地快照与 outbox，收到中央提交确认后才推进转发游标。崩溃留下的孤立密文可在核对全部引用后回收。[libsodium 认证加密接口](https://doc.libsodium.org/secret-key_cryptography/aead/chacha20-poly1305/xchacha20-poly1305_construction)
- **密钥与恢复。** 建议交由系统用户密钥库保护数据密钥，Windows 可使用用户范围 DPAPI。重放引用和版本只需事件；恢复正文还需对应快照及可解封的密钥。密钥暂时锁定时延后采集或回写，保留重试位置。快照缺失、hash 不符或认证失败时报告受影响版本，保留目标文件。灾难恢复须验证密钥也可恢复；仅复制数据库和密文不足以保证换机恢复。[Microsoft DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata)
- **投影。** 默认导出脱敏视图。向需要明文的 harness 恢复敏感正文须经目标范围策略明确允许，并对当前目标版本执行回写校验。该操作生成的 harness 文件受目标端自身的存储和访问权限约束。生成备份和撤销记录时复用加密快照。
- **验收。** 用合成敏感标记覆盖采集、离线重放、冲突、合并和撤销。检查 SQLite/WAL、FTS、outbox、日志、缓存和默认导出中均无该标记明文；在密钥锁定、密文损坏和提交中断处注入故障，再验证目标文件及重试游标。解锁后对授权恢复结果做逐字节比对。

## 12. Tauri 第二阶段

Tauri 复用核心应用服务，提供 memory inventory、项目/主题视图、全文搜索、effective memory view、duplicate/conflict review、Markdown diff、context pack 预览、migration plan、operation history 和 undo。UI 不直接实现 adapter 规则，也不直接修改文件。

## 13. 后续 runtime orchestration 扩展点

运行时编排继续保持独立阶段。未来可以引用本项目生成的 context pack 和 memory IDs，并记录 task、session、event 与使用过的 memory snapshot。它不应把进程启动逻辑塞入 memory adapter，也不应修改 memory 的审计和恢复语义。

## 14. 验证策略

- 为三个 harness 建立最小、正常、重复、冲突、过期、损坏、managed/read-only 和符号链接 fixtures。
- 验证目录发现、scope、parser、来源行号、hash 变化、FTS5 查询、关系建立和 unresolved fallback。
- 验证 edit、merge、archive、restore、migrate、apply、undo 的原子性、备份、审计和中断恢复。
- 验证敏感信息不会进入索引、日志、context pack 或备份元数据。
- 在临时 HOME、`CODEX_HOME` 和 DSH 根目录中进行 CLI 端到端测试。
- 验证 `schema_version: 1` JSON 输出可被未来 Tauri 读取。

## 15. 分阶段交付

### Phase 0：memory 规则勘探

确定三个 harness 当前版本的 memory 根目录、文件格式、项目关联和可写范围，建立规则来源和 fixtures。未知规则保持 inventory-only。

### Phase 1：扫描、索引和搜索

实现统一模型、三个 adapter 的 discovery/parse、SQLite schema、FTS5、hash、`scan/list/show/search` 和敏感信息处理。

### Phase 2：诊断和 context pack

实现项目/主题聚合、duplicate/conflict/stale 诊断、effective memory view 和 Markdown/JSON context pack。

### Phase 3：安全变更

实现 edit、merge、archive、restore、migration plan/apply、备份、审计和 undo。首版优先支持 Markdown 和已验证的 memory 类型。

### Phase 4：Tauri UI

复用 CLI 核心，提供 memory 专用的 inventory、搜索、diff、context pack、diagnose、migration 和操作历史界面。

### Phase 5：runtime orchestration 研究

根据真实 memory 使用记录定义 session、task、event 和 connector，再单独形成设计和审批。

## 16. 实现时的默认决定

- 未指定 harness 版本时，扫描当前安装的目录并记录检测到的版本和规则来源。
- 无法证明加载规则的 memory 只提供 inventory、search 和 context pack copy。
- DSH 在规则验证前默认只读。
- 无既有 JSON 消费者时使用 `schema_version: 1`，后续采用向后兼容字段增加。
- 只把 Markdown 和已验证的纯文本 memory 作为首版可写格式。

## 17. 已确认的合并语义

`chm memory merge SOURCE_ID...` 允许省略 `--into`。省略时，工具创建新的合并 memory，保留所有源条目，并在新条目中记录 `source_ids`、合并时间、合并策略和审计证据。源条目不会因为合并自动归档或删除。

显式提供 `--into TARGET_ID` 时，工具只修改指定目标。执行前必须展示 diff，写入前校验目标 hash，并在审计记录中保存源条目、目标条目、旧内容 hash、新内容 hash 和用户确认信息。

## 18. 可复用的外部 memory 项目

外部项目适合作为 adapter 参考、算法参考或可选 backend。第一版不直接把它们作为强制运行时依赖，因为它们大多会引入服务、LLM、embedding 模型、远程 API 或 harness-specific 写入语义。

| 项目 | 可复用内容 | 集成判断 |
| --- | --- | --- |
| [dsh-mneme](https://github.com/slow-stack/mneme) | 文件化 memory、来源 provenance、idle consolidation、dream receipt、scope 隔离、关键词 fallback、可选本地 embedding、质量过滤和语义去重 | 最值得参考的 DSH memory 语义。优先复用数据模型思想、provenance、consolidation receipt 和 fail-safe keyword fallback，不直接嵌入其插件运行时 |
| [dsh-plugin-memory](https://github.com/NattoCB/dsh-plugin-memory) | 五层 memory、global/project roots、index + topic files、daily log、relevance injection、profile rotation、截断预算、LLM auto-extraction | 适合作为 DSH adapter fixture 和 memory 分类参考。不要让 manager 依赖其 injection hook，manager 只读取和安全维护文件 |
| [Hindsight](https://github.com/hindsightai/hindsight) | retain/recall/reflect、memory banks、observations、mental models、decision models、证据支持的长期记忆和 consolidation | 适合后续可选 semantic backend 或 context-pack ranking 研究。它依赖服务、数据库和 LLM 配置，不适合作为第一版本地核心依赖 |
| [Mem0](https://github.com/mem0ai/mem0) | ADD-only 写入思路、hybrid retrieval、BM25 + semantic + entity signals、temporal reasoning、linked memories | 适合参考检索评分、时间字段和实体链接。首版先用 SQLite FTS5 和显式 provenance，不直接引入 Mem0 的 SDK 或云服务 |
| [Letta](https://github.com/letta-ai/letta) | stateful agent、分层 memory 和 archival memory 的运行时模型 | 与本项目的本地文件管理目标相邻，但偏完整 agent runtime。适合作为未来 runtime orchestration 参考，不作为第一阶段依赖 |
| [codex-honcho](https://github.com/plastic-labs/codex-honcho) | Codex hooks 保存会话、workspace/peer/session scope、历史导入、MCP recall | 可作为 Codex session-memory adapter 的参考，尤其是 session scope 和历史导入。其远程 Honcho 服务、凭据和 hooks 不属于本项目第一阶段 |
| [Project Memory Manager](https://github.com/AtLanTiJ/project-memory-manager) | Markdown + SQLite、任务生命周期、FTS、周度总结、原子写入、恢复和敏感信息拒写 | 可直接参考本地 persistence 和任务记录设计。实现时仍需适配三个 harness 的原始文件格式 |

### 18.1 推荐复用顺序

1. 先实现本地 Markdown/SQLite 核心，采用 `Project Memory Manager` 的原子写入、恢复和敏感信息拒写思路。
2. 用 `dsh-mneme` 和 `dsh-plugin-memory` 建立 DSH fixtures、scope、topic/index、daily log 和 provenance 适配。
3. 把 `Mem0` 的 hybrid retrieval、temporal reasoning 和 entity linking 作为可插拔实验，不阻塞关键词搜索和 FTS5。
4. 把 `Hindsight` 的 observations、mental models、reflect 和 evidence receipt 作为 Phase 2 之后的 consolidation 设计输入。
5. 把 `codex-honcho` 的 session/workspace scope 作为 Codex adapter 的可选来源，不默认连接远程服务。
6. 把 Letta 留在 runtime orchestration 研究阶段。

外部项目的 benchmark、云服务能力和 harness hook 行为不自动成为本项目的已验证事实。接入任何 backend 前必须增加本地 fixture、隐私边界、离线行为和可恢复写入测试。

## 19. 中央 canonical store 和 harness projections

项目采用 **central canonical store + harness-local projections**。

- Canonical store 是长期状态的权威来源，保存 memory 内容、版本、来源、关系、冲突、策略结果和审计事件。
- Harness-local projection 是为 Claude Code、DSH 或 Codex 生成的本地 memory 视图，遵循目标 harness 的文件格式和 scope 规则。
- Source memory 是 harness 或 plugin 实际写出的本地内容。它会被监听、导入并保存为 source snapshot，不会直接覆盖 canonical state。

projection 可以被删除、重建或延迟更新。中央系统停止运行时，各 harness 仍然可以读取自己的 projection 继续工作。中央系统恢复后通过 reconciliation 处理本地变更。

## 20. 更新后的 Mermaid 架构

```mermaid
flowchart TB
    User[Developer]

    subgraph Harnesses[Distributed Harness Memory Systems]
        Claude[Claude Code]
        DSH[DeepSeek Harness]
        Codex[Codex CLI]
        Plugins[Harness Memory Plugins]
    end

    subgraph Ingress[Local Ingress]
        FSWatch[Filesystem Watchers]
        HookIngress[Hook and Plugin Event Ingress]
        Importer[Source Importer]
        Dedup[Event Idempotency Check]
    end

    subgraph Middleware[Middleware and Performance Layer]
        ReadCache[Read Cache]
        QueryCache[Context and Search Cache]
        WorkQueue[Local Reconciliation Queue]
        Backpressure[Backpressure and Retry Policy]
    end

    subgraph ControlPlane[Central Memory Control Plane]
        EventLog[(Append-only Event Log)]
        Canonical[(Canonical Memory Store)]
        Relation[(Provenance and Relation Store)]
        Index[(SQLite FTS5 Index)]
        Conflict[Conflict Resolver]
        Policy[Scope and Update Policy]
        Consolidator[Consolidation Worker]
        Context[Context Pack Builder]
        Planner[Projection Planner]
    end

    subgraph Operations[Controlled Operations]
        Review[Human Review Queue]
        Plan[Operation Plan]
        Backup[Backup and Restore]
        Audit[Audit Trail]
    end

    subgraph Projections[Harness Local Projections]
        ClaudeProjection[Claude Projection]
        DSHProjection[DSH Projection]
        CodexProjection[Codex Projection]
    end

    User --> Context
    User --> Review
    User --> Policy

    Claude --> FSWatch
    DSH --> FSWatch
    Codex --> FSWatch
    Plugins --> HookIngress

    FSWatch --> Importer
    HookIngress --> Importer
    Importer --> Dedup
    Dedup --> WorkQueue
    WorkQueue --> EventLog

    EventLog --> Canonical
    EventLog --> Relation
    Canonical --> Index
    Relation --> Index

    ReadCache --> Canonical
    QueryCache --> Index
    Context --> QueryCache
    Context --> Canonical
    Context --> Relation

    WorkQueue --> Conflict
    Conflict --> Policy
    Conflict --> Review
    Conflict --> Consolidator
    Consolidator --> Canonical
    Consolidator --> Relation

    Policy --> Planner
    Planner --> Plan
    Plan --> Backup
    Plan --> Audit
    Plan --> ClaudeProjection
    Plan --> DSHProjection
    Plan --> CodexProjection

    ClaudeProjection --> Claude
    DSHProjection --> DSH
    CodexProjection --> Codex

    FSWatch --> Backpressure
    Backpressure --> WorkQueue
```

Middleware 只优化读取、排队、重试和并发，不拥有长期 memory 状态。Canonical store、event log、backup 和 audit 必须在 middleware 失效时仍然可以恢复完整状态。

## 21. Event sourcing 设计

每一次 memory 变化都先形成不可变事件。事件日志是 canonical store 的恢复依据，canonical tables 和索引是由事件重放或事务更新得到的物化视图。

```rust
struct MemoryEvent {
    event_id: EventId,
    aggregate_id: MemoryId,
    aggregate_version: u64,
    event_type: MemoryEventType,
    source: EventSource,
    observed_at: DateTime<Utc>,
    source_path: Option<PathBuf>,
    source_hash: Option<String>,
    payload: EventPayload, // 敏感内容变体仅含 blob_ref 和 ciphertext_hash
    causation_id: Option<EventId>,
    correlation_id: Option<CorrelationId>,
}
```

首版事件类型包括：

- `SourceDiscovered`
- `SourceSnapshotCaptured`
- `MemoryImported`
- `MemoryEdited`
- `MemoryMerged`
- `MemoryArchived`
- `MemoryRestored`
- `MemorySuperseded`
- `ConflictDetected`
- `ConflictResolved`
- `ProjectionPlanned`
- `ProjectionApplied`
- `ProjectionRejected`
- `ProjectionObserved`
- `ReconciliationFailed`

事件写入要求：

1. 使用 `event_id` 做幂等去重。
2. 使用 `aggregate_version` 检查并发写入。
3. 先持久化事件，再更新 canonical 物化表和 FTS 索引。
4. 敏感正文的事件载荷仅保存不透明引用与密文 hash。来源路径、原文指纹、标题和 diff 如需保留，放入加密快照。事件信封照常保存事件 ID、版本和因果关系；敏感事件的可选 source_path 与 source_hash 留空。
5. 事件追加成功后才能确认导入或 mutation 成功。
6. index、cache 和 projection 都可以从事件日志重建。

本地第一版使用 SQLite WAL、事件表和事务实现 event sourcing。未来需要多进程、多机器或远程协作时，可以把事件发布到外部 broker，但 broker 不能替代 durable event log。

## 22. 冲突解决

冲突解决分为自动解决、提出候选和人工确认三种结果。

### 自动解决条件

只有满足以下条件之一时才允许自动解决：

- 相同 aggregate、相同 scope、相同内容 hash 的重复 source
- projection 应用后重新读取的内容与预期 hash 完全一致
- 已存在用户明确确认的 supersedes 关系
- 同一事件重放产生完全相同的结果

### 候选解决条件

以下情况生成 review item，不直接覆盖：

- 两个来源内容不同但标题、topic 或项目相同
- 一个 projection 被外部 harness 或 plugin 修改
- canonical version 与 source version 同时增长
- 同一 memory 在不同 harness 中拥有不同 scope
- 语义相似但无法证明是重复项

### 冲突记录

```rust
struct MemoryConflict {
    conflict_id: ConflictId,
    memory_ids: Vec<MemoryId>,
    source_snapshots: Vec<SnapshotId>,
    conflict_kind: ConflictKind,
    detected_at: DateTime<Utc>,
    resolution: ConflictResolution,
    resolver: ResolutionActor,
    evidence: Vec<Evidence>,
}
```

冲突解决结果必须追加 `ConflictResolved` 事件。原始 source snapshot、canonical 版本和 projection 版本都保留，不能通过合并操作抹掉历史。

## 23. Projection 回写协议

projection writer 不直接把 canonical 内容写入 harness。它执行一个带版本和 hash 的协议。

```mermaid
sequenceDiagram
    participant C as Canonical Store
    participant P as Projection Planner
    participant W as Projection Writer
    participant H as Harness Files
    participant O as Observer
    participant E as Event Log

    C->>P: Select canonical version and target scope
    P->>P: Build projection and expected hash
    P->>W: Send projection plan
    W->>H: Read current target and current hash
    W->>W: Compare expected base hash
    alt Base hash matches
        W->>H: Backup and atomic write
        W->>E: Append ProjectionApplied
        H-->>O: File change observed
        O->>E: Append ProjectionObserved with resulting hash
    else Base hash changed
        W->>E: Append ProjectionRejected
        E->>C: Create conflict review item
    end
```

`ProjectionPlan` 至少包含 canonical memory ID、canonical version、target harness、target path、target scope、base hash、expected hash、rendered content hash、backup ID 和 correlation ID。

回写规则如下：

- 写入前必须读取目标文件并验证 `base_hash`。
- 写入使用临时文件、flush 和原子替换。
- 写入后必须重新读取并验证 `expected_hash`。
- observer 观察到的 hash 不符合预期时，生成 `ProjectionRejected` 或 `ReconciliationFailed`。
- 目标文件由用户或插件在计划生成后修改时，禁止覆盖并进入冲突队列。
- projection 写入失败不回滚 canonical event。系统通过重试或人工处理重新生成 projection。
- 每个 projection writer 必须声明目标 harness 是否支持原子写入、frontmatter 保留和未知字段保留。

## 24. 离线和恢复流程

离线状态下，每个 harness 可以继续读取和更新自己的本地 memory。watcher 或 hook 不能连接中央系统时，把 source snapshot 和待提交 event 写入本地 durable outbox。

```mermaid
stateDiagram-v2
    [*] --> Online
    Online --> Offline: Control plane unavailable
    Offline --> OfflineQueueing: Local memory changes
    OfflineQueueing --> OfflineQueueing: Append source snapshot and event
    Offline --> Reconnecting: Control plane available
    Reconnecting --> Importing: Upload outbox in event order
    Importing --> Reconciling: Rebuild canonical candidates
    Reconciling --> ConflictReview: Conflicts found
    Reconciling --> ProjectionPlanning: No unresolved conflicts
    ConflictReview --> ProjectionPlanning: User resolves conflict
    ProjectionPlanning --> ProjectionApplying: Target base hash matches
    ProjectionPlanning --> ConflictReview: Target changed
    ProjectionApplying --> Verify: Observer reads target
    Verify --> Online: Hash verified
    Verify --> ConflictReview: Hash mismatch
```

恢复必须满足以下条件：

1. outbox 事件按 `observed_at`、sequence 和 dependency 顺序提交。
2. event ID 幂等，重复提交不会产生重复 memory。
3. canonical store 先接收 source snapshot，再执行 conflict resolution。
4. projection 只在 canonical version 明确且 target base hash 匹配时回写。
5. 保留采集器已持久化的全部离线版本。停机、密钥锁定或文件通知合并造成观察缺口时，恢复后重扫当前快照并标记缺口；中间版本仅在上游提供历史时可补录。
6. 中断恢复从 outbox、event log 和 backup metadata 继续，不依赖进程内存。
7. 恢复完成后生成 reconciliation report，列出导入、合并、冲突、重试和未回写项。

## 25. Middleware、缓存和消息系统

### 25.1 本地第一版

第一版优先使用 SQLite WAL 作为 durable event log、canonical store、outbox 和索引的本地实现。应用内使用 bounded worker queue 处理 filesystem events、reconciliation 和 projection retry。这样可以保持单机离线运行，不引入常驻服务和额外部署成本。

缓存分为两类：

- `ReadCache` 缓存按 memory ID 和 canonical version 定位的解析结果。
- `QueryCache` 缓存按 query、scope、filter、index version 和 policy version 计算的搜索或 context pack 结果。

所有 cache key 必须包含 canonical version 或 index version。任何新 event、policy change 或 projection conflict 都会使相关缓存失效。缓存丢失只能造成重新计算，不能造成状态丢失。

### 25.2 Redis

Redis 适合以下部署形态：

- 多进程 desktop service 共享短期 query cache
- 多个 worker 共享 reconciliation lease
- context pack 生成较慢时的短期结果缓存
- 未来远程 control plane 的 rate limit 和分布式锁

Redis 不适合作为 canonical memory 或唯一 event log。Redis 断电、过期或清空后，系统必须从 durable event log 和 source snapshots 恢复。第一版不强制依赖 Redis，只提供 cache/lease 接口。

### 25.3 RabbitMQ

RabbitMQ 适合未来存在多个独立 connector、远程 worker 或跨机器 projection writer 时的事件分发。它可以提供 routing key、ack、retry queue 和 dead-letter queue。

RabbitMQ 不能作为唯一事实来源。事件必须先写入 canonical durable event log，再发布 broker message，或使用 outbox relay 保证事件日志和消息发布的一致性。对于单机 CLI，RabbitMQ 会增加部署和故障面，第一版不引入。

### 25.4 未来可替换接口

```rust
trait EventStore {
    fn append(&self, event: MemoryEvent) -> Result<AppendResult>;
    fn read_from(&self, cursor: EventCursor) -> Result<Vec<MemoryEvent>>;
}

trait EventBus {
    fn publish(&self, event: MemoryEvent) -> Result<()>;
}

trait Cache {
    fn get(&self, key: &CacheKey) -> Result<Option<CacheValue>>;
    fn put(&self, key: CacheKey, value: CacheValue, ttl: Duration) -> Result<()>;
    fn invalidate(&self, key: &CacheKey) -> Result<()>;
}
```

SQLite 实现 `EventStore`，应用内 bounded queue 实现本地 `EventBus`，内存或 SQLite cache 实现 `Cache`。未来可以增加 Redis cache、Redis lease 和 RabbitMQ event bus，而不改变 canonical memory、event schema、projection protocol 或 recovery semantics。

## 26. 更新后的阶段交付

### Phase 0：规则和反馈入口

确认三个 harness 的 memory roots、文件格式、watcher 边界、插件事件入口和可写范围。建立 source snapshot、outbox、projection 和冲突 fixtures。

### Phase 1：本地 event-sourced core

实现 SQLite event log、canonical store、source importer、outbox、FTS5、memory adapter、idempotency 和基础 search。

### Phase 2：reconciliation 和 conflict review

实现重复、冲突、supersession、offline replay、review queue、context pack 和 reconciliation report。

### Phase 3：projection protocol

实现 projection planner、hash guarded writer、backup、atomic write、observer、retry、undo 和 audit。

### Phase 4：middleware adapters

先实现内存 cache、bounded queue 和 outbox relay。Redis 作为可选 cache/lease backend，RabbitMQ 作为未来可选 event bus，不进入默认安装。

### Phase 5：Tauri UI 和 runtime orchestration

Tauri 展示 canonical state、source/projection 差异、冲突队列、reconciliation 状态和 context pack。runtime orchestration 另行设计，只引用已验证的 memory snapshot 和 event API。
