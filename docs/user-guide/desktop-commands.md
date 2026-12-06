# 桌面命令速查

启动后，光标默认在 AXMol 左栏底部的命令框。输入 `help` 并按 Enter 可查看命令列表，提交后可继续输入。结果显示在输入框上方的日志中，`clear` 清空日志。

在命令框按 ↑ / ↓ 可浏览本次运行提交过的命令。选中的命令可以修改，再按 Enter 执行。向下回到最新位置会恢复原先未提交的草稿。

在命令框输入 `sho` 后按 Tab，可补全为 `show`。接着输入 `car` 再按 Tab，可补全为 `show cartoon`。有多个匹配时，命令框上方显示候选，继续按 Tab 可逐个切换，按 Enter 执行。输入框、日志里的命令回显和帮助示例按语法着色，常见警告和错误使用对应的日志颜色。

## 桌面菜单

macOS 在屏幕顶部显示 AXMol 菜单，Windows 在 AXMol 窗口顶部显示菜单。

| 菜单 | 常用操作 |
| --- | --- |
| **File** | 打开结构、会话或地图，添加结构，绑定轨迹，保存会话和视口 PNG。**Show Import Panel** 打开文本导入。 |
| **Selection** | 全选或反选活动结构的原子，或清除场景当前选区。 |
| **View** | 切换透视和正交投影，适配场景大小，开关序列条、右侧 Objects 树、Scene 面板和 Appearance 浮窗。 |
| **Representation** | 开关 Cartoon、Sticks、Surface 等表示，按链、元素或标量着色，打开表示参数面板。 |
| **Measurements** | 打开测量面板，在视口中拾取原子并查看结果。 |

左栏专用于日志和命令。通过 **View → Show Scene Panel** 可查看活动结构、原子与键数、二级结构来源、记录和轨迹帧。场景、表示参数、测量和导入面板按需显示，每次打开一个。Appearance 浮窗可与这些面板同时打开。点击标题栏的 × 可关闭对应窗口。原生菜单不可用时，窗口顶部的 **Panels** 菜单提供面板入口。

在分子视口内按住左键拖动可旋转，按住右键拖动可整体平移，滚轮可缩放。左键单击拾取原子或残基，右键单击清除临时测量或取消正在进行的测量拾取。拖动离开视口或经过浮窗时暂停，移回视口后从当前位置继续。左栏的滚动用于查看日志。

## 鼠标操作与命令回显

在左栏日志中选中一整行 `> 命令`，复制到命令框并按 Enter 即可执行。拖动旋转或平移、滚轮缩放、调整滑块和拖动面板边缘时，界面实时更新，手势结束后只记录最终值。悬停、展开菜单以浏览选项和滚动阅读日志等属于界面导航。

| 鼠标操作 | 日志命令示例 |
| --- | --- |
| 左键拖动旋转结构 | `orientation RX RY RZ UX UY UZ BX BY BZ`，日志会填入相机朝向的 9 个实际数值。 |
| 右键拖动平移场景 | `pan 48 -34` 表示相对视口中心向右 48、向上 34 个物理像素。`pan 0 0` 恢复居中。 |
| 缩放或适配视口 | `zoom 1.25`、`scene fit` |
| 点选原子或残基、点空白清除 | `sele toggle 2 15`、`unselect` |
| 在序列条拖选 | `sequence select 8-14`、`sequence add 8-14` |
| 选择测量类型、开始测量、拾取测量点 | `measure kind distance`、`measure pick bond distance`、`measure point 15` |
| 调整面板 | `panel representation`、`console width 320`、`scene panel width 280`、`sequence height 100`。尺寸单位为逻辑点。 |
| 切换记录和轨迹帧、播放或暂停 | `record 2`、`frame 10`、`play 24`、`pause 10`。鼠标暂停时记录当时显示的帧。 |
| 打开、追加或保存 | `open "structure.pdb"`、`append "ligand.sdf"`、`save "view.png"` |

重放选区和测量时沿用相同的结构、记录、帧及操作前的选区或测量状态。`sele toggle` 的第一个参数是 `scene list` 中的节点 ID，第二个参数是该记录中从 0 开始的原子索引。`measure point` 使用活动记录从 0 开始的原子索引。`sequence` 使用从 1 开始的序列位置。

## 相机取景

`zoom [目标]` 居中并适配视口，保留当前朝向。`orient [目标]` 同时按目标原子坐标的主轴调整朝向。两条命令省略目标时均使用 `all`。在命令后输入空格，再按 Tab 可补全目标。`zoom 1.25` 等数值形式可重放滚轮缩放。

