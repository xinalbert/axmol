# 当前项目实施记录

## 当前目标

- 目标 ID：20260916-mmcif-import
- 目标：实施 `axmol-io` 的 mmCIF 导入与归一化基础链路。
- 交付物：CIF tokenizer/loop 读取、`atom_site`/`cell`/`struct_conn` adapter、领域回归测试和进度记录。

## 项目边界

- 根目录：`<repo-root>`
- 当前范围：mmCIF tokenizer、loop、`_atom_site`、`_cell`、`_struct_conn`；保留 auth/label 编号、插入码、altloc、occupancy、B-factor、source ID、元素、formal charge 和显式连接；按化学身份而非行序匹配模型。
- 不在本轮范围内：PDB 写出、mmCIF 写出、`chem_comp_bond`、二级结构/assembly/ANISOU、分数坐标、几何推断成键、化学分类、选择器、命令/UI、wgpu、修改 PyMOL、发布与提交。

## 当前状态

- 阶段：已完成
- 开工判定：本轮交付完成
- 是否需要联网：否
- 多 agent：未使用

## 活动计划

| Step | Status | Deliverable | Verification | Notes |
| --- | --- | --- | --- | --- |
| M1 | completed | CIF tokenizer、data item 和 loop schema | 语法与 loop 回归测试 | 未引入第三方 parser |
| M2 | completed | `atom_site`/`cell`/`struct_conn` 归一化 | identity、模型重排与连接测试 | 只依赖 `axmol-core` |
| M3 | completed | workspace 与文档同步 | workspace test/lint/Rustdoc、地图、月度记录 | 已明示未支持字段 |

## 已完成

- 已完成 workspace 与 `axmol-core`：稳定 identity、拓扑、坐标帧、缺失掩码、逐帧属性和周期盒；详情见月度变更记录。
- 已确认导入约束：解析器原始数据不进入 core 公共 API；多模型必须按身份匹配，缺失坐标使用 mask，文件不支持的语义必须给出可诊断结果。
- 已建立 `axmol-io`：格式无关 `ImportResult`、`ImportedStructure`、provenance 和稳定 diagnostic code；PDB reader 从文本或 `Read` 归一化为 core 类型。
- 已实现 PDB ATOM/HETATM、MODEL/ENDMDL、CRYST1、CONECT；模型按 atom/residue/chain/altloc identity 重排，不兼容模型拆成独立 structure；空/未知元素与不可解析连接保留 diagnostics。
- 已实现 mmCIF tokenizer、scalar item 和 loop schema；支持引用值与分号文本字段，loop 行列不完整和必需 `atom_site` 值报可诊断错误。
- 已实现 `_atom_site`、`_cell`、`_struct_conn` 归一化：保留 author/label 编号、插入码、altloc、source ID、元素、formal charge、occupancy、B-factor 和显式连接；同一 chemical identity 的 model 即使行序重排也共享 topology，identity 不同则拆分结构。

## 验证

- 已完成：读取项目规则与分子数据 skill；实现并测试 tokenizer、`atom_site`、`cell`、`struct_conn`、model identity 和 diagnostic；执行 `cargo fmt --all -- --check`、`cargo test --workspace`（20 passed）、`cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo doc --workspace --no-deps`。
- 未完成：公开结构 fixture、`chem_comp_bond`、二级结构/assembly、fractional coordinate、mmCIF 写出，以及 M0 的窗口宿主、picking 和渲染验证。

## 风险与阻塞

- 无本轮阻塞。adapter 将 `.` 与 `?` 都作为缺失值，支持引用值和 loop 行列对应；尚未支持的 category 不进入 core，也不能被误报为已兼容的 PDB 语义。

## 下一步

- 建立带来源摘要的公开 PDB/mmCIF fixture，并以此决定是否扩展其它 CIF category；然后进入 M0 窗口宿主、离屏 viewport 与 picking 原型。

## 最后更新时间

- 2026-09-16 08:41 +0800
