# 桌面命令速查

启动后，光标默认在 AXMol 左栏底部的命令框。输入 `help` 并按 Enter 可查看命令列表，提交后可继续输入。结果显示在输入框上方的日志中，`clear` 清空日志。

用 `help COMMAND` 查看命令参数和示例，例如 `help label`、`help show`、`help select` 或 `help save`。也可以输入 `label --help` 或 `save --help`。命令框的 Tab 会补全命令名称、帮助主题、选择谓词和已支持补全的参数值。带 `ax` 前缀的脚本命令通过 `ax help COMMAND` 查询。

在命令框按 ↑ / ↓ 可浏览本次运行提交过的命令。选中的命令可以修改，再按 Enter 执行。向下回到最新位置会恢复原先未提交的草稿。

在命令框输入 `sho` 后按 Tab，可补全为 `show`。接着输入 `car` 再按 Tab，可补全为 `show cartoon`。有多个匹配时，命令框上方显示候选，继续按 Tab 可逐个切换，按 Enter 执行。输入框、命令回显和帮助中的用法与示例共用配色，分别标出命令与选择词、数字与 `#ID`、选项与带引号的参数。常见警告和错误使用对应的日志颜色。右键点示例可用 **Copy Line** 复制原文。

## 初始化

只想恢复分子外观时，输入 `reinitialize style`。它保留结构、坐标、相机和全局灯光。分项重置支持 `undo` 和 `redo`，受场景撤销内存预算限制。

| 桌面命令 | 范围 |
| --- | --- |
| `reinitialize style, #2` | 恢复对象 2 的表示、配色、材质、透明度和局部光照 |
| `reinitialize colors, sele` | 仅恢复当前选区的元素配色，移除命中原子的属性着色 |
| `reinitialize representations, protein` | 恢复指定对象或命名选区的默认表示和原子可见性 |
| `reinitialize settings` | 保留结构和选区，恢复显示、光照、相机、标签样式、播放、导出和面板设置 |
| `reinitialize lighting` | 恢复灯光、局部光照和视口抗锯齿、环境光遮蔽及接触阴影 |
| `reinitialize camera` | 恢复默认相机和投影，重新取景。也可用 `reset` |
| `reinitialize selections` | 清除当前选区、命名选区及选区表面 |
| `reinitialize measurements` | 清除对象和跨对象测量 |
| `reinitialize labels` | 清除标签，恢复标签样式和偏移 |
| `reinitialize animation` | 暂停播放，恢复速率和视频设置，清除相机关键帧 |
| `reinitialize ui` | 恢复面板和鼠标模式 |

`style`、`colors` 和 `representations` 省略目标时作用于全部对象。目标可用 `active`、`#ID`、对象名、组名、`sele` 或命名选区。选区保留对象级材质和透明度，主链表示按残基恢复。

**`reinitialize` 和 `reinitialize everything` 会立即清空会话和撤销历史，无法撤销。** macOS 和 Windows 的 **File → Reinitialize → Everything** 会先要求确认。命令和脚本直接执行，保留日志和后续批处理命令。

无窗口脚本使用 `reinitialize --scope style --target trace`，Python 使用 `scene.cmd.reinitialize("style", "trace")`。无窗口支持 `everything`、`settings`、`style`、`colors`、`representations`、`camera` 和 `selections`。

## 执行 AXMol 脚本

在桌面命令框执行 `ax run "path/to/crambin.axm"`，脚本操作当前视口里的对象。若启动时打开了演示结构，可先用 `remove` 清除该对象。脚本中的相对路径从脚本所在目录解析。

```text
ax help
ax help measure distance
ax load "1crn.pdb" --name crambin
ax select trace --expr "object crambin and chain A and ca"
ax count --selection trace
ax show spheres --selection trace
ax color cyan --selection trace
```

