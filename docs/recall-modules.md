# 召回模块与依赖方向

## 一次召回经过哪些模块

~~~mermaid
flowchart LR
    Host[宿主适配器] --> CLI[CLI]
    CLI --> App[application::recall]
    App -->|输入限制与决策回调| Store[store::recall]
    App -->|意图分类| Domain[domain::routing]
    Store -->|卡片规则| Domain
    Store -->|按需核验| Source[锁内读取源版本]
~~~

新代码通过 `chm::application::recall::{RecallRequest, recall_request}` 调用。原 `chm::store` 入口重新导出相同的类型和函数。请求校验、策略选择和公开错误映射属于应用层。CLI 只负责命令行、标准输入和输出。

执行顺序与依赖方向不同。存储入口先加载可信工作目录映射，随后调用应用层传入的单次决策函数。分层请求没有匹配时直接返回 no-match，不降级为全文检索。无效工作目录仍优先返回配置或映射状态。确定策略后才获取锁、查验共享版本和读取整理结果。返回前再次核对配置与项目映射。

领域层只根据任务文本、卡片与已批准的版本决定候选资格。空授权列表拒绝所有卡片，未提供列表用于不需要额外筛选的本项目。候选资格不代表拥有正文权限。敏感标记、票据、来源绑定、预算与撤权复查仍在领域层外完成。存储入口仍负责编排锁内检索和组装响应，尚未抽象为可替换的存储后端。

## 修改入口

| 需求 | 负责模块 | 保留的边界 |
|---|---|---|
| 增加命令参数或改变输出 | [CLI](../src/cli.rs) 下的 [recall](../src/cli/recall.rs)、[agent](../src/cli/agent.rs)、[root](../src/cli/root.rs)、[evidence](../src/cli/evidence.rs) | 父模块统一分发和检查共享状态。子命令参数与处理放在同一个模块，内部类型最多对父模块可见。 |
| 处理投影、合并、应用与撤销 | [plans](../src/cli/plans.rs) | 命令自己声明是否需要注册表读锁，父模块持锁直到命令返回。 |
| 选择冲突版本或读取替换文本 | [conflicts](../src/cli/conflicts.rs) | 父模块先排除密钥与替换文本共用标准输入，子模块转换选择并分发。 |
| 读取指定版本 | [source](../src/store/recall/layered/source.rs) | 在已有锁下核对版本与采集状态。审核保留错误，召回跳过已失效的来源。 |
| 修改请求限制、召回策略与错误映射 | [应用入口](../src/application/recall.rs) | 仅通过公开入口接收外部请求。拒绝或无匹配时不回退。 |
| 修改卡片格式或候选资格 | [领域规则](../src/domain/routing.rs) | 校验项目、授权版本、主题与偏好。保留卡片序列化顺序，避免改变既有票据。 |
| 核对来源、生成票据 | [layered](../src/store/recall/layered.rs) | 先核对项目、授权和主题，再通过回调按需查证。可以用内存数据单测。 |
| 增加关键词或解释单个分句 | [lexicon](../src/domain/routing/intent/lexicon.rs) | 仅消费当前请求文本和相邻症状标记。 |
| 改变切题、歧义或优先级处理 | [intent](../src/domain/routing/intent.rs) | 根据分句动作维护本轮状态，不读记忆正文。 |
| 调用本机进程 | [cli-transport](../integrations/recall-clients/cli-transport.mjs) | 限制环境变量、超时与输入输出，不把原始诊断转发给宿主。 |
| 生成宿主提示与诊断 | [presentation](../integrations/recall-clients/presentation.mjs) | 只消费校验后的记录，可信会话不解析展示文案。 |
| 修改响应校验 | [exchange](../integrations/recall-clients/exchange.mjs) | 完整校验批次与字节预算后才返回记录。诊断只使用受限状态。 |
| 调整显式查阅条件 | [read-policy](../integrations/recall-clients/read-policy.mjs) | 只消费用户请求。不能添加候选或扩大授权。 |
| 修改票据生命周期 | [trusted-session](../integrations/recall-clients/trusted-session.mjs) | 每轮重建权限。核对工作目录、来源、版本和范围。显式读取在尝试时消费票据。 |

## 宿主接入

[hook](../integrations/recall-clients/hook.mjs) 负责宿主事件和输出。[session](../integrations/recall-clients/session.mjs) 与 [task-context](../integrations/recall-clients/task-context.mjs) 共用可信会话。仅将公开工具返回值或任务接口的 references 发给模型。内部 material、来源审计和可读票据集合留在可信宿主。业务逻辑从校验过的 items 读取字段，展示文案变更无需改解析器。部署时保留整个 recall-clients 目录的模块相对路径。

## 可选的交付校验

宿主可以调用 [verifyDelivery](../integrations/recall-clients/delivery.mjs)。首次调用和重试均由宿主提供，返回含 actual 或 error 的对象。同步检查器成功时返回 null，失败时返回本地修正信息。省略第三个参数时只检查一次。仅在 status 为 accepted 时发布最后一次结果。mismatch 表示不符合要求，failed 表示生成失败或缺失交付物。回调抛出的异常由宿主处理。attempts 仅用于本地检查，可能含有敏感信息。

~~~js
const result = await verifyDelivery(
  () => requestArtifact(),
  value => value?.retries === 3 && value?.delay_ms === 2000
    ? null : '本轮要求重试 3 次，间隔 2 秒，按毫秒填写。',
  correction => requestArtifact(correction)
);
if (result.status === 'accepted') publish(result.attempts.at(-1).actual);
~~~

示例假设宿主已提供 requestArtifact 和 publish。校验器没有存储、网络、票据或工具权限。传入的回调应来自可信宿主，实际调用预算由宿主控制。现有 UserPromptSubmit 钩子只负责提交前的上下文，无法观察最终交付物。参见[本轮指令对照实验](current-delivery.md)。

## 离线评测

[评测模块](../scripts/compat/evaluation)供原命令行入口调用。inputs 校验冻结样本，checklist 建立隔离夹具并比较两种交付，request 只投影可见字段，generate 通过注入的模型函数生成交付物，scoring 独立计算得分。参考答案只供验收，不能用于构造请求或重试。实际宿主回环检查与模型推理分开记录。

[依赖测试](../scripts/compat/module-boundaries.test.mjs)使用 Node 24 的模块解析钩子检查导入图。运行时客户端只依赖同目录模块和 Node 内置库。请求、生成和计分的导入限制在纯计算模块。此检查覆盖测试实际加载的依赖，不能替代授权或泄露测试。

[领域隔离检查](../scripts/compat/domain-boundary.mjs)在临时目录复制生产领域代码与锁文件。使用本机 Cargo 离线编译，普通构建只声明 serde，单测另用 serde_json。它能发现对 CHM 其他模块或第三方组件的直接依赖，不检测标准库文件或网络调用。先在本机构建项目以填充依赖缓存。以下命令在仓库根目录运行。

~~~sh
node scripts/compat/domain-boundary.mjs
cargo +stable test --locked --lib application::recall
cargo +stable test --locked --lib domain::routing
node --test scripts/compat/module-boundaries.test.mjs scripts/compat/generate.test.mjs scripts/compat/current-workflow.test.mjs
node --test integrations/recall-clients/*.test.mjs scripts/compat/sequence*.test.mjs scripts/compat/task-outcomes.test.mjs
cargo +stable test --locked --lib intent_tests
cargo +stable test --locked --lib route_tests
~~~

更多验收见[开发流程](../Process.md)、[任务交付](task-outcomes.md)与[有序清单](ordered-checklists.md)。
