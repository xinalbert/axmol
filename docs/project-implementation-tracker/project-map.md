# 项目地图

## 项目概览

- 用途：Rust 分子三维可视化软件 AXMol；已具备 core 数据模型、PDB/基础 mmCIF 和常用配体格式导入、无 GUI scene selection、使用 wgpu 球棒、cartoon、ribbon、异步原子与残基拾取及 PNG 导出的分子桌面程序。
- 主要入口：`README.md`、`AGENTS.md`、`Cargo.toml`、`crates/axmol-core/src/lib.rs`、`crates/axmol-io/src/lib.rs`、`crates/axmol-select/src/lib.rs`、`crates/axmol-app/src/lib.rs`、`crates/axmol-app/src/main.rs`、`docs/README.md`。

## 索引范围

- 根目录：`<repo-root>`
- 覆盖：根 workspace、`crates/axmol-core/`、`crates/axmol-io/`、`crates/axmol-select/`、`crates/axmol-app/`、`docs/`、`.agents/skills/` 和根目录规则。
- 排除：`.git/`、编译缓存与外部 PyMOL 工作树。

## 目录地图

| Path | Purpose | Open When | Notes |
| --- | --- | --- | --- |
| `Cargo.toml` | Rust virtual workspace | 构建或新增 crate | 当前成员为 `axmol-app`、`axmol-core`、`axmol-io` 和 `axmol-select`，要求 Rust 1.97 |
| `crates/axmol-core/` | 领域数据模型 | 拓扑、坐标帧、identity 变更 | 零依赖；不可依赖 UI、GPU 或文件格式 crate |
| `crates/axmol-io/` | 文件格式 adapter | 结构和配体导入、diagnostic 或 provenance 变更 | 项目依赖 core，gzip 使用 flate2 的 `zlib-rs` 后端。mmCIF 范围见 adapter，包括蛋白二级结构区间 |
| `crates/axmol-select/` | selection 语法与静态 predicate | AST、parser、结构谓词、`AtomSet` 变更 | 只依赖 core；scene terms 由 app 求值 |
| `crates/axmol-app/` | 应用领域库与桌面二进制 | 对象/实例、空间/PBC 选择、egui 和 wgpu 分子视口 | `lib.rs` 依赖 core/select，`main.rs` 需要 desktop feature |
| `crates/` | workspace 成员目录 | 开发模块 | `axmol-core`、`axmol-io`、`axmol-select`、`axmol-app` 已实现。桌面程序位于应用包 |
| `.agents/skills/` | 按领域选择的项目技能 | 相应实现或评审任务 | 四个技能由 AGENTS 路由。wgpu 技能按需加载集成和验证参考 |
| `docs/benchmark-grounded-method-research/rust-molecular-viewer/` | 架构、路线与文献证据 | 查询决策依据 | 已有评估，本轮同步路径并补文献 |
| `docs/project-implementation-tracker/` | 当前计划、地图与历史 | 跨会话继续工作 | 不把长期路线阶段标为已实现 |

## 关键文件

