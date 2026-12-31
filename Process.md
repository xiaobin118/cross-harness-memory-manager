# CHM 新会话开发流程

[初始化环境](INITIALIZE.md) · [当前交接与验收缺口](handoff.md) · [用户操作指南](README.md)

## 1. 先接手，再改动

在包含 `Cargo.toml`、`desktop/` 和 `integrations/` 的仓库根目录运行。第一次参与先读 `INITIALIZE.md` 和 `handoff.md`。确认用户最新目标，再决定要改哪些文件。

可复制到新会话的开场请求

> 在 xiaobin118/cross-harness-memory-manager 继续开发。先读 INITIALIZE.md、handoff.md 和 Process.md，检查分支、最近提交和未提交修改，保留搭档的工作。说明已验证范围，再按本次目标推进。只用临时项目和合成数据。本次目标为〔填写具体行为和验收条件〕。

```sh
git rev-parse --show-toplevel
git remote get-url origin
git status --short --branch
git diff --stat
git diff --cached --stat
git branch -vv
git log -5 --oneline --decorate
```

- 目标仓库是 `xiaobin118/cross-harness-memory-manager`。已有分支或未提交修改时，先分清搭档正在做什么，保留暂存区、未跟踪文件和用户改动。不要直接重置、清理或重复合并旧功能。
- 需要核对远端时运行 `git fetch origin`。若从零开始且工作区干净，切到 `main`，执行 `git merge --ff-only origin/main`，再用 `git switch -c dev/<主题>` 创建分支。若历史已分叉，先检查差异。
- 当前协作范围为 Windows 和 Linux，本机验收。未获新的授权时不启动 GitHub Actions，不安排 macOS 验收。用户要求并行时按文件划分职责，由一个人负责最终集成和推送。

## 2. 找到改动入口

| 要处理的问题 | 先看代码 | 对应验证 |
| --- | --- | --- |
| 宿主格式、身份、目录确认 | [adapter](src/adapter/mod.rs)、[discovery](src/discovery.rs)、[registry](src/registry.rs) | `adapters`、`discovery` |
| Windows 读 WSL 文件 | [发行版与路径](src/wsl_sources.rs)、[目录选择](desktop/src/WslSources.tsx)、[原生命令](desktop/src-tauri/src/bridge.rs) | `wsl`、[跨系统桌面测试](desktop/tests/desktop.spec.ts) |
| 调用已有 Linux 库 | [Windows 转发器](src/wsl.rs)、[共享路径解析](src/wsl_path.rs) | [独立 Linux 库探针](scripts/compat/wsl-management.ps1) |
| 版本、冲突、投递与回写 | [采集](src/collector.rs)、[对账](src/reconcile.rs)、[发布](src/projection.rs) | `cli_loop`、`projection_guard`、`recovery_cli` |
| 项目召回、加载证据和整理 | [召回](src/store/recall.rs)、[加载诊断](src/store/load_status.rs)、[整理](src/store/load_status/curation.rs)、[分析](src/analysis.rs) | `agents`、`recall`、`load_status` |
| 宿主实际使用 | [接入代码](integrations/)、[Agent 操作指南](integrations/skills/chm-memory/SKILL.md) | [共享召回](docs/shared-recall.md)、[独立 Linux 验收](docs/native-linux-recall.md) |

先用最小合成样本复现，再补回归测试。桌面通过 Tauri 调用同版本的 CLI，身份、版本与授权判断沿用 Rust 实现。新增依赖前先看现有适配器、组件和上游项目能否复用。

## 3. 保护记忆和权限边界

