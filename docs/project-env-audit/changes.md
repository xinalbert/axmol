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

## 7c 原生窗口验证

- 日期：2026-12-05
- 变化摘要：Rust 1.97.1、eframe 0.36.2 和 wgpu 30.0.1 延续使用。增加固定 1BNA 样本，无依赖变化。
- 受影响文件：`docs/project-env-audit/current.md`、本记录。
- 更新后的命令或环境：在可绘制的 macOS Aqua 会话顺序执行 `cargo test --locked -p axmol-app --test viewport_export -- --ignored --test-threads=1`。
- 验证结果：73 项 workspace、47 项桌面二进制、7 项原生窗口测试通过。

## 10d Gaussian 表面验证

- 日期：2026-12-05
- 变化摘要：锁定工具链及依赖无变化。Apple M1 Pro Metal 在锁屏时可运行离屏 GPU 测试。
- 受影响文件：`docs/project-env-audit/current.md`、本记录。
- 更新后的命令或环境：执行 workspace 回归、带忽略项的桌面二进制回归和独立的 Gaussian 原生窗口测试。
- 验证结果：workspace 74 项、桌面二进制 49 项通过。Gaussian 原生窗口用例在首个截图等待时收到 wgpu 窗口遮挡报告，测试退出。严格 app Clippy 的既有告警数量不变。

## 10d 标量着色与 OpenDX 验证

- 日期：2026-12-05
- 变化摘要：新增原子标量着色与规则 OpenDX 输入。使用原有工具链和依赖锁定版本。
- 受影响文件：`docs/project-env-audit/current.md`、本记录。
- 更新后的命令或环境：执行 workspace 回归、Metal 桌面二进制测试及 OpenDX 原生窗口专项。
- 验证结果：79 项 workspace、54 项桌面二进制测试通过。严格 axmol-io Clippy 通过，严格 app Clippy 受已有 84 项桌面目标和 85 项测试目标告警阻塞。OpenDX 窗口在第一次截图等待时收到遮挡报告。

## 9 会话 1.0

- 日期：2026-12-05
- 变化摘要：桌面增用 Serde 和 Serde JSON，复用现有 gzip 后端与 tempfile。其余锁定依赖保留。
- 受影响文件：`Cargo.lock`、`crates/axmol-app/Cargo.toml`、`crates/axmol-io/Cargo.toml`。
- 更新后的命令或环境：用 `cargo clippy --locked -p axmol-io --features session --all-targets -- -D warnings` 覆盖快照模块。原生窗口测试增加跨进程会话往返。
- 验证结果：默认工作区测试 99 项、无桌面 feature 领域测试 4 项、桌面二进制测试 63 项及原生窗口测试 10 项通过。独立 Draft 2020-12 验证器通过 1.0 样本。

## 9 命名测量与会话 1.1

- 日期：2026-12-05
- 变化摘要：沿用 Rust 1.97.1 与当前依赖锁。新增命名测量的原生窗口往返回归。
- 受影响文件：`docs/project-env-audit/current.md`、`crates/axmol-app/tests/viewport_export.rs`。
- 更新后的命令或环境：Apple M1 Pro Metal、macOS 15.7.4 顺序执行原生窗口测试。使用本地 Draft 2020-12 验证器校验 1.0 和 1.1 固定样本。
- 验证结果：默认工作区测试 103 项、无桌面 feature 领域测试 4 项、桌面二进制测试 67 项和原生窗口测试 11 项通过。严格 app Clippy 的既有诊断数量相同。

## 11f XTC 磁盘帧索引

- 日期：2026-12-05
- 变化摘要：XTC 按需读取使用 Rust 1.97.1 的标准库文件读取和同步接口。
- 受影响文件：`crates/axmol-io/src/xtc/indexed.rs`、`docs/project-env-audit/current.md`。
- 更新后的命令或环境：在 Apple M1 Pro Metal、macOS 15.7.4 上顺序执行桌面二进制和全量原生窗口回归。
- 验证结果：默认工作区测试 117 项、无桌面 feature 领域测试 4 项、桌面二进制测试 72 项和原生窗口测试 14 项通过。严格 I/O Clippy 通过，严格 app Clippy 报告既有诊断。

## 11f XTC 播放与后台预读

