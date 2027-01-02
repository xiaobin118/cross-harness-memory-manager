# 从 Windows 管理 WSL 里的记忆

## 在 Windows 本地库直接管理 WSL 来源

Windows CHM 可以只读采集 WSL 文件。目录登记、历史、索引、密钥和整理策略都保存在 Windows 侧。只需要系统的 WSL 和可访问的发行版。Linux 里无需安装 CHM、Python、模型或后台服务。

1. 打开 Windows 桌面端，点击「接入 WSL 来源」，选择受信任的 Windows 本地 CHM 状态目录。可选一个空文件夹。已有库请先[备份](feedback-termination.md)。已打开本地库时，直接点侧栏底部的同名按钮。
2. 选择发行版。可以留空 DSH 项目目录，从默认用户主目录向下查找两层。工作区较深时可直接填 `~/work/repo`。点击「查找记忆」。只读取文件名和元数据，不登记目录或导入正文。
3. 核对发行版、完整 Linux 路径和可采集数量。勾选**同一项目**的来源，输入新项目名或选择已有 Windows 项目。点击「登记并扫描」。这一步会采集该项目全部已登记来源，包括此前批准的 Windows 目录。
4. 之后仍打开同一个 Windows 库。用「扫描项目」读取变更，「根目录」核对发行版与采集状态，「记忆库」搜索和查看历史版本号，「记忆整理」复核重要性和休眠策略。没有会话或工具证据时加载状态保持未知。界面刷新只重读库。

