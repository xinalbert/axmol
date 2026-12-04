# AXMol 架构评估来源记录

访问日期：2026-09-15。来源状态指本轮处理状态，非项目成熟度。

## 1. 本地 PyMOL 参考

根路径：`/Volumes/albert_xin/2026/soft/axsoft/ax_pymol/vendor/pymol-open-source`。

本地 HEAD：`46530027e68dcda561c2126c8e65be8e3102ccc5`。本轮读取工作树文件，未对整个参考工作树做 clean 状态验证，因此 HEAD 只标记其基础版本。本轮未修改参考项目，也未编译或运行 PyMOL。

| ID | 来源类型 | 查询/路径 | 状态 | 纳入原因与证据用途 |
| --- | --- | --- | --- | --- |
| P1 | 一手源码 | `layer2/ObjectMolecule.h:58` | 已读字段定义 | AtomInfo、Bond 与多个 CSet 分开；对象/帧边界 |
| P2 | 一手源码 | `layer2/CoordSet.h:42`，重点 `:102` | 已读结构和接口 | Coord、IdxToAtm、AtmToIdx、Rep 缓存、invalidateRep |
| P3 | 一手源码 | `layer1/Rep.h:48`、`:144` | 已读枚举和注释 | 表示类型、原子显示掩码、颜色/坐标/拓扑等失效分级 |
| P4 | 一手源码 | `layer1/Picking.h:32` | 已读类型 | Pickable、PickContext、Picking；对象/状态/元素身份 |
| P5 | 一手测试 | `testing/tests/api/cif.py:15` | 已读，未运行 | 不同 model 原子数、连接、组件键级和 assembly 的测试案例 |
| P6 | 一手源码 | `layer2/CifMoleculeReader.cpp:1086`、`:1343`、`:1873`、`:2025` | 读取相关符号/字段上下文，非全文审计 | auth/label 编号、插入码、altloc、struct_conn、组件键 |
| P7 | 一手源码与测试入口 | `modules/pymol/viewing.py:516`；`modules/pymol/selecting.py:49`；`layer3/Selector.h:42`；`layer3/Selector.cpp:430`、`:494`、`:594` | 已读 Python 选择入口、C++ 声明和操作符；测试路径已发现 | 命令和选择行为参考；未声称与 AXMol 设计的所有优先级相同 |
| P8 | 一手源码 | `layer2/RepSurface.cpp:3756`、`:3787`、`:5016` | 定向检索探针、溶剂点和裁剪相关实现 | 表面构造并非仅有网格提取；未复现算法或精度 |
| P9 | 一手源码目录 | `layer2/RepCartoon.cpp`、`layer2/RepCylBond.cpp`、`layer2/RepSphere.cpp` | 路径已确认，未详细审计 | 后续表示开发参考入口；不据此声称性能或具体算法验证 |

## 2. 远程一手来源

以下 URL 采用代码形式记录。内容通过 GitHub connector 获取；除注明外读取默认分支，不将开发分支内容当成稳定发布承诺。

