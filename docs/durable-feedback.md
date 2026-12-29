# M8 · 发送方如何恢复未确认报告

下文记录 M8。使用当前代码请先阅读 [M10 的升级顺序、显式终止和备份对账](feedback-termination.md)。中央库已升级到 v7。待发帧收到 `stale-version` 或 `stale-binding` 后可由管理方核准终止。收到 `DeliveryTerminated` 时该帧已结束，未计入会话。

M8 让本地报告方在进程退出后继续投递。每个新授权使用一个独立的发送目录，最多保留一份未确认的签名报告。接收方沿用中央库 v6。先升级接收端，再启用 [Node.js 24 发送模块](../integrations/node/feedback-sender.mjs)。既有手工签名流程仍然可用。

## 接入

1. 由报告方保管 Ed25519 签名私钥和独立生成的 32 字节随机存储密钥。请用应用已有的密钥保管机制，重启时需取回原密钥。CHM 只需登记[授权公钥](agent-feedback.md)。
2. 对一个新的授权创建专属私有目录。路径使用绝对路径，放在本地盘，和中央状态、记忆根分开。Windows 通过目录 ACL 限定访问，Linux 目录建议使用模式 `0700`。
3. 核对目标 `root_id`、`accepts_evidence`、当前版本和绑定位置。只为实际观测到的行为生成[会话报告](session-evidence.md)。同一授权仅使用一个发送队列，等待确认后再暂存下一份报告。

以下代码供能访问 CHM 状态的受信任本机进程使用。路径从仓库根目录算起。首次初始化和重启必须由调用方显式区分。首次初始化只对 `last_seq=0` 且尚未使用的授权执行一次。

```js
import {createSender, openSender} from './integrations/node/feedback-sender.mjs';
import {cliTransport} from './integrations/node/cli-transport.mjs';

// config 包含 directory、project、agentId、privateKey、storageKey。
// privateKey 是 Node Ed25519 KeyObject，storageKey 是 32 字节 Buffer。
export function initializeFreshGrant(config) {
  createSender(config).close();
}

export async function sendOrResume(config, exe, stateDir, nextReport) {
  const sender = openSender(config);
  const submit = cliTransport({exe, stateDir, project:config.project});
  try {
    if (sender.status().pendingSequence === null) {
      const report = await nextReport();
      if (!report) return;
      sender.stage(report);
    }
    return await sender.deliver(submit);
  } finally {
    sender.close();
  }
}
```

`exe`、`stateDir` 是可信 CHM 可执行文件和已登记中央库的绝对路径。`cliTransport` 用标准输入发送签名帧，按次启动 `memory evidence submit`，超时 30 秒。调用方可以显式传入子进程的 `env`。默认继承调用进程环境。不要通过命令行、环境变量或日志传递签名私钥和存储密钥。

签名程序没有中央目录访问权时，请让管理方持有 CLI，由签名程序调用 `sender.deliver(transport)`。自定义 `transport` 接收一条不带换行的 JSON 字符串，返回已解析的完整 CHM JSON 响应。传给 `submit` 时直接写入并关闭 stdin，传给 `serve` 时追加 LF，按顺序读取一行回执。不要再次序列化帧。回执没有接收方签名，通道和管理进程必须可信。

## 投递与故障

`stage` 先生成一次签名，再用 AES-256-GCM 和随机 nonce 密封状态。项目、授权 ID 和签名公钥参与认证。发送方的 `sender.sqlite3` 只把密封后的状态写入业务表，不保存私钥。进程在内存中仍需接触报告和密钥。保密性取决于本机进程、目录权限和密钥管理。

`deliver` 不会在等待回执时持有 SQLite 写锁。收到成功结果时核对协议版本、会话引用、签名载荷摘要和新增数。只有数据库中的密封状态与本次发送时相同，才清空待发帧并推进顺序号。已有其他进程推进时返回 `sender-changed`。重新读取状态，避免覆盖更新的帧。

| 现象 | 调用方处理 |
| --- | --- |
| 进程退出、回执丢失、`transport-failed` | 重新打开原目录。只要 `pendingSequence` 有值，直接重试 `deliver`。间隔重试，避免忙等。 |
| `invalid-ack` | 保留待发帧。检查接收端版本、通道和回执。M7 可能已提交，升级后对原库重发可取得完整回执。 |
| `evidence-full` | 查看[项目容量](evidence-capacity.md)。等待有效期届满或由管理方明确删除选定历史后重试。模块不会自行删除观测。 |
| `agent-denied`、`scope-mismatch`、`sequence-gap`、`invalid-input` | 停止自动重试，核对授权、项目、版本、来源与 `last_seq`。先按 [M10 指南](feedback-termination.md)对账。无法核对历史时应撤销旧授权，为新授权初始化新目录，重新观测后再报告。 |
| `stale-version`、`stale-binding` | 保留原帧，交由管理方显式核准终止。收到 `DeliveryTerminated` 后，原帧已从队列清空，未新增观测。 |
| `sender-state` 或目录无法打开 | 停止投递并核对目录、密钥和备份。切勿在原授权下从零重建。无法核对历史时应撤销并重新授权。 |

[强制退出和跨版本恢复](sender-recovery.md)、[满额后恢复](../scripts/compat/sender-capacity.mjs)、[接收进程资源采样](feedback-soak.md)均使用合成数据。[实测 JSON](compatibility-m8.json)记录两端结果。实验覆盖发送进程被终止且父进程仍保管密钥的场景。报告只有在 `stage` 成功之后才受本地持久化保护。调用方仍负责采集前后的业务一致性、密钥恢复和重试调度。没有安装常驻服务，未验证断电、介质损坏或跨设备传输。