| 来源 | 默认查找位置 | 采集边界 |
| --- | --- | --- |
| DSH | 工作区内的 `.dsh/memory` | 读取项目 topic Markdown，用户级 `~/.dsh/memory` 仅清点 |
| Claude Code | `~/.claude/projects/*/memory` 和显式指定的额外目录 | 桌面登记默认读取 `shared.md`。可用 CLI [按目录开启原生读取](adapter-support.md#claude-原生记忆) |
| Codex | `~/.codex/memories` | 受支持文件密封保存，界面仅提供元数据。确认目录是否跨越多个项目 |

新库首次选择 Codex 时需要另行勾选同意在 Windows 凭据管理器创建密钥。已配置的库沿用原有密钥。管道密钥库请用 CLI。切勿为已有密封数据重新生成密钥。创建密钥与登记分开执行，若随后采集失败，已创建的密钥会保留。

### PowerShell

以下命令假定 `chm.exe` 已加入 PATH。使用便携版时，在解压目录打开 PowerShell 7，把 `chm.exe` 换成 `.\chm-sidecar.exe`。

```powershell
$state = Join-Path $env:LOCALAPPDATA 'CHM\orchard'
chm.exe --json memory wsl-list
$source = @('--wsl', 'Ubuntu', '--workspace', '~/work')
$view = chm.exe --json memory discover @source | ConvertFrom-Json
$view.discovery.candidates | Format-List harness, path, access, supported, inventory_only, id
```

先检查 `$view.discovery.warnings` 和 `$view.discovery.truncated`。需要时用 `--wsl-home /home/alex` 指定绝对主目录，或用 `--claude-memory ~/custom/memory` 添加 Claude 目录。默认不加载交互式 shell 配置。路径支持 Linux 绝对路径、`~/` 和同一发行版的 WSL 共享路径。首次批准 Codex 且新库没有密钥时，单独执行 `chm.exe --state-dir $state memory init-system-key`。

```powershell
$id = Read-Host '粘贴已确认目录的完整 ID'
chm.exe --state-dir $state --json memory agent manage --project orchard @source --accept $id
chm.exe --state-dir $state --json memory root list
chm.exe --state-dir $state --json memory scan --project orchard
chm.exe --state-dir $state --json memory search --project orchard orchard
```

首次登记可重复传 `--accept ID`。发行版和目录身份会在登记前复核。候选过期时重新查找。请勿把 Windows 的 SQLite 状态目录放到 WSL 共享盘。WSL 共享目录不接受 Windows 的回写绑定，避免 Windows 文件替换操作改变 Linux 权限。此模式不会自动安装宿主钩子、同步数据库或让 Linux 会话主动查询 Windows 库。

### 复验 Windows 直连

按[桌面构建步骤](../desktop/README.md)准备同版本 sidecar、test_bridge 和前端后，在 Windows 的 `desktop` 目录执行。测试需要发行版中有 Python 3 来生成临时样本。只替换系统目录选择器和 IPC 传输，复用真实 Rust 分发、Windows CHM 和 Ubuntu 共享。

```powershell
$env:CHM_TEST_WSL = 'Ubuntu'
$env:CHROMIUM_CHANNEL = 'msedge'
npm.cmd test -- --workers=1 --grep "Windows library manages"
```

**Fixture 解析通过**。本机 Windows x64 发布版直接读取 Ubuntu WSL2 临时目录中的 DSH topic。用 rename 替换文件后再次扫描，来源 ID 和记忆 ID 保持不变，两个版本均无采集缺口。按版本读取 v2 得到完整正文。见[实际扫描与上下文 JSON](windows-wsl-sources.json)。桌面测试另覆盖 Windows 与 WSL 混合检索、Claude 独立文件、Codex 密封和越界链接。

**真实 harness 加载尚未验证**。本次测试没有启动真实宿主会话，未改动个人记忆或真实凭据。下文的 Linux 独立库使用另一条链路。

## 单独打开已有 Linux 库

以下步骤适用于希望库、凭据与回写都留在发行版中的用户。切换发行版相当于切换环境。Windows 本地库、Ubuntu 和 Debian 的库各自独立。

### 准备 Linux CLI

1. 在 Windows PowerShell 运行 `wsl.exe --list --quiet`，确认发行版名称。下文使用 `Ubuntu`。在该发行版的默认用户下安装可信的 Linux 版 CHM，建议与 Windows 版本来自同一提交。桌面端只使用这个用户的 `~/.local/bin/chm`。
2. 使用 Linux 文件系统中的私有目录存放状态和项目，避免把 SQLite 库放在跨系统共享目录。已有库请先[停机备份](feedback-termination.md)。打开状态目录可能自动升级旧库。
3. 在 Ubuntu 终端里运行以下命令。已有同名程序时先检查来源和版本，再决定是否替换。

使用预编译的 Linux x64 程序时，把第一行换成解压后的实际路径。只在与构建兼容的 x86_64 Linux 环境使用，并先核对交付的 SHA-256。

```bash
bin='/mnt/c/Downloads/chm'
mkdir -p "$HOME/.local/bin"
if [ ! -e "$HOME/.local/bin/chm" ]; then
  install -m 755 "$bin" "$HOME/.local/bin/chm"
fi
"$HOME/.local/bin/chm" --version
```

也可以在 WSL 内从[当前分支](../README.md#构建-cli)构建。运行 `cargo +stable build --release --locked`，将上面第一行改为 `bin="$PWD/target/release/chm"`。若只用命令行，可跳过安装，选定可信的绝对路径后使用 `chm.exe wsl -d Ubuntu --cli /opt/chm/bin/chm -- --version`。

### 从 PowerShell 发现并管理

下面假定已将 Windows CLI 放在当前目录。用便携版时把第一行改成 `$chm = '.\chm-sidecar.exe'`。请替换发行版名、Linux 用户名、状态和项目路径。所有 CHM 参数放在分隔符 `--` 之后，均按 Linux 路径解释。建议用 PowerShell 7。

```powershell
$chm = '.\chm.exe'
$guest = @('wsl', '--distribution', 'Ubuntu', '--')
$state = '/home/me/.local/state/chm'
$repo = '/home/me/work/orchard'
$memory = $guest + @('--state-dir', $state, '--json', 'memory')
& $chm @guest --version
& $chm @memory discover --workspace $repo --depth 0
```

发现只看元数据。核对 `discovery.candidates` 中的来源、目录和支持数。DSH 使用工作区里的项目 topic，Claude Code 支持独立的 `shared.md`，Codex 保持只读和密封。默认检查发行版用户的标准目录。Windows 启动器不加载交互式 shell 配置，未从 Windows 传入 `WSLENV`。若宿主目录只在 shell 启动脚本中重定向，建议在对应 WSL 终端内先用 Linux CLI 登记，再从 Windows 刷新。可用 `--claude-memory /absolute/path` 补充 Claude 目录。

确认项目归属后再登记。将下面的占位符替换为刚确认的完整候选 ID。可重复使用 `--accept`。后续刷新无需再传目录和候选 ID。

```powershell
& $chm @memory root list
& $chm @memory agent manage --project orchard --workspace $repo --depth 0 --accept 'APPROVED_ID'
& $chm @memory agent manage --project orchard
& $chm @memory diagnose --project orchard
& $chm @memory search '缓存' --project orchard
& $chm @memory load-status --project orchard
```

当前 Agent 可以按[管理步骤](environment-discovery.md)使用上述前缀。批准采集不授权回写。需要发布时先核对目标和差异，另行确认后再执行 [apply 和撤销](../README.md#回写与撤销)。不要把密钥或受限正文粘贴进对话。

### 打开桌面端

点击「选择状态目录」或「切换目录」，在原生目录选择器里输入已存在的 Linux **状态目录**，例如 `\\wsl.localhost\Ubuntu\home\me\.local\state\chm`。也支持 `\\wsl$\Ubuntu\home\me\.local\state\chm`。不要选择某个宿主的记忆根。侧栏会显示发行版和 Linux 路径，随后可搜索、重新扫描、审阅冲突、预览回写和撤销。切换目录后需要重新预览。

桌面端通过随包的 Windows CLI 启动系统 `wsl.exe`，固定选中发行版并以默认用户运行 Linux CHM。没有网络监听或额外服务。缺少程序、库已消失或协议不匹配时会停止操作。请勿尝试直接把 WSL 共享路径当成 Windows CLI 的本地 `--state-dir`。

### 让 WSL 里的宿主使用同一份记忆

按[共享召回指南](shared-recall.md)在 Linux 状态目录内维护 `recall.json`，其中工作目录使用 `/home/me/work/orchard` 这类 Linux 绝对路径。宿主钩子也使用该发行版内的 Linux 可执行文件和状态目录。用下面的 Windows 命令检查项目映射和版本。

```powershell
'orchard' | & $chm @memory recall --cwd $repo --query-stdin
```

管理员配置、会话钩子和写入授权不会随连接自动生效。一次 CLI 召回只证明该任务可以获得上下文。真实宿主是否加载还需检查新会话的请求或工具读取证据。

### 连接失败时

| 症状 | 处理 |
| --- | --- |
| `wsl-unavailable` | 核对系统 WSL 功能和发行版名。启动器不会尝试默认发行版或 Windows 库。 |
| `wsl-cli-unavailable` | 核对发行版默认用户、Linux 程序路径、执行权限和架构。 |
| `wsl-invalid-path` | CLI 里用 Linux 绝对状态路径，Windows 目录选择器里用完整 UNC 路径。 |
| `wsl-state-unavailable` | 在所选发行版确认目录仍存在且该用户能访问。 |
| `key-locked` 或 `key-unavailable` | 密封内容由 Linux 用户的 Secret Service 管理。WSL 的非交互会话可能无法访问已解锁的服务。管道密钥库必须用 CLI 和可信调用方的 32 字节二进制 stdin，桌面端不会代存密钥。 |
| `invalid-arguments` 或 `cli-protocol` | 核对 Linux CHM 版本，旧程序可能不支持现有目录检查或受保护的回写参数。 |

### 用临时项目复验

在 Windows 仓库根目录运行。验收脚本只使用新建的 `/tmp/chm-wsl.*` 目录，结束后删除该目录。它通过 `--home` 指定临时工作目录、HOME 及三个宿主位置，该选项要求同时提供 `--cli`。这仅隔离路径，不能隔离系统凭据服务，所以测试使用临时二进制密钥。

```powershell
pwsh -NoProfile -File scripts/compat/wsl-management.ps1 -Chm ./target/release/chm.exe -Distribution Ubuntu -LinuxChm /home/me/.local/bin/chm
```

### 验收记录

- **Fixture 解析通过**。[Windows → Ubuntu 24.04 WSL2 管理实测](wsl-management.json)使用两端 x64 发布构建。4 个候选中选择 3 个，保留 DSH 个人目录为清单。项目 topic 更新后保持两个 ID，版本由 1 升至 2。中文搜索与任务召回返回 v2，未映射目录无命中，Codex 正文保持密封。独立目标通过预览、回写和撤销。
- **桌面桥接通过**。用合成的中文含空格路径调用桌面 Rust 分发器。测试临时指定了 Linux 程序和 HOME，Windows 配套程序、WSL、Linux CLI 和数据库均真实运行。桌面检索和 CLI 都显示 `81597417f86d73a4fb3c7c51ac4de168`、v1，正文一致。另在 Edge 测试了切换发行版和错误提示。系统目录选择器中的 WSL 共享交互尚未实测。
- **真实 harness 加载已验证的范围**。另用 Linux 发布版跑通 [WSL2 中的 DSH 与 Mnemon](recall-mnemon-wsl.json)，检查新会话首轮请求中的 v1、v2 完整正文。模型由回环服务模拟。Windows 管理探针没有启动三个真实宿主。WSL 内 Claude Code、Codex 新会话加载以及[独立 Linux 内核验收](native-linux-recall.md)仍需分别验证。
