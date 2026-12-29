# 本地 Agent 签名反馈

M10 新增[显式终止与只读对账](feedback-termination.md)。`submit` 和 `serve` 重放最后一帧时可能返回顶层 `termination`，仅 `receipt` 代表提交成功。

M8 起可使用[可恢复的发送模块](durable-feedback.md)。签名提交的成功回执新增 `receipt.payload_digest`，值为已签名字节（前缀、LF 与载荷原文）的 SHA-256 小写十六进制摘要。首次提交与精确重试均返回此字段，未签名报告的回执保持原格式。同一会话引用可对应多个顺序号，发送方清除待确认帧前应核对摘要。

要回答“哪个报告方观察到这个版本被使用”，为每个报告方单独分配密钥，按项目和已登记根目录授权。查询时加 `--authenticated-only`，只汇总授权仍有效、版本和绑定位置仍匹配的签名观测。

## 使用边界

- 由状态目录的管理者执行授权、撤销和查询。授权范围是一个项目中的一个根目录，权限只涉及反馈。签名不赋予文件读写、解密、导出或冲突裁决权限。
- 授权依据是通过受信任途径取得的 Ed25519 公钥。CHM 只接收原始公钥的 64 位小写十六进制表示。私钥由报告方保管，示例使用临时进程内密钥。持有私钥的程序仍有可能提交不实观测，签名无法证明模型理解或采纳了记忆。
- 本机状态目录是管理边界。有直接写权限的进程可以改动授权和状态。请将签名方与状态目录分开，通过受控管道传递报告。此版本没有安装系统服务、网络监听器或个人 harness 钩子。M5 未签名入口保持可用。
- 首次正常打开中央库会事务性升级至 SQLite v7，保留 v5 观测的未认证属性和 v6 授权游标。升级前停止旧写入者并在所有进程退出后备份整个状态目录和所有发送目录。旧版程序不支持已升级的库。

## 管理授权

使用隔离的测试状态目录。先登记根目录、扫描、查询 `load-status`。将下例的 `ROOT_ID` 替换为对应项目的根 ID，`PUBLIC_KEY_HEX` 替换为报告方公钥。不要传入私钥。

M7 起，`load-status` 每行的 `root_id` 对应 `root list` 中的 `id`。同一项目有多个同类根时，先匹配授权的 `root_id`，再选 `source_id`。报告只包含原有定位字段，根 ID 不加入签名载荷。

```sh
chm --state-dir STATE --json memory root list
chm --state-dir STATE --json memory scan --project demo
chm --state-dir STATE --json memory load-status --project demo
chm --state-dir STATE --json memory agent grant --project demo --root ROOT_ID --public-key PUBLIC_KEY_HEX
chm --state-dir STATE --json memory agent list --project demo
```

相同项目、根和公钥的有效授权重复登记时返回原 `agent_id`，保留 `last_seq`。同一根可授权给多个报告方。每个授权拥有独立的顺序号，新授权从 1 开始提交。对同一授权应串行发送，等待确认后再提交下一条。

## 报告协议

构造 [M5 报告](session-evidence.md)，只使用 `accepts_evidence=true` 的端点。每批只覆盖授权根中的记录。字段必须严格匹配，不能携带正文或路径。每次会话独立生成高熵随机 `session_id`，重试时保持不变。

协议中的对象一律用具名字段表示，`producer`、`kind` 用字符串。接收方拒绝位置数组、对象形式的枚举值、重复键和额外字段。这个检查也适用于未签名和一次性观测。

下例使用 Node.js。传入的 `privateKey` 为报告方的 Ed25519 私钥对象，`report` 是 M5 对象。内部载荷只序列化一次，签名覆盖固定前缀、一个 LF 字节和载荷的原始 UTF-8 字节。外层 JSON 中的 `payload` 为字符串。

```js
import {sign} from 'node:crypto';

function envelope(privateKey, agent_id, sequence, report) {
  const payload = JSON.stringify({
    schema_version: 1, project: 'demo', agent_id, sequence, report
  });
  const bytes = Buffer.from('chm-evidence-v1\n' + payload, 'utf8');
  const signature = sign(null, bytes, privateKey).toString('hex');
  return JSON.stringify({payload, signature});
}
```

单次调用使用 `submit`，多次调用可复用同一个前台 `serve` 进程。以下重定向仅展示输入格式。实际可以直接传递管道，避免将报告写入文件。

```sh
chm --state-dir STATE --json memory evidence submit --project demo < envelope.json
chm --state-dir STATE --json memory evidence serve --project demo < reports.ndjson
chm --state-dir STATE --json memory load-status --project demo --authenticated-only
chm --state-dir STATE --json memory evidence list --project demo
chm --state-dir STATE --json memory agent revoke --project demo --agent AGENT_ID
```

- 外层上限 128 KiB，内层载荷上限 64 KiB。签名为 128 位小写十六进制。两种输入均不能与 `--key-stdin` 共用。流式模式以 LF 或 CRLF 分隔，最后一条也可由 EOF 结束。每行返回并立即刷新一条 JSON。错误行会返回错误码，后续行继续处理。发送方应同步读取响应，不能仅凭进程退出码认定所有报告成功。
- 成功返回 `receipt.session_ref` 和 `receipt.inserted`。最新一次已确认载荷按完全相同的字节重试，返回新增 0 条，不刷新保留时间。状态和顺序号在同一事务中更新。若提交期间连接中断，可重启服务后重送最后一条，或检查 `agent list` 的 `last_seq`。
- 错误签名或已撤销授权返回 `agent-denied`。跳号、较旧序号和复用当前序号提交不同载荷均返回 `sequence-gap`。错误不推进序号。更换私钥时撤销旧授权，登记新公钥，使用新授权 ID 重新计数。
- 撤销后，旧观测仍可在保留期内查到，`current` 变为假。重新登记同一个公钥会获得新 ID。删除或过期的观测不会因原序号重试而恢复。持有有效授权的报告方仍可用新序号重新报告。需要禁止后续提交时应先撤销授权。
- `authenticated_sessions` 按授权、报告类型和会话引用去重。默认状态还汇总未签名观测。启用 `--authenticated-only` 时，`recorded_sessions` 与两项使用标记均排除未签名观测，不能叠加一次性输入。发布状态始终来自 CHM 自身的投影收据。请勿同时通过签名和未签名路径提交同一次会话，以免被分别计数。

## 本地复现

```sh
cargo +stable test --locked --test agents --test evidence --test evidence_schema
cargo +stable build --locked
node scripts/compat/agent-streams.mjs target/debug/chm
```

Windows 使用 `target/debug/chm.exe`。并发脚本创建两个临时签名方和两个接收进程，共发送 1024 行，检查重复投递、进程重启后的重试和撤销隔离。另见 [DSH 真实宿主联调](dsh-host.md)和[两端实测数据](compatibility-m6.json)。测试只覆盖有限时长的本地运行。
