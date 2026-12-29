# 开发交接 · Windows 与 Linux 兼容性

## 当前基线

[任务 1–8](docs/superpowers/plans/2026-12-29-local-memory-feedback-loop.md) 已在 `28e83dc` 合入 main。[任务 9–12](docs/superpowers/plans/2026-12-30-scoped-retrieval-and-context.md) 在 `dev/scoped-retrieval-and-context` 的 `e8bd050` 完成。当前分支 `dev/harness-compatibility` 在此基础上增加隔离会话验收。首次运行请读[初始化指南](INITIALIZE.md)。中央状态、事件与离线协议见[批准设计](docs/superpowers/specs/2026-12-29-cross-harness-memory-manager-design.md)第 19–26 节，检索和隐私边界见第 9、11 节。

## 已验证的反馈闭环

DSH 的项目记忆和 Claude 的目标文件最初都有内容 A。DSH 插件写入 B，Claude 端有人同时写入 C。CLI 应保存共同基线及两端内容，展示冲突，让用户选择 B 或 C。选择 B 后执行回写计划，应能恢复先前的 C。重启和重复扫描后，只看见一次有效回写，中央正文版本保持稳定。Codex 在首轮也作为只读来源接入。

| 已定约束 | 实现时的含义 |
| --- | --- |
| 中央记忆库拥有长期版本，harness 和插件会自行写文件 | 把外部变化作为事件导入。用最后共同基线判断分歧，观察到自己的回写只推进确认位置。 |
| 身份与内容分别记录 | 同一来源编辑后保持 `SourceId`；不同项目里同名的 topic 各有自己的 ID。跨来源共享 `MemoryId` 需要显式绑定。 |
| 修改目标要先预览并显式 apply | 首次回写选管理器拥有的独立 Markdown。对于其他程序可能同时修改的文件，单靠 hash 检查后 rename 仍有竞争窗口。 |
| 合并默认保留源条目 | 省略 `--into` 时新建 memory；显式给出目标时才修改已有条目。 |
| 敏感正文在首次落盘前加密 | 事件中的敏感内容载荷只含 `blob_ref` 和 `ciphertext_hash`；离线队列、备份和搜索索引也要遵守该边界。 |

## 任务 9–12 的复现步骤

1. 在独立临时目录登记 demo 的 DSH 和 Claude 根，另给 other 登记一个同名 DSH topic。按 README 的[回写步骤](README.md#回写与撤销)将 demo 的初始 A 发布到管理器独占的 shared.md。
2. 将 demo 的 DSH topic 改为“在发布前检查构建缓存是否过期”，扫描后用“缓存”和“构建缓存”检索。两条查询都应返回同一个 demo ID，版本为 v2。用 [diagnose 和 context](README.md#项目诊断与上下文导出) 分别检查元数据及导出。other 的 ID 混入选择时整批失败。
3. 把 Claude 目标改为 C 并重扫。相同 ID 仍可被检索，诊断出现 open-conflict，context 的 items 为空。选择 source 后重新导出，正文为 C，版本为 v3，来源为 Claude。逐步比较读取前后的文件字节、审计和重复导出结果。

Windows x64 的发行版 CLI 已用两个临时项目完成上面三步。以下为本次合成输入在发生冲突时的 JSON 输出，保留了实际生成的 ID。

```json
{
  "schema_version": 1,
  "items": [],
  "warnings": [
    {
      "memory_id": "cc114edd277d27df29987f773f7ca61d",
      "version": 2,
      "reasons": [
        "open-conflict"
      ]
    }
  ],
  "truncated": false
}
```

```sh
cargo +stable fmt --check
cargo +stable clippy --locked --all-targets -- -D warnings
cargo +stable test --locked --all-targets -- --nocapture
cargo +stable build --release --locked --offline
```

Windows x64、Rust 1.95.0 上 172 项测试通过，0 失败，0 忽略。单独跑权限测试时，受限环境可能拒绝创建链接或设置 DACL。项目检索的性能结果和复现程序见[检索基准](docs/retrieval-baseline.md)。

## M3 兼容性与下一步

[隔离会话验收](docs/harness-compatibility.md)记录了两端测试和首轮请求的证据。[兼容性矩阵](docs/adapter-support.md)分别标注 fixture、上游生成文件和实际会话。保持现有权限边界，禁止把投影收据或 context 的 candidate 当作加载证明。

下一步优先验证完整 DSH 宿主和原生 Linux 上的 Claude Code。再以合成标记区分首轮加载、工具按需读取和模型使用。若要在产品中展示加载状态，应保留版本、配置、证据来源和未知状态。系统凭据库往返与掉电恢复仍需单独验证。
