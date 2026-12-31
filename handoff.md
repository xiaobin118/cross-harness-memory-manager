# CHM 开发交接

**新会话从这里开始。** 先读[初始化指南](INITIALIZE.md)，再按[开发流程](Process.md)核对工作区。下面的提交和测试数字是最近一次功能交付的记录。以当前 Git 状态判断是否已有后续工作。

## 已交付到 main

`xiaobin118/cross-harness-memory-manager` 的 `dev/windows-wsl-sources` 已快进合入并推送至 `main`。功能基线为 `644c3d7`，包含 Windows 采集与凭据初始化 `21e6fcd`、桌面入口 `029e805` 和端到端验证 `644c3d7`。无需再次合并该分支。中央库沿用 **schema v7**。

用户要在 **Windows 的 CHM 窗口和本地库** 中直接管理 WSL 内的宿主记忆。Windows 与 WSL 来源可由用户明确选入同一项目。两条入口都要保留。

| 用户要做的事 | 从哪里进入 | 数据和权限归属 |
| --- | --- | --- |
| 把 WSL 文件接入 Windows 库 | 首页或侧栏「接入 WSL 来源」→ 选择发行版 → 查找记忆 → 勾选同一项目的目录 → 登记并扫描 | Windows 持有状态、版本、索引和凭据。WSL 原文件只读，无需 Linux CHM |
| 继续管理已有独立 Linux 库 | 「选择状态目录」打开 WSL 的 Linux 状态目录，或用 `chm.exe wsl -d Ubuntu -- …` | 发行版默认用户的 `~/.local/bin/chm` 操作 Linux 库和凭据。两个库不会自动同步 |

「刷新」只重读库，「扫描项目」才会采集这个项目里全部已登记来源的后续变化。直接接入支持 DSH 项目 topic 和 Claude 独立 `shared.md`。DSH 用户级目录与未知格式仅清点。Codex 受支持文件密封保存，界面只展示元数据。新库创建系统密钥需要单独同意。详见[两种操作路径](docs/wsl.md)和[桌面截图](desktop/screenshots/wsl-sources.png)。

**同一台开发机续接时**，本次工作区的仓库位于 `work/chm/`，交付文件位于工作区的 `outputs/CHM-Windows-WSL/`。其中 `Local/Start-CHM.cmd` 使用本机已有的整理模型，`verification.json` 保存发布版实测结果。新克隆不带这些本地产物，可按[桌面构建说明](desktop/README.md)重新构建。

## 证据与边界

| 验收项 | 上一轮实际结果 |
| --- | --- |
| Fixture 解析通过 | [Windows 发布程序读取 Ubuntu WSL2 临时样本](docs/windows-wsl-sources.json)。中文路径下用 rename 替换 DSH topic 后，`source_id`、`memory_id` 不变，v1 → v2，两次均无采集缺口。按 v2 取回完整正文 |
| 桌面和 CLI 联调通过 | [桌面测试](desktop/tests/desktop.spec.ts)使用真实 Windows CLI、Rust 分发器与 WSL 共享目录，替换系统选择器和 IPC 传输。覆盖 Windows 与 WSL 混合检索、Codex 密封、越界链接和目录替换 |
| 本地回归通过 | Windows Rust 263 项，Ubuntu WSL2 Rust 256 项，各另有 1 项真实凭据测试被忽略。Tauri 5 项，Edge 13 项。Windows 安装包内容已核验，构建未签名 |
| 真实 harness 加载已验证的范围 | 既有 [Windows 三宿主请求](docs/shared-recall-windows.json)、[Windows Mnemon](docs/recall-mnemon-windows.json) 和 [WSL2 DSH 与 Mnemon](docs/recall-mnemon-wsl.json) 各有独立记录。最新 Windows 直连测试未启动真实宿主，不能据此认定 WSL 会话已加载或已读回 |

## 下一会话建议

没有待合并的功能提交。若用户继续推进 WSL，建议优先复验以下两项。它们是待验证的建议，尚未排入新的开发里程碑。

