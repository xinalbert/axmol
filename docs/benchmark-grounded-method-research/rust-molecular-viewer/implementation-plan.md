# AXMol 实施计划

截至 2026-12-04，M0 双球原型已从 workspace 移除，桌面 wgpu 后端由 eframe 管理。根 workspace 的桌面入口使用 wgpu 绘制分子，并在 macOS Metal 上验证球棒、异步原子拾取和原生 PNG 输出。后续新增表示、视口效果与分子出图默认由 GPU 绘制和验收。CPU 光栅器仅作为回退，也可显式启用以对照。基础 mmCIF 和 PBC 的边界见[当前进度](../../project-implementation-tracker/current.md)，源码入口见[源码布局](../../../crates/README.md)。

架构依据见 [架构评估](architecture.md)，参考代码和来源见 [来源记录](source-tracking.md)。本计划以一名熟悉 Rust、具备基础 GPU 开发经验的开发者全职投入为估算假设；工期是规划判断，非 benchmark 或交付承诺。

## 1. 里程碑和退出条件

| 阶段 | 建议范围 | 完成条件 | 粗估投入 |
| --- | --- | --- | --- |
| M0 技术原型 | 宿主、深度、offscreen、输入、导入样本、最小命令 | 能加载含身份信息的分子，旋转、拾取、报告原子；通过 DPI/resize；确定宿主和 parser | 1-2 人周 |
| M1 数据闭环 | workspace/core/io；PDB/mmCIF；帧、编号、altloc、键来源 | 异常 fixture 全部有确定结果，未知/缺失不静默丢失；命令可无 GUI 测试 | 2-3 人周 |
| M2 可用 Viewer | 球棒线、多个对象、选择、测量、控制台、会话、PNG、基础撤销 | 从加载到选配体、着色、测距、保存恢复可完整完成；性能目标校准并记录 | 3-5 人周 |
| M3 科研表达 | 蛋白 cartoon、二级结构来源、VdW/SAS 表面、透明/高亮 | 断链正确；表面 kind 与参数可追溯；可取消、旧任务结果不覆盖新状态 | 4-7 人周 |
| M4 轨迹与发行 | 固定拓扑帧源、预读、seek、PBC 策略、三平台回归和打包 | 内存有界、帧身份正确；安装/字体/文件路径/设备丢失有验证 | 3-6 人周 |
| M5 高级能力 | SES、体数据、Python API、离线高质量出图、编辑 | 各项独立需求与算法验证通过 | 不在本轮可靠估算范围内 |

M0-M2 合计约 6-10 人周，达到有边界的可用 viewer；M0-M4 约 13-23 人周，尚不等于替代完整 PyMOL。若需要从头学习图形管线、重写完整 mmCIF parser 或实现 SES，应重新估算。已完成的 core 基础不替代 M0 的端到端原型验收，后续仍以 M0 的实际产出校准时间。

<a id="file-format-expansion"></a>

#### 第 11 项补充：文件格式扩展

