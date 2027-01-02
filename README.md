# Cross-Harness Memory Manager

CHM 是一个 **Memory Interoperability Layer（记忆互操作层）**。

**让已有记忆能力的 AI Harness 协同工作，实现记忆互操作性**

DeepSeek Harness（DSH）、Claude Code 和 Codex 各自保留原生记忆机制。CHM 在本机连接这些工具，让它们按任务复用你允许共享的知识、偏好和经验。这样，换模型、Agent 或开发工具时，你就不用从头解释自己的习惯、项目约定和学习进度。

*CHM makes the built-in memory systems of different AI harnesses interoperable, so you can switch tools without explaining your work and preferences all over again.*

[快速开始](#快速开始) · [跨工具共享一条提示](docs/interoperability.md) · [桌面应用](desktop/README.md) · [Windows 安装与便携版](desktop/README.md#windows-安装与便携版) · [管理 WSL 里的记忆](docs/wsl.md) · [接入自己的项目](#接入自己的项目) · [命令参考](docs/cli-reference.md)

## 产品演示视频 · Product demo video

[![CHM 产品演示视频 · CHM product demo video](demo/chm-product-demo.gif)](demo/chm-product-demo.mp4)

▶ [观看 51 秒产品演示视频（MP4）](demo/chm-product-demo.mp4) · [交互式演示页面](demo/index.html)

视频依次介绍 CHM 是什么、终端快速上手（登记 → 扫描 v1 → 修改后成为 v2 → 导出与自动召回 → 预览回写）、桌面端实景、三种用法、优点，以及仍在开发中的限制。视频由 [`demo/make-video.py`](demo/make-video.py) 生成。

## 记忆如何跨工具复用

假设你在 Claude Code 里记录过一次发布事故。切到 Codex 或 DSH 时，你可能只希望它记得“发布前检查构建缓存”。[短提示模式](docs/interoperability.md)让你审核这句话，指定接收项目，并用 `#orchard` 之类的任务标签触发召回。接收方拿到提示，不随附事故原文或展开凭证。

| 操作 | CHM 如何处理 |
| --- | --- |
| [读取 Claude 原生记忆](docs/adapter-support.md#claude-原生记忆) | 显式启用后，只读索引和同级主题，保留来源类型 |
| [从 Codex 提取偏好](docs/codex-extraction.md) | 在本机核对密钥、版本和固定表达，确认后另存为 DSH 短句 |
| [查看统一目录](docs/interoperability.md) | `memory catalog` 按版本列出来源、类型、阻断原因和共享范围 |
| [管理偏好、知识、经验和学习进度](docs/interoperability.md) | 三个宿主共用审核过的提示，可按项目授权和撤销 |

### 在同一个项目复用正文

以同一个 `orchard` 项目为例。完成[项目映射和自动召回配置](docs/shared-recall.md)后，你可以在三个工具之间接着工作。

1. **在 DSH 里记下发布流程。** 你写下“orchard 发布前先运行测试”。CHM 扫描已登记的记忆目录，记录来源和版本。
2. **切到 Claude Code 做发布检查。** 你只需说“帮我检查 orchard 的发布准备”。命中这条记忆时，钩子会把发布流程交给 Claude Code，你不用再复述一遍。
3. **在 Codex 里沿用新约定。** 你在 DSH 的原笔记里补上“再检查构建缓存”，重新扫描。下次在 Codex 里询问 `orchard` 的发布流程时，就能召回更新后的版本。

你还可以控制每次带入多少背景。例如，在 Codex 的[分层召回实验](docs/layered-recall.md)中，学习 Self-Attention 时可以带入你在 DSH 里记录的矩阵乘法学习进度。切换到修复 React 问题时，这段学习背景就不再追加。

启用[任务记录](docs/task-feedback.md)后，桌面端的[使用反馈](desktop/README.md#使用反馈)会分别显示记忆来源和发起召回的工具。接入请求观察器和任务验收器后，还能核对模型收到了什么、输出与记忆是否吻合，以及结果是否满足你这一次的要求。

**共享范围由你决定。** 自动召回默认限于当前项目，跨项目共享需批准到具体记忆和版本。各工具支持的[读取与回写范围](#接入自己的项目)不同。扫描不会改动原文件，向 Claude Code 的 `shared.md` [回写](#回写与撤销)需要单独绑定和确认。

> **已有旧库？** 首次正常打开中央库会自动升级到 schema v7，旧版 CLI 无法读取升级后的库。请先停止旧进程，备份整个状态目录和独立发送端，确认密钥可恢复。先升级接收端，再升级发送模块。以下练习使用全新的临时目录。

[让 Agent 发现和管理记忆](#让-agent-发现和管理记忆) · [导出上下文](#项目诊断与上下文导出) · [回写与撤销](#回写与撤销) · [常见问题](#常见问题)

## 从 Windows 连接 WSL

在 **Windows 桌面端** 点击「接入 WSL 来源」，选择 Windows 本地状态目录（可以是空文件夹）。选择发行版，点击「查找记忆」，勾选同一项目的目录，再选或新建项目并点击「登记并扫描」。之后用「扫描项目」跟进 WSL 中的修改。Windows 与 WSL 的来源可以放在同一个项目中搜索和整理，WSL 原文件只读。无需安装 Linux 版 CHM。

如果已有独立 Linux 库，仍可从「选择状态目录」打开。详见[两种模式、命令和权限](docs/wsl.md)。

## 快速开始

你会创建一条发布说明，修改它，再把第 2 版导出为 Markdown。全程用合成文件，不需要安装任何 Agent、配置模型密钥或启动数据库服务。请在**同一个终端**中按顺序操作，每一步只运行适合自己系统的代码块。

### 构建 CLI

准备好 Git 和 [Rust stable（通过 rustup 安装）](https://www.rust-lang.org/tools/install)。Windows 使用 PowerShell 7 和 MSVC C++ 构建工具。Linux 使用 Bash、C 编译器和 make（Ubuntu 可安装 `build-essential`），示例还用 Python 3 读取 JSON。

首次获取代码时，使用有仓库访问权限的账号克隆本教程对应的分支。已有这份代码可以跳过克隆。

```sh
git clone https://github.com/xiaobin118/cross-harness-memory-manager.git
```

进入 `cross-harness-memory-manager` 目录，确认能看到 `Cargo.toml`，然后构建。

```sh
cargo +stable build --release --locked
```

### 准备临时项目

以下命令只在当前终端把刚构建的 `chm` 加入搜索路径。`$lab` 是本次练习目录，`$state` 保存登记信息和历史版本，`dsh` 和 `claude` 分别模拟两个记忆目录。如果你自定义了 `CARGO_TARGET_DIR`，请把第一行的 `target` 换成对应的构建目录。

**Windows · PowerShell 7**

```powershell
$env:Path = "$PWD\target\release;$env:Path"
$lab = Join-Path ([IO.Path]::GetTempPath()) ("chm-" + [guid]::NewGuid().ToString("N"))
$state = "$lab/state"
New-Item -ItemType Directory -Path "$lab/dsh", "$lab/claude" | Out-Null
Set-Content -Encoding utf8 "$lab/dsh/deploy.md" "orchard 发布前先运行测试。"
```

**Linux · Bash**

```bash
export PATH="$PWD/target/release:$PATH"
lab=$(mktemp -d)
state="$lab/state"
mkdir "$lab/dsh" "$lab/claude"
printf '%s\n' 'orchard 发布前先运行测试。' > "$lab/dsh/deploy.md"
```

### 登记目录并扫描

`root add` 告诉管理器去哪里读文件。`scan` 才采集内容，它不会回写来源。以下命令在两个系统上通用。

```sh
chm --state-dir "$state" --json memory root add --harness dsh --project demo --path "$lab/dsh"
chm --state-dir "$state" --json memory root list
chm --state-dir "$state" --json memory scan --project demo
chm --state-dir "$state" --json memory search orchard --project demo
```

`root list` 应只有一个 `demo` 根。扫描结果的 `items[0]` 会显示 `action` 为 `created`、`version` 为 `1`。搜索结果的 `memories[0]` 带有同一个 `memory_id`。搜索只返回元数据，下一步会用这个 ID 取正文。

### 修改同一份记忆

先取出搜索结果中的 ID，再模拟插件改写 `deploy.md`。示例里只有一条命中，实际项目中请先核对结果再选择。

**Windows · PowerShell 7**

```powershell
$hits = chm --state-dir "$state" --json memory search orchard --project demo | ConvertFrom-Json
$mem = $hits.memories[0].memory_id
Set-Content -Encoding utf8 "$lab/dsh/deploy.md" "orchard 发布前先运行测试，再检查构建缓存。"
```

**Linux · Bash**

```bash
mem=$(chm --state-dir "$state" --json memory search orchard --project demo |
  python3 -c 'import json, sys; print(json.load(sys.stdin)["memories"][0]["memory_id"])')
printf '%s\n' 'orchard 发布前先运行测试，再检查构建缓存。' > "$lab/dsh/deploy.md"
```

再扫描一次，用刚加上的中文词搜索。

```sh
chm --state-dir "$state" --json memory scan --project demo
chm --state-dir "$state" --json memory search 缓存 --project demo
```

对比两次 `scan` 的 `items[0]`，可以看到来源和版本的区别。

| 字段 | 第一次扫描 | 修改后扫描 |
| --- | --- | --- |
| `action` | `created` | `adopted` |
| `source_id` | 标识这个项目、适配器、根和相对路径 | 不变，即使插件用临时文件替换原路径 |
| `memory_id` | 标识中央库里的记忆 | 不变，可继续使用 `$mem` |
| `version` | `1` | `2` |

另一个项目即使有同名、同内容的文件，也有独立的 `source_id`。再次扫描未改动的文件不会增加版本。

### 在桌面端查看同一个项目

按[桌面指南](desktop/README.md)安装系统依赖，在仓库根目录另开终端运行以下命令。选择上面创建的 `$state` 目录，打开 `demo`，搜索 `orchard`。核对详情中的记忆 ID 和版本是否与 CLI 一致。要试回写，先按[回写与撤销](#回写与撤销)登记独立的 Claude 临时目录，再在桌面窗口里预览差异并单独确认。

```sh
cd desktop
npm ci
npm run dev
```

### 在新任务中自动召回

Codex 可选择[分层召回实验](docs/layered-recall.md)。用 [memory agent cards](docs/card-review.md) 按版本审核、纠正或移除背景提示。需要按当前任务核对历史细节时，可用 [--task-codex](docs/task-outcomes.md) 每轮最多展开一条原文。维修清单可选 [--repair-checklist-codex](docs/ordered-checklists.md)，只交付提示和有序动作，保留重复测试。默认完整正文模式保持不变。

按[三宿主接入指南](docs/shared-recall.md#先在终端检查结果)为临时项目创建 `recall.json`，先运行以下只读查询。确认返回的是 `demo` 的最新正文后，再选择安装 [DSH 插件](docs/recall-dsh.md)或 [Claude Code 和 Codex 钩子](docs/recall-clients.md)。默认只读所在项目，跨项目共享要具体批准到单条记忆的版本。安装后，召回的正文会随任务发送给宿主配置的模型服务。

```sh
chm --state-dir "$state" --json memory recall --cwd "$lab" --query orchard
```

## 项目诊断与上下文导出

先确认采集状态，再按 ID 和版本导出。`--require-clean` 会检查上次采集的状态。外部文件发生变化后仍需重新扫描。

```sh
chm --state-dir "$state" --json memory root status --project demo
chm --state-dir "$state" --json memory diagnose --project demo
chm --state-dir "$state" memory context --project demo --ids "$mem" --expect-version 2 --require-clean
```

本例中 `scanned` 应为 `true`，`dirty` 和 `gap` 为 `false`，`pending` 为 `0`。最后一条命令输出 Markdown，检查 `truncated = false`、版本 `v2` 和正文。

> orchard 发布前先运行测试，再检查构建缓存。

只想把说明交给另一个 Agent，到这里就可以停下。`context` 只写标准输出，请检查私人信息和外部指令后再手动分享。要让程序读取结果，可添加 `--json` 并检查 `warnings`、`capture_warnings` 和 `truncated`。详见[按版本和绑定导出](docs/capture-policy.md)。

## 回写与撤销

可选练习，继续用刚才的 `$state` 和 `$mem`。我们把第 2 版发布到空的 `$lab/claude`，随后撤销。`projection bind` 表示你把该目录下的 `shared.md` 交给管理器独占。发布会操作**整个文件**，请不要拿已有个人笔记做实验。

<details>
<summary><strong>Windows · PowerShell 7</strong>　预览、发布和撤销</summary>

登记目标并预览。请先核对 `action` 为 `create`、`path` 为 `shared.md`、`version` 为 `2`。此时还没有写入目标文件。

```powershell
$target = chm --state-dir "$state" --json memory root add --harness claude --project demo --path "$lab/claude" | ConvertFrom-Json
$link = chm --state-dir "$state" --json memory projection bind "$mem" --root $target.root.id --path shared.md | ConvertFrom-Json
$preview = chm --state-dir "$state" --json memory projection plan $link.binding.binding_id | ConvertFrom-Json
$preview.plan
```

确认后执行计划，查看文件和加载状态。保留操作回执，撤销时需要它。

```powershell
$result = chm --state-dir "$state" --json memory apply $preview.plan.plan_id | ConvertFrom-Json
Get-Content "$lab/claude/shared.md"
chm --state-dir "$state" --json memory load-status --project demo
```

`undo` 只生成反向计划。

```powershell
$reverse = chm --state-dir "$state" --json memory undo $result.receipt.operation_id | ConvertFrom-Json
$reverse.plan
```

确认动作是 `remove` 且目标正确后再执行。最后应输出 `False`。

```powershell
chm --state-dir "$state" --json memory apply $reverse.plan.plan_id
Test-Path "$lab/claude/shared.md"
```

</details>

<details>
<summary><strong>Linux · Bash</strong>　预览、发布和撤销</summary>

用 Python 3 从 JSON 读取下一步的 ID。登记目标并预览，核对 `action` 为 `create`、`path` 为 `shared.md`、`version` 为 `2`。此时还没有写入目标文件。

```bash
chm_field() {
  python3 -c 'import json, sys; print(json.load(sys.stdin)[sys.argv[1]][sys.argv[2]])' "$@"
}
target=$(chm --state-dir "$state" --json memory root add --harness claude --project demo --path "$lab/claude" | chm_field root id)
binding=$(chm --state-dir "$state" --json memory projection bind "$mem" --root "$target" --path shared.md | chm_field binding binding_id)
preview=$(chm --state-dir "$state" --json memory projection plan "$binding")
printf '%s\n' "$preview"
```

确认后执行计划，查看文件和加载状态。保留回执中的操作 ID，撤销时需要它。

```bash
plan=$(chm_field plan plan_id <<< "$preview")
operation=$(chm --state-dir "$state" --json memory apply "$plan" | chm_field receipt operation_id)
cat "$lab/claude/shared.md"
chm --state-dir "$state" --json memory load-status --project demo
```

`undo` 只生成反向计划。

```bash
reverse=$(chm --state-dir "$state" --json memory undo "$operation")
printf '%s\n' "$reverse"
```

确认动作是 `remove` 且目标正确后再执行。最后应输出 `removed`。

```bash
chm --state-dir "$state" --json memory apply "$(chm_field plan plan_id <<< "$reverse")"
test ! -e "$lab/claude/shared.md" && printf '%s\n' removed
```

</details>

查看发布后 `load-status` 中 `harness` 为 `claude` 的那一行。`file_published` 为 `confirmed` 表示文件已发布。这个练习没有启动真实宿主，所以 `session_loaded` 和 `tool_read` 都是 `unknown`。只有相应的观测报告才能说明会话加载或工具读取了正文。详见[加载状态诊断](docs/load-status.md)。

撤销首次创建会移除目标文件，中央库里的第 2 版和 DSH 原文件仍然保留。练习结束后，用 `$lab`（PowerShell）或 `printf '%s\n' "$lab"`（Bash）查看路径，核对后可在文件管理器里删除这次的临时目录。

## 让 Agent 发现和管理记忆

**在桌面端操作。** 打开已有状态目录，选择项目和[记忆整理](desktop/README.md#记忆整理)。右上角可启用反馈排序或 7 天、30 天休眠。选中条目后点击「分析所选」，确认版本后再读取正文。基础检查随程序提供，跨语言语义比较需另装本地模型。

**让 Agent 主动整理。** 登记并扫描后，用 `chm --state-dir STATE --json memory agent curate --project orchard` 查看每条记忆的版本、最近签名工具读取、重要性和休眠状态。命令只输出元数据。授权正文后可以在本机提取摘要、查找中英文语义重复、检查过期标记。按项目开启 7 天或 30 天休眠后，闲置记忆会退出自动召回，仍能手动搜索和恢复。详见[主动整理、反馈排序与可恢复遗忘](docs/memory-curation.md)。

在项目目录运行 `chm --json memory discover`，可以查看当前 DSH 项目、Claude Code 各项目及 Codex 的候选记忆目录。传 `--workspace "工作区路径"` 还可以查找子项目。发现只查看目录和文件元数据，不读正文、不登记、不创建状态库。

要交给当前 Agent 操作，把 [chm-memory 技能](integrations/skills/chm-memory/SKILL.md) 提供给能运行本地命令的 Agent。可以直接发出下面的请求。

> 找出这个工作区和本机已配置的记忆目录，先让我选。把选中的目录归到 orchard 项目，检查变更、重复和冲突。只给建议，回写前让我单独确认。

确认后，Agent 用 `memory agent manage --project orchard --accept 候选ID` 登记、采集并诊断。后续省略 `--accept` 就能刷新该项目全部已登记目录。请一直使用相同的私有 `--state-dir`。管理命令不会自动合并、裁决冲突或写入宿主文件。

查看[安装步骤、目录规则与可运行示例](docs/environment-discovery.md)。默认只清点 Claude 原生索引和主题。确认读取范围后可开启 `--claude-native`。Codex 正文需要密钥并保持密封。

如果 DSH 和 Claude 给出不同的生产端口，`review-context` 本身无法判断该用哪个。参见[让 Agent 比较两条记忆的对话示例](docs/agent-memory-management.md#现在怎么用)和[跨来源审阅设计](docs/agent-memory-management.md#分工和数据边界)。

## 接入自己的项目

新终端不会继承本次练习的路径设置。日常使用时，可以用构建产物的绝对路径调用 `chm`（Windows 为 `target\release\chm.exe`，Linux 为 `target/release/chm`），也可以把可执行文件放在自己已加入 `PATH` 的目录中。

1. 选一个**持久、私有、位于所有记忆目录之外**的状态目录，以后每次都传同一个 `--state-dir`。省略时默认使用当前目录下的 `.chm`，切换目录会看到另一套数据。普通历史正文、登记路径和项目名可能以明文保存，请勿提交到 Git。
2. 把快速开始中的 `demo` 换成稳定的项目名，`--path` 指向下表中的目录。每个根登记一次。项目名决定查询范围，不能替代文件权限。先用 `root list` 核对登记，再扫描。
3. 日常按 `scan → search → context` 操作。需要持续采集时，在另一个终端运行 `chm --state-dir "实际状态目录" --json memory watch`。它会扫描该状态目录的所有登记根，默认每 30 秒全扫一次。按 Ctrl+C 停止，添加新根后重启监听。
4. 要让其他工具在新任务中自动复用这些记忆，按[三宿主接入指南](docs/shared-recall.md)把工作目录映射到项目，再为需要召回记忆的工具启用插件或钩子。

下表列出 CHM 能从各工具读取或写回的文件。作为接收方，三个工具都可以通过插件或钩子使用获准共享的记忆。例如，Codex 可以召回 DSH 的项目笔记，同时保持自己的原生记忆正文密封。

| `--harness` | `--path` 指向哪里 | 能做什么 |
| --- | --- | --- |
| `dsh` | 项目下的 `.dsh/memory/` | 只读第一层 topic Markdown。索引、个人资料和日期日志只列清单 |
| `claude` | Claude 项目记忆目录或单独的测试目录 | 默认读取 `shared.md`，可选只读 `MEMORY.md` 和第一层主题。仅可回写显式绑定并独占的同项目 `shared.md` |
| `codex` | `$CODEX_HOME/memories/` | 只读指定手册、摘要和原始记录。需要密钥，正文不进入普通检索和上下文导出。可单独批准提取固定短句 |

管理器只扫描已登记的目录。未知格式标为 `inventory-only`，不导入正文。Codex 目录可能包含多个项目的记录，登记时指定项目不会按线程过滤。先核对[支持的文件和真实宿主验证范围](docs/adapter-support.md)及[密钥要求](docs/cli-reference.md#本地扫描和检索)。

## 常见问题

表中的 `memory …` 是子命令。排查时保留原来的 `chm --state-dir "$state" --json` 前缀，并把 `demo` 换成已登记的项目名。

| 现象 | 下一步 |
| --- | --- |
| 搜索为空 | 核对 `--state-dir`、项目名和 `root list`。运行 `scan` 后用 `memory list --project demo` 检查 `indexed`，并确认文件名受支持 |
| `stale-version` | 重新搜索和审阅，按新版本导出。不要直接去掉版本检查 |
| `capture-not-clean` | 用 `memory root status --project demo` 查找异常根，恢复访问后重新扫描。有待投递记录时先看[监听与恢复](docs/cli-reference.md#监听与离线恢复) |
| `key-unavailable` | 已有库请恢复原密钥。新库采集敏感内容前需配置密钥，CLI 不会自动创建系统凭据。见[管道传入密钥](docs/cli-reference.md#本地扫描和检索)和[系统凭据库测试](docs/system-keys.md) |
| `open-conflict` 或目标被外部修改 | 先重新扫描并查看 `memory conflicts list`，按[冲突裁决步骤](docs/cli-reference.md#冲突裁决与中央合并)复核后再预览 |
| 发布成功但新会话没有正文 | 查看 `memory load-status --project demo` 的三个独立状态。需要立即使用时，审阅 `context` 输出并手动提供给会话 |

## 继续阅读

- [命令参考与恢复流程](docs/cli-reference.md)涵盖合并、审计、敏感快照和各命令的参数。也可运行 `chm memory --help` 或 `chm memory context --help`。
- 接入多个 Agent 时，先看[签名授权](docs/agent-feedback.md)、[可恢复的 Node.js 发送端](docs/durable-feedback.md)、[终止与备份对账](docs/feedback-termination.md)和[派生记忆的授权范围](docs/derived-feedback.md)。
- [检索效果评测](docs/utility-benchmark.md)和[集成评审](docs/m9-m12-integration.md)介绍默认检索与混合检索实验的差异。
- 参与开发请先读[初始化指南](INITIALIZE.md)、[开发交接](handoff.md)和[新会话开发流程](Process.md)。
