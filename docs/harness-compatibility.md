# M3 · Windows 和 Linux 的记忆加载验收

这里保留 M3 当时的验证范围。后续已补齐 [DSH 完整宿主](dsh-host.md)和[独立 Linux 内核上的 Claude Code](linux-claude.md)。最新结论见[适配器矩阵](adapter-support.md)。

基线为 CHM `e8bd050`。本轮只增加可选探针和文档，未调整适配器权限。见[实际 JSON](compatibility-m3.json)与[路径和能力矩阵](adapter-support.md)。

## 测到了什么

| 项目 | Windows x64 | Ubuntu 24.04.2 x86_64（WSL2） |
| --- | --- | --- |
| Rust stable | 1.95.0，172 项通过 | 1.101.0，171 项通过 |
| 格式、严格 Clippy、发行构建 | 通过 | 通过，代码和构建目录均在 Linux 文件系统 |
| Node.js 24.15.0 隔离测试 | 4 项通过 | 4 项通过 |
| DSH memory 插件 0.1.0-rc.1 | 写入、扫描、冷启动与钩子通过 | 同左 |
| Codex CLI 0.153.4 | 三个独立会话通过 | 三个独立会话通过 |
| Claude Code 2.1.220 | 四个独立会话通过 | 未运行。探针在 WSL 拒绝启动，以免继承 Windows 托管配置 |

两端 Rust 测试均为 0 失败、0 忽略。170 项共有。Windows 独有文件占用和 DACL 两项，Linux 独有新建文件权限与替换保留权限一项。WSL2 结果只覆盖该 Linux 环境，不涵盖 Windows 挂载盘上的 Linux 文件操作。

**fixture 解析通过**。三种格式均用合成文件验证。DSH 的适配器测试还直接比较了 CHM 返回的指纹，覆盖中文路径、CRLF、同路径 rename 替换和根外链接。

**真实 harness 加载已验证的范围**仅限下列 CLI 发往本机模拟模型端点的首轮请求。每组使用新进程、独立临时配置与随机标记。探针检查会话 ID 不重复、首轮请求匹配、会话完成以及测试文件字节未变。没有测量模型是否采纳记忆、后续工具读取或原生记忆生成。

- Claude Code 使用显式 `autoMemoryDirectory`。默认和启用时，索引 `MEMORY.md` 的标记进入首轮，链接的 `shared.md` 正文均未出现。只有 `shared.md` 时也未出现正文。关闭时两个标记都未出现。索引由测试单独构造，CHM 只允许写已绑定的独占目标，不能据发布收据声称正文已加载。未测试默认路径推导。
- Codex 关闭生成。省略记忆开关和显式禁用读取时均未出现标记。设置 `features.memories=true` 和 `memories.use_memories=true` 时，开发者消息含 `memory_summary.md` 标记。三种配置都未注入 `MEMORY.md` 正文。默认行为仅记录为观察值，判定依赖显式开关的正反对照。CHM 对两文件保持只读。

**DSH 仅验证插件**。从[固定上游提交](https://github.com/NattoCB/dsh-plugin-memory/tree/a83fccef21f74d5242df5df0ab5c0be7ae8ddf8b/src)读取五个模块，统一换行后校验哈希。探针模拟工具注册、配置 schema 和事件分发，执行真实的 `memory_write`、`memory_read` 与 `agent/pre-step`。空根对照无标记。冷启动入口只含索引指针，相关查询的提醒包含当前版本正文，同会话第二步无重复注入。完整 DSH 宿主未运行，JSON 的 `harnessLoaded` 为 `null`。

两个版本的原始文件 SHA-256 由探针独立比较。发行版 `chm memory scan` 返回的 SourceId、MemoryId 均稳定，版本从 1 变成 2。另一临时项目经插件写入同名同字节的 B 后，扫描得到独立 SourceId 和版本 1。探针不输出原始指纹或身份值。

## 复现

准备 stable Rust、rustfmt、Clippy、Node.js 24 和本地受信任的 CLI。Windows 使用 MSVC 和 Git for Windows，需能在临时目录创建链接和设置文件权限。Ubuntu 使用 GCC、Make 和 Perl。首次获取依赖和上游源码需要网络。以下测试使用合成数据，不需要提供账号或密钥。

```sh
cargo +stable fmt --check
cargo +stable clippy --locked --all-targets -- -D warnings
cargo +stable test --locked --all-targets
cargo +stable build --release --locked --offline
node --test scripts/compat/common.test.mjs
```

在空闲的临时位置准备上游源码。下例假定相邻的 `dsh-probe-source` 目录尚不存在。

```sh
git clone --no-checkout https://github.com/NattoCB/dsh-plugin-memory.git ../dsh-probe-source
git -C ../dsh-probe-source checkout --detach a83fccef21f74d5242df5df0ab5c0be7ae8ddf8b
```

Windows PowerShell 示例适用于安装了原生 Claude 二进制的 npm 布局。也可直接传入受信任的绝对路径。Codex 支持显式指定原生二进制或 npm 的 JS 入口。

```powershell
node scripts/compat/dsh.mjs ../dsh-probe-source target/release/chm.exe
node scripts/compat/codex.mjs
$npm = Split-Path (Get-Command claude.cmd).Source
$claude = (Resolve-Path "$npm/node_modules/@anthropic-ai/claude-code/bin/claude.exe").Path
$bash = (Resolve-Path (Join-Path (Split-Path (Get-Command git.exe).Source) '../bin/bash.exe')).Path
node scripts/compat/claude.mjs $claude $bash
```

Linux 下使用本地 Linux 版 CLI。最后一条只适用于独立、无托管配置的原生 Linux 环境。

```sh
node scripts/compat/dsh.mjs ../dsh-probe-source target/release/chm
node scripts/compat/codex.mjs "$(command -v codex)"
if ! grep -qi microsoft /proc/sys/kernel/osrelease; then
  node scripts/compat/claude.mjs "$(command -v claude)"
fi
```

每条探针以退出码 0 和 `passed: true` 表示满足本节对应断言。任何拒跑或缺失都不能算通过。请保留版本与具体配置，升级 CLI 后重新测量。

## 隔离边界

探针在系统临时目录创建项目和用户目录，子进程只继承少量系统路径变量。DSH 模块受 Node 文件权限限制。Claude 和 Codex 使用回环地址上的模拟接口，测试提供固定应答，标记只从请求中提取。环境代理与 CLI 参数无法提供操作系统级网络隔离。仅使用受信任的本地程序和干净的测试环境，遇到托管策略请在独立测试机复现。脚本退出时清理临时目录，JSON 不记录请求、凭据、会话 ID 或本机路径。
