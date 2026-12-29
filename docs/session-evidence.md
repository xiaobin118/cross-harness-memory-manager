# M5 · 跨会话记忆证据

本页描述未签名的本地观测。M6 沿用报告结构，新增[按根授权和签名提交](agent-feedback.md)。只统计有效签名观测时，使用 `load-status --authenticated-only`。

`memory load-status` 汇总当前端点已报告的使用情况，`memory evidence list` 显示每条观测属于哪个会话。投影成功、首轮带入正文、工具成功返回正文是三件独立的事。只有后两种观测可以通过此接口保存。CHM 没有在个人 harness 中安装后台钩子。

## 在临时状态目录中试用

先按 [DSH 联调](dsh-host.md)使用合成项目完成一次自动反馈。探针在进程结束时删除临时目录。接入其他调用方时，以下命令应使用同一个测试状态目录和已经登记的项目。

```sh
chm --state-dir STATE --json memory scan --project demo
chm --state-dir STATE --json memory load-status --project demo
chm --state-dir STATE --json memory evidence record --project demo < report.json
chm --state-dir STATE --json memory evidence list --project demo
chm --state-dir STATE --json memory evidence list --project demo --session SESSION_REF
chm --state-dir STATE --json memory evidence forget --project demo --session SESSION_REF
chm --state-dir STATE --json memory evidence purge-expired --project demo
```

`report.json` 是标准输入的示意。可以用管道直接传递，避免在磁盘保存原始会话标识。复制 `load-status` 中 `accepts_evidence=true` 的同一条记录的四个定位字段。下面的占位值需要替换为真实观测值。

```json
{
  "schema_version": 1,
  "producer": "external",
  "session_id": "RANDOM_SESSION_ID",
  "observations": [
    {
      "memory_id": "MEMORY_ID",
      "source_id": "SOURCE_ID",
      "version": 1,
      "binding_position": 7,
      "kind": "session-loaded"
    }
  ]
}
```

- 先固定端点和版本，观察后重扫并核对。只有首轮上下文中含该版本正文才发送 `session-loaded`。工具请求成功并在返回值中看到该版本正文时发送 `tool-read`。未观察到时无需提交。没有针对模型采纳行为的判定。
- 一份报告只描述一个会话。输入不超过 64 KiB，观测数组不能为空，不能附带正文、路径、额外字段或 `--key-stdin`。同一会话的两个行为可以分两次提交。调用方在重试时须复用原始会话标识。
- `producer` 可为 `external` 或仅用于 DSH 端点的 `dsh-headless`。该字段由调用方声明。CHM 核对项目、来源、版本、绑定位置和当前策略，无法鉴别发送者或验证远端行为。报告不能授权解密、导出、裁决或回写。
- `session_id` 使用每次会话独立生成的随机值，例如 UUID。限制为 1–128 个 UTF-8 字节，拒绝纯空白和控制字符。只保存按项目、来源类型和原始标识计算的 SHA-256 引用。引用是可关联的假名，低熵标识可能被猜到。不要填入账号、密钥、用户姓名或路径。

## 读取和撤销

成功写入会返回 `receipt.session_ref` 和新增行数 `receipt.inserted`。重复提交同一项目、来源类型、会话、端点、版本、绑定位置和行为的记录，新增行数为 0，原记录时间保持不变。写入与当前版本检查处在同一事务，整批任一观测无效则回滚全部改动。

`list` 按接收时间从新到旧列出，`recorded_at` 是本机接收时的 Unix 秒数。版本或绑定位置变化、冲突、待处理输入、受限标记等都会使不再匹配的观测显示为 `current=false`。历史行不会给新版本记入使用次数。不同项目或来源类型使用同一个原始标识，会得到不同引用。

`load-status` 的 `recorded_sessions` 按端点统计当前有效的不同会话引用数。同一会话的两种行为只计一次。两列均为 `reported` 时，需按引用查询明细才能判断是否来自同一会话。[一次性报告](load-status.md)仍然只影响本次输出，不增加计数。

`forget` 仅删除指定项目和会话引用的观测。重复删除返回 `deleted=0`。删除前请先停止上游重试。删除和过期均不创建永久拒绝记录，后续重新提交且仍满足条件的报告会作为新证据保存。

## 存储与兼容性

M5 将中央库的 SQLite 结构从 v4 升至 v5，M6 继续升级至 v6。首次打开时自动迁移。升级前请停止使用旧版的监听进程，并在所有写入者退出后备份完整状态目录。旧版 CLI 无法打开新版中央库。已验证从 v4 升级时保留先前的历史、检索和采集状态，迁移失败时回滚。

`load_evidence` 与中央库共用事务，独立于不可变记忆事件。重建视图会保留现有观测，已删除的观测不会从事件中恢复。逻辑删除不能保证从 WAL、旧备份或磁盘中安全擦除。

默认保留 30 天，从本机首次接收开始计算。过期后查询立即忽略，下一次同项目成功写入或执行 `purge-expired` 时清理。每项目最多保留 4096 条有效期内的观测，过期前的旧版本行也占容量。超限返回 `evidence-full`，不会自动淘汰其他会话。数量上限和期限为本版的固定默认值。