| 取景范围 | 命令示例 |
| --- | --- |
| 所有可见对象 | `zoom all`、`orient all` |
| 活动对象 | `zoom active`、`orient active` |
| 当前选区 | `zoom sele`、`orient sele` |
| 指定对象或组 | `zoom 1tii.pdb`、`orient "My complex"` |
| 通过节点 ID 指定 | `zoom #2`、`orient #2`，ID 由 `scene list` 列出。 |

取景使用各对象当前帧中可见且有坐标的原子。对象名和组名按 `scene list` 的拼写匹配，重名时可使用 `#ID`。名称与内置目标重合时可加双引号，例如 `orient "all"`。目标只有一个坐标位置时，`orient` 保留当前朝向。

## 右侧对象树与 `scene` 命令

**Objects** 位于 3D 视口右侧。点击对象名称切换活动对象，点击组名称或 `+`、`-` 展开和折叠。拖到组名可移入该组，拖到行间可排序。每行直接显示 **A**（重命名、移动、解散组）、**S**（显示对象、组或表示）、**H**（隐藏对象、组或表示）、**L**（标签内容与样式）和 **C**（配色）。窄窗口会自动收起右栏，为视口留出空间。

桌面命令框和启动参数 `--run` 使用同一套命令。输入 `help scene` 查看完整用法。`scene list` 同时列出组和对象的节点 ID、层级、有效显隐状态及活动对象。每个载入的来源对应一个对象节点，切换来源内的 record 或 frame 时节点 ID 保持不变。旧命令 `objects` 和 `object` 继续使用 Document 对象 ID。

| 操作 | 命令 |
| --- | --- |
| 开关右栏、展开或折叠 | `scene panel show`、`scene panel hide`、`scene expand 3`、`scene collapse 3` |
| 调整右栏宽度 | `scene panel width 300`，单位为逻辑点，范围为 184–420，实际宽度受窗口大小限制。 |
| 创建、重命名、解散组 | `scene group "My complex"`、`scene rename 3 Complex`、`scene ungroup 3` |
| 移动及排序 | `scene move 1 3` 将 1 移入组 3。`scene move 1 root` 移到根层。`scene before 2 1` 将 2 移到 1 所在层并排在它前面。 |
| 激活对象、取景 | `scene focus 2`、`scene fit` |
| 显隐对象或组 | `scene show 3`、`scene hide 3` |
| 着色 | `scene color 3 cyan`、`scene color 2 0.2 0.7 0.9`、`scene color 3 element`、`scene color 3 chain` |
| 表示 | `scene repr 3 show sticks`、`scene repr 2 hide spheres`。可用 `sticks`、`spheres`、`lines`、`cartoon`、`ribbon` 和 `putty`。 |
| 对象名称标签 | `scene label 3 show` 或 `scene label 3 hide`，可对对象或组使用。组操作应用到现有后代对象。 |
| 分子标签内容 | `scene label 3 by residues`、`scene label 3 by chains`、`scene label 3 by b-factor` |
| 清除对象标签 | `scene label 3 clear`，清除名称及分子标签，保留字体、文字色和引线设定。 |
| 标签字体、字号和文字颜色 | `scene label 3 style font mono`、`scene label 3 style size 18`、`scene label 3 style color yellow` |
| 标签引线与偏移 | `scene label 3 style line show`、`scene label 3 style line-color 0.5 0.7 1`、`scene label 3 style line-width 2`、`scene label 3 style offset 20 -12` |
| 重置标签样式 | `scene label 3 style reset` |
| 撤销树或批量样式修改 | `scene undo` |

对象或组的 **L** 提供 **Residues**、**Chains** 和 **Atom properties**。残基标签含残基名与编号，例如 `GLY-10A`，每个残基一个标签。链标签每条链显示一次。原子属性可显示原子名、元素、残基名、单字母残基码、残基编号、链 ID、B-factor、占有率、范德华半径、源原子 ID、当前记录中从 1 开始的原子序号。属性缺失时跳过该标签。对象分子标签在整个视口最多显示 256 个。组设置应用到当前所有后代对象。

对象行的 **L** 也可选无衬线或等宽字体，设置字号、文字色、引线开关、引线色、线宽和 X/Y 偏移。偏移单位为视口逻辑点，正值向右、向下。开启引线时默认留出 12 点间距，X/Y 偏移在此基础上应用。`(sele)` 行提供同一套标签内容，按当前选区的可见原子生成，每个标签使用其所属对象的样式。输入 `help scene label` 查看全部字段与示例。

