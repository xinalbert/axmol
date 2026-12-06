## 2026-12-04 GPU 等值面提取策略

- 检索问题：GPU 10a 如何稳定处理相邻立方网格的等值面共享边界。
- 检索原因：原计划采用 Marching Cubes 33。实现时需要核实该路径是否适合当前单次 compute、原子归属和固定输出容量的设计。
- 来源列表：[Merry 与 Held 2011 技术报告，第 3.5 节](https://pubs.cs.uct.ac.za/id/eprint/737/1/mls-cpu-techrep.pdf#page=6)；[Carneiro、Silva 与 Kaufman，Tetra-Cubes，SIBGRAPI 1996](https://www.visgraf.impa.br/sibgrapi96/trabs/pdf/a26.pdf)。同时检查本地 Mol* 固定提交中的 Marching Cubes 33 GPU 实现和容量管理，未执行 Mol* 测试。
- 关键结论：立方单元独立分类可能对共享面产生不一致三角连接。把立方单元按一致的六四面体方案拆分可在共享面使用一致对角线，减少该类拓扑歧义；代价是三角形数增加。AXMol 采用固定 Freudenthal 分解、全局格点边端排序、原子归属映射和整网格容量失败。
- 对实施计划的影响：首版 10a 的网格提取从 Marching Cubes 33 改为六四面体。数值准确度和闭合边在 Metal 适配器上实测，性能开销保留为后续基准问题。
- 未解决问题：大分子上的提取帧时、显存占用和结构简化策略尚未测量；未与 Marching Cubes 33 做同机速度对比。

## 2026-12-05 SES 探针距离和外部连通性

- 检索问题：SES 如何在膨胀后的原子球边界上恢复接触面和再入面。
- 检索原因：确定 10c 对外部探针中心、封闭空腔与再入几何的处理方法。
- 来源列表：[Xu 与 Zhang，EDTSurf，2009，Methods](https://journals.plos.org/plosone/article?id=10.1371/journal.pone.0008140)。另查本地 ChimeraX 提交 `1d862c609de6a7de8779e75046783bd896e034f6` 的 `ses_surface_geometry`。
- 关键结论：EDTSurf 描述以膨胀和距离腐蚀求 SES。核查的 ChimeraX 实现以第一次等值面的顶点作探针中心，并对第二次提取的连通片作筛选。
- 对实施计划的影响：CPU 在膨胀球外判断探针中心是否可与外界连通，再插值得到轴向边界样本。GPU 计算有限范围内到边界样本的欧氏距离。定量依据使用连续解析构型和 CPU 全种子搜索。
- 未解决问题：与 Mol* 或 ChimeraX 在相同原子、半径、间距及空腔策略下的真实结构定量对照待做。

## 2026-12-05 Putty 管径与输入标量

- 检索问题：参考实现如何把 B-factor 转换为可变半径的蛋白主链。
- 检索原因：确定 7c 与已有主链几何的复用边界。
- 来源列表：[PyMOL 3.2.0a 固定版本](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer2/RepCartoon.cpp#L2307)。本地核查相同版本的 `CartoonExtrudePutty`、`RepCartoonComputePuttyValues` 和 `ExtrudeComputePuttyScaleFactors`。
- 关键结论：PyMOL 先求统计量，再用变换缩放圆截面并挤出可变半径管。
- 对实施计划的影响：AXMol 沿用已选 Cα 的帧数据和主链截面，以固定线性半径范围和缺值半径实现首版。
- 未解决问题：用户标量输入、绝对半径范围跨帧共享及其他变换留待独立验收。

## 2026-12-05 核酸 cartoon 和 1BNA 对照

- 检索问题：标准核酸的主链锚点、支杆和碱基方向如何验收。
- 检索原因：7c 要求固定真实结构并验证链连续性和环方向。
- 来源列表：[RCSB 1BNA v1.3](https://www.rcsb.org/structure/1BNA)，并核对本地 Mol* `508f1e90a5adbe8c6c34c8c9d91d6b1e823bca15` 的 `nucleotide-block-mesh.ts` 及 ChimeraX `1d862c609de6a7de8779e75046783bd896e034f6` 的核酸原子表。
- 关键结论：1BNA 提供 A、B 两条 12 残基 DNA 链。参考实现将糖苷连接氮和环方向用于碱基几何。
- 对实施计划的影响：AXMol 用同构象环原子定位底板，保留核酸专用断链条件和残基 ID。固定官方 PDB 校验和。
- 未解决问题：完整 RNA 结构的视觉验证和修饰模板留待补充。

## 2026-12-05 Gaussian 密度与等值控制

- 检索问题：视觉 Gaussian 表面的宽度、等值和网格间距如何定义。
- 检索原因：10d 需要在已有 GPU 网格中实现可配置的原子密度表面。
- 来源列表：[VMD 1.9.3 QuickSurf 手册](https://www.ks.uiuc.edu/Research/vmd/vmd-1.9.3/ug/node73.html)和[作者机构论文入口](https://tcbg.illinois.edu/Publications/Papers/paper.cgi?tbcode=KRON2012)。
- 关键结论：QuickSurf 对原子 Gaussian 密度求和，再提取等值面。原子半径比例、网格间距和等值可调。
- 对实施计划的影响：采用 VdW 半径缩放得到宽度，按 AXMol 规则在 4σ 截断并校正边界。等值使用无量纲密度。使用解析单球和 CPU 双球全量累加核验场与网格。
- 未解决问题：与 QuickSurf 或 Mol* 的等值、外形和性能对测留待单独验收。

## 2026-12-05 OpenDX 规则标量网格

- 检索问题：确认首个外部体数据格式的网格和标量契约。
- 检索原因：保证等值面与输入坐标、格点顺序和标量单位一致。
- 来源列表：[APBS OpenDX 标量格式](https://apbs.readthedocs.io/en/latest/formats/opendx.html)、[APBS 势场单位](https://apbs.readthedocs.io/en/stable/using/input/new/read.html)，以及本地 Mol* 提交 `508f1e90a5adbe8c6c34c8c9d91d6b1e823bca15` 的 `packages/io/src/reader/dx/parser.ts`。
- 关键结论：规则 OpenDX 记录原点和各轴网格步长，标量按 Z、Y、X 从快到慢排列。APBS 电势使用 kBT/e，但 OpenDX 也用于其他字段。
- 对实施计划的影响：读取 APBS 风格文本子集，独立保留源标量和用户给定单位，GPU 提取前按本项目索引次序搬运。
- 未解决问题：斜轴、有限元、二进制和多场记录留待各自的坐标和格式验收。

## 2026-12-05 mmCIF 与多帧写出

- 检索问题：确定多模型的编号方式和 mmCIF 显式键的端点字段。
- 检索原因：11i-3 要求重读时按拓扑身份恢复原子、帧和显式连接。
- 来源列表：[wwPDB 3.3 坐标区](https://www.wwpdb.org/documentation/file-format-content/format33/sect9.html) · [PDBx/mmCIF v5 模型号](https://mmcif.wwpdb.org/dictionaries/mmcif_pdbx_v50.dic/Items/_atom_site.pdbx_PDB_model_num.html) · [PDBx/mmCIF v5 连接类别](https://mmcif.wwpdb.org/dictionaries/mmcif_pdbx_v50.dic/Categories/struct_conn.html)
- 关键结论：PDB 模型从 1 连续编号。mmCIF 连接通过 label 链、残基和原子定位，备用构象使用 pdbx_ptnr 前缀字段。
- 对实施计划的影响：PDB 采用 wwPDB 的连续编号示例，mmCIF 保留原始 label 身份并写出标准连接字段。模型组使用同一拓扑与选区。
- 未解决问题：跨查看器导入验证和 mmCIF 存档类别留待各自验收。

## 2026-12-05 SDF/MOL 写出

- 检索问题：两种 CTAB 版本怎样表达坐标、同位素、电荷、手性与立体标记，以及 SDfile 如何分隔字段和记录。
- 检索原因：11i-4 需要写出已有 MDL 记录并保持受支持字段的解释。
- 来源列表：[MDL CTFile Formats，第 2、6、10 章](https://www.chem.ucl.ac.uk/cposs/computational/vconf_ctfile.pdf)
- 关键结论：V2000 使用固定宽度和独立的原子属性行。V3000 提供位置字段、显式编号、关键字属性与长行续写。SD 数据项跟在连接表之后。
- 对实施计划的影响：沿用源 CTAB 版本，保留已导入的立体标记、手性标志和记录级数据项。超出支持范围的特征沿用导入诊断定位。
- 未解决问题：第三方工具的兼容性对测和 MDL 扩展语义留待后续验收。

## 2026-12-05 GRO 单快照

- 检索问题：GRO 的定宽坐标、小数精度、时间、速度和晶胞如何编码。
- 检索原因：11d 需要为后续轨迹绑定保留原子行序，并核对坐标与晶胞单位。
- 来源列表：[GROMACS 2026.4 GRO 格式](https://manual.gromacs.org/2026.4/reference-manual/file-formats.html#gro)
- 关键结论：定宽坐标的字段宽度为小数位数加 5，速度比坐标多一位小数。九值盒按 `ax by cz ay az bx bz cx cy` 排列。
- 对实施计划的影响：适配器按文件行序建立拓扑和帧，使用正对角的 GROMACS 盒向量计算 Å 单位长度和以度计的夹角，保留标题时间，校验并报告省略的速度。
- 未解决问题：拼接多快照、速度存储和 GRO 写出留待各自验收。XTC 绑定依据见下节。

## 2026-12-05 XTC 解码和拓扑绑定

- 检索问题：核对帧字段、原子顺序契约和标准 XTC 的坐标压缩。
- 检索原因：11f 需要保留源结构原子身份，并把损坏轨迹报告为可诊断错误。
- 来源列表：[GROMACS 2026.4 XTC 格式](https://manual.gromacs.org/2026.4/reference-manual/file-formats.html#xtc) · [GROMACS v2026.4 XDR 参考实现](https://raw.githubusercontent.com/gromacs/gromacs/v2026.4/src/gromacs/fileio/libxdrf.cpp) · [molly 0.7.0 源码](https://docs.rs/crate/molly/0.7.0/source/)
- 关键结论：头部提供原子数、步号、时间和盒向量。九个及以下原子直接使用浮点坐标。更大的帧采用整数宽度、混合基数编码和可变范围差分。molly 0.7.0 的读取路径会在原子数不符时断言，压缩缓冲分配由输入长度驱动。
- 对实施计划的影响：适配器限定 magic `1995`，用安全 Rust 检查长度、预算和坐标范围。先完整验证轨迹，再按输入结构行序替换帧。压缩与单位转换用 MDTraj 生成和回读的样本核验。 [样本与复验范围](../benchmark-grounded-method-research/rust-molecular-viewer/source-tracking.md#xtc-解码与互操作样本)
- 未解决问题：磁盘索引、按需缓存、播放和更广的轨迹格式留待后续验收。

## 2026-12-05 TRR 坐标与帧精度

- 检索问题：TRR 如何表示每帧实数精度、可选坐标和数据块。
- 检索原因：11f 需复用磁盘索引和 GRO/PDB 原子行序绑定。
- 来源列表：[GROMACS 2026.4 TRR 格式](https://manual.gromacs.org/2026.4/reference-manual/file-formats.html#trr) · [GROMACS v2026.4 TRR 源码](https://github.com/gromacs/gromacs/blob/v2026.4/src/gromacs/fileio/trrio.cpp#L48-L188)
- 关键结论：XDR 帧头提供各块字节数，精度可由晶胞、坐标、速度或力推断。坐标支持按不同的输出间隔独立写入。
- 对实施计划的影响：逐帧校验块尺寸，跳过无坐标帧，保留源帧号定位错误。用 MDTraj 样本和构造双精度帧验证。 [样本与字段核查](../benchmark-grounded-method-research/rust-molecular-viewer/source-tracking.md#trr-坐标帧与互操作样本)
- 未解决问题：速度与力的存储、TRR 写出及外部会话引用待单独评估。

## 2026-12-05 DCD 坐标与固定原子

- 检索问题：DCD 如何标记记录、编码晶胞并省略固定原子。
- 检索原因：11f 要求随机切帧，固定原子必须从完整首帧恢复。
- 来源列表：[VMD molfile DCD 插件](https://www.tcbg.illinois.edu/Research/vmd/plugins/molfile/dcdplugin.html) · [VMD DCD 插件参考实现](https://www.ks.uiuc.edu/Research/vmd/plugins/doxygen/dcdplugin_8c-source.html) · [MDAnalysis 2.10.0 DCD 读取说明](https://docs.mdanalysis.org/2.10.0/documentation_pages/coordinates/DCD.html)
- 关键结论：DCD 有大小端及多种扩展。常见坐标以 Å 为单位，分别编码 X、Y 和 Z。固定原子仅存于首帧。晶胞可编码角度或角余弦，另有 CHARMM 晶胞矩阵变体。时间单位随写入方而异。
- 对实施计划的影响：限定 32 位记录长度，首帧占用一个解码缓存槽。按记录边界建立索引，保留步号，时间留空。
- 未解决问题：64 位记录长度、晶胞矩阵变体、其他附加块和时间单位标识。

## 2026-12-05 AMBER NetCDF 坐标轨迹

- 检索问题：AMBER 1.0 如何定义坐标、时间与晶胞，经典 NetCDF 如何定位记录。
- 检索原因：11f 需要复用按需读帧，并避免将任意 `.nc` 当成分子轨迹。
- 来源列表：[AmberTools 手册 §6.11](https://ics.uci.edu/~sources/amber/AmberTools.pdf#page=135) · [Unidata 经典 NetCDF 字节格式](https://docs.unidata.ucar.edu/nug/current/file_format_specifications.html)
- 关键结论：AMBER 使用无限长 frame 维度，坐标采用 Å、时间采用 ps、盒角采用度。经典容器用各记录变量首偏移和总记录步幅定位数据。AMBER 不定义模拟步号字段。
- 对实施计划的影响：校验 AMBER 约定、所需变量维度与单位及整个记录区边界，按需读取坐标和元数据，帧数与步号分开。
- 未解决问题：NetCDF-4/HDF5、CDF-5、非 AMBER 约定及速度或力的领域存储。

## 2026-12-05 AMBER ASCII 坐标轨迹

- 检索问题：`.mdcrd` 行布局、可选盒字段与各读写器的判定差异。
- 检索原因：11f 要在缺少原子数和盒标志的格式中保持坐标与晶胞语义。
- 来源列表：[cpptraj AmberCoord 源码](https://raw.githubusercontent.com/Amber-MD/cpptraj/master/src/Traj_AmberCoord.cpp) · [cpptraj 手册](https://raw.githubusercontent.com/Amber-MD/cpptraj/master/doc/CpptrajManual.pdf#page=104) · [MDTraj MDCRD writer](https://raw.githubusercontent.com/mdtraj/mdtraj/master/mdtraj/formats/mdcrd.py)
- 关键结论：cpptraj 使用每行最多十个八列字段。三值盒中的角度来自配套拓扑，六值盒显式提供角度。MDTraj 会在三个盒长度字段之间插入空格。少于三个原子时，盒行宽可能与坐标行相同。
- 对实施计划的影响：以配套 GRO/PDB 确定每帧坐标行数，检查整条轨迹并确定可行布局。多种布局都合法时要求明确声明。优先使用配套结构的盒角，否则报告采用 90°。
- 未解决问题：REMD 扩展、压缩轨迹及写出待按实际用途评估。

## 2026-12-05 DSSP 独立边界样本

- 检索问题：哪些公开记录可核对孤立 β 桥、平行和反平行方向、跨链配对及 π 螺旋。
- 检索原因：完成 5b、5c 的样本验收并验证 AXMol 的实际输入输出映射。
- 来源列表：[1UBQ DSSP](https://pdb-redo.eu/dssp/db/pdb_00001ubq/legacy) · [1TTA DSSP](https://pdb-redo.eu/dssp/db/pdb_00001tta/legacy) · [1FHA DSSP](https://pdb-redo.eu/dssp/db/pdb_00001fha/legacy) · [4.6.1 legacy 输出源码](https://github.com/PDB-REDO/dssp/blob/v4.6.1/libdssp/src/dssp-io.cpp) · [PDB 3.3 TER 规范](https://www.wwpdb.org/documentation/file-format-content/format33/sect9.html#TER)
- 关键结论：三份参考表提供逐残基原码和 3/4/5-turn 标记。β 伙伴按原残基编号核对，标签大小写编码配对方向。PDB 的 TER 需包含终止残基的标识。
- 对实施计划的影响：固定三份独立参考表并新增 1UBQ 同坐标断链变体。按完整 TER 格式写出送给 mkdssp 的临时文件以保留下段首个残基。
- 未解决问题：配对对照基于固定版本 4.6.1，其他版本需要单独验收。

## 2026-12-05 当前选区的可视反馈

- 检索问题：PyMOL 与 Mol* 如何标记当前选区。
- 检索原因：比较原子指示点和轮廓对已配色结构的影响。
- 来源列表：[PyMOL 命令参考](https://pymol.org/pymol-command-reference/)、[Mol* 变更日志](https://github.com/molstar/molstar/blob/master/CHANGELOG.md)。
- 关键结论：PyMOL 支持用原子指示点显示选择。Mol* 提供独立合成的标记轮廓。
- 对实施计划的影响：AXMol 的 (sele) 默认使用基于可见片元的轮廓，沿用原有配色和现有高亮开关。
- 未解决问题：无。

## 2026-12-05 Mol* 光照参数

- 检索问题：Mol* 视口如何提供较柔和且可调的分子光照。
- 检索原因：用户希望减弱 AXMol cartoon 的局部高光，保留螺旋和 β 折叠的明暗层次。
- 来源列表：[Mol* v5.10.0 RendererParams](https://github.com/molstar/molstar/blob/v5.10.0/src/mol-gl/renderer.ts#L87-L115)。
- 关键结论：Mol* 将背景、环境光强度和方向光列表作为独立渲染参数。
- 对实施计划的影响：AXMol 复用既有环境光、漫反射和镜面强度实现可调柔光，预设值存入既有会话字段。
- 未解决问题：两项目的实时渲染结果尚未做定量对照。
