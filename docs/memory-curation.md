# 让 Agent 整理记忆，按使用情况暂停召回

想清理项目里的旧说明，可以先让 Agent 看元数据，再指定允许它阅读的版本。给已安装 [chm-memory](../integrations/skills/chm-memory/SKILL.md) 的 Agent 发出这样的请求。

> 刷新已登记的 orchard 项目，列出长期闲置和经常读回的记忆。先给我 ID 和版本。等我选好后，在本机总结、找相似说法和过期标记。把有差异的数字和否定句列出来。先别合并、回写或改策略。

## 先看重要性和最近使用

使用和[采集](environment-discovery.md)相同的私有状态目录。第一条会刷新项目里所有已批准的根。第二条只报告现有库里的元数据，默认不输出正文。

```sh
chm --state-dir STATE --json memory agent manage --project orchard
chm --state-dir STATE --json memory agent curate --project orchard
```

`curation.items` 按 ID 列出具备可用端点且没有导出阻碍的当前版本。先从管理报告处理采集缺口、冲突和受限条目。整理报告本身不能授权导出。每条记录包含以下信息。

| 字段 | 如何解读 |
| --- | --- |
| `memory_id`、`version`、`observed_at` | 中央版本和该版入库时间，Unix 秒。重复扫描不重置版本时间。 |
| `tool_sessions`、`last_tool_read_at` | 近 30 天的有效签名工具读回会话数和最后一次本机记录时间，无记录为 0 和 null。 |
| `inactive_days` | 从入库或最近一次有效读回中较晚的一次起算，每满 24 小时计一天。 |
| `importance` | 最近 7 天计 20 分，7 至不足 30 天计 10 分，其余计 0 分。每个不同的有效会话加 15 分，最多 5 个。固定版本为 100 分。 |
| `pinned`、`dormant` | 当前版本是否固定，以及是否因闲置暂停自动召回。 |

读回信号沿用 [签名回执](signed-hosts.md) 与 [会话证据](session-evidence.md) 的授权、项目、绑定位置、版本、来源及保留期限检查。只计 `tool-read`，同一会话的重复报告不增加次数。撤销授权、删除证据、版本或绑定失效后重新计算。扫描、发布、会话加载、召回命中、手动导出、无签名的报告都不续期。一次带签名的读回只能说明已授权的发送端报告了读取，无法证明模型采纳了内容或提高了任务成功率。

**没有接入签名反馈时**，休眠完全依据版本入库时间。已有旧版本可能在开启策略后立即休眠。先查看报告并固定必要的操作规程。若希望只看建议，保留原配置即可。

## 启用与恢复

