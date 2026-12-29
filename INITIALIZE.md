# 第一次参与开发

如果你是 NorthhhFishSoup，第一次打开仓库可以从这里开始。完成本页后，你应该能在自己的分支上工作，并知道第一条可以运行的测试何时出现。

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

此时的完成条件是 Git 工作副本可访问，Rust 与 Cargo 能输出版本。首个文档基线 `716f655` 只有规格和计划；`Cargo.toml`、CLI 和测试属于接下来的开发任务。首轮使用临时目录和合成 Markdown，开发机无需配置真实记忆目录、模型 API key、Redis 或 RabbitMQ。

## 开始第一项工作

先读[开发交接](HANDOFF.md)，与搭档确认要认领的任务。若接手任务 1，可从更新后的 `main` 创建分支：

```sh
git switch -c task-1-memory-adapters
```

建立 Cargo package 和 `tests/adapters.rs` 后，在项目根目录运行：

```sh
cargo +stable test --test adapters
```

PR 中写明验证过的 harness 或插件版本、使用的 fixture、执行的命令和结果。真实 harness 的加载行为可以单列为“未验证”。
