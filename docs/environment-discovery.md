# 自动发现与 Agent 管理

用当前 Agent 调用本机 `chm`。首次发现只列候选目录。选定目录和项目后，一次调用即可登记、采集、诊断并获得建议。后续刷新沿用已登记的项目范围。没有后台服务，也无需另配模型 API。

## 接入 Agent

在 Windows 库管理 WSL 来源时，先用 `chm.exe --json memory wsl-list` 确认发行版。发现和首次登记均传 `--wsl Ubuntu --workspace /home/me/work`，状态目录保留在 Windows 上。以后按项目刷新。只有操作单独的 Linux 库时才用 `chm.exe wsl --distribution Ubuntu --`。详见[WSL 指南](wsl.md)。

按 [README](../README.md#构建-cli) 构建，让 Agent 能运行这个版本的 `chm`。可以在对话里指定 [SKILL.md](../integrations/skills/chm-memory/SKILL.md) 的完整路径，也可以将整个 `integrations/skills/chm-memory` 目录复制到目标项目的技能目录。

| 宿主 | 项目内放置位置 | 调用方式 |
| --- | --- | --- |
| [Codex](https://developers.openai.com/codex/skills/) | `.agents/skills/chm-memory/SKILL.md` | 在会话中提及 `$chm-memory` |
| [Claude Code](https://code.claude.com/docs/en/skills) | `.claude/skills/chm-memory/SKILL.md` | 使用 `/chm-memory` |
| 其他可运行本地命令的 Agent | 让 Agent 读取该技能文件 | 明确指定工作区、项目名及私有状态目录 |

> 帮我检查当前项目和工作区中的记忆。先告诉我各目录的来源、支持的文件数和限制，等我选好目录再采集。报告重复、冲突和下一步建议，不要展示正文。任何回写都先给我看计划并单独确认。

技能约定了 Agent 的操作顺序。它不会配置系统权限。已有的 `memory agent grant` 授权的是签名观测，执行此次管理无需授予签名权限。只有可信的本机进程才应有权访问状态目录和 CLI。

需要判断两条独立记忆能否同时使用时，参考[三轮对话与指定版本的比较示例](agent-memory-management.md#现在怎么用)。其中的[合成实验](agent-memory-management.md#在当前版本上实测)说明哪些差异需要 Agent 进一步判断。

## 第一步，列出候选目录

从项目目录执行第一条。需要查找一个工作区内的多个 DSH 项目时，用第二条替代第一条。`--files` 会额外列出相对文件名，可能包含私人信息。

```sh
chm --json memory discover
chm --json memory discover --workspace . --depth 2 --files
```

只查看以下目录的元数据。没有全盘搜索，不枚举其他环境变量，不解析 shell 配置或宿主设置文件。

| 来源 | 查找位置 | 采集范围 |
| --- | --- | --- |
| [DSH 项目](https://github.com/NattoCB/dsh-plugin-memory) | 当前目录下的 `.dsh/memory`，或显式工作区内的同名目录 | 第一层 topic Markdown |
| DSH 用户目录 | `$DSH_HOME/memory`，未设置时检查 `~/.dsh/memory` | 全局个人资料和日志只列清单 |
| [Claude Code](https://code.claude.com/docs/en/memory#storage-location) | [`CLAUDE_CONFIG_DIR`](https://code.claude.com/docs/en/env-vars) 或 `~/.claude` 下的 `projects/*/memory` | 默认只采集 `shared.md`。使用 [`--claude-native`](adapter-support.md#claude-原生记忆) 逐目录授权采集 `MEMORY.md` 和同级主题文件 |
| [Codex](https://developers.openai.com/codex/config-advanced/) | `$CODEX_HOME/memories`，未设置时检查 `~/.codex/memories` | 认可的手册、聚合正文和摘要只读且密封。项目名不会过滤原始线程 |

- 环境变量应使用绝对路径。显式覆盖项替代对应默认路径，指向无效位置时不会退回个人默认目录。Claude 自定义 `autoMemoryDirectory` 可以用 `--claude-memory DIR` 补充。
- `--workspace DIR` 可重复，指定后替代默认的当前项目检查。深度默认为 2，范围为 0 到 8，0 只检查指定目录本身。跳过隐藏目录、`node_modules`、`target`、`vendor`、`__pycache__`。Claude 项目枚举和 DSH 工作区遍历各最多检查 4,096 个目录项。达到限制时查看 `discovery.truncated`，可缩小范围重试。
- `discovery.warnings` 按来源和错误码去重。链接、Windows 重解析点和不可访问的目录可能让候选缺失。不要把缺失当作记忆已删除。
- `discovery.candidates` 中的 `path` 是本机绝对路径。`supported` 和 `inventory_only` 按[适配器规则](adapter-support.md)统计。`access` 表示目录策略，普通文件仍可能因内容或硬链接被密封。`supported` 为 0 时当前没有可采集的文件。

## 第二步，确认范围再采集

请核对路径与项目归属。先用 `root list` 确认原有登记，尤其要留意同名项目。把 `STATE` 换成一个持久、私有、位于记忆根之外的目录，把 `orchard` 换成你的项目名。把 `ID` 换成上一步批准的完整 `discovery.candidates[].id`。路径包含空格时加引号。

```sh
chm --state-dir STATE --json memory root list
chm --state-dir STATE --json memory agent manage --project orchard --accept ID
```

如果发现时使用了 `--workspace`、`--depth` 或 `--claude-memory`，首次登记请带上相同参数。可以重复 `--accept`，下面是一条替代命令。

```sh
chm --state-dir STATE --json memory agent manage --project orchard --workspace . --depth 2 --accept ID1 --accept ID2
```

候选 ID 绑定适配器、路径、来源和目录的系统身份。确认前重新发现整批目录并核对 ID。某一项失效时整批不登记，请重新发现并核对变化。ID 用于选择目录，不代表写入授权，也不同于登记后的 `root_id` 和采集后的 `memory_id`。

登记成功后会扫描**该项目全部已登记的根**，包括本次新增的根。登记与后续采集分别提交。采集失败时先检查 `root list` 和 `root status`，无需重复添加。系统凭据或 [`--key-stdin`](cli-reference.md#本地扫描和检索) 必须由受信任的调用方提供。不要在对话中提供密钥。已有状态库请先阅读[升级和备份说明](feedback-termination.md)。

## 第三步，查看建议并刷新

下次只刷新已登记的项目，省略 `--accept`。此时不会寻找新的环境目录。

```sh
chm --state-dir STATE --json memory agent manage --project orchard
```

`management.roots` 给出采集健康度。`management.scan.items[].action` 说明本轮变化，`management.scan.gaps` 提示哪些根可能漏过中间编辑。`management.items` 按中央记忆列出版本、诊断原因、重复项和 `next` 建议，不输出正文或来源路径。

| `next` | Agent 应做什么 |
| --- | --- |
| `review-context` | 按需使用[指定版本的上下文导出](capture-policy.md)，核对警告和截断后再分享 |
| `review-duplicates` | 列出重复项的 ID，先核对用途，保留原文 |
| `review-conflict` | 检查[冲突分支](cli-reference.md#冲突裁决与中央合并)，让用户决定采纳哪一版 |
| `keep-private` | 保持受限，不导出正文 |
| `review-source` | 检查 `reasons`，核对缺失、不可读或来源不明的条目 |
| `review-recovery`、`rescan` | 检查采集状态、待投递事件或未完成操作。恢复可能继续先前已授权的写入 |

`manage` 没有执行回写的参数。用户需要发布时，再单独[绑定独占目标并预览](../README.md#回写与撤销)。展示计划 ID、路径、动作和版本，经用户确认后才执行对应的 `apply`。发布后的真实使用情况由 [`load-status`](load-status.md) 分别报告。
