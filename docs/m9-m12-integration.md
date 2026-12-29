# M9–M12 集成评审

**建议保持项目内 FTS5 与中文连续字面检索作为默认值。** 这次对照发现，混合检索能改善候选覆盖，也会把相似但不适用的记忆带入上下文。在本次本地模型上，它比字面检索少通过一题。样本只有 16 道合成配置题，尚不能据此判断其他模型、真实代码仓库或长期使用的收益。

## 本轮交付

从 M8 的 `96aa302` 开发。最终验收的 Rust 实现位于 `37a1e1f`，模型运行器及汇总在同一开发分支。详细计数和逐题结果见[两端回归与模型实测](acceptance-m9-m12.json)和[Windows 固定规则对照](compatibility-m12.json)。

| 里程碑 | 已验证的行为 | 保留的边界 |
| --- | --- | --- |
| [M9](capture-policy.md) | 同一 ID 从 v1 变 v2 时，指定 v1 的整批导出在读取正文前失败。缺密钥导致失败时，即使待投递数为零，旧快照也带采集警告。独立项目继续投递及复核。 | 默认按 ID 取最近快照。状态干净仍可能有未扫描的外部编辑。失败命令会保留尚未报告的缺口，成功提交后若终端断管，程序无法保证调用者已收到输出。 |
| [M10](feedback-termination.md) | 管理方核准的真实过期帧可终止，丢回执时仍能重取终止结果，不计入观测。已成功帧仍返回原成功类别。恢复单端旧备份可区分谁落后以及同序号不同载荷。 | 中央库 v7，每项授权仅保留最后一次处置。备份批次由调用方提供。回执依赖受信任的本机通道。对账不会自动改号、修复或删除数据。 |
| [M11](derived-feedback.md) | 批准合并、发布到独占 Claude 文件、重扫后，目标授权的签名观测只记在该端点。父条目改变、来源变敏感、根失效或授权撤销时重新判断历史有效性。 | 原导出保护保持有效。嵌套合并和无法追溯到直接观测的父条目仍被阻止。旧路径的发布回执本身不证明正文被使用。 |
| [M12](utility-benchmark.md) | 直接调用真实 CLI，复用 SQLite FTS5、scikit-learn 字符 TF-IDF 和余弦相似度、llama.cpp 与 Python CSV。任务验证比较实际产物字节。 | 混合检索只在测试进程内存中运行。运行时没有引入消息中间件、在线模型服务或新的生产存储。 |

## Windows 与 Linux 本地回归

| 平台 | Rust 通过 | Rust 忽略 | Node.js 通过 | Python 通过 |
| --- | ---: | ---: | ---: | ---: |
| Windows x64 | 222 | 1 | 17 | 7 |
| Ubuntu 24.04.2 x86_64，WSL2 | 221 | 1 | 17 | 7 |

两端均未运行需显式启用的真实系统凭据库测试。Windows 临时硬链接测试在具备链接权限的本机环境执行。两端都通过了真实 CLI 的发送进程强停、签名帧精确重放、备份时间差对账和 4,096 行满额后释放重试。Windows 额外使用 M7 和 M8 的旧版二进制，验证旧版成功回执重取及 v6 升级、旧接收端拒绝读取 v7。没有运行云端 CI、macOS 或断电测试。

**Fixture 解析通过。** 两端的合成 DSH、Claude 和 Codex 文件经过临时登记根和独立状态库。评测还核对跨项目、冲突、旧修订和密封来源的排除。

**真实 harness 加载已验证的范围。** [M7](compatibility-m7.json)和 [M8](compatibility-m8.json)留有真实宿主配合本地模拟模型端点的历史证据。M9–M12 没有重跑 DSH、Claude Code 或 Codex 会话。下列离线生成直接调用本地模型，未通过上述三个宿主，未产生宿主加载声明。

## 16 题的五组配对结果

固定规则的 Windows 和 Ubuntu 结果相同。Windows 另用同一份无条件标签的 80 个提示执行两次 Qwen2.5-0.5B-Instruct Q4_K_M 本地推理，每题每组每种模式各一次。重新构造快照并核对所有提示 ID 后，用相同构建程序评分。

| 输入 | 固定规则通过 | 模型普通 JSON 通过 | 模型限字段通过 | 限字段救回 / 退化 | 限字段总 token |
| --- | ---: | ---: | ---: | ---: | ---: |
| 关闭记忆 | 8 | 0 | 8 | 0 / 0 | 2,063 |
| 人工选对 | 15 | 0 | 11 | 3 / 0 | 2,135 |
| 字面检索 | 10 | 0 | 8 | 1 / 1 | 2,122 |
| 同项目无关材料 | 0 | 0 | 2 | 2 / 8 | 2,290 |
| 混合补查 | 11 | 0 | 7 | 1 / 2 | 2,147 |

1. **格式约束影响很大。** 普通 JSON 组 77 次返回构建程序不接受的字段或类型，3 次未生成完整可接受的对象。全部计入分母。观察到这些失败后才加做限字段对照，属于探索性实验。两组使用不同并发度，不用来比较运行时间。
2. **命中之后仍会损失有效信息。** 9 道有答案的题中，字面检索选中 6、预算内导出 5、正文最终可见 4。混合检索分别为 8、7、6。7 道无答案题，字面组正确留空 7 次，混合组 6 次。两个额外候选帮助固定规则处理拼写和词序变化，模型没有把它们转化为额外通过。
3. **任务通过也可能是偶合。** 无关材料里的引号选项碰巧让限字段模型通过两题，同时让原本能通过的八题退化。字面组救回中文题，错用过期例外导致另一题失败。混合组额外把 staging 的约定误用于相似请求。下次应加入独立任务集、多种模型及多次运行，分别评估拒答、任务净收益和成本，再考虑启用默认补查。

评测设计借鉴 [VibeMemBench 的可执行任务对照](https://arxiv.org/html/2609.23570v1)、[MemDev-Bench 对救回与退化的区分](https://arxiv.org/html/2610.27524v1)和 [LongMemEval 对无答案样本的单独评估](https://github.com/xiaowu0162/LongMemEval)。本次没有运行这些论文的完整基准。

## 复验入口

```sh
cargo +stable test --locked --offline --no-fail-fast --quiet
cargo +stable fmt --check
cargo +stable clippy --offline --locked --all-targets -- -D warnings
cargo +stable build --release --locked --offline
node --test scripts/compat/common.test.mjs scripts/compat/signed-feedback.test.mjs integrations/node/feedback-sender.test.mjs
node scripts/compat/sender-reconcile.mjs target/debug/chm
node scripts/compat/sender-recovery.mjs target/debug/chm
node scripts/compat/sender-capacity.mjs target/debug/chm
```

Windows 二进制需加 `.exe`。离线构建要求已缓存锁定依赖。Windows 上另做了格式、Clippy 和发行版构建。Python 依赖、七项测试、提示导出与模型重评命令见[评测文档](utility-benchmark.md)。
