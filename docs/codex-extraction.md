# M22 · 从 Codex 密封记忆中确认一条可共享的偏好

Codex 目录可能包含多个项目。先核对项目归属与用户的共享意愿。CHM 保持原始正文密封，仅在持有原库密钥且显式选择当前版本后，在本机识别有限的固定表达。预览和发布都只使用程序内置的标准短句，不输出原文、其他行、原文件名、摘要哈希或密钥。

## 预览与发布

先在同一个项目登记 Codex 来源和一个单独的 DSH topic 目录并完成扫描。目标必须是可写的本机目录，不能与其他登记目录重叠。Windows 不向 WSL 路径发布。以下命令适用于 Windows PowerShell 和 Linux Bash，使用原系统密钥。若原库使用管道密钥，每次提取与扫描请沿用[原有密钥提供方式](cli-reference.md#本地扫描和检索)。

使用 `load-status` 查找 `harness` 为 `codex` 的记录，取其 `memory_id` 和 `version`。使用 `root list` 核对同一项目 DSH 目标的 `id`。

```sh
chm --state-dir STATE --json memory load-status --project demo
chm --state-dir STATE --json memory root list
chm --state-dir STATE --json memory extract-codex --project demo --memory ID --version 1 --target DSH_ROOT_ID
```

替换示例中的状态目录、项目、ID 和版本。最后一条命令列出最多 100 条候选，包含从 1 开始的行号和固定短句。单独预览一条时，核对 `extraction.preview`、`topic` 和 `target`。

```sh
chm --state-dir STATE --json memory extract-codex --project demo --memory ID --version 1 --target DSH_ROOT_ID --line 2
```

确认短句适用于整个目标项目、没有遗漏例外条件后，把本次返回的 `token` 填入下一条命令。再次核验原始版本、磁盘内容、来源、输出位置和预览。令牌仅用于防止误用过时预览，不能替代密钥和本机访问控制。

```sh
chm --state-dir STATE --json memory extract-codex --project demo --memory ID --version 1 --target DSH_ROOT_ID --line 2 --apply TOKEN
chm --state-dir STATE --json memory scan --project demo
```

发布只新增一个普通明文文件 `chm-codex-ID-v1-l2.md`，同名文件存在时拒绝覆盖。文件名保留原记忆 ID、版本和行号，可关联来源。扫描后该文件具有独立的 DSH 记忆 ID，按[项目策略](shared-recall.md)参与召回，可能发送到对应的模型服务。原记忆改版或删除不会撤回已发布副本。停用副本时请先核对文件，再移出登记目录并重新扫描。已发送的上下文及旧快照不会自动清除。

## 支持范围

| 示例输入 | 可发布的固定短句 |
| --- | --- |
| `- Use pnpm.` | Package manager preference: pnpm. |
| `使用中文回答。` | Response language preference: Chinese (中文). |
| `User prefers concise responses` | Response preference: concise. |
| `提交前运行 pytest` | Project convention: pytest before commits. |

另支持 npm、yarn、英文回答和提交前测试等少量同义表达，见[固定词表](../src/store/extract.rs)。按完整单行匹配，可带列表符号。带密钥标记、其他附加内容或否定条件的行无法发布。未识别的自由文本不会交给外部模型，也不会尝试部分遮盖后输出。其他行仍可能影响语义，例如前一行写有“废弃做法”。请结合原始上下文审阅，不要批量自动批准。

[真实 CLI 测试](../tests/codex_cli.rs)使用合成文件和随机密钥，覆盖跨项目拒绝、来源变化、预览错配、拒绝覆盖、正常召回与原件密封。