| Path | Role | Key Symbols / Sections | Read For |
| --- | --- | --- | --- |
| `AGENTS.md` | 项目通用规则 | 源码布局、架构边界、skill 路由 | 开始项目工作 |
| `crates/axmol-core/src/lib.rs` | core crate 入口 | public API 与模块边界 | 导出 topology、identity、frame 类型 |
| `crates/axmol-io/src/lib.rs` | import crate 入口 | `ImportResult`、diagnostic、format dispatch | 导出路径和文本读取入口 |
| `crates/axmol-io/src/file.rs` | 文件入口 | `import_file`、`detect_text_format` | 后缀、gzip、解压预算和格式冲突 |
| `crates/axmol-io/src/ligand/` | 配体读取 | MDL V2000/V3000、Tripos MOL2 | 显式键表、逐记录属性及源字段 |
| `crates/axmol-io/src/mmcif.rs` | 基础 mmCIF adapter | tokenizer、loop、`atom_site`、`cell`、`struct_conn`、蛋白二级结构 | 保留 author/label identity；不解析任意 CIF category |
| `crates/axmol-io/tests/fixtures/rcsb/` | 公开导入 fixture | 1CRN PDB/mmCIF snapshot 和来源说明 | 读取 adapter 兼容边界或更新导入回归时 |
| `crates/axmol-select/src/lib.rs` | static selection crate | `AtomSet`、AST、parser、evaluator | author/label 编号语义与 topology compatibility |
| `crates/axmol-app/src/lib.rs` | scene selection crate | `Document`、object/instance、named selection、PBC | scene revision 与空间求值边界 |
| `crates/axmol-app/src/main.rs` | 桌面入口 | egui、控制台、拾取与截图 | 桌面程序和无窗口自检 |
| `crates/axmol-app/src/representation.rs` | 主链表示数据 | `Backbone`、分段、采样和截面 | 蛋白 cartoon 与 ribbon |
| `crates/axmol-app/src/render_data.rs` | 桌面绘制数据 | 球体、圆柱、线段、截面和材料 | 显示掩码、着色和拾取归属 |
| `crates/axmol-app/src/gpu.rs` | wgpu 分子渲染器 | 离屏附件、绘制、ID 读回 | 分子颜色、球棒与三角面遮挡、着色器和整数拾取 |
| `crates/axmol-app/src/viewport.rs` | 桌面渲染适配 | 原生纹理、CPU 回退与拾取队列 | resize、DPI 和拾取失效 |
| `crates/axmol-app/src/capture.rs` | 视口与整窗 PNG | 设备像素、截图读回、裁剪与编码 | 修改导出范围或核对屏幕一致性 |
| `crates/README.md` | 源码布局 | crate 目录、测试、shader | 创建 Cargo 成员 |
| `docs/benchmark-grounded-method-research/rust-molecular-viewer/architecture.md` | 完整设计 | 数据、表示、命令、任务 | 模块边界 |
| `docs/benchmark-grounded-method-research/rust-molecular-viewer/implementation-plan.md` | 长期路线 | M0-M5 | 安排实现与验收 |
| `docs/benchmark-grounded-method-research/rust-molecular-viewer/session-format.md` | AXMol 会话规格 | 文件头、持久身份、版本迁移 | 会话读写及新旧版兼容验收 |
| `docs/benchmark-grounded-method-research/rust-molecular-viewer/references.md` | 文献阅读索引 | 论文、源码、阅读顺序 | 科学算法实施前 |
| `docs/project-implementation-tracker/current.md` | 本轮任务状态 | 活动计划、验证、下一步 | 判断真实完成范围 |

## 常用定位

- 从 `AGENTS.md` 的路由表选相关 skill；不默认读取全部 skills。
- 从架构文档查模块边界，从实施计划查对应验收条件。
- PyMOL、Mol* 和 ChimeraX 的本地路径与核查版本记录在 `docs/benchmark-grounded-method-research/rust-molecular-viewer/source-tracking.md`。

## 忽略与未索引

- 未复制参考项目源码。`axmol-io` 未支持 PDB/mmCIF 写出或完整 mmCIF category 集；当前公开 fixture 仅验证 1CRN 的已支持字段，scene selection 无空间索引、任意矩阵 transform、command/UI 或 active-altloc 语义。桌面三平台验收及多对象拾取属于后续路线。

## 刷新规则

- 刷新触发：源码入口、crate 路径、skill 路由或文档位置发生变化。
- 最近依据：四个 workspace 成员已通过测试。蛋白主链的 Metal 挤出与拾取见[GPU 表示计划](../benchmark-grounded-method-research/rust-molecular-viewer/gpu-representation-plan.md)。结构路径分派与配体记录见[文件格式扩展](../benchmark-grounded-method-research/rust-molecular-viewer/implementation-plan.md#file-format-expansion)，Metal 渲染、ID 读回和 GPU/CPU 桌面 PNG 见 [macOS Metal 视口基准](../benchmark-grounded-method-research/rust-molecular-viewer/implementation-plan.md#macos-metal-视口基准)。

## 最后更新时间

- 2026-12-04 17:51 +0800
