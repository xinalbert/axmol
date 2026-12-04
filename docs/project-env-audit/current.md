# 当前项目环境

- 边界：`<repo-root>`。五个包 共用根 Cargo workspace、锁文件和 `target/`。
- 环境记忆：2026-12-04 桌面迁移后核验，历史见 [changes.md](changes.md)。
- 运行环境：本机 `rustc/cargo 1.99.0`、`aarch64-apple-darwin`。workspace 声明 Rust 2024、最低 Rust 1.97。锁定 `eframe/egui 0.36.2`、`wgpu 30.0.1`，桌面直接使用 `png 0.17.16`。
- 运行入口：`cargo run --locked -p axmol-app`。追加 `-- --selftest` 可执行无窗口自检。库测试使用 `cargo test --locked -p axmol-app --no-default-features --lib`。
- 测试环境：本机格式检查、38 项 workspace 测试、release 构建和 54 项桌面自检通过。窗口烟测读取 PDB、执行 solvent 选择并写出 PNG。
- 变化与风险：严格 Clippy 在本机工具链报告 core 弃用 API 和桌面原有实现的 lint。窗口烟测仅覆盖本机 macOS，GPU 分子视口和跨平台性能待验证。
- 开工判定：允许开工。
