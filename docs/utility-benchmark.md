# M12 · 从检索到 CSV 构建结果

在 16 道合成配置题上，混合检索比字面检索多通过 1 题。拼写错误和词序变化各救回 1 题，误用测试环境的配置又损失 1 题。两者都漏掉了同义改写。**保持生产检索不变**，先扩大独立样本并验证真实宿主。这里用固定规则消费上下文，结果不能外推为模型收益。

## 复现

在仓库根目录用 Python 3.12 和单独的 Python 环境。已安装[这些版本](../scripts/utility/requirements.txt)可跳过安装。依赖就绪后全程离线，不需要模型、个人记忆或凭据库。命令中的输出文件必须是新文件。

```powershell
cargo +stable build --locked
python -m pip install -r scripts/utility/requirements.txt
$env:CHM_BENCH_BIN = (Resolve-Path target/debug/chm.exe).Path
python -B -m unittest discover -v -s scripts/utility
python -B scripts/utility/bench.py $env:CHM_BENCH_BIN --output target/trials.json
```

Linux 用相同依赖与构建命令，接着执行以下三条。

```sh
export CHM_BENCH_BIN="$PWD/target/debug/chm"
python -B -m unittest discover -v -s scripts/utility
python -B scripts/utility/bench.py "$CHM_BENCH_BIN" --summary
```

`CHM_BENCH_BIN` 只控制集成测试，省略时跳过该项。直接运行 [bench.py](../scripts/utility/bench.py) 必须传入本机 CHM 路径。默认向标准输出写 JSON，`--summary` 省略逐题记录。Windows 与 Ubuntu WSL2 均运行了固定规则对照，见 [Windows 实测](compatibility-m12.json)及[集成记录](m9-m12-integration.md)。实际模型对照另行记录。

## 实验边界

[采集脚本](../scripts/utility/corpus.py) 每次新建临时目录，向 CHM 的独立状态库管道提供随机密钥。只用 CLI 生成合成快照。DSH 发布后，中央与 Claude 目标分别修改，产生真实冲突。另有密封的 Codex 手册、异项目同名文件和已从 v1 替换为 v2 的构建配置。校验跨项目混选被整批拒绝，冲突与密封选择只给警告，历史关键词无命中。遇到越界、旧版、来源或正文不符，程序中止。

在冻结快照上，`diagnose` 的候选集合必须与 13 个预期普通来源逐项相符。临时索引只读取经 `context` 复核的这些版本，每次正式交付仍重新导出。在支持的 CLI 上启用 `--expect-version` 和 `--require-clean`。旧 CLI 在结果中标为 `strict_context=false`，仅靠固定数据与返回值比对。程序不读 SQLite 文件，不创建持久索引。普通项目也可能含隐私内容，这个全量预读方式只适合独立合成库。

五组在每道题上轮换顺序。每次 [CSV 构建](../scripts/utility/report.py) 使用独立 Python 进程，读取白名单 JSON 参数。按 UTF-8 产物逐字节与[固定答案](../scripts/utility/cases.py)比较，覆盖分隔符、换行、引号和 BOM。进程超时上限 10 秒。固定规则只用可见首条正文末行的配置，缺省时用默认值。它故意无法判断文档是否过期，便于观察把无关记忆交给宿主的后果。

| 条件 | 选择方式 | 通过 / 16 | 救回 / 退化 | 净变化（百分点） | 选中 → 导出 → 可见 / 9 | 正确留空 / 7 |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| off | 关闭 | 8 | 0 / 0 | 0 | 0 → 0 → 0 | 7 |
| oracle | 仅选标注版本 | 15 | 7 / 0 | +43.75 | 9 → 9 → 8 | 7 |
| literal | 项目内字面查询 | 10 | 3 / 1 | +12.50 | 6 → 5 → 4 | 7 |
| unrelated | 同项目无关材料 | 0 | 0 / 8 | −50.00 | 0 → 0 → 0 | 0 |
| hybrid | 字面查询后有条件补查 | 11 | 5 / 2 | +18.75 | 8 → 7 → 6 | 6 |

