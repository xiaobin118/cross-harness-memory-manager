# M9 · 按已审阅的版本导出

`search` 的命中可能在下一次 `context` 调用前被插件编辑。默认按 ID 导出调用时的最新已采集版本。需要把已审阅的版本交给另一个 agent 时，可使用下列约束。

```sh
chm --state-dir STATE --json memory scan --project demo
chm --state-dir STATE --json memory root status --project demo
chm --state-dir STATE --json memory search orchard --project demo
chm --state-dir STATE --json memory load-status --project demo
chm --state-dir STATE --json memory context --project demo --ids ID1,ID2 --expect-version 1,3 --require-clean
chm --state-dir STATE --json memory context --project demo --ids ID1 --expect-version 1 --expect-binding SOURCE_ID@POSITION
```

- 将 ID 和版本换成同一批搜索结果中的值，保持顺序一一对应。指定版本时重复 ID、非正版本或数量不符会被拒绝。需要固定某个端点时，另从同项目的 `load-status` 取对应的 `source_id` 和 `binding_position`，按相同顺序提供。每项指定一个绑定，检查它仍属于该条目且位置未变。导出正文仍遵守原有来源验证。
- 借鉴 [HTTP If-Match 的条件读取语义](https://www.rfc-editor.org/rfc/rfc9110.html#name-if-match)，在打开正文、应用条数和字节预算之前核对整批条件。任何已选修订或指定绑定变化均返回 `stale-version`，不存在或项目不符返回 `item-missing`，stdout 为空。调用内仍会在读取正文后再次检查整批。版本一致也不会绕过冲突、密封或来源限制。
- [notify 的重新扫描信号](https://docs.rs/notify/latest/notify/struct.Event.html#method.need_rescan)和采集失败都可能让根需要重扫。普通导出保留离线读取，正文项的 `capture_warnings` 或 Markdown 标题下方会显示采集警告。原有 `warnings` 数组仍只表示被拦截的条目。严格模式 `--require-clean` 要求所有选中条目的绑定根均已成功扫描、没有 dirty 或 gap 且没有待投递项，否则整批返回 `capture-not-clean`。建议调用者同时检查常规阻断警告和截断状态。
- `root status` 按项目返回不含路径的 `root_id`、`scanned`、`last_success_at`（Unix 秒）、`dirty`、`gap` 与 `pending`。它读取登记与采集队列，即使中央库不可用也可诊断。成功时刻指采集事务提交的那次扫描，包括未发现改动的扫描。通过 [SQLite UPDATE OF 触发器](https://www.sqlite.org/lang_createtrigger.html)在原事务中记录。旧 v1 队列无需重建，首次升级后成功扫描前时间可能为 null。无法从历史变更时间推算上次成功扫描。
- `dirty` 指需要重扫，`gap` 表示扫描恢复后可能遗漏中间变化。`pending` 只计未确认的事件。状态干净仍然无法证明外部程序在扫描后没有写入。
- `scan`、`watch --once` 或 `recover` 发生业务错误时，已经成功投递的事件保留确认，未报告的缺口也保留。下次成功生成报告时，采集队列用同一事务清除本批所列根的 `gap`，并将根 ID 放入 `gaps`。可运行 `scan --project demo` 单独核对已恢复的项目。持续运行的 `watch` 可以在同一行报告采集错误和成功投递的缺口。数据库提交与终端输出分开，输出断管不保证重发缺口报告。
- 全局 `scan` 在一根采集失败后继续捕获其他根，独立项目可投递。与失败根同项目的变更保存在本地队列中，直到可按原顺序投递。命令仍报告非零退出码，可按项目查询 `root status`，修复故障后重试。中央库整体不可用时所有投递都依赖恢复。
- `watch` 按根处理采集通知。一个根暂时不可用时，同项目的其他根仍能采集并投递，`watch --once` 在尝试投递后返回采集错误。两种模式在投递时都保留项目内的顺序。某个项目核对旧事件、识别回写或接收变更失败时，后续同项目事件留待重试，其他项目仍能继续处理。

在临时目录复现上述边界可运行 `cargo +stable test --locked --test capture_policy --test context_cli --test recovery_cli`。
