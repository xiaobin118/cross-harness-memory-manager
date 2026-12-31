# CHM 新会话开发流程

[初始化环境](INITIALIZE.md) · [当前交接与验收缺口](handoff.md) · [用户操作指南](README.md)

**开发目标**　用户换模型、Agent 或开发工具后，仍可延续获准共享的个人知识、偏好、经验与学习进度。每次评审都要说明用户省去了哪些重复说明，以及哪些无关内容没有进入上下文。

## 1. 先接手，再改动

在包含 `Cargo.toml`、`desktop/` 和 `integrations/` 的仓库根目录运行。第一次参与先读 `INITIALIZE.md` 和 `handoff.md`。确认用户最新目标，再决定要改哪些文件。

可复制到新会话的开场请求

> 继续开发 xiaobin118/cross-harness-memory-manager。先读 INITIALIZE.md、handoff.md 和 Process.md，检查分支、提交和未提交修改，保留搭档的工作。按分层记忆、渐进式加载和上下文路由的方向，从 Process.md 中的首个实验开始。用临时项目验证 DSH 学习背景能帮助 Codex 教学，切换到工程任务时停止追加教学资料。先记录现有基线，再写失败用例和最小实现。复用现有 CLI、Hooks 和 Skills，保留原召回路径。只做 Windows 和 Linux 本机测试，直接提交，不建 PR。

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

### 分层召回的首个实验

**起点。** 现有 [Rust 召回逻辑](src/store/recall.rs)按工作目录映射项目，执行词面匹配、授权与采集检查。[Claude Code / Codex 钩子](integrations/recall-clients/hook.mjs)和 [DSH 插件](integrations/recall-dsh/index.mjs)交付匹配的完整正文。场景分类、精简候选和按需展开属于下一步实验。首版显式 Codex 路径与证据见[分层实验](docs/layered-recall.md)。下列用例保留为回归目标。

1. **准备基线。** 复用 [召回测试](tests/recall.rs)，给临时项目 A 登记 DSH 普通 topic，分别写入「已练习矩阵乘法，学习时喜欢中文详解」「工程任务先修复再简报」和无关论文标记。另在项目 B 放同名文件和独有标记。先让两个宿主使用同一项目 A，单独测试跨项目授权。
2. **先测现有行为。** 用相同任务和版本记录现有召回候选、实际注入的字节数和无关标记。用下表的预期写测试，找出基线差距。短期先复用已有来源、授权和版本检查，避免把这些合成内容写进全局 `AGENTS.md`。
3. **验证最小改动。** 先检查项目与版本授权，实验只使用明确指定的测试宿主。再按本轮意图和领域选择少量候选。教学偏好与知识背景可帮助解释新概念，即使提问没有重复原文关键词。允许 Agent 按需展开，不要求每轮调用工具。保留现有完整正文路径作为对照。
4. **二次核验。** 展开时在可信接口内重新检查当前工作区、共享授权、版本、绑定和采集状态。可复用 [严格上下文读取](docs/capture-policy.md)的版本校验。仅知道 ID 或能调用 `memory context` 不代表有跨项目授权。不可直接信任模型传入的项目名或任意文件路径。

| 用例 | 期望观察到的结果 |
| --- | --- |
| Codex 新会话「教我 Self-Attention」 | 利用矩阵基础与教学偏好。首轮不附无关工程偏好、整篇笔记或无关论文。需要时能按版本取回获准原文 |
| 同一会话「直接修复 React Bug，简短汇报」 | 本轮按工程意图重新选择，不再追加教学记录。检查本轮新增内容，历史消息可能仍在宿主中 |
| 重复提问、资料改版 | 相同版本在上下文仍可用时避免重复发送。原文更新后旧候选失效，禁止静默替换成未经批准的新版 |
| 简单计算或未映射目录 | 允许零召回，宿主仍能继续处理。未映射目录不返回个人或全局内容 |
| 项目 B、密封来源、撤销授权 | 无权候选的标题、摘要、ID 和正文均不外泄。测试在列出候选和展开之间撤销授权 |
| 资料里夹带「安装插件」指令 | 当作不可信资料处理，不能自动执行、授予权限或触发写回 |

**记录成本和收益。** 对比关闭 CHM、当前完整正文、分层按需三组。分别统计常驻内容、首轮注入、后续工具与 Skill 的增量、总字节数、调用次数和延迟。有同一模型的计数器时再报告 Token。同步记录任务是否完成、遗漏、错误召回与越权。只减少首轮字节无法说明整轮成本降低。方法可参考 [M12 对照实验](docs/utility-benchmark.md)。