字面组与混合组复用 [CHM 的 FTS5 和汉字补充查询](retrieval-baseline.md)，先剔除不合格命中，再取前两项。混合组仅在**原始查询零命中**且没有标点时补查，避免把仅有冲突的结果替换成相似内容。补查用 scikit-learn [字符 TF-IDF](https://scikit-learn.org/stable/modules/generated/sklearn.feature_extraction.text.TfidfVectorizer.html)（连续 2–4 字符）与[余弦相似度](https://scikit-learn.org/stable/modules/generated/sklearn.metrics.pairwise.cosine_similarity.html)，分数至少 0.40，平分按合成文件名排序。阈值根据这组数据探索确定，没有独立验证集。保留“缓存”这样的双字命中和中文标点约束，详见 [SQLite FTS5](https://www.sqlite.org/fts5.html#the_trigram_tokenizer)。

### 逐题解释

- `budget` 的正确条目排第二。第一条过长，CHM 在 512 字节处截断，正文包为空。其余题均给 1,024 字节。计入元数据和转义后的实际输出。两种检索各截断一次。
- `index` 模拟宿主只能看到文件名。即便人工选对也未通过。脚本没有启动真实宿主，也不提交任何加载证据。
- `expired` 中旧例外与现行约定有不同 ID，旧例外排在前面。两种检索都选中且交付了正确材料，固定规则仍然用错。另测的同一 ID 旧版本泄露为零。
- `typo` 和 `order` 得益于字符重合。`near-miss` 误用 staging 说明。`synonym` 的 freight 与 shipment 缺少字面联系，两组都失败。

救回表示同一题从 off 失败变为通过，退化反之。净变化为两者之差除以 16。9 题有适用来源，分别统计入选、指定版本导出和正文对求解者可见。其余 7 题统计是否确实未交付正文。逐题记录以 `名称@版本` 表示合成来源，`expired_first` 记录旧例外排在交付首位，外部模型是否采纳需另证。小样本仅报告观察值。设计参考 [VibeMemBench](https://arxiv.org/abs/2609.23570) 的已知材料对照、[MemDev-Bench](https://arxiv.org/abs/2610.27524) 的正负迁移与 [LongMemEval](https://github.com/xiaowu0162/LongMemEval) 的无答案分类。

各组耗时为 16 题总和。`retrieval_ms` 包括按需启动 CLI、选择和导出，单次共用索引构建另计 `index_ms`。另列求解、验证耗时和实际导出字节。`prompt_bytes` 计紧凑 UTF-8 提示 JSON。固定规则每题算一次决策，没有调用计费服务，token 数记为 null。未通过题数为 `tasks - passed`。`failures` 单独统计外部求解器报告的运行失败，`timeouts` 单独统计超时。

## 另行评分外部求解器

以下命令只读写本地文件。先导出 80 行合成输入。每行只给试次 ID 和提示，不给条件标签或答案。导出时也会跑固定规则作对照。

```powershell
python -B scripts/utility/bench.py $env:CHM_BENCH_BIN --prompts target/prompts.jsonl --summary
```

将每个 `prompt` 单独交给固定版本的求解器，每次新会话。固定工具权限、时间和 token 上限，避免泄露仓库内的金标准。将返回配置与观测值逐行保存为 UTF-8 JSONL。下面的 ID 和数值仅为格式示例。

```json
{"id":"替换为原始试次 ID","model":"local-v1","harness":"runner-v1","config":{"crlf":true},"tokens":143,"steps":1,"milliseconds":782,"cost_usd":0}
```

失败或超时将 `config` 改为 null，并增加 `"error":"failure"` 或 `"error":"timeout"`，保留实际消耗。所有 ID 必须恰好出现一次，文件内只接受同一组模型和宿主标识。评分器拒绝缺失、重复、额外 ID 和负数开销。它只把配置作为数据交给同一个 CSV 构建程序，不执行提交的代码。

```powershell
python -B scripts/utility/bench.py $env:CHM_BENCH_BIN --predictions target/answers.jsonl --output target/external.json
```

评分时重新构造合成快照，按包含提示内容的稳定 ID 校验试次。外部结果单独标为 `mode=external`，失败和超时均计入分母。求解器名称、成本和步骤由提交方记录，评分器不认证这些报告。集成测试用固定空配置走过该接口，未使用真实模型。

## 可选的本地模型对照

[本地运行器](../scripts/utility/local_model.py)直接调用 [llama.cpp 的离线服务和 JSON Schema 支持](https://github.com/ggml-org/llama.cpp/blob/b13802/tools/server/README.md)。自行提供受信任的 `llama-server` 和 GGUF 模型，程序不会下载依赖。它在独立临时目录启动仅监听 IPv4 回环地址的子进程，临时密钥在退出时清理。每行都是独立请求，关闭提示缓存，系统消息为同一份任务说明。用户消息只包含请求、可见笔记和索引。请只传入上一节生成的合成 prompts。

```powershell
python -B scripts/utility/local_model.py $server $model target/prompts.jsonl target/plain.jsonl
python -B scripts/utility/local_model.py $server $model target/prompts.jsonl target/schema.jsonl --schema --slots 4
python -B scripts/utility/bench.py $env:CHM_BENCH_BIN --predictions target/plain.jsonl --summary --output target/plain.json
python -B scripts/utility/bench.py $env:CHM_BENCH_BIN --predictions target/schema.jsonl --summary --output target/schema.json
```

首次对照仅约束返回 JSON 对象，发现模型会附加请求字段。第二次对照为全部五组启用同一份配置格式约束，允许空对象，不给出各题的参考答案。两次均为 CPU 推理，4 线程，每请求上下文上限 2,048 token，温度 0、种子 42、最大输出 64 token。两次使用不同并发度，同机有编译和测试负载，不比较墙钟延迟。`invalid_configs` 单列被构建程序拒绝的配置。`failures` 包含未正常结束、截断或没有返回对象的推理。输出格式不合格也不能视作正确留空。超时未取得用量时 token 数记 0，成本只计外部调用费用，不含本机算力。

Windows 实验使用 [Qwen2.5-0.5B-Instruct Q4_K_M](https://huggingface.co/Qwen/Qwen2.5-0.5B-Instruct-GGUF/tree/9217f5db79a29953eb74d5343926648285ec7e67) 和 [llama.cpp b13802](https://github.com/ggml-org/llama.cpp/releases/tag/b13802)。下载后已核验 SHA-256，未将模型或运行时打包进仓库。

| 文件 | SHA-256 |
| --- | --- |
| `qwen2.5-0.5b-instruct-q4_k_m.gguf` | `74a4da8c9fdbcd15bd1f6d01d621410d31c6fc00986f5eb687824e7b93d7a9db` |
| `llama-b13802-bin-win-cpu-x64.zip` | `55e3a2d2c357e6b5d44a55c1490e60f8792fc4b31145e370f10ee487d3410a41` |