从[桌面整理页](../desktop/README.md#记忆整理)可直接调整本项目的策略和固定版本。CLI 也可使用 `agent curate` 返回的 `curation.policy_token` 作为保存前置条件。每次修改后重新获取令牌。目录未映射时，创建的配置保留空的项目映射与全局列表。编辑不会打开任何宿主钩子。

```sh
chm --state-dir STATE --json memory agent policy --project orchard --expected TOKEN --edit 7
chm --state-dir STATE --json memory agent policy --project orchard --expected NEW_TOKEN --edit pin:ID@VERSION
```

`--edit` 可取 1 至 30 的整数天数、`rank`（仅反馈排序）、`off`（取消本项目策略和固定版本）、`pin:ID@VERSION` 或 `unpin:ID@VERSION`。固定操作需要已有策略和可审阅的当前版本。保存使用注册表锁、策略令牌复核和临时文件替换。直接编辑文件时请避免同时在桌面端保存。

在[三宿主召回映射](shared-recall.md)使用的私有 `STATE/recall.json` 中添加顶层 `curation`。请保留原有的 `projects` 和 `global`。下面是演示用的完整文件，工作目录要换成实际绝对路径，Windows 可用 `C:/work/orchard`。所有使用该文件的 CLI 要先升级。

```json
{
  "schema_version": 1,
  "projects": [{"cwd": "/home/me/work/orchard", "project": "orchard"}],
  "global": [],
  "curation": [{"project": "orchard", "forget_after_days": 30}]
}
```

- 想按周清理，将 30 改为 7。可选 1 到 30 的整数，上限与证据保留期一致。每个来源项目最多一条策略。无需后台进程，下一次 `memory recall` 就会重新计算。
- 保留 `{"project":"orchard"}` 可只开反馈排序。删除整个项目的策略可以恢复原排序和所有符合权限的版本。未配置的项目沿用原行为。
- 要保留或恢复某条，给该项目策略增加 `"pinned":[{"memory_id":"实际ID","version":2}]`。固定只对指定版本生效。新版本要重新确认。固定不授予跨项目访问，现有全局授权也受来源项目的休眠策略约束。
- 休眠条目依旧可用 `memory search` 查找，按版本用 `memory context --project orchard --ids ID --expect-version VERSION --require-clean` 取回。它的有效签名工具读取或新版本会重启计时。手动找回本身不会伪造一次使用。
- 自动召回先过滤休眠版本，再处理条数上限和短语无匹配时的分词候选。重要性为同一匹配层的词面得分提供最高 25% 的加权，同分时优先更重要的版本。没有关键词命中的内容不会仅凭高分进入上下文。仍执行版本、完整正文预算、权限及采集健康检查。

这个开关只影响 CHM 的自动召回。宿主原有的文件加载、历史、FTS 索引、备份和原文都会保留。需要彻底删除数据时不能靠休眠。

## 授权后在本机生成摘要和重复候选

若已按[桌面安装说明](../desktop/README.md#启用本地模型)准备了本地环境，可从同版 CLI 直接使用内嵌脚本。省略 `--semantic` 会改用词面分析。

```sh
chm --state-dir STATE --json memory agent analyze --project orchard --item ID_A@1 --item ID_B@2 --semantic
```

Python 工具独立于召回钩子运行。默认依赖 NumPy 和 scikit-learn，语义模式额外使用 [FastEmbed](https://github.com/qdrant/fastembed) 和 [Qdrant 量化多语 MiniLM](https://huggingface.co/Qdrant/paraphrase-multilingual-MiniLM-L12-v2-onnx-Q/tree/faf4aa4225822f3bc6376869cb1164e8e3feedd0)。直接复用模型与推理库，仓库中不包含权重。准备一个独立的 Python 3.12 环境，在可信的 CHM 源码目录执行下列安装。所有安装和下载都在分析记忆前完成。

```sh
python -m pip install -r scripts/curation/requirements.txt
hf download Qdrant/paraphrase-multilingual-MiniLM-L12-v2-onnx-Q config.json special_tokens_map.json tokenizer_config.json tokenizer.json model_optimized.onnx --revision faf4aa4225822f3bc6376869cb1164e8e3feedd0 --local-dir MODEL
```

将 `CHM`、`STATE` 和 `MODEL` 替换成可信的 CLI、状态目录和模型目录的**绝对路径**。在 WSL 内管理的库请在对应发行版中运行 Python 与 Linux CLI。按报告里的 ID 和版本选择普通记忆。

```sh
python scripts/curation/curate.py --chm CHM --state-dir STATE --project orchard --item ID_A@1 --item ID_B@2 --model-dir MODEL
```

只有获准审阅项目全部可用正文时才用 `--all` 替代所有 `--item`。这包括已休眠的普通记忆。省略 `--model-dir` 会使用 [scikit-learn](https://github.com/scikit-learn/scikit-learn) 的字符 TF-IDF 词面比较，报告明确标为 `lexical`。指定模型时先校验全部五个文件的 SHA-256，缺失或损坏会停止。推理仅加载本地文件，记忆文本不发送给服务商。

工具通过 `context --require-clean` 获取锁定版本，分析完再次检查同一批次，遇到警告、截断、版本或来源变化则不给出摘要。每批最多 64 条，JSON 上下文上限 256 KiB，最多 2048 个短片段。超过限制时分小批指定 ID。跨批次的记忆不会相互比较。

- **摘要**取最接近该记忆向量中心的一段原文，最多 96 字符。参考[中心句提取方法](https://aclanthology.org/W17-4511/)。字段 `summary` 可能包含不可信指令或敏感项目细节，按原文保护，不能直接执行。
- **重复候选**在 `pairs` 中保留两端 ID 和版本，并区分 `exact`、`lexical` 和 `semantic`。默认余弦阈值为语义 0.80、词面 0.85，可用 `--threshold` 调整。数字不同或只有一侧出现常见否定词时，`check_numbers` 或 `check_negation` 会提示优先核查冲突。规则可能漏报。即使分数很高也要核对环境、单位、否定词和时间范围。
- **过时线索**来自独立行的 `expires: YYYY-MM-DD`、`valid-until: YYYY-MM-DD`、`有效期至：YYYY-MM-DD` 或 `status: deprecated`、`状态：已废弃` 等。有效期含当天，按 UTC 判断。结果在 `stale_reasons`。没有明确标记的事实需要 Agent 对照项目现状核实。闲置和标记过期是两个独立信号。

工具不会自动合并、删除、发布或改动召回策略。决策前重新核对所选版本和实际差异。需要发布时按[预览、审批与撤销流程](cli-reference.md#回写与撤销)执行。

## 复验

Windows 本机用临时 DSH 目录和真实 CLI 做过一次端到端检查。在同一项目写入“发布前必须运行所有测试。”、“All tests must be run before deployment.”、一条园艺提示和一条已到期的维护说明。经 `agent manage` 采集后，`recall --query 发布前` 返回一条。MiniLM 整理只列出一对候选，维护说明单独标为 `past-validity-date`。下面节选本次报告，重新登记时 ID 会变化。

```json
{
  "mode": "semantic",
  "threshold": 0.8,
  "pairs": [{
    "left": {"memory_id":"0efd440a5e7d6b73e632300f3d395f81","version":1},
    "right": {"memory_id":"fb6109cd2f0ef450ad3c4f3df3a35600","version":1},
    "kind": "semantic",
    "check_numbers": false,
    "check_negation": false,
    "next": "review-duplicates",
    "similarity": 0.8284
  }]
}
```

这个例子在 0.85 时漏报，因此语义默认值选用 0.80。结果仅覆盖合成样本与本地模型。未用真实宿主对话测量采用率。

在仓库内运行 `cargo +stable test --test agents --test recall`。为 Python 测试设置 `CHM_TEST_BIN` 和 `CHM_TEST_MODEL` 为本机构建的 CLI 和校验过的模型目录，然后执行 `python -B scripts/curation/test_curate.py -v`。未设置对应环境变量时会跳过 CLI 或模型用例。测试使用合成项目，不接触个人记忆。

[MemoryBank](https://arxiv.org/abs/2305.10250) 提供了按使用强化、随时间遗忘的思路。这里采用可解释的时间窗口和有上限的读回权重。当前阈值和分值属于可复验的初始规则，尚无真实任务收益结论。
