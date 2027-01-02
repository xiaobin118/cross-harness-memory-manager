# CHM 桌面端

可打开已有的 CHM 状态目录，也可从空的 Windows 文件夹接入 WSL 来源。首次打开旧库会沿用 CLI 的升级流程，请先按[升级说明](../docs/feedback-termination.md)备份。试用时可以按[快速开始](../README.md)准备临时项目，在同一项目分别登记 DSH 和独立的 Claude 根目录。

![在独立阅读页查看项目记忆](screenshots/search.png)

## 使用反馈

选择项目，在侧栏打开「使用反馈」。点击 Claude、Codex 或 DSH 行里的数字，筛选当前项目的绑定，再点击明细查看对应记忆。打开反馈页只查询元数据。收到回执后点顶部刷新。

「任务反馈」按本次调用展示消费方、召回内容类型、模型请求核对、输出与历史条件的关系，以及最终验收。点击一行可复制任务 ID。通过率只统计已评估任务。首次需要在 Hook 配置生成命令末尾加 `--activity`，或开启 DSH 插件的 `activity`。要进一步核实请求、判定输出及检查任务结果，请按[宿主接入指南](../docs/task-feedback.md)配置观察器和验收规则。

![合成项目的任务反馈](screenshots/task-feedback.png)

![合成项目的会话记录和来源反馈](screenshots/feedback.png)

- 「会话记录」来自 [evidence list](../docs/session-evidence.md)，显示接收时间、临时会话编号、版本、行为和签名状态。同一会话可以上报多条观察，编号可能在刷新后改变。过期以外的历史回执仍可查看，不会继承到新版本。
- 「来源反馈」按记忆绑定的 Harness 统计。发布确认、会话加载报告、工具读取报告各自独立。例如 Codex 召回 DSH 文件，来源仍是 DSH。没有上报时显示未知。签名用于验证报告方，模型是否采用记忆仍需检查任务结果。
- [Claude Code 和 Codex](../docs/recall-clients.md) 的新版 Hook 通过 `systemMessage` 返回本轮召回数量和来源，[DSH](../docs/recall-dsh.md) 写入插件诊断输出。宿主决定如何展示这些提示。升级桌面端不会替换已部署脚本。普通 Hook 没有自动提交回执，只有观察到实际加载或读取的报告方才应提交。

## 浏览和阅读

侧栏默认隐藏所有根目录都已成功扫描、没有采集缺口或待投递记录、且当前记忆为零或只有空白正文的项目。只要一个来源有内容，整个项目就会保留。未扫描、待重扫、受限、存在冲突或无法确认的项目仍然可见。搜索无结果不会改变侧栏。

点击「显示空项目」可以再次选择这些项目并扫描。所有项目都为空时，主区域也有恢复入口。新内容扫描入库后项目自动恢复显示。隐藏只影响导航，不会删除数据、取消登记或更改宿主设置。单独使用旧版 Linux CLI 时，若缺少汇总功能，侧栏保留全部项目。

