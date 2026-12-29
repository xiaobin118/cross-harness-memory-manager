# DSH headless 宿主验收

Windows x64 和 Ubuntu 24.04.2 x86_64（WSL2）使用 Node.js 24.15.0、[官方 DSH CLI 0.1.0-rc.8](https://www.npmjs.com/package/@deepseek-ai/dsh/v/0.1.0-rc.8) 和 [memory 插件固定提交](https://github.com/NattoCB/dsh-plugin-memory/tree/a83fccef21f74d5242df5df0ab5c0be7ae8ddf8b)，均通过三组独立会话。使用真实 DSH 的 headless 启动器、Cordis 加载器、agent 循环、插件、工具执行和请求序列化。本机回环服务代替模型，按预置脚本返回固定工具调用或最终应答。

| 会话 | 首轮含索引 | 首轮含 topic 正文 | 后续工具读取 | 模型请求数 |
| --- | --- | --- | --- | --- |
| 不挂载插件 | 否 | 否 | 否 | 1 |
| 相关性注入开启，查询 caching | 是 | 是 | 否 | 1 |
| 相关性注入关闭，调用 memory_read | 是 | 否 | 是 | 2 |

每组均在临时 HOME 和新项目生成随机索引与正文标记，核对发往 `/chat/completions` 的请求包含当前提示。工具成功需在下一次请求的 `role=tool` 消息中同时找到调用 ID 和正文标记。三个进程都正常返回，两个文件字节未变化。只验证这套 headless 配置，未测试 Web、Desktop、插件自动安装、模型自主选择工具或采纳记忆。

传入 CHM 时，探针单独登记并扫描同一个项目的合成文件，检查 `load-status` 初始为未知，再向 `--evidence-stdin` 提交对应版本和绑定的观测。仅首轮 topic 正文触发 `session-loaded`，只有工具结果含正文才触发 `tool-read`。索引本身不构成 topic 已加载证据。该测试使用 DSH 只读来源，不执行 CHM 发布。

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

Windows 需要允许 DSH 在自己的临时 profiles 目录建立模块链接。Linux 使用本地构建的 `target/debug/chm`。省略最后的 CHM 路径只测试宿主，`loadStatusVerified` 将为 `null`。通过判定要求进程退出码为 0 和 `passed: true`，联调另需 `loadStatusVerified: true`。

探针只拷贝校验过的五个上游模块，在一次性 profile 内生成最小包清单并用启动参数挂载。自动提取、会话标题模型与遥测均关闭，模型地址和占位密钥由探针设置。使用受信任的 CLI 和干净的测试机，回环代理并非操作系统级网络隔离。脚本不输出标记、正文或个人路径。