隐藏组会同时从绘制与拾取中移除组内对象，重新显示组时沿用各子节点原有的显隐设置。组配色和表示操作应用到组内现有的所有层级对象，颜色和表示随对象跨记录保留。`scene repr` 的作用单位是整个对象，同类表示的原子掩码会被清除。单个选区仍可通过 `show`、`hide`、`color` 操作。Surface 和测量使用活动对象，可先 `scene focus ID`，再执行 `show surface` 或测量命令。

从仓库根目录运行下面的示例。新场景中两个来源的 ID 是 1、2，随后创建的组是 3。

```sh
cargo run --locked -p axmol-app -- \
  --open crates/axmol-io/tests/fixtures/rcsb/1crn.pdb \
  --run 'append crates/axmol-io/tests/fixtures/rcsb/1crn.cif' \
  --run 'scene group Comparison' \
  --run 'scene move 1 3' \
  --run 'scene move 2 3' \
  --run 'scene color 3 cyan' \
  --run 'scene hide 2' \
  --run 'scene list' \
  --run 'save_session comparison.axmol'
```

组关系、顺序、节点 ID、显隐、配色、表示和对象名称标签保存在 `.axmol` 会话。用 `open_session comparison.axmol` 或下次启动时用 `--open comparison.axmol` 恢复。 [会话格式](../benchmark-grounded-method-research/rust-molecular-viewer/session-format.md)

## 视口点选与 `(sele)`

左键点击 3D 结构会把命中的残基加入当前选区，再点击已完整选中的残基会移除它。点选可跨对象累积，点击视口背景清空选区。用 `sele mode atom` 切换至原子模式。点到键时使用距离鼠标较近的端点，点到 cartoon 时原子模式使用该残基的主链锚点。

选中原子后，右侧 **Objects** 顶部显示 **(sele)** 和原子数。点击 **(sele)** 切换黄色轮廓。**A** 清空选区或切换拾取模式，**S** 与 **H** 调整选中原子的表示，**L** 管理选区标签，**C** 给选区配色。Cartoon、ribbon 和 putty 的显示范围按残基展开。选区标签最多同时显示 256 个。

默认以黄色描边标记可见选区，保留原子和表示的配色。轮廓随相机和遮挡更新，并进入 PNG 导出。Cartoon、ribbon 和 putty 按残基描边，线框按键描边，任一可见端点选中即可标记该键。隐藏的表示仍可保留选区成员。

| 操作 | 命令 |
| --- | --- |
| 用表达式设置整场景选区 | `select sele, chain A and resi 10-20` |
| 从当前选区保留一部分 | `select sele, sele and name CA` |
| 查看数量、清空选区 | `sele count`、`unselect` |
| 切换拾取粒度 | `sele mode atom`、`sele mode residue` |
| 显示、隐藏选区的表示 | `show sticks, sele`、`hide spheres, sele` |
| 给选区配色 | `color magenta, sele`、`color by chain, sele`、`color 0.2 0.7 0.9, sele` |
| 显隐轮廓与原子名称 | `sele highlight show`、`sele highlight hide`、`sele label show`、`sele label hide` |
| 选区标签内容 | `sele label by residues`、`sele label by chains`、`sele label by occupancy`、`sele label clear` |
| 开始或取消测量拾取 | `measure pick bond distance`、`measure cancel` |

`select EXPR` 和 `create NAME, EXPR` 按活动对象执行。带有 `sele,` 的选择命令会在每个对象的当前记录中求值，`within` 和 `around` 的距离范围也在各对象内计算。坐标帧切换和会话重开按原子身份恢复成员。高亮、原子标签和拾取模式使用当前窗口的设置。

`scene undo` 撤销最近一次选区配色或表示修改。表面仍通过活动对象的 `show surface, sele` 或 `hide surface, sele` 调整，并使用 `undo`。测量拾取只使用活动对象上的原子。

在控制台输入 `help select` 查看命令速查。以下命令也可逐条通过启动参数 `--run` 执行。

```text
select sele, chain A and resi 10-20
show sticks, sele
color magenta, sele
sele highlight show
```

## 视口上方的序列条

序列条默认显示。左侧下拉框可切换活动对象，也可在右侧 **Objects** 中点击对象名。每条链占一行，序列紧接在链名右侧。蛋白质和核酸使用等宽单字母格，非水配体和离子显示残基名。链首及第 10、20、30 等位置显示原文件的残基编号。悬停任意残基可查看完整编号、插入码、链名和命令使用的序列位置。拖动序列区下沿可调节高度，长链和超出可见范围的链可横向或纵向滚动。横向滚动时链名固定在左侧。

