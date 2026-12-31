# 让记忆帮助完成当前任务

当用户要求「沿用上次 RabbitMQ 实验的重试参数」时，短提示只能证明用户做过重试实验。新的可选路径会核对上次记录并取出具体次数与间隔。如果用户本轮给出新参数，或明确只用提示，系统无需展开旧记录。

## 可信宿主接入

根据[共享召回指南](shared-recall.md)登记项目并[审核标注](card-review.md)。在仓库内运行以下命令，将两个绝对路径换成可信的本机路径。

~~~sh
node integrations/recall-clients/configure.mjs codex /absolute/path/to/chm /absolute/path/to/state --task-codex
~~~

命令仅输出配置片段。检查后将它作为一个 Codex UserPromptSubmit 入口使用。不要与同项目的全文或分层提示钩子叠加，否则其他入口仍可交付内容。Windows 使用带盘符的绝对路径。默认全文入口没有变更。

- 需要直接组装请求时，用 [createTaskContext](../integrations/recall-clients/task-context.mjs) 绑定工作目录、可执行程序与状态目录。返回的函数每次接收当前用户任务。只把 references 序列化为不可信参考数据，sources 留给本机核验。钩子还会转义标签，限制 JSON 为 8000 字节。工作目录不符、超限或读取失败时不交付原文。读取期间来源失效时连同待发提示一起丢弃。
- 需要模型决定是否使用工具时，用 [createCodexSession](../integrations/recall-clients/session.mjs) 的可选参数 `{readPolicy:'explicit'}`。tickets 是本轮候选，readableTickets 是允许请求原文的子集。沿用[线程与票据校验](session-expansion.md)，只注册一种工具。不要同时运行前述自动取文钩子。
- 两种方式均先运行现有 Rust 授权、版本和主题检查。明确要求核实历史细节且候选完整、只有一个非偏好内容来源时，最多尝试一次正文读取。歧义、只要提示、否定和引述场景保守处理。规则只读当前任务，不能由记忆正文自行触发。读回材料仍可能包含不可信命令，不可用于执行操作。
- 中英文意图识别有误判风险，尤其是混合任务与引用文字。强制停用应关闭相应入口或撤销共享授权。旧线程里已经收到的文字不会自动清除。本文的开关仅影响当前选用的客户端。

## 如何检查交付质量

[第一批 12 题](../scripts/compat/outcomes.json)和[第二批 6 题](../scripts/compat/outcomes-extra.json)分别冻结在 `2e31c9c`、`e3db806`。材料是两个临时项目里的合成笔记。每题有一个交付类型和明确的预期结果。模型只收到当前问题、可见参考和对应类型的格式要求，不接收预期值、必要来源、内部标识或组别。每轮重新建立客户端，四组逐题轮换顺序。

[检查器](../scripts/compat/outcome-check.mjs)把生成内容当作有界 JSON 数据。矩阵题实际构造两个输入并逐项核算乘积。重试题用虚拟时钟模拟持续失败，核对重试总次数和时间。检查单题按状态机执行步骤，检测遗漏、重复和错序。没有执行模型代码，也没有连接真实 RabbitMQ 或修改 React 项目。通过表示这三类交付物满足任务条件，不代表完成了真实线上修复。

除通过率外，再检查要求的提示或原文是否送达、是否发生无关读取。猜中结果但缺少指定证据不计入有依据的通过次数。证据可见仍不能直接证明模型内部如何使用它。

## 结果与边界

[首批原始对照](outcome-first.json)的旧 Rust 路由将输出限制误判成切题，或将当前请求引用的上次练习误判为历史叙述。12 题均无提示，四组均通过 6 题。修正后第一批取文匹配 12/12。第二批首次取文核对只匹配 2/6，继续修正后匹配 6/6。两批最终结果都包含对已见样本的改进，不能作为独立泛化成绩。原有 58 题继续通过。

Windows 使用与[前次本地模型实验](model-plan.md)相同的 Qwen2.5-0.5B-Instruct Q4_K_M、CPU 运行器、种子和上下文设置。每题每组各一次。下面合并[第一批复测](outcome-after.json)和[第二批复测](outcome-extra.json)。模型自主选读组有提示时先让模型选编号或跳过，再生成交付物。显式查证组由可信客户端按任务决定是否读原文，然后只请求一次模型。其他组使用同一套交付格式。

| 方式 | 通过 / 18 | 有依据通过 | 原文读取 | 无关展开 | 模型调用 | 输入加输出 token |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 关闭 | 8 | 7 | 0 | 0 | 18 | 2724 |
| 仅提示 | 9 | 9 | 0 | 0 | 18 | 2864 |
| 模型自主选读 | 15 | 15 | 8 | 0 | 29 | 4687 |
| 显式查证 | 15 | 15 | 9 | 0 | 18 | 3132 |

显式查证提取了全部九条所需原文。两种选读路径均无无关展开。显式查证多取一次原文，模型调用少 11 次，总 token 少 1555。显式查证的三次失败均为 React 历史检查单。o09 错排首次测试，o10 漏掉修复前测试，x05 多重复一轮修复和测试。请求中的正确资料并不能确保步骤正确。测试机同时运行回归测试，延迟只作记录。

[旧题取文回放](read-audit-windows.json)单独比较了之前 12 道题中的已存模型决策和本次显式策略。逐题核对候选一致，只有两题需要原文尺寸。显式策略初版误拒两次查证，补充历史细节表述后，读取从 9 次变为 2 次，其中无关读取从 7 次降至 0，必要读取两次均保留。此处没有重新推理，不据此推算最终任务得分。

[真实 Codex 请求](task-codex-windows.json)使用 6 个独立 Windows 会话和回环响应，分别核对普通教学、排错、两种历史查证、停用和新参数覆盖。材料不含内部 ID 或票据。模型评分来自另一项本地推理实验。

## 复验

用 Rust stable、Node 24。Windows 将 target/debug/chm 换为 target/debug/chm.exe。最后两条命令额外需要 Python 3.12 及按 M12 核对过的本机 SERVER、MODEL 绝对路径。只有 task-codex 使用实际安装的 Codex CLI。所有探针使用隔离临时目录。

~~~sh
cargo +stable build --locked
node --test integrations/recall-clients/*.test.mjs scripts/compat/outcome-check.test.mjs scripts/compat/task-outcomes.test.mjs
node scripts/compat/task-outcomes.mjs target/debug/chm --audit
node scripts/compat/task-outcomes.mjs target/debug/chm --audit --extra
node scripts/compat/read-audit.mjs target/debug/chm
node scripts/compat/task-codex.mjs target/debug/chm
node scripts/compat/task-outcomes.mjs target/debug/chm SERVER MODEL
node scripts/compat/task-outcomes.mjs target/debug/chm SERVER MODEL --extra
~~~
