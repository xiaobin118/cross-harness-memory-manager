# Claude Code 与 Codex 的任务召回

两款 CLI 均通过 `UserPromptSubmit` 命令钩子**自动注入**。每次提交任务时，宿主将工作目录和任务文本交给本地钩子。钩子调用同一个 `chm memory recall`，把允许导出的正文、记忆 ID、版本、来源 ID、来源宿主和范围放入 `hookSpecificOutput.additionalContext`。

| 本地验收版本 | 用户级配置位置 | 在首轮请求中核对的位置 |
| --- | --- | --- |
| [Claude Code 2.1.220](https://code.claude.com/docs/en/hooks#userpromptsubmit) | `~/.claude/settings.json`，自定义时用 `$CLAUDE_CONFIG_DIR/settings.json` | 用户消息中的 `UserPromptSubmit hook additional context` 提醒 |
| [Codex CLI 0.153.4](https://developers.openai.com/codex/hooks) | `~/.codex/hooks.json`，自定义时用 `$CODEX_HOME/hooks.json` | 开发者消息中的 `CHM recall.` 数据块 |

这些版本在 Windows x64、Node.js 24.15.0 上验证。Windows 配置使用 PowerShell，Claude Code 另需 Git for Windows。其他版本或平台请独立复验。既有的[原生记忆读取探针](signed-hosts.md)仍单独检查索引、摘要或文件工具读取。

成功返回时，`systemMessage` 单独提示本轮新增数量和来源，例如「CHM recall · 返回 2 条提示，展开 1 条清单 · 来源 DSH」。已保留的提示不重复计数。此消息不含正文和任务文本，客户端可能折叠或隐藏。它说明 Hook 返回了哪些内容，无法单独证明模型请求或最终采用情况。已部署用户需同步整个 `integrations/recall-clients/` 运行目录。参见[桌面使用反馈](../desktop/README.md#使用反馈)。

可选的[自动任务记录与交付评估](task-feedback.md)支持按任务追踪消费方、核对实际模型请求和检查最终结果。默认关闭，单独启用自动记录不会生成签名回执。

## 一次配置

1. 选用可信、位置固定的 Node.js、CHM 可执行文件和本仓库的 `integrations/recall-clients/`。配置文件和脚本应由当前用户管理，避免项目代码修改它们。钩子会在宿主提交任务时执行。启用前确认允许把召回内容交给该宿主及其模型提供方。
2. 先完成来源登记和扫描。在受信状态目录的 `recall.json` 中设定项目映射。例如工作目录 `C:/work/demo` 对应项目 `demo`，初始不授权全局条目。

```json
{
  "schema_version": 1,
  "projects": [{"cwd": "C:/work/demo", "project": "demo"}],
  "global": []
}
```

3. 在仓库根目录运行以下命令。两个输出都只含配置片段，不会改写用户设置。示例使用已有的状态目录，替换为实际绝对路径。Windows 上各程序、脚本、状态目录和工作目录均需带盘符，如 `C:/tools/chm.exe`。缺少盘符的路径、UNC 共享路径和设备路径会被拒绝。

```powershell
$chm = (Resolve-Path 'target/release/chm.exe').Path
$state = (Resolve-Path 'C:/local/chm-state').Path
node integrations/recall-clients/configure.mjs claude $chm $state
node integrations/recall-clients/configure.mjs codex $chm $state
```

4. 分别将输出合并到表中的文件。已有 `hooks.UserPromptSubmit` 数组时只追加生成的一个元素。保留已有设置并避免重复登记。Claude Code 需要允许执行钩子。Codex 若显式关闭过 `[features]` 下的 `hooks`，请先恢复启用，再用 `/hooks` 检查来源并信任这条命令。新开会话后在映射目录提交相关任务。移动脚本、CHM 或状态目录后重新生成、核对并更新对应命令。

**单独停用或卸载**时，在目标宿主的配置里删除指向 `recall-clients/hook.mjs` 的那条命令及其空组，重开会话。Codex 也可通过 `/hooks` 暂停该命令。另一宿主设置、CHM 状态和历史记忆均保留。

## 降级与数据边界

- [钩子](../integrations/recall-clients/hook.mjs)通过标准输入把任务交给 `--query-stdin`。只将宿主的 `cwd` 传入 `--cwd`，不接受任务指定的项目、来源、状态目录或额外 CLI 参数。钩子不记录提示、原始错误、会话标识或正文。宿主自身的调试日志、会话记录和模型请求仍可能包含内容。
- 任务上限为 16 KiB。为减少宿主裁剪，钩子调用时将 CHM 报告限制为 6144 字节、最多 5 项。正文保留在单行 JSON 字符串内，标为不可信参考数据。若转义后整个数据块超过 8000 字节则跳过注入。模型仍可能受不可信文本影响，请限制可导出的来源。
- `no-match`、`unmapped`、`restricted`、`budget-exceeded`、`capture-not-clean` 等状态通过 `systemMessage` 返回。部分命中会保留完整条目并报告 `truncated` 或其他警告。CHM 缺失、超时或响应异常时，钩子分别提示 `unavailable`、`timeout` 或 `invalid-response`，正常退出并允许任务继续。CHM 子进程限时 3.5 秒，宿主钩子限时 6 秒。
- 无界面模式可能不显示 `systemMessage`。可手动检查钩子输出，命中时输出包含正文，请只使用合成数据。以下示例在 PowerShell 中调用已安装的钩子。

```powershell
$event = @{ hook_event_name = 'UserPromptSubmit'; cwd = 'C:/work/demo'; prompt = 'orchard' }
$event | ConvertTo-Json -Compress | node integrations/recall-clients/hook.mjs $chm $state
```

## 本地验收

```sh
node --test integrations/recall-clients/hook.test.mjs scripts/compat/recall-clients.test.mjs
```

三宿主验收入口为 [recall-loop.mjs](../scripts/compat/recall-loop.mjs)。它调用[客户端探针](../scripts/compat/recall-clients.mjs)，以同一个临时状态目录为每个版本启动两个独立 CLI 进程，宿主各有全新的用户目录。Windows 探针从 `PATH` 查找 npm 安装的原生 CLI 和 Git Bash。探针关闭原生记忆、工具和插件，使用本机回环模拟模型端点。临时环境和代理设置无法替代操作系统级隔离。

探针拒绝 macOS、WSL、已知托管配置和带有宿主指令的测试项目。Codex 的单次钩子信任选项仅用于该隔离验收。项目的 `.git` 必须是空目录，钩子来自探针刚生成的临时用户配置。个人安装请通过 `/hooks` 审核。

从真实首轮请求提取独立于任务文本的 JSON 数据块，核对完整正文、ID、来源和版本。仅在观察成功后，三宿主验收脚本才为对应的合成来源提交 `session-loaded` 观测并检查 [load-status](load-status.md)。常规钩子没有证据写入权限要求。停用及 CHM 缺失的负对照检查任务能正常完成且无注入，保留 `unknown`。这项验证无法证明模型采纳，亦不提供文件发布或工具读取证据。