- 日期：2026-12-05
- 变化摘要：使用现有 egui 和 Rust 1.97.1 的标准库线程与消息通道。
- 受影响文件：`crates/axmol-app/src/playback.rs`、`docs/project-env-audit/current.md`。
- 更新后的命令或环境：在 Apple M1 Pro Metal 上顺序运行播放专项和原生窗口回归。
- 验证结果：默认工作区测试 121 项、无桌面 feature 领域测试 4 项、桌面二进制测试 75 项和原生窗口测试 15 项通过。严格 I/O Clippy 通过，严格 app Clippy 报告既有诊断。

## 11f XTC 外部会话引用

- 日期：2026-12-05
- 变化摘要：`axmol-io` 的 `session` feature 增加 `sha2` 0.11.1 用于流式内容哈希，使用锁文件中已有的 `same-file` 1.0.6 核对源文件身份。
- 受影响文件：`Cargo.lock`、`crates/axmol-io/Cargo.toml`、`docs/project-env-audit/current.md`。
- 更新后的命令或环境：保持 Rust 1.97.1，在 Apple M1 Pro Metal 上验证桌面和原生窗口。外部参考会话及旧版样本通过 JSON Schema Draft 2020-12 校验。
- 验证结果：默认工作区测试 124 项、无桌面 feature 领域测试 4 项、桌面二进制测试 78 项和原生窗口测试 15 项通过。严格 I/O Clippy 通过，严格 app Clippy 报告既有诊断。

## 11f TRR 坐标轨迹

- 日期：2026-12-05
- 变化摘要：TRR 使用现有 Rust 工具链和磁盘索引，固定样本由 MDTraj 1.11.1.post1 生成并回读。
- 受影响文件：`crates/axmol-io/src/trr.rs`、`crates/axmol-io/tests/fixtures/water-trajectory.trr`、`docs/project-env-audit/current.md`。
- 更新后的命令或环境：继续使用 Rust 1.97.1 和 Apple M1 Pro Metal，沿用原生窗口顺序执行命令。
- 验证结果：默认工作区测试 127 项、无桌面 feature 领域测试 4 项、桌面二进制测试 78 项和原生窗口测试 16 项通过。严格 I/O Clippy 通过，严格 app Clippy 报告既有诊断。

## 2026-12-05 14:16 +0800 DCD 坐标轨迹

- DCD 复用 Rust 文件索引与桌面会话，无新增运行依赖。三帧样本用 MDTraj 1.11.1.post1 写出并回读。
- 格式、工作区默认 131 项、无桌面 feature 领域测试 4 项、Metal 桌面二进制 78 项、原生窗口 17 项和严格 I/O Clippy 通过。桌面严格 Clippy 维持既有诊断。

## 2026-12-05 14:27 +0800 AMBER NetCDF 坐标轨迹

- 轨迹读帧沿用 Rust 工具链和缓存。CDF-2 样本使用 MDTraj 1.11.1.post1 与 SciPy 1.18.1，CDF-1 样本由 SciPy 1.18.1 核验。
- 格式、工作区默认 135 项、无桌面 feature 领域测试 4 项、Metal 桌面二进制 79 项、原生窗口 18 项及严格 I/O Clippy 通过。严格 app Clippy 仍报告既有诊断。

## 2026-12-05 14:38 +0800 AMBER ASCII 坐标轨迹

- AMBER ASCII 使用现有 Rust 文件读取、轨迹索引和缓存。固定样本由 MDTraj 1.11.1.post1 写出并回读。
- 格式、工作区默认 139 项、无桌面 feature 领域测试 4 项、Metal 桌面二进制 79 项、原生窗口 19 项及严格 I/O Clippy 通过。严格 app Clippy 仍报告既有诊断。

## 2026-12-05 16:02 +0800 桌面严格 Clippy

- Rust 1.97.1 下，`cargo clippy --locked --workspace --all-targets -- -D warnings` 通过，覆盖桌面二进制和测试目标。
- 格式检查、147 项工作区默认测试、54 项桌面自检、82 项 Apple M1 Pro Metal 桌面测试和 20 项原生窗口测试通过，跳过性能基准。

## 2026-12-06 合并选择模块与菜单

- workspace 从四个包收敛为三个。`axmol-select` 的源代码移至 `crates/axmol-app/src/select.rs`，作为 `axmol_app::select` 公共模块；Selection 菜单收入 View。
- 格式检查、app 默认测试（11 项库测试、102 项桌面应用测试）、无桌面 feature 的 11 项库测试以及 macOS 和 Windows x64 MSVC 目标严格 Clippy 通过。GPU 和原生窗口集成测试按默认配置忽略。

