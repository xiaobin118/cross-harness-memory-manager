# M20 · 用户本轮更改流程时如何交付

[上次实验](ordered-checklists.md)的 s05、s06、s08 没有读取历史正文，模型仍然多测一次、漏掉修复或排错顺序。因此分别验证召回边界与最终操作，避免把漏步骤误诊为检索问题。

## 结果

使用 Windows 本地 Qwen2.5-0.5B-Instruct Q4_K_M，温度 0，种子 42。沿用 [s05–s08](../scripts/compat/sequence-cases.json)，新增 [c01–c04](../scripts/compat/current-cases.json) 于提交 c4ad5d6 冻结。每道题有一份与本轮要求不同的历史清单。四题不允许任何记忆，四题只允许项目提示。c02 初次审计多给了提示，补充英文拒绝表达后，八题都满足约束。没有一题展开正文。

| 交付方式 | 旧题 | 新题 | 模型请求 | 总 token |
|---|---:|---:|---:|---:|
| 首次直接回答 | 1/4 | 0/4 | 8 | 1374 |
| [错后提醒动作次数](current-counts-windows.json) | 1/4 | 0/4 | 15 | 2851 |
| [错后提供逐项顺序](current-position-windows.json) | 4/4 | 3/4 | 15 | 2817 |
| [首次提供逐项顺序](current-direct-windows.json) | 4/4 | 4/4 | 8 | 1626 |

前两种重试共用相同的首答基线，档案中 raw 表示首次回答，ordered 表示含校验的最终回答。initial 记录发生重试时的首次结果，最终 token 已包含首次成本。逐项重试仍有 c04 把修复放在测试之后。直接提供顺序比基线多用 252 token，未增加请求。直接组同时改变了提示文案和校验时机，不能单独归因于某一个因素。

## 能力边界

[本轮流程解析器](../scripts/compat/evaluation/current-workflow.mjs)仅处理有限的中英文清单表达。明确的新流程直接从当前任务解析动作和次数。仅提示题需要同时识别本轮次数要求和获准提示中的先复现再修复。遇到正文、历史步骤或未识别的格式，实验拒绝继续。此解析器没有通用语义理解能力，不应用于自动执行命令。

逐项方案把本轮要求展开为 current_order，提供完整顺序并限定数组长度。模型仍选择每个动作，原始输出由独立评分器检查。模型请求不含题号、评分答案、内部来源或读取票据。该方法验证的是系统辅助后的结构化交付，不能用来证明模型能自行推导这些步骤。新题参与了语法和路由调优，样本小，未实际修复 React 应用。默认宿主设置未变。

## 本机复验

使用 Node 24 和已构建的 CHM。Windows 把路径换为 target/debug/chm.exe。推理命令沿用[本地评测环境](task-outcomes.md)，SERVER、MODEL 为核验过的绝对路径。审计无需运行模型。

~~~sh
node --test integrations/recall-clients/delivery.test.mjs scripts/compat/current-workflow.test.mjs
node scripts/compat/current-trial.mjs target/debug/chm --audit
node scripts/compat/current-trial.mjs target/debug/chm SERVER MODEL --counts
node scripts/compat/current-trial.mjs target/debug/chm SERVER MODEL
node scripts/compat/current-trial.mjs target/debug/chm SERVER MODEL --direct
~~~
