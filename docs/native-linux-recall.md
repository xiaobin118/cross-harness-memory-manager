# 在独立 Linux 内核上验收三宿主召回

[本地入口](../scripts/compat/verify-linux.mjs)用两组全新的合成项目验证 [DSH、Claude Code 与 Codex 的共享召回](shared-recall.md)。本页提供复验步骤。尚无本轮独立 Linux 的实测记录。

## 准备一次性测试机

使用独立的 Linux x86_64 glibc 主机或虚拟机，挂载 `/proc`，提供 Bash、Node.js 24.15.0 和支持符号链接的 `/tmp`。使用无个人数据的测试账号。准备好可信程序后断开外网，保留回环接口。不要挂载个人家目录、宿主配置或已有 CHM 状态。代理和临时 HOME 无法替代系统级网络隔离。

从同一工作副本根目录执行。预先在 Linux 上用 `cargo +stable build --release --locked` 生成 CHM。按下表准备独立的本地工具目录。验收入口不安装依赖、不构建程序、不要求登录。

| 环境变量 | 绝对路径和版本 |
| --- | --- |
| `CHM_CLAUDE_CLI` | [Claude Code 2.1.220 Linux x64 原生程序](linux-claude.md#本地执行)，沿用该页的 SHA-256 检查 |
| `CHM_CODEX_CLI` | Codex CLI 0.153.4 的 Linux 可执行文件 |
| `CHM_DSH_CLI` | [固定 Cordis 依赖的 DSH 0.1.0-rc.8](dsh-host.md#复现) 的 `lib/bin.js` |
| `CHM_DSH_PLUGIN` | 同页的 `dsh-probe-source` 根目录，提交 `a83fccef21f74d5242df5df0ab5c0be7ae8ddf8b` |
| `CHM_DSH_MNEMON` | [dsh-mnemon 0.2.12](recall-dsh.md#本地复验) 的包目录，包含 `package.json` |

请在目标 Linux 文件系统准备 DSH，安装时保留平台可选依赖。直接复制 Windows 的 `node_modules` 会缺少 Linux 版 Koffi 和 Cordis 所需的原生模块。若报告阶段为 `dsh-native-dependencies`，先检查 DSH 是否能解析 `@koromix/koffi-linux-x64` 与 `node-addon-require-builtin-linux-x64-gnu`。预检只解析包路径，实际加载在正式探针中验证。

## 执行和保存结果

以下 Bash 示例假设上述工具已准备在 `/opt/chm-lab`。临时目录权限仅限当前账号。

```bash
set -eu
umask 077
lab=/opt/chm-lab
export CHM_CLAUDE_CLI="$lab/bin/claude"
export CHM_CODEX_CLI="$lab/bin/codex"
export CHM_DSH_CLI="$lab/dsh-runtime/node_modules/@deepseek-ai/dsh/lib/bin.js"
export CHM_DSH_PLUGIN="$lab/dsh-probe-source"
export CHM_DSH_MNEMON="$lab/mnemon-runtime/node_modules/dsh-mnemon"
node scripts/compat/verify-linux.mjs --check target/release/chm
out=$(mktemp -d /tmp/chm-result.XXXXXXXX)
echo "$out/recall.json"
node scripts/compat/verify-linux.mjs target/release/chm > "$out/recall.json"
```

- `--check` 只检查内核、托管配置、临时目录、Node 24 和 glibc 环境、工具路径、Claude 摘要、DSH 原生依赖路径以及 DSH 和 Mnemon 包版本。成功返回 `preflight:true` 和 `executed:false`。只有正式运行才检查上游 memory 插件模块摘要、客户端版本和宿主请求。
- WSL、共享 WSL 内核的容器、存在 `/etc/claude-code` 或 `/etc/codex` 的环境会被拒绝。请保留原有策略并改用干净的测试机。探针在临时目录建立工具链接和新项目，各会话独立设置 HOME。Codex 的一次性钩子信任只用于[受检查的临时环境](recall-clients.md#本地验收)。
- 正式运行要求退出码为 0，且同一份报告的顶层 `passed` 为 `true`。失败时查看 `stage`。入口只输出失败阶段，不回显宿主日志。每组最多 30 分钟。退出码非零、预检成功或下列 fixture 通过均不能证明原生加载。

| 报告字段 | 必须通过的检查 |
| --- | --- |
| [topic](../scripts/compat/recall-loop.mjs) | 真实 `memory_write` 创建和更新，重扫不变。第二项目默认隔离，明确授权 v1 后三个宿主均收到全局内容，更新后旧授权失效。每版本记录 3 个本项目外部会话观测。 |
| [mnemon](../scripts/compat/recall-dsh-mnemon.mjs) | 以 `--all-hosts` 运行。真实 `mnemon_document_manage` 写入两版，核对完整 Markdown 与稳定 ID。使用一次性报告，持久会话数为 0。 |

两组都检查三个宿主的首轮请求、正文、记忆和来源 ID、版本、范围，以及停用和 CHM 缺失时的无注入对照。回环服务模拟模型，无法证明模型采纳。文件发布与工具读取保持 `unknown`。

## 可选的桌面测试

按[桌面验证](../desktop/README.md#验证)预先准备 Linux sidecar、生产前端、默认 Cargo 目录下的 `test_bridge` 和 Playwright Chromium。仅保留本机目标的 sidecar。准备浏览器时与运行时使用同一个独立的 `PLAYWRIGHT_BROWSERS_PATH` 绝对目录，确保 `npx` 在 Node 同级目录或系统路径内。在上面的同一终端运行。

```bash
export PLAYWRIGHT_BROWSERS_PATH="$lab/playwright-browsers"
node scripts/compat/verify-linux.mjs --check --desktop target/release/chm
node scripts/compat/verify-linux.mjs --desktop target/release/chm > "$out/with-desktop.json"
```

`--desktop` 在两组召回之后追加 Playwright 测试。仅当有测试通过且无失败、重试后通过或跳过时，报告才包含 `desktop_bridge.passed` 数量。浏览器连接真实 Rust 分发器和 CLI，目录对话框及 IPC 由测试替代。原生窗口、系统目录选择和安装包需独立验收。

仅检查入口与归档报告解析时，在 Windows 或 Linux 运行 `node --test scripts/compat/verify-linux.test.mjs`。这些测试不启动真实宿主。
