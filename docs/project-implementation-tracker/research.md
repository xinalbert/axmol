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

## 2026-12-06 GROMACS 拓扑和 GRO 配套导入

- 检索问题：拓扑模板、分子顺序、原子类型和成键函数如何与 GRO 坐标绑定。
- 检索原因：11g 需要由拓扑提供连接，并保持轨迹所需的原子行序。
- 来源列表：[GROMACS 2026.4 拓扑文件格式](https://manual.gromacs.org/2026.4/reference-manual/topologies/topology-file-formats.html) · [分子定义](https://manual.gromacs.org/2026.4/reference-manual/topologies/molecule-definition.html) · [grompp](https://manual.gromacs.org/2026.4/onlinehelp/gmx-grompp.html) · [GROMACS 2026.0 拓扑读取源码](https://github.com/gromacs/gromacs/blob/v2026.0/src/gromacs/gmxpreprocess/topio.cpp)
- 关键结论：`[ molecules ]` 决定展开顺序。模板原子编号从 1 开始，部分约束和 SETTLE 提供显示连接。GROMACS 2026.0 的 `-pp` 输出保留首个节之前的力场说明文字，Amber99SB 和 CHARMM27 水盒均可按展开顺序导入。
- 对实施计划的影响：首版接受展开后的 TOP 和自包含 ITP。GRO 提供坐标和晶胞，逐行核对可见名称，保留显式空键表。
- 未解决问题：TPR、AMBER 与 CHARMM 原生拓扑及虚拟位点坐标重算待后续验收。

## 2026-12-06 AMBER、CHARMM 配套拓扑和 TPR 版本边界

- 检索问题：AMBER、CHARMM 如何区分拓扑与坐标，以及 GROMACS TPR 的兼容性取决于哪些头字段。
- 检索原因：11g 需要用配套文件绑定坐标，并单独界定 TPR 的版本范围。
- 来源列表：[ParmEd 4.3.1 AMBER 拓扑](https://github.com/ParmEd/ParmEd/blob/4.3.1/parmed/amber/_amberparm.py) · [AMBER 格式和电荷缩放](https://github.com/ParmEd/ParmEd/blob/4.3.1/parmed/amber/amberformat.py) · [ASCII restart](https://github.com/ParmEd/ParmEd/blob/4.3.1/parmed/amber/asciicrd.py) · [NAMD PSF 格式](https://www.ks.uiuc.edu/Training/Tutorials/namd/namd-tutorial-win-html/node24.html) · [GROMACS 2026.4 TPX 源码](https://github.com/gromacs/gromacs/blob/v2026.4/src/gromacs/fileio/tpxio.cpp)
- 关键结论：AMBER 键表端点是三倍原子索引，标准 AMBER 电荷除以 18.2223 得到电子电荷单位。ASCII restart 使用定宽坐标，周期拓扑的 `IFBOX` 用于区分尾部盒参数。PSF 原子表给出身份和电荷，键表引用源原子 ID。TPR 的文件版本、generation 和数值精度分别参与读入，旧版与新版的载荷序列化路径不同。
- 对实施计划的影响：配套导入直接使用源键与拓扑行序。PSF/PDB 检查原子及残基名称和边界，DCD 与 ASCII restart 依赖原子计数和上游文件配对。TPR 首版采用 GROMACS 2025.2 样本的文件版本 137、拓扑 generation 28，以同版 `gmx dump` 核对混合和双精度的原子、连接、坐标及晶胞。 [TPR 样本](../../crates/axmol-io/tests/fixtures/tpr/README.md)
- 未解决问题：其他 TPX 版本和 topology generation、CHAMBER 及 NetCDF restart 尚待各自适配。
- 验证样本：ParmEd 4.3.1 写出 PARM7、RST7、PSF，OpenMM 8.4.0 写出同一双 TIP3P 水体系的 PDB 与两帧 DCD。六个原子、四条 O–H 键，周期盒使用斜向量，DCD 第二帧沿 X 平移 1 Å。 [样本目录](../../crates/axmol-io/tests/fixtures/md_topology)

## 2026-12-06 PDBQT pose 与 PQR 原子参数

- 检索问题：两种与 PDB 相似的格式如何表达部分电荷、扭转树和半径。
- 检索原因：11d 需要保留源数据并校验格式边界。
- 来源列表：[AutoDock 4.2.6 手册附录 I](https://autodock.scripps.edu/wp-content/uploads/sites/56/2021/10/AutoDock4.2.6_UserGuide.pdf#page=28) · [Vina v1.2.7 对接输出样本](https://github.com/ccsb-scripps/AutoDock-Vina/blob/v1.2.7/example/basic_docking/solution/1iep_ligand_vina_out.pdbqt) · [APBS PQR 格式](https://apbs.readthedocs.io/en/latest/formats/pqr.html) · [APBS v3.4.1 单离子样本](https://github.com/Electrostatics/apbs/blob/v3.4.1/examples/born/ion.pqr)
- 关键结论：PDBQT 的分支轴给出连接端点，部分电荷和 AutoDock 类型位于原子记录末尾。PQR 原子行以空白分隔，链可省略。最后两项分别为电荷和半径，部分样本与 PDB 的占有率和 B-factor 布局相同。
- 对实施计划的影响：每个 pose 保存独立拓扑，按源序号记录扭转树。PQR 保留电荷来源及 Å 半径，同布局的粘贴文本允许明确指定格式。两种记录均可嵌入会话。
- 未解决问题：用 PQR 源半径计算表面或静电势，以及 PDBQT、PQR 写出，留待独立实施。

## 2026-12-06 BinaryCIF 结构导入

- 检索问题：如何从 BinaryCIF 得到与文本 mmCIF 相同的结构身份、坐标和已支持类别。
- 检索原因：实现 11e 的归档结构导入，并用同一条目的两种格式验证字段一致性。
- 来源列表：Mol* BinaryCIF 0.3 编码规范、RCSB 文件下载服务与 `rmp-serde` 1.3.1 解码 API。 [编码规范](https://github.com/molstar/BinaryCIF/blob/master/encoding.md) · [RCSB 文件服务](https://www.rcsb.org/docs/programmatic-access/file-download-services) · [MessagePack 解码 API](https://docs.rs/rmp-serde/1.3.1/rmp_serde/decode/struct.Deserializer.html)
- 关键结论：数据块按类别组织列数据，每列的编码按相反次序解码，独立的 mask 保存 CIF 中两类缺失值。坐标单位由 PDBx/mmCIF 数据项定义。
- 对实施计划的影响：解码后的数据直接进入 mmCIF 归一化，使用 RCSB 的 1CRN 文件配对验证。量化误差按输入编码核对。
- 未解决问题：小分子晶体 CIF 的分数坐标与对称性处理属于 11e 的后续子项。

## 2026-12-06 小分子晶体 CIF 导入

- 检索问题：coreCIF 如何定义分数坐标、对称矩阵和几何键的晶胞平移。
- 检索原因：确定 11e 读取和单晶胞展开范围。
- 来源列表：[IUCr 对称操作](https://www.iucr.org/__data/iucr/cifdic_html/1/cif_core.dic/Ispace_group_symop_operation_xyz.html) · [IUCr 键端点的对称代码](https://journals.iucr.org/services/cif/checking/SYMOP_01.html) · [IUCr 各向同性位移参数](https://it.iucr.org/Gb/ch4o2v0001/Iatom_site.b_iso_or_equiv.html) · [COD 文件接口](https://wiki.crystallography.net/RESTful_API/)
- 关键结论：对称操作在分数坐标中计算。几何键的 n_pqr 在第 n 个操作后加入三个晶胞平移，数字 5 对应零平移。各向同性 B 因子为 8π²U。
- 对实施计划的影响：按显式操作生成一个晶胞，按源位点去重特殊位置，按同一晶胞平移映射两端点。
- 未解决问题：仅有空间群名称的展开及多晶胞显示留待后续范围。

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

## 2026-12-06 FASTA 记录和符号

- 检索问题：FASTA 的定义行、折行、歧义字母、大小写、缺口及终止符。
- 检索原因：确定 11h 首个序列读取格式的输入语义。
- 来源列表：[NCBI GenBank FASTA 格式](https://www.ncbi.nlm.nih.gov/genbank/fastaformat/) · [NCBI BLAST FASTA 帮助](https://trace.ncbi.nlm.nih.gov/blast/blastcgihelp.shtml)。
- 关键结论：GenBank 的核酸提交要求单行定义和 IUPAC 字母。BLAST 的输入说明也涵盖蛋白序列、缺口和终止符。
- 对实施计划的影响：桌面参考序列保留大小写和输入顺序，以 ASCII 字母、缺口和终止符作为序列字符。数字、空记录及缺失定义行提供行号诊断。
- 未解决问题：参考序列与结构残基的自动对应属于后续工作。

## 2026-12-06 InChI 到二维分子图

- 检索问题：如何从 InChI 恢复用于绘制的化学图。
- 检索原因：11h 需要明确键级、立体化学和标识规范化的边界。
- 来源列表：[IUPAC InChI API Reference](https://github.com/IUPAC-InChI/InChI/blob/dev/INCHI-1-DOC/APIReference/InChI_API_Reference.md#restoring-structure-from-inchi-or-auxinfo) · [chematic-inchi 1.2.13 源码](https://docs.rs/crate/chematic-inchi/1.2.13/source/src/native/mod.rs)。
- 关键结论：参考库的 GetStructFromINCHI 执行结构还原，Rust 绑定将返回的原子、键及立体信息转换为已有图类型。纯 Rust 版本采用价态搜索，可能给出不同互变异构或共振形式。
- 对实施计划的影响：链接 IUPAC 1.07.5，在 axmol-io 串行调用安全封装，再复用已有二维布局。
- 未解决问题：Windows 原生编译及界面须单独验证，3D 构象和交换格式进入后续阶段。

## 2026-12-06 CML 分子记录

- 检索问题：CML 分子约定和交换工具如何表示原子 ID、键和坐标。
- 检索原因：确定 11h 的 CML 首版读取范围。
- 来源列表：[CML 分子约定](https://www.xml-cml.org/convention/molecular) · [Open Babel 3.1.1 源码](https://github.com/openbabel/openbabel/blob/openbabel-3-1-1/src/formats/xml/cmlformat.cpp)。
- 关键结论：元素式 CML 用 `atomRefs2` 引用同一分子的原子。Open Babel 的紧凑数组使用 `atomRef1` 与 `atomRef2`，`isotope` 列中的 0 表示未标记。
- 对实施计划的影响：元素式和紧凑属性数组共用归一化，完整三维坐标优先，二维坐标保留在 XY 平面。 [回归样本](../../crates/axmol-io/tests/fixtures/cml/README.md)
- 未解决问题：CML 立体标记、分数坐标和嵌套化学结构超出首版读取范围。

## 2026-12-06 Maestro 完整连接表

- 检索问题：Maestro 的文本块、压缩变体和原子字段如何表达完整结构。
- 检索原因：确定 11h 首版的读取范围和样本。
- 来源列表：[Maestro 10.4 手册附录 A](https://home.sandiego.edu/~jkua/KuaResearchGroup/OldManuals/mae2015-4_user_manual.pdf#page=435) · [Schrödinger 支持的结构格式](https://my.schrodinger.com/support/article/1278) · [maeparser 1.3.0 字段](https://sources.debian.org/src/schroedinger-maeparser/1.3.0-1/MaeConstants.hpp)
- 关键结论：`f_m_ct` 提供完整原子表和可选键表。旧版 `p_m_ct` 从先前的完整表继承属性。`.maegz` 与 `.mae.gz` 指 gzip 封装。
- 对实施计划的影响：首版采用显式键、笛卡尔 Å 坐标、可用链和残基身份，以独立字段保留形式电荷和 `r_m_charge1`。 [RDKit 和手写样本](../../crates/axmol-io/tests/fixtures/maestro/README.md)
- 未解决问题：旧版部分 CT 展开和立体化学属性的结构解释。

## 2026-12-06 Python 预览包发行准备

- 检索问题：如何从同一源码包构建各平台的稳定 ABI wheel，以及如何收录随附的第三方许可文件。
- 检索原因：M5 第 5 步需核对制品内容、目标平台兼容性和分发名。
- 来源列表：[Wheel 许可文件规范](https://packaging.python.org/en/latest/specifications/binary-distribution-format/#the-dist-info-licenses-directory) · [maturin 发行指南](https://www.maturin.rs/distribution.html) · [maturin 1.9.3 变更](https://www.maturin.rs/changelog#1.9.3) · [PyO3 稳定 ABI](https://pyo3.rs/main/building-and-distribution#py_limited_apiabi3abi3t) · [InChI 1.07.5](https://github.com/IUPAC-InChI/InChI/tree/v1.07.5) · [Axmol 游戏引擎](https://github.com/axmolengine/axmol)。
- 关键结论：`License-File` 路径应能定位到 wheel 中 `.dist-info/licenses/` 下的文件。`abi3-py311` 可让同一系统和架构的 wheel 供多个常规 CPython 版本使用。PyPI 和 TestPyPI 对 `axmol` 与 `axmol-viewer` 的项目查询均返回 404。已有公开项目使用 Axmol 名称。
- 对实施计划的影响：预览包用 `license-files` 收录内置 DSSP 和 InChI 的声明，从同一 sdist 生成平台 wheel，记录动态库、安装及 GPU 验收。 [分发构建与验收](../benchmark-grounded-method-research/rust-molecular-viewer/python-release.md)
- 复核结果：maturin 1.16.0 帮助将 `--auditwheel` 的用途描述为 manylinux 合规检查。因此 Windows 验收步骤加入原生安装测试和 `dumpbin /DEPENDENTS` 检查解包后的 `.pyd`。最新 macOS wheel 的 SBOM 有 461 个组件，其中 3 个内部 crate 没有 SPDX 表达式。
- 未解决问题：公开分发名和 AXMol 自身的发行许可待确认，各平台实际链接的第三方依赖待完整审阅。Docker Hub Rust 镜像拉取超时，maturin 官方 GHCR 镜像也未继续下载，Linux wheel 尚无；Windows wheel 与 GPU 运行待原生环境验收。

## 2026-12-07 mmCIF 组件键与配体共轭显示

- 检索问题：解释 PyMOL 能显示配体环内共轭线而 AXMol 原始导入没有，以及 `_chem_comp_bond` 是否能补足键级。
- 检索原因：用户提供的配体截图需要核对真实文件的连接信息，并确定组件字典与 sticks 显示的实现范围。
- 来源列表：[PDBx/mmCIF v5 `_chem_comp_bond`](https://mmcif.wwpdb.org/dictionaries/mmcif_pdbx_v50.dic/Categories/chem_comp_bond.html)；[RCSB CCD OK8](https://files.rcsb.org/ligands/download/OK8.cif)；PyMOL 固定提交 `580fce6523f51860661a26d502c1883d53c20535` 的 [`CifMoleculeReader.cpp`](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer2/CifMoleculeReader.cpp#L401) 与 [`RepCylBond.cpp`](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer2/RepCylBond.cpp#L491)。
- 关键结论：用户的 CIF 含 OK8 的 `_chem_comp`，但没有 `_chem_comp_bond` 或 `_struct_conn`。其每份 OK8 的 30 个重原子名和元素与官方 CCD 对应，CCD 中记录 5 条芳香键。PyMOL 的 CIF reader 有组件字典回退，sticks renderer 使用键级；AXMol 原始导入没有可用于绘制共轭线的键级。
- 对实施计划的影响：AXMol 读取文本和 BinaryCIF 的 `_chem_comp_bond`，mmCIF 写出保留组件键表，已知多重键在 sticks 中显示平行线，五元及六元共轭环显示内侧细线。缺少键表时不推断芳香性。
- 未解决问题：AXMol 尚未内置 CCD 数据或对未知组件执行自动 CCD 查询。原始缺表文件要获得键级，需要用户提供含组件键表的数据或补充拓扑。

## 2026-12-07 PyMOL 的 L 标签菜单

- 检索问题：PyMOL 对象行 L 菜单提供哪些标签入口。
- 检索原因：用户希望 AXMol 的 L 沿用 PyMOL 的常见选项。
- 来源列表：[PyMOL 开源仓库的 label 菜单](https://github.com/schrodinger/pymol-open-source/blob/master/modules/pymol/menu.py#L1431)。
- 关键结论：该菜单包含清除、残基、链及多种原子属性标签，包括单字母残基码、B-factor、占有率、范德华半径和原子编号。
- 对实施计划的影响：AXMol 在对象或组和 `(sele)` 上添加基于已导入拓扑与当前帧的预设，以稳定身份合并残基与链标签。
- 未解决问题：segment 标签和 PyMOL 标签表达式不在当前实现范围。

## 2026-12-07 无注释蛋白的自动二级结构

- 时间：2026-12-07 15:46 +0800
- 检索问题：PyMOL 如何在 PDB 没有 HELIX/SHEET 时快速识别二级结构，AXMol 是否需要另写算法。
- 检索原因：用户要求核查方法并实施有依据的改进。
- 来源列表：PyMOL 固定提交 `580fce6523f51860661a26d502c1883d53c20535` 的 [dss 帮助](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/modules/pymol/editing.py#L1772)、[加载触发](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer3/Executive.cpp#L14880) 及 [SelectorAssignSS](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer3/Selector.cpp#L1597)；[DSSP 4.6.1](https://github.com/PDB-REDO/dssp/blob/v4.6.1/libdssp/src/dssp.cpp)。
- 关键结论：PyMOL 默认对单状态分子自动调用结合主链几何和氢键的启发式赋值，空间索引缩小候选范围。其帮助说明与 DSSP 结果可能不同。AXMol 已有经过 546 个残基和 104 个 β 配对验证的 Rust DSSP，Release 实测无注释 1TII 的 712 个残基中位计算时间为 1.981 ms；不足之处是自动调度只覆盖活动对象。
- 对实施计划的影响：保留已验证算法，完成 DSSP-AUTO 的可见对象调度、按对象接收、焦点切换缓存复用与过期结果拒收；脚本和出图等待全部所需赋值。 [方法、实测条件与回归](../benchmark-grounded-method-research/rust-molecular-viewer/source-tracking.md#auto-secondary-structure)
- 未解决问题：仅 Cα 或缺失主链不执行几何猜测，不使用周期镜像，不承诺与 PyMOL 启发式标签完全一致；两个样本的核函数耗时不代表任意体系的完整加载时间或轨迹播放帧率。


## 2026-12-07 A 菜单与轨迹原子删除

- 时间：2026-12-07 16:44 +0800
- 检索问题：去水、删除选区与清空场景应采用什么命令语义，外部轨迹如何保留一致的原子顺序。
- 检索原因：用户要求补齐常用 A 操作并自动适配分子删减后的轨迹。
- 来源列表：本地 PyMOL 固定提交 `580fce6523f51860661a26d502c1883d53c20535` 的 [all_action](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/modules/pymol/menu.py#L1497)、[mol_action](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/modules/pymol/menu.py#L1248) 及 AXMol 既有索引轨迹实现。
- 关键结论：原子 remove 与对象／选区定义 delete 分开；全局 A 菜单提供去水、删除选区与删除全部。AXMol 可组合保留原子槽映射，在原始轨迹索引解码后逐帧裁剪，无需改写原文件或预先物化全部帧。
- 对实施计划的影响：实施 ACTION-DELETE，增加类型化命令、对象／选区／全局菜单、批量提交、历史交换和链接 XTC 投影会话 1.25。五种索引格式逐帧坐标、晶胞和时间对照通过，Apple M4 Metal 验证处理后播放与恢复出图。
- 未解决问题：仍须解码原始完整帧；不重参数化力场；PDBQT 扭转树暂不支持部分删除。32 MiB 历史预算以上的删除会提示无法撤销。


## 2026-12-07 大轨迹 smooth 的内存与结果存储

- 时间：2026-12-07 17:52 +0800

- 检索问题：326,525 原子、1001 帧为何被 32 MiB 编辑预算阻断；参考工具能否提供不加载整条轨迹的处理方式。
- 检索原因：用户要求核查 PyMOL 并结合其他工具优化，保留此前选定的坐标窗口平均语义。
- 来源列表：[PyMOL ExecutiveSmooth，固定提交 580fce6](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/layer3/Executive.cpp#L6194)；[MDTraj iterload 文档](https://mdtraj.readthedocs.io/en/latest/api/generated/mdtraj.iterload.html)；[MDAnalysis 2.9.0 读写文档](https://userguide.mdanalysis.org/2.9.0/reading_and_writing.html)。2026-12-07 读取官方文档并只读核对本地同版 PyMOL 源码。
- 关键结论：PyMOL 为全部选中原子和状态分配两份 float32 坐标与两份整型标记，不能直接解决本例的内存限制。MDTraj 通过分块迭代限制读取内存；MDAnalysis 默认按需读帧，MemoryReader 是显式载入全部帧。这些提供读取与存储策略依据，不代表采用它们的平滑算法或测得其性能。
- 对实施计划的影响：保留既有 PyMOL 参数算法，新增按顺序 PBC 展开、128 MiB 平滑帧缓存、磁盘逐轮平均和包回。处理后按帧读取 f64 结果；后台全部成功后提交，撤销共享文件句柄，大 XTC 关联会话保存结果附属文件。
- 实测：Release 探针对同一 326,525 × 1001 XTC 完成默认 passes=1/window=5/pbc=1 的三轮写帧。两次平滑计算分别 129.016 s 和 179.206 s，进程峰值 RSS 为 1,161,379,840 与 1,265,860,608 bytes；第二次与原生窗口验证并行竞争磁盘，不能解释为稳定性能分布。每份结果 9,151,924,814 bytes；抽查五帧的存在状态、晶胞和时间保留，第二次原始 XTC 前后 SHA-256 相同。首轮平滑成功后试导出 CIF，被 GRO 来源既有 ATOM/HETATM 字段要求拒绝，故首轮进程以失败结束；第二轮不请求此导出，正常结束。
- 已验证的失败与修复：首轮原生窗口完成 smooth、切帧和撤销重做，但关联保存因拓扑／视图 JSON 超过 128 MiB 而拒绝；随后为关联保存单独设置 512 MiB 元数据预算，普通内嵌保存继续限制为 128 MiB。另一次窗口运行因最终截图在启动命令未完成时提前计时，在 smooth 后报布局超时；修正为启动命令全部完成后才计时。失败均未改写源 XTC。
- 完整窗口复核：Apple M4 Metal 中对同一全原子轨迹执行 smooth，切至第 501 帧，关联保存、撤销重做和重开后实际播放至第 1001 帧。处理后、重做和重开的 644 × 677 分子 PNG 逐像素相同，撤销画面不同，均非空白。会话压缩容器为 7,958,858 bytes，解压元数据为 147,717,484 bytes，坐标附属文件为 9,151,924,814 bytes。整个进程耗时 685.48 s、峰值 RSS 2,130,198,528 bytes，包含平滑、保存校验、恢复复制、500 帧播放与末尾截图等待，不能当作纯平滑耗时。最后的整窗截图因系统窗口遮挡失败；此前分子 PNG 与完整功能流程均已完成。退出后私有临时坐标文件清理完毕。
- 会话契约复核：27 个 Schema 定义合法。实际大会话的来源按 1.26 完整验证，再验证外层 1.22 场景；核对其余来源分支的版本常量均不匹配，避免为不兼容版本构造海量错误明细。两层验证通过，未抽样或删减实际元数据。
- 未解决问题：不声称与 PyMOL/MDTraj/MDAnalysis 同机加速比；大窗口缓存容量不足时增加磁盘重读。GRO → PDB/mmCIF 的格式兼容边界沿用原实现。

## 2026-12-08 轨迹视频和双轨关键帧

- 时间：2026-12-08 10:17 +0800
- 检索问题：如何把坐标状态、相机方向及固定 FPS 视频导出放进同一制作工作流。
- 检索原因：用户要求核查类似 PyMOL 的轨迹导出、视频制作及方向打帧。
- 来源列表：PyMOL 开源提交 `580fce6523f51860661a26d502c1883d53c20535` 的 [moving.py](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/modules/pymol/moving.py#L160)、[movie.py](https://github.com/schrodinger/pymol-open-source/blob/580fce6523f51860661a26d502c1883d53c20535/modules/pymol/movie.py#L846)，以及 [FFmpeg 格式文档](https://ffmpeg.org/ffmpeg-formats.html)。
- 关键结论：PyMOL 将坐标状态映射和矩阵关键帧分开，再逐帧输出供编码器使用。AXMol 已具备按编号读取坐标、设置三维方向与指定分辨率的 Metal 出图。实际样片通过 `ffprobe` 核对 90 帧、30 FPS、3 秒。
- 对实施计划的影响：第一阶段交付轨迹区间导出，第二阶段增加两条可独立编辑并共用预览与导出求值的轨道。 [视频方案](../benchmark-grounded-method-research/rust-molecular-viewer/movie-plan.md)
- 未解决问题：应用内长视频吞吐量、跨平台编码能力、会话持久化及标注的合成范围待实现与验收。

## 2026-12-11 Vina 的 PDBQT 准备

- 时间：2026-12-11 09:45 +0800
- 检索问题：如何为 Vina 生成配体和刚性受体 PDBQT，供独立 Rust 调用。
- 检索原因：现有 PDBQT 写出复用输入的 AutoDock 原子类型、部分电荷和扭转树，需要专门的化学准备工具为普通结构分配这些参数。
- 来源列表：[Vina 基本对接](https://autodock-vina.readthedocs.io/en/latest/docking_basic.html) · [Meeko 配体输入](https://meeko.readthedocs.io/en/develop/lig_prep_basic.html) · [Meeko 受体模板](https://meeko.readthedocs.io/en/develop/rec_overview.html) · [Open Babel PDBQT 写出](https://openbabel.org/docs/FileFormats/AutoDock_PDBQT_format.html) · [ADFR 刚性受体准备](https://ccsb.scripps.edu/adfr/how-to-create-a-pdbqt-for-my-receptor/)
- 关键结论：Vina 官方基本流程使用 Meeko。配体提供完整显式氢和三维坐标，受体依赖残基模板匹配重原子。Open Babel 有刚性写出选项。ADFR Suite 提供单独的准备脚本。Meeko 0.6.1 和 0.8.0 在本机均能处理测试用乙醇和 crambin，输出由 Vina 1.2.7 成功读入。
- 对实施计划的影响：通过 Meeko 命令行接入单配体和刚性 PDB 受体准备，将 RDKit 和残基模板留在运行时环境。代入现有 PDBQT 读入器检查输出角色，保留源工具生成的完整文本。
- 未解决问题：柔性受体和 mmCIF 受体的工作流另行验证。

## 2026-12-08 Discovery Studio 与 ChimeraX 的属性着色

- 时间：2026-12-08 11:44 +0800
- 检索问题：芳香性、电荷、疏水性、可电离性及 SASA 的计算对象、公式和表面着色方法。
- 检索原因：用户要求先核对 Discovery Studio、ChimeraX 等的计算方式。
- 来源列表：BIOVIA 产品和社区、应用论文图例、ChimeraX 命令文档及固定提交、Kyte–Doolittle、RDKit、PROPKA3、Shrake–Rupley 与 FreeSASA。 [方法对照](../benchmark-grounded-method-research/rust-molecular-viewer/property-color-research.md)
- 关键结论：ChimeraX 分别支持原子及残基属性、表面空间场和球并集 SASA。BIOVIA 资料说明两种疏水操作及 SASA 输出，受体表面的内部赋值和投影尚无公开证据。
- 对实施计划的影响：保留三点色阶和表示作用域。Cartoon 使用残基值或原子值的残基平均。明确区分部分电荷、Coulombic ESP、残基疏水性和 MLP。SASA 与参考工具在一致输入下验证。
- 未解决问题：未取得 BIOVIA 客户端 Theory 与受体表面的数值样本，未完成跨软件数值对照。
