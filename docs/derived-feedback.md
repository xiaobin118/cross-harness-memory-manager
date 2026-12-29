# 合并后的记忆由谁报告

假设两个 DSH topic A 和 B 经过本机管理者批准，合并成 C，随后发布到 Claude 的 `shared.md`。Claude 探针只在工具返回完整的 C 时才报告一次 `tool-read`。A、B 不增加工具读取次数，C 的会话加载状态仍为 `unknown`。文件回读确认本身也不产生使用观测。

本实现借鉴 [Collaborative Memory 第 3.2–3.3 节](https://arxiv.org/html/2505.18279v1#S3.SS2)，将创建时保存的来源与使用时重新检查的权限分开。本机状态目录仍由管理者控制。签名只授权在指定项目和根上提交反馈，不授予读取父条目、解密、导出、发布或裁决权限。CHM 没有引入论文中的多用户资源授权系统，也无法通过签名验证宿主是否如实报告。

## 在独立状态目录复现

先登记项目 `demo` 的 DSH 根和专用 Claude 根，写入两个普通 topic，按命令输出替换下列大写占位符。每一次 `apply` 前都要核对相应预览。

```sh
chm --state-dir STATE --json memory scan --project demo
chm --state-dir STATE --json memory merge A B
chm --state-dir STATE --json memory apply MERGE_PLAN
chm --state-dir STATE --json memory projection bind C --root CLAUDE_ROOT --path shared.md
chm --state-dir STATE --json memory projection plan BINDING
chm --state-dir STATE --json memory apply PROJECTION_PLAN
chm --state-dir STATE --json memory scan --project demo
chm --state-dir STATE --json memory agent grant --project demo --root CLAUDE_ROOT --public-key PUBLIC_KEY_HEX
chm --state-dir STATE --json memory load-status --project demo --authenticated-only
```

用 [签名反馈协议](agent-feedback.md) 的 `evidence submit` 或 `serve` 提交。仍只复制输出端点的 `memory_id`、`source_id`、`version`、`binding_position`，增加真实观察到的 `kind`。合并产物拒绝 `--evidence-stdin` 和 `evidence record`。对普通直接来源，原有未签名入口不变。

## 如何读状态

| 字段 | 含义 |
| --- | --- |
| `lineage.merge_plan_id`、`lineage.decision_position` | 重新核对的合并预览与批准事件。来源是中央事件和可重建的计划视图。 |
| `lineage.inputs` | 按合并顺序列出父记忆 ID 和当时的版本。有问题的输入另列 `blockers`。使用 `--into` 时第一项是目标原版本。 |
| `publication_plan_id`、`binding_position` | 正向投影计划和仍与绑定匹配的确认位置。`root_id` 与 `source_id` 标明实际端点。撤销不算发布。 |
| `export_blockers` | 合并结果由管理器生成，仍有 `unverified-source`，`context` 继续扣留正文。 |
| `feedback_requires_signature` | 合并产物为真，提交时再检查签名、项目、根和授权 ID。 |
| `feedback_blockers` | 为空才有 `accepts_evidence=true`。即使根已有有效授权，其他根的签名仍无效。 |

以下情况都要重新检查当前资格，不能用发布收据代替。

- `publication-required` 表示当前绑定缺少本版本正向投影确认。`capture-not-current` 表示尚未确认干净的采集状态或匹配的目标快照。先完成扫描与投递。检查以已记录的扫描为准，不重新打开宿主文件。
- `input-blocked` 时，检查每个输入的 `blockers`。例如父条目已经改版会出现 `changed-revision`，即使又改回了原文也一样。受限、已密封、存在冲突、待投递、根不唯一或无法验证的来源都会阻止反馈。只接受能追溯到直接观测或明确选中分支的输入。嵌套合并、手写裁决等缺少直接来源的输入仍被拦截。输入缺失或无法核对原批准事件时不展示来源列表，返回 `unverified-merge`。
- `active-grant-required` 表示目标根缺少有效授权。撤销后，旧记录在保留期内仍可查询，但不再有效。重新授权同一公钥产生新的授权 ID，不会恢复旧记录。
- 发布后若 A 改版，C 的 `file_published` 仍可为 `confirmed`。已有观测的 `current` 变为假，新序号被拒绝。授权仍有效时，最后一帧的精确重试可补回执，新增 0 条。

资格检查复用中央库 v7 和采集队列 v1。不会保存新的正文、签名载荷或授权副本。使用[显式终止](feedback-termination.md)处理旧报告时，历史位置必须对应真正生效过的正向投影。撤销收据和保留旧绑定位置的重复发布收据都不能作为依据。以下测试只使用临时根、合成 Markdown 和临时密钥。

```sh
cargo +stable test --locked --offline --test agents lineage
cargo +stable test --locked --offline --test load_status --test context --test diagnose --test merge
```
