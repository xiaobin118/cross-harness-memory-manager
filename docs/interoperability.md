# 在 DSH、Claude Code 和 Codex 之间共享一条提示

例如，Claude 项目 `owner` 记录了一次发布事故。我们让另一个项目 `demo` 在任务中出现独立标签 `#orchard` 时收到“发布前检查构建缓存”。这个授权只允许交付已审核的提示。

## 1. 选择来源和版本

在 Windows PowerShell 7 或 Linux Bash 中，将 STATE、CLAUDE_MEMORY_DIR 和 WORKDIR 换成绝对路径。先按[项目映射](shared-recall.md)将 WORKDIR 映射到 demo，使用同一个私有状态目录。保留已有映射，避免覆盖 recall.json。升级读取该目录的所有 CHM 程序。

**先核对读取范围。** `--claude-native` 会持久开启[原生读取](adapter-support.md#claude-原生记忆)。同项目普通检索、导出和默认召回可能使用原文。请选专用目录。空目录不会产生可用记忆。

~~~sh
chm --state-dir STATE --json memory root add --project owner --harness claude --path CLAUDE_MEMORY_DIR --claude-native
chm --state-dir STATE --json memory scan --project owner
chm --state-dir STATE --json memory catalog --project owner
~~~

已有普通 DSH 主题可直接从目录选择。Codex 密封原文不会通过目录解密。需要复用其中的偏好时，先按[受限提取](codex-extraction.md)批准生成独立的 DSH 文件，再扫描并选择新记录。该文件是明文副本，须独立管理。

目录 v1 在 `items` 中按记忆的当前版本列出以下信息，不含文件路径或正文。

| 字段 | 如何使用 |
| --- | --- |
| `memory_id`、`version` | 审核绑定的记录和版本 |
| `sources` | 核对来源 ID、宿主、文件角色、是否原始来源和扫描状态 |
| `native_type` | Claude 主题声明的 user、feedback、project 或 reference |
| `kind`、`evidence` | 已审核的用途与证据，可为空。文件声明不能代替审核 |
| `blockers`、`globally_shared`、`hint_targets` | 检查阻断原因、已有全局授权和短提示目标 |

选择来源正常、无阻断、未全局共享的记录。若已授权全局正文，请先[核对并撤回](shared-recall.md#选择可共享的范围)。定向提示不能收窄其他独立授权。

## 2. 审核提示，再授权目标

将下列单条 JSON 保存为 UTF-8 的 edit.json。把 ID 和版本 1 换成目录中的实际值。提示会以明文存储并可能发给模型服务，避免写入私密信息。

~~~json
{"action":"set","memory_id":"ID","version":1,"kind":"experience","evidence":"practice","topics":["#orchard"],"hint":"发布前检查构建缓存。"}
~~~

`kind` 支持 preference、knowledge、experience、progress 和 background。偏好需要 user 证据，其他类型可用 user、practice 或 inferred。提示上限为 384 个 UTF-8 字节。除内置主题外，可用以 # 开头的标签，查询时用空格隔开。

**Windows** 先预览，核对拟议修改、版本和目标，确认后才执行最后一行。

~~~powershell
$edit = Get-Content -Raw -Encoding utf8 ./edit.json
$p = $edit | chm --state-dir STATE --json memory agent profile --project owner --edit-stdin | ConvertFrom-Json
$p.cards | ConvertTo-Json -Depth 8
$edit | chm --state-dir STATE --json memory agent profile --project owner --edit-stdin --apply $p.cards.token
~~~

**Linux** 先运行第一行。确认后将 TOKEN 换成本次返回的 `cards.token` 再执行第二行。

~~~bash
chm --state-dir STATE --json memory agent profile --project owner --edit-stdin < edit.json
chm --state-dir STATE --json memory agent profile --project owner --edit-stdin --apply TOKEN < edit.json
~~~

同项目使用到此即可。跨项目时，将 edit.json 改成下面这一条，**重新预览并确认**。每次修改都需要自己的令牌。

~~~json
{"action":"share","memory_id":"ID","version":1,"target":"demo"}
~~~

`profile` 与 [cards](card-review.md) 使用同一套记录和返回字段。提示沿用 recall.json 的 `codex_cards`，定向授权单独存放在 `profile_grants`。修改提示或删除标注会清除对应定向授权。来源版本或绑定变化后，旧授权无法用于新的内容。

## 3. 验证并接入宿主

~~~sh
chm --state-dir STATE --json memory agent profile --project owner
chm --state-dir STATE --json memory recall --cwd WORKDIR --profile --query "check #orchard"
~~~

检查该条结果中的 `hint`、`harness` 和版本。应看不到 `body` 或 `ticket`。换成无关任务，确认该条提示消失。短提示模式不会在未命中时回退到全文。默认召回模式保持不变。

在仓库根目录运行以下命令生成配置。把 CHM_ABS 和 STATE 换成绝对路径，再按[宿主接入步骤](shared-recall.md)合并到相应设置。替换之前的全文钩子，避免同一任务运行两个模式。

~~~sh
node integrations/recall-clients/configure.mjs claude CHM_ABS STATE --profile --activity
node integrations/recall-clients/configure.mjs codex CHM_ABS STATE --profile --activity
~~~

DSH 在现有插件配置中加入 `"profile": true`。需要本机活动记录时再加 `"activity": true`。Claude 和 Codex 的 `--activity` 同样可选。

要撤回，使用 `{"action":"unshare","memory_id":"ID","version":1,"target":"demo"}` 重复预览和确认，再用相同查询验证。撤销只影响后续请求，无法收回已发送的上下文。

## 4. 区分交付和采纳

[三宿主探针](../scripts/compat/activity-hosts.mjs)支持 `node scripts/compat/activity-hosts.mjs CHM_ABS --profile`。它使用隔离数据、已安装的三个 CLI 和本地模拟端点，核对首个模型请求中出现了授权提示且未携带测试私文。真实任务还需检查[输出证据和验收结果](task-outcomes.md)。例如，发布任务应有缓存检查的执行结果。若当前指令禁止检查缓存，应核对是否遵守了本次限制。
