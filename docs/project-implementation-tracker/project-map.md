# 项目地图

初始化入口见 `crates/axmol-app/src/commands.rs` 的 `ResetScope` 和桌面 `crates/axmol-app/src/bin/axmol-desktop-app/panels/object_panel/reinitialize.rs`。

## 项目概览

- 用途：Rust 分子三维可视化软件 AXMol。支持 PDB、基础 mmCIF 和常用配体格式导入，提供文档场景选择、wgpu 球棒、蛋白与标准核酸 cartoon、ribbon、Putty、VdW/SAS/SES/Gaussian 表面、原子标量着色、异步拾取及 PNG 导出。
- 主要入口：`README.md`、`AGENTS.md`、`Cargo.toml`、`crates/axmol-core/src/lib.rs`、`crates/axmol-io/src/lib.rs`、`crates/axmol-select/src/lib.rs`、`crates/axmol-analysis/src/lib.rs`、`crates/axmol-app/src/lib.rs`、`crates/axmol-app/src/bin/axmol-desktop-app/main.rs`、`docs/README.md`。

## 索引范围

- 根目录：`<repo-root>`
- 覆盖：根 workspace、`crates/`、`python/`、`docs/`、`.agents/skills/` 和根目录规则。
- 排除：`.git/`、编译缓存与外部 PyMOL 工作树。

## 目录地图

| Path | Purpose | Open When | Notes |
| --- | --- | --- | --- |
| `Cargo.toml` | Rust virtual workspace | 构建或新增 crate | 成员为 `axmol-app`、`axmol-core`、`axmol-io`、`axmol-python`、`axmol-select`、`axmol-analysis`，要求 Rust 1.97 |
| `crates/axmol-core/` | 领域数据模型 | 拓扑、坐标帧、identity 变更 | 零依赖；不可依赖 UI、GPU 或文件格式 crate |
| `crates/axmol-io/` | 文件格式 adapter | 结构导入和写出、diagnostic 或 provenance 变更 | 项目依赖 core，gzip 使用 flate2 的 `zlib-rs` 后端。mmCIF 范围见 adapter，包括蛋白二级结构区间 |
| `crates/axmol-select/` | 单拓扑和单帧查询 | 选择表达式、位图、原子邻域和残基接触 | 仅依赖 core，供独立 Rust 程序使用 |
| `crates/axmol-analysis/` | 单帧结构分析 | DSSP 二级结构、SASA 和残基间互作 | 仅依赖 core，与应用共用计算 |
| `crates/axmol-app/` | 应用领域库与桌面二进制 | 对象/实例、场景选择、egui 和 wgpu 分子视口 | `lib.rs` 依赖 core/io/select/analysis，`select` 是兼容导出，`src/bin/axmol-desktop-app/` 需要 desktop feature |
| `crates/axmol-python/` | CPython 扩展 | Python 会话、绑定与异常 | 应用库启用 `offscreen`，打包使用 CPython 3.11 的稳定 ABI |
| `pyproject.toml`、`python/` | Python 构建、公共包与安装回归 | 构建 wheel、类型声明及 Python 测试 | maturin 构建 `axmol._native`，`python/axmol` 提供公开入口 |
| `licenses/`、`crates/axmol-analysis/src/dssp/DSSP-LICENSE` | Python 制品随附声明 | InChI 参考库、DSSP Rust 实现的上游声明 | `pyproject.toml` 的 `license-files` 收录到 sdist 和 wheel |
| `.agents/skills/` | 按领域选择的项目技能 | 相应实现或评审任务 | 四个技能由 AGENTS 路由。wgpu 技能按需加载集成和验证参考 |
| `docs/benchmark-grounded-method-research/rust-molecular-viewer/` | 架构、路线与文献证据 | 查询决策依据 | 已有评估，本轮同步路径并补文献 |
| `docs/project-implementation-tracker/` | 当前计划、地图与历史 | 跨会话继续工作 | 不把长期路线阶段标为已实现 |

## 关键文件