| ID | 来源类型 | 查询/路径 | 访问日期 | 状态 | 纳入原因与证据用途 |
| --- | --- | --- | --- | --- | --- |
| E1 | 官方源码 | `https://github.com/emilk/egui/blob/main/crates/egui-wgpu/src/renderer.rs`，1-135 行 | 2026-09-15 | 已读 | CallbackTrait 的三个阶段、CommandBuffer 提交与 paint 所在 pass |
| E2 | 官方清单 | `https://github.com/emilk/egui/blob/main/crates/eframe/Cargo.toml` | 2026-09-15 | 已读 | wgpu 后端与 egui-wgpu/winit 接入；不用它推断当前稳定版本 |
| E3 | 原项目清单 | `https://github.com/Tyxop/Rust-mol-viewer/blob/master/Cargo.toml` | 2026-09-15 | 已读 | workspace 与依赖版本；参考，不直接照搬 |
| E4 | 原项目说明 | `https://github.com/Tyxop/Rust-mol-viewer/blob/master/README.md`，1-200 行 | 2026-09-15 | 已读 | 自述表示、SAS、轨迹与 GPU 功能；性能数字不作为已复现实验 |
| E5 | 原项目源码 | `https://github.com/Tyxop/Rust-mol-viewer/blob/master/crates/mol-render/src/benchmark.rs` | 2026-09-15 | 已读 | Instant timer 辅助和统计结构；不足以独立证明真实 GPU 完成时间 |
| E6 | 官方示例 | `https://github.com/slint-ui/slint/blob/master/examples/wgpu_texture/Cargo.toml`、同目录 `main.rs` | 2026-09-15 | 已读 | 官方 wgpu 示例存在，清单包含 unstable-wgpu-30；未编译或性能比较 |
| E7 | 原库说明 | `https://github.com/douweschulte/pdbtbx/blob/main/README.md`，1-120 行 | 2026-09-15 | 已读 | 纯 Rust PDB/mmCIF 候选及 README 列出的元数据/连接支持缺口 |
| E8 | 原项目入口 | `https://github.com/Tyxop/Rust-mol-viewer/blob/master/crates/pdb-parser/src/lib.rs` | 2026-09-15 | 已读 | 导出 PDB 与 DCD 读取入口；未见 CIF 入口，不证明所有分支都无 CIF |
| E9 | 原项目树 | `https://api.github.com/repos/Tyxop/Rust-mol-viewer/git/trees/master?recursive=1` | 2026-09-15 | 已检索，返回 truncated=false | 确认模块和 shader 文件存在；不以存在文件代替运行验证 |
| E10 | 官方示例目录 | `https://api.github.com/repos/slint-ui/slint/contents/examples` | 2026-09-15 | 已检索 | 定位实际路径 wgpu_texture |
| E11 | 原项目元数据 | `https://api.github.com/repos/Tyxop/Rust-mol-viewer` | 2026-09-15 | 已核实 | 默认分支 master；用于修正初次 raw main 路径 |
| F1 | RCSB PDB 数据库 | `https://www.rcsb.org/structure/1CRN`；PDB/mmCIF 下载 `https://files.rcsb.org/download/1CRN.pdb`、`https://files.rcsb.org/download/1CRN.cif` | 2026-09-16 | 已下载并固定 SHA-256 | `axmol-io` 的公开 PDB/mmCIF importer regression；只核对已支持的 atom metadata/coordinates、cell 和 explicit connections |

本轮的本地实施记录：Rust `1.97.1`；`eframe`/`egui`/`egui-wgpu` `0.36.2`；`wgpu` `30.0.1`。版本来自本机 Cargo registry metadata、`Cargo.lock` 和依赖树，不据此声称其他平台或未来版本行为相同。

本轮取得的文件 blob SHA：E1 `d5130d5c089737d43596ac032641293797942aaf`；E2 `2b03bb172a5064b9a32018c3073883c26de494ac`；E3 `4cecf0f1a655d8f211fcb619082a116b68715ae9`；E4 `4fd54ef139ae02d79cc9b2c22ad5ffba788c68a3`；E5 `5ebc43f59dbbb5e29c6db79325f315fd8425953f`；E6 清单 `d223e07edb08202449ffe807dc2387537615a866`；E7 `e084b36aa1a4730e1ff688752f137181393e3dd0`；E8 `c0bccb97ff2db8e66856afbaa3488b46b2f6941e`。这些是 blob ID，不是 commit ID。

## 3. 未取得有效内容或未纳入的检索

初次架构评估的 web 工具调用没有返回可用正文和引用条目，随后改用一手 GitHub 源码核实。以下是当时未取得有效内容的记录，不代表后续重查结果：

| 查询/地址 | 状态 | 未纳入原因 |
| --- | --- | --- |
| `https://docs.rs/egui-wgpu/latest/egui_wgpu/` | 多次打开无可用结果 | 用 E1 替代集成接口证据 |
| `https://github.com/Tyxop/Rust-mol-viewer`，web 打开 | 无可用结果 | 用 GitHub connector E3-E5/E8/E9/E11 替代 |
| `site.docs.rs egui_wgpu CallbackTrait`；`site:docs.rs/eframe latest wgpu RenderState` | 无可用搜索结果 | 不据此声称最新版本 |
| `site:github.com/Tyxop/Rust-mol-viewer` | 无可用搜索结果 | 后续已取得一手源码 |
| `site:docs.slint.dev wgpu integration`；`site:slint.dev wgpu underlay example wgpu 2026` | 无可用搜索结果 | 后续用 E6/E10 核实实际示例 |
| `https://docs.slint.dev/latest/docs/rust/slint/enum.RenderingState.html` | 无可用结果 | 不作为 API 证据 |
| `site:docs.rs iced widget shader wgpu` | 无可用搜索结果 | 不对 Iced 作确定能力排序 |
| `site:mmcif.wwpdb.org atom_site auth_asym_id label_asym_id` | 无可用搜索结果 | 本轮编号处理论据限定为本地 PyMOL 源码；标准级符合性待实施时补查 |
| `site:docs.rs pdbtbx mmcif` | 无可用搜索结果 | 用 E7 替代能力声明 |
| `site:bevy.org examples shader advanced custom render phase` | 无可用搜索结果 | 不作 Bevy 能力否定或量化比较 |
| `site:gemmi.readthedocs.io molecular structure connectivity mmcif` | 无可用搜索结果 | Gemmi 未纳入已评估候选 |
| `site:ccsb.scripps.edu msms solvent excluded surface` | 无可用搜索结果 | 不宣称已验证 SES 参考算法或库 |
| raw GitHub `Tyxop/Rust-mol-viewer/main/README.md` 和 `main/Cargo.toml` | 404 | 分支错误，E11 核实后已改用 master |
| raw GitHub `emilk/egui/master/crates/egui-wgpu/src/renderer.rs` | 超时 | 用 E1 替代 |
| raw GitHub `emilk/egui/master/crates/eframe/Cargo.toml` | 成功 | 与 E2 重复，按 E2 记录 |
| GitHub `slint-ui/slint/contents/examples/wgpu` | 404 | 实际示例为 wgpu_texture |
| 用户给定 `https://docs.rs/bevy_egui/latest/bevy_egui/` | 未进一步核实 | 未作为本轮能力比较或稳定性结论的依据 |