11a–11c 已接入 `axmol-io::import_file`、桌面 **Load**、`open` 和 `--open`。含多个记录或坐标帧时，桌面从首项开始显示，可通过侧栏或 `record N`、`frame N` 切换。PDBx/mmCIF 支持 `_atom_site`、`_cell`、`_struct_conn`。后缀用于选择解析器，可识别的内容签名用于检查冲突。分子类别由解析后的链、残基、元素和连接等内容确定。[导入入口](../../../crates/axmol-io/src/lib.rs) · [桌面打开路径](../../../crates/axmol-app/src/main.rs) · [格式依据](source-tracking.md#file-format-sources)

| 子项 | 格式 | 首次支持范围与验收 |
| --- | --- | --- |
| 11a · 首批 | `.pdb`、`.ent`、`.cif`、`.mmcif` 及其 `.gz` 版本 | 在 `axmol-io` 统一路径分派、大小写后缀、gzip 解压及诊断，原有文本导入继续可用。1CRN 压缩前后得到相同的原子身份、坐标、显式键和晶胞。错误后缀、格式冲突、截断 gzip、超解压预算和缺坐标分别给出原因。 |
| 11b · 首批 | `.sdf`、`.mol` | 先读 V2000，随后以 V3000 样本独立验收。保留原子、坐标、键级、形式电荷、已支持的立体信息及 SDF 记录属性。二维记录保留平面坐标和维度来源。SDF 中独立记录分别列出，可在桌面选择。测试含多记录、一个有形式电荷与立体标注的分子，以及一个显式零键结构。 |
| 11c · 首批 | `.mol2` | 保留 ATOM/BOND、源原子类型、可用的子结构和部分电荷。用含芳香键、酰胺键和非连续源原子编号的样本检查端点、键型和电荷。未覆盖的键类型应保留原值或给出诊断。 |
| 11d · 后续结构 | `.pdbqt`、`.pqr`、`.gro`、`.xyz` | PDBQT 保留部分电荷、AutoDock 原子类型、多 pose 和文件提供的扭转树，完整键级需另有可靠来源。PQR 独立保存电荷、电荷来源和半径，验证有链与无链记录。GRO 验证原子顺序、三斜盒和 nm → Å（乘 10），可选速度按支持范围处理。普通 XYZ 验证元素、坐标和多记录，距离补键记录为推断。 |
| 11e · 大分子与晶体 | `.bcif`、`.bcif.gz`、小分子晶体 `.cif` | BinaryCIF 解码后走共享的 PDBx/mmCIF 归一化流程，以同一条目核对文本版和二进制版的身份、坐标与已支持类别。小分子 CIF 通过数据项识别，单独验证分数坐标、晶胞和对称性展开范围。`.mmtf` 留作存量兼容候选。 |
| 11f · M4 轨迹 | `.xtc`，再评估 `.trr`、`.dcd`、`.nc`、`.mdcrd` | 先打通 GRO/PDB + XTC，验证坐标单位、原子数和用户提供的拓扑原子顺序。轨迹段缺少原子身份时，要求显式绑定拓扑并记录映射依据。`.nc` 优先限定 AMBER NetCDF 轨迹约定。验收随机切帧、盒信息、错误拓扑和按字节预算缓存。 |
| 11g · MD 拓扑与配套坐标 | `.top` / `.itp`、`.tpr`、`.prmtop` + `.inpcrd`、`.psf` + 坐标文件 | 按实际 MD 工作流逐组评估。明确拓扑与坐标的绑定条件、字段覆盖及参数用途。`.itp` 的 include 解析、TPR 版本差异和力场参数各自界定范围。验收从拓扑取键和原子顺序，从配套文件取坐标。 |
| 11h · 序列、化学标识与额外交换格式 | `.fasta` / `.fa`、`.smi` / `.smiles`、`.inchi`、`.cml`、`.mae` / `.maegz` | FASTA 用于序列视图或结构关联。SMILES/InChI 可进入分子图入口，生成三维构象需由用户触发并记录生成方法。CML 与 Maestro 按实际交换需求选样本和字段范围，MAEGZ 同时验证压缩封装与内部记录。 |
| 11i · 写出 | PDB、MOL2、mmCIF、SDF/MOL | 按[保存与写出计划](#structure-and-session-save)交付当前帧、指定帧和多帧导出，逐格式公布字段覆盖和限值。 |

文件入口接受 UTF-8 文本，解压后上限为 128 MiB。SDF/MOL 支持 V2000 和 V3000 的原子、键、形式电荷、同位素绝对质量数和源立体标记。MOL2 保留源原子及键类型、子结构编号和名称以及部分电荷。SDF/MOL2 按显式键表显示连接，零键记录可显示独立原子。视口目前以单条图元显示每条键，归一化拓扑仍保留键级。复杂 MDL 属性（如 S-group 和增强立体集合）及未支持的 MOL2 区段通过诊断报告。完整结构写出仍在 11i。[桌面补键和键级](../../../crates/axmol-app/src/scene.rs) · [读取回归](../../../crates/axmol-io/tests/structure_formats.rs)

Python 或第三方工具可以用于生成固定回归样本和比较解析输出。优先用 Open Babel/RDKit 核对配体，Gemmi/Biotite 核对结构，GROMACS 或 MDAnalysis/MDTraj 核对轨迹。正式接入某个库前确认字段保留、许可证和分发成本。适配器统一输出 AXMol 类型。

<a id="structure-and-session-save"></a>

#### 第 9 项与 11i 项补充：结构写出与会话保存

桌面目前能在已加载文件内切换 record 和 frame。`save` 与 `png` 当前都导出 PNG。结构写出由 `axmol-io` 接收拓扑、选中的坐标帧和源属性。应用层负责解析对象、选区及帧范围，并管理 AXMol 会话。已有 `save view.png` 继续按当前行为导出图片。[桌面命令入口](../../../crates/axmol-app/src/main.rs) · [帧与拓扑](../../../crates/axmol-core/src/frame.rs)

| 子项 | 保存范围 | 验收 |
| --- | --- | --- |
| 11i-1 · PDB | 首批导出当前结构的当前帧、指定帧，以及所选原子。PDB 使用原子和残基身份、笛卡尔坐标及可表达的 occupancy、B-factor、altloc、晶胞和显式连接。 | 重读 1CRN 与子集，对比原子/残基身份、数值精度、显式键端点。多字符链、不可表示的编号、坐标溢出或键级损失需要可见诊断，避免静默截断。 |
| 11i-2 · MOL2 | 与 PDB 一起优先交付。每个输出块含一套坐标、原子类型、键级、子结构和可用的部分电荷。待写结构缺少可靠源类型时，按可表达范围报诊断或失败。 | 读写重读已有稀疏 ID 样本，验证芳香键、酰胺键和带符号的部分电荷。验证无部分电荷的结构仍保留缺失状态。 |
| 11i-3 · mmCIF 和多帧 | mmCIF 输出受支持的原子、晶胞和连接类别，保留完整链与残基编号。PDB 多帧使用 `MODEL/ENDMDL`，mmCIF 使用 `_atom_site.pdbx_PDB_model_num`。MOL2 多帧输出独立命名的分子块，记录对应帧号。 | 用行序不同的两帧按身份重读。确认当前、指定和全部帧的结果分别正确，且不同拓扑不会合成同一组帧。超出首版多帧契约的缺坐标或逐帧晶胞变化须给出诊断。 |
| 11i-4 · SDF/MOL | SDF 以逐条记录写出配体、坐标、可表达的键级、形式电荷、立体标记和数据项。MOL 写一个分子记录。 | 测试多个分子、重复属性名、带形式电荷与立体标记的配体和显式零键。分开记录 V2000 与 V3000 的写出范围。 |
| 9 · AXMol 会话 | 候选扩展名为 `.axmol`。保存版本、结构和坐标帧、活动记录/帧、表示、颜色、显隐、相机、选区与测量。普通结构优先内嵌。大型外部轨迹可保存可移植的引用、内容摘要和绑定策略。 | 将原结构移出原目录后重开内嵌会话，核对当前帧、相机、颜色、选择和测距。验证损坏文件、未知版本及变更的外部引用。用持久身份恢复选择和测量，GPU 缓冲在重开时由场景状态重建。 |

面向用户的帧号从 1 开始。结构导出默认写当前帧的整个活动结构。指定帧、全部帧及按选区导出均为显式操作。首版使用对象的原始坐标，显示变换保留在会话里。写选区时根据导出的原子重新编号，只保留两端均在选区内的键，并对空选区给出错误。压缩和文本写出都在替换目标前完成验证，写失败时保留原文件。

结构文件的 `.gz` 写出可复用 flate2 的 `zlib-rs` 后端。AXMol 会话先定义版本化文档，再使用同一后端压缩载荷。首版建议使用 gzip 流，在会话头声明压缩算法和格式版本。解压按会话独立的字节预算读取，验收压缩前后内容一致以及损坏、截断、超预算的错误路径。大型轨迹优先用外部引用保存，随机切帧仍由轨迹读取器负责。

[AXMol 会话文件 v1](session-format.md) 规定了文件头、数据版本、磁盘身份、迁移和发布前的跨版兼容验收。

交付顺序采用 **PDB/MOL2 当前帧 → 指定帧、多帧及 mmCIF → SDF/MOL**。会话保存可独立推进，使用版本化的应用文档。结构导出可用 `export_structure`，会话使用 `save_session` / `open_session`，PNG 继续使用 `save` / `png`。这些新命令名用于描述首版入口。

## 2. M0 的具体任务

1. 在根目录建立 virtual workspace，成员源码位于 `crates/axmol-*`，再建立工具链锁。按同一个 egui 发布系列选择 egui/eframe/wgpu/winit，使用 `cargo tree -d` 检查重复依赖，并确认跨 API 传递的是兼容的 wgpu 类型。
2. eframe wgpu 宿主展示一个离屏分子视口，独立 color/depth pass，接入 egui 面板。先验证两个遮挡球，再用真实小分子。

M0 曾用双球原型验证 color/depth pass。当前桌面 GPU 视口已绘制真实分子，PNG 读取含 egui 叠加层的显示帧。

3. 实现最小 OrbitCamera，支持透视和正交；覆盖右手系、深度约定、zoom、clip、DPI 和窗口坐标到 viewport 坐标变换。
4. 创建最小 `Command::Load`、`Command::Select`、`Command::Color` 与 Document。相同操作从按钮和测试入口得到同样的领域状态。
5. PDB adapter 已覆盖作者编号、插入码、altloc、occupancy、B-factor、CRYST1、CONECT 及按身份匹配的多 model；基础 mmCIF adapter 已覆盖 `_atom_site`、`_cell`、`_struct_conn` 与同一 identity 的多 model 对齐。固定的 RCSB 1CRN PDB/mmCIF snapshot 已验证这些当前范围；其余 mmCIF category 或第三方 parser 的适配成本尚未评估。
6. 用 GPU 绘制球实例并验证整数 ID 附件和异步读回。
7. 运行固定 10k/100k 合成球场景，测首帧、p95 帧时、近景覆盖影响；记录结果，不提前接受“百万原子”宣传指标。
8. 决策记录：宿主保留 eframe 或切到 winit，说明具体证据；解析器采用/补充/更换，列未覆盖语义。

M0 不需要漂亮的全套菜单，但必须覆盖科学身份和输入/渲染接入；它应形成随后可保留的垂直功能链。

## 3. M1-M2 验收脚本

以下是拟议命令子集，不表示当前可运行，也不表示完整 PyMOL 语法兼容：

```text
load "crates/test-data/protein-ligand.cif", complex
select ligand, organic
show sticks, ligand
color green, ligand
select pocket, byres (polymer within 5 of ligand)
show spheres, pocket
zoom ligand
save_session "roundtrip.axmol"
export_png "view.png"
```

验收记录应包含对象/原子身份、选择成员、表示掩码、颜色策略和摄像机，而不仅是截图。额外完成鼠标选两个原子测距，支持撤销，以及关闭后重新打开会话。

`organic` 的 fixture 要给出明确化学分类参考。`within` 必须包含等于阈值、空选择、对象变换、两对象相同 atom serial、不同链相同残基编号等用例。

异步验收：加载过程中仍能旋转已有对象；加载取消不生成半成品；删除对象后旧任务不能使对象重新出现；连续切换 surface 参数只有最后有效版本可以提交。

## 4. 科学正确性测试集

| 类别 | 最小覆盖 |
| --- | --- |
| 原子身份 | 重复 serial、多对象、重排序、空链、多字符链、作者/标准编号不一致 |
| 残基 | 负编号、插入码、缺失残基、同号不同链、非聚合物缺失 label_seq_id |
| 构象与模型 | altloc、同残基一致构象选择、MODEL 原子数不同、MODEL 行顺序不同 |
| 成键 | 显式单/双/芳香键、未知键级、金属配位、跨残基键、构象不兼容 |
| 选择 | 布尔优先级、括号、byres、within/around 差异、命名选择循环、过期集合 |
| 坐标 | angstrom 单位、非有限值诊断、缺失掩码、对象变换、PBC 开关 |
| Cartoon | 断链、单残基短段、未知二级结构、近直线曲线、网格归属 |
| Surface | 单球和双球、网格收敛、probe=0、空腔、取消、内存预算 |

PyMOL 可复用为行为参考的本地测试入口：`testing/tests/api/cif.py`、`testing/tests/api/selecting.py`、`testing/tests/api/test_selecting.py`。fixture 接入项目时使用固定样本与来源摘要，测试不依赖另一台机器上的绝对目录。

## 5. 性能与跨平台验收

建议独立测量导入、归一化、索引构建、CPU 几何、GPU 上传、GPU pass、readback、端到端交互。每项指标说明计时边界，记录中位数与尾部延迟，release 构建重复执行。

MVP 先使用 1k/10k/100k 原子场景；百万原子用于压力测试，不与普通可用性绑定。100k 场景目标为基准机 1080p、指定画质与键数下 p95 不高于 33 ms；达不到则依据瓶颈调整实现或明确降低画质，不改写测试定义掩盖结果。

Windows/Linux 至少在 M0 做一次 GPU 冒烟验证，完整发行放在 M4。验证字体与中文输入、剪贴板、拖放、文件路径、HiDPI、多显示器、睡眠恢复和无可用 GPU 时的错误提示。renderer 应允许在缺少可选 GPU 特性时降级，基础显示不依赖 compute culling/indirect draw。

缓存验收必须有可观察计数：改颜色不重新生成表面，相机旋转不重建原子拓扑，连续播放不无限缓存帧，关闭对象能释放相关 CPU/GPU 资源。

### macOS Metal 视口基准

2026-12-04 实测于 Mac16,10、Apple M4、32 GiB 统一内存和 macOS 15.7.7（24G720）。工具链为 Rust 1.99.0，依赖锁为 eframe 0.36.2 与 wgpu 30.0.1。Release 构建使用默认棒状显示和光照、单采样，沿同一组 20 个相机角度循环。每个条件预热 20 帧，统计后续 80 帧。覆盖率为最后一帧中带原子 ID 的像素比例。

| 样本 | 原子 / 键 / 实例 | 物理像素 | 覆盖率 | CPU 光栅 | GPU 编码与提交 | GPU 编码至完成 | GPU 分子 pass |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1CRN | 327 / 337 / 664 | 1920×1080 | 7.28% | 7.879 / 8.196 | 0.034 / 0.047 | 0.919 / 1.134 | 0.262 / 0.324 |
| 1TII | 5684 / 5575 / 11044 | 1280×720 | 16.66% | 11.183 / 11.695 | 0.036 / 0.051 | 1.353 / 1.698 | 0.532 / 0.845 |
| 1TII | 5684 / 5575 / 11044 | 1920×1080 | 16.67% | 23.159 / 23.698 | 0.087 / 0.111 | 1.661 / 1.899 | 0.785 / 0.805 |

时间单位为 ms，均按 p50 / p95 记录。CPU 计时包括生成颜色、深度和 ID 缓冲的完整软件光栅调用。GPU 编码与提交包括 uniform 写入与队列提交。编码至完成另外等待本帧 GPU 工作结束，测量时只保留一帧在飞。分子 pass 使用 Metal timestamp query，查询读回单独提交。以上计时的范围止于分子层，桌面合成、呈现、文件导入和 PNG 编码另行计时。

| 样本与尺寸 | 初次生成实例 | 首次上传并等待 | GPU 附件估算 | GPU 实例缓冲 |
| --- | ---: | ---: | ---: | ---: |
| 1CRN 1920×1080 | 0.015 ms | 2.384 ms | 23.73 MiB | 0.0625 MiB |
| 1TII 1280×720 | 0.085 ms | 1.223 ms | 10.55 MiB | 1.00 MiB |
| 1TII 1920×1080 | 0.104 ms | 0.550 ms | 23.73 MiB | 1.00 MiB |

附件按颜色、深度和 ID 各 4 B/像素估算。实例缓冲为程序申请的容量。整个基准进程的峰值 RSS 为 144.81 MiB，包括 CPU 与 GPU 对照、驱动和统计读回。统一内存中的驱动实际占用未单独测量。三个条件的上传是一次性采样，相机运动复用缓冲。

- 1CRN SHA-256 为 `42199a30a0701864a2a5cc76cd7f35cc544cd0e65fbcf63e03c166543249b811`。[输入](../../../crates/axmol-io/tests/fixtures/rcsb/1crn.pdb)
- 1TII SHA-256 为 `522267ab679015f696840f5f0124e534f4695310d240a76c030d8f13d19f5d64`。[输入](../../../crates/axmol-app/assets/1tii.pdb)

```sh
cargo test --release --locked -p axmol-app --bin axmol-desktop-app viewport_benchmark -- --ignored --nocapture
cargo test --locked -p axmol-app --bin axmol-desktop-app -- --include-ignored --skip viewport_benchmark
cargo test --locked -p axmol-app --test viewport_export -- --ignored --test-threads=1
```

Metal 语义回归在三组球棒配置和尺寸下逐像素比对 CPU 的整数 ID，且颜色容差为每通道 2，三组均无超差像素。验证圆柱分色、端点及遮挡、球体近裁剪、隐藏原子、无精确 ID 的线段、先前布局的请求失效。原生 2× 窗口还验证了分步保存、选择与相机变化、测量文字和整窗裁剪像素一致。

## 6. M3-M4 特别约束

cartoon 的二级结构来源写入 provenance；外部文件注释与算法推断分开，不能不作说明地混用。蛋白和核酸分开验收。

surface 的构建模式、分辨率、probe、半径表、空腔规则、平滑和算法版本进入会话及缓存键。SAS 完成不等于 SES 完成。

trajectory 的 FrameSource 提供帧数（可未知）、读取/seek 能力和帧身份验证。帧缓存按字节预算而非仅按帧数限制；可 seek 与仅顺序读取分别报告能力。播放跳帧策略不影响指定帧科学分析；不同 topology 必须拆分或显式映射。

MVP 的格式读取不包含结构修复、质子化、力场计算、MD 模拟或 docking；后续可通过独立工具/API 接入，避免把计算工作流放入 UI 事件或 render pass。

## 7. 架构验收清单

- core、select、io 和领域命令能够不创建窗口进行测试。
- renderer 不读取 PDB/mmCIF，不访问应用 Document，不修改化学数据。
- GUI 控件产生 typed Command；文本命令最终进入同一执行器。
- 领域身份、运行时数组索引和 GPU pick ID 分离。
- 每类缓存明确列出依赖版本；后台结果提交时核对版本。
- 保存的是可迁移 schema，GPU 数据通过源状态重建。
- 不为未来插件系统、ECS、通用 render graph 或网络协作提前建立复杂框架。