| Path | Role | Key Symbols / Sections | Read For |
| --- | --- | --- | --- |
| `AGENTS.md` | 项目通用规则 | 源码布局、架构边界、skill 路由 | 开始项目工作 |
| `crates/axmol-core/src/lib.rs` | core crate 入口 | public API 与模块边界 | 导出 topology、identity、frame 和晶胞类型 |
| `crates/axmol-core/src/topology.rs`、`crates/axmol-core/src/bond_graph.rs` | 结构层级与连接关系 | 链到残基、残基到原子、精确作者编号、altloc、`BondGraph` | 拓扑身份、邻接、连通分量及键来源 |
| `crates/axmol-core/src/unit_cell.rs` | 晶胞校验和最小镜像 | 晶胞参数、周期距离 | 算法接受 Å 位移并返回 Å 距离，搜索超限返回失败 |
| `crates/axmol-core/src/geometry.rs`、`geometry/superposition.rs` | 笛卡尔测量和刚体拟合 | 距离、夹角、二面角、旋转和平移、RMSD 和离群点剔除 | 外部 Rust 调用和桌面测量共用 |
| `crates/axmol-io/src/lib.rs` | 格式适配器入口 | `ImportResult`、diagnostic、格式分派 | 结构读取、写出和体数据导入 |
| `crates/axmol-io/src/file.rs` | 文件入口 | `import_file`、`detect_text_format` | 后缀、gzip、解压预算和格式冲突 |
| `crates/axmol-io/src/model_frame.rs` | PDB 与 mmCIF 的模型帧装配 | 身份集合比较、重复身份行号、按拓扑槽位装配 | 按身份对齐坐标、occupancy、B-factor 和晶胞，格式诊断由各适配器生成 |
| `crates/axmol-io/src/ligand/molecular_graph.rs` | SMILES 和 InChI 分子图读取 | `GraphFormat`、`MolecularGraphRecord`、`import_graph_file_cancellable` | 分子图和二维绘图位置、gzip、行号诊断 |
| `crates/axmol-io/src/ligand/cml.rs` | CML 分子记录读取 | `import_cml_text`、元素式和紧凑属性数组 | 源原子 ID、笛卡尔坐标、显式键和行号诊断 |
| `crates/axmol-io/src/ligand/maestro.rs` | Maestro 完整 CT 读取 | `import_maestro_text`、`f_m_ct`、原子表和键表 | 多记录、源行号、链和残基身份、可选电荷和行号诊断 |
| `crates/axmol-io/src/fasta.rs`、`src/sequence.rs` | FASTA 读写与结构链序列 | `FastaRecord`、`export_fasta_file`、`observed_chain_sequences` | 多记录、gzip、声明序列与观察序列、组分转换 |
| `crates/axmol-io/src/assembly.rs`、`src/pdb/assembly.rs`、`src/mmcif/assembly.rs` | 生物组装 | `assembly_ids`、`expand_assembly` | 源操作矩阵及链匹配、独立拓扑和帧 |
| `crates/axmol-io/src/trajectory/write.rs` | 二进制轨迹写出 | `export_trajectory` | TRR 与 DCD，按帧读取及原子替换目标文件 |
| `crates/axmol-io/src/vina.rs` | Vina 输入准备 | `Meeko::prepare_ligand`、`prepare_rigid_receptor` | 调用已安装的 Meeko，验证单配体或刚性受体，完整写入原始 PDBQT |
| `crates/axmol-io/src/ligand/repair.rs` | 模板修复配体键级与形式电荷 | `repair_ligand_sdf` | Chematic 校验、重原子匹配、保留坐标和显式氢 |
| `crates/axmol-io/src/mmcif/binary.rs`、`mmcif/binary/encoding.rs` | BinaryCIF 解码 | `import_binary_cif`、列变换、mask | 将数据块接入共享 mmCIF 归一化 |
| `crates/axmol-io/src/mmcif/crystal.rs`、`mmcif/crystal/symmetry.rs` | coreCIF 单晶胞导入 | 分数坐标、对称操作、位点去重、显式键 | 共享 CIF 词法，晶胞换算使用 `axmol-core::UnitCell` |
| `crates/axmol-io/src/pdb/variants.rs`、`pdb/variants/torsion.rs` | PDBQT 和 PQR 读取 | `import_pdbqt_text`、`import_pqr_text`、扭转树 | 独立 pose、源原子类型、部分电荷和 Å 半径 |
| `crates/axmol-io/src/gromacs/gro.rs` | GROMACS 单快照读取 | `import_gro_text`、定宽坐标、正交和三斜盒 | 原子行序、nm 到 Å、源编号与速度诊断 |
| `crates/axmol-io/src/gromacs/topology.rs` | GROMACS 拓扑与 GRO 配套 | `import_gromacs_topology`、模板展开、显式连接 | TOP/ITP 与原子行序的绑定、约束和 SETTLE |
| `crates/axmol-io/src/gromacs/tpr.rs` | GROMACS TPR 原生读取 | XDR 文件头、定版本的打包数据、分子块展开 | 混合与双精度、显式键及约束、Å 坐标和周期晶胞 |
| `crates/axmol-io/src/md_topology.rs`、`md_topology/amber.rs`、`md_topology/psf.rs` | AMBER 和 CHARMM 配套导入 | `import_md_topology`、拓扑原子行序、源键、部分电荷 | ASCII restart 或 PDB/DCD 提供坐标，PSF 配 DCD 复用轨迹索引 |
| `crates/axmol-io/src/trajectory/xtc.rs` | GROMACS 轨迹解码 | `ImportResult::attach_xtc`、标准 XTC 帧、解码预算 | 按配套 GRO/PDB 源原子顺序绑定 |
| `crates/axmol-io/src/trajectory/trr.rs` | TRR 帧解码 | 单、双精度帧头和坐标 | 晶胞、时间和步号 |
| `crates/axmol-io/src/trajectory/dcd.rs` | DCD 记录解码 | 大小端、固定原子和晶胞 | 保留步号，时间留空 |
| `crates/axmol-io/src/trajectory/mdcrd.rs` | AMBER ASCII 轨迹 | 定宽坐标、磁盘帧偏移、可选盒长与盒角 | 通过行布局和配套原子数索引 |
| `crates/axmol-io/src/trajectory/netcdf.rs` | AMBER NetCDF 轨迹 | CDF-1/CDF-2 文件布局、坐标、时间及晶胞 | 用记录跨度直接定位帧 |
| `crates/axmol-io/src/trajectory/indexed.rs` | 轨迹索引与缓存 | `attach_indexed_trajectory`、文件偏移、源帧号 | 校验文件结构，按需解码坐标 |
| `crates/axmol-io/src/gromacs.rs` | GRO/XTC/TRR 共享转换 | `unit_cell_nm`、`ANGSTROM_PER_NM` | 统一晶胞校验和坐标单位 |
| `crates/axmol-io/src/export.rs`、`src/export/` | 结构、帧和独立记录写出 | `export_structure_frames`、`export_sdf_records` | 导出帧号、自建拓扑、源身份、选区、gzip 和目标替换 |
| `crates/axmol-io/src/structure_edit.rs` | 按明确编辑请求重建记录 | `RecordEdit`、`EditedRecord` | 同步映射拓扑、嵌入帧及源字段，检查外部轨迹和格式约束 |
| `crates/axmol-io/src/export/mdl.rs` | SDF/MOL 写出 | V2000、V3000 和 SDF 数据项 | 源版本、手性标志、显式立体标记与零键记录 |
| `crates/axmol-io/src/ligand/` | 小分子与普通 XYZ 读取 | MDL V2000/V3000、Tripos MOL2、XYZ | 显式键表、逐记录属性、独立 XYZ 数据块 |
| `crates/axmol-io/src/mmcif.rs` | 基础 mmCIF adapter | tokenizer、loop、`atom_site`、`cell`、`struct_conn`、`chem_comp_bond`、蛋白二级结构 | 保留 author/label identity 和组件键级；不解析任意 CIF category |
| `crates/axmol-io/src/mmcif/ccd.rs` | 文本 mmCIF 与 BinaryCIF 的本地组件字典 | `LocalCcd`、`AXMOL_CCD_DIR`、组件 ID 与 label 原子名 | 组件键表优先级、缺文件回退和大小限制 |
| `crates/axmol-io/src/dx.rs` | OpenDX 标量网格 | `DxGrid`、原点、轴间距、样本和源场名 | 规则体数据导入与预算 |
| `crates/axmol-io/tests/fixtures/rcsb/` | 公开导入 fixture | 1CRN PDB/mmCIF snapshot 和来源说明 | 读取 adapter 兼容边界或更新导入回归时 |
| `crates/axmol-select/src/lib.rs` | 静态选择 API | `AtomSet`、AST、parser、topology evaluator | author/label 编号、拓扑兼容性和整残基扩展 |
| `crates/axmol-select/src/spatial.rs` | 笛卡尔空间索引 | `NeighborSearch`、原子及残基接触、场景坐标 k-d 树 | 包含截止距离、跳过缺坐标、重叠选区去重 |
| `crates/axmol-app/src/lib.rs`、`document.rs` | 应用领域库与 scene selection | `Document`、object/instance、named selection、`within`、PBC | scene revision、场景坐标索引与空间求值边界 |
| `crates/axmol-app/src/document/periodic.rs` | 正交晶胞周期邻域 | 周期网格和最小镜像距离复核 | 单个未平移实例、原始坐标及截止距离语义 |
| `crates/axmol-app/src/commands.rs`、`crates/axmol-app/src/commands/color.rs` | 无窗口会话与桌面共用的部分操作 | `Session`、`Command`、`Outcome`、`SelectionQuery`、`Color` | 共用导入、结构注册、选择解析与调色板。在 `tests/session_commands.rs` 验证命名选区身份和失败回滚 |
| `crates/axmol-app/src/commands/edit.rs` | 桌面、脚本与 Python 的结构编辑 | `StructureEdit`、`prepare_edit` | 在指定对象上解析表达式和命名选区，检查目标数量 |
| `crates/axmol-app/src/bin/axmol-desktop-app/interaction/atom_move.rs`、`bin/axmol-desktop-app/interaction/mouse_mode.rs` | 桌面鼠标模式和原子拖动 | `mouse viewing\|editing`、`MoveCommand`、`AtomDrag` | 视口手势、GPU 拾取、屏幕平面预览、当前帧提交、命令重放和撤销 |
| `crates/axmol-app/src/commands/view.rs` | 共享取景与出图命令 | 选区坐标、投影和 `PngReport` | 当前帧、尺寸、表示状态与输出诊断 |
| `crates/axmol-python/src/`、`python/axmol/_native.pyi` | Python 公开 API 与类型信息 | `Session`、`Commands`、`LoadReport`、`PngReport`、`AXMolError` | 按会话串行执行 Rust 命令，在安装后的包中验证签名和行为 |
| `crates/axmol-app/src/commands/script.rs`、`crates/axmol-app/src/commands/script/metadata.rs` | `.axm` 解析与命令帮助 | CLI、桌面 `ax` 和生成的命令参考 | 按行执行，解析相对路径，命令参数和帮助共用定义 |
| `crates/axmol-app/src/bin/axmol-desktop-app/commands/command_console.rs`、`python/axmol/cli.py` | 桌面与 Python 的脚本入口 | 桌面 `ax`、`axmol run/help`、`python -m axmol` | 桌面适配当前视口和 Document，Python CLI 走无窗口 Rust 会话 |
| `crates/axmol-app/src/bin/axmol-desktop-app/main.rs`、`bin/axmol-desktop-app/startup.rs`、`bin/axmol-desktop-app/window.rs` | 桌面入口 | 应用状态、启动参数和 eframe 生命周期 | 桌面程序和无窗口自检 |
| `crates/axmol-app/src/bin/axmol-desktop-app/app.rs` | 桌面共用应用操作 | 模型记录、帧切换、表示、脚本队列与截图完成 | 桌面 Document 和视口之间的状态更新 |
| `crates/axmol-app/src/bin/axmol-desktop-app/commands/console.rs`、`bin/axmol-desktop-app/commands/console/` | 桌面命令控制台 | 焦点、历史、草稿、Tab 补全、日志着色和复制 | 左栏输入及显示，执行仍走桌面命令入口 |
| `crates/axmol-app/src/bin/axmol-desktop-app/panels/appearance.rs` | 桌面 Appearance 浮窗 | 浮窗显隐、实时光照预设与参数、背景颜色 | 控件与控制台共用命令，双渲染路径复用 Style |
| `crates/axmol-app/src/bin/axmol-desktop-app/panels/native_menu.rs` | macOS 与 Windows 原生菜单 | 文件对话框、选择、投影、表示开关和面板入口 | eframe 主线程执行菜单命令，勾选反映活动视图和 Appearance 显隐 |
| `crates/axmol-app/src/bin/axmol-desktop-app/panels/edit_menu.rs`、`bin/axmol-desktop-app/workspace/edit_history.rs` | Edit 菜单与撤销重做 | 剪贴板、文本焦点路由、有界双向历史 | 原生和 egui 菜单共用入口，视图与场景命令各自可重放 |
| `crates/axmol-app/src/bin/axmol-desktop-app/workspace/desktop_scene.rs` | 桌面对象管理 | Document 对象和实例、追加、焦点、拾取归属 | 每个源文件的当前 record、帧和视图状态 |
| `crates/axmol-app/src/bin/axmol-desktop-app/workspace/object_tree.rs`、`bin/axmol-desktop-app/panels/object_panel.rs`、`bin/axmol-desktop-app/panels/object_panel/display.rs` | 桌面对象树与行菜单 | 对象、当前及命名选区的 A/S/H/L/C，取景和管理、显隐、标签与配色 | 命名选区操作直接使用保存成员，保留当前点选。命名选区有独立的 Surface 子项，显隐随会话保存并支持场景撤销 |
| `crates/axmol-app/src/bin/axmol-desktop-app/panels/object_panel/status.rs` | 右下角视口状态 | Mouse、拾取粒度、帧与播放、任务提示 | 控件沿用命令，右栏收起时任务提示移到视口底部 |
| `crates/axmol-app/src/bin/axmol-desktop-app/panels/color_input.rs` | 公共颜色编辑组件 | HEX、0–255 RGB、图形取色器、命名色卡及背景存储转换 | C 菜单、背景、表面及标签三类颜色共用；草稿应用时提交命令 |
| `crates/axmol-app/src/bin/axmol-desktop-app/panels/object_panel/colors.rs` | C 菜单的自定义颜色窗口 | 对象、组、全部、当前与命名选区的范围绑定 | 复用公共组件及类型化着色；保留当前点选 |
| `crates/axmol-app/src/bin/axmol-desktop-app/interaction/selection_ui.rs` | 桌面当前选区 | 按稳定身份点选、跨对象 `sele` 表达式、计数与高亮 | 每个来源独立保存当前记录的选中原子，右栏与控制台共用命令 |
| `crates/axmol-app/src/bin/axmol-desktop-app/interaction/selection_ui.rs`、`bin/axmol-desktop-app/workspace/saved_selection.rs`、`bin/axmol-desktop-app/session/selections.rs` | 桌面场景选择与原子标签 | 控制台、对象树和 `ax` 共用命名成员，按来源与记录恢复 | 拓扑谓词、Document 空间求值、会话与拓扑编辑后的身份映射 |
| `crates/axmol-app/src/bin/axmol-desktop-app/interaction/labels.rs`、`bin/axmol-desktop-app/interaction/labels/` | 视口标签 | `label`、`label move`、对象名称、残基、链和原子表达式 | 文字布局供绘制与命中共用，单标签偏移由应用保存，表达式文本在命令执行时取值 |
| `crates/axmol-app/src/bin/axmol-desktop-app/view/graph_view.rs` | 二维分子图和三维视口切换 | `open_smiles`、`open_inchi`、`graph`、PNG 导出 | 使用后台导入结果绘图，保留来源和当前记录 |
| `crates/axmol-app/src/bin/axmol-desktop-app/panels/sequence_panel.rs`、`bin/axmol-desktop-app/panels/sequence_panel/fasta.rs` | 视口上方可调高度的序列面板 | 结构链、残基编号、鼠标选区、FASTA 参考记录、`sequence` 命令 | 按稳定残基身份更新共用选区，FASTA 支持切换记录和折行 |
| `crates/axmol-app/src/bin/axmol-desktop-app/workspace/alignment.rs`、`bin/axmol-desktop-app/workspace/alignment/` | 桌面蛋白结构对齐 | `AlignCommand`、单链序列比对、原子配对及刚体拟合 | 使用当前帧的双精度坐标，并复用结构坐标编辑和撤销 |
| `crates/axmol-app/src/bin/axmol-desktop-app/tasks/playback.rs` | 轨迹及内嵌多帧播放 | `Playback`、`play`、`pause`、单个在途读帧 | 按统一帧入口读取权威坐标，暂停或切换后废弃过期结果 |
| `crates/axmol-app/src/bin/axmol-desktop-app/view/movie.rs`、`bin/axmol-desktop-app/view/movie/` | 桌面 MP4 导出及相机关键帧 | `export_video`、`movie`、视频帧采样、相机插值 | 复用离屏 wgpu，按顺序向 FFmpeg 写 RGBA，成功后提交临时 MP4 |
| `crates/axmol-app/src/gpu/tests/trajectory.rs`、`docs/benchmark-grounded-method-research/rust-molecular-viewer/playback-performance.md` | 大轨迹播放基准与实测 | 可选 GRO/XTC／磁盘坐标逐阶段基准、原生程序对照 | 区分处理速率、阶段等待和屏幕呈现；保留样本及表示条件 |
| `crates/axmol-app/src/smooth.rs`、`smooth/pbc.rs`、`smooth/streaming.rs`、`bin/axmol-desktop-app/tasks/trajectory_smooth.rs` | PyMOL 式坐标窗口平均 | `SmoothOptions`、`smooth_structure`、`smooth` 类型化命令及场景撤销 | 同拓扑帧替换、PBC、有界缓存、后台取消／提交及磁盘撤销 |
| `crates/axmol-io/src/coordinate_store.rs`、`crates/axmol-app/src/bin/axmol-desktop-app/session/trajectory/coordinates.rs` | 无损磁盘坐标与会话附属文件 | `CoordinateStore`、`CoordinateStoreWriter`、1.26 外链坐标 | 私有临时文件、逐帧读取、删减投影及 SHA-256 恢复 |
| `crates/axmol-app/src/bin/axmol-desktop-app/tasks/dssp_job.rs`、`bin/axmol-desktop-app/tasks/dssp_job/tests.rs` | 桌面 DSSP 计算调度 | 自动判定、`dssp auto\|on\|file\|list`、参考帧和任务取消 | 单个在途计算覆盖活动及其余可见对象，多帧记录复用一次参考赋值 |
| `crates/axmol-app/src/bin/axmol-desktop-app/workspace/deletion.rs`、`bin/axmol-desktop-app/workspace/deletion/` | 对象与选区删除、全帧原子删减 | `remove`、`delete`、A 菜单、批量提交与历史交换 | 同步原子身份、显示、选区、标签与测量，保留未涉及对象 |
| `crates/axmol-io/src/trajectory/projection.rs` | 索引轨迹的固定原子投影 | 删除映射组合、按需解码、外链恢复验证 | 保留原始轨迹和索引，逐帧裁剪坐标与属性 |
| `crates/axmol-app/src/bin/axmol-desktop-app/tasks/export_structure.rs` | 桌面结构导出命令 | `export_structure`、`--selected`、`--frame`、`--all-frames` | 活动记录、原子选择和用户帧号 |
| `crates/axmol-app/src/bin/axmol-desktop-app/interaction/measurement.rs`、`bin/axmol-desktop-app/interaction/measurement/scene.rs` | 距离、夹角和二面角 | 各对象活动帧的双精度坐标、顺序拾取、视口标注 | 原子槽位及跨对象端点的来源、记录与原子身份 |
| `crates/axmol-app/src/bin/axmol-desktop-app/workspace/view_edit.rs` | 桌面视图编辑与撤销 | 全局表示、局部掩码、命名测量 | GUI 与控制台共用有界历史 |
| `crates/axmol-app/src/bin/axmol-desktop-app/session.rs` | 桌面会话与文件读写 | `save_session`、`open_session`、多来源对象树、表示、选区与场景测量 | 读取已定义的 1.0–1.44 格式，1.44 增加三灯设置，全量校验后切换工作现场 |
| `crates/axmol-app/src/bin/axmol-desktop-app/session/trajectory.rs` | 会话外部 XTC 引用 | 相对路径、帧数和 SHA-256 验证 | 复用已索引文件和源原子顺序 |
| `crates/axmol-io/src/session.rs` | 会话结构快照 | 持久 ID、拓扑、帧与导入注释 | `session` feature，归一化结构重建 |
| `crates/axmol-app/src/representation.rs` | 主链表示数据 | `Backbone`、分段、纵向采样、Cartoon 截面、末端箭头、螺旋轴线及标量半径 | 蛋白 Cartoon、Ribbon 和 Putty |
| `crates/axmol-app/src/representation/dssp.rs` | DSSP 与 Cartoon 衔接 | 移交后台取消标记、赋值到样式映射 | 调度和显示行为 |
| `crates/axmol-analysis/src/dssp.rs` | 独立 DSSP 入口 | `calculate`、`Assignment`、`ResidueState` | 单帧蛋白二级结构、拓扑身份、缺失主链与 altloc |
| `crates/axmol-analysis/src/dssp/rules.rs` | 帧内 DSSP 赋值 | 氢键、β 梯状配对、螺旋、turn、bend、PPII | 当前帧的 Å 坐标、可取消计算 |
| `crates/axmol-analysis/tests/fixtures/dssp/` | 独立 DSSP 边界样本 | 1UBQ、1TTA、1FHA 主链坐标与公开 4.6.1 参考表 | 螺旋起止、孤立和跨链 β 配对、断链首残基 |
| `crates/axmol-analysis/src/sasa.rs` | 独立溶剂可及面积 | `calculate`、`calculate_spheres`、`SasaOptions` | 按结构层级聚合、参与原子和自定义半径 |
| `crates/axmol-analysis/src/interactions.rs`、`interactions/rings.rs` | 单帧残基间互作 | `calculate`、`Report`、`Interaction`、`Kind` | 原子对、环几何、水桥和碱基配对；不修改拓扑 |
| `crates/axmol-analysis/src/interactions/groups.rs`、`interactions/metal.rs` | 基团互作与配位环境 | `features::perceive`、`Status`、`SiteFit` | 电荷、烷基、疏水去重和五种理想配位几何拟合 |
| `crates/axmol-analysis/src/interactions/details.rs` | 详细互作报告 | `calculate_detailed`、`DetailedReport` | 重原子空间接触、缺氢待判定记录，使用 `report.between` 查询两组选区间的互作 |
| `crates/axmol-analysis/src/interactions/hydrogen.rs`、`features.rs` | 蛋白补氢和化学特征 | `hydrogen::plan`、`features::perceive` | 生成带父原子键的氢坐标和独立原子、环标注，App `h_add` 通过 IO 批量编辑 |
| `crates/axmol-app/src/representation/nucleic.rs` | 核酸表示几何 | C4′/P 锚点、链断点、支杆与碱基底板 | 核酸 cartoon 和残基归属 |
| `crates/axmol-app/src/surface.rs` | 表面场前置数据 | 半径、探针、Gaussian 参数、网格预算、空间分桶、缓存键 | VdW/SAS/SES/Gaussian 网格输入或科学边界变化 |
| `crates/axmol-app/src/surface/ses.rs` | SES 探针中心 | 外部连通、边界样本与 CPU 几何对照 | 探针可达性、空腔或距离场输入变化 |
| `crates/axmol-app/src/surface/incremental.rs` | 固定网格内的局部表面更新 | 候选原子、探针外部位图和边界样本的变化块 | 旧／新影响范围、法线边界层与缓存失效 |
| `crates/axmol-app/src/bin/axmol-desktop-app/commands/command.rs` | 桌面类型化命令入口 | `Command`、`Selection`、`Color` | GUI、脚本和控制台加载、选择与着色 |
| `crates/axmol-app/src/bin/axmol-desktop-app/commands/settings.rs` | 桌面显示设置 | `set`、`get`、`unset`、参数帮助与补全 | 视口和对象范围，表示及光照滑块、查询、重置和撤销 |
| `crates/axmol-app/src/jobs.rs`、`crates/axmol-app/src/bin/axmol-desktop-app/tasks/import_jobs.rs` | 桌面后台执行 | 可取消 worker、导入 FIFO、主线程提交 | 导入顺序、取消和过期结果隔离 |
| `crates/axmol-app/src/render_data.rs` | 桌面与离屏绘制数据 | 球体、圆柱、线段、截面、分段 Cartoon、材料和选区拾取槽 | 多重键、分段端盖、显示掩码、着色和拾取归属 |
| `crates/axmol-app/src/scalar_color.rs` | 原子标量取值与归一化 | `ScalarField`、选区极值、缺值和色阶 | 着色与 Putty 共用 B-factor、占有率与部分电荷读取 |
| `crates/axmol-app/src/bin/axmol-desktop-app/panels/object_panel/properties.rs`、`representation/property_color.rs` | Surface 和全部表示的分子属性着色 | `color_property`、三点色阶、SASA 与残基平均 | `representation/surface_fields.rs` 准备 MLP 原子系数与芳香环，GPU 在表面位置求值 |
| `crates/axmol-app/src/bin/axmol-desktop-app/view/volume.rs` | 独立体数据状态 | `Volume`、地图范围、名称、单位、等值与面板输入回归 | OpenDX 地图及桌面交互 |
| `crates/axmol-app/src/gpu.rs` | wgpu 分子渲染器 | 离屏附件、绘制、按对象提交表面、WBOIT、ID 读回 | 分子颜色、球棒、Cartoon 与表面遮挡、浮点混合和整数拾取 |
| `crates/axmol-app/src/gpu/offscreen.rs`、`gpu/offscreen/figure.rs` | 无窗口 wgpu 与多格式出图 | 分块、像素读回、矢量标注、编码和临时文件替换 | 尺寸上限、透明度、DPI 和重复导出 |
| `crates/axmol-app/src/commands/figure.rs`、`bin/axmol-desktop-app/view/image_export.rs` | 出图参数和桌面面板 | 尺寸换算、格式校验、二维图和三维标注投影 | 扩展名、背景、文字位置 |
| `crates/axmol-app/src/gpu/offscreen/resolve.rs`、`resolve.wgsl` | 视口和分块出图画质 | `Preview`、`Resolve`、`visibility` | 视口边缘平滑、SSAA 降采样、环境光遮蔽和接触阴影 |
| `crates/axmol-app/src/gpu/outline.rs`、`outline.wgsl` | GPU 选区轮廓 | 读取可见 ID 并写入分子颜色附件 | 描边颜色、遮挡及 PNG |
| `crates/axmol-app/src/gpu/surface.rs`、`surface_compute.wgsl` | GPU 表面场与三角网格 | 有限距离搜索、Gaussian 密度、SES 活动块、六四面体共享边、间接绘制、网格扩容 | GPU 表面场、容量、显示样式和拾取回归 |
| `crates/axmol-app/src/gpu/surface_color.rs` | 有限范围表面属性空间索引 | `local_index` | 候选按来源顺序排列，保留实际距离截断，预算不足时直接采样 |
| `crates/axmol-app/tests/viewport_export.rs` | 桌面窗口和 PNG 回归 | GPU/CPU 视口、表面输出、整窗裁剪 | 原生窗口截图失败或超时 |
| `crates/axmol-app/src/bin/axmol-desktop-app/view/viewport.rs` | 桌面渲染适配 | 原生纹理、后台表面准备、逐对象表面缓存、CPU 回退与拾取队列 | 表面归属与缓存失效、resize、DPI 和拾取失效 |
| `crates/axmol-app/src/bin/axmol-desktop-app/view/capture.rs` | 透明视口 PNG 与整窗截图 | 按视口像素合成分子和场景标注，独立捕获整窗画面 | 核对导出范围、透明度、预览像素和截图遮挡诊断 |
| `crates/README.md` | 源码布局 | crate 目录、测试、shader | 创建 Cargo 成员 |
| `docs/benchmark-grounded-method-research/rust-molecular-viewer/architecture.md` | 完整设计 | 数据、表示、命令、任务 | 模块边界 |
| `docs/benchmark-grounded-method-research/rust-molecular-viewer/implementation-plan.md` | 长期路线 | M0-M5 | 安排实现与验收 |
| `docs/benchmark-grounded-method-research/rust-molecular-viewer/movie-plan.md` | 轨迹视频与相机关键帧计划 | 导出、轨迹区段、相机关键帧 | PyMOL 对照、实现顺序与 Metal 样片验证 |
| `docs/benchmark-grounded-method-research/rust-molecular-viewer/python-api-plan.md` | M5 Python 包与命令路线 | 独立会话、`.axm`、无窗口 GPU、wheel | 审查本地预览和公开发行范围 |
| `docs/benchmark-grounded-method-research/rust-molecular-viewer/python-release.md` | Python 分发构建与验收 | 共用 sdist、平台 wheel、依赖审计和干净安装验证 | 发行前按目标平台复跑 |
| `docs/user-guide/desktop-commands.md` | 当前桌面使用指南 | `help`、`--run`、使用示例 | 查找已交付的命令及入口 |
| `docs/benchmark-grounded-method-research/rust-molecular-viewer/session-format.md` | AXMol 会话规格 | 文件头、持久身份、版本迁移 | 会话读写及新旧版兼容验收 |
| `docs/benchmark-grounded-method-research/rust-molecular-viewer/references.md` | 文献阅读索引 | 论文、源码、阅读顺序 | 科学算法实施前 |
| `docs/project-implementation-tracker/current.md` | 本轮任务状态 | 活动计划、验证、下一步 | 判断真实完成范围 |

## 常用定位

- 从 `AGENTS.md` 的路由表选相关 skill；不默认读取全部 skills。
- 从架构文档查模块边界，从实施计划查对应验收条件。
- PyMOL、Mol* 和 ChimeraX 的本地路径与核查版本记录在 `docs/benchmark-grounded-method-research/rust-molecular-viewer/source-tracking.md`。

## 忽略与未索引

- scene selection 的任意矩阵 transform 与 active-altloc 语义，以及桌面三平台验收和多对象拾取在后续计划中。

## 刷新规则

- 刷新触发：源码入口、crate 路径、skill 路由或文档位置发生变化。
- 最近依据：2026-12-14 多实例、命名选区及正交周期选择。 [当前进度](current.md)

## 最后更新时间

- 2026-12-14
