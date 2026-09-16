# 当前项目实施记录

## 当前目标

- 目标 ID：20260916-selection-foundation
- 目标：实施 `axmol-select` 的静态拓扑选择基础链路。
- 交付物：带 topology identity/revision 的 `AtomSet`、选择 AST、递归下降 parser、静态结构谓词 evaluator、领域回归测试和进度记录。

## 项目边界

- 根目录：`<repo-root>`
- 当前范围：`AtomSet` 位图与 topology compatibility、`all`/`none`、`chain`、`resi`、`label_resi`、`name`、`element`、括号、`not`/`and`/`or` 的 AST、parser 和静态 topology evaluator；author 编号是 `chain`/`resi` 默认语义。
- 不在本轮范围内：命名选择、对象/实例 scope、`within`/`around`/`byres`、坐标帧/PBC/空间索引、altloc 活动策略、化学分类、命令/UI、wgpu、文件格式写出、修改 PyMOL、发布与提交。

## 当前状态

- 阶段：已完成
- 开工判定：本轮交付完成
- 是否需要联网：否
- 多 agent：未使用

## 活动计划

| Step | Status | Deliverable | Verification | Notes |
| --- | --- | --- | --- | --- |
| S1 | completed | `AtomSet`、AST 与 topology compatibility | `axmol-select` 单元测试 | 只依赖 `axmol-core` |
| S2 | completed | 结构谓词 parser 与 evaluator | precedence、auth/label 与 membership tests | 无坐标语义 |
| S3 | completed | workspace 与文档同步 | workspace test/lint/Rustdoc、地图、月度记录 | 已明确未支持语法 |

## 已完成

- 已完成 workspace 与 `axmol-core`：稳定 identity、拓扑、坐标帧、缺失掩码、逐帧属性和周期盒；详情见月度变更记录。
- 已确认导入约束：解析器原始数据不进入 core 公共 API；多模型必须按身份匹配，缺失坐标使用 mask，文件不支持的语义必须给出可诊断结果。
- 已建立 `axmol-io`：格式无关 `ImportResult`、`ImportedStructure`、provenance 和稳定 diagnostic code；PDB reader 从文本或 `Read` 归一化为 core 类型。
- 已实现 PDB ATOM/HETATM、MODEL/ENDMDL、CRYST1、CONECT；模型按 atom/residue/chain/altloc identity 重排，不兼容模型拆成独立 structure；空/未知元素与不可解析连接保留 diagnostics。
- 已实现 mmCIF tokenizer、scalar item 和 loop schema；支持引用值与分号文本字段，loop 行列不完整和必需 `atom_site` 值报可诊断错误。
- 已实现 `_atom_site`、`_cell`、`_struct_conn` 归一化：保留 author/label 编号、插入码、altloc、source ID、元素、formal charge、occupancy、B-factor 和显式连接；同一 chemical identity 的 model 即使行序重排也共享 topology，identity 不同则拆分结构。
- 已确定首期 `axmol-select` 契约：`AtomSet` 绑定 topology identity/revision；`chain` 与 `resi` 默认使用 author 字段，label 编号使用显式谓词；空间与对象级选择必须等待场景/坐标上下文建立。

## 验证

- 已完成：读取项目规则、项目地图、架构选择契约与分子数据 skill；实现 `AtomSet`、parser/evaluator 和元素符号 API；执行 `cargo fmt --all -- --check`、`cargo test --workspace`（25 passed）、`cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo doc --workspace --no-deps`。
- 未完成：公开结构 fixture、完整 mmCIF category、空间/对象/命名选择，以及 M0 的窗口宿主、picking 和渲染验证。

## 风险与阻塞

- 无本轮阻塞。静态 selection 不接受坐标、对象或命名引用，避免在缺少 frame/scene/document revision 时产生错误的缓存与失效语义。

## 下一步

- 补充带来源摘要的公开 PDB/mmCIF fixture；再按 M0 建立窗口宿主、离屏 viewport 与 picking 原型，并为后续空间 selection 提供 scene/frame revision。

## 最后更新时间

- 2026-09-16 09:04 +0800
