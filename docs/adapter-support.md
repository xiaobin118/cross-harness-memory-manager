# 本地记忆适配器 · 规则 v1

[M7 签名反馈验收](signed-hosts.md)补充了 Claude Code 的显式工具读取和 Codex 受限摘要的拒绝测试。Claude 原生读取须按目录单独启用。

`--path` 直接指定表中的记忆目录，`--project` 是用户提供的项目 ID。可以先用 [`memory discover`](environment-discovery.md) 查找环境中的候选目录。正文采集只检查登记的根，不猜测仓库映射或加载优先级。下表为合成样本的验收范围。所有条目均以整个文件为单位，不拆段、不改换行。

| 来源与版本依据 | 根和相对路径 | fixture 与能力 |
| --- | --- | --- |
| DSH · [NattoCB/dsh-plugin-memory 0.1.0-rc.1](https://github.com/NattoCB/dsh-plugin-memory/blob/a83fccef21f74d5242df5df0ab5c0be7ae8ddf8b/README.md) · [枚举](https://github.com/NattoCB/dsh-plugin-memory/blob/a83fccef21f74d5242df5df0ab5c0be7ae8ddf8b/src/store.js#L89-L119)和[写入规则](https://github.com/NattoCB/dsh-plugin-memory/blob/a83fccef21f74d5242df5df0ab5c0be7ae8ddf8b/src/index.js#L249-L295) | `<cwd>/.dsh/memory/` 第一层的 `<topic>.md`，索引指针可选 | `dsh/caching.md` 只读。保守排除隐藏文件、`MEMORY.md`、`profile.md`、`YYYY-MM-DD.md` 日志，仅列清单。上游用 writeFile，rename 是额外模拟。 |
| Claude Code · [v2.1.220](https://github.com/anthropics/claude-code/releases/tag/v2.1.220) 为样本参照版本，[项目自动记忆文档](https://code.claude.com/docs/en/memory#storage-location) 为滚动文档 | 默认 `~/.claude/projects/<project>/memory/`。本项目为独立目标预留 `shared.md`，名称来自实施计划 | `claude/shared.md` 可读。添加 `--claude-native` 可额外读取索引和第一层主题文件。仅显式声明独占的同项目绑定可在预览后执行整文件回写。不改索引。Windows 隔离会话中正文未自动加载。 |
| Codex · [rust-v0.153.4 根目录](https://github.com/openai/codex/blob/3d2ee51ca2d5db578f328aa75e20aa22c0197c9a/codex-rs/memories/read/src/lib.rs) · [生成格式](https://github.com/openai/codex/blob/3d2ee51ca2d5db578f328aa75e20aa22c0197c9a/codex-rs/memories/write/templates/memories/consolidation.md) | `$CODEX_HOME/memories/` 下的 `MEMORY.md` 与 `memory_summary.md` | `codex/MEMORY.md` 为生成的检索手册，`codex/memory_summary.md` 为 v1 导航摘要，均只读。 |
| Codex · [同版本正文与单次摘要](https://github.com/openai/codex/blob/3d2ee51ca2d5db578f328aa75e20aa22c0197c9a/codex-rs/memories/write/src/storage.rs) | 同根的 `raw_memories.md` 和 `rollout_summaries/*.md` | `codex/raw_memories.md` 为聚合正文，`codex/rollout_summaries/demo.md` 为单次摘要，均只读。项目标签不代表已按线程过滤。 |

未知文件为 `inventory-only`，不导入正文。只遍历上表约定的层级，不递归进入 .git、skills 或私有存储。登记路径各层及扫描范围内均拒绝符号链接和 Windows 重解析点。遇到系统路径别名时，请直接登记真实目录。支持 UTF-8 路径及 Markdown。所有 fixture 位于 `tests/fixtures/`，均为匿名节选，不是用户记忆。

## Claude 原生记忆

同一项目、同一路径再次登记并加 `--claude-native` 即可扩展已有目录的读取范围。请先核对目标确实是该项目专用的 Claude 记忆目录。默认发现和自动登记仅清点原生文件，`shared.md` 保持原来的处理方式。

```sh
chm --state-dir STATE --json memory root add --harness claude --project demo --path CLAUDE_MEMORY_DIR --claude-native
chm --state-dir STATE --json memory scan --project demo
chm --state-dir STATE --json memory load-status --project demo --file-names
```

- 选项持久保存在根登记中，重复普通登记不会关闭。已登记根 ID 与 `shared.md` 来源 ID 保持不变。修改登记后请重启监听并重新扫描。普通正文会进入项目检索和已配置的自动召回，可能发送给已接入的模型服务。请使用私有状态目录。
- 只读 `MEMORY.md` 和同级可见的 UTF-8 `.md` 主题文件。按文件逐个采集，索引中的链接不触发访问。点号开头的文件、嵌套目录、`shared.md` 的大小写变体不进入原生采集。敏感内容继续沿用密封策略。
- 共享分类接口按根授权和相对路径区分 `claude-index`、`claude-topic` 和 `claude-shared`。主题开头的 `---` 元数据块可识别一个独立的顶层 `type` 字段，值限 `user`、`feedback`、`project` 或 `reference`。没有可识别类型时保留原文，不据此推断权限或指令。
- 原生文件不允许绑定为发布目标。唯一可回写的文件仍为明确绑定并由 CHM 独占的 `shared.md`。

## 多个 agent 读取同一目录时

- 参考 [LangGraph 的命名空间和键](https://docs.langchain.com/oss/python/langgraph/stores)，根 ID 取自版本化元组 `(harness, project, 规范化绝对目录)`，`SourceId` 再加入相对文件路径。对元组的 JSON 字节计算 SHA-256。重复登记幂等，跨项目、跨 harness 不自动共享身份。替换同一路径保留 ID，移动根或重命名到新路径会生成新 ID。
- 参考 [Syncthing 的文件与内容标识](https://docs.syncthing.net/specs/bep-v1.html)，指纹只对读出的原始字节计算 SHA-256。操作系统文件编号仅用于单次扫描去重和读取前后比较。硬链接按相对路径排序选第一项，别名集合变化时代表路径可能改变。
- 每次读取重新检查父目录，比较打开的文件与再次打开的路径所指的文件编号、长度和修改时间。变化或暂时缺失最多尝试三次。根不可用、条目缺失和读取不稳定分别报错，调用方不能据此直接推进游标。元数据检查无法保证并发原地改写时得到原子快照。
- `--state-dir` 默认是当前目录的 `.chm`。根登记用文件锁和临时文件替换，只保存端点元数据。使用隔离的状态目录，勿将其放入记忆根。

## 任务 6 的文件发布边界

投影保留来源 Markdown 的原始字节，包括 frontmatter 和未知字段。替换是整文件操作，目标文件特有的字段仅保留在备份中。目录身份用于校验明确绑定的所有权，绑定后若父目录被替换则拒绝发布。CLI 会拒绝投影到同一目录的多重登记。DSH 和 Codex 均不授予写权限。状态目录中的进程锁仅协调使用同一状态目录的管理器。即使写前再次比较字节和文件身份，未协作的第三方仍可在检查和替换之间写入。

| 平台 | 发布方式与验证结果 |
| --- | --- |
| Windows x64 | 同目录限制访问的临时文件、刷盘、新建时使用不可覆盖的 MoveFileExW、替换时使用 ReplaceFileW。合成测试已验证两个进程重复执行、DACL 保留、独占占用时拒绝、替换后确认中断和重试。未验证掉电后的目录项持久性。 |
| Linux x86_64 | Ubuntu 24.04.2（WSL2 的 Linux 文件系统）已验证新文件权限 0600、替换保留普通权限位、投影与撤销。扩展 ACL、文件占用和断电行为待验证。 |

## 证据边界

**fixture 解析通过**。Windows 与 Ubuntu 的适配器测试覆盖文件发现、原始字节、能力限制和项目隔离。库测试另验证读取过程中等长替换和重试耗尽。首轮请求证据见 [M3 复现说明](harness-compatibility.md)及 [M4 实测结果](compatibility-m4.json)。

**真实 harness 加载已验证**的另一条路径是 [CHM 任务召回](shared-recall.md)。在 Windows 上，DSH 的 [topic](shared-recall-windows.json) 和 [dsh-mnemon 0.2.12 活跃文档](recall-mnemon-windows.json)经扫描后，三个宿主的新会话均在首个模型请求中带上了对应版本的完整正文。这项结论限于已安装 CHM 接入的会话。下表单独记录宿主原生文件读取行为。

| 来源 | fixture 解析 | 真实文件兼容 | 真实 harness 加载 |
| --- | --- | --- | --- |
| DSH 项目 topic | 通过 | 固定提交的 `memory_write` 生成并更新 `caching.md`，CHM 身份稳定 | [DSH 0.1.0-rc.8 完整 headless 宿主](dsh-host.md)在 Windows 和 Ubuntu 已分开验证首轮注入和 `memory_read` 返回正文 |
| Claude Code | 通过，独占目标可回写和撤销 | 未运行原生生成器 | 2.1.220 在 Windows 和[独立 Linux 虚拟机](linux-claude.md)首轮含索引，未含单独或被链接的 `shared.md` 正文 |
| Codex | 通过，CHM 只读导入并密封 `MEMORY.md` | 未运行原生生成器 | 0.153.4 显式启用后首轮含摘要，未含手册正文 |

### 任务 8 的验收记录

Windows x64 10.0.26300 上使用 Rust stable 1.95.0、发行构建内置的 SQLite 3.55.0 和 Node.js 24.15.0。运行 `cargo +stable build --release --locked --offline`。从上述 DSH 提交取出 [store.js](https://github.com/NattoCB/dsh-plugin-memory/blob/a83fccef21f74d5242df5df0ab5c0be7ae8ddf8b/src/store.js) 与 [paths.js](https://github.com/NattoCB/dsh-plugin-memory/blob/a83fccef21f74d5242df5df0ab5c0be7ae8ddf8b/src/paths.js)，在临时项目用 `makeProjectStore(cwd).write("caching.md", content)` 生成匿名 A、B，核对上游读回和主题枚举。直接调用存储层，未安装插件或启动模型。每条 CLI 命令都启动独立的 `chm` 进程。

先写入 `A\r\n`，扫描、绑定并发布到 Claude 临时目标。插件改为 `B\n` 后扫描，来源和记忆 ID 保持一致，中央版本从 v1 更新为 v2。再将目标替换为 `C\r\n`，扫描后按下表分别裁决。两次运行中，事件位置 8–12 依次对应冲突、裁决、计划、准备和确认，共享各自的关联 ID。重启恢复后再扫两次，并重复执行同一计划，审计完全相同。

| 裁决 | 版本 | 目标字节 | 本次计划的有效回写 | 重复执行 | 撤销 |
| --- | --- | --- | --- | --- | --- |
| central | v2 | `B\n` | 1 | 返回原收据，位置 12 | 逐字节恢复 `C\r\n` |
| source | v3 | `C\r\n` | 0 | 返回原收据，位置 12 | 无需撤销 |

独立的 Codex 临时根用合成随机密钥验证 v1 → v2、恢复时零重复投递、未建全文索引、拒绝目标绑定和无密钥审计。Windows 上 `cargo +stable fmt --check` 和 `cargo +stable clippy --locked --all-targets -- -D warnings` 通过，`cargo +stable test --locked --all-targets -- --nocapture` 共 147 项通过，0 失败，0 忽略。Linux、macOS、系统密钥库往返和断电恢复未验证。
