# M10 · 处置失效的签名报告与备份对账

## 升级顺序与权限

先停止所有旧进程并备份整组状态，再升级接收端，最后升级[发送模块](../integrations/node/feedback-sender.mjs)。正常打开中央库会在一个事务中将 v6 升到 **v7**。授权表增加 `last_termination`，旧游标的值为 NULL，已提交的旧帧仍按成功重试处理。旧版接收端无法打开 v7。回退需要恢复完整的升级前备份。禁止让已打开的旧版 `serve` 进程跨越升级。

签名帧与成功回执沿用 v1。M8 发送端会将没有 `receipt` 的终止回执判为 `invalid-ack` 并保留待发帧。用新版发送端重新打开原目录，再次 `deliver` 即可核对。发送库仍用原密钥和原密封格式，新增的上次摘要及处置结果只保存在密文中。旧快照缺少上次摘要时，对账会明确报告无法核实。

管理权来自受信任的本机状态目录和进程边界。只有管理方可以调用 `terminate`，只向报告方开放普通的 `submit` 或 `serve`。不要把管理命令透传到报告方可任选参数的接口。签名验证的是报告方的原载荷，管理回执仍依赖可信通道。管理操作需要同时提供原帧及此前核准的载荷摘要。摘要覆盖签名域、项目、授权、顺序号及完整报告，不能用会话引用代替。

## 先判断是否还能重试

| 普通投递的结果 | 处理方式 |
| --- | --- |
| 传输失败或回执丢失 | 重新打开原队列并重发同一帧，限制重试次数和频率。不得为相同序号重新签名。 |
| `evidence-full` | 查询 `memory evidence capacity --project demo`。等待到期或由管理员明确遗忘选定会话再重试。满额不会自动删除记录或推进序号。 |
| `stale-version`、`stale-binding` | 管理方核对退回的报告以及 `checkpoint().pendingDigest`，确认能放弃整批观测后显式终止。只有版本或绑定位置已被后续事件取代的报告才可终止。 |
| `invalid-input`、`scope-mismatch`、`agent-denied` | 核查编码、观测来源、所属根、当前资格和授权。根不可用、报告不合规或无法证明曾经存在的绑定均不得当作可终止的旧帧。 |
| `sequence-gap` | 停止投递并按下节对账。不要改序号、重置发送目录或覆盖未知的游标。 |

接收端先验签，再在同一笔写事务中复核有效授权、公钥、项目、授权根、下一序号及整批观测。当前端点必须允许反馈。对失配项，接收端还要找到同项目、记忆、版本和绑定位置的历史事件，并验证当时的来源。未知来源、未来位置、临时不可用或混入其他根的批次均不会终止。混合新旧观测时，核准终止会丢弃整批，不保留其中的当前观测。

管理方可以将原帧通过标准输入送入以下命令。一次处置只对应一份已复核的摘要。命令拒绝从 `--key-stdin` 读取。

```sh
chm --state-dir STATE --json memory evidence terminate --project demo --expected-digest APPROVED_DIGEST
```

成功终止会原子更新授权的最后序号、摘要和原因，不写入观测，不清理历史，不撤销授权。其他有效会话继续计数。以下为缩短标识后的示意响应。

```json
{"schema_version":1,"termination":{"agent_id":"…","sequence":2,"payload_digest":"…","reason":"stale-version"}}
```

同一帧如已成功提交，`terminate` 仍返回 `receipt` 和 `inserted=0`，即使正文后来已改。对仍能正常提交的下一帧，管理命令返回 `not-stale` 并保持两端进度。重试最后一帧时，`submit`、`serve`、`terminate` 都返回相同的处置类别和摘要。撤销后拒绝重放。授权只保存最后一次处置，下一帧确认后旧序号返回 `sequence-gap`。需要长期审计时由管理方保管已脱敏的处置记录。

```js
import {DeliveryTerminated,openSender} from './integrations/node/feedback-sender.mjs';
import {cliTerminationTransport} from './integrations/node/cli-transport.mjs';

// 仅管理进程使用，approvedDigest 来自已复核的待发帧。
export async function retire(config,receiver,approvedDigest) {
  const sender = openSender(config);
  try {
    const receipt = await sender.deliver(cliTerminationTransport(receiver,approvedDigest));
    return {accepted:true,receipt};
  } catch (error) {
    if (!(error instanceof DeliveryTerminated)) throw error;
    return {accepted:false,sequence:error.sequence,reason:error.reason};
  } finally {
    sender.close();
  }
}
```

