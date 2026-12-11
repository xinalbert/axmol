# AXMol 会话文件 v1 约束与实施计划

## 保存范围

`.axmol` 用于重新打开工作现场。各来源保存独立 record、各 record 的全部已导入帧、活动 record 和活动帧。相机、表示、逐原子颜色与显隐、选区和测量随视图保存。普通保存内嵌分子数据，1.3 起可链接外部 XTC。1.6 保存多来源和带编辑的对象树，1.9 保存跨对象测量。PDB、MOL2 等结构导出沿用独立的 writer。撤销历史留在当前运行中。 [桌面状态与切帧入口](../../../crates/axmol-app/src/bin/axmol-desktop-app/app.rs) · [结构导出与会话总计划](implementation-plan.md#structure-and-session-save)

| 存储组 | 首版数据及约束 |
| --- | --- |
| 结构记录 | 保存记录 ID、原子/残基/链的结构化身份、键端点、键级、键来源及导入时已保留的电荷、立体标记和 SDF 属性。作者和标准编号、插入码、altloc、原始文件编号各保留其含义。路径只作为来源文字。 |
| 坐标帧 | 每个 record 的帧使用独立 ID 和显式顺序，保留源模型号、Å 单位的有限 `f64` 坐标、缺失状态、可用的 occupancy、B-factor、晶胞及时间。JSON 中缺坐标用 `null`。原子列与写入文件的原子身份表对齐。往返测试要求支持的原始 `f64` 值一致。 |
| 视图与交互 | 用 record ID 和 frame ID 恢复活动帧。保存相机和当前表示字段，以及以原子持久 ID 绑定的颜色、显隐、选区和测量端点。测量值从恢复后的坐标重算。 |
| 衍生数据 | 重建 GPU 缓冲、纹理、网格、拾取 ID 和空间索引。已有桌面推断成键依赖坐标及算法，保存推断策略和版本，恢复按对应规则生成显示键。算法升级须保留旧规则或经回归验证迁移其结果，键来源仍标为推断。 |

原子持久 ID 在记录内唯一，以 record ID 和 atom ID 联合引用。它独立于 PDB serial、MOL2 记录中的源 ID、`TopologyId`、`Vec` 下标或 GPU ID。恢复时建立持久 ID 到运行时句柄的映射。再次保存或迁移时，保留可对应到同一原子、记录和帧的持久 ID。重复 ID、无效键端点、失效选区或测量引用应在提交前报错。

## 标准与互操作

| 标准或格式 | 适用范围 | AXMol 的采用方式 |
| --- | --- | --- |
| [JSON（RFC 8259）](https://www.rfc-editor.org/rfc/rfc8259) 与 [JSON Schema Draft 2020-12](https://json-schema.org/draft/2020-12/) | UTF-8 数据交换与字段结构验证 | 为每个发布的数据版本保留对应 schema 和样本。读入时另做持久 ID 唯一性、键和选区引用、帧列对齐等语义校验。 |
| [gzip（RFC 1952）](https://www.rfc-editor.org/rfc/rfc1952) | 压缩成员及其校验 | `.axmol` v1 的载荷采用一个 gzip 成员。`zlib-rs` 是编解码后端，可替换为符合该规范的实现。 |
| [MolViewSpec](https://molstar.org/mol-view-spec-docs/) | 可交换的分子视图，覆盖结构、选择组件、表示、颜色、相机、标签和快照。`.mvsj` 描述视图，`.mvsx` 用 ZIP 打包 `index.mvsj` 和所引用资源。 | 后续作为独立的场景导入和导出格式。先验证结构、相机及 line/cartoon 的映射，并对无法映射的字段给出诊断。 |
| [PDBx/mmCIF](https://www.wwpdb.org/documentation/file-formats-and-the-pdb) | wwPDB 的结构归档格式，可表达坐标及结构注释 | 用于结构导入和导出。应用会话中的相机、活动帧和交互状态由会话规格定义。 |
| [PyMOL `.pse`](https://github.com/schrodinger/pymol-open-source/blob/46530027e68dcda561c2126c8e65be8e3102ccc5/modules/pymol/exporting.py) 与 Mol* `.molj` / `.molx` | 各自应用的原生状态格式。PyMOL 提供 `pse_export_version` 处理旧版写出。Mol* 文档区分状态快照与包含资源的 ZIP 会话。 | 参考显式版本转换和自包含资源设计。原生会话的编辑状态和版本迁移以 `.axmol` 规格为准。[Mol* 查看器文档](https://molstar.org/viewer-docs/common-actions/) · [Mol* 会话文件格式](https://molstar.org/me-docs/fileformat/) |
| [ChimeraX `.cxs`](https://chimerax.readthedocs.io/en/latest/modules/core/session.html) | ChimeraX 原生会话，应用对象分别实现快照与恢复接口 | 参考各类状态对象的保存和恢复边界。 |

`.axmol` 1.0 至 1.43 已接入桌面和控制台。MolViewSpec 场景交换待实施。 [来源记录](source-tracking.md#session-format-sources)

## 文件封装

首版采用固定二进制文件头加一个 gzip 成员。成员内容是版本化 UTF-8 JSON 文档，通过 flate2 的 `zlib-rs` 后端编解码。采用专用磁盘结构描述字段及枚举标记，Rust 运行时结构重命名或换模块无需改变文件。

| 偏移 | 长度 | 字段 |
| --- | --- | --- |
| 0 | 8 字节 | 文件签名 `AXMOL\0\r\n` |
| 8 | 2 字节 | 容器版本，`u16` 小端，首版为 1 |
| 10 | 1 字节 | 压缩算法，1 表示 gzip |
| 11 | 1 字节 | 保留标志，首版为 0，有未知标志时拒绝读取 |
| 12 | 8 字节 | 解压后的 JSON 字节数，`u64` 小端 |
| 20 | 可变 | 单个 gzip 成员，通过校验后应到达文件末尾 |

JSON 根文档包含 `schema_major`、`schema_minor`、`required_features`、结构记录及会话状态。首版数据版本为 1.0。写入时使用文件内稳定的字段名和字符串枚举值。容器版本负责文件头、压缩封装和字节布局，数据版本负责字段及其含义，应用发布版本仅用于来源显示。

记录、帧与原子的持久 ID 在 JSON 中编码为非空字符串，以便在 JavaScript 等只支持有限精度整数的 JSON 实现中无损传递。对象树节点采用非零 `u32` ID。解析时拒绝同一对象内的重复字段名。发布版本的 schema 固定随版本维护。对未来次版本，读取器按下表核查 `required_features` 和已知字段，再执行同样的语义校验。

读取先查文件头、受支持的算法和声明长度，再按应用配置的上限解压。实测解压长度必须与声明一致，并验证 gzip 校验和与文件末尾。加载未知容器版本、未知算法、截断或超过预算的文件时，在修改工作现场前返回错误。

普通保存限制解压后的 JSON 为 128 MiB；关联轨迹保存允许最多 512 MiB 的拓扑、显示和种子帧元数据。读取统一限制解压 JSON 为 512 MiB、压缩文件为 513 MiB，长度、gzip 完整性及重复字段仍校验。命名选区恢复允许最多 134,217,728 个原子掩码条目，按活动记录原子数乘以命名选区数计。当前会话要求先关闭独立 OpenDX 体数据再保存。

帧的 `positions_angstrom`、`occupancy` 和 `b_factor` 与同一记录的原子表顺序一致。重排原子表时同时重排这三个帧列。视图颜色的 RGB 分量为 0 至 1。相机保存右、上、后轴和 Å 单位的可选目标及距离。表示掩码的 `null` 使用相应全局开关，空数组为显式空选区。命名选区保存小写键和原子 ID 数组。`display_bond_policy` 的 `axmol_v1` 使用当前显式成键优先、缺失或稀疏连接时按坐标补键的规则。GRO 轨迹从第 1 帧重建距离补键，使用活动帧坐标绘制。

`view.measure` 保存临时测距的两个端点。1.1 增加 `view.named_measurements`，以名称为键，保存 `kind` 和有序的 `atoms` 持久 ID。`distance` 为两个 ID，`angle` 为三个，`dihedral` 为四个。名称含 1 至 64 个 ASCII 字母、数字、下划线或连字符，区分大小写，每个活动记录最多保存 1024 条。读取器验证每个端点属于活动记录。

距离用活动帧的原始笛卡尔坐标按 Å 计算。夹角以第二个原子为顶点，单位为度，范围为 0 至 180。二面角按右手规则绕第二个原子指向第三个原子的轴计算，从指向第一个原子的投影转向指向第四个原子的投影，范围为 −180° 至 180°。切帧重新计算数值，缺坐标或退化时显示不可用。命名测量保留有序端点，撤销历史和未完成的点选留在当前运行中。

含 GRO 记录的会话写为 1.2，声明必需能力 `gro_records`，该记录的 `format` 为 `gro`。如同时含命名测量，也声明 `named_measurements`。其余会话根据是否包含命名测量写为 1.1 或 1.0。1.0 文件打开后命名测量默认为空。ID 唯一性、跨表引用、帧列长度和相机轴由读取器另行核查。 [Schema 1.0](session-1.0.schema.json) · [固定 1.0 样本](../../../crates/axmol-app/tests/fixtures/session-1.0.axmol) · [Schema 1.1](session-1.1.schema.json) · [固定 1.1 样本](../../../crates/axmol-app/tests/fixtures/session-1.1.axmol) · [Schema 1.2](session-1.2.schema.json)

绑定 XTC、TRR、DCD、AMBER NetCDF 或 AMBER ASCII 后，普通保存按需读取各帧，在 128 MiB 解压 JSON 预算内内嵌坐标、时间和晶胞。读取失败或超出预算时保留已有文件。内嵌会话保留活动帧，可独立于原结构和轨迹重开。模拟步号由绑定的轨迹提供，内嵌会话只保存帧序号。TRR、DCD、AMBER NetCDF 和 AMBER ASCII 使用内嵌保存。

**Save linked session** 和 `save_session --external-xtc "work.axmol"` 写出会话 1.3，声明必需能力 `external_xtc`。每个链接记录内嵌拓扑、源原子顺序和一份首帧快照。顶层 `external_xtc` 数组按持久 `record` ID 绑定该记录，另存相对 `path`、完整 XTC 字节的 `sha256`、`frame_count` 及 `atom_order: "source_atom_order_v1"`。链接记录的帧 ID 为一基序号 `frame-1`、`frame-2` 等，由已核验的轨迹恢复。视图中的选区与测量继续通过持久原子 ID 绑定。 [Schema 1.3](session-1.3.schema.json)

正交相机和普通 XYZ 记录从会话 1.4 起支持。正交相机声明 `orthographic_camera`，并在 `view.camera.projection` 写入 `"orthographic"`。XYZ 记录声明 `xyz_records`，对应记录的 `format` 为 `xyz`，各数据块仍独立保存。两者同时使用时声明两项能力。透视相机省略 `projection`，缺少该字段的会话恢复为透视。 [Schema 1.4](session-1.4.schema.json)

会话包含显式原子配色时写为 1.5，声明 `surface_color_overrides`，并在相应原子状态中保存 `explicit_color: true`。旧版会话中，只有与默认元素色不同的颜色会被推断为显式配色。 [Schema 1.5](session-1.5.schema.json)

多来源或对象树经过编辑的场景默认写为 1.6，顶层声明 `object_tree`。`sources` 中每项由 `id` 和该来源的 `state` 组成，`state` 使用 1.0 至 1.5、1.7、1.8、1.10 至 1.15、1.18 和 1.19 的单来源会话结构，并保存各自的表面范围、颜色和透明度。`active_source` 指定活动对象，其相机用于整个场景。`tree` 是有序节点数组，成员包括 `id`、`name`、`parent`、`group` 和 `visible`，根节点的 `parent` 为 `null`，兄弟节点按数组中的位置排序。对象可以另存 `palette` 及跨记录的 `representations` 开关。节点 ID 在场景内唯一，每个来源有且仅有一个对象节点，父节点必须是组。读取器校验来源关联、环、32 层深度及最多 4096 个节点。 [Schema 1.6](session-1.6.schema.json) · [使用对象树和命令](../../user-guide/desktop-commands.md#右侧对象树与-scene-命令)

单来源会话启用水点或保存水点的原子范围时使用 1.7，声明 `water_dots`。启用时写入 `view.style.water_dots: true`，`view.representations.water_dots` 保存原子 ID 列表或 `null`。旧会话缺少这两个字段时恢复为水点关闭。 [Schema 1.7](session-1.7.schema.json)

包含 TOP/ITP + GRO 配套记录的单来源会话使用 1.8，声明 `gro_topology_records`。记录的 `format` 为 `gro_topology`，`bonds` 保留显式的连接或空表，`atoms` 保留可用的源原子类型和部分电荷。普通保存可移走 TOP/ITP、GRO 和轨迹，链接保存仍需要配套的 XTC 文件。 [Schema 1.8](session-1.8.schema.json)

仅增加命名场景测量的对象树会话写为 1.9，声明 `object_tree` 和 `scene_measurements`。顶层 `scene_measurements` 以名称为键，最多 1024 条。每条保存 `kind` 和有序的 `atoms`，端点由 `source` 节点 ID、`record` 持久 ID 和 `atom` 持久 ID 组成。读取器在替换当前场景前验证每个端点的来源、记录及原子。数值直接用各来源当前帧的原始笛卡尔坐标计算，场景测量不应用周期边界。来源切到其他记录时端点暂不可用，切回即恢复。 [Schema 1.9](session-1.9.schema.json) · [桌面操作](../../user-guide/desktop-commands.md#多对象表面和测量)

包含 PDBQT 或 PQR 记录的单来源会话写为 1.10，声明 `pdb_variant_records`。PDBQT 的每个 pose 保留为独立记录。原子字段 `ligand.partial_charge_source` 标为 `pdbqt` 或 `pqr`，对应源原子类型和 Å 半径分别保存在 `ligand.source_type` 与 `ligand.radius_angstrom`。PDBQT 可选的 `pdbqt_torsion_trees` 保留根原子、分支轴、父分支索引、分支直属原子和可用的 `TORSDOF`。树中的原子序号来自源文件，只在当前记录内引用。1.6 和 1.9 场景均可内嵌 1.10 来源。 [Schema 1.10](session-1.10.schema.json)

包含 coreCIF 记录的单来源会话写为 1.11，声明 `crystal_cif_records`。`crystal_cif` 记录内嵌晶胞、位点占有率、可用的各向同性 B 因子、已展开坐标及其显式键。每个展开位点均有独立的会话 ID，源原子标签可重复。1.6 和 1.9 场景均可内嵌 1.11 来源。 [Schema 1.11](session-1.11.schema.json)

包含 AMBER 或 CHARMM 配套记录的单来源会话写为 1.12，声明 `md_topology_records`。记录格式为 `amber_topology` 或 `charmm_topology`，内嵌源原子顺序、显式键表、原子类型、部分电荷及其来源。普通保存内嵌坐标帧，PSF 配套 DCD 的所有帧及活动帧位置均可离线恢复。1.6 和 1.9 场景均可内嵌 1.12 来源。 [Schema 1.12](session-1.12.schema.json)

包含 GROMACS TPR 的单来源会话写为 1.13，声明 `tpr_records`。记录格式和部分电荷来源为 `tpr`，保留源原子顺序、显式键表、A 态原子类型和部分电荷。普通保存内嵌全部坐标帧和适用的三维周期晶胞。选择外链 XTC 时坐标帧由原轨迹提供，TPR 拓扑仍内嵌。1.6 和 1.9 场景均可内嵌 1.13 来源。 [Schema 1.13](session-1.13.schema.json)

包含 CML 的单来源会话写为 1.14，声明 `cml_records`，记录格式为 `cml`。会话内嵌源原子 ID、元素、形式电荷、同位素、显式键及键级、源坐标和坐标维数。1.6 和 1.9 场景均可内嵌 1.14 来源。 [Schema 1.14](session-1.14.schema.json)

包含 Maestro 的单来源会话写为 1.15，声明 `maestro_records`，记录格式为 `maestro`。会话内嵌源行号、链和残基身份、显式键、源坐标和记录属性。定义了 `r_m_charge1` 的原子以 `partial_charge_source: "maestro"` 保存其部分电荷。1.6 和 1.9 场景均可内嵌 1.15 来源。 [Schema 1.15](session-1.15.schema.json)

编辑后的键若需要改变距离推断规则，单来源状态使用 1.18，声明 `bond_inference_edits`。`bond_inference_override` 保存原有推断开关，`suppressed_bonds` 以文件内稳定原子 ID 保存排除的原子对。1.6、1.9、1.16、1.17 和 1.20 场景可以内嵌该来源。 [Schema 1.18](session-1.18.schema.json)

偏离默认值的键显示设置使用单来源状态 1.19，声明 `bond_display`，包含 `valence`、`aromatic` 和 `spacing`。旧来源恢复为 `offset`、`dashed` 和 `1.0`。多对象场景在各来源分别保存设置。 [Schema 1.19](session-1.19.schema.json)

删减原子的外链 XTC 来源使用 1.25，声明 `external_xtc` 和 `trajectory_atom_projection`。`atom_order.retained_source_slots_v1` 保存原始绑定种子 `seed`（含一帧 Å 坐标及完整拓扑）与按当前原子顺序排列的原始零基索引 `slots`。恢复时核对原轨迹指纹、帧数、严格递增的索引以及保留原子的元素、名称、altloc、残基和链身份，再提交整个会话。重复删减直接组合到原始索引。普通内嵌会话保存删减后的全部帧，无需这一外链特性。现有场景格式可内嵌 1.25 来源。 [Schema 1.25](session-1.25.schema.json)

大轨迹坐标修改的关联会话使用 1.26，声明 `external_coordinate_edits` 和 `external_xtc`。相应外链记录增加 `coordinates: {path, sha256}`，指向与会话同目录、按内容摘要命名的 `.axcoords` 文件。该文件以 `AXCOORD1`、小端 u64 原子数／帧数／帧偏移表和逐帧 MessagePack 保存 f64 可缺失坐标、occupancy、B-factor、晶胞及时间；每份最多 64 GiB、1000000 帧。拓扑由会话恢复，原始 XTC 继续用于绑定及指纹验证；当前权威坐标由附属文件提供。删减映射可与此能力组合，写出附属文件时使用当前原子顺序。重开先核对两类文件的摘要、尺寸和索引，再把坐标复制到私有临时文件，避免外部文件后续变动改变已打开场景。源轨迹不写回，撤销仅共享不可变文件句柄；关联保存的拓扑／显示／种子帧 JSON 上限单独设为 512 MiB，读取同样有界。普通内嵌保存继续物化实际处理结果并受既有 128 MiB 载荷限制。 [Schema 1.26](session-1.26.schema.json)

从 1.27 起，对象的 Cartoon、Sticks 或 Spheres 扩展参数偏离默认值时，来源会话声明 `representation_styles` 并在 `view.style` 内保存同名字段。对象树场景中任何来源启用该能力时，场景根也声明该能力。RGB 分量和透明度在 0–1，Cartoon 尺寸以 Å 保存，球棒半径比无量纲。旧版会话缺少该字段时采用 AXMol 默认样式。 [Schema 1.27](session-1.27.schema.json)

任一来源的 Sticks 多重键比例或 Lines 的颜色、排布、偏移量偏离默认值时，该来源与上层对象树写出 1.28 并声明 `bond_appearance`。来源在 `view.style.bond_appearance` 保存 `stick_valence_scale`（0.25–3）、`line_color`（可空的 0–1 线性 RGB）、`line_valence_mode`（`screen`、`symmetric` 或 `offset`）和 `line_valence_size`（0.01–0.5 Å）。缺少整组设置时采用比例 1、底层配色、屏幕间距和 0.06 Å 的分子空间偏移基准。 [Schema 1.28](session-1.28.schema.json)

对象的 Cartoon 螺旋模式或圆柱半径偏离默认值时，该来源与上层对象树写出 1.29 并声明 `helix_cylinder`。来源在 `view.style.representation_styles.cartoon.helix_cylinder` 保存 `mode`（`ribbon`、`curved` 或 `straight`）与 `radius`（0.01–5 Å）。缺少该字段时采用椭圆带和 2.25 Å 的圆柱半径。 [Schema 1.29](session-1.29.schema.json)

带状螺旋使用非默认截面时，该来源与上层对象树写出 1.30 并声明 `helix_profile`。`view.style.representation_styles.cartoon.helix_profile` 保存 `rectangle`、`rounded` 或 `dumbbell`。缺少该字段时使用椭圆。圆柱模式可以独立声明 `helix_cylinder`，并保留切回带状螺旋时使用的截面。 [Schema 1.30](session-1.30.schema.json)

开启螺旋箭头或修改箭头宽长倍数时，该来源与上层对象树写出 1.31 并声明 `cartoon_arrows`。`view.style.representation_styles.cartoon.arrowheads` 保存 `helices`、`width`（0.75–2.5）及 `length`（0.5–1.5）。旧会话采用关闭螺旋箭头及 1 倍宽长，既有 `fancy_sheets` 继续控制 β 链箭头。 [Schema 1.31](session-1.31.schema.json)

活动记录中存在分段 Cartoon 时，该来源与上层对象树写出 1.32 并声明 `cartoon_dash`。`view.cartoon_dash` 保存分段残基对应的稳定原子 ID，恢复时解析并展开到完整蛋白残基。Cartoon 显隐仍保存在原有表示字段。清除全部分段样式后省略该字段。 [Schema 1.32](session-1.32.schema.json)

自定义 Putty 映射的来源和上层对象树写出 1.33 并声明 `putty_mapping`。`view.style.representation_styles.cartoon.putty` 保存 `attribute`、按最小和最大顺序保存的 Å 半径 `radius_range`，以及 `power`。应用拒绝倒置或超出范围的半径。缺少映射时保留默认 B-factor、0.2–0.6 Å 和指数 1。 [Schema 1.33](session-1.33.schema.json)

非默认蛋白主链采样的来源和上层对象树写出 1.34 并声明 `backbone_sampling`。`view.style.representation_styles.cartoon.sampling` 保存 `longitudinal`（4–24 的偶数）与 `radial`（`eight` 或 `sixteen`）。缺少字段时两项均为 8。 [Schema 1.34](session-1.34.schema.json)

属性着色的来源和上层对象树写出 1.35，声明 `property_colors`。来源按稳定原子 ID 保存 Surface、全表示和主链的线性 RGB 覆盖。Coulombic 模式保存对位电荷、目标 ID、三个阈值及其颜色，恢复后用当前帧位置重新求取表面电势。 [Schema 1.35](session-1.35.schema.json)

使用 MLP、芳香环 Face／Edge、电离位点渐变或局部 SASA 时写出 1.36，声明 `surface_fields`。来源按稳定原子 ID 保存目标范围及 SASA 样本，并保存方法、阈值和线性 RGB 色阶。恢复从来源拓扑重建原子系数或环成员，取当前帧坐标求值。 [Schema 1.36](session-1.36.schema.json)

存在选区光照时写出 1.37，声明 `selection_lighting`。来源视图按稳定原子 ID 保存 `[ambient, direct, reflect, specular, shininess]`，每项为数值或表示继承当前视口设置的 `null`。 [Schema 1.37](session-1.37.schema.json)

存在 Sticks 原子颜色覆盖时写出 1.38，声明 `stick_colors`。来源视图按稳定原子 ID 保存线性 RGB。其余原子沿用对象的棒颜色设置及通用配色。 [Schema 1.38](session-1.38.schema.json)

当单个对象的 Coulombic 电荷表或局部 SASA 面积表超过 8,192 项时，写出 1.39，声明 `large_surface_fields`。字段结构和原子 ID 对应规则延续 1.35 和 1.36。 [Schema 1.39](session-1.39.schema.json)

当对象使用多个表面渐变，或需要保存普通颜色与表示材质的覆盖顺序时，写出 1.40 并声明 `layered_colors`。局部表面场使用互不重叠的原子 ID 掩码。旧会话按原定义恢复。 [Schema 1.40](session-1.40.schema.json)

对象调整水点半径、颜色或透明度时写出 1.41，声明 `water_dot_style`。样式保存在该来源的 `view.style.water_dot_style`。缺省使用 0.20 Å 的半径、不透明材质和原子颜色，默认样式沿用原有会话版本。 [Schema 1.41](session-1.41.schema.json)

命名选区建过独立表面时写出 1.42，并声明 `selection_surfaces`。场景的同名字段以选区名称为键保存显隐状态，原子成员沿用 `saved_selections`，每个来源沿用自己的坐标和表面样式。1.41 及更早会话的对象级 Surface 掩码按原范围读取。 [Schema 1.42](session-1.42.schema.json)

存在单标签偏移时写出场景 1.43，并声明 `label_offsets`。每项保存来源、标签类型和在对象样式之上叠加的两个逻辑点偏移值。分子标签用 `member` 保存持久记录 ID，以及原子、残基或链 ID。对象名称标签仅使用来源 ID。使用 1.42 及更早会话时，各标签沿用对象样式中的偏移。 [Schema 1.43](session-1.43.schema.json)

至少一个对象节点具有自定义标签样式时，场景使用 1.16 或更高版本，声明 `object_tree`、`label_style`，有场景测量时再声明 `scene_measurements`。`label_style` 保存字体族 `font`，字号 `size`，文字色 `color`，引线开关 `leader`、颜色 `leader_color`、宽度 `leader_width`，以及视口偏移 `offset`。字号、线宽和偏移以逻辑点计，颜色是 0–1 的线性 RGB。`size: null` 使用对象名称 12 点和分子标签 11 点的默认字号。缺少 `label_style` 时使用原有的白色无衬线文字。 [Schema 1.16](session-1.16.schema.json)

至少一个对象设置了分子标签时，场景写为 1.17，声明 `object_tree`、`label_content`，按实际内容再声明 `label_style` 和 `scene_measurements`。对象节点的 `label_content` 保存标签字段名，恢复时从当前记录和帧生成相应文字。 [Schema 1.17](session-1.17.schema.json)

整对象的 Surface 显隐或标签隐藏使用场景 1.20，声明 `object_tree` 和 `display_controls`，按已存在的数据额外声明标签和场景测量特性。`tree` 节点的 `representations.surface` 保存跨记录的表示开关，`labels_hidden: true` 暂停绘制已有的名称及分子标签。未携带隐藏标记的旧会话照常显示其已配置标签。内嵌单来源状态仍使用其对应版本。 [Schema 1.20](session-1.20.schema.json)

场景含显式标签底色时写为 1.21，声明 `object_tree`、`label_style` 和 `label_background`。对象的 `label_style.background` 用三个 0–1 的线性 RGB 数值保存实色底。缺少这一字段时绘制透明底，包括读入没有底色设置的旧会话。清除所有显式底色后，保存时按其余字段选择会话版本。 [Schema 1.21](session-1.21.schema.json)

通过 `label FIELD, sele` 附加到原子的标签和 `sele save NAME` 保存的场景选区写为 1.22，声明 `object_tree` 和 `selection_state`。可选的 `atom_labels` 记录原子引用、字段和隐藏状态，`saved_selections` 把小写名称映射到成员列表。两者均通过 `source`、持久 `record` 和持久 `atom` ID 定位。标签使用原子所属对象的样式，恢复成员依照当前显示记录。 [Schema 1.22](session-1.22.schema.json)

至少有一个表达式文本标签时，场景写为 1.23 并额外声明 `label_text`。文本存于该原子标签的 `content.text`，保存执行命令时生成的字符串，长度为 1 至 1024 个字符。预设字段仍用原有的 `content` 枚举值。恢复时沿用 1.22 的原子身份解析和标签显隐状态。 [Schema 1.23](session-1.23.schema.json)

包含显式对象表面颜色时，场景写为 1.24 并声明 `surface_colors`。该字段以场景源 ID 为键保存三个 0–1 RGB 通道，只应用于该对象的分子表面。清除最后一个表面颜色覆盖后按其他仍在使用的特性选择会话版本。读取时检查每个颜色的源 ID 和通道范围。 [Schema 1.24](session-1.24.schema.json)

对象节点可选字段 `label` 默认关闭。开启时以对象当前帧中心作为名称标签锚点。组和对象隐藏时不绘制对应标签。组的标签命令作用于现有后代对象，由各对象节点保存状态。

路径为相对于会话目录的 UTF-8 路径，使用 `/` 分隔，允许 `..` 访问上级目录。保存以磁盘上解析后的目录和 XTC 位置计算路径。搬迁时保持两者相对目录布局，原 GRO 或 PDB 可移走。保存时同步流式计算 SHA-256，耗时随 XTC 文件字节数增长。重开时在后台建立帧索引，核验文件、数量和指纹后恢复活动帧。轨迹缺失、被替换或验证失败时保留当前工作现场。重开后再次另存时可选择链接或内嵌。

## 版本兼容规则

| 场景或变更 | 规则 |
| --- | --- |
| 新版打开已发布的旧版会话 | 按旧版本字段解释，用显式迁移转成当前内存模型。每级迁移有固定样本和结果断言。打开操作只读取原文件，写回发生在用户保存时。 |
| 旧版打开同一数据主版本的未来次版本 | 校验全部 `required_features` 后，若已知字段能完整恢复所声明的核心状态，可用兼容只读方式打开。允许查看、切帧和截图。会话写入入口拒绝普通保存和普通另存，避免丢失未知字段。显式降级另存属于独立操作，须列出损失。 |
| 旧版遇到未来数据主版本、未知必需能力、未知关键枚举 | 返回文件版本或能力名称，让用户知道为何需要更高版本。保留当前打开的会话。 |
| 增加可选字段 | 次版本递增。新字段缺失时使用写入规范定义的语义默认值。已经发布的默认值、单位和含义保持稳定。未知扩展若是正确恢复所需，必须声明为必需能力。 |
| 改变已有字段语义、单位、身份规则或移除必需字段 | 数据主版本递增。新版通过单独的 reader 和迁移处理旧格式。只有加上可靠、经实测的转换时才提供旧版本另存。 |
| 改变压缩封装 | 按容器版本或算法号区分，新版保留既有读入路径。比如单一 gzip 成员扩展为分块压缩，需要新增封装规格及旧文件回归。 |

以新增 cartoon 表示为例。旧会话重开时，cartoon 采用旧版定义的关闭状态。新版会话若只多了供浏览的描述字段，旧版可以兼容只读打开。若会话实际启用了 cartoon，写入器必须将其标为必需能力，旧版才能明确报告缺少该表示。

兼容性由冻结的文件样本和断言定义。首版发布时保留一组真实生成的 1.0 文件，后续版本测试读取这些文件。刚写出的当前文件与同版本读取器互测只能验证本版往返。跨版测试至少检查旧版坐标和身份、按旧版约定取得默认值、未知必需能力失败、只读打开禁止覆盖。可先用构造的未来版本样本验收拒绝或只读路径，在实际发布新版后增加真实样本。

## 实施顺序

1. **封装与读写。** 在 `axmol-app` 的会话模块编解码文件头和磁盘结构，复用 gzip 后端。同步定义 1.0 的 JSON Schema，用相同样本校验磁盘结构，并测试文件长度、重复字段和引用错误。
2. **状态转换。** 以现有加载结果构造结构记录，把运行时选区和测量转换为持久引用。读取先构建整套拓扑、帧和视图，核对身份、字段和引用后一次提交，再清理待处理拾取和旧显示缓存。用同一入口接入菜单和控制台的 `save_session`、`open_session`。
3. **保存事务。** 在目标同目录写临时文件，结束 gzip 流、核对字节数和写入结果，再替换目标。模拟后半程写入失败，验证用户原会话可继续读取。
4. **桌面往返与版本回归。** 打开一个多记录文件和一个多帧结构，分别保存后移动原文件。重开检查活动记录及帧、逐原子颜色、显隐、选区、相机和测距。用同一份磁盘格式测试缺失坐标、原子重排、损坏引用、意外追加数据、未知版本和超大载荷。
5. **跨查看器场景交换。** 选取含蛋白 cartoon、配体和相机的场景，分别在 Mol* 中打开 `.mvsj` 和 `.mvsx`，核对组件范围、表示和取景。对相同场景验证 AXMol 的导入映射与不可映射字段的诊断。

第 1 至 4 步已实施。原生 wgpu 回归在移走 PDB 后打开会话，恢复第 2 帧和 2.84 Å 测量，两次导出的视口 PNG 像素相同。格式回归另覆盖三条独立 SDF 记录、原子重排、缺失坐标、超预算、损坏载荷、原子 ID 冲突和未来次版本只读。第 5 步随 MolViewSpec 支持推进。
