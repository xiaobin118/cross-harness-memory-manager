# 按端点核对记忆是否被使用

每行的 `root_id` 与 `memory root list` 的 `id` 对应。按授权根过滤后，再用 `source_id` 区分不同文件。默认输出不包含项目文件路径。签名报告的真实宿主示例见[Claude Code 与 Codex 探针](signed-hosts.md)。

本地界面可以用 `chm --state-dir STATE --json memory load-status --project demo --file-names` 请求额外的 `file_name`。该选项按来源 ID 匹配已登记根的当前目录元数据，只返回文件名，不读取正文，不触发采集。受限、冲突、Codex、检测到的硬链接和无法核验的路径均省略文件名。文件名可能包含私人信息，分享报告时请使用默认命令。此选项不与 `--evidence-stdin` 或 `--authenticated-only` 合用。

```sh
chm --state-dir STATE --json memory load-status --project demo
chm --state-dir STATE --json memory load-status --project demo --evidence-stdin < observed.json
chm --state-dir STATE --json memory load-status --project demo --authenticated-only
```

第一条命令按记忆和来源列出最近一次采集、发布和[已保存的有效会话观测](session-evidence.md)。需要反映外部编辑时请先扫描。第二条命令额外叠加一次性观测。使用独立状态目录，勿向该管道传入密钥。

| 字段 | 有证据时 | 判定条件 |
| --- | --- | --- |
| `file_published` | `confirmed` | 当前版本有已确认的正向投影，收据位置和目标快照仍与最新绑定相符。目标原本相同也可确认，无需再次改写。预览、准备和撤销不计。 |
| `session_loaded` | `reported` | 调用方报告已在会话上下文中直接观察到该版本的正文。仅出现索引、路径或摘要不能证明所指向的正文已加载。 |
| `tool_read` | `reported` | 调用方报告工具成功返回正文。发起调用或请求失败均不计。 |

`publication_plan_id` 和 `binding_position` 给出正向投影的计划和确认位置。`export_blockers` 是当前中央版本的导出诊断，导出时仍会验证快照。`feedback_blockers` 列出这个端点拒收观测的原因。`feedback_requires_signature=true` 时须使用该项目、该根的有效签名授权。合并产物的 `lineage` 以及输入改版、撤销授权的例子见[派生记忆反馈](derived-feedback.md)。

缺少对应证据为 `unknown`。三列互不推导。`recorded_sessions` 是该端点当前有效的持久化会话数，不计本次临时观测。汇总结果不能证明两种行为属于同一会话，可用 `memory evidence list --project demo --session SESSION_REF` 查询明细。实测判定逻辑见 [DSH 完整宿主探针](../scripts/compat/dsh-host.mjs)。

`authenticated_sessions` 只统计授权仍有效的签名会话。使用 `--authenticated-only` 时，`recorded_sessions`、会话加载和工具读取也只汇总这些观测。文件发布状态独立计算。此选项不能与 `--evidence-stdin` 共用。见[签名反馈](agent-feedback.md)。

## 探针如何提供报告

从初次查询的 `items` 中选取同一项目下、`accepts_evidence=true` 的来源。一次性报告和未签名记录还须满足 `feedback_requires_signature=false`。仅在确实观察到匹配内容时，复制该条记录的四个定位字段，增加 `kind`。示意中的 ID 和序号应换成实测值。

```json
{
  "schema_version": 1,
  "observations": [
    {
      "memory_id": "MEM",
      "source_id": "SOURCE",
      "version": 1,
      "binding_position": 7,
      "kind": "tool-read"
    }
  ]
}
```

- `kind` 仅接受 `session-loaded` 和 `tool-read`。输入上限 64 KiB，必须为单个 JSON 对象，观测数组不能为空。拒绝附加字段与 `--key-stdin` 混用。
- 项目、来源、中央版本及绑定事件位置须同时匹配。旧版本、已撤销的绑定、冲突、待处理输入、受限来源、重复登记或无法确认来源时拒绝观测，整批失败不输出部分结果。
- 诊断不解锁密钥，不输出正文、路径、指纹或原始会话 ID。`--evidence-stdin` 只在当前调用中生效。要保留会话观测，请显式使用 [memory evidence record](session-evidence.md)。报告不改变导出或写回权限。调用方可以伪造报告，`reported` 仅表示报告和定位字段匹配。请只使用受信任探针的结果。

## M2、M3 集成评审

评审覆盖项目检索、导出权限、发布与撤销、首轮请求判定及子进程退出。测试使用临时根和合成输入。

1. 在普通 topic 前新增排序更早的同文件硬链接时，路径去重会跳过已跟踪名称。已在去重前识别所有硬链接，并在可能失败的正文采集前单独保存受限标记。采集失败时不推进游标。原来的普通版本即使尚在历史索引中，也不会再通过搜索或上下文导出披露。已有普通历史不会被追溯擦除。
2. 当启动器的后代继续持有输出管道时，超时可能被拖长。已在超时或输出超限后主动关闭管道，Windows 默认优先启动原生 Codex。该处理限制探针等待时长，不能保证任意第三方程序的整个进程树均已退出。
3. 保留适配器原有写权限。诊断没有增加后台采集、自动写索引、模型调用或新的数据库迁移。

```sh
cargo +stable test --locked --test load_status --test context --test context_cli --test search_scoped
node --test scripts/compat/common.test.mjs
```
