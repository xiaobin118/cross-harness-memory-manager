# 开发交接 · 桌面端与三宿主召回

## 当前主分支

[主动整理与可恢复遗忘](docs/memory-curation.md)沿用 v7 库和现有签名证据。CLI 负责元数据、按版本固定、1 至 30 天休眠以及反馈排序。可选 Python 工具在本地分析明确授权的普通正文。不要把召回命中当作已使用，或把相似度当作合并授权。复验新功能用 `cargo +stable test --test agents --test recall` 和文档中的 Python 测试。

[从 Windows 管理 WSL](docs/wsl.md)优先用 Windows 本地库的「接入 WSL 来源」。`memory wsl-list` 列出发行版，`discover` 和 `agent manage` 传同一 `--wsl`，经确认后只读采集。Windows 端保存历史与凭据。用 `CHM_TEST_WSL=Ubuntu` 启用桌面真实共享目录测试。独立 Linux 库仍由 `chm.exe wsl` 转发到 Linux CHM，用 [PowerShell 合成验收](scripts/compat/wsl-management.ps1)复验。独立 Linux 内核的宿主加载验收另计。

`main` 已包含目录发现、共享召回、WSL 管理和桌面整理，中央库仍为 v7。先读[桌面启动、测试和截图](desktop/README.md)与[按任务共享记忆](docs/shared-recall.md)。桌面端调用同版本的 CLI，回写与撤销用 `projection diff` 预览，再通过 `apply --require-exportable` 确认。整理页仅修改 `recall.json` 中当前项目的策略，不代为授权工作区、全局版本或宿主钩子。

Windows 本机的 [DSH topic](docs/shared-recall-windows.json) 和 [Mnemon 文档](docs/recall-mnemon-windows.json)记录区分了真实宿主发出的模型请求与 CHM 解析结果。普通召回不会产生加载回执。Windows [原生窗口与系统目录选择已实测](desktop/README.md#windows-原生窗口实测)。[集成评审](docs/desktop-recall-review.md)记录了两项修复、安装包内容核验和便携版启动结果。后续在干净的 Windows 用户环境验证安装和卸载，在[独立 Linux 环境](docs/native-linux-recall.md)复验三宿主请求、原生窗口与安装包。

## 当前基线

本轮从 M8 的 `96aa302` 创建 `dev/m9-m12`，开发时 `main` 为 M7 的 `f2e449f`。M10 将中央库升级到 **v7**。请先阅读[停机、备份、升级与恢复对账](docs/feedback-termination.md)。历史章节中的旧库版本仅代表当时的验收。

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
