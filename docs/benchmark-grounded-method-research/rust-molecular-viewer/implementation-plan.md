# AXMol 实施计划

截至 2026-12-04，M0 双球原型已从 workspace 移除，桌面 wgpu 后端由 eframe 管理。根 workspace 的桌面入口使用 wgpu 绘制分子，并在 macOS Metal 上验证球棒、蛋白 cartoon、ribbon、异步原子与残基拾取和原生 PNG 输出。后续新增表示、视口效果与分子出图默认由 GPU 绘制和验收。CPU 光栅器仅作为回退，也可显式启用以对照。基础 mmCIF 和 PBC 的边界见[当前进度](../../project-implementation-tracker/current.md)，源码入口见[源码布局](../../../crates/README.md)。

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

M5 的 `API1` 已交付无窗口 Rust 会话、macOS arm64 Python 预览包、`.axm` 脚本、桌面 `ax` 和命令参考。共享命令支持载入、选择、计数、表示显隐、着色、切帧、测距和 GPU PNG。透视和正交导出已通过 Metal 验收，公开发行与跨平台验收属于第 5 步。 [Python 包与命令计划](python-api-plan.md) · [命令参考](../../user-guide/commands.md)

M5 的 `EDIT1` 覆盖单对象删除和按选择编辑原子与残基。共享入口接受显式笛卡尔坐标，新增原子要求单帧，已有多帧可共用经过编辑的拓扑。桌面会话保留编辑后的记录。 [桌面编辑命令](../../user-guide/desktop-commands.md#编辑结构) · [Python 编辑 API](../../user-guide/python-quickstart.md#编辑结构)

M5 的 `EDIT2` 覆盖按双原子选择新增键、设置键级和删除键。桌面、脚本和 Python 共用执行。桌面会话保留距离推断排除项。构象构建仍待实施。 [桌面编辑命令](../../user-guide/desktop-commands.md#编辑结构)

M5 的 `EDIT3` 和 `MOUSE1` 提供桌面 `move` 命令。编辑模式用 Ctrl＋左键拖动单个原子、当前选区或单个标签。文字命中优先，松手提交一次坐标移动或标签偏移，支持命令重放、撤销和会话恢复。 [桌面结构编辑](../../user-guide/desktop-commands.md#编辑结构) · [标签](../../user-guide/desktop-commands.md#标签)

M2 的桌面相机支持 `turn` 按当前视图轴转动。M5 的桌面 `align` 对两个对象各选一条蛋白链，按 BLOSUM62 比对后拟合当前帧，可只报告 RMSD 或应用可撤销的刚体变换。 [相机取景](../../user-guide/desktop-commands.md#相机取景) · [蛋白结构对齐](../../user-guide/desktop-commands.md#蛋白结构对齐)

M2 的 `SET1` 用同一设置表处理桌面 `set`、`get`、`unset`、帮助和补全。视口参数作用于全场景，对象参数可指定对象、组或当前全部对象。对象表面颜色独立于原子配色，随会话 1.24 保存。 [桌面设置命令](../../user-guide/desktop-commands.md#setget-与-unset) · [PyMOL 设置核查](source-tracking.md#pymol-设置命令)

<a id="pymol-display"></a>

### PyMOL 显示能力对照与分项实施计划

2026-12-04 对照本地 PyMOL 3.2.0a（`46530027e68d`）与 AXMol 桌面源码。下表按用户可调用的功能计数，分母列出实际检查的项目。各行有重叠，分别用于验收。核查方式为源码走读与样本统计，双端画面和性能尚待实测。[PyMOL 符号与测试入口](source-tracking.md#pymol-display-sources)

| 检查范围 | 当前 AXMol | 具体差距 |
| --- | --- | --- |
| 原子显示表示 | 5/12 有桌面入口，即 `lines`、`sticks`、`spheres`、`cartoon`、`ribbon` | 按 PyMOL 的 `cRepsAtomMask` 计，其余包含 `surface`、`mesh`、`dots`、`labels`、`nonbonded`、`nb_spheres`、`ellipsoids`。这里的 `labels` 指原子标签，测距文字另计。 |
| 化学键线框 | 基本连线、全局线宽、端点分色、半键、双键和三键、芳香键虚实线、键拾取 | `show lines` 使用来源键级。每条线框键的各段共享同一拾取身份，端点按各自的颜色和显隐绘制。 |
| 蛋白 cartoon | 4 个环节已接入首版单结构桌面 | 文件二级结构输入、主链分段、GPU 截面挤出、按选区显示和残基拾取。 |
| 结构文件 | PDB、mmCIF、SDF/MOL、MOL2 支持读取和写出，GRO、普通 XYZ、PDBQT、PQR 和 BinaryCIF 支持读取。 | 字段覆盖、多帧和独立记录的边界见[第 11 项](#file-format-expansion)。 |
| 几何测量 | 距离、夹角和有符号二面角 | 支持单记录及跨对象命名测量、拾取、标注、撤销和会话恢复。 |
| 对象与帧 | 多个源文件共用视口，各自可切换记录和模型 | 桌面以 Document 对象与实例区分拾取。每个源文件显示所选记录和帧，各对象的 GPU 表面一起绘制。 |

**PyMOL 怎样生成画面**

- **Lines。** `CoordSet::update` 按状态调用 `RepWireBondNew`。它遍历对象已有的键，用当前坐标集查两端原子，再检查各端的表示掩码。普通异色键可在中点分色，打开 `half_bonds` 可显示可见一侧。启用 `valence` 时按键级生成平行线或芳香键线型。生成的绘制数据带端点原子及键的拾取信息。AXMol 的对应入口是 `Molecule::from_imported` 和共享绘制数据中的线段分支。[成键与桌面分子](../../../crates/axmol-app/src/scene.rs) · [绘制数据](../../../crates/axmol-app/src/render_data.rs)
- **Cartoon。** PyMOL 可从 PDB/mmCIF 读取二级结构，也可用 `dss` 根据主链几何和氢键模式赋值。`RepCartoonNew` 使用已有赋值。蛋白路径以 Cα 为锚点，完整主链用相邻 Cα 之间的三键连接检查连续性，trace 模式用序列连续性规则。遇到间隙可分段，符合设置的小间隙可用虚线。主链 N、C、O 提供截面朝向，随后采样曲线、计算切线并修正法向。螺旋可用椭圆截面或圆柱，β 链可用扁带或箭头，loop 用圆管。截面沿各段生成带拾取信息的几何。[核查过的源码函数](source-tracking.md#pymol-display-sources)

**1CRN 的验收基准。** 仓库内的 PDB 和 mmCIF 各记录 2 段螺旋（A 链 7–19、23–30，共 21 个残基）和同一张 β 折叠的 2 条链段（1–4、32–35，共 8 个残基），合计覆盖 46 个残基中的 29 个。两种 adapter 均向桌面提供 327 个原子、3 条显式二硫键及这 4 个区间。其余 17 个残基只按“文件无上述注释”验收，计算赋值另行比较。[PDB 样本](../../../crates/axmol-io/tests/fixtures/rcsb/1crn.pdb) · [mmCIF 样本](../../../crates/axmol-io/tests/fixtures/rcsb/1crn.cif) · [已有导入断言](../../../crates/axmol-io/tests/public_fixtures.rs)

**分项任务与验收。** 以下 12 项列出交付范围。第 1–4 项覆盖数据、命令与线框，第 5–7 项的文件标注与蛋白丝带已接入单结构桌面。第 8–12 项按各自的验收条件推进。

| 项 | 阶段与涉及模块 | 要做的工作 | 可核对的验收结果 |
| --- | --- | --- | --- |
| 1 | M1 · core → app 桌面分子 | 从当前帧保留下标与稳定原子、残基身份的映射，传递缺失坐标掩码、完整链名、插入码和活动 altloc。桌面已有完整链名和残基身份用于主链与选区显示，细化通用选区的插入码及 active altloc 语义。 | 缺坐标的原子不在原点出现，也不参与连线和包围盒。链 A 与 AA、残基 10 与 10A 可分别选中，不跨互斥构象连线。 |
| 2 | M1 · io、core、app 成键 | 保留显式连接、组件键和距离推断键的来源与键级。文本 mmCIF 与 BinaryCIF 支持用本地 CCD 补充缺少键表的组件。 | 1CRN 的 3 条显式二硫键各保留一次。验证单、双、三、芳香和未知键级、写出往返、本地 CCD 优先级和 OK8 原始结构导入。 |
| 3 | M2 · app 命令、Document、选择 | 让 GUI 与控制台共用按对象、选择保存的表示掩码。对未知表示名报错，沿用有效的显示或隐藏选区操作。 | A 链显示 lines 时配体仍可单独显示 sticks。无效表示命令返回诊断，执行前后可见集合相同。 |
| 4 | M2 · app 表示、光栅器、拾取 | 实现线框的整键、半键和键拾取。Sticks 显示多重键及五元、六元环内的共轭线。两种表示支持配位虚线、芳香虚实线与多重键间距。Sticks 可切换偏移或对称样式。 | 用 C–O、仅一端可见、孤立双键、三键、五元及六元环和配位键验证画法。核对键 ID、Metal 输出与会话往返。 [键级与配位键](../../user-guide/desktop-commands.md#键级与配位键) |
| 5 | M1/M3 · core、io | 以残基身份保存 PDB `HELIX/SHEET`、mmCIF `_struct_conf/_struct_sheet_range` 的范围、类型和出处。后续计算赋值单独记录方法、版本及适用帧。 | 两种 1CRN 输入返回同一组 4 段、29 个残基。用含插入码的区间和无注释样本验证端点与未知状态。 |
| 6 | M3 · app 蛋白主链几何 | 按链、构象、坐标和肽键连续性切分主链。以 Cα 采样，主链原子提供朝向。为仅含 Cα 的模型提供 trace，区分文件注释与几何推断。 | 断链两侧形成独立段。单残基、近直线和缺主链原子样本均有定义的输出，采样点和法向有限，连续截面不突然翻转。 |
| 7 | M3 · app 表示、视口、选择 | 沿主链生成 helix、strand、loop 几何，保留三角形到残基的映射，接入显示、着色、拾取、PNG。 | 在 1CRN 标注的两段螺旋和两条 β 链上各拾取一个已知残基。验证 β 箭头朝链的前进方向，蛋白 cartoon 与配体 sticks 可同时显示。 |
| 8 | M2/M4 · app Document、帧源 | 桌面使用对象/实例身份和当前帧，接入多对象载入、切帧与后续轨迹播放。 | 两个对象都有相同 serial 时仍能分开拾取。切换行序不同的第二个 model 后，相同身份显示该帧坐标，缺失点随帧更新。 |
| 9 | M2 · app 命令、测量、会话 | 增加夹角、二面角和命名测量，按[保存与写出计划](#structure-and-session-save)持久化对象、表示目标、颜色、测量及相机，并接入基础撤销。 | 已知坐标给出预期 Å 距离、90° 夹角和有符号二面角。撤销一次表示切换、保存并重开，逐项核对身份和画面状态。 |
| 10 | M3/M5 · app 表面及其他表示 | 先按既有路线实现 VdW/SAS。核酸 cartoon、SES 和体数据各按自身输入与算法单列。 | VdW/SAS 按单球半径及探针半径与解析表面积比对，记录网格收敛。核酸另用有骨架间断的样本，体数据另用有单位和等值面的标量场。 |
| 11 | 格式扩展 · io、core、app 文件命令 | 按[文件格式扩展计划](#file-format-expansion)增加压缩结构、配体、对接和 MD 数据入口，分别记录读取、显示和写出范围。 | 逐格式核对原子身份、坐标、键和源属性，并通过桌面打开、选择记录或切帧。 |
| 12 | M2–M4 · app 表示缓存、渲染、测试 | 分别记录拓扑、坐标、表示参数、颜色、相机变化引起的重算。通过默认 GPU 路径验收每种新表示及其 picking，显式启用 CPU 回退可验证已有回退能力。 | 旋转时几何重建次数为零，换帧时更新对应几何。固定分子、键数、硬件、分辨率与画质，分别报告构建时间、p95 帧时和拾取结果。复用现有视口 PNG 对照，并增加线框与 cartoon 的语义断言。 |

第 8 项的桌面对象身份、多源载入和切帧已实施。追加结构保留原始 Å 坐标，切换活动对象保留各源文件的选区与视图编辑状态。GPU 和 CPU 测试验证相同源 serial 的拾取归属。PDB 导入按化学身份对齐重排的 MODEL，原子集合不同的 MODEL 继续作为独立记录。已对齐的帧可用缺失掩码表达缺坐标。连续轨迹播放随第 11 项的 MD 数据入口推进。[桌面对象与拾取](../../../crates/axmol-app/src/bin/axmol-desktop-app/workspace/desktop_scene.rs) · [实施记录](../../project-implementation-tracker/current.md)

第 9 项的视口对象树与多来源会话已接入。组及对象支持嵌套、排序、显隐和批量显示编辑。右栏操作与控制台、启动脚本共用 `scene` 命令。组隐藏按层级生效，组着色和表示应用到现有后代对象。DOC1 按对象绘制与拾取表面，控制台和鼠标可跨对象创建距离、夹角和二面角。场景测量通过 `.axmol` 1.9 保存。 [桌面使用与脚本](../../user-guide/desktop-commands.md#多对象表面和测量) · [会话格式](session-format.md)

#### 对象树行菜单

| 入口 | 实施 | 验收 |
| --- | --- | --- |
| A | 对象和组的取景、移动与重命名。选区的取景、清除和拾取方式。 | 显隐在 S/H，取景用原有相机命令。 |
| S/H | 同一组已有表示，含 Surface，另提供水、氢和标签的显隐。H 提供隐藏全部表示及标签，整行显隐单列。 | 对象、组和 `(sele)` 各自派发。批量隐藏一次撤销，恢复标签保留内容和样式。 |
| L | 清除、对象名称、常用字段、其他属性与独立的标签样式窗口。 | 连续调整样式时保留窗口，命令日志可重放。 |
| C | 按元素、按链和固定颜色。 | 目标为该行，场景颜色与标签文字颜色分别使用其现有设置。 |

这组入口已接入桌面。普通对象、当前 `(sele)` 和保存的命名选区均提供 A/S/H/L/C。命名选区直接按保存的成员取景、显隐、设置标签和配色，保留当前点选。菜单回显可重放的 `show`、`hide`、`label` 和 `color` 命令。跨记录的 Surface 开关与对象标签隐藏写入会话 1.20。 [操作与命令](../../user-guide/desktop-commands.md#右侧对象树与-scene-命令)

表示、原子类别及配色的短命令支持对象或组目标，例如 `show sticks, #3`、`hide hydrogens, #2` 和 `color cyan, "My complex"`。外观窗口使用 `appearance show|hide`，原有脚本写法可继续执行。标签按对象当前记录或当前选区绘制，通过 1TII 的 712 个蛋白残基检查完整性。

标签样式默认使用透明底。对象和组可通过标签样式窗口或 `label style background` 设置实色底，颜色保存在 1.21 会话并进入视口 PNG。 [标签命令](../../user-guide/desktop-commands.md#标签)

后续独立评估 Show As、主链和侧链范围、仅隐藏非极性氢、隐藏未选中，以及非键合原子、晶胞和独立网格、点等表示。PyMOL 的 valence 使用选区键设置，AXMol 当前使用视图的键显示设置。 [PyMOL 行菜单源码](source-tracking.md#pymol-row-menus)

显隐命令的显式 `all` 目标覆盖已载入对象。表示、原子类别、标签与 `everything` 接受活动对象命名选区和跨对象快照，使用保存的成员执行，批量编辑一次撤销。`help hide` 列出默认范围、目标和整对象恢复命令。 [操作与命令](../../user-guide/desktop-commands.md#右侧对象树与-scene-命令)

第 9 项同时提供 PyMOL 式当前选区 `(sele)`。视口点选按残基或原子跨对象累积。A 菜单可保存命名选区快照，添加的选区标签随原子身份保留，可在 1.22 会话中恢复。高亮通过 GPU 合成黄色轮廓，配色、遮挡和拾取沿用各表示。 [点选、表示和配色](../../user-guide/desktop-commands.md#视口点选与-sele)

`label SELECTION, EXPRESSION` 在执行时生成逐原子标签，支持字段、文字、拼接和小数格式。命名选区和选择表达式可直接作为目标，编辑沿用原子身份和场景撤销。1.23 会话保存生成的文本，原有预设字段继续使用当前帧。 [自定义原子标签](../../user-guide/desktop-commands.md#自定义原子标签)

`select NAME, EXPR` 与 A 菜单共用场景选区快照和会话格式，显示、着色和标签可直接引用名称。桌面通过 Document 的布尔、残基和空间算子评估当前记录。全场景查询支持跨对象的笛卡尔距离。 [选择表达式](../../user-guide/desktop-commands.md#选择表达式)

第 9 项的桌面鼠标操作在左栏回显可重放的命令。视口旋转、缩放、滑块和面板尺寸记录手势结束时的值，点选记录对象节点及其记录中的原子索引。 [鼠标操作与命令回显](../../user-guide/desktop-commands.md#鼠标操作与命令回显)

第 9 项的 **Edit** 菜单接入日志单行和全文复制、剪切粘贴、全选及撤销重做。文本编辑沿用当前输入焦点，活动对象与场景历史支持按最近操作回退和恢复，并回显对应命令。 [桌面菜单](../../user-guide/desktop-commands.md#桌面菜单)

第 9 项的标签可用 `label residues` 操作活动对象，逗号后可指定选区、对象或组。对象行和选区行的标签菜单回显相同语法。 [桌面标签](../../user-guide/desktop-commands.md#标签)

视口上方的序列条按稳定残基身份选取活动记录中的链、残基和非水配体。单击、拖选和修饰键多选复用 `(sele)`，控制台与启动脚本使用同一套 `sequence` 命令。 [序列条用法](../../user-guide/desktop-commands.md#视口上方的序列条)

第 7 项的桌面 cartoon 默认使用柔光，保留原有螺旋、β 链和 loop 几何。**View → Appearance** 打开独立浮窗，其实时光照与背景控件和控制台共用命令，沿用会话视图字段。浮窗显隐也可通过控制台和启动参数 `--run` 操作。第 9 项的控制台支持 `help COMMAND` 与 `COMMAND --help` 查询参数和示例，Tab 补全常用命令、选择语法与出图尺寸；命名选区和 `scene group` 支持命名及后续复用，`save` 可指定 PNG 像素尺寸。输入、命令回显和帮助示例使用语法着色。 [桌面命令帮助与选择](../../user-guide/desktop-commands.md#视口点选与-sele) · [视口、选区光照与背景](../../user-guide/desktop-commands.md#视口选区光照与背景)

#### 后续 GPU 表示

蛋白和核酸 cartoon、ribbon、Putty、VdW、SAS、SES 和 Gaussian 已接入共用 GPU 深度与拾取路径。10a–10c 的分子表面以及 7c 的 Putty 和标准核酸 cartoon 已通过 Metal 与 macOS 原生 PNG 验收。10d 的 Gaussian、原子标量着色和规则 OpenDX 等值面已通过 Metal 离屏验收。Gaussian 与 OpenDX 的原生 PNG 待解锁复验。 [实现分工、依赖与验收](gpu-representation-plan.md) · [当前进度](../../project-implementation-tracker/current.md)

#### 对象级表示参数

桌面 `create NAME, SELECTION` 从单个源对象的显示帧生成独立对象，保留选中原子的链和内部连接。Surface 按对象准备原子和提交网格，同对象中的多条链可以形成连续 SES。命名选区通过 `select` 保存原子身份。Apple M4 Metal 离屏验证同对象的 SES 接缝与拆分后的间隙、对象拾取。 [独立对象的 Surface](../../user-guide/desktop-commands.md#独立对象的-surface)

Sticks 可按原子覆盖键端和球头颜色。**C → Sticks** 支持 CPK 和自定义颜色，优先级高于对象的统一棒色。会话 1.38 按稳定原子 ID 保存覆盖。Apple M4 Metal 对照 C–O 键，氧端单独变色，碳端与重开后的结果逐像素复现。 [桌面命令](../../user-guide/desktop-commands.md#cartoonsticks-与-spheres-参数)

选区光照支持同一结构内的蛋白与配体分别设置 `ambient`、`direct`、`reflect`、`specular` 和 `shininess`。参数随原子保存并逐项继承视口默认值，调整时复用已上传的几何。应用面板、控制台、会话 1.37 和 GPU PNG 使用相同的设置。 [桌面命令](../../user-guide/desktop-commands.md#视口选区光照与背景)

Cartoon 支持螺旋截面朝向、β 链中心线平滑、β 链截面形状、截面半宽与半厚度、loop 半径和箭头。Sticks 的原子球半径按棒半径缩放。三种表示分别使用对象级颜色和透明度，并复用 GPU 加权透明合成与拾取。参数名称参考 PyMOL 设置，默认外观和取样沿用 AXMol。Apple M1 Pro Metal 已验证三种表示的透明 PNG、透明几何拾取与单对象会话重开的像素一致性。 [桌面命令](../../user-guide/desktop-commands.md#cartoonsticks-与-spheres-参数) · [PyMOL 源码核对](source-tracking.md#cartoon-参数核对)

Sticks 和 Lines 共用多重键与芳香虚实线开关。Sticks 增加多重键半径和间距比例。Lines 增加独立线色、屏幕间距或分子空间排布，以及以 Å 设定的偏移。Apple M1 Pro Metal 验证五元环双键和六元环芳香键的附加图元拾取、样式切换与会话恢复。 [键级与配位键](../../user-guide/desktop-commands.md#键级与配位键) · [键级参数核对](source-tracking.md#sticks-与-lines-键级参数核对)

Cartoon 的 α 螺旋支持弯曲圆柱和直圆柱。连续的螺旋段以 Cα 拟合轴线，圆截面半径可按对象设置。桌面面板和控制台共用命令与撤销记录，圆柱样式进入会话 1.29。 [桌面命令](../../user-guide/desktop-commands.md#cartoonsticks-与-spheres-参数) · [轴线源码核对](source-tracking.md#cartoon-参数核对)

带状 α 螺旋可按对象选择椭圆、矩形、圆角或哑铃截面，尺寸沿用以 Å 为单位的半宽、半厚。圆角与哑铃使用 16 边截面，过渡到其他二级结构时沿连续主链插值。哑铃端面沿横轴分条三角化，以覆盖两侧加厚区域和中央凹腰。非默认截面进入会话 1.30。 [桌面命令](../../user-guide/desktop-commands.md#cartoonsticks-与-spheres-参数)

β 链和带状 α 螺旋的 C 端箭头可分别开关。宽度和长度以各自默认尺寸的倍数调节。渐缩长度通过移动箭肩控制，箭尖与残基归属边界保留原位。只为连续且至少含两个残基的二级结构段标记末端。圆柱螺旋使用圆截面。自定义箭头进入会话 1.31。 [桌面命令](../../user-guide/desktop-commands.md#cartoonsticks-与-spheres-参数)

`cartoon dash, SELECTION` 将选区中的蛋白残基切换为带端盖的分段圆管，`cartoon automatic, SELECTION` 恢复其自动样式。分段使用已有蛋白主链路径，在残基边界裁短并封端，沿用 Cartoon 的显隐、颜色和透明度。提交进入场景撤销记录。持久原子 ID 进入会话 1.32。 [桌面命令](../../user-guide/desktop-commands.md#cartoonsticks-与-spheres-参数)

Putty 提供对象级的 Cα 属性、最小和最大半径及幂指数。沿用导入的 B-factor、占有率和部分电荷字段。取当前帧的主链锚点值，以对象当前帧有限值范围归一化后变换，缺值和恒定值使用中间半径。参数复用桌面设置、撤销、已有 GPU 放样和拾取，自定义映射进入会话 1.33。 [几何与单位](gpu-representation-plan.md#7c-putty)

蛋白主链的相邻 Cα 间可选择 4–24 的偶数细分，保留中点归属及连续段边界。圆形和椭圆截面可用 8 或 16 边，矩形继续按平面边缘放样，圆角和哑铃沿用各自模板。wgpu 按截面顶点数拆分绘制区间，保留实例顺序。核酸继续使用固定细分。自定义采样进入会话 1.34。 [桌面命令](../../user-guide/desktop-commands.md#cartoonsticks-与-spheres-参数)

<a id="dssp-assignment"></a>

#### 第 5 项补充：用 DSSP 从坐标识别蛋白二级结构

目标是让没有二级结构注释的蛋白也能按当前帧显示 helix、strand 和 loop。DSSP 的输出是逐残基赋值，第 6–7 项使用这些赋值生成 cartoon。建议先接入固定版本 `mkdssp` 的结果，建立对照，再按是否需要纯 Rust 运行决定是否移植规则。[DSSP v4.6.1 源码与样本依据](source-tracking.md#dssp-rules)

| 子项 | 实施内容 | 验收 |
| --- | --- | --- |
| 5a 文件注释与计算结果 | 保存文件原有区间，另存 DSSP 版本、帧、构象和逐残基原码。按链、编号及插入码对齐残基。 | 1CRN 可分别查看作者给出的区间和 DSSP 算出的区间。未知、缺主链原子与 DSSP 有效计算后的空白状态可区分。 |
| 5b 氢键与螺旋 | 输入主链 N、Cα、C、O，估算酰胺 H，以供体与受体之间的静电能量筛选氢键。在连续肽链上寻找连续起点的 3、4、5 残基跨度，分别识别 3₁₀、α、π 螺旋，按上游优先级处理重叠。 | 单个 4-turn 与连续 4-turn 有不同结果。覆盖链断点、脯氨酸供体和只有 Cα 的模型。只有 Cα 时可显示 trace，计算状态记为不可赋值。 |
| 5c β 桥与 β 折叠 | 在两段主链之间搜索平行或反平行的氢键配对，允许跨链。保留孤立 β 桥 B，将相邻的桥组合成梯形配对，再归并为 sheet，连续 β 链段记 E。 | 样本覆盖平行、反平行、跨链及孤立桥。逐残基核对 E/B，对提供配对信息的基准再核对伙伴残基和方向。 |
| 5d 接入与差分验证 | 先导入上游逐残基输出，保留 H/G/I、E/B、T/S、P 和空白的含义，由表示层映射为样式。若移植算法，在同一输入、帧、构象和参数下对比固定版本的 `mkdssp`。 | 先逐一核对 1CRN A 链 46 个残基，再扩展到上述边界样本，记录不一致的残基身份和原码。切帧更新计算来源与结果。 |

上游 1CRN 公开结果的文件头报告 DSSP 4.6.1。A 链 H 为 7–17、23–30（19 个残基），E 为 2–3、33–34（4 个），G 为 42–44（3 个）。余下为 T 3 个、S 6 个、空白 11 个。文件注释的 29 个残基用于验收导入，本地通过 `mkdssp 4.6.1` 复算的 46 个原码与公开记录逐一吻合。 [上游 1CRN 逐残基记录](https://pdb-redo.eu/dssp/db/pdb_00001crn/legacy)

桌面可为活动帧后台计算、列出原码并切换回文件注释。主链缺失的残基单独标记，计算结果里的有效空白显示为 coil。cartoon 将 H/G/I/P 绘制为螺旋，E/B 绘制为 β 链，T/S 和 coil 绘制为 loop。Metal 双帧回归覆盖赋值变化和 PNG 等待。 [桌面用法](../../user-guide/desktop-commands.md#按帧计算蛋白二级结构)

5b、5c 已使用 1UBQ、1TTA 和 1FHA 验证。AXMol 用 `mkdssp 4.6.1` 复算，500 个残基的原码、3/4/5-turn 标记及 104 个 β 配对的伙伴与方向和公开结果一致。另用 `TER` 断链变体验证 α 螺旋在断点截断，并确认下一段首个残基仍正常赋值。缺失主链与只有 Cα 的情况由独立测试覆盖。 [样本和复跑命令](../../../crates/axmol-analysis/tests/fixtures/dssp/README.md)

桌面默认按记录选择来源。存在文件注释时直接使用，蛋白记录没有注释时由内置 Rust DSSP 计算一个参考帧。多帧记录在播放和跳帧时复用赋值，几何使用各自帧的坐标。`dssp on` 用当前帧重新赋值，`dssp list` 报告参考帧。内置实现直接使用 Å 坐标，覆盖螺旋、β 桥与 β 链、turn、bend 和 PPII 的逐残基赋值。

2026-12-07 的自动识别补全（DSSP-AUTO）：核查 PyMOL `auto_dss` 的加载触发和 `dss` 主链几何／氢键规则。AXMol 保留已经逐残基对照验证的 Rust DSSP，修复后台调度只覆盖活动对象的问题。按活动对象优先、再处理其他可见对象，各自保留当前帧结果；隐藏的非活动对象延后计算。单个在途任务使用不可变坐标快照，切换焦点仍接收到原对象，删除、换帧和坐标编辑时拒绝旧结果。脚本及出图等待所有当前需要的赋值，以无注释蛋白、多对象和 Metal 窗口验收。

已完成：225 项应用默认测试和两项 Metal 原生窗口回归通过，双无注释蛋白的会话重开 PNG 逐像素一致。Apple M4 Release 上，1TII 的 712 个残基纯计算中位耗时为 1.981 ms（3 次热身、21 次采样）；该测量不含导入及显示，也不是本次调度修复的加速比。 [源码依据及复跑条件](source-tracking.md#auto-secondary-structure)

<a id="file-format-expansion"></a>

#### 第 11 项补充：文件格式扩展

11a–11c 已接入 `axmol-io::import_file`、桌面 **Load**、`open` 和 `--open`。含多个记录或坐标帧时，桌面从首项开始显示，可通过侧栏或 `record N`、`frame N` 切换。PDBx/mmCIF 支持 `_atom_site`、`_cell`、`_struct_conn`、`_struct_conf` 的蛋白螺旋和 `_struct_sheet_range`。后缀用于选择解析器，可识别的内容签名用于检查冲突。分子类别由解析后的链、残基、元素和连接等内容确定。[导入入口](../../../crates/axmol-io/src/lib.rs) · [桌面打开路径](../../../crates/axmol-app/src/bin/axmol-desktop-app/main.rs) · [格式依据](source-tracking.md#file-format-sources)

| 子项 | 格式 | 首次支持范围与验收 |
| --- | --- | --- |
| 11a · 首批 | `.pdb`、`.ent`、`.cif`、`.mmcif` 及其 `.gz` 版本 | 在 `axmol-io` 统一路径分派、大小写后缀、gzip 解压及诊断，原有文本导入继续可用。1CRN 压缩前后得到相同的原子身份、坐标、显式键和晶胞。错误后缀、格式冲突、截断 gzip、超解压预算和缺坐标分别给出原因。 |
| 11b · 首批 | `.sdf`、`.mol` | 先读 V2000，随后以 V3000 样本独立验收。保留原子、坐标、键级、形式电荷、已支持的立体信息及 SDF 记录属性。二维记录保留平面坐标和维度来源。SDF 中独立记录分别列出，可在桌面选择。测试含多记录、一个有形式电荷与立体标注的分子，以及一个显式零键结构。 |
| 11c · 首批 | `.mol2` | 保留 ATOM/BOND、源原子类型、可用的子结构和部分电荷。用含芳香键、酰胺键和非连续源原子编号的样本检查端点、键型和电荷。未覆盖的键类型应保留原值或给出诊断。 |
| 11d · 后续结构 | `.pdbqt`、`.pqr`、`.gro`、`.xyz` | PDBQT 保留部分电荷、AutoDock 原子类型、多 pose 和文件提供的扭转树，完整键级需另有可靠来源。PQR 独立保存电荷、电荷来源和半径，验证有链与无链记录。GRO 验证原子顺序、三斜盒和 nm → Å（乘 10），可选速度按支持范围处理。普通 XYZ 验证元素、坐标和多记录，距离补键记录为推断。 |
| 11e · 大分子与晶体 | `.bcif`、`.bcif.gz`、小分子晶体 `.cif` | BinaryCIF 解码后走共享的 PDBx/mmCIF 归一化流程，以同一条目核对文本版和二进制版的身份、坐标与已支持类别。小分子 CIF 通过数据项识别，单独验证分数坐标、晶胞和对称性展开范围。`.mmtf` 留作存量兼容候选。 |
| 11f · M4 轨迹 | `.xtc`、`.trr`、`.dcd`、AMBER `.nc` 和 `.mdcrd` | GRO/PDB 与轨迹按源原子顺序显式绑定，校验单位和记录布局。`.nc` 限定 AMBER NetCDF 轨迹约定，`.mdcrd` 以配套原子数检查定宽坐标行。验收随机切帧、晶胞、错误拓扑和按字节预算缓存。 |
| 11g · MD 拓扑与配套坐标 | `.top` / `.itp`、`.tpr`、`.prmtop` + `.inpcrd`、`.psf` + 坐标文件 | 按实际 MD 工作流逐组评估。明确拓扑与坐标的绑定条件、字段覆盖及参数用途。`.itp` 的 include 解析、TPR 版本差异和力场参数各自界定范围。验收从拓扑取键和原子顺序，从配套文件取坐标。 |
| 11h · 序列、化学标识与额外交换格式 | `.fasta` / `.fa`、`.smi` / `.smiles`、`.inchi`、`.cml`、`.mae` / `.maegz` | FASTA 用于序列视图或结构关联。SMILES/InChI 可进入分子图入口，生成三维构象需由用户触发并记录生成方法。CML 与 Maestro 按实际交换需求选样本和字段范围，MAEGZ 同时验证压缩封装与内部记录。 |
| 11i · 写出 | PDB、MOL2、mmCIF、SDF/MOL | 按[保存与写出计划](#structure-and-session-save)交付当前帧、指定帧和多帧导出，逐格式公布字段覆盖和限值。 |

文件入口接受 UTF-8 文本和 BinaryCIF 文件，解压后上限为 128 MiB。SDF/MOL 支持 V2000 和 V3000 的原子、键、形式电荷、同位素绝对质量数和源立体标记。MOL2 保留源原子及键类型、子结构编号和名称以及部分电荷。SDF/MOL2 按显式键表显示连接，零键记录可显示独立原子。视口目前以单条图元显示每条键，归一化拓扑仍保留键级。复杂 MDL 属性（如 S-group 和增强立体集合）及未支持的 MOL2 区段通过诊断报告。11i 的写出范围见[保存与写出计划](#structure-and-session-save)。 [桌面补键和键级](../../../crates/axmol-app/src/scene.rs) · [格式回归](../../../crates/axmol-io/tests/structure_formats.rs)

11d 的 GRO 单快照已交付。支持 `.gro`、`.gro.gz` 和文本粘贴。导入保持原子行序和源编号，连续的同编号同名原子归入同一残基，保留标题及可读的 `t=` 时间（ps）。坐标和盒长度从 nm 换算为 Å，接受三值正交盒及 GROMACS 约定的九值三斜盒。全零盒按无晶胞处理。速度校验后给出省略诊断。标准残基、水和常见单原子离子从名称推定元素，其他未识别元素保留未知状态。GRO 没有显式连接表。拼接多快照、GRO 写出和速度保存仍属后续工作。 [GROMACS 2026.4 规范](https://manual.gromacs.org/2026.4/reference-manual/file-formats.html#gro) · [GRO 回归](../../../crates/axmol-io/tests/gro_import.rs)

11d 的普通 XYZ 读取支持 `.xyz`、`.xyz.gz` 和文本粘贴。每个数据块作为独立记录，保留标题、元素及按源行序排列的 Å 坐标。桌面按距离补出的键标记为几何推断。扩展 XYZ、原子编号变体和 XYZ 写出仍属后续范围。 [Open Babel 3.2.0 格式说明](https://openbabel.org/docs/FileFormats/XYZ_cartesian_coordinates_format.html) · [XYZ 回归](../../../crates/axmol-io/tests/xyz_import.rs)

11d 的 PDBQT 和 PQR 读取支持普通文件、gzip 和显式文本格式。PDBQT 每个 `MODEL` 作为独立 pose，保留原子的部分电荷、AutoDock 类型及文件提供的嵌套扭转树。分支轴连接的键级记为未知，补充的显示键标为几何推断。PQR 保留可选链、坐标（Å）、部分电荷（e）及原子半径（Å），电荷来源标为输入格式。字段保存在单源会话 1.10 中。Vina v1.2.7 样本的四个 pose 均导入 40 个原子和 7 个分支。APBS v3.4.1 样本保留 +1 e 和 3 Å。 [桌面示例](../../user-guide/desktop-commands.md#导入-pdbqt-和-pqr) · [格式来源](source-tracking.md#file-format-sources) · [解析回归](../../../crates/axmol-io/tests/pdb_variants.rs)

11e 的 BinaryCIF 0.3.x 读取已交付，接受 `.bcif` 和 `.bcif.gz`。支持 `_atom_site`、`_cell`、`_struct_conn`、`_struct_conf` 和 `_struct_sheet_range`，按照文本 mmCIF 的规则保留模型帧、原子来源及坐标单位（Å），含结构的块各自成为记录。解码验证列长、掩码及编码，数值列最多 8,388,608 个值，解码后的字段与字符串合计估算上限为 256 MiB。RCSB 1CRN 的两种格式在支持的字段上逐项一致，桌面会话可脱离原文件重开。 [桌面示例](../../user-guide/desktop-commands.md#导入-binarycif) · [格式来源](source-tracking.md#file-format-sources) · [归档对照](../../../crates/axmol-io/tests/public_fixtures.rs)

11e 的 coreCIF 读取已交付，通过分数坐标字段识别晶体记录，支持 `.cif` 和 `.cif.gz`。六个晶胞参数用于换算笛卡尔坐标（Å）。显式对称操作展开一个晶胞，同一源位点的等价位置按分数坐标容差去重。可以在该晶胞内映射的显式键保留，跨边界键报告诊断。只有空间群名称或编号时保留源位点，已声明的非 P1 空间群会提示缺少对称操作。会话 1.11 保存晶胞及展开结果。 [桌面示例](../../user-guide/desktop-commands.md#导入小分子晶体-cif) · [归档与边界样本](../../../crates/axmol-io/tests/fixtures/crystal/README.md)

11f 支持标准 `.xtc`（magic `1995`）、`.trr`（magic `1993`）及下述 DCD、AMBER NetCDF 和 AMBER ASCII 变体显式绑定到已载入的完整 GRO、PDB 或 11g 配套拓扑。配套结构决定原子顺序。XTC 和 TRR 的坐标与盒长度从 nm 换算为 Å。XTC、TRR 和 DCD 扫描帧头及载荷长度建立文件偏移表。各格式索引上限为 100 万源帧。绑定时解码首个坐标帧，其余坐标按需解码。每个轨迹的缓存上限为 256 MiB 和 64 帧，超额逐出最久未访问的帧。读取时检查已打开文件的长度和修改时间，失败保留当前显示。 [GROMACS 2026.4 XTC 格式](https://manual.gromacs.org/2026.4/reference-manual/file-formats.html#xtc) · [索引和缓存回归](../../../crates/axmol-io/src/trajectory/indexed/tests.rs)

TRR 按帧识别单、双精度，读取可选晶胞、坐标、时间（ps）和有符号步号。支持 GROMACS 约定的正交与三斜盒，全零盒按无晶胞处理。缺少坐标的帧跳过并报告。速度、力、virial 和压力只校验块长度并报告省略，lambda 随帧头读取后丢弃。含非零旧式输入、能量、拓扑或对称性块时拒绝绑定。 [GROMACS 2026.4 TRR 格式](https://manual.gromacs.org/2026.4/reference-manual/file-formats.html#trr) · [TRR 回归](../../../crates/axmol-io/src/trajectory/trr/tests.rs)

DCD 支持大小端的 32 位 Fortran 记录、`CORD` 坐标、CHARMM/NAMD 与 X-PLOR 文件头。按三个 float32 轴记录读入 Å 坐标，使用完整首帧和一基 free atom 列表恢复后续帧，首帧占用一个缓存槽。CHARMM/NAMD 的 48 字节晶胞记录使用长度与角度或角余弦，全零按无晶胞处理。晶胞矩阵变体、额外维度和 64 位记录标记超出支持范围。步号按起始步和间隔计算，时间留空。帧数以文件中完整且边界有效的记录为准，非零头部计数不符时给出诊断。 [VMD DCD 插件源码](https://www.ks.uiuc.edu/Research/vmd/plugins/doxygen/dcdplugin_8c-source.html) · [DCD 回归](../../../crates/axmol-io/src/trajectory/dcd/tests.rs)

AMBER NetCDF（`.nc`）使用经典 CDF-1 或 CDF-2 容器及 AMBER 1.0 轨迹约定。坐标是 Å，时间是 ps，晶胞使用 Å 和度。坐标必需，时间可省略，盒长和盒角须成对出现，数值字段可用 float32 和 float64。读帧通过文件头中的记录跨度计算磁盘偏移，检查变量形状、单位、载荷边界、缺失值和晶胞。速度与力仅计入记录布局并给出省略诊断。模拟步号留空。带数值缩放、偏移或 `missing_value` 属性的已读取变量、NetCDF-4/HDF5、CDF-5、AMBER restart 和未结束的流式记录超出本次支持范围。 [AmberTools 轨迹约定](https://ics.uci.edu/~sources/amber/AmberTools.pdf#page=135) · [Unidata 经典文件布局](https://docs.unidata.ucar.edu/nug/current/file_format_specifications.html) · [AMBER NetCDF 回归](../../../crates/axmol-io/src/trajectory/netcdf/tests.rs)

AMBER ASCII（`.mdcrd`）在标题行后使用每行最多十个八列坐标字段，坐标单位为 Å。支持无盒、三值盒长和六值盒长与盒角，盒角使用度。三值盒沿用原始 GRO/PDB 的盒角。原结构缺少晶胞时会提示采用 90°。帧索引通过行布局定位，时间和模拟步号留空。文件不带原子数，用户需提供原子顺序一致的结构。桌面默认自动判定盒布局。若多种布局都可成立，可用 `attach_mdcrd --box none "trajectory.mdcrd"`、`--box lengths` 或 `--box lengths-angles` 指定。首版支持普通坐标轨迹，REMD 扩展、合并为一行的自由格式和 AMBER restart 不在支持范围内。 [cpptraj 读写实现](https://raw.githubusercontent.com/Amber-MD/cpptraj/master/src/Traj_AmberCoord.cpp) · [MDTraj 读写实现](https://raw.githubusercontent.com/mdtraj/mdtraj/master/mdtraj/formats/mdcrd.py) · [AMBER ASCII 回归](../../../crates/axmol-io/src/trajectory/mdcrd/tests.rs)

多帧 XTC、TRR、DCD、AMBER NetCDF 和 AMBER ASCII 可用侧栏播放按钮或 `play [FPS]` 顺序播放。初始目标为每秒 30 个坐标帧，支持小数和实时改速，0 使用以毫秒为单位的 `movie_delay`，负数尽可能快播放。播放到末帧停止，再次播放从首帧开始。后台工作线程与手动切帧共用解码缓存，同时只预读下一帧。提前读完时等到换帧期限，错过期限时由读帧完成事件触发更新。暂停、手动切帧或切换对象时废弃在途结果，读帧失败时停在已显示的帧。`--run` 脚本会等播放结束再执行下一条命令。 [播放与预读](../../../crates/axmol-app/src/bin/axmol-desktop-app/tasks/playback.rs) · [前台换帧间隔](playback-performance.md#前台换帧间隔2026-12-08)

2026-12-07 播放性能跟进已完成：对 326,525 原子、1001 帧实测 Release 原生程序并采样，缓存水分类、合并坐标／边界遍历、去除残基散列和单对象几何复制、复用 GPU 实例数组，并从单帧切片解码 smooth 磁盘坐标。原始 XTC 约 44 → 60 帧/s，smooth 会话约 18 → 28–36 帧/s；不同表示分别与自身基线比较。373 项工作区、79 项无桌面及三项 Metal 回归通过，两类同帧 PNG 均逐像素一致。窗口被系统遮挡，速率不代表屏幕实际呈现 FPS，smooth 仍有波动。 [测量条件、阶段基准与限制](playback-performance.md)

轨迹视频已通过 wgpu 离屏渲染和本机 FFmpeg 管道导出 MP4。首版支持单一轨迹区间、步长、倒放、首尾定格及相机关键帧。后续步骤包括多区段剪辑和会话保存。 [视频与关键帧计划](movie-plan.md)

`smooth selection, passes, window, first, last, ends, cutoff=..., pbc=...` 显式执行 PyMOL 式坐标窗口平均，默认值为 all/1/5/1/0/0/-1/1，不设置勾选控件。实现覆盖端点加权、循环、重复平均、跳跃 cutoff 和正交／三斜 PBC；缺失坐标保持缺失，逐帧元数据和原子身份保留。小记录使用内嵌副本，大索引轨迹使用有界帧缓存与无损磁盘轮次，不修改源文件。处理后播放、测量、导出及会话读取统一的新坐标；场景撤销按对象批次交换原始记录。大索引轨迹后台处理，支持进度、取消、版本核对与共享文件撤销，移除完整记录 32 MiB 和一亿采样限制；内嵌原始撤销数据仍受 32 MiB 合计预算约束。大 XTC 结果通过关联会话 1.26 和无损坐标附属文件恢复。多对象独立处理自己的帧范围和晶胞。 [平均算法](../../../crates/axmol-app/src/smooth.rs) · [桌面命令与撤销](../../../crates/axmol-app/src/bin/axmol-desktop-app/tasks/trajectory_smooth.rs) · [用法与参数](../../user-guide/desktop-commands.md#轨迹播放与-smooth)

轨迹帧沿用结构导出的格式约束。普通会话内嵌全部帧，JSON 载荷上限为 128 MiB。1.3 支持用相对路径链接大型 XTC，保存拓扑、首帧、活动帧 ID 和源文件 SHA-256，重开后按需读取并恢复模拟步号。 [会话规格](session-format.md)

11g 已支持展开的 TOP 系统或单分子自包含 ITP 配套 GRO 快照。按 `[ molecules ]` 展开模板，按 GRO 行序校验原子数、原子和残基名称，并接受 GRO 定宽导致的名称截断。每个分子实例使用独立的无名链，保留 GRO 的源编号和拓扑中的局部残基编号。连接读取 `[ bonds ]` 中用于成键的函数、类型 1 的 `[ constraints ]` 和 SETTLE 的两条 O–H 键。化学键级保留为未知，显式空键表随会话保存。坐标和晶胞从 nm 转为 Å，时间沿用 GRO 的 ps。可继续绑定 11f 的五种轨迹。宏展开使用 `gmx grompp -pp`。力场参数、虚拟位点重算和跨分子相互作用属于文本拓扑适配的后续范围。 [GROMACS 2026.4 拓扑](https://manual.gromacs.org/2026.4/reference-manual/topologies/topology-file-formats.html) · [桌面用法](../../user-guide/desktop-commands.md#导入-gromacs-拓扑和坐标)

11g 的 AMBER 和 CHARMM 配套导入已交付。带 `%FLAG` 的标准 AMBER PRMTOP/PARM7 配套读取 ASCII INPCRD、RST7、RESTRT，按拓扑原子行序绑定 Å 坐标，保留可用的 ps 时间及三斜盒。基础残基编号来自拓扑行序，使用无名链。CHARMM PSF 支持以空白分列的原子与键表，PSF segment 作为链名，可配 PDB/ENT 或未压缩 DCD，DCD 建立文件索引后按帧读取。拓扑键标为显式来源，键级未知，部分电荷以电子电荷单位保存。力场能量项、CHAMBER 和 NetCDF restart 有待独立适配。 [桌面用法](../../user-guide/desktop-commands.md#导入-amber-或-charmm-拓扑和坐标) · [会话格式](session-format.md)

11g 已交付 Rust 原生 TPR 读取，支持 GROMACS 2025.2 样本使用的文件版本 137、拓扑 generation 28，以及混合精度和双精度。`.tpr` 与 `.tpr.gz` 按分子块展开原子顺序，保留残基身份、A 状态原子类型和部分电荷、显式连接与起始坐标。连接使用 GROMACS 的成键标记及 SETTLE 的两条 O–H 键，键级保留为未知。坐标与三维周期晶胞从 nm 换算为 Å。速度、力和模拟参数不进入结构记录。支持绑定 11f 轨迹，拓扑和帧可通过 1.13 会话保存。混合和双精度水盒、三斜晶胞的约束样本，以及 1CRN 的扩展拓扑均与同版 `gmx dump` 对照。其他 TPR 文件版本返回版本诊断。 [GROMACS 2025.2 TPX 源码](https://github.com/gromacs/gromacs/blob/v2025.2/src/gromacs/fileio/tpxio.cpp) · [复现样本](../../../crates/axmol-io/tests/fixtures/tpr/README.md) · [会话格式](session-format.md)

11h 已交付 FASTA 独立序列视图。原生 Rust 读取 `.fa`、`.fasta` 及 gzip 文件，保留多条记录的顺序、定义行和字符大小写。桌面复用后台打开与追加、拖放和可调高度的序列栏。参考序列可与结构同时浏览，生命周期为本次桌面运行。 [桌面用法](../../user-guide/desktop-commands.md#导入-fasta)

11h 已交付 SMILES。可从文件、拖放或控制台导入分子图，浏览多条记录和导出二维 PNG。Rust 解析保留键级、芳香性、同位素、形式电荷、显式氢数、原子映射和立体标记。二维布局的位置只用于绘图。 [桌面用法](../../user-guide/desktop-commands.md#导入-smiles)

11h 已交付 InChI。识别 `.inchi` 和 `.inchi.gz`，复用 SMILES 的二维绘图、混合记录浏览及 PNG 导出。IUPAC 1.07.5 在构建时静态链接，支持普通分子标识的连接关系、键级、电荷、同位素以及四面体和双键立体标记。 [桌面用法](../../user-guide/desktop-commands.md#导入-inchi)

11h 已交付 CML。支持 `.cml`、`.cml.gz`、文本粘贴和多记录切换。RDKit 2026.09.3 的元素式样本和 Open Babel 3.1.0 的紧凑数组样本用于核对显式键、源原子 ID、形式电荷、同位素及源坐标。完整三维坐标优先，二维坐标在 XY 平面显示。1.14 会话支持离线重开。 [桌面用法](../../user-guide/desktop-commands.md#导入-cml) · [样本](../../../crates/axmol-io/tests/fixtures/cml/README.md)

11h 已交付 Maestro 完整 CT 结构导入。支持 `.mae`、`.mae.gz`、`.maegz`、文本粘贴和多记录切换。RDKit 2026.09.3 写出的配体、单原子和 1CRN 样本用于核对三维 Å 坐标、显式键和残基身份。1.15 会话内嵌已导入的数据，支持离线恢复。旧版部分 CT 需要先转为完整连接表。 [桌面用法](../../user-guide/desktop-commands.md#导入-maestro) · [样本](../../../crates/axmol-io/tests/fixtures/maestro/README.md)

Python 或第三方工具可以用于生成固定回归样本和比较解析输出。优先用 Open Babel/RDKit 核对配体，Gemmi/Biotite 核对结构，GROMACS 或 MDAnalysis/MDTraj 核对轨迹。正式接入某个库前确认字段保留、许可证和分发成本。适配器统一输出 AXMol 类型。

<a id="structure-and-session-save"></a>

#### 第 9 项与 11i 项补充：结构写出与会话保存

桌面能在已加载文件内切换 record 和 frame。`export_structure` 将当前记录、帧索引和可选原子掩码传给 `axmol-io`。`save` 与 `png` 导出 PNG。`save_session` 和 `open_session` 支持自包含的 `.axmol` 1.0 至 1.2 会话及链接 XTC 的 1.3 会话。 [结构命令](../../../crates/axmol-app/src/bin/axmol-desktop-app/tasks/export_structure.rs) · [会话规格](session-format.md)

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

11i-1 至 11i-4 已交付。桌面 `save PATH` 按扩展名分派标准结构文本、PNG 与压缩 `.axmol` 会话；结构只有显式 `.gz` 才压缩。需要选区或指定帧时使用 `export_structure [--selected] [--frame N | --all-frames] <path>`，文件路径有空格时可用双引号包住。帧号从 1 开始，省略时取活动帧。后缀为 `.pdb`、`.ent`、`.cif`、`.mmcif`、`.mol2`、`.mol` 或 `.sdf`，均可再加 `.gz`。全部帧来自活动记录，使用同一原子顺序和选区。缺少选中原子的坐标或晶胞逐帧变化时返回错误。纯文本和 gzip 压缩前的内容共用 128 MiB 限制。

- PDB 写出来源为 ATOM/HETATM 的原子。坐标保留 3 位小数，占有率和 B-factor 保留 2 位，晶胞长度保留 3 位、角度保留 2 位。保留可表达的 author 身份、altloc、插入码、形式电荷、PDB 来源的 TER 和无键级共价连接。多帧使用从 1 开始的 MODEL 序号，全文件连续分配 ATOM/HETATM/TER 的五列编号，CONECT 引用第一帧的编号。编号、坐标、链冲突或所选显式连接无法表达时返回错误。晶胞只写长度和角度，二级结构、对称性和其他存档注释不在首批字段中。
- mmCIF 写出来源为 ATOM/HETATM 的原子，保留原始 mmCIF 的 author 与 label 原子和残基名称、链与编号，以及插入码、altloc、占有率、B-factor 和形式电荷。PDB 来源的 label 链和序号由拓扑键生成。重编 `_atom_site.id` 和从 1 开始的 `_atom_site.pdbx_PDB_model_num`。写出 `_cell` 的长度与角度及可按 label 身份解析的 `_struct_conn` 显式键。二级结构、原始连接分类细节、对称性和其他存档类别不在本版范围内。
- MOL2 写出使用已导入的 Tripos 原子与键类型，保留子结构编号、名称以及可用的部分电荷。每帧写为一条可独立读取的记录，多帧时在名称追加 `[frame N]`。导入的 MOL2 块仍各为独立记录。对接分数、UNITY 和其他扩展记录不在首批字段中。
- SDF/MOL 写出沿用源 CTAB 版本、手性标志和原子顺序，保留单键、双键、三键和芳香键的端点方向及支持的原子与键立体标记，显式零键仍为空键表。V2000 原子和键各最多 999 个，Å 坐标使用四位小数，电荷和同位素使用 `M  CHG`、`M  ISO`。V3000 保留源原子编号，Å 坐标按可往返的浮点精度写出，使用 `CHG`、`MASS`、`CFG`，长原子行按 CTAB 规则续写。导入时报告的未支持 CTAB 特征、坐标溢出或选区切断显式立体标记的相邻连接会导致导出失败，已有目标文件保留。
- MOL 写一个分子记录。SDF 逐记录写出由导入器保留的数据项，维持字段顺序、重复名称、多行和空值。桌面 `export_structure --all-records ligands.sdf.gz` 按源文件顺序导出每个独立分子及其数据项。此模式要求 SDF 目标，与帧和选区选项互斥。原始头部注释、数据项头中的附加信息和原子映射超出本版字段范围。

独立 Rust I/O 已补充 FASTA 写出、结构链序列、自建拓扑写出、SMILES／InChI 互转和二维 MOL/SDF。PDB、mmCIF 与 BinaryCIF 可读取并展开源文件声明的生物组装。结构写出另支持 XYZ、PQR 和 PDBQT，TRR 与 DCD 提供按帧写出。具体数据范围和入口见 [Rust I/O 用法](../../../crates/README.md#在其他-rust-项目中使用-io)。

Vina 输入由 `axmol_io::vina::Meeko` 准备。单个三维 SDF／MOL2 配体和单模型 PDB 刚性受体分别调用 Meeko，保留生成的 PDBQT 并在写出前检查结构。 [Rust 调用示例](../../../crates/README.md#为-autodock-vina-准备-pdbqt)

第 9 项已接入活动记录的距离、夹角、二面角、命名测量与基础撤销。`measure` 和桌面点选共用命名测量状态，切帧按原坐标重新计算。全局表示、局部掩码和测量增删替换共用撤销历史，最多保留 32 次编辑和 32 MiB 掩码数据。切换记录或重新打开会话会开启一段新历史。 [测量与会话字段](session-format.md)

## 2. M0 的具体任务

1. 在根目录建立 virtual workspace，成员源码位于 `crates/axmol-*`，再建立工具链锁。按同一个 egui 发布系列选择 egui/eframe/wgpu/winit，使用 `cargo tree -d` 检查重复依赖，并确认跨 API 传递的是兼容的 wgpu 类型。
2. eframe wgpu 宿主展示一个离屏分子视口，独立 color/depth pass，接入 egui 面板。先验证两个遮挡球，再用真实小分子。

M0 曾用双球原型验证 color/depth pass。桌面 GPU 视口绘制分子，窗口截图记录含 egui 控件的显示帧。

分子 PNG 改用透明目标。桌面在有色底上显示分子图层，导出时合成同一图层及场景标签。二维图和 CPU 回退使用相同的导出入口，指定尺寸和无窗口 PNG 按 RGBA 保存。验收检查背景 alpha 为 0、实体前景为 255，并检查半透明表面和抗锯齿边缘。整窗截图记录应用界面。

3. 桌面 OrbitCamera 已支持透视和正交投影。两种投影共享视口坐标变换、裁剪与拾取，正交模式可保存到会话 1.4。左键拖动旋转，中键拖动平移，右键拖动缩放。相机在手势结束时回显最终值。
   `zoom` 和 `orient` 默认适配所有可见对象，也接受 `active`、`sele`、对象或组的名称及 `#ID`。`orient` 按当前帧目标原子坐标的未加权主轴调整朝向。桌面菜单的 Fit Scene 等同于 `zoom all`。
4. 桌面 `Command::Load`、`Command::Select`、`Command::Color` 已接入控制台、GUI 和相应的启动入口。M5 的 API1-CMD 增加无窗口执行，会话与桌面共用导入、结构注册、选择语法解析和调色板。
5. PDB adapter 已覆盖作者编号、插入码、altloc、occupancy、B-factor、CRYST1、CONECT、TER 与按身份匹配的多 model。基础 mmCIF adapter 已覆盖 `_atom_site`、`_cell`、`_struct_conn` 和同一身份的多 model 对齐。二者都保留蛋白螺旋与 β 链文件区间。固定的 RCSB 1CRN PDB/mmCIF snapshot 已验证这些当前范围；其余 mmCIF category 或第三方 parser 的适配成本尚未评估。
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

JOB1 将结构、会话、轨迹索引及分子表面的 CPU 准备接入桌面后台任务。导入串行排队，取消保留已显示的场景。表面结果按对象及当前几何参数核验后上传。脚本等待导入，PNG 等待当前表面。 [操作与取消](../../user-guide/desktop-commands.md#后台任务)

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

默认 SES 保留外部连通区域。GPU 表面属性采样已复用共享顶点标量，并为有限范围属性增加空间候选索引。数值对照及首次着色 Release 基准见 [表面属性着色研究](property-color-research.md#外部表面与属性采样加速2026-12-08)。

对象和选区按最后一次颜色操作更新重叠区域。多种局部 Surface 渐变可同时显示，表面绘制复用几何和属性采样基础设施。 [桌面着色命令](../../user-guide/desktop-commands.md#按分子属性着色)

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

### A 菜单与轨迹删减（20261207-actions-trajectory-delete）

在 M0 命令和 M2 多对象范围内补齐 `remove` 原子选择、`delete` 对象或选区定义、`delete selections` 和 `delete all`。对象与组 A 菜单提供删水、删氢与删除对象；选区行分别提供删除原子和删除定义；全局入口提供删除全部选区与全部对象。所有入口回显可重放命令。

外部轨迹删除采用固定原子索引投影，保留原始轨迹文件及按需解码；重复删除组合映射。普通结构导出和内嵌会话使用删减后的坐标；关联 XTC 会话需保存并验证原始绑定种子与投影。先准备所有目标再提交，历史按既有内存预算保存，科学回归核查全帧坐标、晶胞、时间、键、选区和显示属性。

已交付：类型化命令和 A 菜单、五种索引格式的全帧投影、1.25 外链来源恢复与历史交换。355 项工作区测试、74 项纯领域应用测试、egui 菜单点击和 Apple M4 Metal 的删减后播放／同帧 PNG 对照通过。实际单／多来源会话 Schema 校验通过。PDBQT 部分删除及 32 MiB 以上的撤销保留为当前限制。 [使用方法](../../user-guide/desktop-commands.md#编辑结构) · [交付记录](../../project-implementation-tracker/changes/2026/12.md#2026-12-07-a-菜单删除与轨迹原子映射)

### 公共颜色输入（20261207-color-input）

在既有 M0 命令与对象树菜单范围内，抽取公共颜色编辑组件，接入对象／组／全部／当前与命名选区的 C 菜单、视口背景、表面和标签文字／底色／引线。HEX 和 0–255 RGB 使用 sRGB，转换为已有的线性 RGB 文档颜色；背景通过显式转换兼容已有存储，原来的 0–1 RGB 命令保持兼容。窗口维护输入草稿，应用时提交类型化命令，支持回显、撤销和既有会话格式。验证入口一致性、非法输入不修改场景、多对象范围、GUI／命令重放、保存重开及默认 Metal 路径。

已交付公共 `color_input` 组件与库颜色解析，覆盖全部既有颜色入口，保留草稿应用、命令重放和旧会话存储。243 项应用默认测试、75 项无桌面测试及两项 Apple M4 Metal 原生窗口回归通过；HEX／RGB、撤销重做和会话恢复的 PNG 逐像素一致。 [操作方法](../../user-guide/desktop-commands.md#公共颜色输入与色卡) · [交付记录](../../project-implementation-tracker/changes/2026/12.md#2026-12-07-公共颜色输入)
