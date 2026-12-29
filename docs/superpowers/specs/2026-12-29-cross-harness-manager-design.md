# Cross-Harness Manager 设计文档

## 1. 意图

Cross-Harness Manager 是一个本地优先的 CLI 工具，用来统一查看和维护 Claude Code、DeepSeek Harness（DSH）和 Codex CLI 的本地配置、记忆、skills、agents、hooks、MCP 配置、会话元数据以及项目级指令。

用户可以从一个入口回答以下问题：

- 当前机器上安装了哪些 harness 资源
- 某个项目的一次 harness 会加载哪些文件
- 哪个文件覆盖了另一个文件，以及依据是什么
- 哪些记忆、skills 或配置重复、过期、冲突或占用过多上下文
- 如何编辑、清理、备份、恢复或把可移植资源迁移到另一个 harness

第一阶段只管理本地文件和本地索引。运行时编排、进程托管、模型路由、任务调度和多 agent 协作属于后续阶段。

## 2. 用户和成功标准

主要用户是同时使用 Claude Code、DSH 和 Codex CLI 的开发者。用户不需要记住每个工具的隐藏目录、配置格式和优先级规则。

第一阶段达到以下标准时可视为可用：

1. 能在 Windows、macOS 和 Linux 识别三个 harness 的用户级目录和指定项目目录。
2. 每个发现的文件都带有 harness、类别、作用域、路径、可读性、可写性和解析状态。
3. 对已验证的 harness 规则，能够解释 effective context 的来源、优先级、覆盖关系和未确定项。
4. 所有写操作默认创建备份、生成审计记录，并支持撤销上一次操作。
5. 搜索可以覆盖文件正文、标题、资源名称、路径、项目和日期，并返回来源位置。
6. 迁移先生成预览和冲突报告，默认不覆盖目标文件。
7. 解析失败、未知优先级和不支持的写入语义会被明确标记，不能伪装成已解析结果。
8. 核心功能可以在无图形界面、无网络和无外部数据库服务的环境运行。

## 3. 范围

### 3.1 目标

- CLI 优先的可测试核心库
- Claude Code、DSH、Codex 三个独立 adapter
- 统一 inventory 数据模型
- 项目范围和用户范围的 effective context 解释
- Markdown、JSON、JSONC、TOML、YAML 等已声明格式的安全读写
- 全文搜索和结构化过滤
- 编辑、重复项清理、移动、迁移、备份、恢复和审计
- 本地 SQLite 索引和文件指纹
- 为 Tauri UI 提供稳定的 JSON 输出和库 API
- 为未来 runtime orchestration 预留 session、task、event 和 provider 边界

### 3.2 非目标

- 第一阶段不启动或托管 Claude、DSH、Codex 进程
- 不实现模型调用、provider 路由、agent swarm 或远程协作
- 不把三个 harness 强行转换成一个完全相同的配置模型
- 不上传文件、提示词、记忆正文、路径或凭据
- 不在没有明确 adapter 规则时自动重写配置
- 不把 heuristic hygiene score 当成安全认证或 harness 官方状态

### 3.3 失败条件

- 为了统一界面而丢失 harness 原有的作用域和优先级语义
- 自动清理导致用户文件无法恢复
- 把磁盘上存在的文件误报为运行中的 harness 一定会加载
- 将解析失败静默降级为错误的 effective context
- 默认读取或写入密钥、令牌、私钥、密码和其他敏感内容
- 在没有用户确认的情况下覆盖目标配置或合并冲突文件

## 4. 已考虑的方案

### 方案 A：Rust + Tauri 桌面应用优先

扫描、解析和写入直接集成在 Tauri 应用中。它能较早提供完整 UI，但会把 harness 语义验证、文件操作和界面开发耦合在一起，CLI 自动化和回归测试也较弱。

### 方案 B：本地服务 + 浏览器 dashboard

后端提供本地 HTTP API，浏览器显示管理界面。它便于快速迭代 UI，但增加本地服务生命周期、端口和浏览器连接处理，桌面集成也更复杂。

### 方案 C：CLI 优先的核心库，再接入 Tauri

先实现 Rust 核心库和 CLI，使用 adapter 处理每个 harness 的实际规则。CLI 输出稳定的 JSON schema，Tauri 之后复用同一核心库。这个方案先验证语义和文件安全性，适合当前目标，也为后续运行时层保留清晰边界。

**选择方案 C。** Tauri 是第二阶段的调用方，而不是第一阶段的领域逻辑持有者。

## 5. 总体架构

