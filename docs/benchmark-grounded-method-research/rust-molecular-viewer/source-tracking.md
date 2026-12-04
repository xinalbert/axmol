# AXMol 架构评估来源记录

访问日期：2026-09-15。来源状态指本轮处理状态，非项目成熟度。

## 1. 本地 PyMOL 参考

初始评估根路径：`/Volumes/albert_xin/2026/soft/axsoft/ax_pymol/vendor/pymol-open-source`。后续表示工作以用户指定的新工作树为准，路径和版本见[第 9 节](#pymol-gpu-representation-sources)。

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

<a id="pymol-display-sources"></a>

## 6. PyMOL 线框与蛋白 cartoon 源码核查

2026-12-04 读取第 1 节的本地 PyMOL 工作树。版本来自 `layer0/Version.h`（3.2.0a），HEAD 为 `46530027e68dcda561c2126c8e65be8e3102ccc5`。以下路径均相对于该工作树。核查覆盖常规表示路径，测试文件用于定位已有用例。本次未运行 PyMOL 或做图像、性能对测。[AXMol 差距统计与任务](implementation-plan.md#pymol-display)

| 核查对象 | 文件、行号或符号 | 用于判断的行为 |
| --- | --- | --- |
| 表示与选择 | `layer1/Rep.h:116`、`modules/pymol/constants.py:155`、`layer3/Executive.cpp:13865`、`layer2/CoordSet.cpp:1293` | 原子表示掩码含 12 项。选择控制表示掩码，各状态的 CoordSet 独立更新 lines、cartoon 等表示。 |
| 成键 | `layer2/ObjectMolecule2.cpp` 的 `is_distance_bonded`、`ObjectMoleculeConnect`，`layer2/CifMoleculeReader.cpp:359` | 距离补键使用空间邻域枚举，排除互不相容的 altloc。mmCIF 有组件键字典读取路径。 |
| 线框 | `layer2/RepWireBond.cpp` 的 `RepLine`、`RepWireBondNew`、`RepValence`、`RepAromatic` | 端点颜色与各端可见性、半键、多重键/芳香键、端点与键拾取身份。另有 `line_stick_helper` 及 cartoon 侧链过滤。 |
| 二级结构输入 | `layer2/ObjectMolecule2.cpp:2060`、`layer2/CifMoleculeReader.cpp:1547`、`modules/pymol/editing.py:1638`、`layer3/Selector.cpp:1597` | PDB HELIX/SHEET、mmCIF 结构区间与 dss 计算是独立来源。PyMOL 自述 dss 结果可与 DSSP 在过渡区有差异。 |
| 主链与几何 | `layer2/RepCartoon.cpp` 的 `RepCartoonGeneratePASS1`（altloc、Cα、间隙、ssType、N/C/O 朝向）、`RepCartoonNew`、`CartoonGenerateSample`、`CartoonExtrudeOval`、`CartoonExtrudeArrow` | 主链/trace 分段、截面类型、路径采样、法向修正和挤出。核酸另有主链与环处理。 |
| 拾取与视觉用例 | `layer2/RepCartoon.cpp:245`、`testing/tests/api/viewing.py:396`、`testing/tests/api/editing.py:233` | cartoon 绘制和 picking 使用表示数据。测试含按残基切换 cartoon 样式、参考图及 dss 入口。 |
| 项目外围能力 | `modules/pymol/importing.py` 的 `load`、`load_traj`，`exporting.py` 的 `save`，`querying.py` 的 `distance`、`angle`、`dihedral`，`layer3/Executive.cpp:5525` | 对照桌面文件格式、帧、测量与会话，范围限于实施计划列出的入口。 |

<a id="dssp-rules"></a>

## 7. DSSP v4.6.1 二级结构赋值

2026-12-04 核查 PDB-REDO/dssp 的 v4.6.1 标签。经典方法见 Kabsch 与 Sander（1983）。该版源码使用 BSD-2-Clause；移植上游代码时，按许可证在源码或二进制随附材料中保留版权、条件和免责声明。[原始论文](https://doi.org/10.1002/bip.360221211) · [版本许可证](https://github.com/PDB-REDO/dssp/blob/v4.6.1/LICENSE)

- **输入与氢键。** 残基完整性检查要求 N、Cα、C、O。对适用供体，程序由前一残基的羰基方向估算 H。供体 N–H 与受体 C=O 的四个原子间距用于计算能量，单位为 kcal/mol。供体保留的两个最佳受体中，能量严格小于 −0.5 的配对通过氢键判定。脯氨酸不作为主链酰胺氢供体。[主链完整性与 H 构造](https://github.com/PDB-REDO/dssp/blob/v4.6.1/libdssp/src/dssp.cpp#L368-L403) · [能量与受体筛选](https://github.com/PDB-REDO/dssp/blob/v4.6.1/libdssp/src/dssp.cpp#L726-L827)
- **α 螺旋。** 残基 i 的 C=O 接受 i+4 的 N–H 可形成一个 4-turn。若 i 和 i+1 连续作为 4-turn 起点，源码将 i+1 至 i+4 赋为 H，连续命中可延长螺旋。3₁₀ 和 π 螺旋使用跨度 3 和 5，并有各自的覆盖条件。[螺旋赋值](https://github.com/PDB-REDO/dssp/blob/v4.6.1/libdssp/src/dssp.cpp#L1133-L1208)
- **β 折叠。** 两个候选残基及其各自前后邻居形成两个局部三肽窗口。上游检查四种双氢键模式，分别对应平行、反平行 β 桥。孤立桥标 B，相邻桥可组成 ladder，并进一步归并至 sheet。E 表示参与延伸 β 链段的残基。[桥配对](https://github.com/PDB-REDO/dssp/blob/v4.6.1/libdssp/src/dssp.cpp#L836-L858) · [梯形配对与赋值](https://github.com/PDB-REDO/dssp/blob/v4.6.1/libdssp/src/dssp.cpp#L872-L1107)
- **输出与样本。** CLI 支持带注释的 mmCIF 与传统逐残基格式。核查的 1CRN 公开结果文件头为 DSSP 4.6.1、2026-04-21。读取 A 链的全部 46 行，按 STRUCTURE 列汇总并与仓库 PDB 的 HELIX/SHEET 区间对照。尚未对仓库样本运行本地 mkdssp。[命令说明](https://github.com/PDB-REDO/dssp/blob/v4.6.1/doc/mkdssp.md) · [1CRN 公开计算结果](https://pdb-redo.eu/dssp/db/pdb_00001crn/legacy) · [实施与验收](implementation-plan.md#dssp-assignment)

<a id="file-format-sources"></a>

## 8. 文件格式扩展依据

2026-12-04 按用户提供的结构、对接、MD 和序列格式清单核查当前 AXMol 导入入口和格式文档。来源覆盖首批输入与主要边界，未据此确认任何新增 reader 的兼容性。[格式扩展计划](implementation-plan.md#file-format-expansion)

- **PDB 归档。** wwPDB 说明 PDBx/mmCIF 是标准归档格式。RCSB 提供 gzip 包装的 PDBx/mmCIF 和 BinaryCIF，并自 2024-07-02 停止提供 MMTF 下载，作为优先 BCIF、保留 MMTF 存量兼容候选的依据。[wwPDB 格式说明](https://www.wwpdb.org/documentation/file-formats-and-the-pdb) · [RCSB 下载服务](https://www.rcsb.org/docs/programmatic-access/file-download-services) · [RCSB MMTF 公告](https://www.rcsb.org/news/feature/663129f765d8a8cacaf76f9f)
- **配体和对接。** Open Babel 的文档涉及 V2000/V3000、SDF 属性、MOL 的立体标注、Sybyl MOL2 和 PDBQT 扭转树处理，可用于定位对照工具及各格式的测试点。[MDL MOL/SDF](https://openbabel.org/docs/FileFormats/MDL_MOL_format.html) · [Tripos MOL2](https://openbabel.org/docs/FileFormats/Sybyl_Mol2_format.html) · [PDBQT](https://openbabel.org/docs/FileFormats/AutoDock_PDBQT_format.html)
- **带单位的坐标和 MD 输入。** APBS 文档列出 PQR 的电荷、半径和可选链字段。GROMACS 文档列出 GRO 坐标单位 nm、盒向量及可选速度，也区分 TOP/ITP、TPR 和 XTC/TRR 的内容。[APBS PQR 说明](https://apbs.readthedocs.io/en/latest/formats/pqr.html) · [GROMACS 文件格式](https://manual.gromacs.org/2026.4/reference-manual/file-formats.html)
- **小分子晶体 CIF。** IUCr coreCIF 字典中分数坐标以及晶体对称性字段是独立解析和验证的依据。[分数坐标定义](https://www.iucr.org/__data/iucr/cifdic_html/1/cif_core.dic/Iatom_site_fract_.html) · [对称位置定义](https://www.iucr.org/__data/iucr/cifdic_html/1/cif_core.dic/Igeom_bond_site_symmetry_.html)

<a id="pymol-gpu-representation-sources"></a>

## 9. PyMOL 表示与 GPU 实施依据

2026-12-04 核查用户指定的 `/Volumes/albert_xin/2026/soft/github/pymol-open-source`。HEAD 为 `580fce6523f51860661a26d502c1883d53c20535`，`layer0/Version.h` 为 3.2.0a，所读的表示与设置文件无未提交改动。与第 1 节的旧参考树比较，cartoon、ribbon、mesh、dots 和设置文件相同。新树的 `RepSurface.cpp` 在 CGO 和渲染入口补了空向量判断，以下源码行号以新树为准。

| 一手本地来源 | 核查范围 | 证据用途 |
| --- | --- | --- |
| `layer2/RepCartoon.cpp` | `RepCartoonGeneratePASS1`（2998）、`CartoonGenerateSample`（2159）、`CartoonExtrudeOval`（2383）、`CartoonExtrudeArrow`（2398）、`RepCartoonNew`（4103） | 主链分段、采样与截面挤出。CGO 的 VBO 转换入口可查 165、213 行 |
| `layer2/RepCartoon.cpp` | `GenerateRepCartoonDrawRings`（1928）、`CartoonExtrudePutty`（2307）、`RepCartoonComputePuttyValues`（3317） | 核酸碱基环和可变管径使用独立数据或标量 |
| `layer2/RepSurface.cpp` | `SurfaceJobRun`（3793）、采样与探针分支（3837–3875）、清理与三角化（3985–4051）、`RepSurfaceNew`（4357）、`SolventDotNew`（5027） | 默认 SES 有探针及再入相关分支，表面受原子模式与空腔设置影响。点集三角化是 PyMOL 的实现路径 |
| `layer2/RepRibbon.cpp`、`RepMesh.cpp`、`RepDot.cpp` | 分别核对 184、236、451、597 行，713、1060 行，以及 247、288 行附近 | 区分路径轨迹、等值网格线和球面采样点 |
| `layer1/SettingInfo.h` | `solvent_radius`（88）、`surface_quality`（122）、`mesh_solvent`（290）、`dot_solvent`（291）、`surface_solvent`（433） | 默认探针 1.4 Å、默认 SES，分别核查 mesh 与 dots 的模式开关 |

本地视觉对照使用 `pymol -cq` 和已安装的 PyMOL 3.1.0。加载 [1CRN PDB](../../../crates/axmol-io/tests/fixtures/rcsb/1crn.pdb)，SHA-256 为 `42199a30a0701864a2a5cc76cd7f35cc544cd0e65fbcf63e03c166543249b811`。沿用文件的二级结构。对同一对象执行 `orient`、`turn y, 30`、`zoom crambin, 3`，螺旋用 salmon，β 链用 marine，其余用 slate。依次清除显示形态并输出 cartoon、ribbon、SES、SAS、mesh、dots，每张 560×400，使用 `png ..., ray=1`。SES/SAS 使用相同的 1.4 Å 探针，通过 `surface_solvent` 切换。全部六张已目视检查。该实验的计时范围与 AXMol 的 GPU 视口不同。

| 网络来源 | 类型与检索方式 | 2026-12-04 核查状态与用途 |
| --- | --- | --- |
| [PyMOL Wiki Surface solvent](https://pymolwiki.org/Surface_solvent) | 项目文档。搜索 `PyMOL surface_solvent solvent excluded accessible` | 已读参数语义，和本地默认设置交叉核验。Surface、Dots、Mesh 和模式说明作为定位线索，具体渲染行为采用上表源码 |
| [Yuksel、Schaefer、Keyser，2011](https://www.cemyuksel.com/research/catmullrom_param/) | 原作者与论文摘要。搜索 `centripetal Catmull-Rom` | 题录与段内性质已核对。用于控制主链采样候选的局部行为 |
| [Wang 等，2008](https://hub.hku.hk/handle/10722/152386) | 作者机构题录与摘要。搜索 `computation of rotation minimizing frames double reflection` | 核查低旋转标架用途。未针对 AXMol 实现或复算 |
| [Lewiner 等，2003](https://thomas.lewiner.org/pub/marching_cubes_jgt.html) | 作者论文入口。搜索 `Marching Cubes topological guarantees MC33` | 摘要说明普通查表的裂缝与拓扑歧义。DOI 页不可读，采用作者入口。用于选取解歧策略 |
| [Xu 与 Zhang，2009，EDTSurf](https://journals.plos.org/plosone/article?id=10.1371/journal.pone.0008140) | 原论文。搜索 `EDTSurf Euclidean distance transform molecular surface` | 核查 VdW/SAS/SES 定义、EDT 流程和 MSMS 对照入口。PMC 被验证页拦截。用 PLOS 正文作为依据 |
| [Krone 等，2012，QuickSurf](https://tcbg.illinois.edu/Publications/Papers/paper.cgi?tbcode=KRON2012) | 作者机构论文摘要与 [VMD 手册](https://www.ks.uiuc.edu/Research/vmd/current/ug/node73.html)。搜索 `GPU QuickSurf Gaussian density marching cubes` | 核查邻域、密度场及 GPU 等值面流程。DOI 入口不可读。此例用于计算组织，场定义为 Gaussian density |
| [McGuire 与 Bavoil，2013](https://jcgt.org/published/0002/02/09/paper.pdf) | JCGT 原论文。搜索 `weighted blended order independent transparency` | 可核查论文及与排序合成的示例。HTML 入口无正文。作为透明近似路线候选 |
| [RCSB 1BNA](https://www.rcsb.org/structure/1BNA) | 归档结构条目 | 核查为 B-DNA 十二聚体，列为核酸阶段的候选样本 |
| Wiki 派生说明、论文聚合站和发布说明中的性能数字 | 同组检索返回的其余结果 | 作为定位线索。当前没有在同机同数据同画质条件下验证 PyMOL、EDTSurf、QuickSurf 与 AXMol 的性能排序 |

[GPU 实施计划](gpu-representation-plan.md) 按当前 wgpu 视口的资源复用、测试可观测性和科学定义安排顺序。

<a id="molstar-gpu-representation-sources"></a>

## 10. Mol* 的 cartoon、分子表面与 WebGPU 网格

2026-12-04 核查用户指定的 `/Volumes/albert_xin/2026/soft/github/molstar`。HEAD 为 `5ecef87055d2248b52ec850dfed248d492afef44`，`git describe` 为 `v5.13.0-359-g5ecef8705`。源码工作树干净，根 `LICENSE` 为 MIT。以下路径相对于 Mol* 根目录。核查范围是表示、计算、状态与透明合成入口，证据来自静态读码和已有测试定义。

| 来源 | 核查范围 | 用途 |
| --- | --- | --- |
| `packages/graphics/src/repr/structure/representation/cartoon.ts`、`visual/polymer-trace-mesh.ts` | `CartoonVisuals`、`createCartoonParams`、`createPolymerTraceMesh`、`setUpdateState` | 区分主链、缺口、核酸等 visual。记录 CPU 网格、截面、端帽、β 箭头和拾取 group |
| `packages/graphics/src/repr/structure/visual/util/polymer/` 的 `trace-iterator.ts`、`curve-segment.ts` | `PolymerTraceIterator`、`interpolateCurveSegment`、`interpolateNormals` | 主链拓扑与采样控制数据分层。校准链端、二级结构切换与法向连续性 |
| `packages/model/src/props/computed/secondary-structure.ts`、`packages/graphics/src/repr/structure/units-visual.ts` | 二级结构的 model/DSSP/auto 分支、`setUnitsUpdateState`、`updateUnitsValues` | 科学属性有独立来源。变换、几何、颜色和尺寸有各自更新标志 |
| `packages/graphics/src/repr/structure/visual/molecular-surface-mesh.ts`、`visual/util/molecular-surface.ts`、`packages/core/src/math/geometry/molecular-surface.ts` | `computeUnitMolecularSurface`、`computeStructureMolecularSurface`、`calcMolecularSurface` 的 `projectPoints`、`projectTorii`，随后可选 floodfill 和 CPU Marching Cubes | CPU 分子表面参考。网格场、原子归属场和对象范围独立保存，探针圆采样密度影响结果 |
| `packages/graphics/src/repr/structure/visual/gaussian-surface-mesh.ts`、`packages/graphics/src/gl/compute/gaussian-density.ts` | `getPropsGpuFallbackReason`、`unsuitableForCompute`、`createComputeGaussianSurface`、`computeGaussianDensity` | 核查 3D 密度纹理、设备限额与 GPU 路径。父结构纳入和已开启 floodfill 的组合进入 CPU 路径 |
| `packages/graphics/src/gl/compute/marching-cubes/` 的 `compute.ts`、`chunks.ts` | `getShared` 三角形表、`computeChunkedIsosurface` 的 count/allocate/emit、`drawIndirect` 与异步读回 | GPU 提取及显存不足处理。复用缓冲和让绘制早于计数读回的做法可参考。AXMol 的拓扑验收仍用专项计划中的解歧条件 |
| `packages/graphics/src/geo/geometry/texture-mesh/` 的 `compute-isosurface.ts`、`_test/compute-isosurface.test.ts` | `computeTextureMeshIsosurface` 的现期提取判定、容量恢复及异步总数更新。已读间接绘制、过期结果、扩容和空表面用例 | 用于设计 AXMol 的资源生命周期及回归。未执行 Mol* 测试 |
| `packages/graphics/src/canvas3d/passes/` 的 `wboit.ts` 和 `dpoit.ts` | 两条 GPU 透明路径各自的能力判断、附件与合成阶段 | 参考设备特性检查、透明附件和显存预算 |

同日查询了 Mol* 官方 [v6 架构文档](https://molstar.org/docs/v6/)、[表示选择文档](https://molstar.org/viewer-docs/faqs-scenarios/) 及 [Mol* Viewer 论文](https://doi.org/10.1093/nar/gkab314)。文档用于核对分包与两种表面在产品中的命名，论文用于背景。具体 WebGPU 和 CPU 路径以本地提交源码为准。其余教程和发布页的性能数字未用于 AXMol 的排序。当前未编译 Mol* 或在 AXMol 机器做同条件性能对测。 [GPU 实施计划](gpu-representation-plan.md#mol-源码参考)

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

<a id="chimerax-representation-sources"></a>

## 11. ChimeraX 的 ribbon、残基拾取与表面

2026-12-04 核查用户指定的 `/Volumes/albert_xin/2026/soft/github/ChimeraX`，提交为 `1d862c609de6a7de8779e75046783bd896e034f6`。这次核查聚焦相关函数的输入、输出和调用关系。

| 入口 | 核查范围 | 对 AXMol 的参考 |
| --- | --- | --- |
| `src/bundles/std_commands/src/cartoon.py`、`src/bundles/atomic/src/ribbon.py` | `cartoon`、`_ribbon_ranges`、`_ribbon_crosssections`、`Ribbon.__init__`、`RibbonsDrawing.first_intercept` | 残基显示掩码与原子主链显示可独立切换。区分二级结构段 ID、开头与末尾。三角面范围返回命中残基。 |
| `src/bundles/atomic/ribbon_cpp/spline.cpp`、`normals.cpp`、`xsection.cpp` | `spline_path`、`parallel_transport`、`RibbonXSection` 构造 | 样条上运输法向，并按段调整符号和扭转。箭头只在一部分截面间缩窄，降低 strand 末端扭曲。可作为 AXMol 发夹、边缘视角和短 β 链的形态对照。 |
| `src/bundles/surface/src/surfacecmds.py`、`src/bundles/atomic/src/molsurf.py` | `surface`、`calculate_surface_geometry`、`vertex_to_atom_map`、`_atom_triangle_mask` | 参与计算的 `enclose` 与控制显示的原子集合独立。SES、Gaussian 有各自生成入口。可通过顶点归属映射只更新三角面掩码。 |
| `src/bundles/surface/src/gridsurf.py`、`sasa.py` | `ses_surface_geometry`、`surface_area_of_spheres` | 膨胀球距离网格先生成 SAS，SAS 网格顶点再作为探针球心，通过第二次等值面提取近似 SES，随后过滤远离原子球的连通片。另有球并集面积参考，可用相同半径与探针核对 10a。 |

核查到的 ChimeraX 路径在 CPU 准备 ribbon 网格和表面。AXMol 的 10c 在 CPU 准备外部连通域与亚体素探针样本，在 GPU 计算有限欧氏距离并提取网格。两边对照时需对齐采样间距、原子集合、半径、探针和空腔策略。当前核查范围是源码与原论文，量化验收使用解析构型和 AXMol 的 CPU 参考搜索。 [专项计划](gpu-representation-plan.md#10c-数值结果) · [EDTSurf 原论文](https://journals.plos.org/plosone/article?id=10.1371/journal.pone.0008140)

<a id="tetrahedral-isosurface-sources"></a>

## 12. 六四面体等值面提取

2026-12-04 为了在 GPU 上一致处理共享立方体面的三角剖分，读取以下来源的原文相关章节。

| 来源 | 核查范围 | AXMol 用途 |
| --- | --- | --- |
| [Merry 与 Held，MLS reconstruction from noisy point sets](https://pubs.cs.uct.ac.za/id/eprint/737/1/mls-cpu-techrep.pdf)（University of Cape Town CS11-04-00，2011） | 第 3.5 节及图 3；固定立方网格分解成六个四面体，重用格点标量场。报告说明 marching tetrahedra 避免 marching cubes 的拓扑歧义，并指出三角形 soup 需要后处理合并顶点。 | 支持六四面体作为共享面一致的等值面提取方式，并提示三角形 soup 的连接性需要单独检查。AXMol 首版不做顶点焊接。 |
| [Carneiro、Silva 与 Kaufman，Tetra-Cubes](https://www.visgraf.impa.br/sibgrapi96/trabs/pdf/a26.pdf)（SIBGRAPI 1996） | 论文对比 tetrahedral cell 与 marching cubes，描述单元转换、四面体内部案例和相邻单元关联处理。 | 作为四面体分解处理立方网格的早期来源；该论文提出五四面体及棋盘交替方案，未据此声称 AXMol 实现与其规则相同。 |

AXMol 使用固定对角线的 Freudenthal 六四面体分解，对表面交点统一排序以确保相同格点边具有一致插值结果。对精确零值采样添加全局格点索引确定的微扰以回避退化交点。Metal 测试覆盖单球、相交双球、面积/体积收敛、闭合边和拾取。尚未测量性能开销或与 Marching Cubes 33 对比。
