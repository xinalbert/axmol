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

## Scene selection 实施完成

- 时间：2026-09-16 09:31 +0800
- 原因：用户要求实现 `within/around/byres`、对象/实例、命名选择与 PBC。
- 影响文件：`Cargo.toml`、`Cargo.lock`、`src/axmol-app/`、`src/axmol-select/` 和项目状态文档。
- 命令与验证：执行 `cargo fmt --all -- --check`、`cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo doc --workspace --no-deps`。
- 结果：在本机 Rust 1.97.1 下，四个零第三方依赖 crate 通过 29 个单元测试、Clippy 与 Rustdoc；scene selection 覆盖 object/instance identity、frozen/live named selection、`within/around/byres` 与 explicit minimum-image PBC。
- 剩余风险：空间检索仍为 CPU 朴素搜索；PBC 不跨 instance 或 translation；任意矩阵 transform、GUI/GPU 和真实公开结构 fixture 尚未验证。

## 公开结构 fixture 实施完成

- 时间：2026-09-16
- 原因：scene selection 完成后的下一项是验证 PDB/mmCIF adapter 当前明确支持的范围。
- 结果：新增固定 RCSB 1CRN PDB/mmCIF snapshot、来源/校验和记录与 `axmol-io` 集成测试；验证 327 atoms、46 residues、unit cell、首原子 source metadata/position 和 3 条 explicit disulfide connections。PDB 的双向 `CONECT` 保留为 3 条 `DuplicateConnection` diagnostics，mmCIF fixture 无 diagnostics。
- 剩余风险：fixture 仅覆盖 1CRN 与 adapter 已支持范围；完整 mmCIF category、跨平台窗口/GPU 和 renderer 行为仍未验证。

## M0 离屏视口原型实施完成

- 时间：2026-09-16
- 原因：用户要求继续下一个模块，按实施计划建立最小 eframe/wgpu 宿主与独立 renderer。
- 影响文件：`Cargo.toml`、`Cargo.lock`、`src/axmol-render/`、`src/axmol-desktop/`、根和项目状态文档。
- 环境变化：workspace 新增 `axmol-render` 与 `axmol-desktop`；锁定 `eframe`/`egui`/`egui-wgpu` `0.36.2`、`wgpu` `30.0.1`，本机 Rust `1.97.1`。
- 命令与验证：执行 `cargo fmt --all -- --check`、`cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo doc --workspace --no-deps`；另执行 `cargo run -p axmol-desktop` 12 秒启动烟测。
- 结果：34 个 workspace 测试通过；严格 Clippy、Rustdoc 和桌面启动路径通过；M0 视口具备两个演示球、独立 color/depth target、透视/正交相机、DPI 物理像素尺寸与零尺寸处理。
- 剩余风险：尚未接入真实分子表示或导入 GUI；无 GPU readback、视觉 golden、picking、跨平台窗口验证和性能基准。

## 桌面应用合并到根 workspace

- 时间：2026-12-04
- 环境变化：独立应用迁入 `src/axmol-desktop/`，共用根清单和锁文件。此次验证使用 macOS arm64、Rust/Cargo 1.99.0。
- 命令与验证：`cargo fmt --all -- --check`、`cargo test --workspace --locked`、release 构建、桌面自检和截图通过。严格 Clippy 在 core 弃用 API 和桌面既有代码处报告告警，见 [当前环境](current.md)。

## 应用库与桌面二进制共包

- 时间：2026-12-04
- 环境变化：workspace 共五个包，`axmol-app` 默认带桌面目标，关闭默认 feature 可单独构建库。锁文件中的第三方依赖版本与合并前一致。
- 验证：无窗口库测试、workspace 测试、桌面自检和窗口截图通过。严格 Clippy 结果见[当前实施记录](../project-implementation-tracker/current.md)。

## 桌面 wgpu 后端与 PNG 导出

- 时间：2026-12-04
- 环境变化：移除独立 `axmol-render` 后 workspace 有四个成员，`wgpu` 由 `eframe -> egui-wgpu` 引入。桌面原生导出测试使用锁文件中已有的 `tempfile`。
- 验证：macOS arm64 2× 下运行 `cargo test --locked -p axmol-app --test viewport_export -- --ignored`，整窗与视口 PNG 的对应像素完全相同。测试环境需要可绘制的窗口。

## 10a GPU VdW/SAS 施工前环境复核

