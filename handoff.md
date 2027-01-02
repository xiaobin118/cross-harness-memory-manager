# CHM 开发交接 · 跨宿主延续用户认知

> CHM unifies the knowledge, preferences, experiences, and learning history scattered across AI harnesses, so users can switch agents without starting over.

**最终，用户可以更换模型、更换 Agent、更换开发工具，但不必反复建立自己与 AI 之间的认知关系。**

新会话先读[初始化指南](INITIALIZE.md)，再按[开发流程](Process.md)核对分支、已有实现和搭档的修改。

## 最新进展 · M21–M24 记忆互操作层

[操作与边界](docs/interoperability.md)覆盖 Claude 原生只读登记、Codex 固定短句提取、统一目录 v1 和三宿主定向提示。复用既有审核与路由，默认召回模式不变。升级所有共享状态目录的入口后再配置。Windows 三宿主请求探针增加 `--profile`，使用本地模拟端点核对提示和私有正文隔离。模型采纳和任务质量仍需独立证据。

## 上一轮 · 按任务关联召回、调用端、输出证据与验收

基于 `694e505`。参见[启用、接口及本机验证](docs/task-feedback.md)。Claude Code 和 Codex 的配置生成器追加 `--activity`，DSH 插件配置 `activity: true`。桌面「使用反馈」新增任务列表。现有用户默认关闭，未修改个人配置。记录使用现有 v7 库中的可选表，按项目保留 30 天内最近 256 条，独立于签名回执和排序。

三个真实 CLI 用回环模拟服务核对请求与消费方。另用本机 Qwen 适配器验证同题替换来源、本轮覆盖旧配置、无命中四种合成情况，4/4 通过。观察与验收由可信运行端上报，普通 Hook 不知道最终模型请求或交付物，不能据此宣称因果采纳。下一步在更多真实任务上接入独立检查器，保留未评估样本数，比较记忆关闭和开启的对照。

Windows 和 Ubuntu WSL 各通过 42 项 Rust 召回测试，Windows Clippy、115 项 Node 测试、5 项桌面桥接、17 项桌面交互（含单独补跑的 MiniLM）通过。

## 上一轮 · 三宿主召回提示与桌面使用反馈

