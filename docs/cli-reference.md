# chm 命令参考

[记忆互操作](interoperability.md)涵盖 `root add --claude-native`、`catalog`、`agent profile` 和 `recall --profile`。密封来源另见 [extract-codex](codex-extraction.md)。

第一次使用请先运行 [README 的临时项目](../README.md#快速开始)。本页的命令使用占位符。把 `STATE` 换成同一个状态目录，把 `demo` 换成你的项目名。文件路径含空格时请加双引号。涉及写入的命令请逐条运行，检查完计划后再执行 `apply`。

[扫描和检索](#本地扫描和检索) · [导出上下文](#项目诊断与上下文导出) · [监听与恢复](#监听与离线恢复) · [冲突与合并](#冲突裁决与中央合并) · [回写与撤销](#回写与撤销) · [审计](#审计与端到端验收) · [Agent 反馈](#agent-反馈)

**升级提示**　首次正常打开中央库会自动升级到 schema v7。请先停止所有旧进程、备份整个状态目录和独立发送端、确认密钥可恢复。先升级接收端，再升级发送模块。旧版 CLI 无法读取升级后的库。建议先用临时目录试用。

## 任务反馈

[任务反馈指南](task-feedback.md)介绍 `memory activity record`、`observe`、`assess`、`list`、`forget`。它们使用现有项目映射与本地库，独立于 `memory evidence` 的会话回执。

## 从 Windows 调用 WSL

在 Windows 库管理 WSL 来源时，`chm.exe --json memory wsl-list` 列出现有发行版。`memory discover` 和 `memory agent manage` 共用 `--wsl Ubuntu`、可选的 `--wsl-home /home/me`、`--workspace ~/work`、`--depth 2` 和 `--claude-memory /path/to/memory`。使用 Windows 本地 `--state-dir`，首次登记时重复相同的发现参数并传 `--accept ID`。后续直接执行本机 `memory scan --project demo`。仅在新库需要密封 Codex 数据且用户同意时，显式执行 Windows 命令 `chm.exe --state-dir STATE memory init-system-key`。已有标记或遗留密封文件时拒绝初始化。

以下命令仅用于单独管理 Linux 库。

`chm.exe wsl -d Ubuntu -- --state-dir /home/me/.chm --json memory root list` 在指定发行版的默认用户下运行 Linux CHM。将下文命令的 `chm` 替换为 `chm.exe wsl -d Ubuntu --`，状态路径使用 Linux 绝对路径。默认程序是该用户的 `~/.local/bin/chm`，可以在分隔符前用 `--cli /opt/chm/bin/chm` 指定其他可信程序。分隔符后加 `--require-existing-state` 可以拒绝打开已消失的状态目录。详见[安装、发现和凭据](wsl.md)。

## 本地扫描和检索

桌面侧栏用 `chm --state-dir STATE --json memory root list --empty-projects` 在完整 roots 列表外获得可隐藏的项目名数组 `empty_projects`。只有项目的全部根目录扫描正常且当前无内容，才会列入。查询不解密快照。忙碌、旧版或无法读取的库返回空数组，避免误隐藏。原 `root list` 输出不变。

不清楚目录位置时，先运行 `chm --json memory discover`。按[自动发现与 Agent 管理](environment-discovery.md)选择候选 ID 并交给 `memory agent manage`，也可以使用下方的手动登记方式。

将 `ROOT` 和 `STATE` 换成相互独立的临时目录。在 `ROOT` 中写一个普通 UTF-8 文件 `topic.md`，正文包含 `orchard`。从 `scan` 的 `items[0].memory_id` 取值作为 `MEM`。

```sh
chm --state-dir STATE --json memory root add --harness dsh --project demo --path ROOT
chm --state-dir STATE --json memory root list
chm --state-dir STATE --json memory root status --project demo
chm --state-dir STATE --json memory scan --project demo
chm --state-dir STATE --json memory list --project demo
chm --state-dir STATE --json memory show MEM
chm --state-dir STATE --json memory search orchard --project demo
```

同一来源先后写入 A、B、A 时依次产生三个版本。重复扫描跳过未变字节。三方比较只归一化 CRLF，绑定仍保留端点的原始字节引用。中央单方更新产生 `projection` 候选，双方分歧产生 `conflict`，文件缺失记录 `missing`，已知文件变成不可解析格式时记录 `review`。扫描不写回文件。未识别的新文件只进入适配器清单。一次扫描按来源分别提交，中途出错可重新扫描。

Codex 根及其 `rollout_summaries` 目录不能同时登记给其他适配器。Codex 与多硬链接文件按敏感内容处理。默认从状态目录的 `key-id` 读取已配置的系统密钥标识，未配置时敏感写入返回 `key-unavailable`。系统凭据的初始化由集成方调用 [`SystemKeys`](../src/keys.rs) 完成。CLI 没有创建系统凭据的子命令。不要把密钥本身写进 `key-id`。查询只打印元数据，项目范围用摘要表示。

隔离运行时，调用方也可以通过全局 `--key-stdin` 向子进程管道写入 **32 个随机原始字节**，随后关闭管道。请使用安全随机源，不要输入口令、十六进制文本或换行。首次打开快照库时写入带 `stdin-v1:` 前缀的密钥标识。调用方须另行保管原密钥，标识不能恢复密钥。已有系统密钥的目录不能切换到该模式。后续访问密钥的命令需通过管道提供相同的密钥。`root`、`audit`、`diagnose` 和 `context` 无需密钥。此模式下无法同时从标准输入提供 `--take text` 的正文。可参考[独立进程测试](../tests/codex_cli.rs)。

## 按当前任务召回

通过 `chm --state-dir STATE --json memory agent curate --project demo` 查看本项目可审阅版本、最近有效签名读取、重要性和休眠状态，不返回正文。可选的 `recall.json` 顶层 `curation` 策略在自动召回的条数限制之前生效。详见[按项目启用和恢复](memory-curation.md)。

用 `agent policy --project demo --expected TOKEN --edit 7` 保存 7 天策略，`TOKEN` 取自最新的 `curation.policy_token`。使用 `agent analyze --project demo --item ID@VERSION --semantic` 只分析授权版本。高级分析依赖[本地 Python 环境与模型](../desktop/README.md#启用本地模型)，不会由桌面端自动安装。

先配置[状态目录中的项目映射和可选全局版本](shared-recall.md)。本命令使用绝对路径的 `STATE`，始终输出 JSON。省略 `--cwd` 时使用当前工作目录。

```sh
chm --state-dir STATE --json memory recall --cwd WORKSPACE --query orchard
chm --state-dir STATE --json memory recall --cwd WORKSPACE --query-stdin --max-items 5 --max-bytes 16384
```

`--query` 和 `--query-stdin` 二选一，上限为 16 KiB UTF-8。召回不接收密钥，不能与 `--key-stdin` 同用。最大条数范围为 1–32，字节上限为 262144，包含整份 JSON 和换行。预算小到无法容纳空报告时命令失败。正常执行时请检查 `status`、`warnings` 及 `truncated`，不要只看退出码。只有 `items` 里的完整条目可供注入。

## 项目诊断与上下文导出

将 `MEM` 换成检索结果里的 `memory_id`。多个 ID 用逗号分隔。命令使用已有采集记录，磁盘上未扫描的编辑不会自动反映到报告中。需要最新状态时先扫描。

```sh
chm --state-dir STATE --json memory search 缓存 --project demo
chm --state-dir STATE --json memory diagnose --project demo
chm --state-dir STATE --json memory load-status --project demo
chm --state-dir STATE --json memory evidence list --project demo
chm --state-dir STATE memory context --project demo --ids MEM --format md
chm --state-dir STATE --json memory context --project demo --ids MEM --max-items 5 --max-bytes 16384
chm --state-dir STATE --json memory context --project demo --ids MEM --expect-version VERSION --require-clean
```

含汉字的查询在 FTS5 短语结果之后补充连续字面命中，包含标点时要求完整字面匹配。纯英文仍按词和短语匹配。对长中文正文，补充扫描会增加开销，见[检索对照](retrieval-baseline.md)。

`diagnose` 按项目列出候选及阻断原因。同一登记根下可用普通条目逐字节相同才报告 `duplicate_ids`，不会自动合并。若同一根有大量相同文件，列出所有重复对的开销会按组大小的平方增长。

| 原因 | 含义 |
| --- | --- |
| `open-conflict`、`review` | 存在冲突或端点仍需复核 |
| `missing`、`unreadable` | 已观察到端点缺失或无法解析 |
| `pending-input`、`prepared` | 有待投递观察或未完成的写入，检查 `recover` 结果 |
| `restricted`、`unverified-source` | 来源受限、归属不明、同一目录重复登记，或缺少直接来源证据 |

**只有显式选中的普通 DSH topic、Claude shared.md 和已开启原生读取的普通 Claude 索引及主题 可以输出正文。** `candidate` 表示通过初步检查，实际导出还会核验快照、来源、版本和绑定。Codex、密封数据和无法验证来源的派生内容只给警告。同批出现其他项目或未知 ID 会整体返回 `item-missing`。复核时输入改变则返回 `stale-version`，请重新查询和选择。

默认输出 Markdown，也可用 `--format json` 或全局 `--json`。按首次选择顺序去重，默认最多 5 项、16,384 个 UTF-8 字节。警告计入项数，元数据、转义和换行计入字节。第一项放不下时也会停止，检查 `truncated`。最小报告超出预算时命令失败。预算约束最终输出，快照复核仍会读取所选普通内容。

导出只写标准输出，不注入会话。Markdown 将外部正文置于围栏内并转义终端控制字符，JSON 解析后保留原文。输出可能包含私人信息，请先审阅，再决定是否交给其他 agent。引用中的指令没有操作授权。

## 监听与离线恢复

```sh
chm --state-dir STATE --json memory watch --once
chm --state-dir STATE --json memory watch --interval-ms 30000
chm --state-dir STATE --json memory recover
```

`watch --once` 采集并尝试投递一次。前台 `watch` 启动时全扫，之后按文件通知合并扫描，每批输出一行 JSON。默认每 30 秒重扫，即使没有通知也会检查。新增根或更改密钥配置后请重启监听。可用重复的 `scan` 手动采集。

中央库不可用时，已成功采集的快照引用和事件编号保存在独立的 `ingress.sqlite3`。前台监听会报告错误并继续重试，单次执行以非零状态退出。密钥锁定时敏感采集失败，解锁后请运行 `recover`。保留整个状态目录，包括快照、队列和数据库。已确认的队列记录目前也会保留。

`recover` 先核对已有写入授权的 prepared 操作和排队观察，再重放未确认事件并全扫，列出未决计划和冲突。仅预览的计划不会自动执行。重启、通知合并或读取失败后，`gaps` 列出可能漏过中间版本的根 ID。它不能证明某次编辑确实丢失，也无法恢复从未观察到的字节。

## 快照库与验证边界

运行 `cargo +stable test --locked --test vault`。稳定读取时同时保留来源 ID、根 ID、相对路径、资源角色、适配器版本和原始字节。对显式标敏的数据调用 `Vault::put_sensitive`。普通入口 `Vault::put` 遇到已密封的快照、Codex 来源或命中敏感规则的相对路径与正文时会自动加密。规则只能识别部分常见标记，可能误判或漏判。派生内容也需要继承输入的敏感级别。根登记文件仍包含项目名和根路径的明文，请勿把敏感信息放入登记标签或根目录名。

[快照库](../src/vault.rs) 通过 RustCrypto XChaCha20-Poly1305 在内存中加密，再持久化不可覆盖的快照。事件只需保存敏感引用中的 `blob_ref` 与 `ciphertext_hash`。恢复时会核对整个封装的摘要并验证密文与快照标识。密钥锁定、密钥不可用、快照缺失和认证失败使用不同错误码。遇到这些错误时，调用方应保留原处理位置。

[系统密钥提供器](../src/keys.rs) 使用系统用户凭据库，显式初始化与解锁分开。[Windows 和 Linux 凭据库往返](system-keys.md)、强制终止监听进程、快照缺失和密文损坏均已测试。未测试物理掉电。有关外部观测的来源、有效期和权限限制，见[加载状态诊断](load-status.md)。

## 中央事件库

[Store](../src/store.rs) 使用内置 SQLite、WAL 和 FTS5。[首个迁移](../migrations/001_core.sql) 在首次打开时执行。一次提交只能修改一条记忆。创建时传入 `None`，更新时传入调用方看到的版本。事件 ID、关联 ID 和采集器 ID 应为不含用户内容的不透明标识。丢失确认时重送原批次，使用新的快照引用会被视为不同载荷。

只有 `Revise` 推进正文版本。观察、冲突和投影确认可以单独推进日志位置。每条采集流从 1 起连续确认，序号有缺口时调用方应保留待投递事件。提交前核对快照与登记项目，旧版无项目证据的快照仍可读，重新采集后才可导入。

为了在快照目录离线时重建全文索引，事件表保留普通版本的索引文本。敏感版本不保存索引文本，替代旧版本后从当前搜索移除，既有普通历史仍保留。登记项目限定检索范围，不能代替用户授权。[第二个中央库迁移](../migrations/002_observations.sql) 分开记录共同基线和最后处理的端点状态。正文版本相同的两次观察还要校验来源位置，防止过期扫描覆盖新决定。

```sh
cargo +stable test --locked --test events --test event_transactions --test event_privacy
```

## 冲突裁决与中央合并

先运行 `scan` 采集最新文件。用 `conflicts list` 返回的 `conflict_id` 替换 `ID`，从 `conflicts show` 读取 `token` 和可选的来源 ID 列表。

```sh
chm --state-dir STATE --json memory conflicts list
chm --state-dir STATE --json memory conflicts show ID
chm --state-dir STATE --json memory conflicts resolve ID --take central --expected TOKEN
```

一次裁决处理同一记忆的所有开放分支。选择中央版本保持正文版本不变。选择来源时用 `--take source`，多分支还须指定 `--source SOURCE_ID`。自定义正文用 `--take text` 从标准输入读取 UTF-8 Markdown。输入含敏感内容时自定义结果继承加密策略。令牌绑定已采集的分支、来源处理位置和中央版本，文件系统中尚未扫描的修改不会反映在令牌中。输入变更后重新查看冲突。原请求重试返回第一次的确认。

[裁决记录](../src/review.rs) 使用本地操作者标签 `local-user`，保留输入引用和观察事件链。冲突关闭、被否决分支的处理记录和待预览的投影意图在同一事务提交。文件暂时消失、换行变化或数据库重建不会重开已否决的相同内容。仍有冲突时禁止确认回写。

合并时可用同一项目中的来源 ID 或记忆 ID。以下两条预览命令任选其一，再用返回的 `plan_id` 执行。

```sh
chm --state-dir STATE --json memory merge SRC_A SRC_B
chm --state-dir STATE --json memory merge SRC_A --into TARGET
chm --state-dir STATE --json memory apply PLAN
```

[合并策略](../src/review/merge.rs) 按参数顺序拼接当前中央正文，各段之间插入两个 LF。默认创建独立记忆，指定目标时将目标原文放在首段，仅更新该目标。预览保存计划和派生快照，输出脱敏版本差异。执行时重新检查输入版本、引用、作用域和冲突。任何一项变化都需刷新计划。执行合并计划只更新中央库，写入端点需要单独的投影计划。

```sh
cargo +stable test --locked --test review --test review_group --test review_barrier --test merge --test review_cli
```

## 回写与撤销

先登记一个与来源同项目的独立 Claude 临时目录。把登记返回的根 ID 和扫描返回的记忆 ID 填入下列命令。执行 `bind` 即声明该目录的 `shared.md` 由本管理器独占。请选择尚未被其他来源占用的文件，避免插件或编辑器同时写入。

```sh
chm --state-dir STATE --json memory projection bind MEM --root ROOT_ID --path shared.md
chm --state-dir STATE --json memory projection plan BINDING_ID
chm --state-dir STATE --json memory projection diff PLAN_ID
chm --state-dir STATE --json memory apply PLAN_ID --require-exportable
chm --state-dir STATE --json memory undo OPERATION_ID
chm --state-dir STATE --json memory projection diff REVERSE_PLAN_ID
chm --state-dir STATE --json memory apply REVERSE_PLAN_ID --require-exportable
```

从 `binding.binding_id`、`plan.plan_id` 和 `receipt.operation_id` 取得下一步参数。预览会显示创建、替换、无变化或移除。撤销只生成反向计划，执行时仍校验端点状态。撤销首次创建会移除该文件，撤销替换则恢复备份原始字节。中央正文版本保持不变。

`projection diff` 核对来源、计划、备份和目标后返回 `diff.before`、`diff.after`，缺失的一侧为 `null`。返回值可能含完整正文。取消时不执行 `apply` 即可。目标已变化时重新审阅，避免按旧内容覆盖。`--require-exportable` 在首次执行前复查预览的来源权限，只用于回写计划。桌面端使用此选项。中央合并和既有恢复流程仍可使用原先的 `apply` 命令。

[回写服务](../src/projection.rs) 使用受校验的不可变快照作为备份，在文件发布前提交 `prepared` 操作。中断后再次执行同一 `apply`。目标等于计划结果时补确认，等于原始基线且计划仍有效时重试，其他可读内容则保留并进入冲突审阅。遇到文件占用或目录身份变化时停止写入。未决操作暂时阻止该记忆的其他更新。策略 v1 禁止导出敏感明文，也拒绝覆盖无法按该策略还原的敏感备份。

```sh
cargo +stable test --locked --lib --test projection --test projection_cli --test projection_guard
```

## 审计与端到端验收

```sh
chm --state-dir STATE --json memory audit
cargo +stable test --locked --test cli_loop --test codex_cli --test audit
```

`events` 按提交位置排列。先用 `conflict_id` 定位冲突，按 `correlation_id` 找到同一条处理链，用 `causation_id` 回溯上一步。多分支裁决中，`selected_conflict_id` 表示采纳的外部分支，`resolved_conflict_ids` 包含一起关闭的全部冲突。按 `plan_id` 查看 `projection_observed` 的 `changed` 可区分实际写入与无需改动的确认。自由格式的事件标识会用稳定别名代替，审计不输出正文、快照引用、路径或裁决令牌。

[闭环用例](../tests/cli_loop.rs) 让 DSH 和 Claude 从同一个 A 分别改成 B 和 C。选择中央版本保留 v2，回写 B 后可按原始字节恢复 C。选择来源则采纳 C 为 v3，目标无需改写。两条路径均执行恢复、两次扫描和重复 apply，校验版本、文件和审计记录。

## Agent 反馈

[Windows 与 Linux 验收](adapter-support.md)覆盖 DSH 完整 headless 宿主、Claude Code 和 Codex。`memory load-status` 分开报告文件发布、会话加载和工具读取。只发布 `shared.md` 不保证新会话首轮出现正文。

**多个本地 Agent 可以分别签名并提交观测。** 管理者用 `memory agent grant` 按项目和根目录授权。报告方根据 `load-status` 的 `root_id` 选择已授权端点，用 `memory evidence submit` 单次提交，或通过 `memory evidence serve` 的标准输入连续提交。`memory load-status --project demo --authenticated-only` 只统计授权仍有效的签名观测。参见[签名接入示例](agent-feedback.md)和[会话证据保留规则](session-evidence.md)。

**M7 验证了回执丢失后的重试。** 发送方保留最后一份原始签名报告，收到回执后再推进序号。参见[中断恢复与并发测试](agent-recovery.md)、[Claude Code 与 Codex 的接入范围](signed-hosts.md)和[集成评审与性能实测](feedback-reliability.md)。

**M8 增加了可恢复的本地发送端。** [Node.js 模块](durable-feedback.md)在独立目录加密保存待确认报告，重启后原样重发。接收方可执行 `memory evidence capacity --project demo` 查看[项目剩余额度](evidence-capacity.md)。参见[发送进程中断恢复](sender-recovery.md)与[五分钟资源采样](feedback-soak.md)。

**M9–M12 的入口**

| 目标 | 命令或说明 |
| --- | --- |
| 把审阅过的版本交给另一个 Agent | [按版本和绑定导出](capture-policy.md)，通过 `memory root status` 诊断采集状态 |
| 恢复过期的待发报告 | [管理方显式终止与备份对账](feedback-termination.md)，按原签名帧和审批摘要处置 |
| 追踪合并后的使用 | [派生记忆来源与授权](derived-feedback.md)，只给实际观测到的端点记账 |
| 衡量记忆是否提高任务成功率 | [可复现的五组对照](utility-benchmark.md)，混合检索仍限实验使用 |

## 开发资料

新协作者先看[初始化指南](../INITIALIZE.md)、[开发交接](../handoff.md)和[新会话开发流程](../Process.md)，了解当前基线和隔离验收方法。

1. 阅读[已批准的记忆管理架构](superpowers/specs/2026-12-29-cross-harness-memory-manager-design.md)。第 19–26 节描述中央存储、Mermaid 架构、事件日志、冲突、回写和离线恢复。第 11.1 节规定敏感快照的加密边界。
2. [任务 1–8](superpowers/plans/2026-12-29-local-memory-feedback-loop.md)覆盖本地反馈闭环。[任务 9–12](superpowers/plans/2026-12-30-scoped-retrieval-and-context.md)覆盖项目内检索、诊断和上下文导出。
3. [早期通用管理器草案](superpowers/specs/2026-12-29-cross-harness-manager-design.md)保留了范围演进的背景。当前开发以记忆管理架构和 CLI 计划为准。

后续开发可参考[跨 agent 记忆架构评审](agent-memory-architecture-review.md)。其中有来源隐私、重复投递和项目隔离的建议，以及可复现的中文检索与乱序回放实验。评审中的建议尚未修改批准设计。
