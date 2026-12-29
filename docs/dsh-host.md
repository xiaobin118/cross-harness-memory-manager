# DSH headless 宿主验收

Windows x64 和 Ubuntu 24.04.2 x86_64（WSL2）使用 Node.js 24.15.0、[官方 DSH CLI 0.1.0-rc.8](https://www.npmjs.com/package/@deepseek-ai/dsh/v/0.1.0-rc.8) 和 [memory 插件固定提交](https://github.com/NattoCB/dsh-plugin-memory/tree/a83fccef21f74d5242df5df0ab5c0be7ae8ddf8b)，均通过三组独立会话。使用真实 DSH 的 headless 启动器、Cordis 加载器、agent 循环、插件、工具执行和请求序列化。本机回环服务代替模型，按预置脚本返回固定工具调用或最终应答。

| 会话 | 首轮含索引 | 首轮含 topic 正文 | 后续工具读取 | 模型请求数 |
| --- | --- | --- | --- | --- |
| 不挂载插件 | 否 | 否 | 否 | 1 |
| 相关性注入开启，查询 caching | 是 | 是 | 否 | 1 |
| 相关性注入关闭，调用 memory_read | 是 | 否 | 是 | 2 |

三组共享一个临时项目的随机索引与正文标记，每组使用独立的 HOME、配置、进程和随机提示。探针核对发往 `/chat/completions` 的请求包含当前提示。工具成功需在下一次请求的 `role=tool` 消息中同时找到调用 ID 和正文标记。三个进程都正常返回，且每次会话后均检查两个文件字节未变。只验证这套 headless 配置，未测试 Web、Desktop、插件自动安装、模型自主选择工具或采纳记忆。

## M5 自动反馈

传入 CHM 可执行文件后，探针自动完成以下步骤。每个 CHM 命令均启动新进程，所有命令使用同一临时状态目录。

1. 在会话前登记并扫描项目，固定唯一 topic 的记忆 ID、来源 ID、版本和绑定位置。每个会话结束后检查文件并重扫，若定位信息已变则停止。
2. 未挂载插件时记录数保持为零。相关性注入组先用 `load-status --evidence-stdin` 验证一次性报告不会写入历史，再用 `memory evidence record` 提交 `session-loaded`。工具组只提交 `tool-read`。仅出现索引不会给 topic 记入加载证据。
3. 探针为每次调用宿主生成独立随机 UUID，标注来源为 `dsh-headless`。重复投递同一报告时新增记录数须为零。按 `session_ref` 查询 `memory evidence list` 时各有一条观测。合并查看 `memory load-status` 时两列均为 `reported`，不能据此认定两种行为来自同一会话。
4. 三个会话均完成后，探针修改临时 topic 并重扫。身份保持不变，版本升至 2。两个旧观测仍可查，`current` 均为假，新版本的两项状态均为 `unknown`。

该联调只在探针运行期间采集反馈。CHM 对 DSH 保持只读，不发布文件。探针生成的关联 ID 不代表宿主原生会话标识，来源标签不提供身份认证。临时状态随探针退出清理。

## 复现

在仓库旁新建空目录 `dsh-runtime`，把下面的 JSON 保存为它的 `package.json`。这里固定 CLI、运行时与依赖的 peer 包。此次实测若让 npm 自行选用较新的 Cordis 4.3.0 和 HMR 1.3.0，旧版 CLI 会在注册 HMR 时失败。以下直接依赖组合通过，间接依赖仍由 npm 解析。

```json
{
  "dependencies": {
    "@deepseek-ai/cordis": "4.0.1",
    "@deepseek-ai/cordis-plugin-group": "1.0.1",
    "@deepseek-ai/cordis-plugin-hmr": "1.0.16",
    "@deepseek-ai/cordis-plugin-include": "1.0.6",
    "@deepseek-ai/cordis-plugin-loader": "1.0.2",
    "@deepseek-ai/cordis-plugin-timer": "1.1.3",
    "@deepseek-ai/dsh": "0.1.0-rc.8",
    "@deepseek-ai/dsh-anonymous-user-id": "0.1.0-rc.8",
    "@deepseek-ai/dsh-atomic-write": "0.1.0-rc.8",
    "@deepseek-ai/dsh-bash-local": "0.1.0-rc.8",
    "@deepseek-ai/dsh-code-runtime": "0.1.0-rc.8",
    "@deepseek-ai/dsh-compaction": "0.1.0-rc.8",
    "@deepseek-ai/dsh-fs": "0.1.0-rc.8",
    "@deepseek-ai/dsh-invariants": "0.1.0-rc.8",
    "@deepseek-ai/dsh-output-retention": "0.1.0-rc.8",
    "@deepseek-ai/dsh-sandbox": "0.1.0-rc.8",
    "@deepseek-ai/dsh-scope": "0.1.0-rc.8",
    "@deepseek-ai/dsh-session-telemetry": "0.1.0-rc.8",
    "@deepseek-ai/dsh-session-title-llm": "0.1.0-rc.8",
    "@deepseek-ai/dsh-shell": "0.1.0-rc.8",
    "@deepseek-ai/dsh-spill": "0.1.0-rc.8",
    "@deepseek-ai/dsh-subagent-in-process-driver": "0.1.0-rc.8",
    "@deepseek-ai/dsh-timeout": "0.1.0-rc.8",
    "@deepseek-ai/dsh-workflow": "0.1.0-rc.8",
    "@deepseek-ai/schemastery": "3.18.1"
  }
}
```

从 CHM 仓库根目录执行。若已经按 [M3](harness-compatibility.md) 下载相同版本插件，可跳过 clone 和 checkout。

```sh
npm install --prefix ../dsh-runtime --ignore-scripts --legacy-peer-deps --no-audit --no-fund
git clone --no-checkout https://github.com/NattoCB/dsh-plugin-memory.git ../dsh-probe-source
git -C ../dsh-probe-source checkout --detach a83fccef21f74d5242df5df0ab5c0be7ae8ddf8b
cargo +stable build --locked
node scripts/compat/dsh-host.mjs ../dsh-runtime/node_modules/@deepseek-ai/dsh/lib/bin.js ../dsh-probe-source target/debug/chm.exe
```

Windows 需要允许 DSH 在自己的临时 profiles 目录建立模块链接。Linux 使用本地构建的 `target/debug/chm`。省略最后的 CHM 路径只测试宿主，`loadStatusVerified` 和 `feedback` 均为 `null`。通过判定要求进程退出码为 0 和 `passed: true`。联调另需 `loadStatusVerified: true`，并确认 `feedback` 中有两个带证据的会话、两条观测，`retryDeduplicated` 和 `revisionInvalidated` 均为真。

探针只拷贝校验过的五个上游模块，在一次性 profile 内生成最小包清单并用启动参数挂载。自动提取、会话标题模型与遥测均关闭，模型地址和占位密钥由探针设置。使用受信任的 CLI 和干净的测试机，回环代理并非操作系统级网络隔离。脚本不输出标记、正文或个人路径。
