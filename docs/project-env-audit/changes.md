# 环境变更记录

## 初始 core 实施预检

- 时间：2026-09-15 18:00 +0800
- 原因：项目从文档阶段进入 Rust core 实施，需要记录实际工具链与测试边界。
- 影响文件：`docs/project-env-audit/current.md`。
- 命令与验证：读取仓库清单、CI 和工具链线索；执行 `rustc --version`、`cargo --version`、`rustup show active-toolchain`。
- 结果：仓库尚无 Rust manifest 或测试配置；本机 Rust 1.97.1 可用。
- 剩余风险：本机工具链与未来项目声明的最低版本、其他平台 GPU/窗口行为尚未比较。

## core workspace 实施完成

- 时间：2026-09-15 18:19 +0800
- 原因：用户要求优先实施 core，需要把施工前环境记录更新为实际 workspace 状态。
- 影响文件：`Cargo.toml`、`Cargo.lock`、`.gitignore`、`src/axmol-core/`、`docs/project-env-audit/current.md`。
- 命令与验证：执行 `cargo fmt --all -- --check`、`cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings`。
- 结果：Rust 2024 virtual workspace 在本机 Rust 1.97.1 下通过 10 个 core 单元测试和 Clippy；没有网络下载或服务依赖。
- 剩余风险：其他平台、GUI/GPU、外部格式库和真实结构文件尚未进入验证范围。