只有终止回执中的授权、序号、摘要、原因均匹配且本地待发密文未被其他进程替换，发送端才清空该帧并抛出 `DeliveryTerminated`。这也适用于普通 `deliver` 收到的历史终止回执。此时可以重新观测并暂存下一帧。不得把旧报告改成新的版本号重发。

## 恢复后先只读对账

停写后，同批备份中央状态目录（含注册表、中央库、采集队列、快照及 SQLite 旁文件）、各授权的独立发送目录，单独保管恢复所需密钥。由备份系统记录不可混淆的批次标识、各授权进度和根 ID。先恢复到隔离目录并保持停写。用 `memory agent cursor` 以只读方式查询单个授权的项目摘要、公钥指纹、根、撤销标志和最后进度。该命令支持 v6 和 v7，不创建新库或执行迁移。SQLite 读取 WAL 模式的库可能需要创建共享内存等旁文件。

```sh
chm --state-dir STATE --json memory agent cursor --project demo --agent AGENT_ID
```

```js
import {reconcileSender} from './integrations/node/feedback-sender.mjs';
import {readCliCursor} from './integrations/node/cli-transport.mjs';

// config 包含 directory、project、agentId、privateKey、storageKey。
// receiver 包含 exe、stateDir、project，可传入独立的 env。
export async function inspect(config,receiver,rootId,senderBatch,receiverBatch) {
  const cursor = await readCliCursor(receiver,config.agentId);
  return reconcileSender(config,cursor,{rootId,senderBatch,receiverBatch});
}
```

对账仅比较两个快照，不会自动投递、确认、补写或调序。已有发送实例也可调用 `sender.reconcile(cursor,options)`。先核对项目、授权、公钥指纹和预期根。身份不符会抛出 `grant-mismatch`。返回的 `progress` 独立反映两端已确认序号的相对进度，`batchMatch` 只比较调用方提供的标签，缺少任一批次时为 null。批次不一致、未知或确认历史不足时，先核对备份清单和备份之后的撤销、遗忘和待发帧，再决定是否恢复写入。

| `status` | 含义 |
| --- | --- |
| `in-sync`、`pending` | 可比游标相同，后者尚有下一帧。相同游标无法证明整库属于同一备份。 |
| `retry-accepted`、`retry-terminated` | 接收方最后序号和摘要与待发帧一致。确认历史无冲突后重发原帧取回原处置。 |
| `receiver-behind`、`sender-behind` | 相应一端落后，现有待发帧无法解释进度差。 |
| `digest-mismatch`、`disposition-mismatch` | 同序号的已确认或待发摘要不同，或同一载荷的处置结果不同。 |
| `grant-revoked`、`digest-unavailable`、`batch-mismatch` | 授权已撤销、旧快照缺摘要或批次有差异。 |

有分歧时优先恢复同批备份。历史无法核实，应由管理员撤销并重新授权，在新目录重新开始观测。撤销使当前授权的旧会话失去有效性，遗忘只删除指定会话，二者影响不同。

## 设计依据与复验

沿用本机 SQLite 和原签名协议。[NATS Go 的 Term、TermWithReason 与 NakWithDelay](https://github.com/nats-io/nats.go/blob/main/jetstream/message.go#L55-L80)将停止重投和延迟重投分开。[AWS 的幂等请求设计](https://aws.amazon.com/builders-library/making-retries-safe-with-idempotent-APIs/)建议识别相同请求标识下的参数变化。[SQLite 的 WAL 文档](https://sqlite.org/wal.html)说明多个数据库之间的提交不具备整体原子性，因此备份需要另行协调。

```sh
cargo +stable test --locked --offline --test agents --test evidence_schema --test evidence_capacity --test evidence_wire --test evidence --test load_status
node --test integrations/node/feedback-sender.test.mjs
node scripts/compat/sender-reconcile.mjs target/debug/chm
node scripts/compat/sender-capacity.mjs target/debug/chm
node scripts/compat/sender-recovery.mjs target/debug/chm
```

Windows 用 `target/debug/chm.exe`。`sender-reconcile.mjs` 可额外传入 M8 CLI 路径演练 v6 升级及旧版拒读，`sender-recovery.mjs` 可额外传入 M7 CLI 路径检查缺摘要回执。探针使用独立临时目录和合成报告，不验证断电、介质损坏、密钥丢失或真实宿主加载。
