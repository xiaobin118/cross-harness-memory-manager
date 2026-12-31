# 第一次参与开发

第一次打开仓库时，先确认当前分支包含所需的 CLI 功能，再用临时目录运行测试。

## 获取工作副本

用受邀的 GitHub 账号接受私有仓库邀请，确认浏览器能打开仓库。如果浏览器可访问但 Git 报 `Repository not found`，检查本机 Git 使用的账号是否与受邀账号一致。

```sh
git clone https://github.com/xiaobin118/cross-harness-memory-manager.git
cd cross-harness-memory-manager
git status --short --branch
git remote get-url origin
```

刚克隆时，状态应显示 `main...origin/main`，工作区干净。已有工作副本可直接检查当前分支和工作区，在干净的 `main` 上运行 `git pull --ff-only`。

## 准备 Rust 环境

实现计划使用 stable Rust。已安装 rustup 的机器可运行以下命令；首次安装可参照 [Rust 官方安装指南](https://www.rust-lang.org/tools/install)。Windows 使用 MSVC 工具链时，按安装器提示准备 C++ 构建工具，以便后续链接 Rust 程序和编译随项目分发的 SQLite。

```sh
rustup toolchain install stable
rustup component add rustfmt clippy --toolchain stable
rustc +stable -Vv
cargo +stable --version
```

Rust 工程、CLI、数据库迁移和集成测试均在仓库内。使用临时目录和合成 Markdown，开发机无需配置真实记忆目录、模型 API key、Redis 或 RabbitMQ。

## 核对开发基线

先读[开发交接](handoff.md)，再按[新会话开发流程](Process.md)检查工作区和选择测试。`main` 包含任务 1–12、[会话兼容性](docs/adapter-support.md)、[加载状态诊断](docs/load-status.md)和[凭据库验收](docs/system-keys.md)。在干净工作区同步主分支。

```sh
git fetch origin
git switch main
git pull --ff-only
git status --short --branch
```

`main` 还包含 M9–M12、[目录发现](docs/environment-discovery.md)、[桌面应用](desktop/README.md)、[三宿主召回](docs/shared-recall.md)和[记忆整理](docs/memory-curation.md)。请使用全新测试状态目录。首次正常打开已有中央库将自动升级到 **schema v7**。先停止所有旧进程，备份中央状态和独立发送端并核对密钥可恢复，再升级接收端和发送模块。详见[升级与对账](docs/feedback-termination.md)。

在仓库根目录运行下面的检查。Windows 文件测试需能在临时目录创建链接并设置文件访问权限。

```sh
cargo +stable test --locked --test adapters --test cli_loop
cargo +stable test --locked --test search_scoped --test diagnose --test context --test context_cli --test load_status
cargo +stable run --locked -- memory context --help
```

复验已合入主分支的 M9–M12 时可额外运行以下命令。探针使用 Node.js 24，在 Windows 上将二进制路径改为 `target/release/chm.exe`。

```sh
cargo +stable test --locked --test evidence --test evidence_schema --test agents --test evidence_wire --test evidence_capacity
cargo +stable test --locked --test capture_policy --test collector_edges --test recovery_cli
cargo +stable run --locked -- memory evidence --help
cargo +stable run --locked -- memory agent --help
cargo +stable build --locked --release
node --test scripts/compat/common.test.mjs scripts/compat/signed-feedback.test.mjs integrations/node/feedback-sender.test.mjs
node scripts/compat/sender-recovery.mjs target/release/chm
node scripts/compat/sender-capacity.mjs target/release/chm
node scripts/compat/sender-reconcile.mjs target/release/chm
node scripts/compat/feedback-soak.mjs target/release/chm --seconds 300 --rounds 2048
node scripts/compat/agent-streams.mjs target/release/chm
node scripts/compat/agent-recovery.mjs target/release/chm --seconds 120 --rounds 1024
node scripts/compat/feedback-bench.mjs target/release/chm
```

可选的 [M12 评测](docs/utility-benchmark.md)使用 Python 3.12 和独立环境中的 scikit-learn。常规 CLI 不需要安装 Python、模型或额外索引服务。

手动验证时按 [README](README.md) 显式提供临时状态目录和根目录。交接时分别记录 fixture、上游文件兼容和真实会话加载的证据。
