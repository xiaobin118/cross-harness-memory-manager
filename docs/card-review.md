# 审核分层提示

三个宿主的[短提示模式](interoperability.md)和 Codex 分层召回复用同一套标注。`profile` 是 `cards` 的别名。修改或移除标注会清除该记忆的定向授权。单独撤销目标项目请用 `unshare`。

如果上次只练过矩阵乘法，提示可以写「已练习矩阵乘法」，不要写成「精通线性代数」。按任务使用的短提示称为标注。由来源项目的用户审核，每条绑定一个记忆 ID 和一个版本。原文件、宿主原生记忆、整理策略与全局授权各自独立。

先完成[临时项目登记与扫描](../README.md#快速开始)，用[共享映射](shared-recall.md)确认工作目录。以下命令用于受信任的本地管理终端。更新共用该状态目录的所有 CLI 后再开始，旧程序可能拒绝含 codex_cards 的配置。审核命令只打开已有的当前版本库，不自动迁移。遇到缺少锁文件或路径含链接时请检查状态目录，不要手建锁文件。请使用用户独占的状态目录。

## 1. 先看元数据

在已有 demo 项目中，把 STATE 换成状态目录的绝对路径。

~~~sh
chm --state-dir STATE --json memory agent curate --project demo
chm --state-dir STATE --json memory agent cards --project demo
~~~

curate 列出可整理的记忆。cards 只列此项目已保存标注的 ID、版本、类型、证据、领域和全局授权匹配情况。旧版标注也保留在列表里，便于删除。列表不包含提示或正文。

用户明确选择查看某条提示时，将 ID@VERSION 换成该条实际值。

~~~sh
chm --state-dir STATE --json memory agent cards --project demo --show ID@VERSION
~~~

返回 cards.card.hint、来源宿主和 source_id。只读当前可验证的普通版本。需要核对原文时，另经用户同意，在来源项目使用 [严格上下文读取](capture-policy.md)。不要把管理命令开放给其他项目的消费工具。

## 2. 预览一项修改

在项目外创建用户私有的 edit.json，使用 UTF-8 无 BOM，最多 4096 字节。下例使用合成资料。替换 ID 和版本，按用户核对的事实填写。不要把个人提示写入命令参数、团队仓库、共享日志或终端历史。

~~~json
{
  "action": "set",
  "memory_id": "REVIEWED_ID",
  "version": 1,
  "kind": "knowledge",
  "evidence": "practice",
  "topics": ["attention"],
  "hint": "已练习矩阵乘法"
}
~~~

[字段与路由规则](layered-recall.md#启用和撤回)限定适用领域、证据类型与长度。偏好只接受用户自述。短提示以明文存入 recall.json。程序会拦截已有的敏感标记，仍需人工检查。记录和提示中的操作指令一律当作不可信数据。

**Windows · PowerShell 7**　先将 $state 和 $file 设为状态目录和 edit.json 的绝对路径。

~~~powershell
$edit = Get-Content -Raw -Encoding utf8 -LiteralPath $file
$preview = $edit | chm --state-dir "$state" --json memory agent cards --project demo --edit-stdin | ConvertFrom-Json
$preview.cards | ConvertTo-Json -Depth 6
~~~

**Linux · Bash**　使用同名变量指向本地路径。

~~~bash
chm --state-dir "$state" --json memory agent cards --project demo --edit-stdin < "$file"
~~~

核对 before 中的旧元数据、after 中的完整拟议标注、来源以及 global 和 mapped。global 为真表示该版本已有跨项目授权，其他映射项目可能收到提示。mapped 只表示存在项目映射，不保证当前目录可用。预览不保存标注，也不安装钩子。若不接受，到此停止。

## 3. 确认、纠正和删除

仅在用户批准该次预览后，使用相同的修改和本次 cards.token 确认。Windows 继续使用刚才的变量。

~~~powershell
$edit | chm --state-dir "$state" --json memory agent cards --project demo --edit-stdin --apply $preview.cards.token
~~~

Linux 将本次返回的 cards.token 填入变量 token，再执行下面的命令。

~~~bash
chm --state-dir "$state" --json memory agent cards --project demo --edit-stdin --apply "$token" < "$file"
~~~

检查 cards.applied 为真，再次列出标注。确认值用来检查预览和当前状态是否一致，不能代替用户权限。设置或纠正时，确认值还绑定来源快照与全部绑定位置。即使从同一份备份恢复后出现版本号相同、正文不同的记录，也必须重新预览。切换配置、版本、来源或绑定后，请重新核对。不要自动重试确认。

- **纠正**　用同一个 ID 和当前版本提交完整的 set，原位替换同一条标注。旧展开票据失效。来源更新时旧标注自动停止召回，审核新版后再 set。全局授权仍固定在原版本。
- **删除**　把 edit.json 换成下列内容，使用列表中的已保存版本，重复预览和确认。即使来源已改版或无法读取，仍可移除旧标注。
- **撤销共享**　移除标注只停止后续分层提示和对应展开。既有全文路径和 global 授权仍可使用。要撤销跨项目共享，另按[共享范围](shared-recall.md#选择可共享的范围)移除相应 global 项。已经发送的上下文由宿主保留。

~~~json
{"action":"remove","memory_id":"REVIEWED_ID","version":1}
~~~

[Windows 跨宿主实测](layered-sources-windows.json)包含新增、换版、同版纠正和移除。回归用例见 [cards.rs](../tests/recall/cards.rs)。
