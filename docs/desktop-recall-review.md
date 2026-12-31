# 桌面端与三宿主召回集成评审

本轮针对 [桌面 GUI #1](https://github.com/xiaobin118/cross-harness-memory-manager/issues/1) 和 [共享记忆 #2](https://github.com/xiaobin118/cross-harness-memory-manager/issues/2)。所有会话使用合成项目和临时状态，未接入个人记忆。Windows x64 已有可试用的本地构建，独立 Linux 和实际安装流程仍待验收。

## 两项回归修复

- **自动召回隔离**。全库词频会随其他项目的内容变化，即使查询结果过滤掉这些行，也可能改变本项目的召回顺序。自动召回现在只根据候选自身的匹配片段和正文长度排序。测试包含未批准的新版本。桌面端和交互式 CLI 搜索保留原有排序。
- **取消首次回写**。在空目标上打开预览后取消，另一目标应仍可预览、提交和撤销。现在只容许有登记元数据证明从未写入、或有确认撤销记录的空目标。原始文件丢失、已发布文件被外部删除仍会拦截。桌面端和 CLI 共用相同的检查。

## Fixture 解析通过

| 环境 | 结果 |
| --- | --- |
| Windows x64 | Rust 249 通过，1 忽略。Node 37 通过。格式、Clippy 通过。 |
| Ubuntu 24.04，WSL2 x64 | Rust 248 通过，1 忽略。Node 36 通过，跳过 1 项 Windows 专用测试。 |
| Edge 与 Playwright | 5 项通过。使用生产前端、Rust 请求处理和真实 CLI，替换了目录对话框和 IPC 传输。 |

两边忽略的 Rust 测试会向系统凭据库写入随机条目。测试包含以下命令，Windows 的 Rust 测试额外指定 `-- --test-threads=1`。桌面准备和运行步骤见[桌面测试指南](../desktop/README.md#验证)。

```sh
cargo +stable fmt --check
cargo +stable test --locked --offline --quiet --no-fail-fast
cargo +stable clippy --all-targets --offline --locked -- -D warnings
node --test scripts/compat/*.test.mjs integrations/node/*.test.mjs integrations/recall-clients/*.test.mjs integrations/recall-dsh/*.test.mjs
```

## 真实 harness 加载已验证

Windows 使用与安装包配套 CLI 相同的发布构建。DSH 0.1.0-rc.8 用 [memory_write](shared-recall-windows.json) 和 [Mnemon 0.2.12 文档工具](recall-mnemon-windows.json) 各完成一次创建和一次更新。每次重扫后，分别启动 DSH、Claude Code 2.1.220 和 Codex 0.153.4 新会话，在首轮请求中核对完整正文、记忆 ID、来源 ID、版本和作用域。各组 v1 到 v2 保持相同 ID。停用接入或 CLI 缺失时均未注入。topic 测试还验证了另一项目默认不可见、批准 v1 后可见、更新至 v2 需重新批准。

```powershell
node scripts/compat/recall-loop.mjs target/release/chm.exe
node scripts/compat/recall-dsh-mnemon.mjs target/release/chm.exe --all-hosts
```

在 Ubuntu 24.04 的 WSL2 环境，使用 Linux 版 CHM 调试构建另跑了单宿主 Mnemon 验收，后续[用发布版复验](recall-mnemon-wsl.json)。DSH 的两个新会话分别带有 v1、v2 完整正文，两个 ID 稳定，停用和缺失 CLI 的对照均通过。此项只覆盖 DSH。Windows 管理 WSL 的结果见[后续验收](wsl.md#验收记录)。

回环服务只模拟模型。上述结果证明数据进入了真实客户端发出的请求，无法证明模型实际采纳，也不能据此标记文件发布或工具读取。普通召回本身不会写入加载回执。

## Windows 交付检查

按[构建和核验步骤](../desktop/README.md#windows-安装与便携版)制作未签名的 NSIS 安装包及 ZIP。检查了安装包中两个程序的内容，便携版和安装包内的 CLI 均与本次 Rust 发布构建逐字节相同。校验脚本也能拒绝旧版 CLI。以下摘要只对应本次本地交付。

| 文件 | SHA-256 |
| --- | --- |
| `CHM_0.1.0_x64-setup.exe` | `0b9b44c100679444c5e95bc05df703988d2d44ce9270587188b8e43ebe56a2ba` |
| `CHM_0.1.0_x64-portable.zip` | `7b6f6a801e6e79fbead3e02abb966b8f681e1e5786a6dfd97a2b7013a94b788a` |
| `chm-sidecar.exe` | `40e5c33f6029aa6717a26d86eb0078bf933058c0e5400b0f3fd5669eaa0736dd` |

将 ZIP 解压到含空格和中文的临时目录，通过原生窗口选择合成状态目录。窗口和配套 CLI 都显示 `85e56c51ef05b10d8e17ef6297e89378`、v1 和正文「orchard 便携版验收。」。新项目会产生不同 ID。原生窗口的预览、回写与撤销另见[调试构建记录](../desktop/README.md#windows-原生窗口实测)。

## 待验收

- 在一次性 Windows 用户环境运行安装、启动、卸载，核对用户数据保留和安装目录清理。当前仅核验安装包内容并运行了便携版。
- 在[独立 Linux 内核](native-linux-recall.md)运行两组真实宿主请求检查，再验证原生窗口、系统目录选择和 deb 安装流程。WSL2 的内核预检按预期在 `kernel` 阶段拒绝执行，不能替代独立 Linux 记录。