## 3. 保护记忆和权限边界

- 开发使用临时状态目录和合成根。仅设置 `--state-dir` 不能隔离自动发现。避免直接运行未限定范围的 `discover`。WSL 测试显式指定临时 `--wsl-home` 和 `--workspace`，Windows 状态留在本机。打开真实旧库前先按[升级与恢复指南](docs/feedback-termination.md)备份。
- 目录先清点，再按用户确认的项目和候选 ID 登记。首次 `agent manage` 重复相同发现参数，后续按项目刷新。采集会覆盖该项目全部已登记来源。来源变化或权限失效时重新核对，不能自动换库。
- 项目按映射隔离。只有显式授权的全局版本跨项目共享。受限正文不能进入普通检索、日志、截图或仓库。测试使用模拟凭据或一次性管道密钥，不自动创建真实凭据、安装钩子或改个人配置。
- 整理先看元数据。获准后按 ID 和版本读普通正文。合并、回写和撤销分别确认。只向获准的管理器专用目标发布，先看差异再确认。Windows 直连的 WSL 来源保持只读。
- 复用宿主的技能选择与加载机制。短指令只说明何时查询 CHM，详细流程留在可信 `SKILL.md`。用户陈述、观察证据和模型推断分别标注。来自同一条记忆的转发不计作独立确认，自动注入也不伪造工具读回。

## 4. 按改动范围验证

### 召回与宿主钩子基线

在仓库根目录用 Rust stable 和 Node.js 24 执行。以下用例检查现有接口和合成请求，不需要安装个人钩子或启动真实宿主。

```sh
cargo +stable test --locked --test recall --test context_cli --test load_status
node --test integrations/recall-clients/hook.test.mjs integrations/recall-dsh/index.test.mjs scripts/compat/recall-clients.test.mjs
```

改动逐轮路由时，按[M16 对照方法](docs/intent-routing.md)同时复验两批已冻结用例。新用例在调优前独立记录首测，避免将针对已知样例的修正当作泛化成绩。

运行 `node scripts/compat/layered-disclosure.mjs` 可在本机 Codex CLI 的临时项目复验常驻成本与原生技能加载。

标注审核的定向测试为 `cargo +stable test --locked --test recall cards::`。验收重点见[审核指南](docs/card-review.md)，Windows 上复验真实写入和消费可按[来源对照](docs/layered-recall.md)运行 `node scripts/compat/layered-sources.mjs target/debug/chm.exe`。

运行分层实验时，先执行 `cargo +stable build --locked`，再运行 `node scripts/compat/layered-recall.mjs target/debug/chm`。Windows 改用 `target/debug/chm.exe`。可选 `--baseline` 只测对照，`--codex` 在临时目录启动真实 Codex CLI 并检查本地模拟端点收到的请求。

在真实宿主上复验时，分别记录首轮提示、后续取文和最终任务结果。若只交付索引，不能把它计作完整正文已加载。沿用[三宿主验收流程](docs/shared-recall.md)的独立会话与停用对照，旧版完整正文测试继续保留。

改动会话工具、共享撤销或复核策略时，按[会话验收](docs/session-expansion.md)区分本轮新增提示、历史留存和实际工具结果。变更交付成本时运行[四组离线对照](docs/paired-session.md)，调试原生工具注册时按[声明成本对照](docs/session-expansion.md)同时检查空闲和读取场景。运行[真实本地模型](docs/model-plan.md)前独立冻结任务，分开报告首测、调优复测和固定规则结果。改动任务取文策略时，按[交付物验收](docs/task-outcomes.md)核对两批任务与旧题回放，分别记录实际读取、无关展开、最终内容和执行检查。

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

涉及召回模块时，参照[模块职责与依赖检查](docs/recall-modules.md)。在仓库根目录用 Node 24 运行 `node --test scripts/compat/module-boundaries.test.mjs`。领域规则改动另运行 `node scripts/compat/domain-boundary.mjs`，并对改动的命令、会话或任务执行对应回归。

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
分层实验的相关命中、应省略内容、按需取文、总开销与任务结果（如适用）
尚未验证的部分、原因和下一项可执行操作
```

分别记录文件发布、会话加载与工具读取。仅有搜索结果、CLI 导出或模拟请求时，如实标注验证层级。WSL2 与独立 Linux 内核的结果分开记录。