基于 `b61afa3`。见[使用反馈](desktop/README.md#使用反馈)。普通 Hook 提示本轮实际返回的内容类型、数量和来源。桌面复用 load-status 和 evidence list，分开显示当前绑定和会话观测。桥接将会话引用转换为本次查看的编号，不传递签名者 ID。没有新增后台记录或修改个人设置。

Windows 本机合成 DSH 记忆经 Claude Code 2.1.220、Codex 0.153.4、DSH 0.1.0-rc.8 三个真实进程，在本机回环模拟服务的首轮请求中均核对了正文、ID 和版本。没有验证各终端如何显示诊断，未运行真实模型。104 项 Node 测试、5 项桌面桥接测试、15 项 Edge 交互测试通过，未配置语义模型跳过 1 项。桌面测试使用独立合成回执。后续若要展示跨来源消费方，需引入可信客户端标识，不能把来源或报告者自称当作消费方。

## 上一轮 · 桌面侧栏隐藏已扫描的空项目

基于 `5107d56`。桌面通过 `root list --empty-projects` 一次获取项目汇总，所有根都扫描正常且当前无记录或正文为空白时默认隐藏。提供「显示空项目」和全空恢复入口，原始登记、授权和记忆不变。旧 Linux CLI 缺少参数时回退到普通列表。见[桌面说明](desktop/README.md)。Claude 适配器现阶段只采集 shared.md，远端项目为空的实际原因未确认。

Windows 及 Ubuntu WSL2 各通过 40 项召回集成测试。Windows 桌面桥接 5 项通过，Edge Playwright 14 项通过，含真实 WSL 来源、侧栏切换及恢复、Codex 受限条目。未配置本地语义模型，跳过一项。仅使用本机合成目录，未操作远端用户数据。

## 上一轮 · 召回领域规则与应用入口

基于 `352e424`。三路并行重构集成于 `338d2e1`。意图、卡片结构与候选筛选迁至 [domain::routing](src/domain/routing.rs)，[application::recall](src/application/recall.rs) 负责输入限制、规划与公开错误映射。CLI 使用新入口，原 store 入口保留。项目映射成功后才执行一次规划，分层无匹配时不查询存储或降级全文。注册锁、版本查证、票据、撤权复查和结果序列化仍由存储侧承担。见[模块依赖](docs/recall-modules.md)。

`2ba3821` 加入领域隔离编译和宿主模块依赖负例。Windows 与 Ubuntu WSL2 均在隔离 crate 通过 7 项领域测试，这些用例也在常规 Rust 测试中，不能重复计数。Windows fmt、Clippy、Rust 304 项、Node 112 项通过。Ubuntu WSL2 Rust 297 项、Node 111 项通过。两端 Rust 各忽略一项，Linux Node 跳过一项 Windows 路径测试。两端通过 58 道路由、18 道任务、11 道清单、8 道当前请求审计、12 道读取回放和授权撤销检查。Windows 51 个命令帮助页面与拆分前一致，Codex 0.153.4 的 11 个回环会话通过。独立 Linux Codex 未验证。

本轮未改变默认召回、数据库结构、卡片格式、固定主题或模型提示，也未重新测量模型成绩。后续优先把项目与共享范围的候选编排从存储中分离，保持锁覆盖及返回前重读配置。扩大主题范围前先冻结跨领域任务，单列拒绝率和无关正文读取。

## 上一轮 · M20 当前指令优先与分层解耦

基于 `578cf94`。CLI 在 `e78e9c5` 拆出 plans、conflicts，Windows 51 个命令帮助页不变。存储核验 `dbe6bd1` 与宿主传输、展示 `6fa0436` 已分离。通用交付校验器 `69b49e7` 由宿主显式调用，详见[模块说明](docs/recall-modules.md)。默认召回和用户配置不变。

[当前任务交付对照](docs/current-delivery.md)记录于 `4bc61b2`。4 道旧题加 4 道新题，后者冻结于 `c4ad5d6`。c02 暴露拒绝查阅过去笔记时仍给提示，修复于 `1304e22`。Windows 本地 Qwen2.5-0.5B 直接回答 1/8，提示次数后重试 1/8，逐项重试 7/8，首次提供本轮完整顺序 8/8，最后一种多 252 token，未多发请求。三种策略均用最终代码重跑，逐题与存档一致。全部没有展开历史正文。解析器限定在离线清单格式，测试未验证真实应用修复或泛化能力。

Windows fmt、Clippy、Rust 298 项和 Node 110 项通过。Ubuntu WSL2 Rust 291 项和 Node 109 项通过。两端 Rust 各忽略 1 项，Linux Node 跳过 1 项 Windows 路径测试。两端通过 58 道路由、18 道任务、11 道清单与 8 道当前要求审计、12 道旧决策回放、授权和撤权检查。Windows Codex 0.153.4 通过 11 个回环会话。独立 Linux Codex 未验证。

下一步先冻结不同措辞和混合覆盖的新任务，单列解析器拒绝率。保持模型自主回答、系统辅助交付和宿主加载三类结果分开，避免把直接提供完整顺序的结果解释为推理能力。

## 上一轮 · M20 模块拆分与受限重试

基于 `c644732`。按[模块职责](docs/recall-modules.md)定位代码。`fae37ea` 拆分命令和路由，Windows 51 个命令帮助页与拆分前相同。`8338e29` 让宿主共享校验后的记录，工具响应与可信数据分离。`1f651b3` 拆开评测逻辑，保留原有运行入口，增加依赖测试。默认召回方式及用户设置不变。

[校验实验](docs/ordered-checklists.md)只在同题交换历史的离线脚本中显式启用。s03-s01 的遗漏经一次模型重试修复，成对通过从 3/4 到 4/4，多 207 token，没有增加正文读取。该回归已知失败，仍需在冻结的新题上验证。后续优先处理 s05、s06、s08 中的当轮要求，避免对新指令强制照录。工程上可继续分离 CLI 中投影与冲突处理，保留统一的状态目录和密钥输入检查。

Windows fmt、Clippy 通过，Rust 294 项、Node 100 项通过。Ubuntu WSL2 Rust 287 项、Node 99 项通过。两端 Rust 各忽略 1 项，Linux Node 跳过 1 项 Windows 路径测试。两端通过路由 58 题、取文 18+11 题、旧决策回放 12 题、会话与撤权检查，另用模拟模型在同一矩阵题验证四种召回模式。Windows Codex 0.153.4 通过通用和清单共 11 个回环会话。独立 Linux Codex 未验收。

## 上一轮 · M20 有序清单与记忆利用验证

基于 `e665a2e`。新题冻结于 `021cc09`，`142e822` 增加可选 `--repair-checklist-codex`，收紧过去陈述和切题后的读取。默认模式和用户配置不变。[复验和逐题证据](docs/ordered-checklists.md)覆盖显式读取、只用提示和本轮覆盖历史。Windows 本地 Qwen2.5-0.5B 的新题从 3/8 提到 5/8，三道旧题从 0/3 提到 3/3，均无无关展开。修正输出编码被误判为新任务后，完整复跑结果一致。

`e942352` 固定同一问题交换两份历史的验证。两份都答对的题目从 1/4 提到 3/4。仅验证清单 JSON，未运行真实 React 修复。下一步保留 s03-s01 漏末次测试以及 s05、s06、s08 当前指令执行失败作为回归。优先验证交付前的检查能否减少遗漏，同时防止新指令被历史覆盖。对照应单列重试次数、总 token 和新题结果。

Windows 本地 fmt、Clippy、Rust 294 项通过，Ubuntu WSL2 Rust 287 项通过，各忽略一项。Node 在 Windows 通过 91 项，在 Ubuntu WSL2 通过 90 项并跳过 1 项 Windows 测试。两端均通过 58 道路由、18 道原任务、11 道清单取文、12 道旧决策回放和撤权回归。Windows Codex 0.153.4 完成 6 个通用和 5 个清单回环会话。独立 Linux Codex 未验收。

## 上一轮 · M20 交付物质量与取文约束

基于 `2a6ad0e`。首批和扩展题分别冻结于 `2e31c9c` 和 `e3db806`。`8671ca5` 修复了 JSON 输出限制导致的错误切题、历史复用与过去时混淆，并加入可选 Codex 钩子 `--task-codex`。显式模式区分候选与可展开票据，非偏好来源必须唯一，每轮最多尝试一次。原有默认全文入口保持不变，未修改用户设置。

[实测与复验](docs/task-outcomes.md)提交 `ec4d0dd`。Windows Qwen2.5-0.5B-Instruct Q4_K_M 本地模型按交付物检查，关闭、仅提示、模型选读、显式查证分别通过 8、9、15、15 题，共 18 题。两种选读方式都没有无关展开。显式查证使用 18 次模型请求，模型选读 29 次。两批题均参与了路由调优，不能作为独立泛化成绩。另在先前 12 题回放中，无关展开从 7 降到 0，保留两次必要查证。

Windows Codex 0.153.4 实际首轮请求经过六组回环验收。两端原 58 道路由题、18 道取文题、旧题决策回放和授权回归通过。Windows Rust 294 项、Ubuntu WSL2 Rust 287 项通过，各忽略一项真实系统凭据测试。Windows fmt、Clippy 通过。并发负载下 Windows recall 和宿主探针各有一次失败，召回单测、完整回归和宿主复跑均已通过，未确认初次失败原因。Windows Node 76 项通过，Ubuntu WSL2 Node 75 项通过，跳过一项 Windows 路径测试。独立 Linux Codex 尚未验收。真实宿主传输和模型评分独立记录。

当时遗留的问题是重复步骤的次序。三道历史 React 检查单均拿到正确原文，但模型仍然漏项、错序或重复。新增未见任务时，应先冻结参考操作、可允许的变化与验收方式。保留失败样本，避免把原文送达视作任务完成。

## M20 真实本地模型与原生工具成本

基于 `c963303`。新任务冻结在 `b2f508f`。[工具声明对照](docs/session-expansion.md)提交 `3c6e07b` 增加可选 session.deferredTool。Windows Codex CLI 0.153.4 三轮无调用节省 813 字节，实际读取一次时多发一个请求并增加 29423 字节。保留 session.tool 直接注册选项，分层路径仍需显式启用。

[本地模型首测与复测](docs/model-plan.md)提交 `2de3176`。Windows 用 Qwen2.5-0.5B-Instruct Q4_K_M 完成 96 次首测试验，标签选择未体现分层收益。48 次探索性复测改用中文说明和编号选择，按需读取通过 3/12，核实到正确尺寸时仍遗漏教学背景。旧全文在明确要求停用的题中仍送出资料。真实模型使用离线结构化请求，Codex 工具查找由回环端点编排，两组证据分开解释。

本轮 Windows Node 61 项、Ubuntu WSL2 Node 60 项通过，WSL2 跳过一项 Windows 路径测试。两端各通过 5 项 Python 测试，重跑授权和撤权探针。无 Rust 代码修改。未找到独立 Linux Codex，尚未验证该宿主或模型自主发现延迟工具的成功率。

该阶段建议用全新题库分别比较输出语言、通用结构和按任务限制字段的效果。分开衡量提示命中、实际读取、无关资料曝光、事实提取与最终任务完成，优先减少不必要的展开。强制停用仍需由宿主关闭入口，不依赖自然语言或模型自律。

## M17–M20 会话读取与离线对照

基于 `52893fa`。M17 `05b3a64` 增加可信 Node 会话客户端和 Windows Codex CLI 0.153.4 单线程五轮实测。重复提问新增提示为零，切题与撤销后旧票据被拒。压缩后用户输入中的旧提示仍在，已交付内容不会被撤权抹去。工具请求由回环模拟服务安排，个人设置和默认全文路径未改。

M18 `4f74d34` 验证跨路径撤权、发布回流和派生读回隔离。M19 `a97f1b0` 覆盖五种标注的休眠与恢复，按类型复核目前只做离线模拟。见[客户端接入、证据边界与复验](docs/session-expansion.md)。

M20 `a2a1ac3` 的[固定规则对照](docs/paired-session.md)中，关闭、全文、仅提示、按需读取分别通过 4、3、10、12 题，共 12 题。按需读取新增 9723 字节，含工具定义、参数与结果。旧全文仍可能在自然语言要求停用时按词命中。不要依赖提示词撤权。

Windows 通过 Rust 292 项、Node 45 项、fmt 和 Clippy。Ubuntu WSL2 通过 Rust 285 项、Node 44 项，跳过一项 Windows 专属测试。两端各忽略一项真实系统凭据测试。两端 48 条配对记录除耗时外一致。

此阶段后续计划为冻结独立任务集，在可用的本地真实模型上做 M20 盲评，补齐宿主包装、历史、输出 token 和重复测量。继续实测独立 Linux 宿主与压缩后的提示保留。暂不自动启用工具，不根据合成数据设置用户复核周期。

## M16 每轮路由

[路由规则与实测](docs/intent-routing.md)功能提交 `1bf130b` 基于 `10f9b6a`。只影响显式开启的 Codex 分层候选。按当前任务识别否定、切题、并列歧义、优先级和风格覆盖，识别到「这轮禁用记忆」时不查询数据库。默认全文与按票据展开保持原路径。自然语言停用不能代替撤销授权。

首批 40 题完全匹配从旧版 16 提升到首测 34。第二批 18 题从旧版 6 提升到独立首测 14。检查失误并调优后两批全部匹配。Windows Codex CLI 0.153.4 的五次独立首轮请求以回环模拟服务检查提示、来源、正文和跨项目隔离，未验证真实模型决策或同会话多轮切换。

Windows Rust 290 项、Ubuntu WSL2 Rust 283 项通过，两端各忽略一项真实系统凭据测试。Node 24.15.0 分别通过 40 和 39 项，WSL2 跳过 Windows 专属路径测试。Windows fmt、Clippy 和原先的六次 Codex 开关对照也通过。两端 CLI 对同一批合成任务的命中、遗漏和字节数一致。

当时的 M17 计划。复用可信读取函数，把票据作为唯一工具参数，验证同一真实会话的首次展开、切题、压缩后重新披露和撤销。不要靠会话 ID 推断历史提示仍在上下文，不要把候选当作工具使用证据。

## M15 常驻成本对照

[M15 实测](docs/layered-disclosure-windows.json)使用 Windows Codex CLI 0.153.4，四个新会话分别关闭、仅放短指令、只安装技能、显式选用技能。首轮文本相对关闭增加 0、300、422 和 7240 字节。显式选用时 user 中核对到完整 SKILL.md。保留零新增常驻的默认配置。详见[复现与统计口径](docs/layered-recall.md)。尚未测试真实模型的技能选择和独立 Linux 宿主。

## M14 标注审核

[审核指南](docs/card-review.md)与 [Agent 操作入口](integrations/skills/chm-memory/SKILL.md)已更新。沿用 schema v7 和受信 recall.json，新增 `memory agent cards`。列表仅返回来源项目标注元数据，按 `--show ID@VERSION` 核对当前可读提示和来源。新增、纠正、删除都先 `--edit-stdin` 预览，明确确认后重送同一修改并附 `--apply TOKEN`。删标注不撤销全文或全局授权。没有改用户配置或安装个人钩子。

审核已覆盖同版本纠正、全局授权变化、并发覆盖、封存、过期删除、超长输入、链接和旧库。确认值和展开票据现在核对实际正文快照，避免两份备份分支出现相同 ID、版本及绑定位置后误用旧确认值。升级后需重新取候选。候选和审核都只使用已有锁文件。

M14 本机全量回归通过。Windows Rust 286 项（4 个测试线程和默认并发各通过一次），Ubuntu WSL2 Rust 279 项。两端各忽略一项真实系统凭据测试。Windows fmt 和 Clippy 通过。Node 24.15.0 在 Windows 通过 40 项，在 WSL2 通过 39 项并跳过 Windows 专用路径测试。两端用独立临时项目核对了审核指南里的中文预览和确认。较早一次 Windows 全量运行有一个测试目标失败，当时的摘要未保留具体用例。修复备份分叉和缺锁问题后两次完整重跑均通过，未确认早先失败的原因。下文保留先前分层基线数字。

## 首个分层实验与基线

功能提交 `cede4b3` 基于 `f0b7781`。请先读[架构评审、复现步骤和 M13–M20 验收表](docs/layered-recall.md)。默认完整正文、Windows 与 WSL 两条路径及 schema v7 保留。分层仅供明确开启的 Codex 测试接入。受信 recall.json 中的 codex_cards 固定版本和人工核对的提示。展开需要重新通过项目授权、版本、绑定、采集和休眠检查。

[Windows 记录](docs/layered-recall-windows.json)中，真实 Codex CLI 0.153.4 的六个独立首轮请求经本地模拟端点核验。启用后，教学取到矩阵基础和中文详解偏好，React 修复只取工程经验，计算和停用对照无提示。DSH 输入是合成 topic。连续切换和展开由客户端探针验证。三轮含一次展开共 2344 字节，完整正文对照 787 字节且教学只命中无关论文。未测模型答题质量。

Windows Rust 273 项、Ubuntu WSL2 Rust 266 项通过，各忽略一项真实系统凭据测试。Node 24.15.0 分别通过 40 和 39 项，Linux 跳过一项 Windows 路径测试。两端均通过分层探针。Windows fmt、Clippy 通过。没有改用户配置或安装钩子。

M13 另有[原生写入对照](docs/layered-sources-windows.json)。DSH 0.1.0-rc.8 和 Mnemon 0.2.12 在 Windows 创建并更新合成笔记。M14 复用这条链路完成六次修改预览和确认。五次真实 Codex 0.153.4 首轮请求分别核对 v1、待审核、v2、同版纠正和撤销。Claude 与 Codex 来源为文件样本，密封条目未披露。客户端读取两版原文，未写入会话证据。

M14 尚待把派生来源链带入审核视图。真实同会话工具调用、压缩后去重、独立 Linux 宿主和模型任务收益仍待验证。

## 下一会话的核心问题

DSH Mnemon、Codex 和 Claude Code 继续管理各自的原生记忆。CHM 负责追踪来源、维护用户批准的共享范围，在任务需要时交付合适的背景。完成一次接入和授权后，用户切换宿主无需反复导入、导出或复制整份记忆。用户可以查看信息从哪来、纠正误判和撤销共享。

用同一位虚构用户的三个任务检验方向。

| 当前任务 | 值得提供的背景 | 应当省略的内容 |
| --- | --- | --- |
| 在 Codex 学习 Self-Attention | DSH 中已确认的矩阵乘法基础、上次学到的位置、中文详细讲解偏好 | Git 发布流程、React 调试规范、无关论文笔记 |
| 在 DSH 学习事件驱动架构 | 经用户批准的 RabbitMQ 实践背景，可从生产者与消费者讲起 | 其他项目的队列地址、Codex 受限原文、无关数学课程 |
| 同一会话转为「直接修复 React Bug，简短汇报」 | 当前项目规则、相关技术经验和本轮明确要求 | 上一轮的详细教学偏好、整份个人技能清单 |

## 三项架构原则

1. **Layered Memory Strategy（分层记忆策略）**。常驻内容越少越好。保留必要的安全和工程约束，把个人偏好、知识背景、学习进度、项目资料与历史证据分开管理。同一知识可有多个领域标签。
2. **Progressive Disclosure（渐进式加载）**。CHM 先给足以判断相关性的短提示或版本化候选。Agent 确有需要时再取原文，或让宿主加载可信的 `SKILL.md`。标题、摘要和 ID 本身也要经过授权检查。
3. **Context Routing（上下文路由）**。每轮结合任务意图、领域、当前项目与明确要求选择背景。先限定可见范围，再排序和控制预算。允许零召回。话题切换后停止追加无关信息，不能假定已送出的上下文可以撤回。

| 层级 | 内容与加载时机 |
| --- | --- |
| L0 常驻指令 | 简短的 `AGENTS.md` 或宿主等价入口，只放必须遵守的约定和何时查询 CHM。个人资料不写进团队仓库 |
| L1 通用偏好 | 用户确认、跨场景稳定的少量默认值，可关闭。本轮明确要求优先于历史偏好 |
| L2 任务候选 | CHM 按本轮任务给出少量相关提示、来源和版本，允许返回空集，不发送完整目录 |
| L3 领域背景与技能 | 按需获取领域知识、场景偏好、学习进度。宿主决定是否启用已有的可信 Skill |
| L4 原始证据 | 需要核实时按 ID、版本和来源读取获准材料。详细笔记、历史记录和快照不常驻 |

记忆是参考数据，偏好是有适用条件的用户选择，Skill 是可信工作流程。访问权限由程序执行，路由器不能放宽。区分用户自述、实际实践和 Agent 推断，学习过某主题不能直接推断为精通。转发同一来源也不增加独立证据数。

## 设计起点与阶段目标（进展见顶部）

**首个跨宿主场景。** 已用普通合成样本复现「DSH 记录学习背景，Codex 教学时使用，切换到修复任务时不再追加」。按 [Process.md 的验收用例](Process.md#分层召回的首个实验)对照当前实现，再决定是否扩展存储或引入新依赖。保留现有完整正文召回，便于对照和回退。

| 建议阶段 | 交付方向 |
| --- | --- |
| M13–M14 | 核对各宿主真正可读的来源。建立可追溯、可纠正的个人背景、偏好、知识、学习进度与经验模型，标明适用范围和证据 |
| M15–M17 | 试验最小常驻指令、逐轮路由、候选提示与按需取文。复用原生 Hooks 和 Skills，评估会话内去重与上下文预算 |
| M18–M20 | 集中验证授权撤销和循环污染，按记忆类型评估休眠与复核策略，比较任务收益、误用和成本。权限检查与评测从首个实验就开始 |

首个实验沿用原有存储，新增可选 CLI 参数。后续阶段不预设新表、模型或固定 Token 上限。优先复用现有工具和上游能力，避免重复实现各宿主的记忆引擎。

## 已交付到 main

`xiaobin118/cross-harness-memory-manager` 的 `dev/windows-wsl-sources` 已快进合入并推送至 `main`。功能基线为 `644c3d7`，包含 Windows 采集与凭据初始化 `21e6fcd`、桌面入口 `029e805` 和端到端验证 `644c3d7`。无需再次合并该分支。中央库沿用 **schema v7**。

用户要在 **Windows 的 CHM 窗口和本地库** 中直接管理 WSL 内的宿主记忆。Windows 与 WSL 来源可由用户明确选入同一项目。两条入口都要保留。

| 用户要做的事 | 从哪里进入 | 数据和权限归属 |
| --- | --- | --- |
| 把 WSL 文件接入 Windows 库 | 首页或侧栏「接入 WSL 来源」→ 选择发行版 → 查找记忆 → 勾选同一项目的目录 → 登记并扫描 | Windows 持有状态、版本、索引和凭据。WSL 原文件只读，无需 Linux CHM |
| 继续管理已有独立 Linux 库 | 「选择状态目录」打开 WSL 的 Linux 状态目录，或用 `chm.exe wsl -d Ubuntu -- …` | 发行版默认用户的 `~/.local/bin/chm` 操作 Linux 库和凭据。两个库不会自动同步 |

「刷新」只重读库，「扫描项目」才会采集这个项目里全部已登记来源的后续变化。直接接入支持 DSH 项目 topic 和 Claude 独立 `shared.md`。DSH 用户级目录与未知格式仅清点。Codex 受支持文件密封保存，界面只展示元数据。新库创建系统密钥需要单独同意。详见[两种操作路径](docs/wsl.md)和[桌面截图](desktop/screenshots/wsl-sources.png)。

**同一台开发机续接时**，本次工作区的仓库位于 `work/chm/`，交付文件位于工作区的 `outputs/CHM-Windows-WSL/`。其中 `Local/Start-CHM.cmd` 使用本机已有的整理模型，`verification.json` 保存发布版实测结果。新克隆不带这些本地产物，可按[桌面构建说明](desktop/README.md)重新构建。

## 证据与边界

| 验收项 | 上一轮实际结果 |
| --- | --- |
| Fixture 解析通过 | [Windows 发布程序读取 Ubuntu WSL2 临时样本](docs/windows-wsl-sources.json)。中文路径下用 rename 替换 DSH topic 后，`source_id`、`memory_id` 不变，v1 → v2，两次均无采集缺口。按 v2 取回完整正文 |
| 桌面和 CLI 联调通过 | [桌面测试](desktop/tests/desktop.spec.ts)使用真实 Windows CLI、Rust 分发器与 WSL 共享目录，替换系统选择器和 IPC 传输。覆盖 Windows 与 WSL 混合检索、Codex 密封、越界链接和目录替换 |
| 本地回归通过 | Windows Rust 263 项，Ubuntu WSL2 Rust 256 项，各另有 1 项真实凭据测试被忽略。Tauri 5 项，Edge 13 项。Windows 安装包内容已核验，构建未签名 |
| 真实 harness 加载已验证的范围 | 既有 [Windows 三宿主请求](docs/shared-recall-windows.json)、[Windows Mnemon](docs/recall-mnemon-windows.json) 和 [WSL2 DSH 与 Mnemon](docs/recall-mnemon-wsl.json) 各有独立记录。最新 Windows 直连测试未启动真实宿主，不能据此认定 WSL 会话已加载或已读回 |

## 保留的 WSL 验收缺口

若后续任务涉及 WSL，以下两项仍需独立验证。它们不阻塞用合成数据验证分层召回。

1. **原生窗口复验。** 在隔离 Windows 测试环境，从空文件夹经系统选择器接入临时 Ubuntu 来源。重启桌面后确认同一 Windows 库仍能重扫，GUI 与 CLI 的 ID、版本一致。此前的[原生窗口验收](desktop/README.md#windows-原生窗口实测)覆盖本地项目。安装、卸载及数据保留仍见[集成评审](docs/desktop-recall-review.md)。
2. **核对宿主消费路径。** 从 Windows 库采集 WSL 的 v1、v2 后，分别在获准接入的宿主新会话中检查请求正文或成功的工具读回，记录宿主运行在哪一侧。接入来源不会自动安装钩子或把 WSL 工作目录映射到 Windows 库。如果需要 Linux 会话直接查询 Windows 库，先明确跨系统调用和项目映射方案。保留[独立 Linux 验收入口](docs/native-linux-recall.md)。

## 其他已集成功能

[主动整理](docs/memory-curation.md)支持按版本固定、闲置 1 至 30 天后暂停自动召回和反馈排序。休眠可恢复，原文保留。使用次数取自有效签名的工具读回。可选 Python 工具只分析明确授权的普通版本，相似度不能授权合并。

[三宿主召回](docs/shared-recall.md)按受信任的 `recall.json` 映射项目，只有显式批准的全局版本跨项目共享。桌面端复用同版本 CLI，修改整理策略不会自动批准工作区、全局版本或钩子。回写和撤销均先核对 `projection diff`，再经用户确认执行 `apply --require-exportable`。

## 历史里程碑 M9–M12

M9–M12 已合入主分支。M10 将中央库升级到 **v7**。首次打开旧库前请阅读[停机、备份、升级与恢复对账](docs/feedback-termination.md)。以下旧版本号与测试数字仅代表当时的验收。

1. [M9 采集与版本约束](docs/capture-policy.md)保留交互式取最新版的方式。自动化交接可在整批导出前核对每项版本、绑定及采集状态。独立项目可在一个根离线时继续推进。
2. [M10 终止协议](docs/feedback-termination.md)要求管理方核准原待发帧摘要。明确区分已接收、已终止和应重试。先用双方游标核对备份时间差。
3. [M11 派生来源](docs/derived-feedback.md)在已批准的合并结果发布并完成重扫后重新检查父版本及目标授权。签名只能证明报告来源。相应父条目不会继承子条目的会话次数。
4. [M12 效果评测](docs/utility-benchmark.md)在合成快照上运行五组配对任务。保留 FTS5 默认行为，字符 TF-IDF 只用于评测。详见[集成结果](docs/m9-m12-integration.md)。

主分支已集成[任务 1–8](docs/superpowers/plans/2026-12-29-local-memory-feedback-loop.md)、[任务 9–12](docs/superpowers/plans/2026-12-30-scoped-retrieval-and-context.md)、[M3 隔离验收](docs/harness-compatibility.md)与 [M4 加载诊断和集成评审](docs/load-status.md)。首次运行请读[初始化指南](INITIALIZE.md)。事件、冲突、回写和离线恢复见[批准设计](docs/superpowers/specs/2026-12-29-cross-harness-memory-manager-design.md)第 19–26 节。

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

M4 常规测试在 Windows x64、Rust 1.95.0 上通过 180 项，Ubuntu 24.04.2（WSL2）、Rust 1.101.0 上通过 179 项。两端另外显式执行了默认忽略的[系统凭据测试](docs/system-keys.md)。受限环境可能拒绝创建链接或设置 DACL。项目检索的初始性能结果和复现程序见[检索基准](docs/retrieval-baseline.md)。

## M4 集成结果

[兼容性矩阵](docs/adapter-support.md)和[实测记录](docs/compatibility-m4.json)分别标注 fixture、上游文件和真实会话。DSH 已用完整 headless 宿主验证相关性注入及工具读取。Claude Code 在 Windows 和独立 Linux 虚拟机上均只自动带入索引。Codex 显式启用后带入摘要。不要把投影收据或 context 的 candidate 当作会话证据。

## M5 会话证据

`dev/session-evidence` 基于 `63c12bf`。见[会话证据](docs/session-evidence.md)和[DSH 自动反馈](docs/dsh-host.md)。证据只在显式提交后保存，每项目最多 4096 条。30 天后查询忽略过期记录，成功写入或主动清理时删除。旧版中央库在首次打开时升级至 v5，采集队列结构保持不变。

[M5 验收 JSON](docs/compatibility-m5.json) 记录 Windows 和 Linux 的本地测试结果。M5 的未签名观测在升级后仍按未认证处理。

## M6 本地签名反馈

`dev/agent-feedback` 基于 M5 的 `73f7a15`。本轮验收时 `main` 在 M4 的 `63c12bf`。中央库首次打开时升级到 schema v6，先停止旧进程并备份整个状态目录。见[授权、顺序号与重试协议](docs/agent-feedback.md)。

[M6 验收 JSON](docs/compatibility-m6.json) 记录 Windows 197 项、Ubuntu 24.04.2（WSL2）196 项常规 Rust 测试。两端各另跑 1 项系统凭据测试、5 项 Node 测试与真实 DSH headless 宿主。两个并发接收进程共处理 1024 行，新增 512 条，重启后重复提交未新增记录，撤销一个授权后另一个仍保留 256 条有效观测。

## M7 签名反馈与恢复

`dev/feedback-reliability` 基于 M6 的 `528e5f1`，包含 M5 和 M6 的全部提交。验收基线 `main` 为 `63c12bf`。本分支仍使用 schema v6。首次打开现有 v6 库会补建绑定查询索引。旧版升级和回退注意事项见[集成评审](docs/feedback-reliability.md)。

Windows 通过 202 项、Ubuntu 24.04.2（WSL2）通过 201 项常规 Rust 测试。两端各另跑 1 项真实系统凭据测试和 7 项 Node 测试。见[实测记录](docs/compatibility-m7.json)、[两分钟并发和中断验收](docs/agent-recovery.md)、[Claude Code 与 Codex 签名探针](docs/signed-hosts.md)。DSH 的正文加载与工具读取分别验证。Codex 仍只读，摘要观测不能作为手册加载证据。

本轮覆盖回执丢失、单次提交断管和半帧退出。两端均用历史 CLI 演练了 v4、v5 升级至 v6，退回完整备份后旧版仍能继续采集。没有安装常驻进程或个人钩子。

## M8 可恢复发送端

Windows 通过 205 项、Ubuntu 24.04.2（WSL2）通过 204 项常规 Rust 测试，各另跑 1 项系统凭据测试和 15 项 Node 测试。Windows 复验 DSH 完整宿主。其余真实宿主沿用 M7 证据。详见 [M8 验收 JSON](docs/compatibility-m8.json)。

- [发送方中断恢复](docs/sender-recovery.md)覆盖发送前强制退出、接收端提交后未确认就退出，以及旧版接收端升级后补回执。重发保持逐字节一致。
- [项目容量](docs/evidence-capacity.md)检查一个项目超限时整批回滚、不推进顺序号，另一个项目仍能写入。支持查询最早过期时间，保留期和额度不变。
- [五分钟资源测试](docs/feedback-soak.md)在两个平台分别测量 M7 和 M8 的两个接收进程。每轮写满一个项目，新增 4096 条，另有 4096 条重试。采样包含进程内存及 SQLite 主库和 WAL 大小。

后续应在接入方演练密钥轮换、状态备份与发送进程重启，评估多小时负载下的内存和磁盘使用。当前没有验证主机掉电、密钥丢失或跨设备恢复。
