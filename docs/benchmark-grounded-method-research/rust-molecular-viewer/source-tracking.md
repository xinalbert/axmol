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
| P10 | 一手源码 | `layer3/PlugIOManager.cpp:192–285`，本地基础版本同上 | 2026-12-07 核对插件轨迹读取、原子数校验与新建 CoordSet | 逐帧复制坐标并使表示失效，连接保存在原对象。此处没有 PyMOL 帧率实测 |
| P11 | 一手源码 | `/Volumes/albert_xin/2026/soft/github/pymol-open-source`，提交 `580fce6523f51860661a26d502c1883d53c20535`；`layer1/Scene.cpp:2452–2498`、`layer1/SettingInfo.h:100,650` | 2026-12-08 核对播放调度及默认设置 | 正 `movie_fps` 为墙钟目标间隔，0 使用毫秒 `movie_delay`，负值 full-speed；初始值分别为 30 FPS 与 30 ms。源码还用上一帧微调修正轻微抖动。 |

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
- **输出与样本。** CLI 支持带注释的 mmCIF 与传统逐残基格式。核查的 1CRN 公开结果文件头为 DSSP 4.6.1、2026-04-21。读取 A 链的全部 46 行，按 STRUCTURE 列汇总并与仓库 PDB 的 HELIX/SHEET 区间对照。用 conda-forge 的 `mkdssp 4.6.1` 从仓库 1CRN 的主链坐标复算，按残基对齐的全部 46 个原码与公开输出吻合。 [命令说明](https://github.com/PDB-REDO/dssp/blob/v4.6.1/doc/mkdssp.md) · [1CRN 公开计算结果](https://pdb-redo.eu/dssp/db/pdb_00001crn/legacy) · [实施与验收](implementation-plan.md#dssp-assignment)
- **边界回归。** 2026-12-05 下载 1UBQ、1TTA 和 1FHA 坐标及 PDB-REDO 的 4.6.1 参考表。核查 `ResidueToDSSPLine` 的 3/4/5-turn、BP1/BP2 和桥标签列，将内部行号映射回作者链、编号和插入码。通过 1TTA A/B 链复现简写 `TER` 导致下一段首个残基丢失，写为 PDB 3.3 完整记录后通过复验。 [样本与摘要](../../../crates/axmol-analysis/tests/fixtures/dssp/README.md) · [传统格式源码](https://github.com/PDB-REDO/dssp/blob/v4.6.1/libdssp/src/dssp-io.cpp) · [PDB TER 定义](https://www.wwpdb.org/documentation/file-format-content/format33/sect9.html#TER)
- **内置 Rust 实现。** 以 v4.6.1 为参考，核对 Cα 9 Å 的候选范围、N–H 重建、氢键能量阈值及供体的两个受体、β bulge 合并、H/G/I 的覆盖顺序和 PPII 默认连续三残基。AXMol 沿用其构象选择和断链规则，断点首个残基不跨段重建供体，直接使用当前帧的双精度 Å 坐标。比较逐残基赋值、3/4/5-turn 标记和 β 桥的伙伴及方向。 [v4.6.1 计算规则](https://github.com/PDB-REDO/dssp/blob/v4.6.1/libdssp/src/dssp.cpp) · [v4.6.1 默认参数](https://github.com/PDB-REDO/dssp/blob/v4.6.1/src/mkdssp.cpp#L63-L69)

<a id="file-format-sources"></a>

## 8. 文件格式扩展依据

2026-12-04 按用户提供的结构、对接、MD 和序列格式清单核查当前 AXMol 导入入口和格式文档。来源覆盖首批输入与主要边界，未据此确认任何新增 reader 的兼容性。[格式扩展计划](implementation-plan.md#file-format-expansion)

- **PDB 归档。** wwPDB 说明 PDBx/mmCIF 是标准归档格式。RCSB 提供 gzip 包装的 PDBx/mmCIF 和 BinaryCIF，并自 2024-07-02 停止提供 MMTF 下载，作为优先 BCIF、保留 MMTF 存量兼容候选的依据。[wwPDB 格式说明](https://www.wwpdb.org/documentation/file-formats-and-the-pdb) · [RCSB 下载服务](https://www.rcsb.org/docs/programmatic-access/file-download-services) · [RCSB MMTF 公告](https://www.rcsb.org/news/feature/663129f765d8a8cacaf76f9f)
- **BinaryCIF 0.3.x。** 2026-12-06 核对 MessagePack 容器、反向解码顺序、缺失值掩码及数值和字符串编码。以 RCSB 1CRN 的文本和二进制下载进行字段对照。固定样本记录下载地址和校验和。 [BinaryCIF 格式规范](https://github.com/molstar/BinaryCIF/blob/master/encoding.md) · [RCSB 固定样本](../../../crates/axmol-io/tests/fixtures/rcsb/README.md)
- **配体和对接。** Open Babel 的文档涉及 V2000/V3000、SDF 属性、MOL 的立体标注、Sybyl MOL2 和 PDBQT 扭转树处理，可用于定位对照工具及各格式的测试点。[MDL MOL/SDF](https://openbabel.org/docs/FileFormats/MDL_MOL_format.html) · [Tripos MOL2](https://openbabel.org/docs/FileFormats/Sybyl_Mol2_format.html) · [PDBQT](https://openbabel.org/docs/FileFormats/AutoDock_PDBQT_format.html)
- **普通 XYZ。** 2026-12-05 核对 Open Babel 3.2.0 文档中的原子数、标题、元素符号、Å 坐标与多块输入。仓库回归覆盖异构记录、空标题、gzip、错误行定位和桌面会话回读。 [Open Babel 格式说明](https://openbabel.org/docs/FileFormats/XYZ_cartesian_coordinates_format.html)
- **FASTA 序列。** 2026-12-06 核对 NCBI 的定义行、折行、歧义符号和大小写约定。AXMol 的参考序列视图也保留 BLAST 帮助中列出的缺口和终止符。 [GenBank FASTA](https://www.ncbi.nlm.nih.gov/genbank/fastaformat/) · [BLAST FASTA 帮助](https://trace.ncbi.nlm.nih.gov/blast/blastcgihelp.shtml)
- **SMILES 分子图。** 2026-12-06 核对 OpenSMILES 1.0 的括号原子、键级、芳香环、点断开、方向键及逐行文件约定。运行时使用 chematic 1.2.13 解析和布局。用 RDKit 2026.09.3 校验吡咯、同位素标记乳酸钠和 2-丁烯样本的图字段及顺反关系。 [OpenSMILES 1.0](https://opensmiles.org/opensmiles.html) · [chematic](https://github.com/kent-tokyo/chematic) · [RDKit 文档](https://www.rdkit.org/docs/source/rdkit.Chem.rdmolfiles.html)
- **InChI 分子图。** 2026-12-06 核对 IUPAC 的 `GetStructFromINCHI` 和 chematic-inchi 1.2.13 的结构还原封装，运行使用其内置 IUPAC 1.07.5。RDKit 2026.09.3 核对乙醇、乙酸钠、同位素标记乙烷、两种 2-丁烯、丙氨酸对映体和固定氢层。 [IUPAC API 参考](https://github.com/IUPAC-InChI/InChI/blob/dev/INCHI-1-DOC/APIReference/InChI_API_Reference.md#restoring-structure-from-inchi-or-auxinfo) · [chematic-inchi 1.2.13 源码](https://docs.rs/crate/chematic-inchi/1.2.13/source/src/native/mod.rs)
- **CML 分子记录。** 2026-12-06 核对 CML 分子约定中的原子 ID、笛卡尔坐标、显式键、形式电荷和同位素。检查 Open Babel 3.1.1 源码中的 CML 数组和三维优先规则，使用 Open Babel 3.1.0 实际写出的紧凑数组及 RDKit 2026.09.3 的逐元素样本测试。 [CML 分子约定](https://www.xml-cml.org/convention/molecular) · [Open Babel 3.1.1 源码](https://github.com/openbabel/openbabel/blob/openbabel-3-1-1/src/formats/xml/cmlformat.cpp)
- **Maestro 完整连接表。** 2026-12-06 核对 Maestro 10.4 附录 A 的完整表、部分表和原子字段，核查 maeparser 1.3.0 的字段常量、缺失值及字符串处理。以 RDKit 2026.09.3 的实际输出验证记录、坐标和显式键。 [Maestro 10.4 手册附录 A](https://home.sandiego.edu/~jkua/KuaResearchGroup/OldManuals/mae2015-4_user_manual.pdf#page=435) · [maeparser 1.3.0 字段](https://sources.debian.org/src/schroedinger-maeparser/1.3.0-1/MaeConstants.hpp) · [参考样本](../../../crates/axmol-io/tests/fixtures/maestro/README.md)
- **带单位的坐标和 MD 输入。** APBS 文档列出 PQR 的电荷、半径和可选链字段。GROMACS 文档列出 GRO 坐标单位 nm、盒向量及可选速度，也区分 TOP/ITP、TPR 和 XTC/TRR 的内容。[APBS PQR 说明](https://apbs.readthedocs.io/en/latest/formats/pqr.html) · [GROMACS 文件格式](https://manual.gromacs.org/2026.4/reference-manual/file-formats.html)
- **GROMACS 拓扑与坐标绑定。** 2026-12-06 核对 GROMACS 2026.4 的 `[ molecules ]` 顺序、模板内一基原子编号、连接与非成键函数及 SETTLE 定义。`grompp -pp` 提供展开后的文本拓扑。 [拓扑文件格式](https://manual.gromacs.org/2026.4/reference-manual/topologies/topology-file-formats.html) · [分子定义](https://manual.gromacs.org/2026.4/reference-manual/topologies/molecule-definition.html) · [grompp](https://manual.gromacs.org/2026.4/onlinehelp/gmx-grompp.html)
- **GROMACS TPR 二进制布局。** 2026-12-06 核对 GROMACS v2025.2 的 TPX 文件头、分块序列化、模板与分子块以及 `IF_CHEMBOND` 的函数标记。`grompp` 生成的混合精度、双精度及三斜坐标样本用同版 `gmx dump -sys -nr` 回读和对照。 [TPX 源码](https://github.com/gromacs/gromacs/blob/v2025.2/src/gromacs/fileio/tpxio.cpp) · [相互作用函数定义](https://github.com/gromacs/gromacs/blob/v2025.2/src/gromacs/topology/ifunc.cpp) · [gmx dump](https://manual.gromacs.org/2025.2/onlinehelp/gmx-dump.html) · [测试样本](../../../crates/axmol-io/tests/fixtures/tpr/README.md)
- **小分子晶体 CIF。** 2026-12-06 核对 IUCr coreCIF 分数坐标、操作表达式和连接使用的 `n_pqr` 晶格平移编码。以 COD 9008678 岩盐中的 192 条操作核对全部 8 个晶胞位点，并用非正交样本核对 Å 坐标、特殊位置、占有率和连接。 [分数坐标](https://www.iucr.org/__data/iucr/cifdic_html/1/cif_core.dic/Iatom_site_fract_.html) · [对称操作](https://www.iucr.org/__data/iucr/cifdic_html/1/cif_core.dic/Ispace_group_symop_operation_xyz.html) · [连接的对称代码](https://www.iucr.org/__data/iucr/cifdic_html/1/cif_core.dic/Igeom_bond_site_symmetry_.html) · [样本来源](../../../crates/axmol-io/tests/fixtures/crystal/README.md)

2026-12-06 核对 AutoDock 4.2.6 附录 I 的 PDBQT 定宽电荷、原子类型和扭转树记录，并核对 APBS 文档的 PQR 空白分隔行、可选链、e 电荷和 Å 半径。Vina v1.2.7 的示例含重复原子名称，每个 pose 根据源行序和序号区分原子。APBS v3.4.1 的 `ion.pqr` 有与普通 PDB 相同的布局，加载依赖后缀或明确的文本格式。 [AutoDock 4.2.6 手册](https://autodock.scripps.edu/wp-content/uploads/sites/56/2021/10/AutoDock4.2.6_UserGuide.pdf#page=28) · [Vina v1.2.7 样本](https://github.com/ccsb-scripps/AutoDock-Vina/blob/v1.2.7/example/basic_docking/solution/1iep_ligand_vina_out.pdbqt) · [APBS PQR 说明](https://apbs.readthedocs.io/en/latest/formats/pqr.html) · [APBS v3.4.1 样本](https://github.com/Electrostatics/apbs/blob/v3.4.1/examples/born/ion.pqr)

<a id="pymol-gpu-representation-sources"></a>

## 9. PyMOL 表示与 GPU 实施依据

### Cartoon 参数核对

2026-12-07 按用户给出的样式参考核对 PyMOL 开源版 `580fce6523f51860661a26d502c1883d53c20535`。以下结论来自源码的参数声明与实际调用。AXMol 使用现有默认外观和各自的几何算法。

| 核对项 | 源码行为 |
| --- | --- |
| 手动 Cartoon 类型 | `cartoon_dict` 包含 `skip=-1` 到 `dash=8`，另有 `cylinder=9`。命令接受选区。 |
| α 螺旋 | Oval 默认半宽 1.35 Å、半厚 0.25 Å。自动类型优先采用圆柱模式，其次是 Fancy 的 Dumbbell，最后是 Oval。`cartoon_cylindrical_helices` 的 0、1、2 分别对应关闭、弯曲圆柱、直圆柱。`cartoon_helix_radius` 默认 2.25 Å。`cartoon_round_helices` 独立调整带状螺旋的方向向量。 |
| β 链 | 矩形截面的默认半宽 1.40 Å、半厚 0.40 Å。自动类型根据 `cartoon_fancy_sheets` 选择 Arrow 或 Rectangle，两者都使用矩形截面。`cartoon_flat_sheets` 独立平滑路径与方向，随后用 `cartoon_refine_tips` 修正两端切线。箭头放样使用纵向采样及矩形尺寸。 |
| Loop、Tube 与精度 | `cartoon_loop_cap` 默认 1（平端），`cartoon_tube_cap` 默认 2（圆端）。`cartoon_sampling` 控制纵向采样，`cartoon_*_quality` 控制截面离散。源码在值为 -1 时按坐标集的原子数选择精度。 |
| Putty | `cartoon_putty_quality` 在此提交为 -1。变换 0–8 由 `layer0/Base.h` 定义，实际半径变换位于 `ExtrudeComputePuttyScaleFactors`。 |
| Sticks | `stick_ball_ratio` 与棒半径相乘生成球半径。 |

[类型表](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/modules/pymol/viewing.py#L1527) · [参数默认值](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer1/SettingInfo.h#L175) · [自动类型选择](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer2/RepCartoon.cpp#L3144) · [平滑与方向](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer2/RepCartoon.cpp#L4249) · [精度选择](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer2/RepCartoon.cpp#L2482) · [棒球半径](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer2/RepCylBond.cpp#L783)

PyMOL 的直圆柱用螺旋两端的加权 Cα 中心和投影拟合轴线，2–4 个残基使用首尾 Cα。弯曲圆柱沿各采样点的法向向量将路径移向轴心，再平滑轴线。AXMol 用四残基滑动加权中心和已有样条生成弯曲轴线，将圆截面接入现有放样、loop 过渡和残基拾取。 [直圆柱](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer2/RepCartoon.cpp#L1841) · [弯曲圆柱](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer2/RepCartoon.cpp#L2348) · [轴线平滑](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer1/Extrude.cpp#L548)

### α 螺旋的带宽方向与曲线

- PyMOL 3.2.0a 的固定源码把局部轴线与主链切线的叉积作为截面定向输入，椭圆的长轴在构造标架时取另一方向。PyMOL 3.1.0 实测默认开启 `cartoon_round_helices`，椭圆半宽 1.35 Å、半厚 0.25 Å。 [截面定向](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer2/RepCartoon.cpp#L3649) · [椭圆截面](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer1/Extrude.cpp#L145)
- ChimeraX 的 Ribbon 使用自然三次样条，默认圆润的螺旋截面使用 12 边。Tube 模式独立拟合直圆柱或圆环面的一段，少于 13 个残基使用直圆柱。核查范围为截面参数、Ribbon 构造及 Tube 拟合。 [Ribbon 源码](https://github.com/RBVI/ChimeraX/blob/1d862c609de6a7de8779e75046783bd896e034f6/src/bundles/atomic/src/ribbon.py#L1760) · [Tube 拟合](https://github.com/RBVI/ChimeraX/blob/1d862c609de6a7de8779e75046783bd896e034f6/src/bundles/atomic/src/sse.py#L142)
- Mol* 6.0 开发版的蛋白质带状螺旋使用独立的样条切线系数，参数表中的截面默认值为 16 边，实际质量由渲染预设调节。Tube 模式使用计算出的螺旋中心。核查范围为 Polymer Trace 参数、曲线插值和螺旋中心计算。 [放样参数](https://github.com/molstar/molstar/blob/5ecef87055d2248b52ec850dfed248d492afef44/packages/graphics/src/repr/structure/visual/polymer-trace-mesh.ts#L41) · [样条系数](https://github.com/molstar/molstar/blob/5ecef87055d2248b52ec850dfed248d492afef44/packages/graphics/src/repr/structure/visual/util/polymer.ts#L39) · [螺旋中心](https://github.com/molstar/molstar/blob/5ecef87055d2248b52ec850dfed248d492afef44/packages/model/src/props/computed/helix-orientation/helix-orientation.ts)

### Sticks 与 Lines 键级参数核对

2026-12-07 只读核查同一提交的 `SettingInfo.h`、`RepCylBond.cpp` 和 `RepWireBond.cpp`。PyMOL 3.2.0a 的 `valence` 默认 1。Lines 用 `valence_size` 控制分子空间偏移，默认 0.06 Å。`valence_mode=0` 对称排布多重键。默认模式 1 对非末端普通多重键采用偏移线型，芳香键独立按相邻键定向，为附加线生成分段。

PyMOL 的 `stick_valence_scale` 默认 1.0。在 `stick_fixed_radius` 关闭时，它参与多重键圆柱的半径和位置计算。`stick_quality` 默认 8，控制网格化圆柱的边数。AXMol 以解析圆柱在 GPU 上直接求交，沿用自身的棒径与间距比例，将 `stick_valence_scale` 应用于这两项。Lines 默认采用 AXMol 屏幕间距。选择分子空间偏移后，模式 1 从五元和六元环拓扑定位环内侧，环外双键使用对称排布。 [PyMOL 设置](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer1/SettingInfo.h#L148) · [Lines 几何](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer2/RepWireBond.cpp#L92) · [Sticks 半径与间距](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer2/RepCylBond.cpp#L352) · [圆柱网格边数](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer2/RepCylBond.cpp#L1091)

### 表示几何参考

2026-12-04 核查用户指定的 `/Volumes/albert_xin/2026/soft/github/pymol-open-source`。HEAD 为 `580fce6523f51860661a26d502c1883d53c20535`，`layer0/Version.h` 为 3.2.0a，所读的表示与设置文件无未提交改动。与第 1 节的旧参考树比较，cartoon、ribbon、mesh、dots 和设置文件相同。新树的 `RepSurface.cpp` 在 CGO 和渲染入口补了空向量判断，以下源码行号以新树为准。

| 一手本地来源 | 核查范围 | 证据用途 |
| --- | --- | --- |
| `layer2/RepCartoon.cpp` | `RepCartoonGeneratePASS1`（2998）、`CartoonGenerateSample`（2159）、`CartoonExtrudeOval`（2383）、`CartoonExtrudeArrow`（2398）、`RepCartoonNew`（4103） | 主链分段、采样与截面挤出。CGO 的 VBO 转换入口可查 165、213 行 |
| `layer2/RepCartoon.cpp` | `GenerateRepCartoonDrawRings`（1928）、`CartoonExtrudePutty`（2307）、`RepCartoonComputePuttyValues`（3317） | 核酸碱基环和可变管径使用独立数据或标量 |
| `layer1/Extrude.cpp` | `ExtrudeComputePuttyScaleFactors`（2175） | 7c 对照。PyMOL 用原子 B 值和可配置变换缩放圆截面，包含线性相对变换和零范围处理。AXMol 固定使用当前帧所选 Cα 的 B-factor 及线性范围 |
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
| [Krone 等，2012，QuickSurf](https://tcbg.illinois.edu/Publications/Papers/paper.cgi?tbcode=KRON2012) | 作者机构论文摘要与 [VMD 1.9.3 手册](https://www.ks.uiuc.edu/Research/vmd/vmd-1.9.3/ug/node73.html) | 核查原子密度求和、原子半径比例、等值和网格间距。AXMol 采用上述参数模型，4σ 截断、归一化与原子归属按本项目规则实现 |
| [McGuire 与 Bavoil，2013](https://jcgt.org/published/0002/02/09/paper.pdf) | JCGT 原论文。搜索 `weighted blended order independent transparency` | 可核查论文及与排序合成的示例。HTML 入口无正文。作为透明近似路线候选 |
| [RCSB 1BNA](https://www.rcsb.org/structure/1BNA) | 归档结构条目 | 核查为 B-DNA 十二聚体，列为核酸阶段的候选样本 |
| Wiki 派生说明、论文聚合站和发布说明中的性能数字 | 同组检索返回的其余结果 | 作为定位线索。当前没有在同机同数据同画质条件下验证 PyMOL、EDTSurf、QuickSurf 与 AXMol 的性能排序 |

[GPU 实施计划](gpu-representation-plan.md) 按当前 wgpu 视口的资源复用、测试可观测性和科学定义安排顺序。

<a id="molstar-gpu-representation-sources"></a>

## 10. Mol* 的 cartoon、分子表面与 WebGPU 网格

2026-12-05 核对 Mol* 5.13.0 的 CPU Marching Cubes 法线插值和分子表面等值设置。Mol* 在网格边的两端作有限差分，再按交点位置插值法线。AXMol 将已有的场梯度插值复用于 VdW 和 SAS，结合自己的六四面体网格和 SES 场。 [Mol* 网格法线](https://github.com/molstar/molstar/blob/v5.13.0/src/mol-geo/util/marching-cubes/algorithm.ts#L172-L187) · [Mol* 分子表面](https://github.com/molstar/molstar/blob/v5.13.0/src/mol-repr/structure/visual/molecular-surface-mesh.ts#L40-L51)

2026-12-05 的核酸专项使用本地 Mol* `508f1e90a5adbe8c6c34c8c9d91d6b1e823bca15`，读取 `packages/graphics/src/repr/structure/visual/nucleotide-block-mesh.ts` 的 `createNucleotideBlockMesh` 碱基分支（99–150 行），核对 P/C4′ 主链示意、N9/N1 连接与基于坐标的底板方向。另查 ChimeraX `1d862c609de6a7de8779e75046783bd896e034f6` 的 `src/bundles/nucleotides/src/_data.py` 所列环原子和糖苷连接。AXMol 采用自己的分段、环平面和八边形截面规则。[RCSB 1BNA 验收数据](https://www.rcsb.org/structure/1BNA)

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

2026-12-05 核查 Mol* 提交 `508f1e90a5adbe8c6c34c8c9d91d6b1e823bca15` 中分子表面的 `processValues`，该入口可按颜色主题应用网格颜色平滑。AXMol 在三角形内插值顶点附属原子的颜色。 [Mol* 分子表面源码](https://github.com/molstar/molstar/blob/508f1e90a5adbe8c6c34c8c9d91d6b1e823bca15/packages/graphics/src/repr/structure/visual/molecular-surface-mesh.ts#L123-L136)

## 11. ChimeraX 的 ribbon、残基拾取与表面

2026-12-04 核查用户指定的 `/Volumes/albert_xin/2026/soft/github/ChimeraX`，提交为 `1d862c609de6a7de8779e75046783bd896e034f6`。这次核查聚焦相关函数的输入、输出和调用关系。

2026-12-05 核查同一提交的 `lighting`。AXMol 借鉴 ChimeraX 的主光与补光配置，为分子表面降低高光并提高暗面亮度。 [ChimeraX 灯光源码](https://github.com/RBVI/ChimeraX/blob/1d862c609de6a7de8779e75046783bd896e034f6/src/bundles/std_commands/src/lighting.py#L22-L64)

| 入口 | 核查范围 | 对 AXMol 的参考 |
| --- | --- | --- |
| `src/bundles/std_commands/src/cartoon.py`、`src/bundles/atomic/src/ribbon.py` | `cartoon`、`_ribbon_ranges`、`_ribbon_crosssections`、`Ribbon.__init__`、`RibbonsDrawing.first_intercept` | 残基显示掩码与原子主链显示可独立切换。区分二级结构段 ID、开头与末尾。三角面范围返回命中残基。 |
| `src/bundles/atomic/ribbon_cpp/spline.cpp`、`normals.cpp`、`xsection.cpp` | `spline_path`、`parallel_transport`、`RibbonXSection` 构造 | 样条上运输法向，并按段调整符号和扭转。箭头只在一部分截面间缩窄，降低 strand 末端扭曲。可作为 AXMol 发夹、边缘视角和短 β 链的形态对照。 |
| `src/bundles/surface/src/surfacecmds.py`、`src/bundles/atomic/src/molsurf.py` | `surface`、`calculate_surface_geometry`、`vertex_to_atom_map`、`_atom_triangle_mask` | 参与计算的 `enclose` 与控制显示的原子集合独立。SES、Gaussian 有各自生成入口。可通过顶点归属映射只更新三角面掩码。 |
| `src/bundles/surface/src/gridsurf.py`、`sasa.py` | `ses_surface_geometry`、`surface_area_of_spheres` | 膨胀球距离网格先生成 SAS，SAS 网格顶点再作为探针球心，通过第二次等值面提取近似 SES，随后过滤远离原子球的连通片。另有球并集面积参考，可用相同半径与探针核对 10a。 |

核查到的 ChimeraX 路径在 CPU 准备 ribbon 网格和表面。AXMol 的 10c 在 CPU 准备外部连通域与亚体素探针样本，在 GPU 计算有限欧氏距离并提取网格。两边对照时需对齐采样间距、原子集合、半径、探针和空腔策略。当前核查范围是源码与原论文，量化验收使用解析构型和 AXMol 的 CPU 参考搜索。 [专项计划](gpu-representation-plan.md#10c-数值结果) · [EDTSurf 原论文](https://journals.plos.org/plosone/article?id=10.1371/journal.pone.0008140)

<a id="molstar-exact-surface"></a>

### 2026-12-08 首次显示与轨迹表面

| 来源 | 类型 | 固定版本及阅读范围 | 状态与用途 |
| --- | --- | --- | --- |
| [PyMOL SurfaceJob](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer2/RepSurface.cpp#L4555) | 一手源码 | `580fce6` 的 `RepSurfaceNew`、`SurfaceJobRun` 和 `SolventDotNew` | 纳入。CPU 采样、空间邻域、构网格，按坐标状态创建表示并可复用已有结果。 |
| [ChimeraX 网格提取](https://github.com/RBVI/ChimeraX/blob/1d862c609de6a7de8779e75046783bd896e034f6/src/bundles/surface/src/gridsurf.py#L27) · [分链与线程](https://github.com/RBVI/ChimeraX/blob/1d862c609de6a7de8779e75046783bd896e034f6/src/bundles/surface/src/surfacecmds.py#L105) | 一手源码 | `1d862c6` 中的两次等值面提取及并行分链 | 纳入。确认 CPU SES 路径和显示选择与计算范围的分离。 |
| [Mol* 新版 Molecular Surface](https://github.com/molstar/molstar/blob/edf9a5668bf2d389672c724308119a24373072a6/.v6/changelogs/exact-molecular-surface.md) · [表示入口](https://github.com/molstar/molstar/blob/edf9a5668bf2d389672c724308119a24373072a6/packages/graphics/src/repr/structure/visual/molecular-surface-mesh.ts#L90) | 一手源码和开发记录 | `edf9a56` 中的 WebGPU、稀疏块、回退条件及项目方轨迹时延 | 纳入。开发记录报告 Chrome／RTX 4070 Ti 上约 10k 原子轨迹、0.5 Å、18 ms/帧。该测量与 AXMol 的 Metal 首次生成采用不同硬件、数据及算法。 |

<a id="tetrahedral-isosurface-sources"></a>

## 12. 六四面体等值面提取

2026-12-04 为了在 GPU 上一致处理共享立方体面的三角剖分，读取以下来源的原文相关章节。

| 来源 | 核查范围 | AXMol 用途 |
| --- | --- | --- |
| [Merry 与 Held，MLS reconstruction from noisy point sets](https://pubs.cs.uct.ac.za/id/eprint/737/1/mls-cpu-techrep.pdf)（University of Cape Town CS11-04-00，2011） | 第 3.5 节及图 3；固定立方网格分解成六个四面体，重用格点标量场。报告说明 marching tetrahedra 避免 marching cubes 的拓扑歧义，并指出三角形 soup 需要后处理合并顶点。 | 支持六四面体作为共享面一致的等值面提取方式，并提示三角形 soup 的连接性需要单独检查。AXMol 首版不做顶点焊接。 |
| [Carneiro、Silva 与 Kaufman，Tetra-Cubes](https://www.visgraf.impa.br/sibgrapi96/trabs/pdf/a26.pdf)（SIBGRAPI 1996） | 论文对比 tetrahedral cell 与 marching cubes，描述单元转换、四面体内部案例和相邻单元关联处理。 | 作为四面体分解处理立方网格的早期来源；该论文提出五四面体及棋盘交替方案，未据此声称 AXMol 实现与其规则相同。 |

AXMol 使用固定对角线的 Freudenthal 六四面体分解，对表面交点统一排序以确保相同格点边具有一致插值结果。对精确零值采样添加全局格点索引确定的微扰以回避退化交点。Metal 测试覆盖单球、相交双球、面积/体积收敛、闭合边和拾取。尚未测量性能开销或与 Marching Cubes 33 对比。

## PyMOL 原子标量着色

2026-12-05 核查用户提供的本地 PyMOL 源码提交 `580fce6523f51860661a26d502c1883d53c20535`。读取 `modules/pymol/viewing.py` 的 `spectrum` 接口，确认 B-factor、占有率和部分电荷可作为逐原子字段，并支持选区及自动或显式范围。AXMol 首版以自身的固定色阶、缺值和帧切换规则实现。验证采用 AXMol 的 PDB 双帧、MOL2 和 Metal 用例。 [PyMOL 固定提交](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/modules/pymol/viewing.py#L2065)

## OpenDX 规则网格

APBS 手册用于确认规则网格记录、Z 最快的标量顺序和 APBS 电势单位。另核查用户提供的 Mol* 提交 `508f1e90a5adbe8c6c34c8c9d91d6b1e823bca15` 中的 `packages/io/src/reader/dx/parser.ts`，范围为文本头、间距及样本读取。AXMol 使用独立的解析实现，支持正向轴对齐的单场子集，并检查解析平面、法线及显示归属。 [APBS 格式](https://apbs.readthedocs.io/en/latest/formats/opendx.html) · [APBS 电势单位](https://apbs.readthedocs.io/en/stable/using/input/new/read.html)

本地 PyMOL 提交 `580fce6523f51860661a26d502c1883d53c20535` 的 `testing/data/mapaligned.dx` 省略 gridconnections，AXMol 实测保留了其 2 × 2 × 2 尺寸、原点、非等距步长与标量值。相同目录的 `mapskewed.dx` 返回轴向诊断。

## PDB 与 MOL2 单帧写出

2026-12-05 核对 wwPDB 3.3 的 ATOM、HETATM 与 TER 固定列，以及 CONECT 的五位编号、每行四个目标和双向记录规则。MOL2 对照 Open Babel 3.2.0 的格式说明和仓库已有的输入适配器。MOL2 往返验收使用仓库稀疏 ID 样本，保留芳香、酰胺类型及显式部分电荷。 [wwPDB 坐标区](https://www.wwpdb.org/documentation/file-format-content/format33/sect9.html) · [wwPDB 连接区](https://www.wwpdb.org/documentation/file-format-content/format33/sect10.html) · [Open Babel MOL2](https://openbabel.org/docs/FileFormats/Sybyl_Mol2_format.html)

## mmCIF 与多帧写出

2026-12-05 核对 wwPDB 3.3 的 MODEL/ENDMDL、从 1 开始的模型编号与连续原子编号示例。核对 PDBx/mmCIF v5 的原子模型字段、`_struct_conn` 两端 label 身份、`pdbx_ptnr*_label_alt_id` 和键级字段。AXMol 以同一拓扑写出帧组，用 1CRN 和包含不同 author/label 身份、重排坐标和备用构象的样本往返验证。 [wwPDB 坐标区](https://www.wwpdb.org/documentation/file-format-content/format33/sect9.html) · [PDBx/mmCIF 模型号](https://mmcif.wwpdb.org/dictionaries/mmcif_pdbx_v50.dic/Items/_atom_site.pdbx_PDB_model_num.html) · [PDBx/mmCIF 连接类别](https://mmcif.wwpdb.org/dictionaries/mmcif_pdbx_v50.dic/Categories/struct_conn.html)

## SDF/MOL 写出

2026-12-05 核对 MDL 的《CTFile Formats》第 2、6、10 章，范围为 V2000 固定列、手性标志、原子 parity、键立体标记、电荷与同位素属性、SD 数据字段，以及 V3000 的 `COUNTS`、`CHG`、`MASS`、`CFG` 和续行。AXMol 以混合版本、多记录、显式零键和长原子行测试自身导入及写出的往返。 [MDL CTFile Formats](https://www.chem.ucl.ac.uk/cposs/computational/vconf_ctfile.pdf)

## XTC 解码与互操作样本

2026-12-05 核对 GROMACS 2026.4 的 XTC 帧字段、nm 到 Å 的换算，以及 magic `1995` 的短帧和压缩帧编码。压缩参考范围包括混合基数绝对坐标、独立分量位宽、差分序列及顺序恢复。 [格式手册](https://manual.gromacs.org/2026.4/reference-manual/file-formats.html#xtc) · [GROMACS v2026.4 XDR 源码](https://raw.githubusercontent.com/gromacs/gromacs/v2026.4/src/gromacs/fileio/libxdrf.cpp)

`water-trajectory.xtc` 由 MDTraj 1.11.1.post1 的 `XTCTrajectoryFile` 写出并独立回读。合成轨迹有四个三原子水分子，第一帧坐标来自 `water-topology.gro`，第二帧只将第 2 个原子的 x 坐标改为 0.2 nm，第三帧只将第 12 个原子的 x 坐标改为 25 000 nm。步号为 10、20、30，时间为 0、2.5、5 ps。第一帧为正交盒，第二帧为三斜盒，第三帧盒向量为零。MDTraj 写入和回读的坐标容差为 0.00051 nm。AXMol 的固定样本回归逐原子核对坐标和顺序，并独立核对盒长度、角度、时间和步号。 [MDTraj 版本](https://pypi.org/project/mdtraj/1.11.1.post1/) · [测试数据](../../../crates/axmol-io/tests/fixtures/water-topology.gro) · [XTC 回归](../../../crates/axmol-io/src/trajectory/xtc/tests.rs)

## TRR 坐标帧与互操作样本

2026-12-05 核对 GROMACS 2026.4 的 TRR 帧头、XDR 字符串长度、实数精度推断和载荷顺序。AXMol 逐帧识别单、双精度，校验各块声明尺寸和文件边界，并将坐标和盒长度从 nm 换算为 Å。测试覆盖按帧精度切换、跳过无坐标帧及损坏块定位。 [格式手册](https://manual.gromacs.org/2026.4/reference-manual/file-formats.html#trr) · [TRR 源码](https://github.com/gromacs/gromacs/blob/v2026.4/src/gromacs/fileio/trrio.cpp#L48-L188) · [XDR 字符串实现](https://github.com/gromacs/gromacs/blob/v2026.4/src/gromacs/fileio/gmxfio_xdr.cpp#L368-L408)

`water-trajectory.trr` 由 MDTraj 1.11.1.post1 的 `TRRTrajectoryFile` 写出并回读。使用 `water-topology.gro` 的 12 个原子，三帧依次把第 2 个原子的 x 设为 0.10、0.20、0.32 nm，步号为 10、20、30，时间为 0、2.5、5 ps。第一帧为 2 nm 立方盒，第二帧向量为 (2, 0, 0)、(0.5, 2, 0)、(0.25, 0.5, 2) nm，第三帧为全零盒。结果以 float32 精度完整回读。双精度和附加块使用构造帧覆盖。 [MDTraj 版本](https://pypi.org/project/mdtraj/1.11.1.post1/) · [TRR 样本](../../../crates/axmol-io/tests/fixtures/water-trajectory.trr) · [回归](../../../crates/axmol-io/src/trajectory/trr/tests.rs)

## DCD 坐标帧与互操作样本

2026-12-05 核对 VMD molfile 插件的 `read_dcdheader`、`read_charmm_extrablock`、`read_fixed_atoms` 和三轴坐标读取，并查阅 MDAnalysis 2.10.0 关于不同晶胞编码和时间单位的说明。AXMol 的读取范围是 32 位记录、float32 坐标和常见六值晶胞。大小端、变长记录、固定原子、晶胞角度及损坏记录由构造帧覆盖。 [VMD DCD 插件源码](https://www.ks.uiuc.edu/Research/vmd/plugins/doxygen/dcdplugin_8c-source.html) · [MDAnalysis 2.10.0 DCD 读取说明](https://docs.mdanalysis.org/2.10.0/documentation_pages/coordinates/DCD.html)

`water-trajectory.dcd` 由 MDTraj 1.11.1.post1 的 `DCDTrajectoryFile` 写出并回读。12 个原子的三帧坐标取自同目录 TRR 样本并从 nm 转为 Å。第 2 个原子的 x 坐标为 1.00、2.00 和 3.20 Å。第 1 和第 3 帧为 20 Å 和 30 Å 立方盒，第 2 帧的 b 长度为 √425 Å，γ 为 atan2(20, 5) 换算成的度数。独立回读的坐标、盒长和盒角绝对容差分别为 10⁻⁶ Å、10⁻⁵ Å 和 10⁻⁵°。样本 SHA-256 为 `93fe821b1ce5111fd016f4286364a4f3febcaaedbd5e050bc281c6ca56242dbe`。 [DCD 样本](../../../crates/axmol-io/tests/fixtures/water-trajectory.dcd) · [DCD 回归](../../../crates/axmol-io/src/trajectory/dcd/tests.rs)

## AMBER NetCDF 轨迹规范与互操作样本

2026-12-05 核对 AmberTools 手册第 6.11 节的 AMBER 1.0 轨迹约定、Unidata 的经典格式布局和 cpptraj 的文件头处理。读取范围为 CDF-1 和 CDF-2 的坐标轨迹，单位为 Å、ps 和度。NetCDF 默认浮点填充值和自定义 `_FillValue` 按缺失输入处理。 [AmberTools 手册](https://ics.uci.edu/~sources/amber/AmberTools.pdf#page=135) · [Unidata NetCDF 文件布局](https://docs.unidata.ucar.edu/nug/current/file_format_specifications.html) · [cpptraj NetcdfFile.cpp](https://raw.githubusercontent.com/Amber-MD/cpptraj/master/src/NetcdfFile.cpp)

两个样本的 12 个原子和三帧坐标来自同目录 TRR 样本，并从 nm 转为 Å。CDF-2 由 MDTraj 1.11.1.post1 和 SciPy 1.18.1 后端写出并回读。三帧时间为 0、2.5 和 5 ps，第一、第三帧为 20 和 30 Å 的立方盒，第二帧的 b 长度为 √425 Å，γ 为 atan2(20, 5) 对应的度数。坐标、盒长及盒角回读绝对容差分别为 10⁻⁶ Å、10⁻⁵ Å、10⁻⁵°。样本 SHA-256 为 `8131a26a919106baf04987c0329c8270f62ce057cdd575f9187912607fb31c4f`。 [CDF-2 样本](../../../crates/axmol-io/tests/fixtures/water-trajectory.nc)

CDF-1 由 SciPy 1.18.1 直接写出并回读。它以双精度存储相同坐标，带速度变量，无时间或晶胞。样本 SHA-256 为 `6aa5dc1a2603f3d2b87c6cdd5d35c579e406f0618355f1cf2c32b73532c723cc`。 [CDF-1 样本](../../../crates/axmol-io/tests/fixtures/water-trajectory-cdf1.nc) · [AMBER NetCDF 回归](../../../crates/axmol-io/src/trajectory/netcdf/tests.rs)

## AMBER ASCII 轨迹布局与互操作样本

2026-12-05 核对 cpptraj 手册 11.5.2、cpptraj 的 `Traj_AmberCoord.cpp` 和 MDTraj 的 `MDCRDTrajectoryFile`。首行标题后使用定宽坐标。cpptraj 支持三值盒长及六值显式晶胞，MDTraj 在三个盒长字段间添加空格。AXMol 以配套结构的原子数验证每帧坐标行布局，并在自动判定歧义时要求显式盒选项。 [cpptraj 手册](https://raw.githubusercontent.com/Amber-MD/cpptraj/master/doc/CpptrajManual.pdf#page=104) · [cpptraj 源码](https://raw.githubusercontent.com/Amber-MD/cpptraj/master/src/Traj_AmberCoord.cpp) · [MDTraj 源码](https://raw.githubusercontent.com/mdtraj/mdtraj/master/mdtraj/formats/mdcrd.py)

`water-trajectory.mdcrd` 由 MDTraj 1.11.1.post1 写出并回读。12 个原子的三帧坐标取自同目录 TRR 样本并从 nm 换算为 Å。独立回读的坐标绝对容差为 0.0005 Å。第 2 个原子的 x 坐标为 1.00、2.00 和 3.20 Å，三帧盒长依次为 (20, 20, 20)、(20, 21, 22) 和 (30, 30, 30) Å。样本 SHA-256 为 `f1893457e0df645b37427048aad40c1cfbd5a2d70e066d6ddd14a7acff0df2f4`。六值盒与无盒使用构造回归。 [轨迹样本](../../../crates/axmol-io/tests/fixtures/water-trajectory.mdcrd) · [解析回归](../../../crates/axmol-io/src/trajectory/mdcrd/tests.rs)

## mmCIF 组件键与共轭键显示

2026-12-07 核对 PDBx/mmCIF v5 的 `_chem_comp_bond` 字段，以及 PyMOL 固定提交 `580fce6523f51860661a26d502c1883d53c20535` 的 `CifMoleculeReader.cpp` 组件字典回退和 `RepCylBond.cpp` 键级绘制。输入文件 `/Users/albertxin/Downloads/P22234_7_425_6yb9.1.H.cif` 含 `_chem_comp`，不含 `_chem_comp_bond` 或 `_struct_conn`。其 OK8 组件每份 30 个重原子，与 RCSB CCD OK8 的原子名和元素对应；CCD 记录 5 条芳香键。将 CCD 键表临时追加到测试副本后，AXMol 成功读取 26,608 个原子和 248 条组件键，并以 Metal 导出 OK8 的 sticks 视口图。 [PDBx `_chem_comp_bond` 定义](https://mmcif.wwpdb.org/dictionaries/mmcif_pdbx_v50.dic/Categories/chem_comp_bond.html) · [RCSB CCD OK8](https://files.rcsb.org/ligands/download/OK8.cif) · [PyMOL CIF 组件字典](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer2/CifMoleculeReader.cpp#L401) · [PyMOL 键级 sticks](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer2/RepCylBond.cpp#L491)

AXMol 的文本 mmCIF 与 BinaryCIF adapter 读取组件键级，mmCIF 写出保留组件键表。Sticks 对已知双键和三键画平行细杆，并在五元或六元共轭环的内侧画短细线。合成结构的 CPU 几何和 Metal 像素回归覆盖这两种环。

后续按相同组件 ID 和 label 原子名支持本地 CCD 查找，结构文件内的显式连接和组件键表优先。将 `OK8.cif` 放入 `AXMOL_CCD_DIR` 后，未修改的原始 CIF 读出 248 条组件键，未配置时源拓扑读出 0 条键。选择一份含 30 个重原子的 OK8，在 macOS arm64 Metal 上以 960 × 720 像素出图，确认了五元环内侧虚线。 [本地 CCD 用法](../../user-guide/desktop-commands.md#使用本地-ccd-补齐组件键)

## PyMOL 浏览与编辑鼠标模式

2026-12-07 核查本地 PyMOL `580fce6523f51860661a26d502c1883d53c20535` 的三键浏览、编辑绑定和 Qt 修饰键映射。两个模式均以左键旋转、中键平移、右键沿视深缩放，Alt＋左键用于平移。PyMOL 在三键编辑模式绑定 Ctrl＋Shift＋左键用于原子移动，Qt 将 Control 和 Meta 映射到同一个内部 Ctrl 位。AXMol 于 2026-12-11 将编辑拖动调整为 Ctrl＋左键，macOS 也接受 ⌘。 [按键绑定](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/modules/pymol/controlling.py#L320) · [Qt 键位转换](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/modules/pmg_qt/keymapping.py#L44)

<a id="pymol-row-menus"></a>

## PyMOL 对象、组和选区的行菜单

2026-12-07 核查本地 PyMOL `580fce6523f51860661a26d502c1883d53c20535`。`Executive.cpp` 按行类型派发 A 动作，分子、组和选区共用 S/H/L/C 入口。A 包含取景和对象或选区管理。S/H 共用表示操作，H 另有隐藏全部、原子类别和未选中，valence 使用 `set_bond`。L 提供标签清除及残基、链、原子和属性字段，C 包含元素、链、二级结构、表示、色阶和固定颜色。核查范围为菜单分派及调用的命令。 [菜单派发](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer3/Executive.cpp#L15026) · [S/H](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/modules/pymol/menu.py#L145) · [A](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/modules/pymol/menu.py#L1160) · [L](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/modules/pymol/menu.py#L1546) · [C](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/modules/pymol/menu.py#L672)


### A 菜单的原子与选区删除

2026-12-07 在同一固定 PyMOL 提交核对 `all_action`、`mol_action`、`sele_action` 和 `hydrogens`。去水调用限定对象或选区的 `remove solvent`，删除全部选区遍历选区名称调用 `delete`，清空场景调用 `delete all`。AXMol 保留原子删除与选区定义删除的区别，并为对象、组、当前选区和全局入口提供相应命令。核查范围为菜单调用关系，未声称完全复刻 PyMOL 内部轨迹存储。 [全局 A 菜单](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/modules/pymol/menu.py#L1497) · [分子 A 菜单](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/modules/pymol/menu.py#L1248)

AXMol 的固定投影以删除前的零基原子槽为输入，按原顺序裁剪每一帧的 Å 坐标及逐原子属性，保留晶胞和时间；先解码原始索引帧，再投影到删减后的拓扑，重复删除组合到原始索引。XTC、TRR、DCD、NetCDF、MDCRD 的三帧水样本均与原始坐标逐项相等，源文件字节不变。这是保留原子映射的回归验证，不涉及轨迹插值或力场重参数化。链接 XTC 会话通过原始拓扑种子、文件 SHA-256 和映射重建，内嵌会话保存实际裁剪后的帧。PDBQT 扭转树不支持部分原子删除。 [科学回归](../../../crates/axmol-io/tests/trajectory_projection.rs) · [映射实现](../../../crates/axmol-io/src/trajectory/projection.rs) · [会话契约](session-format.md)

## PyMOL 设置命令

2026-12-07 核查 PyMOL 提交 `580fce6523f51860661a26d502c1883d53c20535`。Python 入口先查设置类型，再验证值并传递 selection 和 state。设置表为投影、光照和背景声明全局范围，为半径、颜色、透明度或线宽声明各自的最低支持层级。AXMol 采用同一参数表驱动设置、查询、重置、帮助及补全。视口参数照全局处理，对象参数延续默认活动对象的桌面语义，可指定组或当前全部对象。按帧、原子、键的参数覆盖仍需要各自的运行时支持。 [PyMOL 命令源码](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/modules/pymol/setting.py#L185) · [PyMOL 设置表](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer1/SettingInfo.h#L90)


## PyMOL 距离成键邻域搜索

2026-12-07 核查 PyMOL 提交 `580fce6523f51860661a26d502c1883d53c20535`。距离成键先基于最大搜索距离建空间索引，再为每个原子枚举局部邻域。AXMol 采用相同的搜索思路，以自己的半径、距离容差和构象规则筛选候选，保留原有的原子下标和价态处理顺序。 [PyMOL 距离推断源码](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer2/ObjectMolecule2.cpp#L3769)


## 轨迹坐标 smooth

2026-12-07 核查用户指定的 PyMOL 源码树，HEAD `580fce6523f51860661a26d502c1883d53c20535`（3.2.0a）；涉及文件无本地改动。`editing.py:274` 给出 selection/all、passes/1、window/5、first/1、last/0、ends/0、quiet/1、cutoff/-1、pbc/1。`Executive.cpp:6194` 使用上一轮坐标计算窗口平均并写回；偶数 window 使用前后各 window/2 的奇数采样数。ends=0 保留首尾，1 加权端点，2 保留半窗口，3 循环；cutoff 在跳跃两侧延续位置。缺失样本跳过。`ObjectMolecule3.cpp:83–252` 按成键分子中心展开周期边界，处理后按首个有效状态的平均中心包回。 [入口](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/modules/pymol/editing.py#L274) · [平均实现](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer3/Executive.cpp#L6194) · [PBC](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer2/ObjectMolecule3.cpp#L83)

实际对照使用本机 PyMOL 3.1.0 Open-Source（构建日期 2026-03-25）。51 组普通坐标覆盖 passes=1/2、window=3/4/5、ends=0/1/2/3、cutoff=-1/2 和正逆帧区间；16 组含 PBC 的三原子七帧用例覆盖正交／三斜晶胞、整组选区／部分选区和全部端点模式。将实际 `cmd.smooth` 输出作为[仓库数值样本](../../../crates/axmol-app/tests/fixtures/smooth/pymol-3.1-golden.txt)，测试容差分别为 1e-5 Å 和 2e-5 Å。AXMol 使用 f64 运算。多对象按各自范围和晶胞处理，区别于参考源码只对首个对象执行 PBC；不声称覆盖任意晶体对称操作、状态矩阵、任意缺帧布局或无限大轨迹。 [回归](../../../crates/axmol-app/src/smooth/tests.rs)

<a id="auto-secondary-structure"></a>

## 无文件注释时的自动二级结构赋值

2026-12-07 只读核查 PyMOL `580fce6523f51860661a26d502c1883d53c20535`（3.2.0a），所涉源码无本地改动。`auto_dss` 默认启用；对象加入时，对只有一个坐标状态的分子调用保留既有注释的自动赋值。`dss` 结合主链几何、氢键、连续螺旋和 β 配对规则。氢键候选通过空间索引枚举局部邻域，再计算 φ/ψ 和相邻残基模式；这说明它可以直接从坐标快速赋值，无需下载预测模型。缺少完整 N、Cα、C、O 的残基跳过。其帮助明确说明结果与标准 DSSP 可能不同，不把两者当作同一算法。 [默认设置](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer1/SettingInfo.h#L412) · [加载触发](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer3/Executive.cpp#L14880) · [dss 帮助](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/modules/pymol/editing.py#L1772) · [赋值与邻域搜索](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer3/Selector.cpp#L1597)

AXMol 已有内置 Rust DSSP：以双精度 Å 坐标和虚拟酰胺 H 计算主链氢键能，使用 −0.5 kcal/mol 阈值和 9 Å Cα 空间网格筛选，再识别螺旋、β 桥、β 链、turn、bend 和 PPII。既有 1CRN、1UBQ、1TTA、1FHA 的 546 个逐残基原码及 104 个 β 配对对照固定为 DSSP 4.6.1，本轮复跑通过。保留此算法，修复自动调度只处理活动对象、焦点变化丢弃有效结果的问题；所有可见对象按各自当前帧计算，活动对象优先，非活动隐藏对象延后。最多一个在途任务，每个来源只缓存最近一次结果；换帧、坐标修改、记录替换和删除按对象身份与不可变坐标快照拒收旧结果。会话重开重新派生，脚本及 PNG 等待所需对象完成。 [DSSP 4.6.1 算法来源](https://github.com/PDB-REDO/dssp/blob/v4.6.1/libdssp/src/dssp.cpp) · [已有科学对照](../../../crates/axmol-analysis/tests/fixtures/dssp/README.md) · [调度回归](../../../crates/axmol-app/src/bin/axmol-desktop-app/tasks/dssp_job/tests.rs)

计算耗时实测使用 Apple M4、macOS 15.7.7 arm64、Rust 1.99.0、Cargo Release 的 app `opt-level=2`。从仓库 PDB 样本删去 HELIX/SHEET，导入后先热身 3 次，再测量 21 次纯赋值调用；不含文件读取、线程调度、几何生成和出图时间。

| 样本 | 原子数 | 赋值残基数 | 中位耗时 | 最小–最大 |
| --- | --- | --- | --- | --- |
| 1CRN | 327 | 46 | 0.180 ms | 0.172–0.300 ms |
| 1TII | 5,684 | 712 | 1.981 ms | 1.499–3.086 ms |

复跑：`CARGO_INCREMENTAL=0 cargo test --locked --release -p axmol-analysis benchmark_unannotated_proteins -- --ignored --nocapture`。这是现有算法在两个样本上的实测，不是调度修改的算法加速比，也不外推到任意大体系或轨迹帧率。另用已安装的 PyMOL 3.1.0 实际加载相同无注释样本，确认自动产生 H/S/L：1CRN 为 20/6/20，1TII 为 231/211/270；不要求 AXMol 的 DSSP 原码与这些启发式标签一致。

Apple M4 Metal 的两项原生窗口回归通过：切换双帧后重新赋值并更新 PNG；双无注释蛋白在会话重开后各赋值 46 个残基，1000 × 800 cartoon PNG 与保存前逐像素一致。缺失主链、仅 Cα、断链和非周期坐标的适用限制沿用已有 DSSP 约定；本轮不增加 Cα 几何猜测或周期镜像赋值。 [桌面用法](../../user-guide/desktop-commands.md#按帧计算蛋白二级结构) · [原生窗口回归](../../../crates/axmol-app/tests/viewport_export.rs)


## 大轨迹 smooth 的有界存储

2026-12-07 只读核对 PyMOL `580fce6523f51860661a26d502c1883d53c20535` 的 `ExecutiveSmooth`：坐标缓冲按全部选中原子 × 状态 × 3 分配，`coord1` 复制 `coord0`，另有两份原子／状态标记。其 OpenMP 帧循环不改变整段坐标常驻的前提。326,525 × 1001 的一份 float32 XYZ 约 3.65 GiB；按源码类型估计，两份坐标与两份 int32 标记的临时空间约 9.74 GiB，不包含源对象及其他开销。这是静态计算，未运行该大样本的 PyMOL 性能测试。 [固定源码](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer3/Executive.cpp#L6194)

采用 [MDTraj iterload](https://mdtraj.readthedocs.io/en/latest/api/generated/mdtraj.iterload.html) 的分块读取思路，以及 [MDAnalysis 2.9.0](https://userguide.mdanalysis.org/2.9.0/reading_and_writing.html) 区分逐帧读取与显式 MemoryReader 的存储边界；未引入这两个工具为依赖。AXMol 仍执行已验过的 PyMOL 窗口平均，128 MiB 平滑缓存与既有索引读取缓存均独立于总帧数。PBC 展开和包回分别顺序遍历，平均轮次读旧文件写新文件，保留 f64 坐标、缺失状态、标量、晶胞和时间。67 组既有 PyMOL 对照现在同时核对流式路径与内存路径，逐帧结果完全相同。 [实现](../../../crates/axmol-app/src/smooth/streaming.rs) · [磁盘契约](../../../crates/axmol-io/src/coordinate_store.rs) · [参数](../../user-guide/desktop-commands.md#轨迹播放与-smooth)

真实大样本、耗时、RSS、输出大小及导出失败范围记录于[研究记录](../../project-implementation-tracker/research.md#2026-12-07-大轨迹-smooth-的内存与结果存储)。可复跑 `cargo build --locked --release -p axmol-app --example smooth_trajectory` 后，用 `/usr/bin/time -l target/release/examples/smooth_trajectory topology.gro trajectory.xtc` 测量。测试环境为 Apple M4、macOS 15.7.7 arm64、Rust 1.99.0，Cargo Release 的 app opt-level=2；临时目录在同一外置卷，通过 `AXMOL_SCRATCH_DIR` 指定。两次运行含其他测试／原生窗口的并发负载，不提供泛化帧率或加速结论。

## 视频编码后端（2026-12-08）

| 来源 | 类型 | 访问日期 | 状态 | 纳入原因与证据用途 |
| --- | --- | --- | --- | --- |
| [FFmpeg 命令和 rawvideo](https://ffmpeg.org/ffmpeg.html) · [格式文档](https://ffmpeg.org/ffmpeg-formats.html#rawvideo) · [许可说明](https://ffmpeg.org/legal.html) | 官方文档 | 2026-12-08 | 已读，7.1.1 独立实测 | 固定像素格式、尺寸、帧率和管道参数。分发需要按所选构建核对。 |
| [OxideAV 工作区与发行](https://github.com/OxideAV/oxideav-workspace/releases) · [项目主页](https://oxideav.github.io/) | 官方说明 | 2026-12-08 | 已查，发行清单未安装 | 确认项目及模块划分。主页的覆盖概述与 crate 发布文档粒度不同，选型以固定版本的源码及输出为准。 |
| [OxideAV H.264 0.2.0](https://docs.rs/oxideav-h264/0.2.0/oxideav_h264/h264_encoder/) · [OxideAV MP4 0.0.11 muxer](https://docs.rs/crate/oxideav-mp4/0.0.11/source/src/muxer.rs) | 已发布源码及 API | 2026-12-08 | 已构建并实测 | 核对 AVCC、`output_params`、1000 Hz 视频时间基和包时间戳截断。 |
| [Remade 固定提交 72c8284](https://github.com/Remade-With-Rust/remade_ffmpeg_rs/tree/72c82849850a78f4794c03a09dbc46a8f67739bc) | 官方源码与说明 | 2026-12-08 | 已构建 `rff-cli 0.4.39` 并实测 | 核对程序名、H.264/MP4 和 Y4M 输入。采用实际帧率结果，主页基准因设置和工作负载不同未用于排序。 |

实测条件、对照结果及待验证项见[视频方案](movie-plan.md#编码后端评估2026-12-08)。

## 2026-12-08 分子属性着色来源

访问日期为 2026-12-08。ChimeraX 固定提交为 `ce6f2b3fe31388d98a76a9a435da8a91a61179bb`。 [方法对照](property-color-research.md)

| 来源 | 类型 | 查询／路径 | 状态 | 证据用途 |
| --- | --- | --- | --- | --- |
| [BIOVIA Visualizer](https://www.3ds.com/products/biovia/discovery-studio/visualization) | 官方产品说明 | receptor-ligand interaction surfaces | 已读 | 公开功能范围 |
| [BIOVIA 疏水性操作](https://3dswym.3dexperience.3ds.com/question/biovia-drug-discovery-development/color-surface-by-hydrophobicity_0yBv4X0bTT6LX5y3O0H3zQ) | 官方社区操作 | Protein Hydrophobicity / Parent Color | 已读 | 简单残基尺度及继承关系，未给出尺度名 |
| [BIOVIA SASA](https://3dswym.3dexperience.3ds.com/post/biovia-drug-discovery-development/info-solvent-accessible-surface-area-calculation_-rX-U73qQs6mvM8no-qthw) | 官方社区操作 | Solvent Accessibility | 已读 | 整分子、残基和侧链输出，细节见本机 Theory |
| [BIOVIA 蛋白溶解度](https://www.3ds.com/fileadmin/PRODUCTS-SERVICES/BIOVIA/PDF/biovia-discovery-studio-protein-solubility.pdf) | 厂商白皮书 | CHARMM、蛋白电离 | 限定范围 | 属于特定商业协议，未用作 Visualizer Charge 算法证据 |
| [Discovery Studio 表面示例](https://pmc.ncbi.nlm.nih.gov/articles/PMC10951604/pdf/#page=6) | 原始应用论文 | Fig. 4 | 已读图例 | Edge / Face 和 Acidic / Basic 的输出含义 |
| [ChimeraX 源码](https://github.com/RBVI/ChimeraX/tree/ce6f2b3fe31388d98a76a9a435da8a91a61179bb/src/bundles) | 一手源码 | `mlp.py`、`mlp.cpp`、`coulombic/src/cmd.py`、`esp.cpp`、`measure_sasacmd.py`、`sasa.py`、`std_commands/src/color.py` | 已读相关函数 | 空间场公式和默认参数、SASA 球并集、属性聚合 |
| [ChimeraX 命令文档](https://www.rbvi.ucsf.edu/chimerax/docs/user/commands/color.html#byattribute) | 官方文档 | `color`、`mlp`、`coulombic`、`measure sasa` | 已读 UCSF 镜像 | 补齐字段作用范围、单位及参数说明 |
| [UCSF 露出残基示例](https://rbvi.github.io/chimerax-recipes/surface_residues/surface_residues.html) | 官方示例 | `measure sasa` / `defattr` / `mlp` | 已读 | 区分残基疏水值与空间亲脂势 |
| [Kyte–Doolittle 1982](https://doi.org/10.1016/0022-2836(82)90515-0) | 方法原始论文 | 表 2 | 已读 | 20 种标准氨基酸疏水尺度 |
| [RDKit Book](https://www.rdkit.org/docs/RDKit_Book.html#aromaticity) · [特征定义](https://github.com/rdkit/rdkit/blob/master/Docs/Book/data/MinimalFeatures.fdef) | 官方文档及源码 | Aromaticity、SMARTS、PosIonizable、NegIonizable | 已读 | 开源化学分类对照，未用来推断 BIOVIA 算法 |
| [PROPKA3](https://doi.org/10.1021/ct100578z) | 方法原始论文 | 蛋白环境相关 pKa | 核对题录和方法用途 | pH 相关质子化与官能团分类的区分 |
| [Shrake–Rupley 1973](https://doi.org/10.1016/0022-2836(73)90011-9) · [FreeSASA](https://pmc.ncbi.nlm.nih.gov/articles/PMC4776673/) | 原始论文与实现论文 | 溶剂可及面积、球点采样、数值对照 | 核对原论文题录与 FreeSASA 论文 | 数值基准与输入参数控制 |