`ax select` 保存命名选区，后续 `ax` 命令可复用这个名字。视口点选的当前选区由桌面 `sele` 命令操作。`ax show`、`ax hide` 和 `ax color` 作用于各来源当前显示的记录。`ax load` 读取第一条含坐标的记录，`--replace` 可替换来自单条坐标记录来源的同名对象。 [命令参考](commands.md) · [1CRN 脚本示例](python-quickstart.md#运行-axm-脚本)

## 桌面菜单

macOS 在屏幕顶部显示 AXMol 菜单，Windows 在 AXMol 窗口顶部显示菜单。

| 菜单 | 常用操作 |
| --- | --- |
| **File** | 打开结构、会话或地图，添加结构，绑定轨迹，保存会话和视口 PNG。**Open GROMACS…** 和 **Open AMBER / CHARMM…** 配套打开拓扑和坐标。**Show Import Panel** 打开文本导入。 |
| **Edit** | 撤销、重做、剪切、复制、粘贴、全选和复制控制台日志。 |
| **Selection** | 全选或反选活动结构的原子，或清除场景当前选区。 |
| **View** | 切换透视和正交投影，适配场景大小，开关序列条、右侧 Objects 树、Scene 面板和 Appearance 浮窗。 |
| **Representation** | 开关 Cartoon、Sticks、Surface 等表示，按链、元素或标量着色，打开表示参数面板。 |
| **Measurements** | 打开测量面板，在视口中拾取原子并查看结果。 |

左栏专用于日志和命令。通过 **View → Show Scene Panel** 可查看活动结构、原子与键数、二级结构来源、记录和轨迹帧。场景、表示参数、测量和导入面板按需显示，每次打开一个。Appearance 浮窗可与这些面板同时打开。点击标题栏的 × 可关闭对应窗口。原生菜单不可用时，窗口顶部的 **Panels** 菜单提供面板入口。

右键单条日志选择 **Copy Line**，可复制整条原文。拖选后按 `⌘C` 或 `Ctrl+C` 可复制所选文字。**Edit → Copy Console Log** 复制当前保留的全部日志。以 `> ` 开头的回显可直接粘贴到命令框重放。

在文本框中，**Edit → Undo / Redo** 操作当前草稿。在视口中，或命令框没有可撤销的草稿时，按 `⌘Z` / `Ctrl+Z` 撤销活动对象及场景历史中最近的编辑，按 `⌘⇧Z` / `Ctrl+Shift+Z` 重做。Windows 和 Linux 也可用 `Ctrl+Y` 重做。结构历史覆盖坐标平移、表示、命名测量和已记录的对象树操作。控制台和脚本中的 `undo` / `redo` 沿用同一编辑顺序。`scene undo` / `scene redo` 专用于场景历史。

启动时使用 **Viewing**（浏览）。从 **View → Mouse Mode**、右下角的 **Mouse** 菜单，或命令 `mouse editing` 切换到 **Editing**。输入 `mouse` 查看当前模式，输入 `mouse viewing` 回到浏览。两个模式都支持左键拖动旋转、中键拖动平移、右键上下拖动缩放。没有中键时可用 Alt／Option＋左键拖动平移，浏览模式也支持 Ctrl＋左键平移。滚轮也可缩放。

左键单击拾取原子或残基，右键单击清除临时测量或取消正在进行的测量拾取。相机拖动离开视口或经过浮窗时暂停，移回视口后从当前位置继续。左栏的滚动用于查看日志。

## 鼠标操作与命令回显

在左栏日志中选中一整行 `> 命令`，复制到命令框并按 Enter 即可执行。拖动旋转或平移、滚轮缩放、调整滑块和拖动面板边缘时，界面实时更新，手势结束后只记录最终值。悬停、展开菜单以浏览选项和滚动阅读日志等属于界面导航。

在标签样式窗口连续拖动字号、引线宽度、偏移或颜色时，松手后生成一条可重放的 `label style` 命令。对组应用样式时，`undo` 一次恢复组内各对象拖动前的样式。

| 鼠标操作 | 日志命令示例 |
| --- | --- |
| 左键拖动旋转结构 | `orientation RX RY RZ UX UY UZ BX BY BZ`，日志会填入相机朝向的 9 个实际数值。 |
| 中键或 Alt／Option＋左键拖动平移 | `pan 48 -34` 表示相对视口中心向右 48、向上 34 个物理像素。`pan 0 0` 恢复居中。 |
| 右键拖动或滚轮缩放 | `zoom 1.25` |
| 切换鼠标模式 | `mouse editing`、`mouse viewing` |
| 编辑模式下 Ctrl＋左键拖动原子或选区 | `move #1:0 1 0 0`，松手后记录对象、原子下标和 Å 位移。 |
| 编辑模式下 Ctrl＋左键拖动标签 | `label move #1:1:0 residue 48 -24`，松手后记录单个标签的偏移。 |
| 点选原子或残基、点空白清除 | `sele toggle 2 15`、`unselect` |
| 在序列条拖选 | `sequence select 8-14`、`sequence add 8-14` |
| 选择测量类型、开始测量、拾取测量点 | `measure kind distance`、`measure pick gap distance`、`measure point #2:15` |
| 调整面板 | `panel representation`、`console width 320`、`scene panel width 280`、`sequence height 100`。尺寸单位为逻辑点。 |
| 切换记录和轨迹帧、播放或暂停 | `record 2`、`frame 10`、`play 24`、`pause 10`。鼠标暂停时记录当时显示的帧。 |
| 打开、追加或保存 | `open "structure.pdb"`、`append "ligand.sdf"`、`png "view.png"` |

重放选区和测量时沿用相同的结构、记录、帧及操作前的选区或测量状态。`sele toggle` 的第一个参数是 `scene list` 中的节点 ID，第二个参数是该记录中从 0 开始的原子索引。`measure point #2:15` 引用对象节点 2 当前记录中的原子索引 15。`sequence` 使用从 1 开始的序列位置。

## 相机取景

`zoom [目标]` 居中并适配视口，保留当前朝向。`orient [目标]` 同时按目标原子坐标的主轴调整朝向。两条命令省略目标时均使用 `all`。`center 目标` 只移动相机目标并清除平移，保留当前缩放和朝向；不带参数的 `center` 只清除平移。`center front` 等标准视角命令仍可用。在命令后输入空格，再按 Tab 可补全对象目标。`zoom 1.25` 等数值形式可重放滚轮缩放。

| 取景范围 | 命令示例 |
| --- | --- |
| 所有可见对象 | `zoom all`、`orient all` |
| 活动对象 | `zoom active`、`orient active` |
| 当前选区 | `zoom sele`、`orient sele` |
| 命名选区 | `zoom pocket`、`orient pocket`、`center pocket` |
| 指定对象或组 | `zoom 1tii.pdb`、`orient "My complex"` |
| 通过节点 ID 指定 | `zoom #2`、`orient #2`，ID 由 `scene list` 列出。 |
| 只移动相机中心 | `center #2`、`center "My complex"` |

取景使用各对象当前帧中可见且有坐标的原子。对象名和组名按 `scene list` 的拼写匹配，重名时可使用 `#ID`。名称与内置目标重合时可加双引号，例如 `orient "all"`。目标只有一个坐标位置时，`orient` 保留当前朝向。

用 `turn x, 90`、`turn y, -45` 或 `turn z, 30` 围绕当前取景中心旋转。角度单位是度，三个轴依次为相机右、上和后方，连续命令各自使用执行时的相机朝向。旋转后可用 `movie camera 15` 在视频第 15 帧记录关键帧，也可用面板的 **Record camera**。

## 蛋白结构对齐

先载入两个蛋白对象，用 `scene list` 确认对象名和编号。每个参数选择一个对象内的一条蛋白链。

```text
align #2, #1
align (object "mobile.pdb" and chain A and name CA), (object "target.pdb" and chain B and name CA), cycles=0
align #2, #1, cutoff=2.0, cycles=5, transform=0
```

AXMol 先按 BLOSUM62 对齐所选残基序列，再按原子名和元素配对有坐标的选中原子，每个残基使用一套替代构象。拟合使用双精度坐标进行最小二乘刚体叠合，要求至少三对能确定旋转的原子。默认每轮剔除拟合后距离大于 2 Å 的配对，最多 5 轮，并输出剔除前后的 RMSD 和配对数。`cycles=0` 保留全部配对。位置参数依次为 `cutoff, cycles, gap, extend`，序列缺口开启和延伸罚分默认为 −10 和 −0.5。

默认对移动对象当前显示的内嵌帧整体施加同一个变换，`undo` 和 `redo` 可重放坐标编辑。`transform=0` 仅报告拟合结果，也可用于已绑定轨迹的当前帧。拟合使用当前帧的笛卡尔坐标。全轨迹变换、序列面板对齐标注及 `super`、`cealign` 待实现。 [BLOSUM62](https://doi.org/10.1073/pnas.89.22.10915) · [四元数刚体拟合](https://doi.org/10.1364/JOSAA.4.000629)

## 右侧对象树与 `scene` 命令

**Objects** 位于 3D 视口右侧。点击对象名称切换活动对象。对象和组左侧的复选框控制整体显隐，隐藏后仍可在原位置勾选恢复。复选框的横线表示此行受上级组隐藏影响。点击 `+`、`-` 展开或折叠子项，点击组名称也可展开或折叠。拖到组名可移入该组，拖到行间可排序。窄窗口会自动收起右栏，为视口留出空间。

展开对象可看到 Cartoon、Sticks、Surface 等表示子项。点击子项名称或复选框可切换该对象的对应表示，取消勾选后子项保留。**+ Representation** 可启用列表中尚未列出的表示。每个子项右侧提供 **A/S/H/L/C**。

| 表示子项菜单 | 操作 |
| --- | --- |
| **A** | 对所属对象取景、定向、居中，或激活对象并打开 **Representation** 设置面板。 |
| **S** / **H** | 显示或隐藏当前行对应的表示。 |
| **L** | 编辑所属对象的名称标签、分子标签及样式。 |
| **C** | 给当前表示设定固定色或使用色卡。Sticks 还可以选元素、链和碳原子配色，Surface 可以按属性配色。Ribbon 和 Putty 沿用对象原子颜色，可通过对象行的 **C** 调整。 |

对象树底部固定显示鼠标模式、拖动手势、**Pick** 拾取粒度和活动对象的帧号。多帧结构可用帧号两侧的箭头切换。已绑定可播放的轨迹时，这里也有播放、暂停、FPS。导入与表面准备期间会显示进度状态和 **Cancel**。右栏收起时，任务提示移到视口底部，鼠标模式仍可通过 **View → Mouse Mode** 切换。

| 菜单 | 操作 |
| --- | --- |
| **A** | 取景、定向和居中。对象或组可重命名、移入组，选区可清除或切换拾取粒度。 |
| **S** | 显示一种表示，包括 Surface，或恢复标签、氢原子和水。 |
| **H** | 隐藏一种表示、标签、氢原子或水。**Everything** 一次隐藏目标的全部表示和标签，**Hide object** 或 **Hide group** 控制整行有效显隐。 |
| **L** | 选择标签内容或清除标签。对象或组的 **Label style…** 打开样式窗口，可调字体、文字颜色、引线和偏移。 |
| **C** | 按元素或链着色，也可选择固定颜色。**Custom color / cards…** 支持 HEX、RGB、取色器和色卡。 |

桌面命令框和启动参数 `--run` 使用同一套命令。输入 `help scene` 查看完整用法。`scene list` 同时列出组和对象的节点 ID、层级、有效显隐状态及活动对象。每个载入的来源对应一个对象节点，切换来源内的 record 或 frame 时节点 ID 保持不变。旧命令 `objects` 和 `object` 继续使用 Document 对象 ID。

| 操作 | 命令 |
| --- | --- |
| 开关右栏、展开或折叠组或表示列表 | `scene panel show`、`scene panel hide`、`scene expand 3`、`scene collapse 3` |
| 调整右栏宽度 | `scene panel width 300`，单位为逻辑点，范围为 184–420，实际宽度受窗口大小限制。 |
| 创建、重命名、解散组 | `scene group "My complex"`、`scene rename 3 Complex`、`scene ungroup 3` |
| 删除一个结构对象 | `scene delete 2`，节点 ID 来自 `scene list` |
| 移动及排序 | `scene move 1 3` 将 1 移入组 3。`scene move 1 root` 移到根层。`scene before 2 1` 将 2 移到 1 所在层并排在它前面。 |
| 激活对象、取景 | `scene focus 2`、`scene fit` |
| 只移动相机中心 | `center #2`，保留缩放和当前朝向 |
| 显隐对象或组 | `scene show 3`、`scene hide 3` |
| 显隐氢原子或水原子 | `hide hydrogens, #2`、`show water, #2`，组 ID 也可用。 |
| 着色 | `color cyan, #3`、`color 0.2 0.7 0.9, #2`、`color element, #3`、`color chain, #3` |
| 表示和标签显隐 | `show sticks, #3`、`hide surface, #2`、`hide labels, #2`、`show labels, #2` |
| 全场景显隐 | `hide lines, all`、`show labels, all`、`hide everything, all` |
| 隐藏目标的全部表示和标签 | `hide everything, #2`、`hide everything, sele`、`hide everything, pocket` |
| 撤销或重做树与批量样式修改 | `scene undo`、`scene redo` |

取景和原子类别操作可作用于组内所有当前来源。氢按元素识别，水按已识别的水残基识别。隐藏水原子也会隐藏水点。单独控制水点表示用 **S/H** 的 **Water dots**。**H → Labels** 保留该行的标签字段和样式，**S → Labels** 恢复显示，**L → Clear labels** 清除标签内容。对象和组控制名称及分子标签，`(sele)` 行控制选区标签。菜单操作回显可重放命令，批量修改可用 `scene undo` 撤销。

隐藏组会同时从绘制与拾取中移除组内对象，重新显示组时沿用各子节点原有的显隐设置。组配色和表示操作应用到组内现有的所有层级对象，颜色和表示随对象跨记录保留。整对象表示会替换相同表示的局部掩码，Surface 沿用默认排水规则。`show`、`hide`、`color` 支持 `active`、`sele`、`#ID` 和带双引号的对象或组名，例如 `show sticks, "My complex"`。如果对象名与已保存选区同名，用 `#ID` 指定对象。表面参数可以在表示面板调节活动对象，也可以用 `set` 命令指定对象。所有可见对象已开启的表面一起绘制。旧脚本中的 `scene atoms`、`scene repr`、`scene color` 可继续执行。

`help hide` 列出表示、目标和示例。`hide ribbon` 默认作用于活动对象，`hide ribbon, all` 作用于所有已载入对象。旧写法 `hide` 隐藏活动对象的原子，`hide everything` 关闭活动对象的表示。显式指定 `hide everything, TARGET` 时同时隐藏目标的表示与标签。`hide labels, pocket` 和 `hide lines, pocket` 可使用 `select pocket, EXPR`、**A → Save selection as…** 或 `sele save pocket` 保存的命名选区。命名选区的标签显隐作用于绑定到成员原子的标签，当前 `(sele)` 保持原样。全场景和命名选区显隐可用一次 `scene undo` 撤销。

从仓库根目录运行下面的示例。新场景中两个来源的 ID 是 1、2，随后创建的组是 3。

```sh
cargo run --locked -p axmol-app -- \
  --open crates/axmol-io/tests/fixtures/rcsb/1crn.pdb \
  --run 'append crates/axmol-io/tests/fixtures/rcsb/1crn.cif' \
  --run 'scene group Comparison' \
  --run 'scene move 1 3' \
  --run 'scene move 2 3' \
  --run 'color cyan, #3' \
  --run 'scene hide 2' \
  --run 'scene list' \
  --run 'save_session comparison.axmol'
```

组关系、顺序、节点 ID、显隐、配色、表示及对象的标签内容和样式保存在 `.axmol` 会话。用 `open_session comparison.axmol` 或下次启动时用 `--open comparison.axmol` 恢复。 [会话格式](../benchmark-grounded-method-research/rust-molecular-viewer/session-format.md)

### 公共颜色输入与色卡

单色编辑入口共用色卡：

| 入口 | 作用范围 |
| --- | --- |
| 对象、组、`all`、`(sele)` 或命名选区的 **C → Custom color / cards…** | 对应行的原子颜色 |
| **Appearance → Background** | 视口预览背景 |
| 表示面板的 **Surface color** | 活动对象的统一表面颜色；**Use atom colors** 恢复原子配色 |
| **L → Label style…** 中的 **Text color**、**Background color**、**Line color** | 标签文字、底色和引线 |

HEX 可输入 `#3399CC`、`#39C` 或 `0x3399CC`，编辑窗口内也接受不带前缀的十六进制。RGB 输入三个 0–255 整数。点击 **Pick color** 右边的色块打开图形取色器。**Color cards** 提供 Classic、Pastel、Dark、Elements (CPK)、全部命名颜色和 **History**。

**History** 按应用次数降序排列，次数相同时最近使用的在前。相同的 8 位 sRGB 颜色合并计数，可按 HEX 筛选。点击历史色只填入草稿，成功应用一次计一次。桌面里直接执行成功的单色命令也会计数。历史最多保留 256 种颜色，存于当前用户的本机应用数据目录，跨结构、会话和重启共用。

窗口内先编辑颜色草稿，点 **Apply color** 提交一次命令；**Cancel** 或关闭窗口放弃草稿。无效 HEX 显示错误并禁用应用。修改支持回显、撤销／重做和 `.axmol` 会话保存。命名选区着色保留当前 `(sele)`。

```text
color #3399CC, #2
color #39C, pocket
color rgb(51,153,204), sele
color rgb(51,153,204), all
set surface_color, #3399CC, #2
set label_color, rgb(51,153,204), #2
label style background #123456, #2
label style line-color rgb(102,204,153), #2
background #203040
set bg_rgb, rgb(32,48,64)
```

各入口的 HEX 与 `rgb(...)` 都使用 sRGB，转换后得到同一颜色；命名颜色也共用同一调色板。原有原子、表面和标签的 0–1 RGB 保持线性语义，背景的旧数值命令及会话数据保持原有存储约定。背景快捷按钮 **dark** 保留原来的深色背景；`background slate` 现在与其他入口的命名色 slate 一致。Rust／Python 的共享 `Color::parse` 同样支持 HEX 和 `rgb(...)`；透明度继续由表示设置控制。

## 标签

直接输入 `label residues` 给活动对象加残基标签。逗号后可指定 `sele`、命名选区、`#ID` 或对象和组名称。含空格的名称可加引号。用 `scene list` 查节点 ID。命名选区支持字段标签和清除标签，例如 `label residues, pocket`、`label clear, pocket`；标签样式沿用成员所属对象。

| 操作 | 命令 |
| --- | --- |
| 标注活动对象的残基或链 | `label residues`、`label chains` |
| 标注选区的原子名称 | `label atom-name, sele` |
| 标注指定对象或组 | `label residues, #3`、`label chains, "My complex"` |
| 显示或隐藏对象名称 | `label name`、`label name off` |
| 清除标签 | `label clear`、`label clear, sele` |
| 调整字体、字号或颜色 | `label style font mono`、`label style size 18`、`label style color yellow` |
| 设置或清除标签底色 | `label style background black`、`label style background 0.2 0.3 0.4, #2`、`label style background none` |
| 调整引线和偏移 | `label style line show`、`label style line-color yellow`、`label style line-width 2`、`label style offset 20 -12` |
| 恢复样式 | `label style reset` |

对象行的 **L** 菜单作用于该对象的整个当前记录。选区行的 **L** 菜单作用于已选原子。**Residues** 为每个可见残基绘制一个标签，例如 `GLY-10A`。**Chains** 为每条可见链绘制一个标签。原子属性取自当前帧，隐藏原子、视口外锚点和缺失属性会跳过。结构缩小时，相邻标签可能重叠。

标签底色默认透明。需要底色时，在对象行的 **L → Label style…** 勾选 **Label background** 并选择颜色。显式设置的底色随标签进入视口 PNG。选区标签绑定到添加时选中的原子，取消选择后仍显示，并使用所属对象的样式。重新选中这些原子后可用 `label clear, sele` 清除标签，或用对象行的 **L → Clear labels** 清除该对象上的所有标签。对象和选区标签均可随会话保存。组样式应用到当前所有后代对象。偏移以视口逻辑点计，正值向右、向下。

切到 **Editing** 后，按住 **Ctrl**（macOS 也可用 **⌘**），用左键从文字框内拖动单个标签。重叠时移动最上层标签。勾选 **Connector line** 后，引线随锚点和文字框移动，自动连接最近的边或角。锚点进入文字框时收起引线。松手提交一次，**Esc** 或切回 **Viewing** 可取消，`undo` 可撤销已提交的移动。偏移随 `.axmol` 会话保存，也会反映在普通 `png PATH` 的视口 PNG 中。

`label move #1 name 48 -24` 定位对象名称标签。`label move #1:1:0 residue 48 -24` 定位对象 1 的记录 1 中第一个残基。记录从 1 开始，原子、残基和链索引从 0 开始。类型使用 `atom`、`residue`、`chain` 或带 `selection-` 前缀的对应类型。单标签偏移叠加在对象样式的偏移上，设为 `0 0` 可恢复到对象样式位置。

`help label` 列出完整语法、字段、目标、样式参数和示例。用 `help label fields` 查预设字段，`help label targets` 查目标写法，`help label style` 或 `label style --help` 查看文字、底色、引线和偏移。已有的 `scene label` 和 `sele label` 写法仍可执行。

### 自定义原子标签

`label SELECTION, EXPRESSION` 在当前帧逐原子生成文本。左侧可以写 `all`、`sele`、命名选区、对象或组，或使用 `chain A` 等选择表达式。表达式在全场景的当前记录中求值，距离可跨对象。当前 `(sele)` 保持原样。

```text
label chain A, chain
label name CA, "%s-%s" % (resn,resi)
label name CA, resn + "-" + resi
label resi 200, "%1.3f" % partial_charge
label resi 200, ""
```

`resi` 保留残基插入码，例如 `200B`。`b` 和 `q` 读取当前帧的 B-factor 和占有率。`partial_charge` 使用导入的部分电荷，单位为 e。属性缺失的原子保留原标签。空字符串清除匹配原子的标签。生成的文本随原子保留，切换帧后仍显示执行时的值，可以用 `scene undo` 或编辑菜单撤销，并随 `.axmol` 会话恢复。

用 `help label expressions` 查看完整字段和可复制的格式示例。

## 编辑结构

切到 **Editing** 后，先按住 **Ctrl**（macOS 也可用 **⌘**），再用左键从原子上拖动。按下鼠标时确定目标，文字框优先于下方原子。拖动已选中的原子会平移同一对象里的选区，位移沿屏幕平面。松开左键提交当前帧坐标。按 **Esc** 或切回 **Viewing** 取消预览，用 `undo` 撤销已提交的移动。若当前只显示分子表面，可用 `show sticks` 或 `show spheres` 显示可拖动的原子。输入 `help mouse` 查看按键说明。

也可选中原子后直接输入 `move 1 0 0`，沿结构 X 轴平移 1 Å。三个参数分别为 X、Y、Z 位移，支持小数和负数。输入 `help move` 查看用法。跨对象选区可通过拖动分别移动，每次只编辑被拖动的对象。轨迹外链和 PDBQT 的编辑限制同下。

对象和组的 **A** 菜单提供 **Remove waters**、**Remove hydrogens** 和删除对象。选区的 **A** 菜单区分删除成员原子和删除选区定义；对象树底部的 **all → A** 提供 **Delete selections** 和 **Delete everything**。菜单操作均回显可复制的命令。

```text
remove solvent
remove hydro, #2
remove sele
remove pocket
delete pocket
delete selections
delete #2
delete everything
undo
redo
```

`remove EXPR [, TARGET]` 删除表达式匹配的原子。默认覆盖各对象当前显示的记录，包括隐藏对象；`TARGET` 可限定为 `active`、`#ID`、对象名或组名。`solvent` 匹配水残基，`hydro` 匹配氢原子。`delete NAME` 优先删除同名选区定义，删除对象可用 `#ID` 消除歧义。`delete selections` 清除全部选区定义和当前高亮，保留分子；`delete sele` 只清除当前选区。`delete all` 与 `delete everything` 清空对象、组、选区及关联测量。`scene delete ID` 也支持删除组及其子对象。为兼容旧命令，无参数的 `delete` 或 `remove` 仍清空场景。

删除原子会同步裁剪该记录的所有帧、键、显示属性、选区和原子标签，移除端点已删除的测量。XTC、TRR、DCD、NetCDF、MDCRD 保持按需读取，通过固定的原子索引映射适配每帧；重复删减组合映射，原轨迹文件保持原样。删空记录时关闭该记录，删空最后一个记录时关闭对象。各目标先全部验证再提交，支持既有 32 MiB 历史预算内的撤销与重做；超出历史预算会提示且无法撤销。标准格式导出写出当前帧的删减结果；普通 `.axmol` 内嵌所有帧，链接 XTC 会话保存映射与原始绑定信息。PDBQT 扭转树记录暂不支持部分原子删除。

以下命令假设已载入名为 `sample` 的结构。对象名或选择表达式包含空格时用引号包围。

**蛋白补氢** 使用 `ax h_add sample`，或用 `ax h_add sample --selection "chain A"` 指定要补氢的重原子。命令只支持单帧内嵌坐标，按标准氨基酸模板生成氢和单键，保留已有坐标。默认按游离 N 端带正电、Asp/Glu 去质子化、Lys/Arg 质子化、HIS 在 NE2 加氢处理。支持 HID、HIE、HIP 和二硫键。不会按 pH 预测或进行能量优化。遇到混合构象、局部几何不足或无可补氢位点时返回错误。桌面结构编辑会清空场景撤销历史，建议先保存会话。

```text
ax residue add sample --chain B --number 101 --name GLY --atom-name CA --element C --position 20,10,5
ax atom add sample --selection "chain B and resi 101" --name N --element N --position 18,10,5
ax atom set sample --selection "chain B and resi 101 and name CA" --position 20.5,10,5
ax bond add sample --selection "chain B and resi 101 and name CA+N" --order single
ax bond set sample --selection "chain B and resi 101 and name CA+N" --order double
ax bond delete sample --selection "chain B and resi 101 and name CA+N"
ax residue rename sample --selection "chain B and resi 101" --name ALA
ax atom delete sample --selection "chain B and resi 101 and name N"
ax residue delete sample --selection "chain B and resi 101"
```

选择限定在指定对象内，可用表达式、命名选区或当前选区 `sele`。新增原子和残基改名分别要求匹配一个残基，`atom set` 要求匹配一个原子。删除可匹配多个成员，同步移除连接到已删除原子的键。删除残基最后一个原子也会移除该残基。删除整个对象请用 `scene delete ID`。

坐标使用 Å。新增原子和残基要求单帧记录，新增残基时可创建目标链。多帧记录共用拓扑，名称、元素、连接和删除操作都作用于该拓扑。坐标修改只作用于当前帧。带外部轨迹的记录只支持原子／残基删除，其余结构编辑及 PDBQT 编辑暂不支持。MOL2、PQR 和带力场类型的拓扑暂不支持新增原子。新增原子初始没有显式键，残基改名只更新名称。

`bond` 在指定对象中要求恰好选中两个原子，支持 `single`、`double`、`triple` 和 `aromatic`。设置键级和删除均可作用于当前帧的距离推断键。删除保留两个原子，并阻止同一记录重新推断这条键。已有外部力场拓扑的记录不支持成键编辑。

使用 `save_session FILE.axmol` 保留编辑结果和距离推断规则。用 `export_structure` 写出新结构时，可选 mmCIF 保存显式键级。PDB 写出器只接受无指定键级的 CONECT。独立结构文件重新导入时会按其格式推断缺失的键。查询参数可用 `ax help bond set`、`ax help atom set` 或 `ax help residue add`。 [共享命令参考](commands.md)

## 视口点选与 `(sele)`

左键点击 3D 结构会把命中的残基加入当前选区，再点击已完整选中的残基会移除它。点选可跨对象累积，点击视口背景清空选区。用 `sele mode atom` 切换至原子模式。点到键时使用距离鼠标较近的端点，点到 cartoon 时原子模式使用该残基的主链锚点。

选中原子后，右侧 **Objects** 顶部显示 **(sele)** 和原子数。点击 **(sele)** 切换黄色轮廓。**A** 可保存、清空选区或切换拾取模式，**S** 与 **H** 调整选中原子的表示，**L** 管理选区标签，**C** 给选区配色。Cartoon、ribbon 和 putty 的显示范围按残基展开。

用 **(sele) → A → Save selection as…** 将当前点选存为命名选区。用 `select NAME, EXPR` 可直接把全场景中匹配的原子存到同一列表。取消选择后，命名行仍留在 **Objects** 面板，并提供完整的 **A/S/H/L/C**：A 取景、恢复或删除选区，S/H 显隐表示、原子类别和标签，L 设置或清除标签，C 配色。这些操作直接作用于保存的原子成员，保留当前 `(sele)`；只有点击名称或 **A → Select** 才恢复该选区。**A → Delete selection** 删除保存的名称。保存 `.axmol` 会话后可在下次打开时继续调用。

默认以黄色描边标记可见选区，保留原子和表示的配色。轮廓随相机和遮挡更新，并进入 PNG 导出。Cartoon、ribbon 和 putty 按残基描边，线框按键描边，任一可见端点选中即可标记该键。隐藏的表示仍可保留选区成员。

### 选择表达式

`select`、`create` 和带选择范围的 `show`、`hide` 共用表达式解析器。将匹配的原子保存为 `pocket` 后，可直接执行 `color cyan, pocket`、`show sticks, pocket` 或 `label pocket, resn`，当前点选会保留。

| 选择目标 | 写法 | 等价短写 |
| --- | --- | --- |
| 链 | `chain A` | `c. A` |
| 作者残基编号 | `resi 10-20`、`resi 10+15` | `i. 10-20` |
| 原子名 | `name CA+CB` | `n. CA+CB` |
| 残基名 | `resn GLY+ALA` | `r. GLY+ALA` |
| 元素 | `elem C+N` | `e. C+N` |
| 逻辑组合 | `chain A & name CA` | `chain A and name CA` |

`!` 等同 `not`，`&` 等同 `and`，`|` 等同 `or`。优先级从高到低为 `not`、`and`、`or`，括号可改变顺序。链名、整数残基编号、原子名、残基名和元素列表用 `+` 连接。

AXMol 用 `ca` 快速选择名为 `CA` 的原子，已有同名的保存选区优先。PyMOL 的对应写法是 `name CA`。只选蛋白质的 Cα 可用 `polymer.protein and name CA`。以上是 AXMol 支持的常用语法。 [PyMOL Selection Algebra](https://wiki.pymol.org/index.php?title=Selection_Algebra)

| 操作 | 命令 |
| --- | --- |
| 用表达式设置整场景选区 | `select (resn HIS)`、`select sele, chain A and resi 10-20` |
| 保存或更新全场景命名选区 | `select pocket, chain A and resi 10-20` |
| 从选区创建独立对象 | `create pocket_object, pocket` |
| 仅更新活动对象里的点选 | `select chain A and resi 10-20` |
| 保存跨对象点选或删除保存的名称 | `sele save pocket`、`sele delete pocket` |
| 恢复命名选区或用名称指定显示范围 | `select pocket`、`show sticks, pocket` |
| 从当前选区保留一部分 | `select sele, sele and name CA` |
| 查看数量、清空选区 | `sele count`、`unselect` |
| 切换拾取粒度 | `sele mode atom`、`sele mode residue` |
| 显示、隐藏选区的表示 | `show sticks, sele`、`hide spheres, sele` |
| 给选区配色 | `color magenta, sele`、`color by chain, sele`、`color 0.2 0.7 0.9, sele` |
| 显隐选区轮廓 | `sele highlight show`、`sele highlight hide` |
| 设置或清除选区标签 | `label residues, sele`、`label atom-name, sele`、`label clear, sele` |
| 开始或取消测量拾取 | `measure pick bond distance`、`measure cancel` |

`select NAME, EXPR` 搜索各对象的当前记录，保存匹配时的原子身份。用同名再次保存会更新成员，零匹配时保留原选区。成员可用于后续表达式，例如 `select shell, byres (pocket)`。坐标帧切换和会话重开后，保存的成员按原子身份恢复。普通 `select EXPR` 更新活动对象的点选，`select (EXPR)` 和 `select sele, EXPR` 更新整个场景。`select NAME` 恢复命名选区中属于当前显示记录的成员。旧脚本里用 `create` 保存选区的地方改用 `select`。

桌面 `ax select NAME --expr EXPR` 与 `select NAME, EXPR` 使用同一份命名选区，可在 **Objects** 面板、控制台和后续 `ax` 命令中互用。`ax select` 的零匹配结果可用于当次运行中的 `ax count` 等命令。`.axmol` 会话保存有原子成员的选区。`resi` 使用 author 编号，`label_resi` 使用 label 编号。

#### 独立对象的 Surface

`create NAME, SELECTION` 复制单个源对象当前显示帧中的选中原子，也可在命名选区或 `(sele)` 行点击 **A → Create object from selection…**。支持表达式、命名选区及当前点选。若选区跨多对象，请用 `object NAME and (SELECTION)` 限定来源。新对象保留匹配原子的链和内部键，可撤销、重做和保存到会话。PDBQT 扭转树暂不支持此操作。

每个对象按自身原子生成 Surface。一个对象可以包含多条链，相邻链共同生成一张表面。不同对象分别生成表面，坐标重叠时可相交或遮挡。在对象树的 Surface 子行可分别开关和着色。下面的命令在原对象的 Surface 范围内隐藏被复制的原子，再为新对象显示表面。

```text
select pocket, object complex and chain A and resi 10-20
create pocket_object, pocket
hide surface, pocket
as surface, pocket_object
```

距离以 Å 计，使用当前帧的笛卡尔坐标。全场景查询可以选中其他对象中的邻近原子。`A within 5 of B` 返回 A 中与 B 距离不超过 5 Å 的原子，A 和 B 的重叠成员也满足条件。`B around 5` 返回同一距离范围内的邻居，排除 B 本身。`byres (EXPR)` 将命中的原子扩展为所属的完整残基。

`scene undo` 撤销最近一次场景编辑，含跨对象命名测量。表面通过活动对象的 `show surface, sele` 或 `hide surface, sele` 调整，并使用 `undo`。

在控制台输入 `help select` 查看命令速查。以下命令也可逐条通过启动参数 `--run` 执行。

```text
select ca
select chA, chain A
select (resn HIS)
select near142, resi 142 around 5
select pocket, byres (polymer.protein within 5 of organic)
show sticks, pocket
color cyan, pocket
label pocket, "%s-%s" % (resn,resi)
```

## 视口上方的序列条

序列条默认显示。左侧下拉框可切换活动对象，也可在右侧 **Objects** 中点击对象名。每条链占一行，序列紧接在链名右侧。蛋白质和核酸使用等宽单字母格，非水配体和离子显示残基名。刻度按链首和模型编号的整十位显示，优先使用作者编号，缺失时使用 `label_seq_id`。悬停可查看链名、残基名、编号和插入码。拖动序列区下沿可调节高度，长链和超出可见范围的链可横向或纵向滚动。横向滚动时链名固定在左侧。

| 操作 | 鼠标 | 命令 |
| --- | --- | --- |
| 替换选区 | 单击残基，或按住左键拖过一段 | `sequence select A:10-10A B:13` |
| 追加到选区 | Shift + 单击，从锚点选到目标。按住 Shift、Ctrl 或 ⌘ 拖动可追加一段 | `sequence add 25-30` |
| 切换选中状态 | Ctrl 或 ⌘ + 单击残基 | `sequence toggle 19 25-26` |
| 显示或隐藏 | **View → Sequence**。没有原生菜单时用 **Panels → Sequence** | `sequence show`、`sequence hide` |

命令使用活动对象当前记录的模型编号。旧脚本中的连续位置需要改为模型编号。省略链名时匹配所有符合条件的链。范围两端须在同一链上存在，按序列顺序包含两端及中间残基。支持负数和零，如 `A:-4-0`。跨链拖选会按链分别回显。无编号的残基用 `—` 表示。每格选择整个残基。追加和切换保留其他对象的选区，替换会更新整个场景的 `(sele)`。序列条、视口黄色轮廓与右栏原子数同步。使用 `help sequence` 查看命令用法，也可以用 Tab 补全。

## 导入 FASTA

通过 **File → Open…**、文件拖放、控制台或启动参数 `--open` 打开 `.fa`、`.fasta` 及其 `.gz` 文件。已有结构时也可同时浏览 FASTA 和 3D 模型。序列栏保留记录顺序、标题、大小写、歧义字母、缺口 `-` 和终止符 `*`。长序列按栏宽折行，行首位置从 1 开始，包含缺口和终止符。

| 操作 | 命令 |
| --- | --- |
| 打开文件并替换当前 FASTA 列表 | `open reference.fasta` |
| 追加文件至当前列表，并显示追加文件的第一条记录 | `append extra.fa.gz` |
| 切换到第 2 条记录 | `sequence record 2` |
| 切换 FASTA 和结构链视图 | `sequence fasta`、`sequence structure` |
| 清空 FASTA 列表 | `sequence clear` |

可直接编辑序列栏左侧显示的记录编号。结构与 FASTA 均已载入时，**FASTA** 和 **Structure** 按钮可切换视图。FASTA 列表保存在 AXMol 本次运行的内存中。结构残基选择仍由结构链视图提供。

## 导入 SMILES

通过 **File → Open…**、拖放、控制台或 `--open` 打开 `.smi`、`.smiles` 及其 `.gz` 文件。UTF-8 文件每行放一个 SMILES，其后可用空格或 Tab 加标题。空行和以 `#` 开头的注释行会跳过。

| 操作 | 示例 |
| --- | --- |
| 打开文件并替换当前分子图列表 | `open molecules.smi` |
| 追加到分子图列表 | `append more.smiles.gz` |
| 输入一条 SMILES | `open_smiles CCO Ethanol` |
| 切换到第 2 条记录 | `graph record 2` |
| 在二维分子图和三维结构之间切换 | `graph show`、`graph hide` |
| 导出当前二维图或清空列表 | `png graph.png`、`graph clear` |

中央视口使用 **2D Graph** 和 **3D Structure** 切换。二维图按键级画线，显示同位素、形式电荷和手性标记。在乙烯类双键中，布局可表示 SMILES 指定的顺反关系。分子图列表随 AXMol 本次运行保留，二维坐标仅供绘图使用。

每条记录最多 512 个原子和 1,024 条键。文件最多 512 条记录、累计 8,192 个原子和解压后 4 MiB。追加记录时沿用列表的记录数和原子数上限。

## 导入 InChI

使用 **File → Open…**、拖放或 `open molecules.inchi` 打开 `.inchi` 与 `.inchi.gz`。UTF-8 文件每行放一个 `InChI=1S/…` 或 `InChI=1/…`，可用空格或 Tab 在同一行加标题。空行与以 `#` 开头的行会跳过。导入需要完整分子标识，InChIKey、AuxInfo 和聚合物扩展会返回诊断。

| 操作 | 示例 |
| --- | --- |
| 输入一条 InChI | `open_inchi InChI=1S/C2H6O/c1-2-3/h3H,2H2,1H3 Ethanol` |
| 在现有 SMILES 或 InChI 记录后追加 | `append more.inchi.gz` |
| 切换记录或回到三维视口 | `graph record 2`、`graph hide` |
| 保存当前二维图 | `png graph.png` |

AXMol 使用内置 IUPAC InChI 1.07.5 还原键级、电荷、同位素、普通四面体和双键立体标记。还原结构以标识中的规范化结构为准，可能采用另一种互变异构或共振形式。二维位置仅用于绘图。单个 InChI 最多 4,096 字节，其余记录、文件及列表上限与 SMILES 相同。

## 导入 CML

用 **File → Open…**、拖放或 `open molecules.cml` 打开 UTF-8 的 `.cml` 与 `.cml.gz`。CML 可包含多个独立分子。每条记录保留源原子 ID、显式键及键级、形式电荷和同位素。三维笛卡尔坐标以 Å 读取。只有二维坐标时，坐标原值放在视口的 XY 平面，Z 为 0。

| 操作 | 示例 |
| --- | --- |
| 追加为一个场景对象 | `append more.cml.gz` |
| 切换到当前文件的第 2 条记录 | `record 2` |
| 粘贴一段 CML | `import_text cml ["neon.cml","<molecule><atomArray><atom id='a1' elementType='Ne' x3='0' y3='0' z3='0'/></atomArray></molecule>"]` |
| 保存视口或可离线重开的会话 | `png molecule.png`、`save_session molecule.axmol` |

首版覆盖带笛卡尔坐标的分子元素和紧凑属性数组。CML1 `builtin` 数组、晶体和嵌套结构会返回诊断。遇到 `atomParity` 或 `bondStereo` 会提示立体标记暂无法解释。导入使用显式原子列表，包括文件实际列出的氢。坐标缺失、引用不存在或 ID 重复时会报告行号。

## 导入 Maestro

用 **File → Open…**、拖放或 `open molecules.mae` 打开 Maestro 结构。支持 `.mae`、`.maegz` 和 `.mae.gz`。文件中的每个完整连接表 `f_m_ct` 对应一条独立记录。三维笛卡尔坐标以 Å 读取，显式键按文件记录保留，缺少键表时按无键结构显示。

| 操作 | 示例 |
| --- | --- |
| 追加为一个场景对象 | `append more.maegz` |
| 切换到当前文件的第 2 条记录 | `record 2` |
| 粘贴一段 Maestro 文本 | `import_text mae ["neon.mae","f_m_ct { ::: m_atom[1] { i_m_atomic_number r_m_x_coord r_m_y_coord r_m_z_coord ::: 1 10 0 0 0 ::: } }"]` |
| 保存可离线重开的会话 | `save_session molecule.axmol` |

文件提供链名、残基编号、插入码和原子名时，可以用这些字段选择原子。形式电荷和 `r_m_charge1` 部分电荷分别保存。旧版 `p_m_ct` 部分连接表需要先转为完整连接表。识别到的立体化学属性保留为记录属性，导入时会提示解释范围。

## set、get 与 unset

```text
set orthoscopic
set line_width, 3
set stick_radius 0.22, ligand
set surface_color, white, "My complex"
set transparency, 0.25, #2
set label_color, cyan, #2
get line_width, all
unset surface_color, "My complex"
help set surface_color
```

`set NAME [, VALUE [, TARGET [, STATE]]]` 也接受原有的 `set NAME VALUE`。布尔值可写 `0/1`、`off/on` 或 `false/true`。数值和布尔设置省略值时尝试使用 1。用 `get NAME [, TARGET [, STATE]]` 查询当前值，用 `unset NAME [, TARGET [, STATE]]` 恢复 AXMol 默认值。Tab 会补全已注册的参数、可用的枚举值和对象目标。

| 作用范围 | 参数与目标 |
| --- | --- |
| 整个视口 | `orthoscopic`、`fov`、`bg_rgb`、`ambient`、`direct`、`reflect`、`specular`、`shininess`。省略目标。 |
| 整个对象 | `line_width`、`stick_radius`、`sphere_scale`、Cartoon、Sticks、Spheres、表面、键显示和标签样式。默认作用于活动对象，也可指定 `active`、对象名、`#ID`、组名或 `all`。组和 `all` 包含当前已载入的隐藏对象。 |
| 选区光照 | `ambient`、`direct`、`reflect`、`specular`、`shininess`。指定 `sele`、命名选区或对象目标。 |

对象设置跨帧保留。对象级设置支持显式 `state 0`。选区光照作用于当前记录的所有帧。控制台 `undo` 和 `redo` 与 Edit 菜单使用相同的编辑顺序，一次命令修改多个对象只占一步。用 `help set NAME` 查看参数范围、默认值和示例。

`surface_color` 将目标表面切换为单色。它接受对象、组、`sele` 和命名选区。可以再次使用 `color_property` 应用渐变，或用 `undo` 恢复上一次表面着色。设为 `auto` 或执行 `unset surface_color` 可恢复表面继承的颜色。表面参数通过 GPU 分子视口生效。`transparency` 和 `surface_opacity` 互为补数，例如透明度 0.25 等于不透明度 0.75。`bg_rgb` 只影响应用内预览，分子 PNG 的空白区域保持透明。

## Cartoon、Sticks 与 Spheres 参数

从 **Representation → Show Representation Settings** 打开面板，展开对应表示即可调节当前对象。滑块实时预览，释放后生成一条可重放的命令。控制台可用对象名、对象组或 `all` 一次调节多份结构。

| 表示 | 参数 |
| --- | --- |
| Cartoon · α 螺旋路径 | **Helix style** 可选 **Ribbon**、**Curved cylinder** 或 **Straight cylinder**，分别对应 `cartoon_cylindrical_helices` 的 `0`、`1`、`2`。两种圆柱的两端都有平面端盖，内部为空心，与相邻 loop 分别绘制。**Cylinder radius (Å)** 即 `cartoon_helix_radius`，控制外半径，默认 2.25 Å，范围 0.01–5 Å。 |
| Cartoon · α 螺旋截面 | **Ribbon cross-section** 对应 `cartoon_helix_profile`，可选 `oval`（默认）、`rectangle`、`rounded` 或 `dumbbell`。哑铃截面两侧加厚，中央厚度为两侧最大厚度的 35%。四种带状截面共用 `cartoon_oval_length` 和 `cartoon_oval_width` 作为半宽和最大半厚度，默认为 1.10 Å 和 0.24 Å。`cartoon_round_helices` 默认开启，使带宽方向沿局部螺旋轴投影，并让相邻 Cα 之间的螺旋弧更饱满。圆柱模式使用独立的轴线和半径。 |
| Cartoon · β 链与 loop | `cartoon_rect_length` 和 `cartoon_rect_width` 分别控制 β 链截面的半宽和半厚度。默认开启 `cartoon_flat_sheets` 平滑 β 链中心线，并开启 `cartoon_rectangular_sheets` 使用矩形截面。`cartoon_fancy_sheets` 切换末端箭头，`cartoon_loop_radius` 控制蛋白 loop 的半径。尺寸范围为 0.01–5 Å。 |
| Cartoon · 末端箭头 | **Strand arrowheads** 默认开启，**Helix arrowheads** 默认关闭。用 `set cartoon_helix_arrows, on` 为带状 α 螺旋标出 C 端方向。`cartoon_arrow_width`（0.75–2.5）独立缩放箭头最宽处，`cartoon_arrow_length`（0.5–1.5）沿主链移动箭肩以改变渐缩长度。两项默认均为 1，为无量纲倍数，并同时应用于已开启的 β 链和带状 α 螺旋箭头。 |
| Cartoon · 分段主链 | **Trace style** 可对活动对象当前记录或当前点选应用 **Dashed** 或 **Automatic**。`cartoon dash, SELECTION` 将命中的蛋白残基显示为沿 Cα 路径分隔的短管，`cartoon automatic, SELECTION` 恢复这些残基按二级结构决定的样式。半径沿用 `cartoon_loop_radius`。显示仍由 `show cartoon` 和 `hide cartoon` 控制。 |
| Putty | **Radius by** 可选 Cα 的 B-factor、占有率或部分电荷。`cartoon_putty_attribute` 可设为 `b_factor`、`occupancy`、`partial_charge`。`cartoon_putty_radius_range` 接受 `最小值:最大值`，单位为 Å（各端点 0.01–5）。`cartoon_putty_power`（0.1–5）控制归一化后的幂指数，默认 1。 |
| Backbone quality | `cartoon_sampling` 控制相邻 Cα 之间的纵向细分数，可用 4–24 的偶数，默认 8。`cartoon_radial_segments` 控制圆形和椭圆截面使用 8 或 16 边，默认 8。两项作用于蛋白 Cartoon、Ribbon 和 Putty。圆角与哑铃截面继续使用各自的 16 边模板。 |
| Sticks | `stick_radius` 控制棒半径，单位为 Å。`stick_ball` 启用可调原子球，`stick_ball_ratio` 为球半径与棒半径之比，范围为 0.05–10。`stick_valence_scale` 同时缩放多重键的棒半径和间距，范围为 0.25–3，默认 1。 |
| Lines | `line_width` 控制屏幕线宽，`line_color` 可指定颜色或用 `auto` 恢复底层配色。`valence_mode` 选择多重键线的位置，`valence_size` 控制分子空间偏移。 |
| Spheres | `sphere_scale` 为相对于原子半径的倍率。 |
| 三种表示的颜色与透明度 | 分别用 `cartoon_color`、`stick_color`、`sphere_color` 设置颜色。用 `auto` 恢复底层配色。`cartoon_transparency`、`stick_transparency`、`sphere_transparency` 的范围均为 0–1。0 为不透明，1 为不可见。 |

从对象、组、`(sele)` 或命名选区的 **C → Sticks** 设置棒颜色。**By element (CPK)** 按元素配色，**By chain** 按链配色。**Carbon color (CPK)** 提供灰、青、金、紫四组预设，也可从色卡自定义碳色，其他元素沿用 CPK。**Custom stick color / cards…** 可给目标选区统一配色。**Use inherited color** 清除该范围的棒颜色覆盖。配色随当前记录的轨迹帧和会话保留。

```text
color_sticks by element, ligand
color_sticks by element #3CBEC8, ligand
color_sticks by chain, active
color_sticks #33AADD, sele
color_sticks auto, sele
```

```text
show cartoon
set cartoon_helix_profile, dumbbell
set cartoon_helix_arrows, on
set cartoon_arrow_width, 1.4
set cartoon_arrow_length, 1.25
set cartoon_round_helices, on
set cartoon_flat_sheets, on
set cartoon_rectangular_sheets, on
set cartoon_rect_width, 0.18
set cartoon_loop_radius, 0.18
set stick_ball, on, ligand
set stick_ball_ratio, 1.6, ligand
set sphere_color, cyan, ligand
set sphere_transparency, 0.35, ligand
```

省略分段样式命令的选区时作用于活动对象的当前记录。显式选区可匹配多个对象，支持 `sele`、保存的选区名及 `chain A and resi 7-19` 等表达式。选中一个原子会将样式应用到整个残基。分段样式随当前记录切帧，支持撤销和会话保存。

用 `show putty` 启用可变半径表示，在 **Representation → Show Representation Settings → Putty** 中调整映射。默认把当前帧有效 Cα B-factor 从对象内最小值到最大值线性映射为 0.2–0.6 Å。占有率同样取自当前帧，部分电荷取自导入记录并保留正负号。属性缺失或全对象的有效值相同时使用半径区间中点。显隐和选区不改变归一化范围。

```text
show putty
set cartoon_putty_attribute, occupancy
set cartoon_putty_radius_range, 0.25:0.9
set cartoon_putty_power, 2
```

需要放大主链或导出大图时，在 **Representation → Show Representation Settings → Backbone quality** 中提高对应精度。纵向细分影响曲线，截面边数影响管壁。连续主链超出采样预算时应用会给出诊断，可降低纵向细分后重试。

```text
set cartoon_sampling, 16
set cartoon_radial_segments, 16
```

以下命令将活动对象的 α 螺旋显示为弯曲圆柱，半径为 1.8 Å。

```text
set cartoon_cylindrical_helices, 1
set cartoon_helix_radius, 1.8
```

Cartoon 的尺寸与样式参数作用于蛋白，颜色与透明度同时适用于蛋白和核酸 cartoon。开启部分透明需要支持浮点混合的 GPU。透明度进入分子 PNG 的 alpha 通道。低于 1 的透明表示仍可拾取。表示设置随 `.axmol` 会话保存。

## 视口、选区光照与背景

从 **View → Appearance** 打开实时调节浮窗。没有原生菜单时，入口是 **Panels → Appearance**。浮窗可移动，可与场景设置同时打开。选择预设或拖动光照滑块时，视口即时更新；背景颜色在公共颜色窗口点击 **Apply color** 后生效。控制台和启动参数 `--run` 可调同一组设置，已打开的浮窗会同步显示当前值。

新窗口默认使用 **soft** 柔光，提高环境光并关闭镜面高光，保留 cartoon 螺旋和 β 折叠的表面明暗。

| 操作 | 命令 |
| --- | --- |
| 打开或关闭调节窗口 | `appearance show`、`appearance selection`、`appearance hide` |
| 切换光照 | `lighting soft` 使用柔光，`lighting classic` 恢复原有高光，`lighting flat` 使用均匀的环境光。 |
| 材质预设 | `lighting matte` 使用宽而弱的高光，`lighting gloss` 使用窄而亮的高光。可继续调节现有五项光照参数。 |
| GPU 视口效果 | `appearance aa on` 平滑锯齿边角，`appearance ao on` 加深凹陷，`appearance shadows on` 开启接触阴影。分别用 `off` 关闭。 |
| 查询当前光照 | `lighting` |
| 主光方向 | 在 **Studio lights** 中调节 Key X 和 Key Y。`set light_x, -0.8` 将主光移向左侧，`set light_y, 0.6` 将主光移向上方。范围均为 −2 到 2，默认方向为 (0.4, 0.6, 0.7)，第三个分量固定朝向观察者。 |
| 三灯强度 | `set light_key, 1` 调节主光，`set light_fill, 0.35` 增加左下方补光，`set light_rim, 0.7` 增加左上方背光。范围为 0 到 2，默认分别为 1、0、0。 |
| 微调光照 | `set ambient 0.65`、`set direct 0.35`、`set reflect 0.45`、`set specular 0.15`、`set shininess 32`。镜面强度由 `specular` 调整，光斑集中程度由 `shininess` 调整。 |
| 设置背景 | `background white`、`background #203040`、`background rgb(32,48,64)`、`background 0.12 0.18 0.24`。显式 `rgb(...)` 为 0–255，旧数值写法为 0–1。 |
| 查询当前背景 | `background` |

三灯设置作用于整个视口和三维出图，方向相对屏幕固定。补光和背光只增加漫反射，受 `direct` 控制。`lighting flat` 会关闭漫反射。主光强度为 0 或主光正对镜头时，接触阴影关闭。`unset light_rim` 单独恢复轮廓光默认值。使用非默认三灯设置时会话采用 1.44 格式。

背景色用于 AXMol 窗口预览，光照和背景随 `.axmol` 会话保存。三个 GPU 视口效果默认关闭，仅在当前运行期间有效。普通 `png PATH` 包含视口效果。指定尺寸的图片在 Export Image 中独立设置。输入 `help appearance` 可查看速查，按 Tab 可补全窗口开关及光照和背景参数。

在视口选中配体后，打开 **(sele) → A → Lighting…**，也可在 **Appearance → Selection** 调节。每个参数可通过 **Inherit** 恢复为当前视口值。下面的命令把有机小分子保存为命名选区，并单独增加其高光。

```text
select ligand, organic
set specular, 0.8, ligand
set shininess, 24, ligand
get specular, ligand
unset specular, ligand
```

数值写入命令执行时的目标原子，清除选区后仍然生效，并随会话保存。球、棒和 Surface 按原子归属取光照值，Cartoon、Ribbon 和 Putty 每个参数取该残基已覆盖原子的平均值。Lines 采用恒定颜色。

## 轨迹播放与 Smooth

多帧结构和绑定的 XTC、TRR、DCD、AMBER NetCDF、ASCII 轨迹可用 `play [FPS]` 顺序播放。`play 30` 的目标是每秒推进 30 个坐标帧，约每 33.3 ms 换一帧。初始目标为 30 FPS，支持小数，省略 FPS 时沿用当前设定。`set movie_fps, 29.97` 可在播放中改速。设为 `0` 时用 `movie_delay` 指定毫秒间隔，`play fps -1` 切换到尽可能快的播放模式。右栏 **Target FPS** 显示设定值，**Applied FPS** 显示近期的坐标更新率。读取、坐标更新和绘制开销会影响实际速度。播放逐帧推进到末帧，再次播放从首帧开始。`pause [FRAME]` 支持暂停并选定一基帧号。

多帧蛋白的 Cartoon、Ribbon 或 Putty 在当前帧缺少可绘制的主链片段时，以当前帧的可见原子显示这些区域。异步重建 Surface 时也使用这种原子预览，网格就绪后恢复表面。预览遵循对象、原子及表示的显隐范围。

`smooth` 对选中原子的多帧坐标执行窗口平均，写回当前会话的坐标。先执行命令，再播放即可使用处理结果，也可继续测量和导出。`undo` 恢复处理前坐标，`redo` 重做；原始磁盘轨迹文件不被改写。每次重复执行 `smooth` 都基于当前坐标继续平均。

```text
smooth
smooth all, 2, 5
smooth chosen, 1, 5, 10, 100, 1, cutoff=2.0, pbc=1
play 10
pause
undo
```

语法：`smooth [selection [, passes [, window [, first [, last [, ends]]]]]] [, quiet=1, cutoff=-1, pbc=1]`。参数可按顺序填写，留空保留默认；也可使用 `参数=值`，位置参数应放在具名参数之前。`help smooth` 显示帮助。

| 参数 | 默认值 | 含义 |
| --- | --- | --- |
| selection | all | 当前显示记录中的原子，支持命名选区及 `object NAME` |
| passes | 1 | 平均次数；0 不修改 |
| window | 5 | 窗口大小，至少为 2。沿用 PyMOL 的前后各 `floor(window/2)` 帧；偶数值实际取 `window+1` 个样本 |
| first / last | 1 / 0 | 一基、包含边界的帧区间；last=0 到末帧，逆序端点会交换 |
| ends | 0 | 0 保留首尾帧；1 连端点一起平均；2 保留两端半窗口；3 循环平均。边界不足时，0/1 重复端点作为加权窗口 |
| cutoff | -1 | 正值为相邻样本移动阈值（Å），遇到跳跃时延续该侧位置；非正值不限制 |
| pbc | 1 | 有晶胞时先按成键分子中心展开周期边界，再平均并重新包回；无晶胞时不处理 |
| quiet | 1 | 0 输出成功处理的对象数 |

缺失坐标不参与平均，缺失原子不会凭空出现。PBC 的整分子平移可影响选区外原子和帧；多对象各用自己的晶胞、成键关系和帧区间。原子身份、存在掩码、晶胞、时间及标量属性保留。小记录处理后使用内嵌坐标；大记录使用可按帧读取的无损磁盘坐标，播放、测量和导出都读取同一处理结果。

大索引轨迹在后台逐帧处理，`jobs` 查看进度，`jobs cancel` 取消。完成前保留当前坐标，全部目标成功后一次提交；处理途中更换目标坐标会丢弃旧任务结果。移除了大索引轨迹的 32 MiB 完整记录限制和一亿次采样限制，撤销通过共享磁盘结果实现。内嵌原始数据的撤销仍受 32 MiB 合计预算约束；PDBQT 扭转树暂不支持。

磁盘坐标保留 f64 精度，每份结果最多 64 GiB；计算一般同时保留上一轮和新一轮文件，需要足够空闲磁盘。临时文件在相应坐标和撤销记录全部释放后删除。默认使用系统临时目录，可在启动前设置 `AXMOL_SCRATCH_DIR` 指定现有可写目录。

大 XTC 平滑后用 `save_session --external-xtc "work.axmol"` 保存关联会话：除原始 XTC 外，同目录生成 `.axcoords` 无损坐标文件。移动或归档时保留这三类文件及其相对路径；重开会核对 SHA-256。关联会话的拓扑及显示元数据上限为 512 MiB，普通内嵌会话仍有 128 MiB 载荷限制。通用结构导出沿用各格式的来源字段要求，GRO 来源目前无法直接写成 PDB/mmCIF。

## 保存结构、会话与压缩

执行 `ax h_add crambin` 后，使用 `save model.pdb` 或 `save model.cif` 保存当前模型。两种格式都写出新增氢原子及其坐标。PDB 用 `CONECT` 保存氢与母原子的连接，回读时键级为未知。mmCIF 用 `_struct_conn` 保存连接及单键键级。使用 `export_structure --selected` 时，只有选区内的原子和两端均在选区内的键会写出。

`save PATH` 根据扩展名选择格式。`.pdb` / `.ent`、`.cif` / `.mmcif`、`.mol2`、`.mol`、`.sdf`、`.xyz`、`.pqr` 和 `.pdbqt` 写出活动结构当前帧的标准文本，只有显式使用 `.gz`（如 `model.pdb.gz`）才 gzip 压缩。`.axmol` 使用 AXMol 压缩会话容器，保留场景与视图状态。`png PATH.png` 保存分子图像，省略路径时默认 `axmol_view.png`。

```text
save model.pdb
save model.cif
save ligand.mol
save model.xyz.gz
save model.pdb.gz
save work.axmol
png figure.png
```

XYZ 写出元素和坐标。PQR 需要部分电荷和原子半径，PDBQT 需要完整导入的 pose。遇到不支持的格式或字段，命令报告错误并保留原文件。需要选择或指定帧时使用 `export_structure --selected --frame 2 model.pdb`，需要链接外部 XTC 时用 `save_session --external-xtc work.axmol`。图片使用独立的导出命令。

## 从结构到 PNG

把一个或多个结构文件拖入 AXMol 窗口时，每个结构都作为独立对象添加到当前场景。新对象复制追加时活动对象的整对象配色、显示参数和明确设置过的表示开关，并按自身链、元素和坐标应用这些设置。各对象可以独立调整。选区和只应用于部分原子的颜色仍属于源对象。左栏回显可重放的 `append` 命令。拖入 `.axmol` 会话文件会打开其保存的场景。

从仓库根目录启动 AXMol，并打开仓库内的 1CRN 样本。

```sh
cargo run --locked -p axmol-app -- --open crates/axmol-io/tests/fixtures/rcsb/1crn.pdb
```

GPU 视口打开新结构时，有可绘制主链的蛋白和核酸默认显示为 cartoon。小分子、缺少可绘制主链的结构和 CPU 视口默认显示为 spheres。同一记录内切帧沿用当前表示，会话恢复使用保存的显示状态。

以下命令只显示 A 链的 cartoon，然后保存视口。

```text
hide everything
show cartoon, chain A
png crambin.png
```

也可以给启动命令传多个 `--run`，每次传一条完整的控制台命令。`png crambin.png` 和 **File → Save Viewport PNG** 按当前视口像素尺寸导出透明 PNG，保留场景中的分子及已显示的标签和测量。应用浮窗和侧栏属于窗口界面。`--screenshot` 按窗口实际尺寸保存包括背景色和侧栏在内的界面，并在截图完成后退出。

```sh
cargo run --locked -p axmol-app -- \
  --open crates/axmol-io/tests/fixtures/rcsb/1crn.pdb \
  --run 'hide everything' \
  --run 'show cartoon, chain A' \
  --run 'png crambin.png' \
  --screenshot axmol-window.png
```

通过 **File → Export Image** 或 `export_image` 打开面板。可选 85 × 60 mm 和 180 × 120 mm 预设，或手动指定像素。控制台用 `--width` 和 `--height` 指定像素，或用 `--width-mm` 和 `--height-mm` 指定毫米，按 DPI 换算到最近的整像素。输入文件名后按 Tab 可补全参数。默认 2400 × 1600 像素、300 DPI，裸 `png PATH` 仍使用视口尺寸。

PNG 和 TIFF 支持无损透明输出。JPEG 默认白底，`--quality` 可选 1 到 100，默认 95。`--bg` 支持 white、black 和带引号的 `"#RRGGBB"`，除 JPEG 外还支持默认的 transparent。桌面导出的 SVG 和 PDF 保留矢量文字和测量线，三维分子由 wgpu 渲染为嵌入位图。二维分子图直接输出矢量图形，SSAA 和 AO 仅用于三维。

脚本用 `ax export image PATH` 按后缀选择格式。Python 用 `scene.cmd.image("figure.tiff", width_mm=180, height_mm=120, dpi=600, aa=4)`。无窗口会话只渲染三维分子，不含桌面标注。

```text
ax view projection orthographic
ax view fit --selection "chain A"
png "crambin 1200.png" --width 1200 --height 900 --aa 4
png "crambin 8k.png" --width 7680 --height 4320 --aa 16 --ao on
png contacts.png --width 2400 --height 1600 --aa 4 --ao on --shadows on
jpg preview.jpg --quality 92 --bg white
tiff print.tif --width-mm 180 --height-mm 120 --dpi 600 --aa 4
svg figure.svg --width 2400 --height 1600
pdf figure.pdf --width-mm 85 --height-mm 60 --dpi 600
```

指定尺寸时，`--aa 1` 为默认单采样，`--aa 4` 和 `--aa 16` 每像素分别取 2×2 和 4×4 个样本。GPU 在线性颜色空间按透明度加权降采样。`--ao on` 根据周围 8 像素内的深度差加深凹陷和接触处，默认关闭。此效果随视角、分辨率变化，仅用于视觉展示。Python 示例为 `scene.cmd.png("figure.png", width=2400, height=1600, aa=4, ao=True)`。

`--shadows on` 沿主光方向检查最远 16 个输出像素内的可见深度，默认关闭。屏幕外或被遮挡的几何无法投影，效果随视角改变。仅用于视觉展示。脚本使用 `export image`，Python 使用 `scene.cmd.image("contacts.png", aa=4, ao=True, shadows=True)`。

三维离屏出图和视频帧自动分块渲染。每边最多 65,536 像素（JPEG 为 65,535），总像素最多 268,435,456。CPU 仍需保存整帧 RGBA，8K UHD 约占 127 MiB，编码和嵌入位图还需额外内存。视频尺寸还受编码器限制。

取景控制相机位置。通过 `ax show` 和 `ax hide` 可以进一步调整图中显示的表示。 [命令参考](commands.md#export-png) · [无窗口出图](python-quickstart.md)

## 后台任务

结构文件、拖放、会话、GROMACS 配套文件、粘贴文本和轨迹索引在后台处理。导入期间仍可操作已显示的场景，成功后才更新场景。导入队列最多有 16 项。

分子表面的 CPU 准备和大轨迹 smooth 在后台执行。切帧或修改表面参数时，桌面保留最近完成的 Surface，等新网格就绪再切换。固定网格内的局部变动会复用未受影响的三角面。连续快进时表面可能暂时落后，停在目标帧后会更新。隐藏对象或 Surface 立即生效。计算或导入期间，右下角显示任务状态和 **Cancel**。

| 操作 | 命令 |
| --- | --- |
| 查看待处理的导入数、分子表面及 smooth 状态 | `jobs` |
| 清除待导入文件，取消在途导入、分子表面和 smooth | `jobs cancel` |

取消保留已显示的结构和已生成的表面，未完成的 smooth 不提交坐标。后台工作在读取、扫描或计算的检查点停止。要重建取消的表面，可先运行 `hide surface`，再运行 `show surface`。

`--run` 会等前一条导入、附件或 smooth 命令完成再执行下一条命令。PNG 导出会等当前分子表面和所需二级结构计算完成，并在写出后继续执行后续脚本命令。

## 常用控制台命令

`open`、`append`、`save` 与 `png` 支持带空格的双引号路径，例如 `open "my structures/1crn.pdb"`。相对路径以启动 AXMol 时的工作目录为基准。

| 操作 | 命令 | 行为 |
| --- | --- | --- |
| 载入 | `open "model.pdb"`、`append "ligand.sdf"` | `open` 替换当前结构场景，`append` 添加结构。 |
| 对象与帧 | `objects`、`object 1`、`record 2`、`frame 2` | `objects` 列出对象 ID，`object` 切换活动对象。记录和帧序号从 1 起计。 |
| 选择与保存 | `select chain A and name CA`、`select trace, chain A and name CA`、`select trace` | 选择 Cα、保存命名选区并重新调用。`unselect` 清空整场景的当前选区。 |
| 着色 | `color by chain`、`color by element` | 按链或元素着色，也可简写为 `color chain` 或 `color element`。 |
| 表示与颜色 | `show sticks, ligand`、`hide everything`、`color cyan` | 可给表示指定表达式。`color cyan` 应用于当前选区，空选区时应用到整个活动结构。 |
| 测量 | `dist 0 1`、`measure bend angle 0 1 2`、`measure gap distance #1:0 #2:0` | 索引从 0 起计。距离以 Å 显示，角度以度显示。用 `help measure` 查看点选和撤销命令。 |
| 轨迹 | `attach_xtc "trajectory.xtc"`、`play 12`、`pause` | 先加载与轨迹原子顺序一致的 GRO、PDB 或配套拓扑。 [其他轨迹与支持范围](../benchmark-grounded-method-research/rust-molecular-viewer/implementation-plan.md#file-format-expansion) |
| 轨迹视频 | `export_video trajectory.mp4 --first 379 --last 438 --fps 30` | 按当前 3D 场景导出 H.264 MP4。 |
| 结构与会话 | `save model.pdb`、`save "work.axmol"`、`open_session "work.axmol"` | `save` 按后缀写出结构或保存会话，`export_structure` 与 `save_session` 保留原有用途。 [保存格式与压缩](#保存结构会话与压缩) |
| 投影、视角与 PNG | `projection orthographic`、`projection perspective`、`view top`、`png molecule.png` | 切换投影或视角，并保存当前分子视口。 |

先把源结构拖入 AXMol，再拖入轨迹，轨迹会绑定到活动对象。把一个结构和对应轨迹一起拖入时，AXMol 先加载结构。同一场景有多个对象时，先在对象树点选目标。也可以用 **File → Open…** 加载结构，再用 **File → Attach Trajectory…** 选择轨迹。

XTC 保存坐标、时间、模拟步号和晶胞，绑定需要与轨迹原子数及原子顺序一致的源结构。拖放支持 XTC、TRR、DCD、AMBER NetCDF 和 AMBER ASCII。绑定成功后，右下角出现帧数和播放控件。

单独打开 GRO 时，AXMol 从标准残基和 `C12`、`O3x`、`Cl1` 等原子名称推断元素。距离补键主要在残基内进行，跨残基仅推断聚合物之间的连接。GRO 绑定轨迹后使用第 1 帧推断显示键，后续帧沿用这些连接。要使用显式连接，可先加载带 `CONECT` 的溶质 PDB，再拖入同一组原子提取的 XTC。保留整盒溶剂时，可加载同一体系的 TPR 或通过 `open_gromacs` 打开拓扑与 GRO。GRO 的距离补键按单键显示，PDB `CONECT` 的键级为未知。

`open "molecule.xyz"` 可加载普通 XYZ，多个数据块用 `record N` 切换。`show lines` 显示键级和端点颜色，点击线框中的键可在日志查看键级、来源和端点。

载入结构时，有 cartoon 的聚合物默认显示 cartoon，小分子和配体默认显示 sticks，水在氧原子位置显示一个半径 0.20 Å 的红点。使用 `hide water_dots`、`show water_dots` 或 **Representation → Water Dots** 切换水点。

在 **Representation → Show Representation Settings → Water Dots** 可调活动对象的水点半径、颜色和透明度。半径范围 0.02–2.0 Å。**Use atom colors** 恢复继承的原子颜色。中间透明度使用 GPU 透明合成。设置支持撤销和会话重开。

```text
set water_dot_radius, 0.35, active
set water_dot_color, #3CBEC8, active
set water_dot_transparency, 0.4, active
```

`show` 与其他表示一致，只增加指定的表示。要替换水当前显示的表示，执行 `as lines, water` 或 `as sticks, water`。只有氧坐标的 PDB 水没有 O–H 线可绘制，Sticks 会按普通无键原子的规则显示球头。新载入结构时水默认显示 Water Dots。**Show as** 菜单和 `as REPRESENTATION, TARGET` 也可用于其他选区与对象。

### 导出轨迹视频和相机关键帧

在播放控件下方点击 **Export video…**，也可在控制台输入 `export_video` 打开面板。填写 MP4 路径、源帧起止、步长、输出尺寸和 FPS。默认导出全部帧、1920 × 1080、30 FPS。宽和高取偶数，FPS 可填 `29.97` 或 `30000/1001`。面板的 **FFmpeg** 输入框留空时从 PATH 查找，也可指定支持 `libx264` 的本机 FFmpeg 可执行文件。

源帧和视频帧均从 1 开始。起点大于终点时倒放，步长决定实际采样的源帧。**Hold start** 和 **Hold end** 分别在两端增加指定数量的视频帧。两端设为同一个源帧，配合定格即可制作静态结构的转动镜头。

选定 **Video frame** 后点击 **Preview** 跳到对应的轨迹位置。调整视口方向、中心、缩放或平移，再点 **Record camera**。再次记录同一帧即覆盖该关键帧。记录第二个关键帧后，AXMol 在两者之间平滑过渡，首尾采用最近的关键帧。勾选 **Include camera keyframes in export** 后将相机轨加入成片。关键帧可用控制台回显的完整 `movie camera` 命令重放，当前支持单一轨迹区间和一条相机轨。

```text
movie camera 15
movie camera 75
export_video trajectory.mp4 --first 379 --last 438 --hold-start 15 --hold-end 15 --keyframes on --fps 30 --width 960 --height 540
```

两次 `movie camera` 之间在视口调整镜头。此例包含 60 个轨迹帧和 30 个定格帧，时长为 3 秒。导出在后台把 RGBA 像素直接写入 FFmpeg 管道，磁盘仅暂存正在编码的 MP4，完成后再移到目标路径。用 `jobs` 查看进度，或用 `export_video cancel` 取消。

### 键级与配位键

Sticks 和 lines 都显示已知的双键、三键和芳香键。Sticks 默认在五元或六元共轭环内绘制附加细杆。芳香键的附加线默认使用虚线。mmCIF `_struct_conn` 标注的金属配位键在两种表示中均以虚线显示。

| 桌面命令 | 效果 |
| --- | --- |
| `set bond_valence offset` | 默认 sticks 样式，双键与芳香键使用一根主杆和一根偏移细杆 |
| `set bond_valence symmetric` | sticks 的多重键使用等粗且对称的平行杆 |
| `set valence, 0` / `set valence, 1` | 关闭多重键显示或恢复默认的多重键样式，等价于 `bond_valence off` / `bond_valence offset` |
| `set aromatic_style solid` / `set aromatic_style dashed` | 切换芳香键附加线的线型 |
| `set bond_spacing 1.5` | 将附加线间距调为默认的 1.5 倍，范围 0.5–3.0 |
| `set valence_mode, auto` | Lines 按原有屏幕间距排布，新对象和旧版会话默认采用此项 |
| `set valence_mode, 0` | Lines 按分子空间坐标对称排布双键和三键 |
| `set valence_mode, 1` | Lines 在识别到的五元或六元环内偏移双键的附加线，其他双键仍居中 |
| `set valence_size, 0.10` | 设置 Lines 在模式 0 或 1 的偏移基准，单位 Å，范围 0.01–0.5，默认 0.06 |

在 Lines 模式 0 和 1 下，已识别环的芳香附加线均绘制于环内。`line_width` 使用屏幕像素，`valence_size` 描述模型内的距离。单双键交替的 Kekulé 样式与离域芳香样式由导入后的键级决定。

```text
show lines
set valence, 1
set valence_mode, 1
set valence_size, 0.10
set line_width, 2
set line_color, cyan
```

可从 **Representation → Show Representation Settings** 的 **Bond order**、**Sticks** 和 **Lines** 区域调整这些参数。设置默认作用于活动对象，也可指定对象、组或 `all`，并随 `.axmol` 会话保存。

### 使用本地 CCD 补齐组件键

从 [RCSB CCD](https://www.rcsb.org/docs/programmatic-access/file-download-services) 获取组件字典，将文件以组件 ID 命名放在同一目录，例如 `OK8.cif`。从配置了 `AXMOL_CCD_DIR` 的终端启动 AXMol，再打开原始 mmCIF 或 BinaryCIF 文件。

```sh
AXMOL_CCD_DIR="$HOME/ccd" cargo run -p axmol-app --bin axmol-desktop-app -- --open molecule.cif
```

导入器优先使用结构文件附带的组件键表和显式连接，对缺少组件键表的组件按 label 原子名套用本地字典。缺少字典时继续加载坐标，距离推断补出的键按单键显示。会话会保存导入得到的拓扑，可离线重开。

### 按分子属性着色

普通颜色和属性渐变按最后一次应用生效。`color` 更新目标的各分子表示。`color_sticks` 只更新棒，`set surface_color` 只更新表面。对象、组或选区以命令目标为准。普通颜色和属性渐变均可撤销。

Surface 在相邻颜色区域的交界处混合顶点颜色，局部单色与属性渐变也可以过渡。Sticks 在键的中段平滑混合两端颜色，Lines 沿线段插值。Cartoon、Ribbon 和 Putty 在连续主链的相邻色段间过渡，属性取值仍按残基计算。点击过渡区时沿用几何对应的原子、键或残基。

```text
color_property surface mlp, active
set surface_color, cyan, sele
color red, active
```

打开对象、组或选区行的 **C** 菜单。**Surface → Custom surface color / cards…** 应用指定单色。**Surface → Color by property…** 提供五种连续表面渐变，默认选择蛋白 MLP。**Color all representations by property…** 提供原子和残基属性，可同时更新表面、球棒、球体、线框、Cartoon、Ribbon 和 Putty。低、中、高三个节点各配置一个数值和颜色，区间内分段插值。**Presets** 可恢复属性默认范围或切换配色。**Clear property color** 移除所选范围内的属性着色。没有属性值的区域沿用当前颜色。要让整个表面回到单色，可在 Appearance 里选择 **Surface color**，或执行 `set surface_color, white, active`。

| 字段 | 取值规则 |
| --- | --- |
| `aromaticity` | 检查导入的芳香键和标准芳香氨基酸的环原子，值为 0 或 1。 |
| `partial_charge`、`formal_charge` | 读取输入文件记录的原子部分电荷或形式电荷，单位 e。缺失值沿用当前颜色。 |
| `residue_charge` | 标准蛋白侧链的名义电荷，ASP／GLU 为 −1，ARG／LYS 和明确质子化的 HIP 为 +1。 |
| `hydrophobicity` | 按氨基酸残基应用 Kyte–Doolittle 值，缺少标准残基定义的位置沿用当前颜色。 |
| `mlp` | 仅 Surface。将同一对象内有系数的蛋白重原子对表面顶点的亲脂贡献按距离累加，默认 −20／0／+20，蓝／白／橙。 |
| `aromatic_face_edge` | 仅 Surface。平滑混合附近芳香环的方向贡献，默认蓝色表示环平面边缘，橙色表示环的正面和背面，灰色表示过渡与远离环的位置。 |
| `ionizability` | 标准蛋白侧链的酸性或碱性位点，值为 −1、0 或 +1。 |
| `ionizable_surface` | 仅 Surface。混合表面附近酸性和碱性位点的距离权重，默认红／白／蓝。 |
| `sasa` | 当前帧的原子可及面积，单位 Å²。1.4 Å 探针、每原子 960 点，同一对象所有存在且半径有效的原子参与遮挡，选区控制上色范围。后台计算完成后一次应用，`jobs cancel` 可取消。再次应用可按新帧重算。 |
| `surface_sasa` | 仅 Surface。以原子 SASA 为样本，在表面混合附近原子的值，单位 Å²。再次应用可针对新帧计算面积。 |
| `coulombic` | 仅 Surface。优先使用 PQR 等文件中导入的完整部分电荷，其余支持的蛋白可用 ff14SB 模板赋值。在表面顶点计算距离依赖介电的电势。SES 沿法向外移 1.4 Å，其他表面在绘制位置取值。默认 −10／0／+10 kcal/(mol·e)。 |

`surface_sasa` 和 `coulombic` 可给超过 8192 个原子的对象配色。GPU 分批累加同一对象的贡献，保持原来的取值规则。对象较大时，首次采样时间仍随顶点和原子数增长。相机转动和色阶调整复用缓存。超过旧上限的颜色场随 1.39 会话保存。

Cartoon、Ribbon 和 Putty 将同一残基所选的有效原子值先求平均，再映射颜色。静态属性和 Coulombic 可随 1.35 会话保存，其他表面渐变使用 1.36。Surface 的采样位置跟随当前坐标，局部 SASA 使用应用时的原子面积。选区控制着色范围。一个对象可以同时显示多个局部渐变。新颜色覆盖目标区域中已有的颜色。可用 `undo` 撤销上一次着色。将以下命令中的 `active` 改为 `sele`、对象名或 `#ID` 可以指定作用域。

```text
color_property surface hydrophobicity -4.5 0 4.5 #2563A6 #F5F5F5 #AA581F, active
color_property surface mlp, active
color_property surface aromatic_face_edge, active
color_property surface ionizable_surface, active
color_property surface surface_sasa, active
color_property all sasa, active
color_property surface coulombic, active
```

[属性的计算定义和验证](../benchmark-grounded-method-research/rust-molecular-viewer/property-color-research.md)

### 表面显示与拾取

使用 GPU 视口时，点击可见表面，日志显示所属对象、三角形或采样点编号、命中位置（Å）和关联原子。图元编号仅在所属对象的当前网格或点集内有效。

新视图中的 `show surface` 默认显示溶剂排除表面（SES，探针半径 1.4 Å）。每条链有统一的底色，多链用不同底色区分。混有水和其他原子的结构默认排除水。用 `show surface, all` 可把水计入表面，也可先执行 `hide surface`，再用 `show surface, water` 单独显示水。

用 `surface_mode vdw` 可查看范德华表面。实体和线框表面在相邻原子颜色之间平滑过渡。用 `color by element` 可显式按元素着色，或用 `color cyan` 指定单色。手动着色跨帧保留，并可保存到 `.axmol` 会话。

## 多对象表面和测量

用 `scene list` 查看对象节点 ID。执行 `surface separate, #1, #2` 可同时开启节点 1 和 2 的独立表面。也可以传入对象名或组名，省略目标时应用到所有分子对象。一次 `undo` 可撤销这批显隐操作。

每个对象只用自己的原子建网与着色。对象之间的空隙保留，两张网格在坐标重叠时可以相交或互相遮挡。各对象的颜色、透明度与拾取归属独立。

用 `select cha, chain A` 保存链 A，再执行 `show surface, cha`。对象树会在 `cha` 下新增 **Surface** 子项。点击子项名称或复选框可单独开关，关闭后子项仍保留。也可用 `hide surface, cha` 关闭，或用 `hide surface, all` 关闭整个场景的表面。

每个命名选区用选中的原子单独建网，坐标跟随源对象的当前帧，表面设置继承自源对象。同一个选区跨多个对象时按来源分别建网。直接用 `show surface, chain A` 可继续在活动对象的 Surface 上指定原子范围。

旧会话若已把链 A 的表面挂在源对象下，可点击源对象自己的 **Surface** 关闭旧表面，再执行 `show surface, cha`。

```text
surface separate, #1, #2
measure gap distance #1:0 #2:0
save_session "comparison.axmol"
```

`#1:0` 是节点 1 当前记录的第一个原子。也可输入 `measure pick gap distance` 后点击两个对象上的原子，控制台会记录可重放的 `measure point` 命令。夹角和二面角按顺序使用三个和四个端点。测量读取各对象当前帧的原始坐标，端点切到其他记录或缺少坐标时数值不可用。对象隐藏时其测量标注也隐藏。

`measure list` 会列出活动记录的测量和场景测量。用 `measure delete scene gap` 删除场景测量，用 `scene undo` 撤销场景测量的添加、修改或删除。会话保留各对象表面和跨对象测量。

## 导入 PDBQT 和 PQR

通过 **File → Open**、拖放或 `open` 加载 `.pdbqt`、`.pqr` 及其 `.gz` 文件。PDBQT 中每个 `MODEL` 作为独立 pose，用 `record N` 切换。

```text
open "poses.pdbqt"
record 2
color partial_charge
atoms
save_session "poses.axmol"
```

`atoms` 显示部分电荷及来源。对 PDBQT，它还显示 AutoDock 原子类型。对 PQR，它还显示文件给出的原子半径（Å）。PQR 半径作为源数据随会话保存，分子表面使用 AXMol 的显示半径。PDBQT 的扭转树随会话保存，分支轴的键级记录为未知。需要补充的显示键标为几何推断。

用 `open "charges.pqr"` 加载 PQR。粘贴与普通 PDB 布局相同的 PQR 时，在文本导入面板明确选 PQR，或用 `import_text pqr` 指定格式，例如 `import_text pqr ["ion.pqr","ATOM 1 I ION 1 0 0 0 1.00 3.00\n"]`。

## 导入 BinaryCIF

通过 **File → Open**、文件拖放或 `open` 加载 BinaryCIF 0.3 的 `.bcif` 和 `.bcif.gz`，例如 `open "1crn.bcif.gz"`。`append "1crn.bcif.gz"` 把结构加到当前场景。数据块分别导入，兼容的模型可以用 `frame N` 切换，独立结构用 `record N` 切换。

BinaryCIF 使用与文本 mmCIF 相同的原子、链和残基身份、晶胞、显式连接及蛋白二级结构规则。坐标以 Å 读取，精度取决于文件的编码。`save_session model.axmol` 保存可离线重开的会话，需要文本结构时用 `export_structure model.cif`。 [1CRN 对照样本](../../crates/axmol-io/tests/fixtures/rcsb/README.md)

## 导入小分子晶体 CIF

把 `.cif` 或 `.cif.gz` 拖入窗口，或在控制台执行 `open crystal.cif`。AXMol 根据原子坐标数据项识别 coreCIF。带有显式对称操作的晶体展开至一个晶胞，保留可在该晶胞显示的显式键。跨晶胞的键会在日志中提示。

如果文件只给出空间群名称或编号，视口显示文件提供的非对称单元。用 `save_session crystal.axmol` 保存后可独立重开。 [晶体样本](../../crates/axmol-io/tests/fixtures/crystal/README.md) · [会话格式](../benchmark-grounded-method-research/rust-molecular-viewer/session-format.md)

## 导入 GROMACS 拓扑和坐标

可用 **File → Open…**、文件拖放或 `open run.tpr` 打开 GROMACS 2025.2 的混合精度或双精度 TPR，包含 gzip 压缩的 `.tpr.gz`。当前读入范围为 TPX 137、拓扑 generation 28。AXMol 内置 Rust 解析器，可直接读取拓扑与起始坐标。导入后可用 `attach_xtc trajectory.xtc` 或 `attach_trr trajectory.trr` 绑定同一体系、原子顺序一致的轨迹。使用 `save_session simulation.axmol` 保存内嵌会话后可离线恢复。

在 macOS 或 Windows 选择 **File → Open GROMACS…**，依次选择 `.top` 或 `.itp` 和对应的 `.gro`。也可在控制台输入以下命令。

```text
open_gromacs "processed.top" "start.gro"
attach_xtc "trajectory.xtc"
save_session "simulation.axmol"
```

含 `#include` 或 `#define` 的拓扑，用原模拟的输入运行 `gmx grompp`，加上 `-pp processed.top` 输出展开后的文件。只导入一个分子时，可使用自包含的单分子 `.itp` 和对应 GRO。AXMol 按拓扑中的分子顺序展开原子和连接，校验 GRO 的原子数和每行的原子及残基名称。会话会内嵌拓扑和坐标。 [GROMACS grompp 手册](https://manual.gromacs.org/2026.4/onlinehelp/gmx-grompp.html)

## 导入 AMBER 或 CHARMM 拓扑和坐标

在 macOS 或 Windows 选择 **File → Open AMBER / CHARMM…**，先选拓扑，再选对应的坐标文件。控制台示例：

```text
open_topology "system.parm7" "start.rst7"
open_topology "system.psf" "start.pdb"
open_topology "system.psf" "trajectory.dcd"
frame 2
save_session "simulation.axmol"
```

AMBER 接受 `.prmtop` 或 `.parm7`，配 ASCII `.inpcrd`、`.rst7` 或 `.restrt`。坐标、可用时间和周期盒来自快照。原子数必须一致，坐标必须使用生成拓扑时的顺序。

CHARMM PSF 可配 `.pdb`、`.ent` 或未压缩的 `.dcd`。PDB 同时核对原子名、残基名与残基边界。DCD 仅含坐标，需从同一 PSF 写出才能保证顺序。PSF 的 segment 用作链名。两个导入入口都保留源键、原子类型与部分电荷。使用普通保存可内嵌拓扑和帧，离线重开会话。 [会话格式](../benchmark-grounded-method-research/rust-molecular-viewer/session-format.md)

## 按帧计算蛋白二级结构

场景面板的 **Secondary structure** 默认设为 **Auto**。有二级结构注释的记录直接使用文件注释。蛋白记录缺少注释时，内置 Rust DSSP 在后台计算一个参考帧，轨迹的各帧复用其残基赋值，Cartoon 几何仍随当前坐标更新。活动对象优先，其他可见对象随后计算，隐藏的非活动对象延后计算。

`dssp on` 用当前显示帧重新计算并更新参考。`dssp file` 使用文件注释，`dssp auto` 恢复自动模式。`dssp list` 显示实际用于赋值的参考帧和残基原码。`coil` 是有效的空白状态，`missing backbone` 表示缺少计算所需的主链原子 N、Cα、C 或 O。

内置计算无需安装 `mkdssp` 或设置 `AXMOL_MKDSSP`。计算失败时，日志显示诊断，cartoon 使用可用的文件注释或主链轨迹。

脚本和 PNG 导出会等活动对象及其他可见对象的计算完成。用 `--run 'dssp list'` 查看活动对象的赋值，或 `--run 'png molecule.png'` 导出当前场景的 cartoon。手动选择的模式随当前载入源生效，打开结构或会话时采用自动模式。

识别依据是主链氢键和几何关系，无需序列预测或网络查询。只有 Cα 的轨迹不能提供完整的 DSSP 输入；缺主链原子会显示为 `missing backbone`。AXMol 使用 DSSP 4.6.1 的规则，PyMOL `dss` 另有偏向 cartoon 外观的几何判据，因此两者在螺旋或折叠边缘的赋值可能不同。 [方法及实测范围](../benchmark-grounded-method-research/rust-molecular-viewer/source-tracking.md#auto-secondary-structure)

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