```text
┌─────────────────────────────────────────────┐
│ CLI: scan / context / search / edit / ...    │
└──────────────────────┬──────────────────────┘
                       │ Application services
┌──────────────────────▼──────────────────────┐
│ Inventory · Context · Search · Mutation      │
│ Migration · Backup · Audit                   │
└──────────────┬──────────────────────────────┘
               │ Adapter trait
┌──────────────▼──────────────────────────────┐
│ Claude Code adapter                         │
│ DeepSeek Harness adapter                    │
│ Codex adapter                               │
└──────────────┬──────────────────────────────┘
               │ filesystem / parser
┌──────────────▼──────────────────────────────┐
│ Local files · SQLite index · backup store    │
└─────────────────────────────────────────────┘

Future:
Runtime orchestration layer → session/task/event APIs → adapters
``` 

推荐使用 Rust stable、`clap`、`serde`、`serde_json`、`toml`、`rusqlite` 或项目认可的 SQLite 封装、`tantivy` 或 SQLite FTS5、`similar`、`ignore` 和 `thiserror`。依赖选择必须先检查项目已有依赖，第一阶段避免引入向量数据库和网络服务。

核心 crate 建议拆分为：

```text
crates/
├── chm-model/       # 稳定领域模型、枚举和 JSON schema
├── chm-adapter/     # HarnessAdapter trait 和通用发现能力
├── chm-claude/      # Claude Code 适配器
├── chm-dsh/         # DeepSeek Harness 适配器
├── chm-codex/       # Codex 适配器
├── chm-index/       # SQLite schema、指纹和全文索引
├── chm-ops/         # 备份、原子写入、恢复、审计、迁移
├── chm-app/         # 应用服务和用例编排
└── chm-cli/         # CLI entry point 和 human/JSON 输出
```

如果早期规模不足以支持 workspace，也可以先使用单 crate 加模块目录。领域边界必须保留，避免 UI 或 CLI 直接访问 harness 文件。

## 6. 统一领域模型

### 6.1 Harness 和 scope

```rust
enum HarnessId { ClaudeCode, DeepSeekHarness, Codex }
enum Scope { Global, Project, AncestorProject, Plugin, Managed, Unknown }
enum ResourceKind {
    Instruction, Memory, Skill, Agent, Hook, McpServer,
    Command, Profile, Settings, Session, History, Snapshot, Other
}
```

`ResourceRecord` 至少包含：

- 稳定 ID，由 harness、规范化路径、类别和资源名称计算
- harness ID
- 资源类别和名称
- 原始路径和规范化路径
- scope、所属项目、祖先项目链
- 解析状态和写入能力
- 内容 hash、文件大小、修改时间
- 可读正文是否被安全策略截断或拒绝
- 发现证据和适用规则版本

`ParseStatus` 必须区分 `Parsed`、`InventoryOnly`、`Unsupported`、`Unreadable`、`Invalid` 和 `ManagedReadOnly`。

### 6.2 Effective context

```rust
struct EffectiveContext {
    project_root: PathBuf,
    harness: HarnessId,
    entries: Vec<ContextEntry>,
    unresolved_rules: Vec<UnresolvedRule>,
    generated_at: DateTime<Utc>,
}
```

每个 `ContextEntry` 记录资源、来源、作用域、加载原因、优先级证据、是否生效、被谁覆盖、冲突详情和置信状态。计算器只应用 adapter 声明的规则。规则未知时输出 inventory-only 结果和原因，不猜测优先级。

effective context 的结果必须区分三种状态：

- `Effective` 表示 adapter 有足够规则和证据判断生效状态
- `Candidate` 表示发现了可能相关的资源，但缺少决定性规则
- `Shadowed` 表示由已验证规则确认被更高优先级资源覆盖

### 6.3 Portable resource

迁移只面向声明为 portable 的资源类型，初始优先支持 Markdown skills、Markdown memory、纯文本 instructions 和不含 harness 专属字段的 agent 文档。每个 adapter 声明导出器和导入器，输出 `MigrationPlan`，而不是直接写目标文件。

## 7. Adapter 合约

```rust
trait HarnessAdapter {
    fn id(&self) -> HarnessId;
    fn discover(&self, request: DiscoveryRequest) -> Result<Vec<ResourceRecord>>;
    fn explain_context(&self, request: ContextRequest) -> Result<EffectiveContext>;
    fn read(&self, resource: &ResourceId) -> Result<ResourceContent>;
    fn capabilities(&self) -> AdapterCapabilities;
    fn validate_edit(&self, edit: &EditRequest) -> Result<ValidatedEdit>;
    fn export(&self, resource: &ResourceId) -> Result<PortableArtifact>;
    fn import(&self, artifact: &PortableArtifact, target: TargetScope) -> Result<MigrationCandidate>;
}
```

