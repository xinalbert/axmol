# 当前项目环境

## 项目类型

- 根目录是独立 Cargo virtual workspace，由 `axmol-app`、`axmol-core`、`axmol-io`、`axmol-analysis`、`axmol-select` 和 `axmol-python` 共用 `Cargo.lock`。
- 默认 Cargo 成员为应用、core、I/O、analysis 和 select 五个包。Python 绑定由 maturin 构建，单包构建启用应用库的 `offscreen` feature。

## 运行环境

- 工具链约束：workspace 使用 Rust 2024，最低 Rust 1.97。
- 本机工具链：`rustc`、`cargo`、`clippy` 1.97.1，目标 `aarch64-apple-darwin`。
- Python 预览使用 PyO3 0.30.1 的 `abi3-py311`，通过 maturin 1.16.0 构建。uv 提供本机 CPython 3.11.15 与 3.14.9。系统默认的 Python 3.10 低于 ABI 下限。
- sdist 和 wheel 均带内置 DSSP 与 InChI 的许可文件。源码构建要求 maturin 1.9.3 或以上以收录声明。发行验证固定使用 1.16.0。 [构建与验收](../benchmark-grounded-method-research/rust-molecular-viewer/python-release.md)
- GPU 依赖锁定 `wgpu` 30.0.1，由应用库 `offscreen` feature 直接使用。桌面构建在同一版本上使用 `eframe`/`egui-wgpu` 0.36.2。
- 会话依赖：`serde` 1.0.229、`serde_json` 1.0.154（`float_roundtrip`），复用 flate2 的 `zlib-rs` 后端及 tempfile。链接 XTC 使用 `sha2` 0.11.1 和 `same-file` 1.0.6。默认桌面 feature 启用会话，领域库可独立构建。
- BinaryCIF 容器：`axmol-io` 使用 `rmp-serde` 1.3.1、`rmp` 0.8.15 和 `serde` 1.0.229；导入可在无桌面 feature 的构建中使用。
- CML 使用 Cargo.lock 锁定的纯 Rust XML 解析器 `roxmltree` 0.21.2。RDKit 2026.09.3 和 Open Babel 3.1.0 用于复现样本。
- Maestro 使用项目内的 Rust 解析器和现有 gzip 后端。RDKit 2026.09.3 用于复现配体和蛋白样本。
- InChI 还原使用 `chematic-inchi` 1.2.13 的 `native-inchi` feature。源码构建要求目标平台的 C 编译器、标准库头文件和静态归档工具，IUPAC 1.07.5 随程序链接。本机使用 Apple clang 16.0.0。
- SMILES 解析与二维布局使用 `chematic-core`、`chematic-smiles`、`chematic-depict` 1.2.13，禁用 depict 默认功能。RDKit 2026.09.3 用于核对回归样本。
- 启动入口：`cargo run --locked -p axmol-app`。无窗口自检：`cargo run --locked -p axmol-app -- --selftest`。
- 包管理器：Cargo，提交 workspace `Cargo.lock`。

## 测试环境

- 测试框架：Rust 内置单元测试、集成测试和被忽略的原生窗口/GPU 测试。
- 格式检查：`cargo fmt --all -- --check`。
- workspace 测试：`cargo test --locked --workspace`。
- 无窗口会话与领域库测试：`cargo test --locked -p axmol-app --no-default-features`。
- 工作区严格 lint 需要 CPython 3.11 或以上。若默认解释器版本较低，使用 `PYO3_PYTHON="$(uv python find 3.11)" cargo clippy --locked --workspace --all-targets -- -D warnings`。
- CI：在根目录可见的 workflow、Makefile、Taskfile 和 rust-toolchain 配置中未发现 CI 命令。
- M5 离屏 PNG 已通过格式检查、三种构建配置的严格 Clippy、19 项无窗口 Metal 渲染测试和 35 项 macOS 原生窗口回归。仅启用 `offscreen` 的依赖树包含 wgpu。纯领域构建使用 `--no-default-features`。Windows x64 MSVC 上次交叉 Clippy 缺少目标平台的 C 标准库头文件。
- 从最新 sdist 重建的 macOS arm64 wheel 使用 CPython abi3，在 CPython 3.11.15 和 3.14.9 的隔离环境各通过 8 项安装测试。设置 `AXMOL_TEST_GPU=1 WGPU_BACKEND=metal` 后，两个版本的离屏 PNG 测试均通过。`twine check --strict` 检查 sdist 和 wheel 均通过。
- 配套拓扑对测使用本机 GROMACS 2026.0 生成展开的 TOP。会话 Schema 用 `jsonschema` 验证单来源和多来源样本。这两项工具用于验证，运行 AXMol 只需要现有依赖。
- TRR、DCD 和 AMBER ASCII 样本使用 MDTraj 1.11.1.post1 写入和回读。AMBER NetCDF 样本使用 MDTraj 1.11.1.post1 和 SciPy 1.18.1 核验。项目运行和测试使用仓库内样本。

## 跨平台分发验证

- 本机是 Apple arm64。`python:3.11-slim-bookworm` 的 Linux x86_64 容器经 QEMU 可启动，报告 CPython 3.11.18 和 glibc 2.36。Docker Hub 的 Rust 1.97 构建镜像拉取超时，maturin 官方 GHCR 镜像拉取约 4 分钟无下载进度后取消，Debian 包下载也非常缓慢，因此本轮没有 Linux wheel 或 Vulkan 运行结果。
- 本机没有 Windows 主机和 Windows SDK。Windows x64 MSVC 交叉检查在 InChI C 参考库编译阶段缺少 `stdio.h`，wheel 安装和 GPU 运行尚未验收。
- 最新 macOS wheel 的 SBOM 列出 461 个组件，其中 3 个内部 crate 没有 SPDX 许可表达式。仓库尚无 AXMol 自身的发行许可声明。公开分发名前需由项目方确认。

## 关键命令

- 运行桌面：`cargo run --locked -p axmol-app`
- 无窗口自检：`cargo run --locked -p axmol-app -- --selftest`
- 无窗口 GPU 脚本：`cargo run --locked -p axmol-app --no-default-features --features offscreen --bin axmol -- run figure.axm`
- 格式：`cargo fmt --all -- --check`
- 测试：`cargo test --locked --workspace`
- Rust 默认成员严格 lint 使用 `cargo clippy --locked --all-targets -- -D warnings`。
- Python 预览构建与安装见 [Python 快速开始](../user-guide/python-quickstart.md)。

## 外部依赖

- 不要求数据库、外部服务或运行时密钥。
- crates.io 依赖由锁文件固定。当前构建已具备本机缓存依赖。
- 原生 GPU 测试需要可用的 wgpu adapter。原生窗口 PNG 还需要已解锁桌面和可绘制窗口。这两类测试默认忽略。

## 证据文件

- `Cargo.toml`、`Cargo.lock`
- `crates/axmol-app/Cargo.toml`
- `pyproject.toml`、`crates/axmol-python/Cargo.toml`
- `docs/project-implementation-tracker/current.md`
- `.agents/skills/axmol-wgpu-rendering/references/viewport-validation.md`

## 最后确认时间

- 2026-12-08。用本机 Rust 1.97.1 与 Apple M1 Pro Metal 验证蛋白主链采样，沿用现有锁文件。
