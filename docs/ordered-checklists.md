# M20 · 模型能否照录上次的维修清单

[上一轮](task-outcomes.md)中，三道 React 题均拿到了正确原文，模型仍漏掉、错排或重复了操作。本轮只改变交给模型的材料形式。用户无需重新说明上次在修复前后各测了几次。

## 选择范围

在仅处理维修清单的 Codex 工作区，可用以下命令打印配置片段。使用本机绝对路径，Windows 可执行文件名为 CHM.exe。按[现有配置流程](task-outcomes.md)审核后选用一个钩子，避免与其他召回钩子叠加。命令不会改设置。

~~~sh
node integrations/recall-clients/configure.mjs codex /absolute/path/to/chm /absolute/path/to/state --repair-checklist-codex
~~~

复用 `--task-codex` 的当前目录校验、显式请求、唯一非偏好候选及版本与授权复查。旧任务的查阅请求和过去已读的陈述不能自动授权当前任务。自然语言识别仍有误判风险。只需提示时不读正文。明确禁用时不追加记忆。默认完整正文模式不变。

需要查证时，钩子在本机最多读一次获准正文，向模型提供类型、提示和有序数组。示例 `上次检查单：复现、测试、修复、测试。` 生成 `["reproduce","test","fix","test"]`。不会发送正文中的其他句子、票据或内部 ID。步骤仍是不可信数据，钩子不执行动作。

仅支持单条完整标记句，正文上限 16 KiB，列表上限 512 个 UTF-16 代码单元。支持“检查单”或 checklist，统一使用顿号、逗号或箭头分隔 2–32 个动作，以句号结束。内置词表仅含中英文复现、修复和测试。出现未知动作、多个清单、缺少句号、识别出的示例或作废标记时返回 `invalid-checklist`，本轮不注入材料，也不回退到全文。需要处理尺寸、配置等其他原文时继续使用通用入口。

## Windows 本地推理

[八道新题](../scripts/compat/sequence-cases.json)冻结于 `021cc09`。另保留三道已知失败题。每题使用隔离项目、相同的提示和授权，交替运行原文与步骤两种顺序。提示为“组件故障先复现再修复”。原文组去掉测试夹具标头，保留正文中的无关安装要求。步骤组剔除多余文字并编码动作。因此结果衡量两项变化的合并效果。两组共用原有 JSON 约束、温度 0、种子 42 和本地 Qwen2.5-0.5B-Instruct Q4_K_M。只检查最终 JSON 的字段、动作、次数和次序，未实际修复 React 应用。

| 任务 | 原文通过 | 步骤通过 | 每组读取正文 |
|---|---:|---:|---:|
| 新题要求照录 | 2/4 | 4/4 | 4 |
| 本轮覆盖历史 | 0/2 | 0/2 | 0 |
| 仅用提示 | 1/2 | 1/2 | 0 |
| 旧题回归 | 0/3 | 3/3 | 3 |

[逐题结果](sequence-windows.json)包含服务与模型文件摘要。两组各推理 11 次，总输入输出 token 从 2155 降至 2026。收紧读取规则后一度误拒 s01 的“修复写为 fix”，修正后完整复跑与首次记录相同。s07 用于修正提示路由。这些题不代表独立泛化成绩。s05 多测一次，s06 漏修复，s08 把修复放在复现之前且少测一次。三题均未读取正文。

## 固定问题，交换历史

配对规则冻结于 `e942352`。中文 s01 与 s03 互换记录，英文 s02 与 s04 互换记录。问题、项目提示和输出约束保持不变，分别重新推理。每个问题必须在两份历史下都精确交付，且材料与任务相符，才记一分。固定输出即使猜中其中一次也得零分。

[交换结果](sequence-swap-windows.json)中，原文组通过 1/4 对，步骤组通过 3/4 对。按单次交付分别为 4/8 和 7/8。s03 使用 s01 的记录时，两组都漏掉修复后的最后一次测试。这个实验复用了四道原题，不能与前表相加。

## 交付前校验实验

仅在交换实验中追加 `--verify-copy`。这些任务明确要求照录，校验器比较已授权的步骤与模型交付物。首次正常返回 JSON 且内容不符时，只重试一次。重试保留用户问题和原有材料，补充逐项核对要求和材料中的动作数。不会读取评分答案、重开正文、执行动作或直接用参考值替换模型输出。超时、未完成或不可解析的响应保留为失败。钩子没有替宿主发起模型调用。

[Windows 逐次结果](sequence-verified-windows.json)使用同一模型重新运行，首次回答与[原交换记录](sequence-swap-windows.json)逐项相同。s03-s01 首次漏掉末次测试，重试补齐。步骤组从 7/8 到 8/8，成对通过从 3/4 到 4/4。模型调用从 8 到 9 次，总 token 从 1535 到 1742，正文读取保持 8 次。原文对照组仍为 4/8。该题已用于设计校验，结果仅作回归。提示和本轮覆盖类请求没有照录约束，不能据此推断其改善。

## 宿主与复验

[五个 Windows Codex 0.153.4 会话](sequence-codex-windows.json)分别验证三次有序交付、一次仅提示和一次不注入。回环服务只核对实际首轮请求，不参与模型评分。Linux 在 Ubuntu WSL2 验收路由和读取，未验证独立 Linux Codex。

使用 Rust stable 与 Node 24。Windows 将可执行路径换为 target/debug/chm.exe。宿主探针需要已安装的 Codex，后三条推理命令需要[原有本地模型环境](task-outcomes.md)，SERVER 和 MODEL 使用已核验文件的绝对路径。

~~~sh
cargo +stable build --locked
node --test integrations/recall-clients/*.test.mjs scripts/compat/sequence*.test.mjs
node scripts/compat/sequence-trial.mjs target/debug/chm --audit
node scripts/compat/sequence-codex.mjs target/debug/chm
node scripts/compat/sequence-trial.mjs target/debug/chm SERVER MODEL
node scripts/compat/sequence-swap.mjs target/debug/chm SERVER MODEL
node scripts/compat/sequence-swap.mjs target/debug/chm SERVER MODEL --verify-copy
~~~