Adapter 必须自行声明：

- 发现的根目录和文件模式
- 作用域计算方式
- 同名资源的覆盖和合并规则
- 哪些类别只读
- 哪些格式支持结构化编辑
- 哪些资源可迁移
- 需要的版本或实验性规则
- 无法确认时应返回的解释

### 7.1 Claude Code adapter

初始扫描目标包括用户和项目级 `CLAUDE.md`、`.claude/` 下的 settings、agents、skills、commands、hooks、MCP 配置、memory、sessions 和相关元数据。adapter 必须分别建模指令继承、MCP scope、agent shadowing、skills 来源和 settings 合并，不能把所有文件视为同一种覆盖链。

### 7.2 Codex adapter

初始扫描目标包括 `CODEX_HOME` 下的配置、AGENTS 指令、项目级和祖先级 AGENTS 文件、custom agents、profiles、skills、hooks、MCP 配置、sessions、history、shell snapshots 和 local memory artifacts。`CODEX_HOME` 必须可由 CLI 参数和环境变量显式指定，扫描结果显示实际使用的根目录。

### 7.3 DeepSeek Harness adapter

以官方 DSH 目录约定为来源，扫描 `$DSH_HOME`、`$DSH_AGENTS_HOME`、用户和项目 skill roots、profiles、layered entry files 和 global settings。对于尚未验证优先级的类别只提供 inventory 和正文搜索，不能生成 effective 结论。适配器规则必须带版本或来源标识，便于后续更新。

## 8. CLI 设计

命令保持脚本友好，默认输出人类可读文本，`--json` 输出版本化 JSON。

```text
chm scan [--harness all|claude|dsh|codex] [--project PATH] [--refresh]
chm context --harness ID --project PATH [--json]
chm list [--kind KIND] [--scope SCOPE] [--project PATH]
chm show RESOURCE_ID [--raw]
chm search QUERY [--harness ID] [--kind KIND] [--project PATH]
chm edit RESOURCE_ID [--editor CMD] [--structured]
chm clean duplicates [--dry-run] [--exact-only]
chm move RESOURCE_ID --scope TARGET [--dry-run]
chm migrate RESOURCE_ID --to HARNESS --target SCOPE [--dry-run]
chm apply PLAN_ID [--yes]
chm undo OPERATION_ID
chm backup list
chm audit [--since DATE]
chm doctor [--project PATH]
```

所有写入型命令默认是 dry-run 或交互确认。`apply` 执行已显示的计划，写入前检查源文件 hash 没有变化。`--yes` 只跳过交互确认，不跳过备份、冲突检查和审计。

## 9. 文件操作和审计

每次变更都生成 `OperationPlan`，包括源 hash、目标路径、预期新 hash、操作类型、备份位置、风险说明和冲突列表。执行流程是：重新读取并校验源文件、创建备份、写入临时文件、flush 并原子替换、重新读取验证 hash、写入审计事件。

备份和撤销存放在用户数据目录下的 `.chm/operations/`，不写入项目仓库。审计记录至少包含时间、命令、harness、资源 ID、路径、前后 hash、结果和错误。恢复通过反向计划完成，不能依赖撤销时文件内容仍未被其他程序修改。

Markdown 编辑以完整文本为基本单位。JSON、JSONC、TOML 和 YAML 在存在可靠 parser 时提供结构化编辑，否则降级到文本编辑并标记格式风险。未知字段必须保留，格式化变化要在 diff 中显示。

## 10. 搜索和索引

SQLite 保存资源元数据、路径、hash、scope、项目关系、解析状态、操作记录和 schema 版本。正文搜索使用 SQLite FTS5 或等价的本地索引，索引内容可按资源类别关闭。搜索结果返回文件、行号、匹配片段和资源状态。

敏感信息检测在索引和写入前执行。检测到 API key、密码、私钥或令牌时，默认不把匹配正文写入索引，终端输出只显示脱敏摘要。用户可以删除索引并从文件重新生成。SQLite 数据库属于运行状态，不建议提交到项目仓库。

## 11. 清理和迁移

### 清理

首版只自动建议以下低风险操作：

- 同一 harness、同一 scope、同一类别、同名且内容 hash 完全相同的重复资源
- 已确认的孤立索引记录
- 用户明确选择的单个资源归档或删除

重复清理必须先显示保留项和待归档项，归档优先于删除，并提供 undo。近似相似但内容不同的资源只能报告，不能自动合并。

### 迁移

迁移流程分为发现、规范化、映射、冲突检测、预览、执行和验证。冲突类型包括目标已有同名资源、scope 不兼容、格式不兼容、harness 专属字段、未知优先级和 managed/read-only 目标。默认策略是生成新名称或停止等待用户选择，不能覆盖目标。

