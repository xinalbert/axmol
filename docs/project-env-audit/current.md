# 当前项目环境

- 边界：`<repo-root>`；独立 Rust 项目，已建立一个零依赖 core crate。
- 环境记忆：2026-09-15 core 实施后更新；先前施工前证据保留在 [changes.md](changes.md)。
- 运行环境：本机 `rustc 1.97.1`、`cargo 1.97.1`、`stable-aarch64-apple-darwin`。根 `Cargo.toml` 是 Rust 2024 virtual workspace，声明 `rust-version = "1.97"`，当前成员为 `src/axmol-core`；`Cargo.lock` 已生成。
- 测试环境：仓库尚无 CI、服务或图形测试。已执行 `cargo fmt --all -- --check`、`cargo test --workspace`（10 个单元测试通过）和 `cargo clippy --workspace --all-targets -- -D warnings`。`target/` 由 `.gitignore` 排除。
- 变化与风险：core 不下载第三方依赖。图形依赖、解析器、真实文件 fixture、跨平台和 GPU 行为仍未验证；根 `rust-version` 是当前实现契约，尚未比较其他开发机。
- 开工判定：core 目标已完成；可在同一工具链进入 M0 的导入或窗口原型。