## 4. 证据缺口与结论等级

- 推荐 egui/wgpu：有集成接口的一手证据，选型优先级是本项目工程判断。
- eframe 优先原型：有宿主和 callback 接入证据，完整分子多 pass、readback、DPI 的可靠性需 M0 验证。
- Slint 不适用或 Bevy 不能控制底层渲染：未找到可靠来源支持，不采用这类绝对结论。
- Rust Mol Viewer 的完整 CIF 支持：本轮尚未确认；不能把用户引用中的描述直接当作已实现能力。
- 百万原子实时或固定倍数提速：未找到可靠来源支持跨实现、同场景可比结论；需要自己的测量。
- PyMOL 兼容：本轮只做结构与部分语义阅读，没有运行差分测试。
- 工期与性能预算：均为建议值，不是来源给出的实验结果。

## 5. 项目规范建立时的文献补充

访问日期：2026-09-15。此次 web 检索成功；新增文献的实施用途见 [references.md](references.md)，不改写上方初次检索历史。

| ID | 类型与来源 | 查询/路径 | 状态 | 纳入原因与证据用途 |
| --- | --- | --- | --- | --- |
| R1 | 出版方原论文题录/摘要 | `https://onlinelibrary.wiley.com/doi/10.1002/bip.360221211`；查询 Kabsch Sander 1983 dictionary protein secondary structure 360221211 | 题录与摘要已核查，非全文阅读 | 二级结构赋值阅读入口，不作为实现验证 |
| R2 | 原论文题录/摘要，PubMed | `https://pubmed.ncbi.nlm.nih.gov/6879170/`；查询 Connolly 1983 solvent accessible surfaces proteins nucleic acids 6879170 | 题录与摘要已核查 | 分子表面解析方法的阅读入口 |
| R3 | 原论文 PDF，大学托管 | `https://www.cs.columbia.edu/~cxz/teaching/E6998_f16/lorenson-and-cline-1987.pdf`；查询 Lorensen Cline Marching cubes 1987 37422 | PDF 文本已取得，核查题录/摘要/算法入口 | 等值面提取方法；未完成实现验证 |
| X1 | 出版方 | `https://dl.acm.org/doi/10.1145/37401.37422` | 403 | 不用受阻页面确认 DOI 版本，采用 R3 原论文 |
| X2 | 出版方 | `https://www.science.org/doi/10.1126/science.6879170` | 403 | 采用 R2 题录与摘要，不声称读过全文 |

三组查询同时返回 bishtref、PubRank、Wikidata、ScienceOpen、Metascience Observatory、个人引文站、Wikipedia、论文/学位论文中的转引，以及其他表面/二级结构研究。除上述 R1-R3 外均未作为本次文献条目或实施证据纳入，原因是已有更直接来源或超出三篇基础方法的索引范围；未进一步打开。

本次新增来源用于建立阅读与验证任务，不调整已规划的算法选型。M0 的最小视口原型已按本机锁定版本实现并完成启动烟测；完整 M0 验收、M1-M5 及性能基准仍未完成。

<a id="file-format-sources"></a>

## 8. 文件格式扩展依据

