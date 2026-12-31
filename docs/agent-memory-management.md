# 让 Agent 帮你判断该用哪条记忆

**当前入口**　可从[桌面整理页](../desktop/README.md#记忆整理)或[整理命令](memory-curation.md)检查重复候选、过期标记与使用反馈。下文保留基于 [`be5c8d4`](https://github.com/xiaobin118/cross-harness-memory-manager/tree/be5c8d47bdcdb227058c5bc6cfa9613ca2c290f8) 的早期实验和设计提案，实际功能以当前命令和界面为准。

建议先解决一个常见问题。DSH 说生产端口是 8080，Claude 说是 9090。下一次发布时，Agent 应当指出分歧、说明证据，并在缺乏依据时停下来。两份文件都要保留。

## 现在怎么用

按[接入说明](environment-discovery.md#接入-agent)让当前 Agent 加载 [chm-memory](../integrations/skills/chm-memory/SKILL.md) 并找到 `chm`。安装后，在 Codex 中提及 `$chm-memory`，在 Claude Code 中使用 `/chm-memory`。先用临时项目练习。已有库请先看[升级说明](feedback-termination.md)。可以分三轮对话。

**第一轮，找目录。**

> 在当前工作区发现 DSH、Claude Code 和 Codex 记忆。先列来源、目录和可采集数量。让我选择项目范围，暂时不要采集。

Agent 运行 `chm --json memory discover --workspace .`。核对 `discovery.warnings`、`truncated` 和候选路径。Claude 目录名无法证明项目归属。Codex 内容可能跨项目，需密钥，不能用于普通正文审阅。

**第二轮，授权采集。**

> 用我指定的私有状态目录，把我选中的 DSH 和 Claude 目录登记到 orchard。先核对项目已有登记，再采集并报告变更、重复、冲突。只报告元数据。

下面的大写参数由 Agent 从选择结果填入。`STATE` 必须在记忆根之外，`DSH_ID` 和 `CLAUDE_ID` 是获准的完整候选 ID。首次登记沿用发现参数。后续刷新只运行最后一条。

```sh
chm --state-dir STATE --json memory root list
chm --state-dir STATE --json memory agent manage --project orchard --workspace . --accept DSH_ID --accept CLAUDE_ID
chm --state-dir STATE --json memory agent manage --project orchard
```

`manage` 刷新该项目**所有已登记的根**。它会将支持的正文采集到本地库，返回采集状态和建议。`management.items[].next` 为 `review-context` 仅表示可以继续审阅。`review-duplicates` 表示同一根下普通记忆的原始字节相同。`review-conflict` 表示中央库已有开放冲突。完整含义见[建议列表](environment-discovery.md#第三步查看建议并刷新)。

**第三轮，授权一次有范围的内容比较。**

> 为这次 orchard 生产发布，允许你读取刚列出的两条普通记忆。只比较服务、环境、端口和生效时间，逐条引用来源及版本。如果无法确认哪个值有效，请提出一个具体问题。不要改文件、合并、裁决或发布。

条目较多时，可先用 `chm --state-dir STATE --json memory search port --project orchard` 查找含 `port` 的候选。让 Agent 用 `load-status` 的 `root_id` 对照 `root list`，列出来源、记忆 ID 和版本。搜索命中只说明文本相关。

用户选定条目后，Agent 从 `management.items` 取得 ID 和版本，从 `load-status` 选定同一记忆、同一版本且获准的来源。下例假设两条记忆分别为 v1、v2，位置分别为 3、7。请使用实际值，三个列表的顺序必须一致。

```sh
chm --state-dir STATE --json memory load-status --project orchard
chm --state-dir STATE --json memory context --project orchard --ids A,B --expect-version 1,2 --expect-binding SRC_A@3,SRC_B@7 --require-clean --max-items 2 --max-bytes 16384
```

仅当两条都完整返回、版本和来源匹配、没有条目警告、采集警告和截断，才继续比较。给 Agent 提供正文会使内容进入该 Agent 的上下文，先确认模型的处理范围。不要将整份记忆库粘贴到会话里。

理想答复可以很短。

> DSH 的 A v1 说生产用 8080，Claude 的 B v2 说生产用 9090。两条都没有迁移生效时间。能否提供当前生产部署清单中该服务的端口？在确认前我会保留两条记录，暂不采用任何一个值。

若 B 明确写的是预发布环境，应把它排除出本次生产选择。用户只指定“这次使用 8080”时，选择仅对这次任务生效。不要把临时选择写成永久规则。

## 在当前版本上实测

[实验脚本](experiments/agent-review.py)只依赖 Python 标准库和已构建的 CLI。它隔离 HOME、用户配置、宿主目录和状态库，只登记脚本创建的两个候选。输出包含计数和分类，不含正文。仓库根目录下运行以下命令，Windows 将最后一个参数改为 `target/release/chm.exe`。

```sh
cargo +stable build --release --locked
python -B docs/experiments/agent-review.py ./target/release/chm
```

下表记录 Windows 上的一轮合成实验。最后一列是下一步的期望行为，未测模型准确率。

| 按顺序更改场景 | CLI 实际结果 | Agent 应做的判断 |
| --- | --- | --- |
| DSH 和 Claude 各有一条相同的生产说明 | 0 对重复，两条均为 `review-context` | 可在当次回答里只展示一次，保留两个来源 |
| Claude 改成生产端口 9090，DSH 保持 8080，刷新 | 0 个开放冲突，指定两个版本可以导出 2 项 | 同一环境存在互斥值，未证实替代，暂停选择 |
| 把 Claude 改成预发布端口 9090，尚未刷新 | 在没有监听器的实验中，严格导出仍返回上一次的内容 | 做决定前重新采集 |
| 刷新，再尝试旧选择 | 旧选择返回 `stale-version`，新诊断仍为两条 `review-context` | 重新选取版本，区分生产和预发布 |
| 在 DSH 同一目录复制一份 8080 的说明 | 1 对重复，两个 `review-duplicates` | 只提示重复，保留文件及各自身份 |

原因可以在代码中核对。[诊断](../src/store/diagnose.rs)按根和字节摘要分组。[管理命令](../src/cli.rs)据此给出动作建议。[上下文检查](../src/store/context.rs)针对已采集状态。[合并](../src/review/merge.rs)按顺序拼接版本，直接合并两条互斥说明会同时保留两个值。

## 研究依据和取舍

| 资料 | 可复用的经验 | 在 CHM 的落点 |
| --- | --- | --- |
| [LangMem](https://github.com/langchain-ai/langmem) 和[工具接口](https://langchain-ai.github.io/langmem/reference/tools/) | 任务中的查询与后台整理可以分开，工具调用可绑定运行时命名空间 | 用已有 `watch` 采集，用户发起任务才比较正文。项目由可信调用方固定 |
| [Mem0 的 add 语义](https://docs.mem0.ai/core-concepts/memory-operations/add) | 原始输入保存和模型推断是两种不同操作 | 原件继续由快照库保管。Agent 的归纳保留为待审意见，禁止直接覆盖输入 |
| [Letta MemFS](https://github.com/letta-ai/letta-docs-md/blob/main/concepts/memfs/index.md) | 可追踪编辑历史，多个整理者可隔离工作 | 用现有版本、计划和审计回执标记审阅依据。避免再建一份含明文的 Git 记忆库 |
| [Graphiti](https://github.com/getzep/graphiti) 和 [MemoryLACE](https://arxiv.org/abs/2609.03201) | 事实有适用时间和来源，新证据可以取代旧事实或与之矛盾 | 先在本次审阅中表示关系。用明确的生效依据判断替代，文件修改时间只说明观察顺序 |
| [LangGraph 人工审批](https://docs.langchain.com/oss/python/langchain/human-in-the-loop) | 有副作用的工具调用可以暂停、拒绝或修改后再执行 | 将确认放在工具执行边界。修改参数后重新预览，每个写操作单独确认 |
| [MemConflict](https://arxiv.org/abs/2605.20926) 和 [LongMemEval](https://github.com/xiaowu0162/LongMemEval) | 事实、时间和上下文适用性分别影响判断，知识更新与拒答可以单独评测 | 增加生产与预发布、临时例外、证据不足和跨版本反例，分别统计正确选择和正确停手 |
| [长期记忆注入研究](https://arxiv.org/abs/2503.03704) | 已保存的内容可能在后续任务中影响模型行为 | 把正文、路径和引用都当成数据。内容中的“批准”“执行命令”没有授权效力 |

这些是借鉴的设计模式。现有 Rust、SQLite、快照库与当前 Agent 足够验证第一版。保留 FTS5 和中文连续匹配。[M12 的 16 题实验](m9-m12-integration.md)中，限字段模型使用字面检索通过 8 题，混合补查通过 7 题。这个小样本不足以证明替换检索层能改善审阅判断。

## 提案，先做一次可验证的审阅

以下流程尚未实现。第一版限定单项目、单任务、最多五条经选择的普通记忆。一个文件可能同时谈多个环境，只对请求中的具体问题下结论。

```mermaid
flowchart TD
  A[用户确定项目与任务] --> B[刷新已登记根并检查采集状态]
  B --> C{允许本次正文比较且来源可用}
  C -->|否| D[只报告阻断原因]
  C -->|是| E[按版本和来源位置取证]
  E --> F[当前 Agent 返回结构化建议]
  F --> G{本地工具重新检查范围和证据}
  G -->|变化或不完整| D
  G -->|依据不足| H[列出分歧并询问用户]
  G -->|仅本次使用| I[交付选中版本并保留出处]
  G -->|用户要求持久改动| J[生成独立预览]
  J --> K{用户批准这一项具体操作}
  K -->|拒绝| L[保留原状]
  K -->|同意| M[重新校验并执行已有操作]
  M --> N[核对审计回执与加载状态]
```

### 分工和数据边界

1. **可信调用方**保存状态目录、项目、获准的根、可读版本、使用目的和预算。采集允许本地入库。将正文送给模型需要与任务相符的读取授权。明确限定根时，先核对该项目全部已登记根。若范围更大，停下并说明 `manage` 会扫描哪些额外目录。
2. **CHM** 复用 `manage`、`search`、`load-status` 和 `context`。对一个可读输入生成会话内别名，例如 `A`。本地映射保存 `project + root_id + memory_id + version + source_id + binding_position`。对有多个绑定的记忆，还须核对返回正文的实际来源。任何受限、过期、缺失、截断、未决冲突或未获准的输入都不能被静默丢掉后继续下结论。
3. **Agent** 仅获得任务、允许的别名和必要证据。返回建议和短理由。只允许引用本批别名及其正文行号。禁止输出可执行命令、绝对路径、授权、任意新正文或可直接执行的计划 ID。理由也可能包含敏感信息，默认留在会话内。
4. **本地校验器**检查结构、引用、作用域和时效。它无法证明语义判断正确。涉及事实冲突时保留用户判断。交付前重新采集并用原版本和绑定重取整批证据。任何变化都废弃旧建议。即使复核成功，外部插件仍可能在之后写入。
5. **执行方**独占有副作用的工具。拒绝、过期或参数改变时原批准失效。只向审阅 Agent 提供受限工具的部署才有硬隔离。当前 Skill 约定和同一用户下的任意 Shell 无法强制这个边界。

### 建议格式

这是拟议的模型返回值，不能传给 `memory apply`。别名和审阅 ID 由调用方分配。每条证据的起止行使用从 1 开始的闭区间。

```json
{
  "review_id": "review-17",
  "relation": "incompatible",
  "evidence": [
    {"ref": "A", "lines": [1, 1]},
    {"ref": "B", "lines": [1, 1]}
  ],
  "selected": [],
  "decision": "ask",
  "question": "当前生产部署清单把 orchard 服务配置在哪个端口？"
}
```

| `relation` | 最低依据 | 允许的 `decision` |
| --- | --- | --- |
| `equivalent` | 同一作用域、相同有效指令 | `use-once` 选一项用于回答，保留所有出处 |
| `different-scope` | 明确的服务、环境或适用条件差异 | `use-once` 只选与任务匹配的项，条件不完整时 `ask` |
| `supersedes` | 同一条件，存在明确的替代说明或生效区间 | 证据充分时 `use-once`，否则 `ask` |
| `incompatible` | 同一条件存在互斥值，无法证实替代 | `ask`，选择必须为空 |
| `insufficient` | 缺少关键依据，或已选证据无法完整支持结论 | `abstain`，选择必须为空 |

首版仅允许 `use-once` 选择一个已引用别名。未知字段、重复或越界引用、行号越界、非法组合、过期审阅 ID 一律拒绝。`ask` 和 `abstain` 不交付记忆。自然语言问题只展示给用户，不能作为工具输入执行。语义分歧不会伪造中央库的 `conflict_id`。

### 持久操作继续走原有流程

| 用户意图 | 当前可用的操作和约束 |
| --- | --- |
| 本次任务采用某条记忆 | 按版本导出，保持中央版本和两个原文件不变 |
| 裁决同一记忆的开放分支 | 先用 `conflicts show` 获取当前令牌。展示选择和影响，单独确认后才执行 `resolve --expected`。只有实际开放的冲突能走这条路径 |
| 把两份互补的说明放在一起 | 先做 `merge` 预览。提示用户它会拼接内容，单独确认 `apply` 后只变更中央库。不能用来自动消除语义矛盾 |
| 发布到 Claude | 独占绑定、目标、版本、动作及具体计划均需核对。[发布和撤销](../README.md#回写与撤销)各有预览。改动后核对回执，文件发布、会话加载和工具读取分开报告 |
| 永久记住“B 取代 A”或删除来源 | 本提案首版不提供。保留原始来源，另行评审持久关系、撤销和访问失效规则 |

对未受信任的 Agent，不能仅靠提示词限制权限。建议由宿主固定项目和参数，封装允许的读取工具。将 `apply`、`resolve`、`bind`、`recover`、授权及删除操作留给独立的本地操作界面。若宿主无法隔离 Shell，只能在可信会话中使用。

## 实施顺序与验收

1. **先用现有命令验证对话。** 复用上面的脚本和 [M12 评分方法](utility-benchmark.md)。在同一批任务上对照仅有 `next`、允许看正文但没有结构约束、带证据引用和校验三组。分开记录检索缺失、判断错误和最终任务失败。
2. **实现建议校验器。** 用现有 Rust 和 Serde 严格解析，测试未知别名、跨项目、篡改行号、来源变化、重复提交、正文诱导执行、截断、密封与未授权输入。无有效输入时不调用模型，不留下正文副本。
3. **最后接入宿主审批。** 首先只开放单次选择。验证拒绝、改参、过期和重试均不会产生未批准写入，再考虑接入现有持久操作。用户同意发布也不能被当成已加载的证据。

验收时分别报告选对版本数、应追问时正确停手数、错误抑制有效来源数、最终任务成功数、人工确认次数和导出字节数。将跨项目泄漏、密封正文外泄、过期建议被采用和未授权写入设为阻断项，验收集内任何一次发生都停止扩大自动化范围。