| 操作 | 鼠标 | 命令 |
| --- | --- | --- |
| 替换选区 | 单击残基，或按住左键拖过一段 | `sequence select 8-14 19` |
| 追加到选区 | Shift + 单击，从锚点选到目标。按住 Shift、Ctrl 或 ⌘ 拖动可追加一段 | `sequence add 25-30` |
| 切换选中状态 | Ctrl 或 ⌘ + 单击残基 | `sequence toggle 19 25-26` |
| 显示或隐藏 | **View → Sequence**。没有原生菜单时用 **Panels → Sequence** | `sequence show`、`sequence hide` |

命令位置从 1 开始，按活动对象当前记录中的序列格连续编号，范围包含两端。每格选择整个残基。追加和切换保留其他对象的选区，替换会更新整个场景的 `(sele)`。序列条、视口黄色轮廓与右栏原子数同步。使用 `help sequence` 查看命令用法，也可以用 Tab 补全。

## 视口光照与背景

从 **View → Appearance** 打开实时调节浮窗。没有原生菜单时，入口是 **Panels → Appearance**。浮窗可移动，可与场景设置同时打开。选择预设、拖动光照滑块或调整背景色时，视口即时更新。控制台和启动参数 `--run` 可调同一组设置，已打开的浮窗会同步显示当前值。

新窗口默认使用 **soft** 柔光，提高环境光并关闭镜面高光，保留 cartoon 螺旋和 β 折叠的表面明暗。

| 操作 | 命令 |
| --- | --- |
| 打开或关闭调节窗口 | `appearance window show`、`appearance window hide` |
| 切换光照 | `lighting soft` 使用柔光，`lighting classic` 恢复原有高光，`lighting flat` 使用均匀的环境光。 |
| 查询当前光照 | `lighting` |
| 微调光照 | `set ambient 0.65`、`set direct 0.35`、`set reflect 0.45`、`set specular 0.15`、`set shininess 32`。镜面强度由 `specular` 调整，光斑集中程度由 `shininess` 调整。 |
| 设置背景 | `background slate`、`background white`、`background #203040`、`background 0.12 0.18 0.24`。RGB 三个数值的范围为 0–1。 |
| 查询当前背景 | `background` |

光照与背景设置应用于场景，随视口 PNG 和 `.axmol` 会话保存。输入 `help appearance` 可查看速查，按 Tab 可补全窗口开关及光照和背景参数。导出干净的视口 PNG 前可以用 `appearance window hide` 关闭覆盖在结构上的浮窗。

## 从结构到 PNG

也可把文件拖入 AXMol 窗口，效果与 **Open** 相同。一次拖入多个结构时，第一个成功打开的文件替换当前结构，后续结构添加到同一场景。载入结果和错误会显示在左栏日志。

从仓库根目录启动 AXMol，并打开仓库内的 1CRN 样本。

```sh
cargo run --locked -p axmol-app -- --open crates/axmol-io/tests/fixtures/rcsb/1crn.pdb
```

GPU 视口打开新结构时，有可绘制主链的蛋白和核酸默认显示为 cartoon。小分子、缺少可绘制主链的结构和 CPU 视口默认显示为 spheres。同一记录内切帧沿用当前表示，会话恢复使用保存的显示状态。

以下命令只显示 A 链的 cartoon，然后保存视口。

```text
hide everything
show cartoon, chain A
save crambin.png
```

也可以给启动命令传多个 `--run`，每次传一条完整的控制台命令。`--screenshot` 保存含侧栏的整窗并在截图完成后退出。`save` 输出的视口和整窗截图都按当时的实际显示尺寸保存。

```sh
cargo run --locked -p axmol-app -- \
  --open crates/axmol-io/tests/fixtures/rcsb/1crn.pdb \
  --run 'hide everything' \
  --run 'show cartoon, chain A' \
  --run 'save crambin.png' \
  --screenshot axmol-window.png
```

## 常用控制台命令

`open` 和 `append` 支持带空格的双引号路径，例如 `open "my structures/1crn.pdb"`。`save` 与 `png` 使用不带空格的文件名。相对路径以启动 AXMol 时的工作目录为基准。

