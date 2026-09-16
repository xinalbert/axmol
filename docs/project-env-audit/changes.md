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

## PDB adapter 实施完成

- 时间：2026-09-16 07:51 +0800
- 原因：用户要求继续下一个模块，实施 `axmol-io` 的 PDB 导入基础。
- 影响文件：`Cargo.toml`、`Cargo.lock`、`src/axmol-io/`、根和项目状态文档。
- 命令与验证：执行 `cargo fmt --all -- --check`、`cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo doc --workspace --no-deps`。
- 结果：在本机 Rust 1.97.1 下，两个零第三方依赖 crate 通过 15 个单元测试、Clippy 与 Rustdoc。
- 剩余风险：PDB 未覆盖所有记录；mmCIF、第三方 parser、真实结构 fixture、GUI/GPU 仍未进入验证范围。

## mmCIF adapter 实施完成

- 时间：2026-09-16 08:41 +0800
- 原因：用户要求继续下一个模块，实施 `axmol-io` 的基础 mmCIF 导入。
- 影响文件：`src/axmol-io/`、根和项目状态文档。
- 命令与验证：执行 `cargo fmt --all -- --check`、`cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo doc --workspace --no-deps`。
- 结果：在本机 Rust 1.97.1 下，两个零第三方依赖 crate 通过 20 个单元测试、Clippy 与 Rustdoc；mmCIF 覆盖 tokenizer、`_atom_site`、`_cell` 与 `_struct_conn`。
- 剩余风险：不支持完整 mmCIF category、fractional coordinate、`chem_comp_bond` 或写出；真实公开结构 fixture、跨平台和 GUI/GPU 仍未验证。

## 静态选择实施完成

- 时间：2026-09-16 09:04 +0800
- 原因：用户要求开始下一个模块，实施 `axmol-select` 的静态 topology 选择基础。
- 影响文件：`Cargo.toml`、`Cargo.lock`、`src/axmol-core/`、`src/axmol-select/` 和项目状态文档。
- 命令与验证：执行 `cargo fmt --all -- --check`、`cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo doc --workspace --no-deps`。
- 结果：在本机 Rust 1.97.1 下，三个零第三方依赖 crate 通过 25 个单元测试、Clippy 与 Rustdoc；选择覆盖 topology-bound `AtomSet`、author/label 编号、布尔 AST 和静态 predicate evaluator。
- 剩余风险：空间、对象、命名选择与 PBC 尚未实现；真实公开结构 fixture、跨平台和 GUI/GPU 仍未验证。
