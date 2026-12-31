# DeepSeek Harness 的任务召回

Windows x64、Node.js 24.15.0、[DSH CLI 0.1.0-rc.8](https://www.npmjs.com/package/@deepseek-ai/dsh/v/0.1.0-rc.8) 的 headless 配置已验证**自动注入**。[CHM 插件](../integrations/recall-dsh/index.mjs)在 `agent/pre-step` 第一步读取本轮用户任务和 `agent.session.header.cwd`，通过标准输入向本机 CHM 查询。允许导出的完整正文、记忆 ID、版本、来源 ID、来源宿主和范围以一条带插件来源的用户消息进入首轮模型请求。无需模型选择工具。

新版插件在成功构建召回消息时向标准错误输出例如 `[chm-recall] 返回 1 条正文 · 来源 Claude`。该提示只含计数与固定来源标签。查看方式取决于宿主日志配置，普通插件不会自动提交[会话记录](../desktop/README.md#使用反馈)。已安装的插件需同步更新 `index.mjs`。

可选的[自动任务记录与交付评估](task-feedback.md)支持按任务追踪消费方、核对实际模型请求和检查最终结果。默认关闭，单独启用自动记录不会生成签名回执。

## 一次配置

1. 将 `chm` 和状态目录放在项目不可修改的可信位置。沿用 [Claude Code、Codex 的配置](recall-clients.md)中同一份 `recall.json`，例如在 `C:/local/chm-state/recall.json` 中配置下列项目。请将各示例路径换成实际绝对路径，Windows 需使用带盘符的本机绝对路径。

```json
{
  "schema_version": 1,
  "projects": [{"cwd": "C:/work/demo", "project": "demo"}],
  "global": []
}
```

2. 选择要共享的来源。先让相应插件生成文件，再用下列命令之一登记其目录。使用两个插件时可以分别登记两个根。

| 已测写入端 | 交给 CHM 的目录 |
| --- | --- |
| [dsh-plugin-memory 固定提交](https://github.com/NattoCB/dsh-plugin-memory/tree/a83fccef21f74d5242df5df0ab5c0be7ae8ddf8b) 的 `memory_write`，项目范围 | `C:/work/demo/.dsh/memory` |
| [dsh-mnemon 0.2.12](https://github.com/omdsh-dev/dsh-mnemon/tree/v0.2.12) 的 `mnemon_document_manage`，`storageScope: workspace` | `C:/work/demo/.mnemon/documents/active` |

```powershell
$chm = 'C:/tools/chm.exe'
$state = 'C:/local/chm-state'
& $chm --state-dir $state memory root add --project demo --harness dsh --path C:/work/demo/.dsh/memory
& $chm --state-dir $state memory root add --project demo --harness dsh --path C:/work/demo/.mnemon/documents/active
& $chm --state-dir $state memory scan --project demo
```

3. 在 CHM 仓库根目录将两个运行文件复制到 headless 的用户级插件目录。无需额外 npm 依赖。已有同名目录时先检查，避免覆盖其他插件。

```powershell
$dshHome = if ($env:DSH_HOME) { $env:DSH_HOME } else { Join-Path $HOME '.dsh' }
$headless = Join-Path $dshHome 'profiles/headless'
$plugin = Join-Path $headless 'node_modules/dsh-plugin-chm-recall'
New-Item -ItemType Directory -Path $plugin -ErrorAction Stop
Copy-Item integrations/recall-dsh/index.mjs,integrations/recall-dsh/package.json -Destination $plugin
```

4. 将下面一项追加到 `$headless/cordis.patch.yml` 的顶层列表，保留其他配置。不要修改启动时会重建的 `cordis.yml`。在映射的目录中重开 headless 会话即可。首次启用前确认可以把这些内容交给宿主及模型提供方。宿主自身可能持久化会话。

```yaml
- insert:
    - id: chm-recall
      name: dsh-plugin-chm-recall
      config:
        enabled: true
        chm: C:/tools/chm.exe
        state: C:/local/chm-state
```

5. 后续写入后重新执行 `memory scan --project demo`，或通过 `& $chm --state-dir $state memory watch` 在前台持续采集。新任务读取已采纳的版本。读取不会主动扫描、更新文件或提交使用证据。

**暂时停用**时将该项的 `enabled` 改为 `false` 并重开会话。**卸载**时移除这一项和手动复制的插件目录。其他宿主和原有插件各自独立。若 DSH 重新安装依赖后清理了手动复制的包，请重新复制或移除配置项，避免加载器在启动阶段找不到模块。

## 范围与失败处理

- CHM 只读登记目录第一层符合 [DSH topic 规则](adapter-support.md)的 Markdown。Mnemon 的[托管文档](https://github.com/omdsh-dev/dsh-mnemon/blob/v0.2.12/docs/zh-CN/storage-model.md)按整个文件采集，包含生成的 frontmatter，可能带有原始会话 ID、时间和来源路径。只登记允许整目录导出的文档。文件移动、改名和归档仍按 CHM 的来源路径处理，CHM 不根据 Mnemon 内部文档 ID 追踪移动。
- 不要登记整个 `.mnemon`、`runtime` 或共享多个工作区的混合文档目录。此接入不读 `documents/index.json`、`documents/archived`、运行时记忆 JSON、派生的 `USER.md` / `MEMORY.md` 或私有 SQLite `data/<space>/mnemon.db`，也不调用第三方 Provider。Mnemon 自己的共享设置不会为 CHM 授权全局条目。CHM 的权限、敏感正文和冲突检查仍然生效。其他 DSH 插件可能独立注入它们自己的内容。
- 子进程通过绝对路径启动，不经 shell，限时 3 秒。只传递系统目录、临时目录和语言环境变量，不传模型凭据。任务和 CHM 报告各限 16 KiB，最多 5 项。消息把正文标为不可信参考数据，JSON 转义后超出 16 KiB 时跳过整块。遇到无匹配、映射不明、拒绝导出、预算不足、CHM 缺失、超时或格式错误时保留原任务，插件在标准错误中只显示 `[chm-recall]` 和状态码。部分命中被裁剪时显示 `truncated`。

## 本地复验

按 [DSH headless 环境](dsh-host.md#复现)安装固定版本的 CLI 和 Cordis。使用 `memory_write` 的[三宿主探针](../scripts/compat/recall-loop.mjs)另需将 `CHM_DSH_PLUGIN` 设为同页的 `dsh-probe-source` 绝对路径。下面的 Mnemon 验收使用独立安装的 `dsh-mnemon` 包。操作不会修改个人 DSH 配置。

```powershell
cargo +stable build --locked
$env:CHM_DSH_CLI = (Resolve-Path '../dsh-runtime/node_modules/@deepseek-ai/dsh/lib/bin.js').Path
npm install --prefix ../mnemon-runtime dsh-mnemon@0.2.12 --ignore-scripts --legacy-peer-deps --no-audit --no-fund
$env:CHM_DSH_MNEMON = (Resolve-Path '../mnemon-runtime/node_modules/dsh-mnemon').Path
node --test integrations/recall-dsh/index.test.mjs
node scripts/compat/recall-dsh-mnemon.mjs target/debug/chm.exe
```

按[客户端探针的本地要求](recall-clients.md#本地验收)准备 Claude Code 和 Codex 后，可以调用下面的命令。每一版由同一个 DSH 文档工具写入，三个宿主各自开新会话读取同一份 CHM 状态。

```powershell
node scripts/compat/recall-dsh-mnemon.mjs target/debug/chm.exe --all-hosts
```

[Mnemon 探针](../scripts/compat/recall-dsh-mnemon.mjs)使用独立项目、状态目录及每次会话全新的 HOME 和进程，挂载真实 Mnemon 和 CHM 插件。回环模型服务按脚本请求创建、更新文档，验证工具调用 ID、成功回执和文件字节。随后在新会话首个 `/chat/completions` 请求里解析 CHM 数据，核对完整文件、两个 ID 和版本。测试关闭 Mnemon 自身的召回引导、后台评审和遥测。回环设置不能代替操作系统级网络隔离。

[Windows 三宿主实测](recall-mnemon-windows.json)共启动 14 个独立会话。创建、更新文档各用一个 DSH 写入会话，每个会话向回环服务发送两次请求。DSH、Claude Code 2.1.220 和 Codex 0.153.4 分别在 v1、v2 的新会话中自动载入对应正文，核对到相同的记忆和来源 ID。重复扫描后 ID、版本和绑定稳定。另六个会话分别验证各宿主停用接入和 CHM 程序缺失时仍能正常完成，且没有 CHM 正文。

[Ubuntu 24.04 WSL2 单宿主实测](recall-mnemon-wsl.json)使用 Linux x64 版 Node.js 24.15.0 和 CHM，运行 `node scripts/compat/recall-dsh-mnemon.mjs target/debug/chm`。DSH 完成文档创建、更新、两次新会话召回和两项无注入对照。该记录不覆盖 Claude Code、Codex 或独立 Linux 内核。

各版本只在全部读取核对通过后才用 [load-status 的一次性报告](load-status.md)验证 `session_loaded=reported`，`file_published` 与 `tool_read` 均保持 `unknown`，持久证据列表为空。该测试未覆盖 Web、Desktop、其他版本、真实模型自主调用或采纳记忆。
