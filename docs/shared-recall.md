# 让三个宿主按任务召回同一条记忆

假设你用 DSH 写了一条项目决定，第二天想在 Claude Code 或 Codex 继续用。三个宿主都可以在提交任务时向本机的 CHM 查询。你只需登记一次来源，确认哪些工作目录属于该项目，再为要用的宿主各装一次接入。原插件继续维护自己的文件。

三个宿主都可以选择[只发送已审核的短提示](interoperability.md)。Codex 还可显式试用[分层召回](layered-recall.md)。教学时只给已核对的背景提示，切换任务后重新选择。下文说明默认完整正文模式。

## 先在终端检查结果

想让用过的记忆更靠前，或让闲置内容自动休眠，可以在下方映射中添加[按项目配置的整理策略](memory-curation.md)。默认关闭。使用不识别该字段的旧版 CLI 会返回 `invalid-config`，请先升级所有读取该状态目录的入口。

请先完成 [README 的临时项目练习](../README.md#快速开始)，保留同一终端中的 `lab`、`state` 和 `chm`。下面的示例只给这个临时工作目录创建映射。实际使用时，将状态目录放在用户独占、项目代码不能改写的位置，并给所有宿主传同一条绝对路径。

**Windows · PowerShell 7**

```powershell
$config = @{ schema_version = 1; projects = @(@{ cwd = $lab; project = 'demo' }); global = @() }
$config | ConvertTo-Json -Depth 4 | Set-Content -Encoding utf8NoBOM "$state/recall.json"
chm --state-dir "$state" --json memory recall --cwd "$lab" --query orchard
```

**Linux · Bash**

```bash
python3 - "$lab" "$state" <<'PY'
import json, pathlib, sys
cwd, state = sys.argv[1:]
config = {"schema_version": 1, "projects": [{"cwd": cwd, "project": "demo"}], "global": []}
(pathlib.Path(state) / "recall.json").write_text(json.dumps(config), encoding="utf-8")
PY
chm --state-dir "$state" --json memory recall --cwd "$lab" --query orchard
```

完成第二次扫描后，应看到 `status=ok`、`items[0].scope=project`、`version=2`，以及与扫描相同的 `memory_id`、`source_id` 和新版正文。用未登记的工作目录再试，应看到 `unmapped` 和空数组。真实任务文本请通过 `--query-stdin` 传入，以免出现在进程命令行。

## 选择可共享的范围

只有受信状态目录里的 UTF-8 文件 `recall.json` 能分配项目或批准跨项目版本。请合并已有映射，勿用示例覆盖现有授权。下例允许两个项目使用同一条明确审批的偏好。批准前先用 `memory search` 和 `memory context --expect-version` 核对该条正文，将示例 ID、版本和路径换成实际值。

```json
{
  "schema_version": 1,
  "projects": [
    {"cwd": "C:/work/orchard", "project": "demo"},
    {"cwd": "C:/work/tools", "project": "tools"}
  ],
  "global": [
    {"project": "preferences", "memory_id": "REPLACE_WITH_REVIEWED_ID", "version": 1}
  ]
}
```

- 工作目录及其子目录采用最深的匹配。每个项目使用与 `memory root add --project` 相同的名字。Linux 使用如 `/home/me/work/orchard` 的绝对路径。不要把整个家目录或混有不受信仓库的父目录映射到一个项目。映射重叠时请为子项目单独登记。无法判定项目时，连全局条目也不返回。
- 默认 `global` 为空。每项只授权一个来源项目中的一个记忆版本，最多 64 项。来源更新后先显示 `stale-version`，其他项目不能读到新版。核对新版后再更新版本号，或删除该项撤销共享。来源项目仍按自己的权限读取。撤销不会清除宿主以前的会话记录。
- 映射控制宿主的自动召回。拥有同一系统账号和状态目录访问权的程序仍可单独调用其他 CLI 命令。请只启用你信任的宿主、钩子和工作目录。可导出的正文会出现在模型请求中，宿主及其服务商可能保存内容。敏感检测不能识别所有秘密。

## 安装、停用与更新

| 宿主 | 已验证版本 | 任务入口 | 操作指南 |
| --- | --- | --- | --- |
| DeepSeek Harness | 0.1.0-rc.8 headless | 第一步 `agent/pre-step` 自动注入 | [插件安装、停用与卸载](recall-dsh.md) |
| Claude Code | 2.1.220 | `UserPromptSubmit` 自动注入 | [生成用户设置并检查钩子](recall-clients.md) |
| Codex CLI | 0.153.4 | `UserPromptSubmit` 自动注入 | [生成 hooks.json 片段并审核](recall-clients.md) |

三个接入可以单独启停。先在一个宿主开启，用合成任务验证，再按需扩展。CHM 不可用时保留原任务，接入返回状态提示。常规钩子只读，不会主动扫描、回写文件、提交加载证据或调用模型。

DSH 的 `memory_write` 可更新项目 `.dsh/memory` 下的 topic。使用 `dsh-mnemon 0.2.12` 时，单独登记项目的 `.mnemon/documents/active`，整份 Markdown 连同 frontmatter 都会参与召回。不要登记私有 SQLite、运行时文件或混合工作区目录。每次写入后执行以下第一条命令，或另开终端用第二条命令持续监听。

```sh
chm --state-dir "$state" --json memory scan --project demo
chm --state-dir "$state" memory watch
```

遇到分歧时按[冲突流程](cli-reference.md#冲突裁决与中央合并)处理。回写仍需单独生成、预览并确认计划。召回以最近一次成功采集为准，无法感知尚未扫描或监听器尚未观察到的修改。

## 查询和故障排查

先查本项目，再查批准的全局版本。各项目优先使用现有 FTS5 短语检索及中文子串补充。短语没有命中时，最多使用前 12 个符合条件的词进行或查询，过滤常见英文虚词和少于 4 个字符的词。中文长句可改用关键短语重试。结果按当前版本和采集健康状态再次检查。默认最多 5 条、整个 JSON 16 KiB，钩子可进一步缩小预算。不会截断单条正文。检查 `warnings` 和 `truncated`，它们在有可用结果时也可能出现。

| 状态 | 下一步 |
| --- | --- |
| `no-match` | 检查项目和关键词。加密正文不进入搜索索引。 |
| `unmapped`、`ambiguous`、`invalid-config` | 核对绝对路径、重复目录、符号链接和 JSON 字段。 |
| `stale-version` | 重新审阅已过期的授权。无论任务是否匹配新版，过期授权都发出相同警告。 |
| `restricted`、`capture-not-clean` | 运行 `memory diagnose` 和 `memory root status`，排查缺失、冲突和未完成采集。 |
| `budget-exceeded` | 缩小单条记忆或适当增加 CLI 预算。 |
| `unavailable` | 检查状态目录、登记和扫描是否完成，确认库版本和进程锁。召回不会建库或升级。 |

自动召回按每条记忆自己的匹配片段数和正文长度排序。不使用全库词频，避免其他项目或未获授权的新版本改变当前任务的候选顺序。交互式 `memory search` 和桌面端搜索仍沿用原有 FTS5 排序。两种入口的排名可能不同。

## 如何验证确实进入会话

在独立 Linux x64 上请使用[三宿主验收入口](native-linux-recall.md)，它汇总两组请求证据，遇到 WSL 或托管环境会在启动宿主前停止。

**Fixture 解析通过**可用以下命令复查。它们覆盖目录选择、授权失效、预算、敏感正文、异常采集、钩子输入及请求解析。

```sh
cargo +stable test --locked --test recall --test projection_diff
node --test integrations/recall-clients/hook.test.mjs integrations/recall-dsh/index.test.mjs scripts/compat/recall-clients.test.mjs
```

**真实 harness 加载已验证**的范围为 Windows x64、Node.js 24.15.0 和上表的 CLI 版本。按照 [DSH 环境](recall-dsh.md#本地复验)设置 `CHM_DSH_CLI`、`CHM_DSH_PLUGIN`、`CHM_DSH_MNEMON`，并满足[客户端验收条件](recall-clients.md#本地验收)后运行。请使用合成环境，探针会拒绝部分带宿主管理策略的环境。

```powershell
cargo +stable build --release --locked
node scripts/compat/recall-loop.mjs target/release/chm.exe
node scripts/compat/recall-dsh-mnemon.mjs target/release/chm.exe --all-hosts
```

- [项目 topic 记录](shared-recall-windows.json)来自真实 DSH 工具创建和更新同一个文件。三个宿主每次均用独立新会话，回环服务检查首个模型请求中的完整正文、记忆 ID、来源 ID、版本及范围。另在第二个项目验证显式批准的 v1，更新后验证旧授权失效。停用插件或缺少 CHM 的对照会话无注入。
- [Mnemon 文档记录](recall-mnemon-windows.json)独立验证 `mnemon_document_manage` 的创建和更新、三宿主自动召回及停用、缺失 CHM 的对照。
- 两组都用本机模拟模型服务，验证的是发出的请求。模型是否采纳内容、其他宿主版本和原生 Linux 加载尚无本轮证据。真实宿主测试不会配置个人记忆目录。
- [加载诊断](load-status.md)分开记录发布、会话注入和工具读取。topic 探针仅在核对成功后，向临时库提交带独立实验标识的外部观测。每个版本的三个本项目会话显示 `session_loaded=reported`。Mnemon 使用一次性报告。两者均未证明文件发布或工具读取，这两项保留 `unknown`。外部观测没有签名，普通召回成功也不能单独证明宿主加载。
