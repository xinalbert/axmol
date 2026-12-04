# 当前项目实施记录

## 当前目标

- 目标 ID：20261204-workspace-layout
- 目标：在目录名上区分 workspace 成员与包内源码。
- 交付物：`crates/` 目录、根 workspace 成员路径和当前文档。

## 项目边界

- 根目录：`<repo-root>`
- 当前范围：成员目录、Cargo 和工具引用、源码布局及项目规则。
- 不在本轮范围内：调整包边界或运行行为。

## 当前状态

- 阶段：已完成
- 开工判定：允许开工
- 是否需要联网：否
- 多 agent：未使用

## 活动计划

| Step | Status | Deliverable | Verification | Notes |
| --- | --- | --- | --- | --- |
| L1 | completed | workspace 成员及其引用迁入 crates/ | Cargo metadata、文档链接、测试和自检 | 各包使用标准 src/ |

## 已完成

- 已完成 workspace 与 `axmol-core`：稳定 identity、拓扑、坐标帧、缺失掩码、逐帧属性和周期盒；详情见月度变更记录。
- 已确认导入约束：解析器原始数据不进入 core 公共 API；多模型必须按身份匹配，缺失坐标使用 mask，文件不支持的语义必须给出可诊断结果。
- 已建立 `axmol-io`：格式无关 `ImportResult`、`ImportedStructure`、provenance 和稳定 diagnostic code；PDB reader 从文本或 `Read` 归一化为 core 类型。
- 已实现 PDB ATOM/HETATM、MODEL/ENDMDL、CRYST1、CONECT；模型按 atom/residue/chain/altloc identity 重排，不兼容模型拆成独立 structure；空/未知元素与不可解析连接保留 diagnostics。
- 已实现 mmCIF tokenizer、scalar item 和 loop schema；支持引用值与分号文本字段，loop 行列不完整和必需 `atom_site` 值报可诊断错误。
- 已实现 `_atom_site`、`_cell`、`_struct_conn` 归一化：保留 author/label 编号、插入码、altloc、source ID、元素、formal charge、occupancy、B-factor 和显式连接；同一 chemical identity 的 model 即使行序重排也共享 topology，identity 不同则拆分结构。
- 已确定首期 `axmol-select` 契约：`AtomSet` 绑定 topology identity/revision；`chain` 与 `resi` 默认使用 author 字段，label 编号使用显式谓词；空间与对象级选择必须等待场景/坐标上下文建立。
- 已确定场景选择契约：空间距离在实例的 scene coordinate 中计算；`around` 排除 source 成员，`within` 保留 subject 成员；命名选择默认冻结，PBC 必须由 caller 显式启用并验证 cell/instance 相容。
- 已建立 `axmol-app`：`Document` 持有对象、translation-only instance、scene revision 和 named selections；`SceneAtomSet` 始终保留 object/instance/atom identity，不将实例成员折叠为裸 atom key。
- 已实现 `within`、`around`、`byres`、`object`、`instance`、bare named reference 与 `MinimumImage` PBC。缺失坐标不参与；frozen named selection 在 scene revision 改变后报 stale，live query 检测命名引用环；PBC 只接受同一、未平移 instance 及相等 unit cell。
- 已固定公开 RCSB 1CRN PDB/mmCIF fixture 与来源 hash；`axmol-io` integration tests 验证 327 atoms、46 residues、unit cell、source metadata、coordinates 和 3 条 explicit disulfide connections。
- `crates/axmol-app/` 现在同时包含领域库和桌面二进制。库的 Document API 和桌面的运行参数均可继续使用。桌面的单分子显示与选择掩码仍在二进制目标内维护。

## 验证

- 已完成：迁移前后 5 个包及其 target、feature 一致，锁文件逐字相同。核对 135 个文件，Rust 源码内容一致。格式、38 项 workspace 测试、关闭默认 feature 的 4 项库测试、54 项桌面自检和文档链接通过。macOS 从新路径打开 PDB，选中 1 个 solvent 原子，写出 2400 × 1560 PNG。
- 未完成：严格 Clippy 在 Rust 1.99 上仍因 core 的 `fetch_update` 弃用告警停止。

## 风险与阻塞

- 桌面选择使用当前分子的逐原子掩码，领域库的选择保留对象、实例和拓扑身份。两个目标共享 Cargo 包，各自的选择语义仍独立。

## 下一步

- 按实施路线统一桌面与领域层的选择、命令和表示输入契约。

## 最后更新时间

- 2026-12-04 11:42 +0800