Claude 默认只采集项目记忆目录中的 `shared.md`。如需读取 `MEMORY.md` 和同级主题文件，先用 CLI [按目录启用原生读取](../docs/adapter-support.md#claude-原生记忆)，再扫描并刷新。CHM 中没有可显示内容，不能据此判断 Claude 是否清除了历史。

- 左上角的侧栏按钮可以收起项目导航。左下角的目录名称用于切换本地库或 WSL 发行版。
- 按 **Ctrl+K** 聚焦搜索框，输入内容并回车。列表优先显示普通记忆的来源文件名，重名时附短 ID。悬停可核对完整记忆 ID。列表不会预取正文。
- 打开记忆后，用右上角的箭头在结果间切换。按 **Esc** 返回原来的列表，或按 **Ctrl+K** 返回搜索框。预览或确认窗口打开期间，快捷键不会跳出当前操作。
- 正文按 Markdown 排版。链接与图片只显示文字，不访问外部资源，原始 HTML 不渲染。点击右上角的「查看原文」可以核对完整文本和 Markdown 标记。回写差异始终使用原始文本。
- 点击来源行可逐项检查文件发布、会话加载、工具读取、来源 ID 和绑定位置。缺少观测时这三项均保留「未知」。

## 记忆整理

选择项目，点击左侧「记忆整理」。初次进入只读取元数据，界面按重要性显示可审阅的当前版本。工具读回统计仅计算有效签名的独立会话。悬停可核对最近的读回时间和完整 ID。

![整理页中选中的两个版本、固定记忆和休眠记忆](screenshots/curation.png)

1. 右上角打开「自动召回设置」。可保留默认排序、启用反馈排序，或选择闲置 7 天、30 天后休眠。先确认预计影响的条数。保存只修改当前项目的策略。未配置工作目录映射时，仍需按[接入指南](../docs/shared-recall.md)完成设置。
2. 在「休眠」中点击图钉，核对版本后选择「恢复并固定」。取消固定后按原策略重新判断。固定不会改变跨项目授权。恢复到默认排序会清除本项目的固定版本。
3. 勾选最多 64 条记忆，点击「分析所选」。核对文件名、短 ID 和版本后确认。基础检查显示原文摘录、完全相同的正文和过期标记。词面或语义分析会提取代表性原句并给出相似候选。数字或否定词有变化时先检查冲突。建议不会执行合并、写回或删除。

![本地模型识别中英文相似内容](screenshots/semantic-review.png)

### 启用本地模型

基础检查无需安装 Python。高级分析在记忆库所在系统运行。使用 Windows 本地库时，在可信的 CHM 仓库根目录打开 PowerShell 7。以下命令在用户目录中创建独立环境并下载固定版本的模型。已有同名目录时，请先核对其来源及内容。

```powershell
python -m venv "$HOME/.chm-tools/venv"
& "$HOME/.chm-tools/venv/Scripts/python.exe" -m pip install -r scripts/curation/requirements.txt
& "$HOME/.chm-tools/venv/Scripts/hf.exe" download Qdrant/paraphrase-multilingual-MiniLM-L12-v2-onnx-Q config.json special_tokens_map.json tokenizer_config.json tokenizer.json model_optimized.onnx --revision faf4aa4225822f3bc6376869cb1164e8e3feedd0 --local-dir "$HOME/.chm-tools/model"
```

使用独立 Linux 库时请在对应用户下运行，并更新发行版中的 `~/.local/bin/chm`。使用 Windows 库管理 WSL 来源时，只需在 Windows 侧配置整理工具。

```bash
python3 -m venv "$HOME/.chm-tools/venv"
"$HOME/.chm-tools/venv/bin/python" -m pip install -r scripts/curation/requirements.txt
"$HOME/.chm-tools/venv/bin/hf" download Qdrant/paraphrase-multilingual-MiniLM-L12-v2-onnx-Q config.json special_tokens_map.json tokenizer_config.json tokenizer.json model_optimized.onnx --revision faf4aa4225822f3bc6376869cb1164e8e3feedd0 --local-dir "$HOME/.chm-tools/model"
```

安装后刷新项目。实际分析使用随 CLI 编译的脚本和隔离的 Python，模型仅从本地读取，运行前核对文件摘要。若已有环境，可在启动本机应用前设置 `CHM_CURATION_PYTHON` 和 `CHM_CURATION_MODEL`，分别指向可信解释器和模型目录的绝对路径。请勿将解释器放在待分析项目内。Windows 端不会把这些路径传给 WSL，建议在发行版中使用上述默认目录。更多细节见[评分、证据和隐私边界](../docs/memory-curation.md)。

## 在 Windows 接入 WSL 来源

点击「接入 WSL 来源」，选一个 Windows 本地状态目录。已打开本地库时用侧栏下方的同名入口。选择发行版，按需填写 DSH 项目路径，点击「查找记忆」。核对 Linux 路径，勾选属于同一项目的目录，输入新项目名或选择现有项目，再点击「登记并扫描」。不需要 Linux 版 CHM。

![在 Windows 本地库选择 Ubuntu 记忆来源](screenshots/wsl-sources.png)

「扫描项目」会更新已批准的 Windows 和 WSL 来源。「根目录」标明发行版。DSH 项目 topic 和 Claude 的独立 `shared.md` 支持检索与整理。Codex 受限文件需要密钥，仅展示元数据。Windows 端保留 WSL 原文件只读。详见[凭据、路径和验收](../docs/wsl.md)。

## 在 Windows 单独打开已有 Linux 库

先[安装发行版内的 Linux CLI 并登记项目](../docs/wsl.md)。点击「选择状态目录」，输入例如 `\\wsl.localhost\Ubuntu\home\me\.chm` 或 `\\wsl$\Ubuntu\home\me\.chm`。检查侧栏中的发行版和 Linux 状态目录。所有操作交由该发行版默认用户的 `~/.local/bin/chm` 执行。切换库需要重新预览回写。管道密钥库请使用 CLI。

## 本地启动

准备 Rust stable、Node.js 24 和 npm。Windows 需要 MSVC C++ 构建工具与 WebView2。Linux 需要 WebKitGTK 4.1、GTK 3 等 [Tauri 2 系统依赖](https://v2.tauri.app/start/prerequisites/)，以及 CHM 使用的系统凭据服务与 OpenSSL 构建工具。以下命令从仓库根目录开始运行。在禁用 PowerShell 脚本的机器上可将 npm 和 npx 写成 npm.cmd 和 npx.cmd。

```sh
cd desktop
npm ci
npm run dev
```

启动脚本构建同一工作副本的 `chm`，按本机 Rust 主机三元组命名并交给 Tauri 的 `externalBin`。更改 CLI 源码后重启开发进程。原生窗口使用本地前端与系统文件夹选取器。单独运行网页没有访问状态目录的能力。

制作本机安装包时，Windows 用 `npm run build -- --bundles nsis`，Linux 用 `npm run build -- --bundles deb`。仅构建应用可用 `npm run build -- --no-bundle`。请将应用与同目录下的 `chm-sidecar` 一起分发。

### Windows 安装与便携版

在有 WebView2 的 Windows x64 机器上，可以运行本地构建的 `CHM_0.1.0_x64-setup.exe`，也可把便携 ZIP 解压到可信的独立目录，保留 `chm-desktop.exe` 和 `chm-sidecar.exe` 两个文件，再打开前者。应用不会自动启用宿主钩子。需要自动召回时，按[接入指南](../docs/shared-recall.md)将 CLI 路径设为该目录中固定位置的 `chm-sidecar.exe`。移动目录后应重新生成钩子配置。

当前测试构建没有代码签名。使用前核对来源和交付清单。可在下载目录运行 `Get-FileHash -Algorithm SHA256 .\CHM_0.1.0_x64-*`，逐项对照 `CHM_0.1.0_SHA256SUMS.txt`。摘要用于检查文件是否一致，无法独立证明发布者身份。

从 `desktop` 目录复验自己构建的安装包，需要 Python 3.10+ 和支持 NSIS 的 7-Zip。若使用自定义 Cargo 输出目录，请按实际位置修改路径。以下命令会创建一个新 ZIP，已有同名 ZIP 时会停止。

```powershell
npm run build -- --bundles nsis
$release = 'src-tauri/target/release'
python scripts/verify_windows.py "$release/bundle/nsis/CHM_0.1.0_x64-setup.exe" `
  --release $release --cli ../target/release/chm.exe `
  --seven-zip 'C:/Program Files/7-Zip/7z.exe' --portable CHM_0.1.0_x64-portable.zip
```

校验脚本通过 7-Zip 读取安装包，不启动安装器。它核对内嵌的主程序和配套 CLI，要求 CLI 和同次编译的 `chm.exe` 逐字节一致。Tauri 2.13 在 NSIS 副本中将唯一的 `__TAURI_BUNDLE_TYPE_VAR_UNK` 换成 `__TAURI_BUNDLE_TYPE_VAR_NSS`，校验只接受这一个标记变化。便携版保留原始标记。打包后脚本会重新打开 ZIP 并核对两个程序。

## 操作与边界

1. 选择传给 CLI `--state-dir` 的目录。在左侧切换项目，查看“根目录”中的上次成功采集时间和待投递记录。扫描只采集当前项目，磁盘上的新改动需要再次扫描。
2. 空查询展示项目诊断清单，非空查询保持 `memory search` 的项目范围与排序。桌面端使用 [load-status --file-names](../docs/load-status.md) 取得本地文件名。旧版 Linux CLI 不支持时使用短 ID。只在点选条目后按当前版本调用 `context --expect-version`。受限或冲突条目跳过正文请求。
3. 在“预览回写”中选择当前项目的 Claude 根目录。仅为 CHM 独占的 `shared.md` 勾选授权。生成预览会登记绑定并保存计划，取消保留绑定和计划，目标文件不变。核对差异后再确认。使用“撤销回写”从审计记录选择实际修改过文件的操作，预览反向计划后确认。
4. 如果目标和预览基线发生分歧，查看“冲突审阅”。界面展示 CLI 允许的来源 ID 和版本，使用最新审阅令牌选择保留中央版本或采纳一个来源。一次裁决处理该记忆的所有开放分支，回写仍需预览。自定义正文裁决、根目录登记与管道密钥操作请用 [CLI](../docs/cli-reference.md)。
5. 文件发布以确认收据为准。会话加载与工具读取分别显示本地记录的报告状态，未报告时显示未知。会话数与已认证会话数分列。

Rust 侧保存系统选取器返回的目录，校验请求目录和命令类型，使用固定路径启动本机子进程并检查 JSON `schema_version`。只有刚成功预览的投影计划可以交给 `apply --require-exportable`，执行前由 CLI 再次检查导出权限。取消会清除当前窗口的执行授权。首次绑定时为空的目标和已确认撤销创建的目标，不影响正常召回或改选另一个目标。若原始文件丢失或已发布文件被外部删除，重新扫描后会阻止正文预览和回写，请先核查文件及采集状态。

前端没有通用的 shell、文件系统或数据库接口。搜索词作为单独的参数传给 CLI，可能出现在本机进程列表中。界面不会另存正文、最近目录或搜索历史。

## 组件选择

评估 Mantine 和 Ant Design 后采用 [Ant Design](https://ant.design/)（MIT）。它直接提供 Tree 键盘导航、Menu、带分页的 Table、Input.Search、Modal、Radio、Select 与中文本地化。差异视图复用 [react-diff-viewer-continued](https://github.com/Aeolun/react-diff-viewer-continued)（MIT），仅向其传递 CLI 已核验的前后文本。图标使用 [Lucide](https://lucide.dev/)（ISC），系统目录选择器使用 [rfd](https://github.com/PolyMeilex/rfd)（MIT）。Tauri 2 与 React 界面都在本机运行。

## 验证

从 `desktop` 目录运行。脚本使用 Playwright 输出目录中的合成项目。已有 Microsoft Edge 时可设置环境变量 `CHROMIUM_CHANNEL=msedge`，跳过 Chromium 下载。若自定义了 `CARGO_TARGET_DIR`，请将其设置为绝对路径。

```sh
npm run sidecar
npm run build:web
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo test --manifest-path src-tauri/Cargo.toml --locked
cargo build --manifest-path src-tauri/Cargo.toml --locked --example test_bridge
npx playwright install chromium
npm test
```

端到端测试在浏览器加载生产界面，以测试进程替代目录对话框和 IPC 传输，复用同一份 Rust 请求处理代码并运行真实 CLI。测试检查项目内命中顺序、版本、取消后字节不变、执行及撤销、目标漂移与裁决、空库、无命中、扫描失败与受限条目。它不模拟系统凭据，也不验证操作系统原生交互。

测试覆盖设置保存、恢复与取消固定、授权前不读取正文、版本变化拒绝输出和项目切换。设置 `CHM_CURATION_PYTHON`、`CHM_CURATION_MODEL` 后还会用真实的本地模型验证跨语言重复候选。设置 `CHM_SCREENSHOTS=1` 后运行测试可重新生成合成数据截图。

[选择目录](screenshots/welcome.png) · [记忆列表](screenshots/library.png) · [阅读与来源](screenshots/search.png) · [回写差异](screenshots/projection.png) · [发布状态](screenshots/published.png) · [撤销预览](screenshots/undo.png) · [冲突审阅](screenshots/review.png)

### Windows 原生窗口实测

另用嵌入生产前端的 Tauri 调试程序及同目录下的 CLI 打开系统文件夹对话框。选取临时状态目录，搜索 `orchard`。项目 `Orchard` 的 CLI 结果与窗口详情均显示 `f7cb4ad995e07c0ecb7c53ed89113655`、v1，预览新增的完整一行为 `orchard native window fixture`。这些 ID 仅用于本次比对，重新创建目录后会变化。

确认回写后，Claude 端点显示文件发布已确认，会话加载与工具读取均为未知。选中同一操作生成反向计划，核对删除行并确认撤销后，磁盘上不再存在这份临时 `shared.md`。上述操作使用调试构建。发布版的验证范围见[集成评审](../docs/desktop-recall-review.md)。