1. **原生窗口复验。** 在隔离 Windows 测试环境，从空文件夹经系统选择器接入临时 Ubuntu 来源。重启桌面后确认同一 Windows 库仍能重扫，GUI 与 CLI 的 ID、版本一致。此前的[原生窗口验收](desktop/README.md#windows-原生窗口实测)覆盖本地项目。安装、卸载及数据保留仍见[集成评审](docs/desktop-recall-review.md)。
2. **核对宿主消费路径。** 从 Windows 库采集 WSL 的 v1、v2 后，分别在获准接入的宿主新会话中检查请求正文或成功的工具读回，记录宿主运行在哪一侧。接入来源不会自动安装钩子或把 WSL 工作目录映射到 Windows 库。如果需要 Linux 会话直接查询 Windows 库，先明确跨系统调用和项目映射方案。保留[独立 Linux 验收入口](docs/native-linux-recall.md)。

## 其他已集成功能

[主动整理](docs/memory-curation.md)支持按版本固定、闲置 1 至 30 天后暂停自动召回和反馈排序。休眠可恢复，原文保留。使用次数取自有效签名的工具读回。可选 Python 工具只分析明确授权的普通版本，相似度不能授权合并。

[三宿主召回](docs/shared-recall.md)按受信任的 `recall.json` 映射项目，只有显式批准的全局版本跨项目共享。桌面端复用同版本 CLI，修改整理策略不会自动批准工作区、全局版本或钩子。回写和撤销均先核对 `projection diff`，再经用户确认执行 `apply --require-exportable`。

## 历史里程碑 M9–M12

M9–M12 已合入主分支。M10 将中央库升级到 **v7**。首次打开旧库前请阅读[停机、备份、升级与恢复对账](docs/feedback-termination.md)。以下旧版本号与测试数字仅代表当时的验收。

1. [M9 采集与版本约束](docs/capture-policy.md)保留交互式取最新版的方式。自动化交接可在整批导出前核对每项版本、绑定及采集状态。独立项目可在一个根离线时继续推进。
2. [M10 终止协议](docs/feedback-termination.md)要求管理方核准原待发帧摘要。明确区分已接收、已终止和应重试。先用双方游标核对备份时间差。
3. [M11 派生来源](docs/derived-feedback.md)在已批准的合并结果发布并完成重扫后重新检查父版本及目标授权。签名只能证明报告来源。相应父条目不会继承子条目的会话次数。
4. [M12 效果评测](docs/utility-benchmark.md)在合成快照上运行五组配对任务。保留 FTS5 默认行为，字符 TF-IDF 只用于评测。详见[集成结果](docs/m9-m12-integration.md)。

主分支已集成[任务 1–8](docs/superpowers/plans/2026-12-29-local-memory-feedback-loop.md)、[任务 9–12](docs/superpowers/plans/2026-12-30-scoped-retrieval-and-context.md)、[M3 隔离验收](docs/harness-compatibility.md)与 [M4 加载诊断和集成评审](docs/load-status.md)。首次运行请读[初始化指南](INITIALIZE.md)。事件、冲突、回写和离线恢复见[批准设计](docs/superpowers/specs/2026-12-29-cross-harness-memory-manager-design.md)第 19–26 节。

## 已验证的反馈闭环

DSH 的项目记忆和 Claude 的目标文件最初都有内容 A。DSH 插件写入 B，Claude 端有人同时写入 C。CLI 应保存共同基线及两端内容，展示冲突，让用户选择 B 或 C。选择 B 后执行回写计划，应能恢复先前的 C。重启和重复扫描后，只看见一次有效回写，中央正文版本保持稳定。Codex 在首轮也作为只读来源接入。

| 已定约束 | 实现时的含义 |
| --- | --- |
| 中央记忆库拥有长期版本，harness 和插件会自行写文件 | 把外部变化作为事件导入。用最后共同基线判断分歧，观察到自己的回写只推进确认位置。 |
| 身份与内容分别记录 | 同一来源编辑后保持 `SourceId`；不同项目里同名的 topic 各有自己的 ID。跨来源共享 `MemoryId` 需要显式绑定。 |
| 修改目标要先预览并显式 apply | 首次回写选管理器拥有的独立 Markdown。对于其他程序可能同时修改的文件，单靠 hash 检查后 rename 仍有竞争窗口。 |
| 合并默认保留源条目 | 省略 `--into` 时新建 memory；显式给出目标时才修改已有条目。 |
| 敏感正文在首次落盘前加密 | 事件中的敏感内容载荷只含 `blob_ref` 和 `ciphertext_hash`；离线队列、备份和搜索索引也要遵守该边界。 |

## 任务 9–12 的复现步骤

1. 在独立临时目录登记 demo 的 DSH 和 Claude 根，另给 other 登记一个同名 DSH topic。按 README 的[回写步骤](README.md#回写与撤销)将 demo 的初始 A 发布到管理器独占的 shared.md。
2. 将 demo 的 DSH topic 改为“在发布前检查构建缓存是否过期”，扫描后用“缓存”和“构建缓存”检索。两条查询都应返回同一个 demo ID，版本为 v2。用 [diagnose 和 context](README.md#项目诊断与上下文导出) 分别检查元数据及导出。other 的 ID 混入选择时整批失败。
3. 把 Claude 目标改为 C 并重扫。相同 ID 仍可被检索，诊断出现 open-conflict，context 的 items 为空。选择 source 后重新导出，正文为 C，版本为 v3，来源为 Claude。逐步比较读取前后的文件字节、审计和重复导出结果。

Windows x64 的发行版 CLI 已用两个临时项目完成上面三步。以下为本次合成输入在发生冲突时的 JSON 输出，保留了实际生成的 ID。

```json
{
  "schema_version": 1,
  "items": [],
  "warnings": [
    {
      "memory_id": "cc114edd277d27df29987f773f7ca61d",
      "version": 2,
      "reasons": [
        "open-conflict"
      ]
    }
  ],
  "truncated": false
}
```

```sh
cargo +stable fmt --check
cargo +stable clippy --locked --all-targets -- -D warnings
cargo +stable test --locked --all-targets -- --nocapture
cargo +stable build --release --locked --offline
```

M4 常规测试在 Windows x64、Rust 1.95.0 上通过 180 项，Ubuntu 24.04.2（WSL2）、Rust 1.101.0 上通过 179 项。两端另外显式执行了默认忽略的[系统凭据测试](docs/system-keys.md)。受限环境可能拒绝创建链接或设置 DACL。项目检索的初始性能结果和复现程序见[检索基准](docs/retrieval-baseline.md)。

## M4 集成结果

[兼容性矩阵](docs/adapter-support.md)和[实测记录](docs/compatibility-m4.json)分别标注 fixture、上游文件和真实会话。DSH 已用完整 headless 宿主验证相关性注入及工具读取。Claude Code 在 Windows 和独立 Linux 虚拟机上均只自动带入索引。Codex 显式启用后带入摘要。不要把投影收据或 context 的 candidate 当作会话证据。

## M5 会话证据

`dev/session-evidence` 基于 `63c12bf`。见[会话证据](docs/session-evidence.md)和[DSH 自动反馈](docs/dsh-host.md)。证据只在显式提交后保存，每项目最多 4096 条。30 天后查询忽略过期记录，成功写入或主动清理时删除。旧版中央库在首次打开时升级至 v5，采集队列结构保持不变。

[M5 验收 JSON](docs/compatibility-m5.json) 记录 Windows 和 Linux 的本地测试结果。M5 的未签名观测在升级后仍按未认证处理。

## M6 本地签名反馈

`dev/agent-feedback` 基于 M5 的 `73f7a15`。本轮验收时 `main` 在 M4 的 `63c12bf`。中央库首次打开时升级到 schema v6，先停止旧进程并备份整个状态目录。见[授权、顺序号与重试协议](docs/agent-feedback.md)。

[M6 验收 JSON](docs/compatibility-m6.json) 记录 Windows 197 项、Ubuntu 24.04.2（WSL2）196 项常规 Rust 测试。两端各另跑 1 项系统凭据测试、5 项 Node 测试与真实 DSH headless 宿主。两个并发接收进程共处理 1024 行，新增 512 条，重启后重复提交未新增记录，撤销一个授权后另一个仍保留 256 条有效观测。

## M7 签名反馈与恢复

`dev/feedback-reliability` 基于 M6 的 `528e5f1`，包含 M5 和 M6 的全部提交。验收基线 `main` 为 `63c12bf`。本分支仍使用 schema v6。首次打开现有 v6 库会补建绑定查询索引。旧版升级和回退注意事项见[集成评审](docs/feedback-reliability.md)。

Windows 通过 202 项、Ubuntu 24.04.2（WSL2）通过 201 项常规 Rust 测试。两端各另跑 1 项真实系统凭据测试和 7 项 Node 测试。见[实测记录](docs/compatibility-m7.json)、[两分钟并发和中断验收](docs/agent-recovery.md)、[Claude Code 与 Codex 签名探针](docs/signed-hosts.md)。DSH 的正文加载与工具读取分别验证。Codex 仍只读，摘要观测不能作为手册加载证据。

本轮覆盖回执丢失、单次提交断管和半帧退出。两端均用历史 CLI 演练了 v4、v5 升级至 v6，退回完整备份后旧版仍能继续采集。没有安装常驻进程或个人钩子。

## M8 可恢复发送端

Windows 通过 205 项、Ubuntu 24.04.2（WSL2）通过 204 项常规 Rust 测试，各另跑 1 项系统凭据测试和 15 项 Node 测试。Windows 复验 DSH 完整宿主。其余真实宿主沿用 M7 证据。详见 [M8 验收 JSON](docs/compatibility-m8.json)。

- [发送方中断恢复](docs/sender-recovery.md)覆盖发送前强制退出、接收端提交后未确认就退出，以及旧版接收端升级后补回执。重发保持逐字节一致。
- [项目容量](docs/evidence-capacity.md)检查一个项目超限时整批回滚、不推进顺序号，另一个项目仍能写入。支持查询最早过期时间，保留期和额度不变。
- [五分钟资源测试](docs/feedback-soak.md)在两个平台分别测量 M7 和 M8 的两个接收进程。每轮写满一个项目，新增 4096 条，另有 4096 条重试。采样包含进程内存及 SQLite 主库和 WAL 大小。

后续应在接入方演练密钥轮换、状态备份与发送进程重启，评估多小时负载下的内存和磁盘使用。当前没有验证主机掉电、密钥丢失或跨设备恢复。
