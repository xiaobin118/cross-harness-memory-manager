# Claude Code 与 Codex 的签名反馈验收

给[隔离会话探针](harness-compatibility.md)传入 `--chm` 可验证[本地签名协议](agent-feedback.md)。省略该参数时，仍只运行原来的四组 Claude 会话或三组 Codex 会话。请使用受信任的本地 CLI 和合成数据。探针不会安装个人钩子。

## 结果如何解读

| 验证项 | 实际观察 | CHM 判定 |
| --- | --- | --- |
| Claude Code 2.1.220 首轮 | 默认和显式开启时带入 `MEMORY.md` 索引，未见 `shared.md` 正文 | 索引只列清单。`shared.md` 的 `session_loaded` 保持 `unknown` |
| Claude Code 第五组独立会话 | 本地模拟端点请求一次 `Read`，随后在对应的工具结果中看到完整的合成 `shared.md` | 只签 `tool-read`。首次新增 1 行，换进程重试新增 0 行。`authenticated_sessions=1` |
| Codex CLI 0.153.4 显式启用读取 | 开发者消息包含合成 `memory_summary.md` 的全部内容，未出现 `MEMORY.md` 手册正文 | 两个端点都受限。针对摘要自身的签名负对照被拒绝，两项使用标记均为 `unknown`，`last_seq=0`，证据为空 |

Claude 的根是临时 `autoMemoryDirectory`。第五组仅开放 `Read`，文件路径由探针固定。探针核对相邻请求中的工具名、路径、调用 ID、成功状态和带行号的完整返回内容。工具失败、只有调用或只返回部分正文均不能通过。若升级后工具输出格式改变，需要重新核对。

Codex 的根是临时 `$CODEX_HOME/memories`。探针检查 `diagnose` 的 `restricted` 标记和 `accepts_evidence=false`。为测试接收端是否强制执行限制，探针专门向摘要自身的来源 ID 发送一次签名请求，要求返回 `invalid-input`。对手册没有任何提交。常规报告方应跳过所有不接受证据的端点。

## 复现

在仓库根目录构建 `cargo +stable build --release --locked`，用 Node.js 24 运行 `node --test scripts/compat/signed-feedback.test.mjs`。Windows PowerShell 示例沿用 npm 安装和 Git for Windows 的路径。

```powershell
$npm = Split-Path (Get-Command claude.cmd).Source
$claude = (Resolve-Path "$npm/node_modules/@anthropic-ai/claude-code/bin/claude.exe").Path
$bash = (Resolve-Path (Join-Path (Split-Path (Get-Command git.exe).Source) '../bin/bash.exe')).Path
node scripts/compat/claude.mjs $claude $bash --chm target/release/chm.exe
node scripts/compat/codex.mjs --chm target/release/chm.exe
```

Linux 使用本机 Codex CLI。Claude 仅在[独立 Linux x86_64 内核](linux-claude.md)运行，保留固定二进制校验和托管策略检查。复制脚本到独立来宾时请一并带上 `common.mjs`、`signed-feedback.mjs`、Linux 版 CHM 和动态库。

```sh
node scripts/compat/codex.mjs "$(command -v codex)" --chm target/release/chm
sh scripts/compat/linux-claude.sh /bin/claude /bin/chm
```

退出码为 0 且 JSON 中的 `passed` 为真才算通过。分别检查 `read.feedback` 和 `enabled.feedback`。缺少这些字段表示没有运行签名验证。

每个受测会话使用独立的临时项目和用户目录。探针在启动会话前登记目标根，扫描并固定来源、记忆、版本及绑定位置。会话结束后检查文件并重扫，再用进程内 Ed25519 私钥签名。扫描使用独立的 32 字节随机密钥，经 `--key-stdin` 传入。报告另用随机会话标识。结果不包含正文、路径、原始会话 ID 或密钥。

模拟服务仅监听本机回环地址，返回固定响应。环境变量和代理设置无法提供操作系统级网络隔离。此验收覆盖真实 CLI 的请求和工具返回，无法证明模型采纳、个人环境配置或后台持续采集。
