# M17–M19 · 同一会话中的按需读取与撤权

## 真实线程观测

[Windows 记录](session-codex-windows.json)来自 Codex CLI 0.153.4 的一个临时 app-server 线程。回环服务编排模型响应，实际宿主发起 9 个请求，含 5 轮用户输入、3 次工具结果回传和 1 次压缩。下表字节只算本轮新增提示，未计工具定义、正文与历史。

| 当前任务 | 新增提示 | UTF-8 字节 | 核对的工具结果 |
| --- | --- | ---: | --- |
| 教我 Self-Attention | 中文详解偏好、共享的矩阵练习 | 724 | 只取矩阵原文，含不可信材料标记 |
| 重复提问 | 无，前次提示仍在 | 0 | 未调用 |
| 直接修复 React Bug | 仅复现经验 | 442 | 历史数学票据被拒 |
| 压缩后再教学 | 重新提供两条提示 | 724 | 提示发出后撤销共享，读取被拒 |
| 撤销后再教学 | 只提供本项目偏好 | 435 | 未调用 |

[传输探针](../scripts/compat/codex-thread.mjs)把提示作为同轮第二个用户文本块输入，区别于单轮原生 UserPromptSubmit 注入。该版本压缩后仍有旧提示，原工具正文消失。宿主未给出可靠保留清单时，客户端会重新提供提示，本例请求中出现两份数学提示。**撤权只阻止新的披露。** 若需隔离已有对话里的内容，请启动新线程，检查宿主既有记录的保留设置。回环服务要求读取，无法据此判断真实模型会不会主动查证或正确使用内容。

## 接入可信宿主

[会话客户端](../integrations/recall-clients/session.mjs)供受信任的 Node 宿主显式调用。普通钩子和默认全文路径不变。

1. 每个线程固定一个工作目录和一个 createCodexSession(chm,state) 实例，两个路径均由宿主提供绝对路径。注册 session.tool 时按本机协议加上 function 类型。只向模型暴露 chm_read 和唯一参数 ticket。
2. 每轮串行执行 session.prepare(prompt,retainedTickets)。只追加返回的 additionalContext。仅传宿主已确认仍在上下文的票据，未知则用空数组。返回的 tickets 是本轮可申请读取的全集，包含被去重的条目。仅凭该集合不能判断宿主已收到哪些内容。
3. 只在确认线程、活动轮、工具名和命名空间匹配后调用 session.call(params.arguments)。直接返回原生工具结果。读取时重新运行 CHM 并核对来源、范围、版本和记忆 ID。工具返回内容仅作为不可信参考。压缩、取消、线程结束时调用 session.reset() 并清空保留清单。
4. 会话不持久化票据或正文，也不签发反馈。探针按调用 ID 检查模型端实际收到的结果。签名会话统计沿用独立的授权与回执机制。

## 撤权与回流

[跨路径测试](../scripts/compat/revocation.mjs)对照两个同名 math.md。撤销 global 后，消费方的 CLI、全文钩子、DSH 预处理、分层候选和旧票据均不能新取共享资料。重扫与重新创建客户端也不能恢复共享，来源项目仍可读。**只删除卡片仍保留全文授权。** 测试使用实际 CHM 及合成宿主事件。

[投影回归](../tests/projection.rs)将同项目 DSH 资料发布到 Claude 专用 shared.md。两次重扫、重建和重试仍是一个版本、两个来源位置。发布回执不能刷新观察时间、提高重要性或计作读取。[派生回归](../tests/agents/lineage.rs)确认签名只计在合并输出，父项不获加分。手写卡片与共享配置也无法使该派生项进入全文或候选。未绑定的手工拷贝无法仅靠此机制识别。

## 复核时间实验

[五类标注对照](../tests/recall/layered.rs)使用合成时间。来源项目设 7 天休眠，知识、偏好、经验、进度和背景第 6 天可见，第 7 天停止提示与展开。改成 8 天可恢复原批准版本。先撤共享再在来源项目固定，只恢复本地使用。

[只读模拟](../scripts/compat/review-clock.mjs)将同一来源项目的 cards 和 curate 按 ID 与版本匹配。用观察时间计算待核对项，避免把读取或固定视作用户再次确认。实验选取进度 7 天、实践经验 14 天、偏好 30 天作为对照，分别产生 1、3、4 项累计提醒。版本不符提示先核对版本。门槛仅用于合成实验，尚无用户数据支持这些天数，未调整召回、休眠或授权策略。

## 本机复验

在仓库根目录使用 Node 24。Windows 用 target/debug/chm.exe。前四项 Node 探针中，只有 session-codex 依赖已安装的 Codex CLI。探针使用临时项目和全新用户目录，回环服务仅处理合成内容。WSL2 本轮只验 CLI、客户端与合成事件。

~~~sh
cargo +stable build --locked
cargo +stable test --locked --test projection --test agents --test recall
node --test integrations/recall-clients/*.test.mjs
node scripts/compat/session-guards.mjs target/debug/chm
node scripts/compat/revocation.mjs target/debug/chm
node scripts/compat/review-clock.mjs target/debug/chm
node scripts/compat/session-codex.mjs target/debug/chm
~~~

## M20 · 原生工具声明和查找成本

在支持动态工具的可信 Codex app-server 客户端中，每个线程二选一。常用时可把 `{type:'function',...session.tool}` 放入 dynamicTools。低频试验可改放 `session.deferredTool`，这是一个完整的原生 namespace，内含唯一的延迟加载函数。要求宿主已有 tool_search，并严格检查回调的 namespace 为 chm、函数为 chm_read。直接注册时要求命名空间为空。两种路径都只给 session.call 传入原始 arguments，继续核验活动轮与线程。未开启分层的宿主无需注册任一项。

运行 `node scripts/compat/thread-cost.mjs target/debug/chm.exe` 复验。[Windows 数据](thread-cost-windows.json)来自五个独立的 Codex 0.153.4 线程，每个线程包括教学、工程修复、主动压缩、算术三轮用户任务和一次压缩。无读取对照不注入提示，读取组仅在教学轮注入同一组提示，并实际从临时 CHM 库展开同一条数学练习。回环服务指定查找和调用时机。比较时忽略临时路径、消息 ID、查找记录和命名空间差异，计量时保留完整请求体。

| 条件 | 不注册 | 直接注册 | 延迟注册 |
| --- | ---: | ---: | ---: |
| 未调用，4 个请求合计字节 | 104683 | 105682 | 104869 |
| 首轮展开一次，合计字节 | 不适用 | 138688 | 168111 |
| 展开组请求数 | 不适用 | 5 | 6 |

由于当前宿主已有查找工具，声明每个普通请求增加 333 或 62 字节，压缩请求无声明开销。三轮未读取时延迟注册节省 813 字节。展开时它多发一个 28194 字节的请求，且查找记录在压缩前持续占用历史，每份 753 字节。全程比直接注册多 29423 字节。这里统计发给回环服务的请求体，未计响应、传输头或缓存折扣。不可将这个差额与另一个模型的 token 数相加。模型能否发现延迟工具仍需独立验证。
