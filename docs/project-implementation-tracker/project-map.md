# 项目地图

## 项目概览

- 用途：Rust 分子三维可视化软件 AXMol；已具备 core 数据模型、经公开 1CRN fixture 回归的 PDB/基础 mmCIF 导入、无 GUI scene selection、CPU 分子桌面程序和独立的 M0 wgpu 离屏原型。
- 主要入口：`README.md`、`AGENTS.md`、`Cargo.toml`、`crates/axmol-core/src/lib.rs`、`crates/axmol-io/src/lib.rs`、`crates/axmol-select/src/lib.rs`、`crates/axmol-app/src/lib.rs`、`crates/axmol-render/src/lib.rs`、`crates/axmol-app/src/main.rs`、`docs/README.md`。

## 索引范围

- 根目录：`<repo-root>`
- 覆盖：根 workspace、`crates/axmol-core/`、`crates/axmol-io/`、`crates/axmol-select/`、`crates/axmol-app/`、`crates/axmol-render/`、`docs/`、`.agents/skills/` 和根目录规则。
- 排除：`.git/`、编译缓存与外部 PyMOL 工作树。

## 目录地图

| Path | Purpose | Open When | Notes |
| --- | --- | --- | --- |
| `Cargo.toml` | Rust virtual workspace | 构建或新增 crate | 当前成员为 `axmol-app`、`axmol-core`、`axmol-io`、`axmol-render` 和 `axmol-select`，要求 Rust 1.97 |
| `crates/axmol-core/` | 领域数据模型 | 拓扑、坐标帧、identity 变更 | 零依赖；不可依赖 UI、GPU 或文件格式 crate |
| `crates/axmol-io/` | 文件格式 adapter | PDB/mmCIF 导入、diagnostic 或 provenance 变更 | 只依赖 core；mmCIF 限 `_atom_site`、`_cell`、`_struct_conn` |
| `crates/axmol-select/` | selection 语法与静态 predicate | AST、parser、结构谓词、`AtomSet` 变更 | 只依赖 core；scene terms 由 app 求值 |
| `crates/axmol-app/` | 应用领域库与桌面二进制 | 对象/实例、空间/PBC 选择、egui 和 CPU 视口 | `lib.rs` 依赖 core/select，`main.rs` 需要 desktop feature |
| `crates/axmol-render/` | M0 wgpu renderer | sphere pass、color/depth target、camera、WGSL | 只接收渲染输入协议；不读取 Document 或文件 |
| `crates/` | workspace 成员目录 | 开发模块 | `axmol-core`、`axmol-io`、`axmol-select`、`axmol-app` 已实现；另有 CPU 分子桌面程序和 M0 wgpu 原型 |
| `.agents/skills/` | 按领域选择的项目技能 | 相应实现或评审任务 | 已建立四个技能，入口在 AGENTS 路由表 |
| `docs/benchmark-grounded-method-research/rust-molecular-viewer/` | 架构、路线与文献证据 | 查询决策依据 | 已有评估，本轮同步路径并补文献 |
| `docs/project-implementation-tracker/` | 当前计划、地图与历史 | 跨会话继续工作 | 不把长期路线阶段标为已实现 |

## 关键文件

| Path | Role | Key Symbols / Sections | Read For |
| --- | --- | --- | --- |
| `AGENTS.md` | 项目通用规则 | 源码布局、架构边界、skill 路由 | 开始项目工作 |
| `crates/axmol-core/src/lib.rs` | core crate 入口 | public API 与模块边界 | 导出 topology、identity、frame 类型 |
| `crates/axmol-io/src/lib.rs` | import crate 入口 | `ImportResult`、diagnostic、format dispatch | 导出 PDB 与 mmCIF reader |
| `crates/axmol-io/src/mmcif.rs` | 基础 mmCIF adapter | tokenizer、loop、`atom_site`、`cell`、`struct_conn` | 保留 author/label identity；不解析任意 CIF category |
| `crates/axmol-io/tests/fixtures/rcsb/` | 公开导入 fixture | 1CRN PDB/mmCIF snapshot 和来源说明 | 读取 adapter 兼容边界或更新导入回归时 |
| `crates/axmol-select/src/lib.rs` | static selection crate | `AtomSet`、AST、parser、evaluator | author/label 编号语义与 topology compatibility |
| `crates/axmol-app/src/lib.rs` | scene selection crate | `Document`、object/instance、named selection、PBC | scene revision 与空间求值边界 |
| `crates/axmol-app/src/main.rs` | 桌面入口 | egui、控制台、拾取与截图 | 桌面程序和无窗口自检 |
| `crates/README.md` | 源码布局 | crate 目录、测试、shader | 创建 Cargo 成员 |
| `docs/benchmark-grounded-method-research/rust-molecular-viewer/architecture.md` | 完整设计 | 数据、表示、命令、任务 | 模块边界 |
| `docs/benchmark-grounded-method-research/rust-molecular-viewer/implementation-plan.md` | 长期路线 | M0-M5 | 安排实现与验收 |
| `docs/benchmark-grounded-method-research/rust-molecular-viewer/references.md` | 文献阅读索引 | 论文、源码、阅读顺序 | 科学算法实施前 |
| `docs/project-implementation-tracker/current.md` | 本轮任务状态 | 活动计划、验证、下一步 | 判断真实完成范围 |

## 常用定位

- 从 `AGENTS.md` 的路由表选相关 skill；不默认读取全部 skills。
- 从架构文档查模块边界，从实施计划查对应验收条件。
- PyMOL 本地路径与基础版本记录在 `docs/benchmark-grounded-method-research/rust-molecular-viewer/source-tracking.md`。

## 忽略与未索引

- 未复制参考项目源码。`axmol-io` 未支持 PDB/mmCIF 写出或完整 mmCIF category 集；当前公开 fixture 仅验证 1CRN 的已支持字段，scene selection 无空间索引、任意矩阵 transform、command/UI 或 active-altloc 语义；M0 renderer 仍只有演示球、无 picking/readback、完整表示和性能基准。

## 刷新规则

- 刷新触发：源码入口、crate 路径、skill 路由或文档位置发生变化。
- 最近依据：领域库与桌面程序已合并为一个 Cargo 包；RCSB 1CRN PDB/mmCIF fixture 已通过 `axmol-io` 公开导入回归，`axmol-app` 和扩展后的 `axmol-select` 已通过格式、测试、Clippy 与 Rustdoc 验证。

## 最后更新时间

- 2026-12-04 11:42 +0800