- 开发使用临时状态目录和合成根。仅设置 `--state-dir` 不能隔离自动发现。避免直接运行未限定范围的 `discover`。WSL 测试显式指定临时 `--wsl-home` 和 `--workspace`，Windows 状态留在本机。打开真实旧库前先按[升级与恢复指南](docs/feedback-termination.md)备份。
- 目录先清点，再按用户确认的项目和候选 ID 登记。首次 `agent manage` 重复相同发现参数，后续按项目刷新。采集会覆盖该项目全部已登记来源。来源变化或权限失效时重新核对，不能自动换库。
- 项目按映射隔离。只有显式授权的全局版本跨项目共享。受限正文不能进入普通检索、日志、截图或仓库。测试使用模拟凭据或一次性管道密钥，不自动创建真实凭据、安装钩子或改个人配置。
- 整理先看元数据。获准后按 ID 和版本读普通正文。合并、回写和撤销分别确认。只向获准的管理器专用目标发布，先看差异再确认。Windows 直连的 WSL 来源保持只读。

## 4. 按改动范围验证

### Rust 快速检查

从仓库根目录运行。下面的测试覆盖身份、CLI 闭环、发现、WSL、Agent 和召回。涉及其他模块时按上表补测。

```sh
cargo +stable fmt --check
cargo +stable test --locked --test adapters --test cli_loop --test discovery --test wsl --test agents --test recall
```

完整回归在相应平台运行 `cargo +stable test --locked --no-fail-fast` 与 `cargo +stable clippy --locked --all-targets -- -D warnings`。缓存齐全时可离线执行。单独列出忽略项，尤其是[系统凭据测试](docs/system-keys.md)。纯文档修改核对链接、文件名大小写和命令即可。

### Windows 桌面与真实 WSL 共享目录

使用 PowerShell 7、Rust stable、Node.js 24 和 Edge。以下示例从仓库根目录开始。首次准备或锁文件变化时在 `desktop` 内执行 `npm.cmd ci`。将 Ubuntu 换成已安装、有 Python 3 的测试发行版。Python 在此只负责创建临时 Linux 样本。

```powershell
Set-Location desktop
npm.cmd run sidecar
npm.cmd run build:web
cargo +stable fmt --manifest-path src-tauri/Cargo.toml --check
cargo +stable test --locked --manifest-path src-tauri/Cargo.toml
cargo +stable build --locked --manifest-path src-tauri/Cargo.toml --example test_bridge
$env:CHROMIUM_CHANNEL = 'msedge'
$env:CHM_TEST_WSL = 'Ubuntu'
npm.cmd test -- --workers=1 --grep "Windows library manages"
Set-Location ..
```

完整桌面回归在 `desktop` 内用 `npm.cmd test -- --workers=1` 替换最后一条测试命令。先完成构建再跑 Playwright，避免打包并发重写 `dist`。本地语义测试依赖另行配置的 [Python 与模型](desktop/README.md)。不设置 `CHM_TEST_WSL` 时，真实 WSL 用例会跳过。

验收时检查 DSH 文件经 rename 更新后两个 ID 不变、版本递增，跨项目同名文件保持隔离。比较桌面与 CLI 的版本和正文，确认 Codex 只显示受限元数据。对照[合成样本记录](docs/windows-wsl-sources.json)时只比较行为，新目录会生成不同 ID。

## 5. 交付和下次交接

1. 核对 `git status --short --branch` 与 `git diff --check`。逐个暂存本次文件，复核 `git diff --cached --stat` 和 `git diff --cached --check`。按用户偏好直接提交，不创建 PR。
2. 当任务包含合入主分支时，先重新获取远端引用，确认测试通过、工作区干净且没有未审阅提交。优先快进合并，正常推送。用 `git rev-list --left-right --count main...origin/main` 和 `git ls-remote --heads origin main` 核对结果。保留搭档分支，避免强推。
3. 更新 [handoff.md](handoff.md) 顶部的最新功能基线、已完成内容、未决问题和下一步。保留历史记录。只有实际工作方式改变时才更新本文件。

交接报告可沿用下列格式。

```text
分支与提交（含是否已推送）
本轮实际改动和用户入口
执行的命令、平台、通过和跳过项
Fixture 解析通过的范围及证据路径
真实 harness 加载已验证的范围、宿主版本及证据路径
尚未验证的部分、原因和下一项可执行操作
```

分别记录文件发布、会话加载与工具读取。仅有搜索结果、CLI 导出或模拟请求时，如实标注验证层级。WSL2 与独立 Linux 内核的结果分开记录。