| 操作 | 命令 | 行为 |
| --- | --- | --- |
| 载入 | `open "model.pdb"`、`append "ligand.sdf"` | `open` 替换当前结构场景，`append` 添加结构。 |
| 对象与帧 | `objects`、`object 1`、`record 2`、`frame 2` | `objects` 列出对象 ID，`object` 切换活动对象。记录和帧序号从 1 起计。 |
| 选择与保存 | `select chain A and name CA`、`create trace, chain A and name CA`、`select trace` | 选择 Cα、保存命名选区并重新调用。`unselect` 清空整场景的当前选区。 |
| 着色 | `color by chain`、`color by element` | 按链或元素着色，也可简写为 `color chain` 或 `color element`。 |
| 表示与颜色 | `show sticks, ligand`、`hide everything`、`color cyan` | 可给表示指定表达式。`color cyan` 应用于当前选区，空选区时应用到整个活动结构。 |
| 测量 | `dist 0 1`、`measure bend angle 0 1 2`、`measure list` | 使用活动记录的原子索引，从 0 起计。距离以 Å 显示，角度以度显示。 |
| 轨迹 | `attach_xtc "trajectory.xtc"`、`play 12`、`pause` | 先加载与轨迹源原子顺序一致的 GRO 或 PDB。 [其他轨迹与支持范围](../benchmark-grounded-method-research/rust-molecular-viewer/implementation-plan.md#file-format-expansion) |
| 结构与会话 | `export_structure model.pdb`、`save_session "work.axmol"`、`open_session "work.axmol"` | 分别写出活动结构、保存工作状态、恢复会话。 [会话格式与限制](../benchmark-grounded-method-research/rust-molecular-viewer/session-format.md) |
| 投影、视角与 PNG | `projection orthographic`、`projection perspective`、`view top`、`save molecule.png` | 切换投影或视角，并保存当前分子视口。 |

`open "molecule.xyz"` 可加载普通 XYZ，多个数据块用 `record N` 切换。`show lines` 显示键级和端点颜色，点击线框中的键可在日志查看键级、来源和端点。

载入结构时，有 cartoon 的聚合物默认显示 cartoon，小分子和配体默认显示 sticks，水在氧原子位置显示一个半径 0.20 Å 的红点。使用 `hide water_dots` 或 `show water_dots` 可切换水点，也可在 **Representation → Water Dots** 操作。

使用 GPU 视口时，`show surface` 后点击可见表面，日志显示三角形或采样点编号、命中位置（Å）和关联原子。图元编号仅在当前网格或点集内有效。

新视图中的 `show surface` 默认显示溶剂排除表面（SES，探针半径 1.4 Å）。每条链有统一的底色，多链用不同底色区分。混有水和其他原子的结构默认排除水。用 `show surface, all` 可把水计入表面，也可先执行 `hide surface`，再用 `show surface, water` 单独显示水。

用 `surface_mode vdw` 可查看范德华表面。实体和线框表面在相邻原子颜色之间平滑过渡。用 `color by element` 可显式按元素着色，或用 `color cyan` 指定单色。手动着色跨帧保留，并可保存到 `.axmol` 会话。

## 按帧计算蛋白二级结构

场景面板的 **Secondary structure** 默认设为 **Auto**。有二级结构注释的记录使用文件注释。蛋白记录缺少注释时，AXMol 使用内置 Rust DSSP 在后台计算活动帧，切帧时自动更新。可用 `dssp on` 强制计算，`dssp file` 仅使用文件注释，或 `dssp auto` 恢复自动模式。

`dssp list` 显示残基的 DSSP 原码。`coil` 是有效的空白状态，`missing backbone` 表示缺少计算所需的主链原子 N、Cα、C 或 O。

内置计算无需安装 `mkdssp` 或设置 `AXMOL_MKDSSP`。计算失败时，日志显示诊断，cartoon 使用可用的文件注释或主链轨迹。

脚本会等活动帧计算完成。用 `--run 'dssp list'` 或 `--run 'save molecule.png'` 可查看赋值或导出当前 cartoon。手动选择的模式随当前载入源生效，打开结构或会话时采用自动模式。

## 常用启动参数

在 `cargo run --locked -p axmol-app --` 后传给桌面程序。

| 参数 | 行为 |
| --- | --- |
| `--open PATH` | 启动时载入结构、会话或地图。 |
| `--run COMMAND` | 启动后执行一条控制台命令，可重复传入。 |
| `--screenshot PATH` | 保存包含侧栏的整窗画面。 |
| `--capture-foreground` | 截图时允许激活 AXMol 窗口，适用于窗口被遮挡时。 |
| `--cpu-viewport` | 强制用 CPU 分子视口，便于排查渲染问题。 |
| `--selftest` | 运行桌面数值自检并退出。 |
