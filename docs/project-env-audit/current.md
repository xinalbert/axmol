# 当前项目环境

## 项目类型

- 类型：Rust 桌面分子 viewer，根目录为独立 Cargo virtual workspace，包含 `axmol-app`、`axmol-core`、`axmol-io` 和 `axmol-select` 四个包。
- 边界：`<repo-root>`。四个包共用 `Cargo.toml`、`Cargo.lock` 和构建目录。

## 运行环境

- 工具链约束：workspace 使用 Rust 2024，最低 Rust 1.97。
- 本机工具链：`rustc`、`cargo`、`clippy` 1.97.1，目标 `aarch64-apple-darwin`。
- 桌面依赖：锁定 `eframe`/`egui-wgpu` 0.36.2、`wgpu` 30.0.1。`wgpu` 由 `eframe -> egui-wgpu` 提供。
- 会话依赖：`serde` 1.0.229、`serde_json` 1.0.154（`float_roundtrip`），复用 flate2 的 `zlib-rs` 后端及 tempfile。链接 XTC 使用 `sha2` 0.11.1 和 `same-file` 1.0.6。默认桌面 feature 启用会话，领域库可独立构建。
- 启动入口：`cargo run --locked -p axmol-app`。无窗口自检：`cargo run --locked -p axmol-app -- --selftest`。
- 包管理器：Cargo，提交 workspace `Cargo.lock`。

## 测试环境

- 测试框架：Rust 内置单元测试、集成测试和被忽略的原生窗口/GPU 测试。
- 格式检查：`cargo fmt --all -- --check`。
- workspace 测试：`cargo test --locked --workspace`。
- 领域库测试：`cargo test --locked -p axmol-app --no-default-features --lib`。
- 严格 lint：`cargo clippy --locked --workspace --all-targets -- -D warnings`。
- CI：在根目录可见的 workflow、Makefile、Taskfile 和 rust-toolchain 配置中未发现 CI 命令。
- 最近验证：格式检查通过。workspace 默认测试 140 项通过、37 项默认忽略。Apple M1 Pro Metal 的桌面二进制测试 80 项通过，跳过性能基准。原生窗口测试 19 项、无桌面 feature 领域测试 4 项和严格 I/O Clippy 通过。严格 app Clippy 仍报告 84 项桌面目标和 96 项测试目标既有诊断。
- TRR、DCD 和 AMBER ASCII 样本使用 MDTraj 1.11.1.post1 写入和回读。AMBER NetCDF 样本使用 MDTraj 1.11.1.post1 和 SciPy 1.18.1 核验。项目运行和测试使用仓库内样本。

## 关键命令

- 运行桌面：`cargo run --locked -p axmol-app`
- 无窗口自检：`cargo run --locked -p axmol-app -- --selftest`
- 格式：`cargo fmt --all -- --check`
- 测试：`cargo test --locked --workspace`
- 严格 lint：`cargo clippy --locked --workspace --all-targets -- -D warnings`

## 外部依赖

- 不要求数据库、外部服务或运行时密钥。
- crates.io 依赖由锁文件固定。当前构建已具备本机缓存依赖。
- 原生 GPU 测试需要可用的 wgpu adapter。原生窗口 PNG 还需要已解锁桌面和可绘制窗口。这两类测试默认忽略。

## 证据文件

- `Cargo.toml`、`Cargo.lock`
- `crates/axmol-app/Cargo.toml`
- `docs/project-implementation-tracker/current.md`
- `.agents/skills/axmol-wgpu-rendering/references/viewport-validation.md`

## 最后确认时间

- 2026-12-05 14:38 +0800