- 日期：2026-12-04
- 变化摘要：环境记忆原记录的本机 Rust/Cargo 1.99.0 与当前工具链不符，测试数量也已变化。复核后以 Rust/Cargo/Clippy 1.97.1、四包 workspace 和当前测试结果刷新当前态。
- 受影响文件：`docs/project-env-audit/current.md`、`docs/project-env-audit/changes.md`。
- 更新后的命令或环境：`cargo fmt --all -- --check`、`cargo test --locked --workspace`、`cargo clippy --locked --workspace --all-targets -- -D warnings`；wgpu 30.0.1 由锁定的 eframe 0.36.2 和 egui-wgpu 0.36.2 提供。
- 验证结果：格式检查通过；workspace 测试 57 项通过、10 项被忽略；严格 Clippy 报告桌面代码多项 lint。没有发现 CI workflow。

## 10b GPU 表面显示施工前环境复核

- 日期：2026-12-04
- 变化摘要：确认本机 Rust/Cargo 1.97.1、workspace Rust 2024/MSRV 1.97、eframe/egui-wgpu 0.36.2 与 wgpu 30.0.1。依赖和项目边界没有变化。
- 受影响文件：`docs/project-env-audit/current.md`、`docs/project-env-audit/changes.md`。
- 更新后的命令或环境：`cargo tree --locked -p axmol-app -i wgpu` 确认 wgpu 由 eframe 与 egui-wgpu 路径引入。
- 验证结果：沿用最近通过的 63 项 workspace 测试、5 项原生窗口测试与 2 项 Metal 表面测试结果。严格 app Clippy 有 85 项既有 lint。

## 10b GPU 表面显示实施验证

- 日期：2026-12-04
- 变化摘要：当前主机 Rust/Cargo/Clippy 为 1.97.1，Apple arm64，锁定 `eframe`/`egui-wgpu` 0.36.2 与 `wgpu` 30.0.1。无新依赖。
- 受影响文件：`docs/project-env-audit/current.md`、`docs/project-env-audit/changes.md`。
- 更新后的命令或环境：workspace 测试 66 项通过、17 项默认忽略。额外运行 2 项 Apple M1 Pro Metal 离屏表面样式和透明测试。格式检查通过。
- 验证结果：原生窗口截图用例等待 eframe 截图事件超时，基础视口用例也出现同类失败。严格 app Clippy 有 84 项 app 目标和 85 项测试目标 lint，新增 GPU surface 和 viewport 文件没有 lint。

## 10b 原生窗口回归复验

- 日期：2026-12-05
- 变化摘要：使用当前无文件系统沙箱限制的会话复跑 macOS 15.7.4 窗口用例。Rust/Cargo 与锁定依赖版本未变。
- 受影响文件：`docs/project-env-audit/current.md`、本记录。
- 更新后的命令或环境：`cargo test --locked -p axmol-app --test viewport_export -- --ignored --test-threads=1`。
- 验证结果：修复选区表面绘制后 6 项原生窗口用例全部通过。排查中部分受限运行在发送截图前出现 LaunchServices/XPC 连接错误，另一次运行记录到窗口暂时返回 `Occluded`，重试后收到截图。

## 10c SES 实施验证

- 日期：2026-12-05
- 变化摘要：继续使用 Rust 1.97.1、eframe 0.36.2 和 wgpu 30.0.1。锁文件未变。
- 受影响文件：`docs/project-env-audit/current.md`、本记录。
- 更新后的命令或环境：运行 workspace 回归、6 项 Metal 表面测试，以及在 macOS Aqua 会话运行的 6 项原生窗口测试。
- 验证结果：workspace 68 项通过、18 项默认忽略，Metal 表面测试通过。原生窗口回归均在第一次截图等待 eframe 事件超时。普通启动模式同样超时。严格 app Clippy 报告数与上轮相同。

## 锁屏时的原生窗口 PNG 诊断

- 日期：2026-12-05
- 变化摘要：macOS 15.7.4 的本机控制台会话报告锁屏。测试子进程进入 Aqua 会话后仍持续收到 Metal 的 `Occluded`。
- 受影响文件：`docs/project-env-audit/current.md`、本记录。
- 更新后的命令或环境：运行原生窗口回归前需解锁并保持窗口可见。锁屏复现验证了新的遮挡提示。
- 验证结果：69 项 workspace 测试及 6 项 Metal 表面测试通过，严格 Clippy 的既有告警数量不变。
