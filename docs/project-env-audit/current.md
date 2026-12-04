# 当前项目环境

- 边界：`<repo-root>`；独立 Rust 项目，已建立 core、文件 adapter 和静态 topology 选择 crate，均为零第三方依赖。
- 环境记忆：2026-09-16 静态选择实施后更新；先前环境变化保留在 [changes.md](changes.md)。
- 运行环境：本机 `rustc 1.97.1`、`cargo 1.97.1`、`stable-aarch64-apple-darwin`。根 `Cargo.toml` 是 Rust 2024 virtual workspace，声明 `rust-version = "1.97"`，成员为 `crates/axmol-core`、`crates/axmol-io` 和 `crates/axmol-select`；`Cargo.lock` 已生成。
- 测试环境：仓库尚无 CI、服务或图形测试。已执行 `cargo fmt --all -- --check`、`cargo test --workspace`（25 个单元测试通过）、`cargo clippy --workspace --all-targets -- -D warnings` 和 `cargo doc --workspace --no-deps`。`target/` 由 `.gitignore` 排除。
- 变化与风险：当前没有第三方 crate。PDB 覆盖有限；mmCIF 只支持 `_atom_site`、`_cell`、`_struct_conn`；选择只支持静态 topology 谓词。真实公开结构 fixture、跨平台和 GPU 行为仍未验证；根 `rust-version` 是当前实现契约，尚未比较其他开发机。
- 开工判定：静态选择目标已完成；可在同一工具链建立公开 fixture，或进入 M0 的窗口原型。
