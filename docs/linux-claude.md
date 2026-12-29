# 在独立 Linux 内核上验证 Claude Code

适用于一次性的 Linux x86_64 主机或虚拟机，使用 glibc、POSIX shell、Node.js 24、`sha256sum` 和挂载好的 `/proc`。探针只使用本地回环接口，无需账户、模型服务或个人记忆。建议在下载并校验软件后断开测试机外网，保留 `lo` 接口。

## 本次实测

M7 在同一版本的独立 Ubuntu 内核中加测了[签名工具读取](signed-hosts.md)。本轮纯软件模拟超时，最终使用 QEMU 8.2.2 的 KVM 加速，未连接网卡、宿主目录或持久磁盘。来宾包含 Bash、Node.js 24.15.0、经校验的 Claude Code 2.1.220 和 CHM Linux 发行版。运行 `sh /compat/linux-claude.sh /bin/claude /bin/chm` 后五组会话均通过。[实测 JSON](compatibility-m7.json) 中 `linux.claude` 来自该来宾，其他 Linux 项目在 Ubuntu WSL2 运行。

打包来宾时保留 `scripts/compat/` 下的 `linux-claude.sh`、`common.mjs`、`claude.mjs` 和 `signed-feedback.mjs`。脚本使用 LF 换行。省略 CHM 二进制路径仍会执行下面的四组加载对照。

## M4 的四组加载对照

在本地 QEMU 8.2.2（TCG）启动独立的 Ubuntu `6.8.0-31-generic` x86_64 内核。宿主侧模拟器运行于 WSL2，来宾使用 BusyBox 临时内存盘、glibc 和 Node.js 24.15.0，无虚拟网卡、宿主共享目录或持久磁盘。测试覆盖 Linux 虚拟机，不代表裸机或完整桌面环境。

本次从 `@anthropic-ai/claude-code-linux-x64@2.1.220` 提取的二进制与签名清单中的 SHA-256 相符。宿主 WSL 直接执行时被拒绝，来宾将 Node 可执行文件替代 Claude 时也被拒绝。来宾运行 `sh /compat/linux-claude.sh /bin/claude` 成功，首轮结果与 Windows 一致。

```json
{"harness":"claude","version":"2.1.220","distinct_sessions":true,"disabled":{"index_loaded":false,"topic_loaded":false,"files_unchanged":true},"topic_only":{"index_loaded":false,"topic_loaded":false,"files_unchanged":true},"default":{"index_loaded":true,"topic_loaded":false,"files_unchanged":true},"enabled":{"index_loaded":true,"topic_loaded":false,"files_unchanged":true},"passed":true}
```

## 本地执行

准备 Claude Code 2.1.220 的 Linux x64 原生可执行文件。按 [Anthropic 发布校验说明](https://code.claude.com/docs/en/setup#binary-integrity-and-code-signing)核对[该版本的清单](https://downloads.claude.ai/claude-code-releases/2.1.220/manifest.json)和[分离签名](https://downloads.claude.ai/claude-code-releases/2.1.220/manifest.json.sig)。本次使用 GnuPG 验证通过，签名密钥指纹为 `31DD DE24 DDFA B679 F42D 7BD2 BAA9 29FF 1A7E CACE`。以下命令从仓库根目录运行，在临时目录获取二进制文件，并与清单中的 `linux-x64` 摘要比对。

```sh
set -eu
umask 077
probe_dir=$(mktemp -d)
curl -fsSL https://downloads.claude.ai/claude-code-releases/2.1.220/linux-x64/claude -o "$probe_dir/claude"
chmod 700 "$probe_dir/claude"
sh scripts/compat/linux-claude.sh "$probe_dir/claude"
```

脚本只启动与固定 SHA-256 匹配的文件，不调用安装器。运行前请确认临时目录可执行，使用完成后删除本次下载的文件与空目录。若测试机已安装对应版本，直接传入真实二进制的绝对路径。包装脚本、其他版本及平台构建都不会通过校验。

## 判定条件

沿用[四组新会话](harness-compatibility.md)与原有的托管设置检查。只有退出码为 0 且 JSON 中的 `passed` 和 `distinct_sessions` 都为真才算通过。首轮请求应仅在默认和显式开启的组里带有索引标记，四组均不应带有主题正文标记，测试文件应保持不变。没有测试默认目录推导、工具读取或模型使用。

WSL、与 WSL 共享内核的容器、校验不符的文件均会被入口拒绝。可用 `sh scripts/compat/linux-claude.sh /bin/sh` 验证错误文件会被拒绝。被拒绝或未运行均不能作为首轮加载证据。