2026-12-04 按用户提供的结构、对接、MD 和序列格式清单核查当前 AXMol 导入入口和格式文档。来源覆盖首批输入与主要边界，未据此确认任何新增 reader 的兼容性。[格式扩展计划](implementation-plan.md#file-format-expansion)

- **PDB 归档。** wwPDB 说明 PDBx/mmCIF 是标准归档格式。RCSB 提供 gzip 包装的 PDBx/mmCIF 和 BinaryCIF，并自 2024-07-02 停止提供 MMTF 下载，作为优先 BCIF、保留 MMTF 存量兼容候选的依据。[wwPDB 格式说明](https://www.wwpdb.org/documentation/file-formats-and-the-pdb) · [RCSB 下载服务](https://www.rcsb.org/docs/programmatic-access/file-download-services) · [RCSB MMTF 公告](https://www.rcsb.org/news/feature/663129f765d8a8cacaf76f9f)
- **配体和对接。** Open Babel 的文档涉及 V2000/V3000、SDF 属性、MOL 的立体标注、Sybyl MOL2 和 PDBQT 扭转树处理，可用于定位对照工具及各格式的测试点。[MDL MOL/SDF](https://openbabel.org/docs/FileFormats/MDL_MOL_format.html) · [Tripos MOL2](https://openbabel.org/docs/FileFormats/Sybyl_Mol2_format.html) · [PDBQT](https://openbabel.org/docs/FileFormats/AutoDock_PDBQT_format.html)
- **带单位的坐标和 MD 输入。** APBS 文档列出 PQR 的电荷、半径和可选链字段。GROMACS 文档列出 GRO 坐标单位 nm、盒向量及可选速度，也区分 TOP/ITP、TPR 和 XTC/TRR 的内容。[APBS PQR 说明](https://apbs.readthedocs.io/en/latest/formats/pqr.html) · [GROMACS 文件格式](https://manual.gromacs.org/2026.4/reference-manual/file-formats.html)
- **小分子晶体 CIF。** IUCr coreCIF 字典中分数坐标以及晶体对称性字段是独立解析和验证的依据。[分数坐标定义](https://www.iucr.org/__data/iucr/cifdic_html/1/cif_core.dic/Iatom_site_fract_.html) · [对称位置定义](https://www.iucr.org/__data/iucr/cifdic_html/1/cif_core.dic/Igeom_bond_site_symmetry_.html)

<a id="session-format-sources"></a>

## 会话文件与跨查看器场景标准

2026-12-04 核查下列一手来源。用途与 AXMol 的拟采用方案见[会话文件规格](session-format.md#标准与互操作)。

| 来源 | 来源类型及定位 | 核查结果与证据用途 |
| --- | --- | --- |
| [RFC 8259](https://www.rfc-editor.org/rfc/rfc8259)、[RFC 1952](https://www.rfc-editor.org/rfc/rfc1952)、[JSON Schema Draft 2020-12](https://json-schema.org/draft/2020-12/) | IETF RFC 和 JSON Schema 官方规格 | 纳入。用于 UTF-8 JSON、数值互操作范围、gzip 成员及校验和、磁盘数据结构验证。 |
| [MolViewSpec 文档](https://molstar.org/mol-view-spec-docs/) 与 [论文](https://doi.org/10.1093/nar/gkaf370) | 官方文档的文件格式与视图树说明、同行评审论文 | 纳入。文档定义 `.mvsj` 和带顶层 `index.mvsj` 的 `.mvsx` ZIP。作为跨查看器视图交换候选。 |
| [Mol* 查看器文档](https://molstar.org/viewer-docs/common-actions/) 与 [Mol* 会话文件格式](https://molstar.org/me-docs/fileformat/) | 官方查看器说明和文件格式文档 | 纳入。用于核对快照与包含资源的会话归档。 |
| [PyMOL `exporting.py`](https://github.com/schrodinger/pymol-open-source/blob/46530027e68dcda561c2126c8e65be8e3102ccc5/modules/pymol/exporting.py#L261) | 用户指定的本地 PyMOL 工作树，提交 `46530027e68dcda561c2126c8e65be8e3102ccc5` 的 `_session_convert_legacy` 与 `get_session` | 纳入。用于核对旧版写出选项及原生会话转换入口。 |
| [ChimeraX 1.14 会话 API](https://chimerax.readthedocs.io/en/latest/modules/core/session.html) | 项目开发文档的 `SESSION_SUFFIX`、`snapshot_methods` | 纳入。确认 `.cxs` 和对象快照接口，用于参考应用状态的保存与恢复边界。跨版恢复范围待核查。 |