迁移报告要列出源资源、目标资源、丢失字段、转换规则、冲突和验证结果。迁移完成后通过目标 adapter 重新扫描并检查 hash、解析状态和 scope。

## 12. Tauri 第二阶段接口

Tauri 只调用 `chm-app` 的应用服务或 JSON command API，不直接读取 harness 目录。初始页面包括：

- Harness 和项目选择器
- inventory 列表和过滤器
- effective context 解释树
- 资源详情和 diff 编辑器
- 搜索结果
- duplicate、migration 和 doctor 计划预览
- 操作历史和 undo

UI 必须展示 `Effective`、`Candidate`、`Shadowed`、`Inventory only` 等状态，并显示证据路径和规则来源。任何 mutation 复用 CLI 的 `OperationPlan`，确保桌面和终端行为一致。

## 13. 后续 runtime orchestration 扩展点

第一阶段不实现运行时编排，但领域模型预留以下稳定边界：

- `HarnessAdapter` 后续可增加 capability 查询和 session connector，不把进程启动逻辑放入 scanner
- `SessionRecord` 记录 harness、项目、启动参数、时间和可验证的加载证据
- `TaskRecord` 记录任务状态、引用的 context snapshot 和产生的 operation IDs
- `EventRecord` 支持结构化日志、审计和未来 observability
- 运行时层通过独立 crate 或进程依赖 `chm-model` 和 `chm-app`，不修改文件操作语义

后续增加 runtime orchestration 前，必须先定义进程权限、取消、超时、日志脱敏和 session 证据模型。

## 14. 隐私和安全边界

工具默认完全本地运行，不需要网络。路径、配置正文、记忆正文、session 内容和凭据不上传。对符号链接、路径穿越、特殊文件和 managed 配置采用显式检查。写入只允许在用户明确选择的根目录内进行。

敏感信息规则既用于输出，也用于索引和备份元数据。备份文件本身必须保留原始权限策略，Windows 和 Unix 的权限行为需要分别测试。日志不能记录命令行中传入的 secret 值。

## 15. 验证策略

### 单元测试

- 每个 adapter 的发现、scope、解析状态和规则解释
- 同名覆盖、合并和祖先项目继承
- JSONC、TOML、YAML 和 Markdown 的保留字段行为
- hash 变化检测、原子替换和恢复
- 迁移字段映射和冲突分类
- 敏感信息检测和脱敏

### Fixture 测试

为三个 harness 建立最小、正常、冲突、损坏、符号链接和 managed/read-only fixture。fixture 应包含 Windows、Unix 风格路径以及不同项目层级。每次规则变更都要更新 fixture 和规则来源。

### CLI 回归测试

验证人类输出、`--json` schema、退出码、dry-run、不变文件、源 hash 变化拒绝和中断恢复。JSON schema 需要版本字段，保证 Tauri 可以检测兼容性。

### 端到端验收

在临时 HOME、CODEX_HOME 和 DSH 根目录中运行扫描、context、search、edit、clean、migrate、apply、undo 全流程。验收关注文件内容、权限、备份、审计和二次扫描结果，不只检查命令是否返回 0。

## 16. 分阶段交付

### Phase 0：规则勘探和 fixtures

确认三个 harness 当前版本的目录、格式和优先级来源。建立 fixture、规则文档和 inventory-only fallback。没有可靠证据的规则保持未确定状态。

### Phase 1：核心模型、扫描和索引

完成 workspace、统一模型、三个 adapter 的发现、SQLite schema、hash 和 `scan/list/show/search`。

### Phase 2：effective context

为已验证的规则实现 context 解释，输出来源、覆盖和未确定项。加入 doctor 诊断。

### Phase 3：安全变更

完成编辑、备份、原子写入、审计、undo、exact duplicate cleanup、move 和 migration plan/apply。

### Phase 4：Tauri UI

复用核心库，提供 inventory、context、搜索、diff、计划预览、操作历史和 undo。

### Phase 5：runtime orchestration 研究

基于真实使用记录定义 session、task、event 和 connector，再单独形成设计和审批，不把它混入第一阶段实现。

## 17. 待 builder 确认的实现细节

- 三个 harness 的具体版本范围和优先级规则来源
- CLI 项目是否直接使用 workspace，多 crate 何时拆分
- SQLite FTS5 与外部全文索引库的最终选择
- 默认编辑器和 Windows 文件锁处理
- 备份目录的具体平台路径
- DSH 哪些资源在第一版允许写入
- JSON schema 的版本与兼容策略

这些细节不会改变已批准的产品方向，但会影响第一阶段的实现顺序和接口细节。