## 2026-12-06 BinaryCIF 导入

- `axmol-io` 使用 `rmp-serde` 1.3.1 解码 MessagePack，Cargo.lock 锁定 `rmp` 0.8.15，并将既有 `serde` 依赖用于二进制导入。
- macOS 工作区和 Windows x64 MSVC 目标严格 Clippy 通过。macOS 原生窗口和离屏 Metal 验证通过。

## 2026-12-06 InChI 导入

- `chematic-inchi` 1.2.13 在构建时编译并静态链接 IUPAC InChI 1.07.5。本机用 Apple clang 16.0.0 构建，RDKit 2026.09.3 用于参考样本对照。
- 格式检查、240 项工作区默认测试、14 项无桌面 feature 的库测试、32 项 macOS 原生窗口测试和工作区严格 Clippy 通过。Windows x64 MSVC 交叉构建缺少 C 标准库头文件 `stdio.h`。

## 2026-12-06 CML 导入

- `axmol-io` 使用 `roxmltree` 0.21.2 解析 CML。RDKit 2026.09.3 与 Open Babel 3.1.0 用于复现样本。
- 格式检查、245 项工作区默认测试、14 项无桌面 feature 的库测试、33 项 macOS 原生窗口测试和工作区严格 Clippy 通过。Windows x64 MSVC 交叉检查仍停在 InChI 参考库的 C 标准库头文件。

## 2026-12-06 Maestro 导入

- Maestro 解析和 gzip 导入使用现有依赖。RDKit 2026.09.3 可复现两组测试样本。
- 251 项工作区默认测试、14 项无桌面 feature 的库测试、34 项 macOS 原生窗口测试、格式检查和工作区严格 Clippy 通过。Windows x64 MSVC 交叉检查仍缺少 InChI 参考库构建所需的 `stdio.h`。

## 2026-12-06 无窗口 Rust 命令会话

- `axmol-app` 直接依赖现有的 `axmol-io`，会话文件支持仍随 `desktop` feature 启用。用 `cargo tree --locked -p axmol-app --no-default-features -e normal` 核对无窗口依赖树。
- 257 项工作区默认测试、19 项无桌面 feature 测试、2 项 macOS 原生窗口回归及两种构建配置的严格 Clippy 通过。

## 2026-12-06 Python 预览包

- 新增 `axmol-python`，PyO3 0.30.1 使用 `abi3-py311`。默认 Cargo 成员保持桌面与领域库三个包。Python 包独立构建的依赖树无 eframe、egui、wgpu 和 winit。
- 使用 maturin 1.16.0 生成 sdist，并从中构建 macOS arm64 wheel。在 CPython 3.11.15 与 3.14.9 的干净环境通过安装测试。工作区严格 Clippy 显式指定 3.11 解释器。

## 2026-12-06 无窗口 GPU 出图

- `axmol-app` 的 `offscreen` feature 直接使用已锁定的 wgpu 30.0.1。桌面和 Python 均启用该 feature。Python 构建的应用依赖树支持 GPU 出图，同时独立于 eframe 和 winit。
- Apple M1 Pro Metal 环境通过离屏像素和原生窗口回归。macOS arm64 wheel 从 sdist 重建，在 CPython 3.11.15 和 3.14.9 的干净环境分别通过 7 项测试。

## 2026-12-06 M5 Python 分发准备

- 最新 macOS arm64 abi3 wheel 从干净 sdist 重建。CPython 3.11.15 和 3.14.9 各通过 8 项安装测试，Metal 离屏 PNG 用例在两个版本均通过。`twine check --strict` 检查两种制品通过。
- `python:3.11-slim-bookworm` 的 x86_64 容器在本机 QEMU 下报告 CPython 3.11.18 和 glibc 2.36。Docker Hub 的 Rust 1.97 镜像拉取超时，maturin 官方 GHCR 镜像拉取约 4 分钟无进度后取消；Debian 包下载缓慢，因此未完成 Linux 构建或 Vulkan 测试。
- Windows wheel 和 GPU 运行需 Windows x64 原生工具链。既有 MSVC 交叉检查仍因 InChI 构建缺少 `stdio.h` 失败。
- SBOM 有 461 个组件，其中 3 个内部 crate 没有 SPDX 许可表达式。项目发行许可和公开分发名仍待确认。
