# 当前项目实施记录

## 当前目标

- 目标 ID：20261205-roadmap-gaps
- 目标：按已确认范围完成 M0–M5 的桌面功能缺口。
- 交付物：共享类型化命令、双投影、化学键与 DSSP、多对象和后台工作流、格式扩展、表面命中，以及 Python 包、原生命令、帮助和离屏 PNG。

## 当前会话的实施范围

- 弱 π 堆积、弱碱基堆积和偏轴阳离子–π 可从普通互作报告取得 `Uncertain` 候选。1FMN 的 U12、G27 分别在 5/5、4/5 个模型恢复，3WIP 的相邻链 Trp53 恢复 5/10 处。[验证范围](changes/2026/12.md#2026-12-16-弱-π-互作候选)

- 互作检测保留原卤键接受门槛，新增短距离、140° 至低于 150° 的边界候选；缺失形式电荷的季铵可从可靠碳单键推断。相同输入的文献正例复测找回两条卤键和九处 3WIP 同链 Trp143 候选，原有接受结果不变。[验证范围](changes/2026/12.md#2026-12-16-边界卤键与季铵电荷感知)

- mmCIF 只将可识别的共价和配位 `_struct_conn` 类型写进拓扑，其余类型按类型提示。详细互作报告可用至少两对标准 Watson–Crick 原子及碱基平面几何给出缺氢配对候选。原始 1AAY 的 28 条氢键均匹配缺氢候选，10 对碱基均匹配不确定配对，12 条锌配位端点与 1CRN 的 3 对二硫键均匹配原始标注。 [验证范围](changes/2026/12.md#2026-12-15-mmcif-连接分类和碱基配对)

- INTER4 已覆盖 17 类化学互作与 3 类空间接触。新增同号排斥、碱基堆积和金属位点，支持官能团中心、稠合环系、疏水去重、五种配位几何与候选状态。对照 AX Inter `8c85e4d` 默认规则，13 项互作测试通过，运行时仅依赖 core。尚未验证完整 RDKit 化学感知及所有真实结构的结果一致性，未接入桌面命令。

- INTER4 真实结构复验使用首帧、作者链和残基编号，并为每个残基保留一个备选构象与共享原子。独立构建通过 22 项测试，忽略 1 项 DSSP 基准。1CRN 的 3 对二硫键均匹配 SSBOND，补氢增加 315 个原子，重复规划增加 0 个。1AAY 的 3 个锌位点均匹配 AX Inter `8c85e4d`，包含 12 个供体端点、四面体分类、角度 RMS 和不确定状态。原始 1K4T 的 TTC 与 TTG 构象合计接受 4 条文献 π 堆积，TTG 的 2 条文献水桥均为不确定。1J7T 的 2 条文献氢键均报告为缺氢候选，1K4T 的 2 条文献氢键未报告候选。1IEP 使用 AX Inter 存档的 5003 个原子和 4894 条键时，4 条已接受氢键的重原子端点、距离和角度均匹配，文献另有 2 条未检出。AXMol 对原始 1IEP 执行蛋白补氢后，接受其中 3 条文献氢键。

- `reinitialize` 支持桌面全量初始化和 11 类可撤销分项初始化。样式、颜色和表示可指定对象或选区。无窗口命令和 Python 支持 7 类初始化。

- M5 多光源已支持全局主光方向和强度、补光与轮廓光强度。接触阴影跟随主光方向。非默认三灯设置使用 1.44 会话，支持撤销、重做和追加对象继承。

- M5 高级渲染首批已接入 GPU 视口边缘抗锯齿、环境光遮蔽和接触阴影。五种三维图片格式支持独立设置接触阴影。`lighting matte` 和 `lighting gloss` 复用现有光照参数。三个视口效果只在当前运行期间生效。

- M5 已支持 PNG、JPEG、TIFF、SVG、PDF。桌面 `export_image`、脚本 `export image` 和 Python `cmd.image` 共用尺寸、DPI、背景和画质参数。桌面 SVG/PDF 保留二维矢量图和矢量标注，三维分子作为位图嵌入。

- M5 桌面 `png` 独立于 `save`，指定尺寸导出支持分块 SSAA、GPU 线性降采样和可选屏幕空间环境光遮蔽。[验证范围](changes/2026/12.md#2026-12-15-png-画质)

- PDB 导入保留同名原子并在控制台警告。重复标签按源序号区分，序号缺失或重复时按源行保留该模型，独立于其他帧。无法唯一定位端点的 CONECT 会跳过并提示。已验证 `complex_extract.pdb` 桌面 append、单帧 PDB 保存和回读均为 3753 个原子。回归测试覆盖多帧换序、重复整行、缺号、重号和桌面警告。多帧 PDB 写出仍要求标签唯一。

- M5 指定尺寸 PNG 和视频帧共享离屏分块渲染。Metal 已验证 8K PNG 和双投影像素对照。[验证范围](changes/2026/12.md#2026-12-15-离屏分块渲染)

- 补氢后的 PDB 和 mmCIF 保存已验证。1CRN 经桌面 `ax h_add` 和 `save` 回读 642 个原子，名称、元素和拓扑连接端点一致，坐标分量误差不超过 0.00051 Å。PDB 保留连接，mmCIF 还写出单键键级。回读仍启用重原子距离成键。`axmol-io` 与 `axmol-app` 测试通过，本次修改文件格式检查通过。全仓格式检查受 GPU 文件格式差异影响，严格 Clippy 受 core 已有告警阻塞。

- 顶部 Sequence 的刻度、悬停、鼠标回显和选择命令使用模型残基编号，优先作者编号，缺失时取 `label_seq_id`。独立 FASTA 保留序列位置。`cargo test -p axmol-app` 通过 311 项，忽略 92 项，覆盖跨链重放、插入码、负数、零和跳号。格式检查通过，严格 Clippy 受 core 和 app 既有告警阻塞。

- INTER3 已实现。analysis 提供 `hydrogen::plan` 和 `features::perceive`，App 和 Python 的 `h_add` 通过 IO 一次写入氢及单键。1CRN 从 327 增至 642 个原子，验证选区、重复执行、二硫键、重原子坐标、桌面会话重开及 Python 3.13 调用。仅支持固定模板与单帧编辑，未做 pH 预测或能量优化。

- INTER2 已完成。`Report::between` 按两端原子键查询，`calculate_detailed` 另报 8 Å 内重原子接触和常见供体缺氢候选。7 项互作测试通过，覆盖水桥端点、拓扑检查、距离边界和缺氢判定。运行时依赖仍只有 core。

- INTER1：`axmol-analysis::interactions::calculate` 返回单帧残基间互作候选、稳定参与方和几何结果，仅依赖 core，未接入桌面。6 项集成测试通过，1CRN 三对二硫键与 SSBOND 一致。未验证与 AX Inter 全量等价；严格 Clippy 仍受原有 unit_cell、SASA 和 DSSP 测试告警阻塞。

- GRO 和配套拓扑、SDF/MOL、OpenDX 在读取或解析循环中检查取消。SDF 每个输入最多 1 万条记录和 200 万原子。内嵌帧共享坐标和属性，会话重建前释放解压后的 JSON。 [验证与测量](changes/2026/12.md#2026-12-15-其他-io-路径修复)
- I/O 审查跟进已修复文本 CIF 解析停滞和 PDB/mmCIF 取消。PDB/mmCIF reader 限制为 128 MiB。mmCIF 归一化借用原子身份字段，20 万原子单帧样本实测峰值 RSS 中位数约 530 MiB。 [测量和验证](changes/2026/12.md#2026-12-15-mmcif-归一化内存)
- 目标 ID 为 20261214-ses-gpu-mesh。
- SES 完整建网使用 8³ 活动块，四面体提取复用同一立方体内的共享边。
- 已通过 31 项 Metal 离屏检查。1TII 0.50 Å 的 GPU 建网中位数从 85.85 ms 降到 57.89 ms。 [测量条件及其他输入](../benchmark-grounded-method-research/rust-molecular-viewer/gpu-representation-plan.md#ses-活动块与共享边)

## 上一会话的实施范围

- 目标 ID：20261214-surface-build-performance
- 目标：缩短 Surface 首次建网的 CPU 准备和 GPU 提取耗时。
- 交付物：SES 膨胀原子场并行采样、GPU 同号单元跳过、CPU 逐位对照及 Metal 离屏验证。
- 本会话状态：实施和验证完成。

- 目标 ID：20261214-scene-selection-scaling
- 目标：降低多实例布尔选择、桌面命名选区和稀疏位图遍历的开销，验证正交晶胞的周期邻域索引。
- 交付物：保持选区成员和显式最小镜像语义的实现、回归测试和性能对照。
- 本会话状态：实施和验证完成。

- 目标 ID：20261214-scene-spatial-selection
- 目标：提高大场景笛卡尔 `within` 和 `around` 查询速度。
- 交付物：场景复用选择库的 k-d 树，沿用临界值和最小镜像语义，比较原子成员与查询耗时。
- 本会话状态：实施和验证完成。

- 目标 ID：20261211-standalone-structural-analysis
- 目标：从输入拓扑和坐标帧独立计算 DSSP 与逐原子、残基、链 SASA。
- 交付物：分析 crate、桌面复用、沿用参考样本和外部 Rust 示例。
- 本会话状态：实施和验证完成。

- 目标 ID：20261211-standalone-geometry
- 目标：外部 Rust 程序可直接测量坐标、应用刚体变换并拟合已匹配的点对。
- 交付物：core 几何与 RMSD 接口、桌面命令复用和独立运行示例。
- 本会话状态：实施和验证完成。

- 目标 ID：20261211-structural-queries
- 目标：独立 Rust 调用可遍历结构层级、查询成键邻居及空间接触，并导出选区。
- 交付物：拓扑层级与连接图、单帧邻域和接触 API、仓库外可运行示例。
- 本会话状态：实施和验证完成。

- 目标 ID：20261211-standalone-molecular-selection
- 目标：其他 Rust 项目可独立筛选原子和残基、查询规范化拓扑中的键，并将选择结果交给已有的结构编辑接口。
- 交付物：仅依赖 core 的选择 crate、成对键查询、外部 Cargo 使用示例和兼容性验证。
- 本会话状态：实施和验证完成。

- 目标 ID：20261211-editing-label-drag
- 目标：编辑模式用 Ctrl＋左键拖动原子、选区和单个标签。
- 交付物：标签命中、引线跟随、命令回放、撤销与会话恢复。
- 本会话状态：实施和验证完成。

- 目标 ID：20261211-vina-pdbqt-preparation
- 目标：从独立 Rust I/O 准备 Vina 所需的配体和刚性受体 PDBQT。
- 交付物：Meeko 运行时适配器、输入输出约束、错误诊断和真实工具验证。
- 本会话状态：实施和验证完成。

- 目标 ID：20261210-standalone-io
- 目标：补齐独立 Rust 调用的序列、分子图、三维结构和轨迹读写。
- 交付物：FASTA 双向 I/O、链序列提取、自建结构写出、配体和轨迹写出、文件声明的生物组装展开。
- 本会话状态：实施和验证完成。

## 项目边界

- 根目录：`<repo-root>`
- 当前范围：实施路线中的命令与相机、成键与二级结构、多对象与后台任务、格式扩展、表面拾取及 M5。
- 依赖：沿用既有 Cargo.lock。本轮使用 Rust 1.99.0、macOS 15.7.7 arm64、Apple M4 Metal 和 CPython 3.13.7。
- 不在本轮范围内：改写既有里程碑、扩大格式兼容承诺或改动与缺口无关的功能。

## 当前状态

- 阶段：实施中
- 开工判定：允许开工
- 是否需要联网：否
- 多 agent：未使用

## 活动计划

| Step | Status | Deliverable | Verification | Notes |
| --- | --- | --- | --- | --- |
| VINA-PDBQT-EXPORT | completed | 已准备 PDBQT 的单配体和刚性受体写出模式 | Vina 1.2.7 对 PKMYT1、ROR1、DCAF1 的逐项评分与原始输入一致，124 项 I/O 全 feature 测试通过 | [字段范围与实测](changes/2026/12.md#2026-12-14-vina-兼容-pdbqt-写出) |
| SCENE-SELECTION-SCALING | completed | 多实例布尔选择、命名选区、稀疏位图和正交周期邻域 | 469 项工作区、80 项无桌面测试通过，覆盖实例顺序、命名选区恢复和周期截止值 | 8,192 个实例的布尔查询由 29.31 ms 降至 0.68 ms，8,192 原子的正交周期查询由 234.02 ms 降至 1.63 ms。 [测量条件](changes/2026/12.md#2026-12-14-多实例与周期选择扩展) |
| SCENE-SPATIAL-SELECTION | completed | 场景 `within` 和 `around` 复用 k-d 树 | 464 项工作区、77 项无桌面测试通过，按原子和实例身份对照逐对结果 | 90,944 原子的 4 Å 查询在 Apple M4 Release 上由 328.65 ms 降至 10.24 ms。 [测量条件](changes/2026/12.md#2026-12-14-场景空间选择索引) |
| STRUCTURAL-ANALYSIS | completed | 独立 DSSP 与 SASA，桌面共用计算 | 463 项工作区、76 项无桌面、9 项 Python 安装测试和仓库外 1CRN 示例通过 | 分析库仅依赖 core |
| STANDALONE-GEOMETRY | completed | 公开测量、刚体变换和已匹配点对的叠合 | 459 项工作区、80 项无桌面和仓库外 1CRN 验证通过 | 桌面测量和 `align` 共用 core |
| STRUCTURAL-QUERIES | completed | 层级与连接图、单帧邻域和接触、选区导出 | 456 项工作区、80 项无桌面和 2 项仓库外测试通过 | 单帧笛卡尔距离，保留拓扑键来源 |
| STANDALONE-SELECTION | completed | 独立拓扑选择、残基展开和键查询 | 452 项工作区、80 项无桌面及 2 项仓库外集成测试通过 | 保留 `axmol_app::select` 路径 |
| EDITING-LABEL-DRAG | completed | Ctrl＋左键拖动原子、选区或单标签，引线随文字边缘调整 | 450 项工作区测试、1 项 Metal 拾取、3 项原生 PNG 回归及 1.43 Schema 通过 | 标签命中优先，偏移按对象、记录与标签身份保存 |
| LIGAND-SDF-REPAIR | completed | SMILES 模板修复 SDF 键级和形式电荷 | 448 项工作区与 122 项 I/O 全 feature 测试通过，乙醇和苯产物由 Vina 1.2.7 读入 | Chematic 校验模板，拒绝显式氢不匹配和歧义，适用于无显式立体标记的单分子 SDF |
| VINA-PDBQT-PREP | completed | 单配体和刚性受体的 Meeko 准备入口 | Meeko 0.6.1 和 0.8.0 输出均通过 Vina 1.2.7 读入，445 项工作区和 119 项 I/O 全 feature 测试通过 | 配体为带显式氢的 3D SDF／MOL2，受体为重原子完整的单模型 PDB／ENT |
| STANDALONE-IO | completed | FASTA、链序列、自建结构、配体、组装与轨迹的公开接口 | 443 项工作区测试、117 项 I/O 全 feature 测试、仓库外 Cargo 调用及格式检查通过 | XTC 和 AMBER 轨迹可读，TRR 和 DCD 可写。组装定义与声明序列从源结构读取。 |
| CRATE-SOURCE-LAYOUT | completed | 桌面目标、导入格式和 Python 绑定的源码归位 | 434 项工作区、88 项无桌面、39 项 Rust Metal、9 项 Python 安装测试及 54 项桌面自检通过 | Cargo 目标和 features 与迁移前一致。公开 API 从原入口导出。 |
| SHARED-IMPLEMENTATION | completed | 共享选择谓词和命名选区、模型帧装配、DSSP 后台任务 | 434 项工作区、88 项无桌面、32 项离屏测试通过，格式检查通过 | 严格 Clippy 排除仓库已有告警类别后通过，零匹配 `ax select` 仅在运行期间保留 |
| SURFACE-SEPARATE-COMMAND | completed | 一次开启指定对象的独立表面 | 419 项应用与导入、38 项 Metal 离屏测试通过 | 支持对象列表、组及全场景，沿用对象级 Surface 和会话 |
| SELECTION-SURFACE | completed | 命名选区独立建网、树行显隐和离屏出图 | 418 项应用与导入、88 项无桌面、38 项 Metal 离屏测试通过 | 按源对象分别建网，沿用当前帧坐标和表面计算参数。[桌面命令](../user-guide/desktop-commands.md#多对象表面和测量) |
| SURFACE-BUILD-PERFORMANCE | completed | SES 膨胀原子场分片并行，GPU 跳过角点同号的单元 | 1TII 的 SES CPU 准备 101.63 → 48.99 ms，GPU 完成 81.43 → 77.32 ms。串并行场采样逐位一致 | [实测条件和验证](../benchmark-grounded-method-research/rust-molecular-viewer/gpu-representation-plan.md#并行准备与同号单元跳过) |
| SURFACE-INCREMENTAL | completed | 新网格通过 GPU 校验后替换旧表面，固定网格内复用未变场块和三角面 | 416 项应用与导入、88 项无桌面、36 项 Metal 离屏测试通过。四种网格与完整重算一致，SES 口袋开闭、表面拾取和取消通过 | SES 保留全局探针连通检查。实际大轨迹更新耗时待测。[表面增量更新](../benchmark-grounded-method-research/rust-molecular-viewer/gpu-representation-plan.md#首次显示和轨迹中的表面更新) |
| SURFACE-OBJECT-BOUNDARIES | completed | 从选区或对象树菜单创建独立分子对象并复用对象级 Surface 网格 | 416 项应用与导入测试、32 项 Metal 离屏测试通过。验证链间 SES 连续、跨对象独立拾取、撤销和会话重开 | 复制单个源对象的当前显示帧。[命令用法](../user-guide/desktop-commands.md#独立对象的-surface) |
| HOLLOW-HELIX | completed | 直／弯螺旋管两端封盖，管内保留空腔，loop 单独绘制 | 应用默认测试及 31 项 Apple M4 Metal 离屏回归通过，覆盖端盖显示、半透明和拾取 | 内径为外径的 80% |
| OBJECT-REPRESENTATION-TREE | completed | 对象行保留，子项独立显隐，提供 A/S/H/L/C 菜单并回显命令 | 304 项应用测试通过，含 184 点宽度的嵌套子行菜单和 Surface 属性配色范围 | [桌面操作](../user-guide/desktop-commands.md#右侧对象树与-scene-命令) |
| TURN-ALIGN | completed | 按视图轴旋转、在两个对象之间拟合单条蛋白链 | PyMOL 3.1.0 朝向矩阵对照，1CRN 刚体拟合、撤销及 Metal PNG | 当前记录和显示帧。 [命令](../user-guide/desktop-commands.md#蛋白结构对齐) |
| WATER-REPRESENTATIONS | completed | Water Dots 保持独立默认表示，show 增加显示，as 替换所选表示 | 工作区、无桌面及 wgpu 回归，覆盖水有键和单氧结构与撤销 | 孤立水氧按普通无键原子的 Sticks 规则绘制 |
| WATER-DOT-STYLE | completed | 水点的半径、颜色和透明度 | 415 项工作区、88 项无桌面、Metal 出图及 1.41 Schema | 默认半径 0.20 Å |
| STICK-PRESETS | completed | 棒预设和公共色卡历史 | 291 项应用、88 项无桌面、交互、历史文件重开及 Metal PNG | 按应用次数排序，同次数取最近使用 |
| COLOR-TRANSITIONS | completed | 分子表面、键和主链交界颜色过渡 | 411 项工作区、88 项无桌面、28 项 wgpu 回归，1CRN 与双色键 Metal 出图 | 相机旋转复用表面及属性标量。 [生成和旋转测量](../benchmark-grounded-method-research/rust-molecular-viewer/gpu-representation-plan.md#首次显示和轨迹中的表面更新) |
| COLOR-OVERRIDES | completed | 对象、选区和表示的着色覆盖 | 288 项应用、88 项无桌面、15 项 Metal 表面回归，1CRN 离屏 PNG 和 1.40 会话 | 选区外保留原渐变 |
| SURFACE-COLOR-ACCELERATION | completed | 局部属性邻域索引与重复顶点标量复用 | 285 项应用、88 项无桌面、14 项 Metal 表面回归，1CRN 两种离屏 PNG 会话往返 | 1TII MLP 首次着色 226.60 → 15.12 ms；整窗遮挡超时 |
| LARGE-SURFACE-FIELDS | completed | Surface SASA 和 Coulombic 去除 8192 拒绝并分批累加 | 9S60 原始对象、8,193 项 GPU 数值、会话重开通过 | SASA 累加加权面积和权重，电势保留远场 |
| STICK-ATOM-COLOR | completed | Sticks 选区颜色、CPK 和常用元素色卡 | Apple M4 Metal 像素隔离、菜单命令回显、撤销及会话往返通过 | 棒的球头与键端共用覆盖值 |
| SELECTION-LIGHTING | completed | 当前选区、命名选区和对象的五项光照覆盖 | 同一 PDB 的配体棒及表面与蛋白 Cartoon 像素隔离，撤销、会话往返通过 | 切帧沿用原子样式，调光复用表示几何 |
| SURFACE-LOCAL-UPDATE | completed | 分段测量首次 SES，优化 CPU 探针场与外部连通扫描 | 1TII Release Metal、体素连通对照、SES 数值与桌面切帧通过 | 稀疏网格和帧间增量另按轨迹预算验证 |
| SURFACE-FIELD-CACHE | completed | GPU 缓存表面顶点标量，相机操作复用 | 1TII Metal 旋转和 1CRN 五种渐变 PNG 对照 | 几何及贡献项变化时重新采样 |
| SURFACE-FIELDS | completed | Face／Edge、MLP、Coulombic、局部可电离位点及 SASA 表面着色 | 应用、无桌面、Metal PNG 与会话往返通过 | 导入电荷优先，蛋白 PDB 提供 ff14SB 模板 |
| PROPERTY-COLOR-METHODS | completed | Discovery Studio、ChimeraX 和可复现方法对照 | 核对公开资料及 ChimeraX 固定提交 | [计算定义与参考](../benchmark-grounded-method-research/rust-molecular-viewer/property-color-research.md) |
| PROPERTY-COLOR | completed | Surface 与全部表示的属性三点色阶、残基平均和独立表面电势 | FreeSASA 对照、Metal 像素及 1.35 会话重开验证通过 | [数值、范围与后续方法](../benchmark-grounded-method-research/rust-molecular-viewer/property-color-research.md#sasa-与-metal-实测) |
| MOVIE-PLAN | completed | 对照 PyMOL 时间线及编码，验证现有 AXMol 逐帧路径 | 实际 XTC 生成 90 帧 H.264 样片，`ffprobe` 核对 960 × 540、30 FPS 和 3 秒 | [方案及验收](../benchmark-grounded-method-research/rust-molecular-viewer/movie-plan.md) |
| MOVIE-ENCODER-EVAL | completed | 本机对照 FFmpeg、OxideAV crates 和 `remade_ffmpeg_rs` | 三种输出均完整解码，发现 OxideAV 30 FPS 时长误差和 Remade 分数 FPS 的 CLI 输出异常 | [版本、条件和结果](../benchmark-grounded-method-research/rust-molecular-viewer/movie-plan.md#编码后端评估2026-12-08) |
| MOVIE-EXPORT | completed | 流式导出 H.264 MP4，支持单区间、步长和两端定格 | Metal 上实际 XTC 核对 24、30、60 和 30000/1001 FPS 的帧数、PTS 和时长，另验证编码器缺失和管道取消 | 调用本机 FFmpeg，磁盘只暂存编码容器 |
| MOVIE-TIMELINE | pending | 预览单个轨迹区间，记录、删除和插值相机关键帧 | 固定轨迹转动、轨迹和相机同步变化、短弧方向和关键帧命中已验证 | 下一阶段支持多区段、会话保存和场景事件 |
| PLAYBACK-PROTEIN | completed | 二级结构参考赋值按多帧记录复用，主链或表面暂不可用时用当前帧原子预览 | 270 项应用默认测试及 3 项 Metal 回归通过；10,001 帧 XTC 从 9950 播放到末帧，期间没有触发 DSSP | `dssp on` 从显示帧重新赋值，`dssp list` 报告参考帧 |
| PLAYBACK-RATE | completed | 目标 FPS、实时改速、延迟与不限速语义，按换帧期限请求重绘 | 270 项应用默认测试和 5 项原生 Metal 播放回归通过。大轨迹前台 `play 30` 的坐标换帧 p95 为 34.0 ms（XTC）和 34.3 ms（smooth） | 逐帧播放到末帧，前台测量覆盖坐标更新。 [测量条件](../benchmark-grounded-method-research/rust-molecular-viewer/playback-performance.md#前台换帧间隔2026-12-08) |
| BACKBONE-QUALITY | completed | 蛋白主链的纵向采样与 8／16 边截面 | 387 项工作区、84 项无桌面和 23 项 Metal 测试通过，原生 PNG 与会话往返一致 | 沿用共用主链供 Cartoon、Ribbon 和 Putty；核酸采样独立 |
| PUTTY-MAPPING | completed | Putty 属性、最小和最大半径及幂指数 | 385 项工作区、83 项无桌面、23 项 Metal 测试通过，原生会话 PNG 往返一致 | B-factor 和占有率读取当前帧，部分电荷来自导入记录 |
| CARTOON-DASH | completed | 残基级分段 Cartoon 与恢复自动样式 | 383 项工作区、82 项无桌面、23 项 Metal 测试通过。覆盖间隙、选区、撤销及原生会话 PNG 往返 | 分段沿蛋白主链，继承 Cartoon 的显隐、颜色及透明度 |
| CARTOON-ARROWS | completed | 螺旋箭头和独立宽长控制 | 382 项工作区、82 项无桌面、22 项 Metal 测试通过，覆盖面板回显、尺寸、GPU 拾取和会话 PNG 往返 | 默认只画 β 箭头，1CRN 原生默认 PNG 与升级前逐像素一致 |
| HELIX-PROFILES | completed | α 螺旋的矩形、圆角、哑铃截面及对象设置 | 380 项工作区、81 项无桌面及 22 项 Metal 测试通过，覆盖面板点击、凹腰端面、拾取及原生会话 PNG 往返 | 椭圆仍为默认。圆柱模式独立，哑铃腰部采用固定比例 |
| HELIX-RIBBON-SHAPE | completed | 带宽沿螺旋轴投影，段内样条保留转弯弧度，默认半宽 1.10 Å | 306 项应用默认及 31 项 Metal 测试通过。1CRN A7–19 和 1TII H57–74 对照 PyMOL 3.1.0 | [参考算法](../benchmark-grounded-method-research/rust-molecular-viewer/source-tracking.md#α-螺旋的带宽方向与曲线) |
| HELIX-CYLINDER | completed | Cartoon 弯曲、直圆柱、半径设置与会话 1.29 | 379 项工作区、81 项无桌面、9 项 Metal 测试通过，覆盖面板点击、轴线、半径与拾取。原生 PNG 会话往返逐像素一致 | 默认椭圆螺旋带，圆柱默认半径 2.25 Å |
| BOND-APPEARANCE | completed | Sticks 多重键比例、Lines 的分子空间偏移与颜色，提供命令、面板和会话 1.28 | 376 项工作区、80 项无桌面、9 项 Metal 测试通过；原生 PNG 重开逐像素一致 | AXMol 默认采用屏幕间距，模式 0／1 使用分子空间几何 |
| REP-SETTINGS | completed | Cartoon、Sticks 与 Spheres 的对象级参数、面板及会话 1.27 | 375 项工作区测试、80 项无桌面应用测试、10 项 Metal 绘制与拾取回归通过；原生 PNG 重开逐像素相同 | 核对 PyMOL 的截面、方向与箭头行为，沿用 AXMol 默认外观 |
| PLAYBACK-PERF | completed | 缓存水分类、合并坐标／边界遍历、精简几何分配、复用 GPU 上传及逐帧切片解码，初始 30 FPS | 373 项工作区、79 项无桌面、三项 Metal 回归通过；实际大轨迹播放与 PNG 像素对照 | 保留每帧顺序和权威坐标；smooth 仍有速率波动，屏幕呈现待未遮挡窗口验收 |
| LARGE-SMOOTH | completed | 分帧平滑、磁盘结果、后台提交及关联会话 1.26 | 67 组 PyMOL 对照、369 项工作区及 76 项无桌面测试，实际 326,525 × 1001 轨迹完成平滑／播放／撤销／保存恢复 | 两次探针计算 129.016／179.206 s，RSS 约 1.08／1.18 GiB；完整窗口流程 RSS 约 1.98 GiB；源 XTC 不变 |
| COLOR-INPUT | completed | 公共颜色组件接入 C、背景、表面和标签文字／底色／引线 | 243 项应用、75 项无桌面测试与两项 Metal 原生窗口回归通过 | HEX／RGB／取色器／色卡一致；应用时一次提交，背景兼容旧存储 |
| ACTION-DELETE | completed | A 菜单、删除命令、全帧原子映射与关联 XTC 会话 1.25 | 355 项工作区、74 项无窗口测试、egui 点击和 Metal 播放／PNG 回归通过；实际单／多来源 Schema 校验通过 | 区分选区定义与原子删除；源轨迹不写回；撤销受既有 32 MiB 预算约束 |
| DSSP-AUTO | completed | 所有可见蛋白自动赋值，切焦点不丢结果，单个后台任务和按源缓存 | 225 项应用测试、两项 Metal 原生窗口回归、546 残基科学对照和 Release 耗时实测通过 | 文件注释优先；1TII 的 712 个残基计算中位耗时 1.981 ms，非完整加载时间 |
| TRAJ-SMOOTH | completed | PyMOL 参数的坐标窗口平均命令、撤销和处理后播放 | 67 组 PyMOL 实测对照、340 项工作区测试、74 项无默认 feature 测试及 Metal 窗口通过 | 原始源文件保留；大索引轨迹的预算与存储改进见 LARGE-SMOOTH |
| SAVE-FORMAT1 | completed | `save` 写出结构或会话，`png` 导出图像 | 209 项应用测试、macOS Metal 实际写出及 PNG 尺寸验证通过 | 沿用结构导出器与会话容器，不改格式算法 |
| SEL-ROW1 | completed | 命名选区行的完整 A/S/H/L/C 菜单 | egui 最小栏宽点击、跨对象成员隔离、撤销及会话恢复通过，macOS Metal 原生窗口已核对 | 取景和预设标签命令支持保存成员，保留当前点选 |
| TRAJ-DROP | completed | 异步原生文件对话框及轨迹拖放绑定 | macOS 对话框跨多次 eframe 回调，注入同批和连续拖放；实测 326,525 原子绑定 1001 帧 | 匹配活动结构的原子数和文件原子顺序 |
| TRAJ-PLAY | completed | 大轨迹逐帧复用显示键及 GRO 小分子元素回退 | 实际 XTC 原生 Release Metal 约 27–30 FPS；8,090 个溶质元素和 8,455 对键端点逐项匹配参考 PDB | GRO 距离补键取首帧，按单键绘制 |
| UI9 | completed | 对象树下方的鼠标、拾取、帧与任务状态 | 316 项工作区默认测试、egui 点击与回显、macOS Metal 整窗截图 | 左栏仅命令与日志，窄窗口在视口底部保留任务反馈 |
| SET1 | completed | 桌面 `set`、`get`、`unset`、参数帮助、补全和独立表面颜色 | 工作区默认测试、Metal 分子 PNG 和实际 1.24 Schema 校验通过 | 视口和对象级设置。对象组及 `all` 支持单步撤销 |
| MOUSE1 | completed | 浏览／编辑模式、PyMOL 三键导航和原子移动键位 | 311 项工作区默认测试、Metal 拖动及 Metal／CPU 窗口回归通过 | 默认浏览，当前编辑手势见 EDITING-LABEL-DRAG |
| SEL-SCENE1 | completed | 统一场景命名选区创建、跨对象距离和显示命令目标 | 309 项工作区默认测试、三项 macOS Metal 窗口回归通过 | 普通 `select EXPR` 沿用活动对象范围，原子成员按会话身份保存 |
| LABEL-EXPR1 | completed | `label SELECTION, EXPRESSION`、逐原子文本与帮助 | 189 项应用默认测试、三项 macOS Metal 窗口回归、实际 1.22 与 1.23 会话 Schema 校验通过 | 原有短命令继续使用预设字段，表达式在命令执行时生成文本 |
| HIDE1 | completed | 统一 `show` / `hide` 的 `all` 和命名选区目标，完善 `help hide` | 186 项应用默认测试、两项 macOS Metal 窗口回归、格式和差异检查通过 | 省略表示目标时使用活动对象，批量显隐支持单步撤销 |
| SELE-SAVE1 | completed | 绑定原子的选区标签、A 菜单命名选区及会话恢复 | 302 项工作区测试、两项 macOS Metal 窗口回归，实际 1.22 会话通过 Schema 校验 | 解绑临时点选，跨对象保存原子引用并随拓扑编辑重映射 |
| LABEL-BG1 | completed | 默认透明的标签底色及按对象或组配置 | 300 项工作区测试及两项 macOS Metal 窗口回归通过，实际写出的 1.21 会话通过 Schema 校验 | 与文字和引线样式一起保存，视口 PNG 保留显式底色 |
| CMD-SHORT1 | completed | 对象显示、配色及外观短命令，移除标签的 256 条上限 | 299 项工作区测试及两项 macOS Metal 桌面会话回归通过 | 覆盖旧命令、具名目标、撤销和 1TII 的 712 个蛋白残基 |
| PNG1 | completed | 视口、指定尺寸与无窗口的透明分子 PNG | Metal、CPU 回退、二维分子图、表面透明度及 CPython 出图通过 | 背景色用于窗口预览，窗口截图记录完整界面 |
| ROW1 | completed | 重整 A/S/H/L/C 并补齐已有表示和标签的菜单入口 | egui 点击、对象和组选区范围、三项 Metal 窗口回归及 1.20 会话校验通过 | [实施范围](../benchmark-grounded-method-research/rust-molecular-viewer/implementation-plan.md#对象树行菜单) |
| LABEL1 | completed | 顶层 `label` 命令和简短菜单回显 | 活动对象、选区、显式对象或组、补全及两项原生窗口会话回归通过 | 复用对象树和选区的标签状态 |
| EDIT4 | completed | Edit 菜单、日志复制、撤销与重做 | 中英文复制、窗口内菜单焦点、快捷键、历史往返及 macOS 原生窗口回归通过 | Windows 实机验收待进行 |
| EDIT3 | completed | 3D 视口直接移动原子和选区 | Apple M4 Metal 拾取、CPU 回退、双投影、命令重放、帧隔离、会话及撤销通过 | 拖动键位见 MOUSE1，`move` 支持 Å 位移 |
| BOND2 | completed | 多重键样式、配位虚线与本地 CCD 补键 | 287 项工作区默认测试、严格 Clippy、macOS Metal 环内线和会话像素回归、1.19 单源与 1.6 多源 Schema、原始 CIF 的 OK8 离线导入 | [键级命令与本地 CCD](../user-guide/desktop-commands.md#键级与配位键) |
| EDIT2 | completed | 桌面、脚本和 Python 按两个原子新增键、修改键级及删除键 | 工作区默认测试 283 项、macOS arm64 wheel 安装回归 9 项、严格 Clippy、桌面会话与 mmCIF/MOL2 写出通过 | [桌面编辑命令](../user-guide/desktop-commands.md#编辑结构) · [Python 编辑 API](../user-guide/python-quickstart.md#编辑结构) |
| EDIT1 | completed | 单对象删除、按选择新增、修改及删除原子与残基 | 工作区测试、严格 Clippy、桌面会话往返及 PDB 写出通过。macOS arm64 wheel 在 CPython 3.11 通过 9 项安装回归 | [桌面编辑命令](../user-guide/desktop-commands.md#编辑结构) · [Python 编辑 API](../user-guide/python-quickstart.md#编辑结构) |
| FMT1-MAESTRO | completed | Maestro 完整 CT、gzip 与离线会话 | RDKit 样本、错误回滚、三种会话 Schema 和 macOS Metal 离线恢复通过 | [桌面用法](../user-guide/desktop-commands.md#导入-maestro) |
| FMT1-CML | completed | CML 分子记录、桌面导入和 1.14 会话 | RDKit 与 Open Babel 样本、gzip、错误回滚和 macOS Metal 离线恢复通过 | [桌面用法](../user-guide/desktop-commands.md#导入-cml) |
| FMT1-INCHI | completed | InChI 还原与混合格式二维浏览 | 分子图与 RDKit 对照，macOS 原生窗口中的分子图与导出 PNG 逐像素一致 | [桌面用法](../user-guide/desktop-commands.md#导入-inchi) |
| FMT1-SMILES | completed | SMILES 分子图导入及二维浏览 | RDKit 分子图对照、后台导入、拖放、错误回滚与 macOS 窗口 PNG 通过 | [桌面用法](../user-guide/desktop-commands.md#导入-smiles) |
| FMT1-FASTA | completed | 独立 FASTA 序列读入及桌面浏览 | 多记录、gzip、错误回滚、模拟拖放与 macOS Metal 原生窗口截图通过 | [桌面用法](../user-guide/desktop-commands.md#导入-fasta) |
| FMT1-TPR | completed | Rust 原生导入 GROMACS 2025.2 TPR，支持轨迹绑定和会话 | 对照混合精度、双精度与三斜样本。macOS Metal 会话离线重开后第 2 帧 PNG 逐像素一致 | [桌面用法](../user-guide/desktop-commands.md#导入-gromacs-拓扑和坐标) |
| FMT1-MD-TOPOLOGY | completed | AMBER、CHARMM 配套拓扑和坐标导入 | ParmEd 与 OpenMM 夹具保留 6 个原子和 4 条源键。Metal 切帧与离线会话像素回归通过 | [桌面用法](../user-guide/desktop-commands.md#导入-amber-或-charmm-拓扑和坐标) |
| FMT1-GMX | completed | 配套 GROMACS 拓扑和 GRO 导入 | 配套导入、XTC、会话和 macOS Metal 窗口回归通过。GROMACS 2026.0 展开的两种力场水盒均得到 12 原子和 8 键 | [桌面用法](../user-guide/desktop-commands.md#导入-gromacs-拓扑和坐标) |
| SEL-COMPAT1 | completed | 常用 PyMOL 选择别名、残基名、列表、逻辑符号和选择帮助 | 119 项默认应用测试、14 项无桌面功能库测试、格式检查、严格 Clippy 和跟踪文档校验通过 | `ca` 是 AXMol 对原子名 CA 的快捷写法 |
| SEL-MERGE1 | completed | 把 parser、AST、`AtomSet` 和静态 evaluator 移入 `axmol-app::select`，移除独立 crate | 11 项选择与场景库测试、默认 app 测试、无桌面 feature 构建、严格 Clippy 通过 | 保持现有选择语法和 scene evaluator 分层 |
| UI-SEL1 | completed | 将原生菜单与 egui 回退入口改为 View → Selection | 检查 macOS/Windows 菜单构造和 egui 控件结构；macOS 与 Windows 目标桌面 Clippy 通过 | 不改变 Select All、Clear、Invert 的命令；Windows 菜单未实机交互验收 |
| DOC-SEL1 | completed | 同步 workspace、项目规则、架构、Python 计划、源码地图及环境记录 | tracker 文档校验、JSON 校验、diff whitespace 检查通过；活动文档无旧 crate 路径 | 月度记录已写入本轮交付 |
| CMD1 | completed | Open、Select、Color 的桌面类型化执行入口 | GUI、控制台与启动载入共用执行，载入和选择错误保留当前状态 | 库层共享执行见 API1-CMD |
| CMD4 | completed | 完善桌面命令参数发现与 PyMOL 风格命名选区；让 `png` 支持显式 PNG 像素尺寸 | 桌面命令帮助、具体命令 `help`、`--help`、Tab 补全、命名选区、组命令和尺寸校验测试；应用测试及严格 Clippy 通过 | `help COMMAND` 在通用命令解析前分发；`png FILE.png` 保留当前视口截图行为，指定 `--width` 和 `--height` 时走 GPU 离屏渲染；macOS Metal 尺寸导出回归此前已通过 |
| CMD3 | completed | 鼠标操作回显可重放的命令 | 验证旋转、缩放、跨对象点选、序列拖选及面板高度重放。通过 macOS Metal 和原生窗口回归、Windows x64 MSVC 交叉 Clippy | [鼠标操作与命令速查](../user-guide/desktop-commands.md#鼠标操作与命令回显) |
| DROP1 | completed | 拖入结构以独立对象追加到当前场景，回显 `append` | egui 连续及批量拖放、失败文件和原生多对象同屏通过 | 会话文件恢复其保存的场景，配对轨迹绑定新追加的结构 |
| CAM1 | completed | 透视与正交投影 | CPU、Metal、拾取、原生 PNG 和旧会话兼容通过 | 默认透视，正交状态存入 1.4 |
| CAM2 | completed | 拖动平移场景和旋转相机 | 2× DPI 鼠标手势、视口边界与命令重放，macOS Metal 和 CPU 原生窗口像素对照通过 | 当前键位见 MOUSE1，`pan X Y` 使用现有会话相机字段 |
| CAM3 | completed | `zoom` 和 `orient` 支持全场景、活动对象、选区和指定对象或组 | 目标解析、正交和透视主轴取景、Tab 补全、Metal PNG 与会话重开通过 | 默认 `all`，[命令速查](../user-guide/desktop-commands.md#相机取景) |
| BOND1 | completed | 线框键级、半键及键拾取 | 双键、三键、芳香虚实线、C–O 分色及相同源原子编号的双对象拾取 | 各线段共享其所属键的拾取身份 |
| RING1 | completed | 按已知键级绘制 sticks 的双/三键和五/六元环共轭线，读取并写出 mmCIF 组件键表 | 合成环 CPU、Metal 渲染；文本和 BinaryCIF 导入、mmCIF 往返；OK8 真实组件原子表与 CCD 核对 | 用户原始 CIF 缺少 `_chem_comp_bond` 和 `_struct_conn`，本地字典查找见 BOND2 |
| DSSP1 | completed | `mkdssp` 逐帧计算、来源切换和 cartoon 接入 | 1CRN 的 46 个原码全部吻合，缺失主链和旧任务失效回归及 Metal 双帧 PNG 通过 | 参考版本 4.6.1，保留原文件注释 |
| DSSP2 | completed | 无二级结构注释的蛋白记录默认计算 DSSP | 文件注释优先、配体跳过、默认逐帧 PNG、命令切换 | 使用已有后台计算 |
| DSSP3 | completed | 5b、5c 的独立 DSSP 边界样本与断链修复 | 500 个残基、104 个 β 配对与公开 4.6.1 结果一致。链断点、供体及双帧 PNG 回归通过 | [样本和复跑命令](../../crates/axmol-analysis/tests/fixtures/dssp/README.md) |
| DSSP4 | completed | 内置 Rust DSSP，接入桌面 Auto 与 `dssp on` | 546 个残基原码与 4.6.1 一致。turn、104 个 β 配对、断链与 Metal 双帧 PNG 通过 | 1HQ3 内置计算赋值 755 个残基，无需外部程序 |
| CMD2 | completed | 支持按链和元素的 `color by` 写法，补充缺少 `mkdssp` 时的配置提示 | 应用测试、严格 Clippy、1HQ3 原生窗口复跑通过 | 在 DSSP 4.6.1 环境中赋值 755 个残基 |
| REPR1 | completed | 桌面新结构默认 cartoon | 1CRN 混合场景和 1HQ3 的默认与显式 cartoon 的 Metal PNG 一致，22 项原生窗口回归通过 | 无可绘制 cartoon 时用 spheres |
| DOC1-TREE | completed | 右侧对象树、分组及批量显示操作 | egui 布局与拖放、命令、显隐及拾取一致性、撤销和会话往返通过 | 面板对象身份独立于结构记录，参考 Terax 文件树和 Spaces |
| UI5 | completed | 紧凑对象树与行内 A/S/H/L/C 菜单 | 顶层对象左对齐、组内缩进、184 点按钮布局、菜单操作与原生 PNG 验证通过 | 标签显示对象名称，复用 `scene` 与会话 |
| UI6 | completed | 通过对象行的 L 设置标签字体、字号、文字色、引线和偏移 | egui 菜单、命令往返、旧样式兼容、macOS Metal 视口 PNG 及 1.16 Schema 校验通过 | 对象名与选中原子名共享对象样式，组操作应用到当前后代对象 |
| UI7 | completed | 对象行 A 菜单增加 Zoom to、Orient、Center on 和氢、水原子显隐 | egui 点击与命令回显、对象组显隐、撤销及 Tab 补全通过 | 居中保留朝向和缩放，原子显隐作用于目标当前记录 |
| UI8 | completed | 对象与 `(sele)` 的 L 菜单增加残基、链和原子属性标签 | 菜单派发、Tab 补全、插入码、帧属性、显隐、撤销、会话 PNG 及 1.17 Schema 校验通过 | 对象标签随会话保存，`(sele)` 标签随当前选区更新 |
| SELE1 | completed | 视口点选、右栏 `(sele)` 和控制台共享当前选区 | 跨对象点选、测量模式、会话往返、184 点栏宽交互、Metal 拾取及 1TII 原生截图通过 | 默认残基点选，使用已有会话格式保存选中原子 |
| SELE2 | completed | 当前选区使用轮廓高亮 | Metal 像素、拾取 ID、CPU 合成对照、23 项原生窗口回归及 1TII PNG 通过 | 复用可见像素 ID，沿用选区高亮命令 |
| LOOK1 | completed | 柔光、经典、平光预设及视口背景 | 1CRN 和 1TII 同姿态 Metal 截图、GPU/CPU 背景像素、会话与对象切换验证通过 | 柔光关闭镜面反射，复用现有环境光与漫反射 |
| CONSOLE1 | completed | 控制台语法着色和 Tab 补全 | egui 键盘事件、输入历史、原生帮助截图验证通过 | 补全常用命令和参数 |
| LOOK2 | completed | 菜单打开独立的 Appearance 浮窗，控制台和脚本可调相同参数 | egui 滑块与命令同步、AppKit 菜单勾选和 1CRN Metal 截图通过 | 浮窗可与 Scene 面板并存 |
| SELE3 | completed | 视口上方显示活动对象的链、序列和非水小分子，支持单击、拖选和多选 | 插入码、对象切换、egui 手势、命令和 1CRN Metal 高亮通过 | 使用拓扑中的已加载残基，按序列位置选择并支持按需隐藏 |
| SELE4 | completed | 链名和序列按行对齐，拖动下沿调整序列区高度，支持双向滚动 | egui 拖动分隔线和跨行选区通过，核对 1TII Metal 整窗截图 | 横向滚动时固定链名 |
| REPR2 | completed | 默认组合 cartoon、小分子 sticks 和独立水氧红点 | macOS 原生窗口像素对照与会话回读通过 | 水点可单独切换，旧会话恢复原有显隐 |
| DOC1 | completed | 多对象表面和跨对象测量 | Metal 拾取验证对象切换、隐藏和交叠，原生窗口会话重开前后视口 PNG 逐像素一致 | 按对象保存表面样式，场景测量使用会话 1.9 |
| JOB1 | completed | 后台导入、轨迹索引和分子表面准备 | 取消及过期结果回归、脚本顺序、22 项 Metal 和 26 项 macOS 原生窗口测试通过 | 导入和表面准备分别使用一个后台工作线程，[操作与取消](../user-guide/desktop-commands.md#后台任务) |
| FMT1 | completed | 11d、11e、11g、11h 计划内的首版格式导入 | GRO、普通 XYZ、PDBQT、PQR、BinaryCIF、小分子晶体 CIF、GROMACS TPR、GROMACS、AMBER、CHARMM 配套导入、FASTA、SMILES、InChI、CML 和 Maestro 已交付 | [格式与验证范围](../benchmark-grounded-method-research/rust-molecular-viewer/implementation-plan.md#file-format-expansion) |
| FMT1-PDBQT-PQR | completed | PDBQT 和 PQR 文件、文本、会话 | Vina 四个 pose 与 APBS 单离子样本通过 macOS Metal 导入，源参数和扭转树随会话恢复 | [桌面用法](../user-guide/desktop-commands.md#导入-pdbqt-和-pqr) |
| FMT1-BCIF | completed | BinaryCIF 0.3.x 普通及 gzip 文件导入 | RCSB 1CRN 与文本 mmCIF 在支持的字段上一致，Metal 视口和离线会话逐像素一致 | [桌面用法](../user-guide/desktop-commands.md#导入-binarycif) |
| FMT1-CRYSTAL-CIF | completed | 小分子晶体 CIF 读取及单晶胞展开 | COD 岩盐、非正交晶胞、特殊位置、键、gzip 和离线会话回归 | [桌面用法](../user-guide/desktop-commands.md#导入小分子晶体-cif) |
| HIT1 | completed | 表面命中位置和图元 | Metal 双投影下坐标落在返回的三角形上，覆盖实体、网格、采样点与遮挡 | 同时保留关联原子，图元编号仅在当前网格或点集内有效 |
| API1 | completed | M5 Python 0.1 本地预览、原生命令和离屏 PNG | 同一 macOS arm64 wheel 在两个 CPython 版本的干净环境完成加载、选择、着色和出图 | 公开发行见 [Python 包与命令计划第 5 步](../benchmark-grounded-method-research/rust-molecular-viewer/python-api-plan.md#5-实施顺序与验收) |
| API1-CMD | completed | 无窗口 Rust 会话的载入、命名选区、计数、着色和切帧 | 1CRN 逐原子对照、跨帧和追加的选区身份、替换和命令失败回归通过 | [库层命令](../../crates/axmol-app/src/commands.rs) |
| API1-PKG | completed | PyO3 绑定、独立会话、Rust 测距和 macOS arm64 预览 wheel | 同一 wheel 在 CPython 3.11.15 和 3.14.9 的干净环境各通过 4 项测试。1CRN 两种格式测得相同距离 | [Python 快速开始](../user-guide/python-quickstart.md) |
| API1-HELP | completed | `.axm`、`axmol run/help`、桌面 `ax`、表示显隐和命令参考 | 1CRN 在三个入口选出 46 个 Cα，测距 3.793881 Å。带空格的路径与对象名、报错停止及青色球体显隐通过 | [命令参考](../user-guide/commands.md) · [脚本教程](../user-guide/python-quickstart.md#运行-axm-脚本) |
| API1-PNG | completed | 无窗口 GPU 取景、双投影和 PNG 导出 | 1CRN 在 Metal 上通过像素、颜色、双投影、异常诊断和重复导出检查。两个 CPython 版本各通过 7 项安装测试 | [Python 和脚本示例](../user-guide/python-quickstart.md) · [桌面出图](../user-guide/desktop-commands.md#从结构到-png) |
| API1-DIST | completed | 核对包名、制品中的许可声明和源码构建 | 从干净 sdist 重建 macOS wheel，检查 sdist/wheel、许可文件与 SBOM | `axmol` 继续作为本地预览分发名，公开名称和项目许可待确认 |
| API1-PLATFORM | in_progress | Linux 与 Windows 构建及 GPU 验收 | 分平台验证 wheel、干净安装和 GPU 像素 | macOS arm64 两种 CPython 均通过；Docker Hub Rust 镜像超时，maturin 官方 GHCR 镜像无下载进度；Windows 待原生主机 |
| API1-PUBLISH | pending | 确认公开分发名与项目许可，发布 Python 首版 | 核对各平台的依赖许可和运行库，依据实测结果声明平台支持 | 当前分发名与公开的 Axmol 游戏引擎同名 |
| API1-PLAN | completed | 将 Python、帮助和文档方案纳入 M5，补现有桌面命令速查 | 追踪校验、控制台 `help` 回归和 1CRN 桌面 PNG 示例通过 | [桌面命令速查](../user-guide/desktop-commands.md) |
| LINT1 | completed | 修复桌面诊断 | 工作区所有目标通过严格 Clippy | Rust 1.97.1 |
| LINT2 | completed | 工作区与 Metal 验证 | 147 项工作区测试、54 项自检、82 项 Metal 桌面测试和 20 项原生窗口测试通过 | 跳过性能基准 |
| CORE1 | completed | 拓扑键归属校验与晶胞最小镜像 | 跨拓扑键、退化晶胞及斜晶胞回归通过 | 兼容已有局部编号 |
| CORE2 | completed | 成键处理替代构象并共享拓扑 | PDB 显式键及共享指针回归通过 | 共享不可变拓扑 |
| CORE3 | completed | 工作区与原生桌面验证 | 147 项默认测试、82 项桌面二进制测试和 20 项原生窗口测试通过 | 桌面 Clippy 见 LINT1 |
| SURF1 | completed | 按内存与设备限制扩容，预算超限后提高采样间距 | 1TII 同间距扩容与细网格回退通过 | 保留表面类型、选区和原始设置 |
| SURF2 | completed | PNG 等待表面及重试完成 | Metal 渲染、拾取与原生窗口 PNG 通过 | 首次脚本导出包含完整表面 |
| SURF3 | completed | 分子表面顶点颜色过渡与光照 | Metal 验证混色像素和图元拾取，1HQ3 同视角 PNG 对照 | 28 字节顶点沿用原有网格容量 |
| SURF4 | completed | 分子表面默认按链着色 | 1CRN、1HQ3 Metal PNG，显式着色跨帧与会话复原测试通过 | 显式配色写入会话 1.5 |
| SURF5 | completed | 默认 SES、混合结构表面排除水、插值表面法线 | 1TII 原生 PNG 验证红球消失及显式加水和撤销，Metal 双球法线测试通过 | 探针半径 1.4 Å，支持显式 VdW 和水选区 |
| UI1 | completed | 固定命令框并限制日志高度 | 720 × 480 下长日志、鼠标聚焦与回车执行通过，原生截图确认左栏可见 | 左栏布局修复，沿用现有命令入口 |
| UI2 | completed | macOS 系统菜单栏与 Windows 窗口菜单栏 | AppKit 菜单、选择、投影及表示勾选、打开文件对话框通过，Windows x64 交叉检查与严格 Clippy 通过 | Windows 窗口交互待实机验收 |
| UI3 | completed | 原生菜单按需打开场景、表示参数、测量及导入面板 | egui 回归覆盖初始隐藏、切换、关闭和回退入口 | 设置面板一次显示一个，Appearance 另见 LOOK2 |
| UI4 | completed | 左栏仅显示日志和底部命令框，启动默认聚焦，支持方向键回调当前运行期间的命令历史 | 720 × 480 长日志、首次及连续键盘提交、历史草稿还原、面板焦点、macOS 原生菜单和截图通过 | 场景面板保留 DSSP 和轨迹帧操作，对象操作位于右栏 |
| MDCRD1 | completed | ASCII 行布局校验与按需解码 | MDTraj 样本、无盒、三值和六值、截断、歧义及错误拓扑通过 | 三值盒沿用源结构盒角或提示采用 90° |
| MDCRD2 | completed | 桌面绑定、播放与普通会话 | Metal 原生窗口测距、播放、会话重开和 PNG 回归通过 | 复用通用缓存、帧数与会话 |
| NC1 | completed | AMBER NetCDF 头部校验及随机读取 | 独立 CDF-1/CDF-2 样本、单位、晶胞及损坏输入 | 由记录步幅计算偏移 |
| NC2 | completed | 桌面绑定、播放及会话 | Metal 原生窗口切帧、测量和像素往返通过 | 帧数独立于模拟步号 |
| DCD1 | completed | 标准 DCD 解码及按需索引 | 独立样本、端序、固定原子、晶胞与损坏记录通过 | 保留步号 |
| DCD2 | completed | 桌面入口与普通会话 | Metal 原生窗口切帧、播放、测距与重开通过 | 复用 GRO/PDB 拓扑绑定 |
| TRR1 | completed | TRR 解码和共享偏移索引 | 两种精度、三斜盒、附加数据块及截断回归通过 | MDTraj 样本与合成边界回归 |
| TRR2 | completed | 桌面绑定、跳帧、播放和内嵌会话 | Metal 原生窗口验证测距、末帧及会话像素一致 | 复用已有命令和会话版本 |
| XTC10 | completed | 会话 1.3 和外部 XTC 核验 | 相对路径、内容指纹、活动帧、旧版兼容通过 | 单帧种子和有界索引 |
| XTC11 | completed | 桌面入口、脚本及原生回归 | 大型 XTC、搬迁、失败保留现场、Metal 像素通过 | 原生窗口通过脚本执行会话命令 |
| XTC7 | completed | 有界后台读帧和过期结果隔离 | 可控读取顺序、暂停和重启通过 | 复用当前解码缓存 |
| XTC8 | completed | 桌面播放、暂停、速度和对象切换 | 顺序播放、测量和活动对象切换通过 | 播放到末帧停止 |
| XTC9 | completed | 工程与原生窗口回归 | 工作区、严格 I/O Clippy、Metal 二进制和原生窗口通过 | 严格 app Clippy 有既有诊断 |
| XTC4 | completed | XTC 偏移索引和按需缓存 | 超出原整条预算的轨迹、跳帧、预算逐出、截断和文件变化通过 | 复用标准 XTC 解码 |
| XTC5 | completed | 桌面切帧、结构导出与内嵌会话 | PDB 单帧和 mmCIF 全帧回读，测量、会话与失败保留现场通过 | 活动帧进入 Document |
| XTC6 | completed | 工程与桌面回归 | 工作区、严格 I/O Clippy、Metal 二进制和原生窗口通过 | 严格 app Clippy 有既有诊断 |
| XTC1 | completed | 有界 XTC 解码 | MDTraj 原子顺序、三斜盒、大范围编码及损坏帧通过 | 安全 Rust |
| XTC2 | completed | 绑定与切帧 | GRO/PDB 原子身份、第 2 帧测量及会话重开通过 | 按输入顺序 |
| XTC3 | completed | 工程与桌面回归 | 工作区、严格 I/O Clippy、Metal 二进制及原生窗口通过 | 严格 app Clippy 有既有诊断 |
| GRO1 | completed | GRO 文件和文本适配器 | 文件顺序、重复编号、精度、单位、三斜盒、损坏数据通过 | 单快照 |
| GRO2 | completed | 桌面路径与会话集成 | 压缩导入、原生绘制、保存重开及 Schema 通过 | 复用现有入口 |
| M8a | completed | 桌面载入、对象和实例、当前帧 | 重排 MODEL、缺坐标掩码与稳定原子身份通过 | Open 替换，Add 追加 |
| M8b | completed | 多对象视口和拾取 | Metal 与 CPU 同 serial 拾取、原生视口 PNG 通过 | 共用相机与深度 |
| E5 | completed | V2000/V3000 单记录写出 | 坐标、键方向、手性、同位素和形式电荷重读 | 采用源版本 |
| E6 | completed | SDF 数据项、多记录和桌面命令 | 重复名称、多行和空数据值、零键、gzip 和原文件保护 | MOL 写单记录 |
| V4 | completed | OpenDX 原生 PNG | 两档等值与同帧裁剪 | Apple M1 Pro Metal 通过 |
| G4 | completed | Gaussian 原生 PNG | 1CRN 两档等值与同帧裁剪 | Apple M1 Pro Metal 通过 |
| V6 | blocked | Volume 面板原生鼠标交互 | 展开、拖动等值、Fit、Close | macOS 未授权进程发送鼠标事件 |
| S1 | completed | 文件封装与结构快照 | 长度、gzip、重复字段、持久 ID、字段和断言 | 同目录原子替换 |
| S2 | completed | 桌面状态和保存打开入口 | 多帧和多记录，恢复相机、颜色、显示、选区及测量 | 先校验后提交 |
| S3 | completed | JSON Schema、版本与原生回归 | 固定 1.0 样本、第 2 帧原生像素、兼容与损坏回归通过 | 未来次版本只读 |
| M9a | completed | 命名距离、夹角和二面角 | 精确位置、符号、退化、切帧与选择顺序 | 活动记录 |
| M9b | completed | 桌面操作与基础撤销 | 控制台、拾取结果入口、全局表示和局部掩码 | 有界历史 |
| M9c | completed | 会话 1.1 与原生回归 | 持久 ID、1.0 兼容和原生视口输出 | 两版固定样本及原生像素复验通过 |

## 已完成

- Python、`.axm` 与桌面 `ax` 支持选区取景、透视与正交投影，并按指定像素尺寸导出分子 PNG。无窗口会话使用 `offscreen` feature，首张图时初始化 wgpu。 [命令参考](../user-guide/commands.md)
- 桌面载入、选择、着色与投影共用类型化命令。透视为默认，可从 View 菜单或 `projection orthographic` 切换正交。正交相机和 XYZ 使用会话 1.4。 [命令速查](../user-guide/desktop-commands.md) · [JSON Schema 1.4](../benchmark-grounded-method-research/rust-molecular-viewer/session-1.4.schema.json)
- macOS 在系统菜单栏显示 AXMol 菜单，Windows 在窗口顶部显示菜单。文件、选择、投影和表示开关由菜单提供。场景、表示参数、测量和导入面板按需打开。 [桌面菜单](../user-guide/desktop-commands.md#桌面菜单)
- 桌面设置支持 PyMOL 逗号语法和原有空格语法。视口参数包括投影、光照与背景。对象参数覆盖表示、表面和标签，默认作用于活动对象，也可指定对象、组或 `all`。独立表面颜色随 1.24 会话恢复。 [桌面设置命令](../user-guide/desktop-commands.md#setget-与-unset)
- **View → Appearance** 独立打开光照与背景浮窗。浮窗控件即时应用设置，与控制台和启动脚本共用命令。用 `appearance show` 或 `appearance hide` 控制浮窗，原生菜单勾选随窗口同步。 [视口、选区光照与背景](../user-guide/desktop-commands.md#视口选区光照与背景)
- 线框按键级显示，支持端点分色、单端可见的半键与键拾取。拾取日志标明来源、键级、两端原子及对象和实例。
- 桌面默认用文件注释绘制蛋白 Cartoon。缺少注释时，内置 Rust DSSP 在后台计算参考帧，各轨迹帧复用二级结构赋值并按当前坐标更新几何。`dssp on` 用显示帧重新赋值，`dssp list` 报告参考帧、残基原码和可用的 altloc。脚本和出图等待所需赋值。 [使用方法](../user-guide/desktop-commands.md#按帧计算蛋白二级结构)
- 分子表面 GPU 拾取返回三角形或点编号和 Å 坐标，并另外报告关联原子。实体、线框、点和透明表面使用相同的命中契约。 [GPU 表示计划](../benchmark-grounded-method-research/rust-molecular-viewer/gpu-representation-plan.md)
- 新视图的 `show surface` 默认生成 SES 并按链着色。混有水和其他原子的结构默认排除水。VdW 和 SAS 使用场梯度插值法线。 [桌面命令速查](../user-guide/desktop-commands.md)
- 普通 `.xyz`、`.xyz.gz` 和 XYZ 文本粘贴已接入。按块载入独立记录，保持元素、标题和 Å 坐标。
- 原子、残基和链键绑定所属拓扑。导入记录与桌面 Document 共享不可变拓扑，文件往返按各自拓扑核对端点与属性。
- 周期空间选择使用最短镜像距离并拒绝退化晶胞。桌面距离推断跳过同一残基内不同 altloc 的原子对，保留文件显式键。
- 分子表面在初始顶点容量不足时读取实际顶点数，按 GPU 预算扩容并复用标量场。仍超出预算时逐步调粗采样间距并报告实际值，PNG 等网格完成或报错后开始捕获。 [GPU 表示计划](../benchmark-grounded-method-research/rust-molecular-viewer/gpu-representation-plan.md)
- 对象树底部停靠鼠标模式、按键提示、拾取粒度和帧状态。轨迹可播放时显示播放、暂停和速率。导入和表面准备提示移到右侧状态区，窄窗口改在视口底部显示。 [桌面指南](../user-guide/desktop-commands.md#右侧对象树与-scene-命令)
- 左栏命令框固定在底部，日志占用其余空间并独立滚动。启动时命令框自动聚焦，回车提交后可继续输入，上下方向键浏览当前运行期间的命令历史。
- 旋转、滚动缩放和鼠标拾取限定在未被浮窗遮挡的分子视口内。旋转拖出视口时暂停，移入时从当前指针位置继续。
- `Save linked session` 或 `save_session --external-xtc` 保存链接 XTC 的会话 1.3。会话内嵌拓扑与首帧，重开使用相对路径和 SHA-256 恢复活动帧、模拟步号及持久原子引用。 [JSON Schema 1.3](../benchmark-grounded-method-research/rust-molecular-viewer/session-1.3.schema.json)
- 多帧结构及绑定的 XTC、TRR、DCD、AMBER NetCDF 和 AMBER ASCII 支持通过场景面板播放和暂停，也可使用 `play [FPS]` 与 `pause`。默认目标为 30 FPS；正值支持小数，0 使用 `movie_delay` 毫秒间隔，负值尽可能快播放。`movie_fps` 和 `movie_delay` 可在播放时修改。右栏分别显示目标 FPS 与最近坐标帧应用速率；目标是墙钟坐标帧速率，不是模拟时间或 GPU/显示刷新率。后台仅保留一个在途读取，逐帧不跳过，播放到末帧停止；暂停、跳帧和切换对象后，过期结果不会覆盖显示。 [播放与 smooth](../user-guide/desktop-commands.md#轨迹播放与-smooth)
- `smooth` 按选区执行 PyMOL 式多帧坐标窗口平均，支持重复次数、窗口、帧区间、端点模式、cutoff 及 PBC。修改当前会话的权威坐标，支持批量撤销；播放、测量、导出和会话统一使用处理结果。小记录内嵌，大索引轨迹后台逐帧计算并保存不可变无损磁盘结果；原始轨迹文件保持不变，关联 XTC 会话 1.26 保存结果附属文件。 [参数与限制](../user-guide/desktop-commands.md#轨迹播放与-smooth)
- A 菜单提供去水、去氢、删除成员原子和删除选区定义；`all` 行提供删除全部选区及清空场景。`remove` 把同一拓扑删减映射到全部帧，索引轨迹保持按需读取，关联 XTC 会话以 1.25 保存原始绑定与保留索引。撤销保留未涉及对象的帧和后加入的来源，超出 32 MiB 历史预算会提示无法撤销。 [操作与限制](../user-guide/desktop-commands.md#编辑结构) · [会话契约](../benchmark-grounded-method-research/rust-molecular-viewer/session-format.md)
- XTC、TRR、DCD、AMBER NetCDF 和 AMBER ASCII 的受支持变体可显式绑定到 GRO 或 PDB 的活动记录。桌面使用 `Attach trajectory`，控制台使用 `attach_xtc`、`attach_trr`、`attach_dcd`、`attach_netcdf` 或 `attach_mdcrd`。切帧、导出和保存会话共用磁盘偏移索引及按需解码缓存。TRR 保留单、双精度坐标和晶胞、时间及步号，跳过无坐标帧，并报告省略的速度、力、virial 和压力。
- AMBER ASCII 支持 `.mdcrd` 的定宽 Å 坐标、无盒及三值和六值周期盒。三值盒沿用原结构盒角，缺少晶胞时提示采用 90°。歧义时用 `attach_mdcrd --box` 指定布局。
- AMBER NetCDF 支持 CDF-1/CDF-2、单精度和双精度 Å 坐标、可选 ps 时间和晶胞。直接按记录跨度定位帧。速度与力给出省略诊断，场景面板按可用信息显示帧号和时间。
- DCD 支持大小端的 32 位记录、固定原子和常见六值晶胞。按帧显示步号，时间留空。
- `.gro`、`.gro.gz` 和 GRO 粘贴读取保留原子行序、重复源编号、标题、可选时间和支持的晶胞。速度字段校验后给出诊断。
- `.tpr` 和 `.tpr.gz` 可通过桌面打开或拖放导入。首版支持 GROMACS 2025.2 样本使用的文件版本 137、拓扑 generation 28。可绑定轨迹并保存到 `.axmol` 会话。 [桌面用法](../user-guide/desktop-commands.md#导入-gromacs-拓扑和坐标)
- 内嵌 GRO 的会话写为 1.2，按 `gro_records` 声明能力。含命名测量时同时声明 `named_measurements`。 [JSON Schema 1.2](../benchmark-grounded-method-research/rust-molecular-viewer/session-1.2.schema.json)
- 桌面可追加结构文件并切换活动对象。每个文件显示其活动记录及当前帧，保留其选区、表示与测量状态。
- GPU 同时绘制可见对象已开启的表面，各自使用表面范围、颜色和透明度。拾取返回所属对象、表面图元和 Å 命中位置。控制台和鼠标可跨对象创建距离、夹角及有符号二面角，场景测量随帧重算并可保存和撤销。 [多对象表面和测量](../user-guide/desktop-commands.md#多对象表面和测量)
- 3D 视口右侧的 Objects 树提供嵌套分组和拖放。对象和表示子项均提供 A、S、H、L、C 菜单。子行显隐及表示着色作用于对应表示，标签和取景作用于所属对象。菜单操作回显可重放的命令。会话 1.20 保存整对象 Surface 开关和标签隐藏状态。 [命令速查](../user-guide/desktop-commands.md#右侧对象树与-scene-命令)
- 3D 视口上方的序列条按活动对象与记录显示残基和非水配体。链名在左，序列逐链分行，单字母格为 12 点宽。拖动下沿调整高度。序列条支持双向滚动，横向滚动时固定链名。鼠标选择及 `sequence` 命令更新 `(sele)`，序列条、右栏计数和 3D 轮廓反映同一选区。 [序列条用法](../user-guide/desktop-commands.md#视口上方的序列条)
- SMILES 文件和控制台文本通过后台导入，中央视口可以切换二维分子图和三维结构。分子图支持多记录、追加和 PNG 导出，在本次桌面运行中保留。 [SMILES 用法](../user-guide/desktop-commands.md#导入-smiles)
- FASTA 文件通过后台打开、追加或拖放进入同一序列栏。保留标题、大小写、缺口、终止符及记录顺序。可以单独浏览或与结构同屏，参考序列保留至本次桌面运行结束。 [FASTA 用法](../user-guide/desktop-commands.md#导入-fasta)
- 新载入结构默认以 cartoon 显示可生成 cartoon 的聚合物，以 sticks 显示小分子和配体，以半径 0.20 Å 的红点显示水氧。水点为独立表示，可随会话保存。 [桌面命令](../user-guide/desktop-commands.md#常用控制台命令)
- 桌面拾取结果包含 Document 对象与实例，切换兼容帧保留原子身份。多源文件的球棒与主链显示共用相机和深度缓冲。
- 11i-1 至 11i-4 已交付 PDB、mmCIF、MOL2、SDF/MOL 写出。
- 桌面 `--all-records` 可按源文件顺序输出独立的 SDF 分子记录，包含该记录的数据项。
- `--capture-foreground` 允许 CLI 截图激活 AXMol 窗口。原生窗口回归通过该选项运行。
- `.axmol` 1.0 已接入 Load 面板、`--open` 和控制台。它保存内嵌记录和帧、活动视图、相机、选区及测量端点。
- `axmol-select` 提供表达式解析、`AtomSet` 与单拓扑求值，原有 `axmol_app::select` 路径继续可用。桌面选择命令共用表达式解析器，语法错误会报告位置并保留选区。 [选择表达式](../user-guide/desktop-commands.md#选择表达式)
- [JSON Schema 1.0](../benchmark-grounded-method-research/rust-molecular-viewer/session-1.0.schema.json) 和[固定样本](../../crates/axmol-app/tests/fixtures/session-1.0.axmol) 已落地。
- 桌面面板与控制台支持命名距离、夹角和二面角。切帧后按双精度坐标重新计算，表示开关、局部掩码和命名测量编辑支持基础撤销。
- 含命名测量的会话按持久原子 ID 写为 1.1。[JSON Schema 1.1](../benchmark-grounded-method-research/rust-molecular-viewer/session-1.1.schema.json) · [固定样本](../../crates/axmol-app/tests/fixtures/session-1.1.axmol)

## 验证

- 独立结构分析：DSSP 4.6.1 核对 546 个残基原码、3/4/5-turn 及 104 个 β 配对。SASA 验证孤立球、遮挡、缺坐标、构象掩码和三种聚合。仓库外 Rust 项目读取 1CRN，赋值 46 个残基并算得总 SASA 2970.15 Å²。macOS arm64 从 sdist 重建 wheel 并在 CPython 3.13 干净环境运行 9 项测试，含 DSSP 许可与 Metal PNG。 [Rust 接口示例](../../crates/README.md#计算-dssp-和溶剂可及面积)
- 独立几何：仓库外 Rust 项目对 1CRN 的 46 个 Cα 拟合已知刚体变换，RMSD 为 2.813×10⁻¹⁵ Å。变换整个 327 原子坐标帧，最大误差为 5.329×10⁻¹⁵ Å。覆盖有符号二面角、退化输入、离群点剔除、缺坐标与帧元数据保留，并通过桌面 `align` 报告、应用和撤销回归。

- 独立结构查询：1CRN 的 3,648 对 5 Å 原子接触与逐对检查一致。仓库外示例从 mmCIF 选择配体和邻近残基，导出后读回 3 个残基、13 个原子和 11 条键。另验证插入码、altloc、截止距离、缺坐标和跨拓扑输入。工作区 Clippy 排除既有告警后通过。

- 独立拓扑选择：仓库外 Cargo 项目通过路径依赖从 1CRN mmCIF 选出链 A 的 ARG 10 共 11 个原子，删除该残基后保留 316 个原子。SDF 反向端点查得文件声明的共价双键。依赖树包含 core、select 和 I/O。工作区与无桌面测试、格式检查、差异检查通过。Clippy 排除工作区七类既有告警后通过。

- 编辑拖动通过 450 项工作区测试。egui 在双倍像素比例下核对重叠标签命中、引线换边、Esc 取消、松手回显、撤销和重做。Apple M4 Metal 离屏覆盖选区拖动，三项原生窗口测试覆盖标签偏移及会话重开的 PNG 像素。单独偏移及与命名选区表面共存的会话均通过 1.43 Schema。格式与差异检查通过。Clippy 排除工作区既有告警类别后通过。

- Vina PDBQT：仓库外 Rust 项目分别通过 Meeko 0.6.1 和 0.8.0 准备乙醇和 crambin，Vina 1.2.7 成功读入 4 个配体原子和 394 个受体原子。覆盖 SDF、MOL2 和 gzip 输入，失败回归检查保留已有输出。I/O 严格 Clippy 排除仓库已有告警后通过。
- RSVina 数据验证：180 个 SDF 均为带显式氢的单分子三维记录，经 Meeko 0.8.0 准备后全部通过 Vina 1.2.7 读入。6 个受体 PDB 中 3 个通过准备及读入，ROR1、DCAF1、PKMYT1 触发残基模板错误。原始 6 个受体 PDBQT 的 `HEADER` 被 Vina 拒绝，仅保留原子行的临时副本全部可读。

- 独立 I/O：PDB、mmCIF 与 BinaryCIF 中的 1CRN 链序列和组装一致。仓库外 Cargo 项目通过路径依赖导入 1CRN，将 46 个残基写成 gzip FASTA 并读回。依赖树包含 `axmol-core`，无需桌面和 Python 绑定。I/O 严格 Clippy 排除四类既有诊断后通过。

- 源码布局：Rust 1.99.0 上通过格式和差异检查。与 `86f6d5d` 对照，工作区全部目标的 Clippy 诊断均为相同的 116 条，严格 Clippy 仍受既有诊断阻断。Apple M4 的 39 项 Rust Metal 测试包括库、桌面二进制内的离屏用例及无桌面 CLI PNG 导出。CPython 3.13.7 安装本轮构建的 `cp311-abi3` wheel，含 Metal PNG 的 9 项测试通过。整窗回归未运行。

- 大对象属性着色：Apple M4 Metal，8,193 项三批样例与解析求和值一致。14,655 原子的原始 9S60 在 `#2` 导出 800 × 800 的两种配色，alpha 一致。单对象和多对象的 1.39 会话通过 Schema，单对象会话重开导出逐像素一致。

- Sticks 原子配色：Apple M4 Metal 渲染 C–O 键时，氧端从 CPK 红色改蓝，碳端像素保持一致。撤销及会话重开后 PNG 逐像素一致。1.38 单源与场景会话通过 Schema，含选区光照的 1.37 会话可恢复。

- 选区光照：原生 Metal 验证 1CRN 加配体的单 PDB。调光只改变配体棒或表面像素，蛋白 Cartoon 保持一致。重开会话和撤销后棒的 PNG 逐像素一致。单来源与多来源会话通过 1.37 Schema 校验。 [桌面命令](../user-guide/desktop-commands.md#视口选区光照与背景)

- Surface 首显：1TII 0.50 Å 的 SES 约 399 万格点。Apple M4 Metal、Release 测得 CPU 准备 101.63 → 48.99 ms，GPU 完成 81.43 → 77.32 ms。逐位对照涵盖复用分桶，Metal 离屏覆盖网格、空腔、拾取、透明和 OpenDX。 [分段测量](../benchmark-grounded-method-research/rust-molecular-viewer/gpu-representation-plan.md#并行准备与同号单元跳过)

- Surface 旋转：Apple M4 Metal、Release、1TII 1280 × 720 的 MLP 重绘 p50／p95 从 386.93／395.51 ms 降至 3.89／4.40 ms。时段包括编码、GPU 提交和等待完成。1CRN 的四种模式 RGBA 完全一致，Coulombic 单像素相差 1 级，alpha 均一致。两帧 PDB 轨迹切帧后自动更新 MLP，重应用与返回首帧均逐像素复现。 [测量条件](../benchmark-grounded-method-research/rust-molecular-viewer/property-color-research.md#表面采样缓存与旋转实测)

- Surface 渐变：281 项应用与 87 项无桌面测试通过。1CRN 的五个 720 × 720 Metal PNG 颜色各异且 alpha 一致，MLP、Face／Edge 和局部 SASA 会话重开逐像素一致。普通 PDB 的 ff14SB 模板覆盖 327／327 个原子，已有 1.35 Coulombic 会话可重开。格式和差异检查通过，Clippy 排除既有 lint 后通过。 [方法与样本定义](../benchmark-grounded-method-research/rust-molecular-viewer/property-color-research.md#表面空间着色)

- 轨迹播放 FPS：73 项库、186 项桌面、5 项脚本命令及 6 项会话命令测试通过。5 项原生 Metal 播放回归复跑均通过，首轮 NetCDF 在写出末帧截图后遇到 winit 的 macOS 窗口关闭 panic。格式和差异检查通过。严格 Clippy 被既有 core `manual_midpoint` 阻断，排除已知 lint 后应用全部目标通过。

- 蛋白主链采样：387 项工作区、84 项无桌面、23 项 Metal 测试通过。验证 4–24 偶数纵向细分、连续段边界、每段残基归属及混合截面绘制与拾取。1CRN 原生 800 × 650 默认 PNG 与改动前逐像素一致，单独调整两项设置均改变渲染，重开会话后的自定义 PNG 一致。35 个 Schema 定义和实际 1.34 单对象、叠加 Putty 与分段、混合 1.33／1.34 会话通过校验。排除已有 `float_cmp` 后应用全部目标 Clippy 通过。

- Putty 映射：385 项工作区、83 项无桌面和 23 项 Metal 测试通过。数值测试覆盖占有率、带符号 PQR 电荷、缺值、原子属性逐帧变化和区间校验。Metal 测试验证切换 B-factor 与占有率后两端粗细互换，残基拾取不变。1CRN 原生默认 PNG 与改动前逐 RGBA 字节一致，使用人工填入不同 Cα 占有率的同一结构核对三项设置分别生效及会话恢复。34 个 Schema 定义和实际单对象、附加分段、混合 1.32／1.33 会话通过校验。排除既有 `float_cmp` 后应用全部目标 Clippy 通过。

- 分段 Cartoon：383 项工作区、82 项无桌面及 23 项 Metal 测试通过。双残基验收确认空隙不拾取，分段和相邻自动样式仍分别命中相应残基。1CRN 原生 800 × 650 PNG 核对 7–19 号残基局部切换。隐藏再显示和会话重开均逐像素恢复，重新设为 automatic 后与原始画面一致。33 个 Schema 定义和实际 1.32 单对象、与箭头与截面组合的单对象、混合 1.31／1.32 场景会话通过校验。应用全部目标的 Clippy 在排除既有 `float_cmp` 后通过。

- Cartoon 箭头：382 项工作区、82 项无桌面及 22 项 Metal 测试通过，覆盖 β／α 箭头、宽长独立设置、圆柱排除、拾取及 egui 点击回显。原生 1CRN 的 800 × 650 PNG 与改动前默认图逐 RGBA 字节一致。开启螺旋箭头、分别加宽和加长的 PNG 可区分，重开会话后的自定义 PNG 逐 RGBA 字节一致。32 个 Schema 及单来源、叠加哑铃截面的单来源、混合 1.30／1.31 多对象会话通过校验。严格 Clippy 仅报告既有 `float_cmp`。

- 带状螺旋截面：380 项工作区测试、81 项无桌面应用测试和 22 项 Metal 测试通过，覆盖 egui 点击回显、1CRN 四种截面与两种圆柱的拾取、哑铃端面凹腰和对象级会话恢复。原生桌面 800 × 650 PNG 区分四种截面，重开哑铃会话后 RGBA 字节一致。31 个 Schema 定义及实际 1.30 单对象、同时声明圆柱与截面的单对象、混合 1.29／1.30 多对象会话通过校验。应用全部目标的 Clippy 在排除既有 `float_cmp` 后通过。

- 大轨迹 smooth：369 项工作区默认测试、76 项无桌面测试通过；67 组既有 PyMOL 实测结果同时通过分帧路径。Release 在 326,525 × 1001 XTC 上两次计算 129.016／179.206 s、峰值 RSS 约 1.08／1.18 GiB，每份结果 8.52 GiB。Apple M4 Metal 完成全原子平滑、第 501 帧关联保存、撤销重做、重开与播放至第 1001 帧；重做和重开分子 PNG 与处理后逐像素一致，撤销画面不同。完整窗口流程峰值 RSS 约 1.98 GiB，源 XTC 不变，退出后临时文件清理。实际大会话来源 1.26 与外层 1.22 通过 Schema 校验。末尾整窗截图因系统窗口遮挡未完成。最终 Release、格式与差异检查通过；排除既有六类 lint 的 app/io `--no-deps` Clippy 通过，未经排除的严格检查受 core 既有告警阻断。跟踪校验仅余 63 项历史时间字段问题。 [验证条件与边界](research.md#2026-12-07-大轨迹-smooth-的内存与结果存储)

- 公共颜色：243 项应用默认测试、75 项无桌面测试、egui HEX 粘贴／取色弹窗／色卡和标签三种颜色的单次撤销通过。两项 Apple M4 Metal 原生窗口回归核对原子、表面及标签文字／底色／引线的 HEX 和 RGB PNG 逐像素一致，撤销／重做及会话恢复一致。格式与差异检查通过；严格 Clippy 受既有 core `manual_midpoint` 告警阻断，排除已知六类 lint 后应用全部目标通过。跟踪校验保留 63 项历史日期字段问题。

- 自动二级结构：225 项应用默认测试和两项 Apple M4 Metal 原生窗口回归通过。六项调度测试覆盖文件注释优先、配体跳过、活动配体旁的可见蛋白、切焦点缓存、隐藏延后、删除及坐标／帧过期。既有 DSSP 4.6.1 的 546 残基原码和 104 个 β 配对对照通过；双蛋白会话重开后各赋值 46 个残基，1000 × 800 PNG 逐像素一致。Release 纯计算的 21 次采样中位耗时：1CRN 为 0.180 ms，1TII 为 1.981 ms。格式和差异检查通过。Rust 1.99 严格 Clippy 被既有 `manual_midpoint` 阻断，排除已知六类 lint 后 app 全部目标检查通过。跟踪校验仍报告既有历史日期字段问题。 [方法和实测条件](../benchmark-grounded-method-research/rust-molecular-viewer/source-tracking.md#auto-secondary-structure)

- smooth：340 项工作区默认测试、74 项无默认 feature 应用测试通过。PyMOL 3.1.0 实际输出的 51 组窗口平均及 16 组正交／三斜 PBC 对照通过，覆盖端点、cutoff、部分选区和帧区间。macOS Apple M4 Metal 窗口验证处理后播放、PDB/CIF 导出、撤销重做及内嵌会话恢复；XTC 处理后及会话重开的分子 PNG 字节一致。格式和差异检查通过。Rust 1.99 严格 Clippy 被已有 lint 阻断；排除已知六类 lint 后 app/io 全部目标检查通过。跟踪文档校验沿用历史日期字段问题。

- 命名选区的 A/S/H/L/C 菜单通过 184 点栏宽的 egui 事件回归，覆盖取景、原子类别及表示显隐、标签、着色、撤销和清空场景后重开会话。macOS Metal 整窗截图可见命名选区与普通对象相同的五个入口，操作保留当前 `(sele)`。

- 滑块回显回归检查标签字号、光照和体数据等值的实时预览与松手单次记录。标签组编辑可一次撤销，按各对象恢复起始值，日志命令可重放。317 项工作区默认测试通过。

- 大型 GRO 用空间网格缩小距离成键候选。Apple M4 上，326,525 原子的实测样本中，Release 视口分子准备从 183.37 秒降至 0.221–0.227 秒。224,512 条推断键的数量及有序端点指纹一致。Release 桌面从启动到保存首张 1288 × 1308 Metal 视口图为 0.57–1.47 秒。

- 桌面设置通过 314 项工作区默认测试，覆盖对象隔离、命令补全、组和隐藏对象、错误回滚、拖动只记录一次与撤销重做。Apple M4 Metal 1288 × 1354 分子 PNG 验证两对象独立表面颜色、部分和完全透明及会话恢复，恢复图预乘通道最大差为 1/255。背景换色前后分子 PNG 一致，实际 1.24 会话通过 JSON Schema 校验。macOS 锁屏阻断整窗截图。Rust 1.99.0 排除已有 lint 后应用严格 Clippy 通过。

- 透明 PNG 通过 297 项工作区默认测试和 36 项 macOS 原生窗口用例，含修正测量文字低 alpha 像素的双表面断言后复跑。Metal 和 CPU 都通过预览换色后的导出像素一致性检查。无窗口 Metal CLI 测试及 CPython 3.14 的 513 × 301 PNG 核对了透明背景。格式检查通过，排除既有 lint 类型后工作区严格 Clippy 通过。

- 行菜单通过 297 项工作区默认测试。egui 覆盖取景、显隐、标签样式和配色，macOS Metal 原生窗口覆盖双表面隔离、撤销和场景重开，以及对象名与分子标签的隐藏和恢复。实际保存的 1.20 会话通过 JSON Schema 校验。Rust 1.99.0 排除已有 lint 类型后通过工作区严格 Clippy。

- `label` 通过 295 项工作区默认测试及两项 macOS Metal 原生窗口回归。覆盖命名组、节点 ID、当前选区、原有命令、标签样式、撤销重做与会话像素往返。排除已有 lint 类型后工作区严格 Clippy 通过。

- Edit 菜单通过 294 项工作区默认测试，含单条与全文日志复制、菜单弹出后保留文本选区、剪切撤销、快捷键及坐标与对象树历史重放。三项 macOS Metal 原生窗口回归通过。排除已有 lint 类型后严格 Clippy 通过。Windows x64 交叉检查仍停在 InChI 的 `stdio.h`。

- `move` 与视口拖动通过 289 项工作区默认测试、Apple M4 Metal 异步拾取和 CPU 指针回归。验证双投影、2× DPI、取消、单次提交、命令重放、撤销及会话重开。GPU 和 CPU 原生窗口 PNG 各通过一项回归。Rust 1.99.0 排除已有 lint 类型后通过工作区严格 Clippy。

- 键样式覆盖孤立双键、配位虚线、芳香环、字典外推断和相邻残基连接。原始 CIF 经本地 OK8 字典得到 248 条组件键，Metal PNG 可见五元环内侧虚线。桌面设置随会话恢复，PNG 逐像素一致。工作区格式、287 项默认测试及严格 Clippy 通过。

- 成键编辑覆盖目标对象隔离、共享多帧拓扑、会话重开、已删除的推断键和 MOL2 属性保留。桌面保存的 1.18 单源和 1.6 多源会话通过 JSON Schema 校验。283 项工作区默认测试和 macOS arm64 CPython 3.11 wheel 的 9 项安装测试通过。工作区另有 61 项按默认设置忽略。

- 对象行 A 菜单的五项点击、命令回显、居中参数保留、组内氢和水显隐与撤销通过。159 项应用默认测试、格式检查和应用严格 Clippy 通过。60 项测试按默认设置跳过，含离屏 GPU 与原生窗口回归。

- 最新 sdist 排除了 app 自检报告和截图产物，保留运行时需要的 `mechanics.json`。由该 sdist 重建的 macOS arm64 wheel 在 CPython 3.11.15 与 3.14.9 各通过 8 项安装回归，Metal 离屏 PNG 用例也在两个版本通过。`twine check --strict` 对 sdist 和 wheel 均通过。 [分发构建与验收](../benchmark-grounded-method-research/rust-molecular-viewer/python-release.md) · [安装回归](../../python/tests/test_session.py)
- 无窗口出图在 Apple M1 Pro Metal 上通过 1CRN 透视 cartoon 和正交青色球体的尺寸、背景、分子像素及行对齐检查。重复导出内容逐字节一致。无 GPU adapter、无坐标和非法尺寸有单独回归。35 项 macOS 原生窗口回归和 19 项无窗口 Metal 渲染测试通过。 [脚本回归](../../crates/axmol-app/tests/script_commands.rs) · [安装回归](../../python/tests/test_session.py)
- Python 预览的 wheel 可从 sdist 重建。安装回归覆盖独立会话、中文与空格路径、切帧、诊断、公开帮助和类型声明。工作区 258 项默认测试、20 项无桌面 feature 测试、macOS 原生窗口的测量与撤销回归、两种构建配置的严格 Clippy、Ruff、mypy 和包元数据检查通过。 [安装回归](../../python/tests/test_session.py)
- M5 库层命令通过 257 项工作区默认测试、19 项无桌面 feature 测试和 2 项 macOS 原生窗口回归。格式检查及两种构建配置的严格 Clippy 通过。1CRN 的 46 个 Cα 成员和全体 327 个原子的颜色在桌面与无窗口会话中逐原子一致。 [桌面对照](../../crates/axmol-app/src/bin/axmol-desktop-app/commands/command.rs) · [无窗口回归](../../crates/axmol-app/tests/session_commands.rs)
- Maestro 导入通过 251 项工作区默认测试、14 项无桌面功能库测试、34 项 macOS 原生窗口回归、格式检查和工作区严格 Clippy。移走压缩源文件后，第 3 条记录的 Metal 视口 PNG 逐像素一致。1.15 单源及 Maestro 与 CML 混合的 1.6、1.9 会话通过 JSON Schema 校验。
- CML 导入通过 245 项工作区默认测试、14 项无桌面功能库测试、33 项 macOS 原生窗口回归、格式检查和工作区严格 Clippy。移走 CML 源文件后，第 2 条记录的 Metal 视口 PNG 与保存前逐像素一致。1.14 单源及 CML 和 TPR 混合的 1.6、1.9 场景通过 JSON Schema 校验。
- SMILES 导入通过 236 项工作区默认测试、14 项无桌面功能库测试和 31 项 macOS 原生窗口回归。两条记录导出的 PNG 像素不同，第二条记录的导出 PNG 与整窗对应区域逐像素一致。格式检查、工作区严格 Clippy 和 Windows x64 MSVC 交叉严格 Clippy 通过。
- FASTA 导入通过 232 项工作区默认测试、14 项无桌面功能库测试和 30 项 macOS 原生窗口回归。两条等长同名记录的 Metal 整窗截图在序列栏显示不同内容。格式检查、工作区严格 Clippy 和 Windows x64 MSVC 交叉严格 Clippy 通过。

- TPR 导入通过 228 项工作区默认测试、14 项无桌面功能库测试、29 项 macOS 原生窗口回归、工作区和 Windows x64 MSVC 交叉严格 Clippy。1CRN 的 gzip TPR 与 GROMACS 2025.2 `gmx dump` 的 642 个原子及 652 条键一致，最大坐标差为 1.2 × 10⁻⁶ Å。移走 TPR 和 XTC 后重开内嵌会话，第 2 帧的 Metal 视口 PNG 逐像素一致。1.13 单源及含 TPR 的 1.6、1.9 场景通过 JSON Schema 校验。

- AMBER 和 CHARMM 配套导入通过 224 项工作区默认测试、14 项无桌面功能库测试、29 项 macOS 原生窗口回归以及工作区和 Windows x64 MSVC 交叉严格 Clippy。双水体系验证原子行序、部分电荷、三斜晶胞及错误配对。PSF + DCD 离线恢复第二帧，PNG 逐像素一致。两种 1.12 单源会话及内嵌 1.12 来源的 1.6、1.9 场景通过 JSON Schema 校验。

- coreCIF 通过 220 项工作区默认测试、14 项无桌面功能库测试、19 项离屏 GPU 测试和 28 项 macOS 原生窗口回归。COD 岩盐使用 192 项源操作得到 4 个 Na 和 4 个 Cl 位点。非正交样本覆盖单位、占有率、同标签等价位点去重、独立位点及源键。岩盐重开离线会话的 PNG 与初始视口逐像素一致。1.11 单源和嵌入 1.11 记录的 1.6、1.9 场景通过 JSON Schema 校验。工作区和 Windows x64 MSVC 交叉严格 Clippy 通过。

- BinaryCIF 通过 216 项工作区默认测试、14 项无桌面功能库测试、22 项离屏 Metal 测试和 27 项 macOS 原生窗口回归。工作区严格 Clippy 和 Windows x64 MSVC 交叉严格 Clippy 通过。RCSB 1CRN 两种格式保留相同的 327 个原子及坐标（Å）、晶胞、3 条显式二硫键和 4 段二级结构。移走 BinaryCIF 源后重开会话，视口 PNG 与两种格式的初始视口逐像素一致。
- PDBQT 和 PQR 通过 210 项工作区默认测试、14 项无桌面功能库测试、23 项 Metal 测试、26 项 macOS 原生窗口回归、工作区严格 Clippy 和 Windows x64 MSVC 交叉严格 Clippy。Vina v1.2.7 的四个 pose 各保留 40 原子和 7 个分支，APBS v3.4.1 的单离子保留 +1 e、3 Å。移走源文件后重开会话，第 4 个 pose 的视口 PNG 逐像素一致。1.10 单源及 1.6、1.9 混合会话通过 JSON Schema 校验。Windows 原生窗口待实机验证。
- JOB1 通过 205 项工作区默认测试、14 项无桌面功能库测试、22 项 Metal 测试、26 项 macOS 原生窗口回归、工作区严格 Clippy 与 Windows x64 MSVC 交叉 Clippy。启动时传入缺失的结构路径会报告路径并以状态码 1 退出。透明双表面会话重开后的 PNG 回归容许最多 0.01% 的像素有差异，每个颜色通道最多相差 1 级。同一帧的整窗裁剪仍按逐像素相等验证。
- DOC1 通过 200 项工作区默认测试、14 项无桌面库测试、23 项 Metal 测试、26 项 macOS 原生窗口测试以及 macOS 和 Windows x64 MSVC 严格 Clippy。两表面交叠时拾取归属随视角正确变化，原始文件移走后会话重开仍得到 6.00 Å，视口 PNG 逐像素一致。桌面写出的 1.6 和 1.9 会话通过 Draft 2020-12 Schema 校验。
- GROMACS 配套导入通过 198 项工作区默认测试、14 项无桌面功能库测试、macOS 工作区和 Windows x64 MSVC 交叉严格 Clippy。使用 `gmx grompp -pp` 展开 Amber99SB 和 CHARMM27 力场的四水体系，均在 macOS 原生窗口读得 12 原子和 8 键。会话重开前后视口 PNG 逐像素一致，链接 XTC 会话恢复到第 2 帧。1.8 单源及嵌套在 1.6 多源中的 1.8 数据通过 JSON Schema 校验。
- 选择语法回归覆盖拓扑求值、控制台活动对象与整场景选择、命名选择及表示范围。119 项默认应用测试、14 项无桌面功能库测试、格式检查及严格 Clippy 通过。22 项 GPU 测试和 24 项原生窗口测试按默认设置跳过。

- 序列条覆盖残基 10 与 10A、跨链拖选、Shift 范围与 Ctrl/⌘ 多选、对象切换和选区命令。1CRN Metal 整窗截图核对序列选区、右栏 63 个原子及 3D 黄色轮廓。103 项默认应用测试、119 项含离屏 Metal 的桌面测试、23 项 macOS 原生窗口回归、macOS 和 Windows x64 MSVC 严格 Clippy 通过。Windows 原生窗口交互尚待实机验证。
- Appearance 的 egui 回归覆盖命令同步、预设、滑块拖动、背景按钮、关闭和多面板并存。macOS AppKit 验证菜单勾选，1CRN Metal 截图核对当前光照和背景。101 项应用默认测试、23 项 macOS 原生窗口回归、格式检查以及 macOS 和 Windows x64 MSVC 严格 Clippy 通过。
- egui 在 184 点栏宽显示全部五个行内按钮，点击 H、S、L 可执行显隐和标签命令。95 项应用默认测试、严格 Clippy 及 23 项 macOS 原生窗口回归通过。标签随会话重开像素一致，1CRN 标签会话通过 Schema 校验。
- 对象树通过小窗口布局、宽度调整、egui 拖放、批量样式撤销及旧会话兼容测试。工作区默认测试、无桌面 feature 库测试、应用严格 Clippy、23 项 macOS 原生窗口回归及一个独立 Metal 拾取回归通过。1CRN 终端脚本完成分组、着色、隐藏、保存及截图，生成的多来源会话通过 JSON Schema 校验。
- 视口输入回归覆盖侧栏、浮窗与拖动越界后重新进入。macOS 原生窗口中，滚动左栏前后的视口 PNG 逐像素一致，滚动右侧视口后结构缩放。130 项应用测试通过，含 22 项 macOS 原生窗口测试。macOS 与 Windows x64 MSVC 严格 Clippy 通过。
- 底部控制台通过 720 × 480 长日志、启动自动聚焦、连续提交、历史草稿恢复及输入焦点切换回归。macOS 原生窗口通过键盘提交、方向键回调历史、场景菜单操作与整窗截图核对。应用共 129 项测试通过，含 22 项 macOS 原生窗口回归，跳过性能基准。macOS 和 Windows x64 MSVC 均通过严格 Clippy，Windows 窗口交互待实机验收。
- 内置 Rust DSSP 的 546 个残基原码与 PDB-REDO 4.6.1 参考结果一致，另核对 3/4/5-turn 标记与 104 个 β 配对的方向。macOS Metal 上 129 项应用测试通过，含双帧 PNG 与 22 项原生窗口回归。1HQ3 在外部 DSSP 路径无效时完成 755 个残基赋值和 PNG 导出。Windows x64 MSVC 交叉严格 Clippy 通过。 [样本和复跑命令](../../crates/axmol-analysis/tests/fixtures/dssp/README.md)
- 按需侧栏通过 egui 交互回归。全 workspace 通过 210 项测试，含 22 项 macOS 原生窗口回归，跳过性能基准。macOS AppKit 菜单操作及 Windows x64 MSVC 严格 Clippy 复测通过。
- macOS AppKit 自动操作菜单，核对实际菜单层级、全选、投影及 Cartoon 勾选同步，验证原生打开对话框弹出、取消及取消后菜单继续响应。129 项应用测试通过，含 22 项 macOS 原生窗口回归。格式检查、macOS 严格 Clippy、Windows x64 MSVC 交叉检查及严格 Clippy、无桌面 feature 领域测试通过。
- 使用 `mkdssp 4.6.1` 复算 1CRN，A 链的 46 个原码与上游公开结果逐残基一致。Metal 双帧回归中，移开部分主链后 THR 2 从 E 变为 coil，两个帧的导出均反映各自的计算结果。恢复文件模式并回到首帧后，PNG 与首帧初始画面逐像素一致。 [1CRN 上游记录](https://pdb-redo.eu/dssp/db/pdb_00001crn/legacy)
- DSSP 接入后，严格工作区 Clippy、157 项工作区默认测试、5 项纯领域测试、54 项桌面自检、91 项桌面二进制测试和 22 项 macOS 原生窗口测试通过。另验证 `mkdssp` 路径失效时仍可用文件注释导出 PNG。桌面二进制测试使用 Apple M1 Pro Metal 和 `mkdssp 4.6.1`，性能基准未运行。
- DSSP 边界样本与断链修复通过应用测试、无桌面 feature 测试、严格 Clippy、94 项桌面二进制测试及 22 项 macOS 原生窗口测试。Metal 双帧用例修正为两帧均有 46 个已赋值残基。
- 本轮通过格式检查、严格工作区 Clippy、154 项工作区默认测试、5 项无桌面 feature 领域测试和 54 项桌面自检。Apple M1 Pro Metal 上通过 87 项桌面测试和 21 项原生窗口测试，跳过性能基准。
- 正交会话重开后恢复相机与表面，视口 PNG 与同一合成帧的整窗裁剪一致。Metal 测试核对透视和正交下的命中坐标与实际网格三角形，并覆盖透明网格、实体、采样点和前景遮挡。
- `cargo clippy --locked --workspace --all-targets -- -D warnings` 通过，覆盖桌面二进制与测试目标。
- 选择模块合并后，格式检查和 `cargo test --locked -p axmol-app` 通过，包含 11 项库测试及 102 项桌面应用测试。无桌面 feature 下的 11 项库测试通过。应用严格 Clippy 在 macOS 和 Windows x64 MSVC 目标通过。22 项 GPU/adapter 测试与 24 项原生窗口集成测试按要求忽略，未启动 GUI 窗口。
- 格式检查、147 项工作区默认测试和 54 项桌面自检通过。Apple M1 Pro Metal 上 82 项桌面二进制测试和 20 项原生窗口测试通过，跳过性能基准。
- 表面容量回归在 Apple M1 Pro Metal 上通过。1TII 的 5,684 个原子以 0.50 Å 请求时实际使用 0.781 Å，首次 PNG 即包含表面。以 0.25 Å 请求时实际使用 0.763 Å。离屏回归以 0.78125 Å 验证扩容复用标量场。
- 表面容量修复通过格式检查、67 项 app 默认测试、81 项含离屏 Metal 的桌面二进制测试和 20 项原生窗口测试。cartoon 用例首次整组运行的像素断言失败，原提交和修改后单独复跑通过，修改后整组复跑通过。
- 左栏回归覆盖 720 × 480 窗口与 80 行额外日志，egui 指针和键盘事件提交 `help` 成功。67 项 app 默认测试与 19 项 Metal 原生窗口回归通过，原生截图确认输入框及 Load 控件可见。
- 已完成：格式检查、工作区默认测试 140 项、无桌面 feature 领域库测试 4 项、Metal 桌面二进制测试 80 项、原生窗口测试 19 项和严格 I/O Clippy 通过。
- AMBER ASCII 回归：MDTraj 三帧样本通过异序访问，覆盖三值盒、六值盒、无盒、错误拓扑与截断。Apple M1 Pro Metal 上第 2 帧距离为 2.00 Å，播放末帧和会话重开均为 3.20 Å，视口像素一致。
- AMBER NetCDF 回归：MDTraj CDF-2 与 SciPy CDF-1 样本通过异序访问、精度、单位、晶胞与损坏输入验证。Apple M1 Pro Metal 上第 2 帧距离 2.00 Å，末帧和重开会话的距离均为 3.20 Å，视口像素一致。内嵌会话可在移除结构和轨迹后恢复第 2 帧的 2.5 ps 时间及三斜晶胞。
- DCD 回归：MDTraj 样本和构造记录通过，覆盖变长记录、固定原子、晶胞和损坏输入。Apple M1 Pro Metal 上第 2 帧距离为 2.00 Å，播放末帧和内嵌会话重开均为 3.20 Å，视口像素一致。
- TRR 回归：MDTraj 单精度样本与构造双精度帧通过。异序读帧、跳过无坐标帧、损坏载荷保留前一来源、三斜盒和附加块校验通过。Apple M1 Pro Metal 播放到第 3 帧后，普通会话重开恢复 3.20 Å 距离及相同视口像素。
- 链接会话回归：4096 原子与 2049 帧超出内嵌预算，链接后可直接恢复末帧。搬迁后保留活动帧、选区与测量，缺文件、同尺寸内容变化与源路径替换给出诊断。1.0 至 1.3 样本通过 Schema。
- 播放回归：验证按顺序提交、帧间测量更新、暂停和重启、手动跳帧、焦点切换及文件变化后保持显示。Metal 窗口通过控制台播放，末帧截图与手动切帧逐像素一致，脚本在播放完成后继续。
- XTC 回归：4096 原子的合成轨迹超出旧版 256 MiB 整条解码预算，首、中、末帧随机读取通过。两帧预算逐出最久未访问的帧。已打开的轨迹文件被修改后，读帧报错并保留显示和测量。PDB 指定帧和 mmCIF 全帧导出回读通过。
- 原生窗口：Apple M1 Pro Metal 上切换 XTC 第 1、2 帧时，距离从 1.00 Å 变为 2.00 Å。拒绝截断输入后原轨迹仍可切帧。内嵌和链接会话均恢复第 2 帧，视口画面逐像素一致。
- 未完成：Measurements、Volume、Load → Add、对象列表、轨迹绑定和播放控件及 Save linked session 的 macOS 原生鼠标操作。
- MDL 写出的第三方工具兼容性待验。

## 验收边界

- 本地 CCD 适用于文件方式导入的 mmCIF 和 BinaryCIF。需要事先放置每个组件的字典文件。配位虚线使用输入拓扑显式提供的配位类型。 [使用说明](../user-guide/desktop-commands.md#键级与配位键)
- 无窗口 PNG 覆盖 sticks、spheres、蛋白与核酸 cartoon 和默认水点。输出尺寸由像素数和 adapter 纹理上限约束。取景使用当前帧选区，显式取景后可在切帧时重新取景或沿用该相机。 [Python 快速开始](../user-guide/python-quickstart.md)
- Python `distance` 以当前帧的场景坐标计算笛卡尔距离并返回 Å。每个端点必须唯一匹配一个有坐标的原子。当前 wheel 验证覆盖 macOS arm64 的常规 CPython 3.11 和 3.14。Linux 和 Windows wheel 尚未验收。
- 内置 DSSP 使用参考帧 N、Cα、C、O 的双精度笛卡尔 Å 坐标。缺失主链、TER 和肽键断点切段，支持跨链 β 桥。所有可见来源共享一个在途任务，每个多帧记录缓存参考赋值。计算模式和派生结果在当前桌面会话内生效。兼容对照固定为 4.6.1 的二级结构赋值。
- 周期距离搜索遇到极端斜晶胞的遍历超限或数值问题时返回错误。替代构象的成键校验限同一残基。
- 分子网格自动回退最多至 1.0 Å，仍超过预算时提示缩小目标集合。OpenDX 固定网格保留原顶点上限。
- 轨迹按用户提供的原子行序绑定，校验轨迹记录长度以及可用的原子数；`.mdcrd` 按配套结构的原子数检查行宽。轨迹索引上限为 100 万源帧，解码缓存上限为 256 MiB 和 64 帧。建索引和播放读帧在后台执行，手动跳帧同步读取。TRR、DCD、AMBER NetCDF 和 AMBER ASCII 会话使用内嵌保存，在 128 MiB 解压 JSON 预算内保存坐标、晶胞、可用时间和活动帧。
- smooth 大索引轨迹使用 128 MiB 平滑帧缓存和逐轮磁盘文件，不再受完整记录 32 MiB 或一亿采样限制。每份结果最多 64 GiB，计算一般同时保留两份；撤销共享不可变文件句柄。原始内嵌坐标的撤销仍受多对象合计 32 MiB 预算约束，PDBQT 扭转树暂不支持。326,525 原子、1001 帧 XTC 已完成全原子处理。 [实测与边界](research.md#2026-12-07-大轨迹-smooth-的内存与结果存储)
- 链接会话保存时同步计算 XTC 及可选 `.axcoords` 的 SHA-256，重开时在后台核验并复制处理坐标到私有临时文件。搬迁需保持会话、XTC 与坐标附属文件的相对目录布局。关联保存最多 512 MiB 元数据，普通内嵌会话仍受 128 MiB JSON 预算限制。
- 兼容帧切换保持对象、实例及原子键，缺坐标原子随帧从绘制与拾取中消失或恢复。PDB 中原子集合变化的 MODEL 作为独立记录。
- GRO 轨迹取首帧补显示键。普通 GRO 的跨残基距离补键限于聚合物之间；链接及内嵌会话从相同参考帧重建。
- `.axmol` 1.6 保存多来源及对象树，1.9 同时保存场景测量及其来源、记录、原子持久 ID。单源会话和场景内各来源按能力使用 1.0–1.5、1.7、1.8、1.10–1.15。1.8 保留 GROMACS 配套记录的原子类型、部分电荷和显式键表。1.10 保留 PDBQT 的扭转树与原子类型，以及 PQR 的原子半径和两种格式的电荷来源。1.11 保留 coreCIF 的晶胞和单晶胞展开结果。1.12 保存 AMBER 和 CHARMM 的显式拓扑、部分电荷、原子类型与坐标帧。1.13 保存 TPR 的显式拓扑、A 状态部分电荷和原子类型、坐标及晶胞。1.14 保存 CML 源原子 ID、显式键、电荷、同位素和坐标维数。1.15 保存 Maestro 的源原子行号、残基、坐标、显式键和已导入属性。

## 风险与阻塞

- Windows 原生菜单和文件对话框尚未在 Windows 上交互验收。
- Windows x64 MSVC 交叉 Clippy 在编译 InChI 参考库时缺少目标平台的 C 标准库头文件 `stdio.h`。
- Linux x86_64 CPython 容器可在本机 QEMU 下启动，报告 CPython 3.11.18 与 glibc 2.36。Docker Hub Rust 镜像超时；maturin 官方 GHCR 镜像拉取约 4 分钟无下载进度后取消，尚未生成 Linux wheel。Debian 包索引和依赖下载速度很低，无法据此完成 Vulkan 验收。
- 最新 wheel 的 CycloneDX SBOM 有 461 个组件，其中 3 个内部 crate 缺少 SPDX 许可表达式。仓库尚未声明 AXMol 项目自身的发行许可，公开分发名仍待项目方确认。
- macOS 事件发送权限限制了系统级鼠标自动化。DOC1 的鼠标路径通过 Metal 像素读回、拾取归属和桌面拾取回调回归验证。

## 下一步

- Cartoon 参考样式的其余范围包括按残基选区指定更多截面类型及可调核酸表示。
- 对象行菜单后续评估 Show As、主链与侧链、非极性氢和隐藏未选中。 [行菜单实施计划](../benchmark-grounded-method-research/rust-molecular-viewer/implementation-plan.md#对象树行菜单)
- M5 结构编辑后续包括绕键旋转与构象构建。
- 完成 API1 第 5 步的 Linux 与 Windows wheel、安装和原生 GPU 验收，再由项目方确认公开分发名和项目许可。 [Python API 实施计划](../benchmark-grounded-method-research/rust-molecular-viewer/python-api-plan.md#5-实施顺序与验收)

## 最后更新时间

- 2026-12-14 13:50 +0800
