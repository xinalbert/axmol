# 桌面命令速查

启动后，光标默认在 AXMol 左栏底部的命令框。输入 `help` 并按 Enter 可查看命令列表，提交后可继续输入。结果显示在输入框上方的日志中，`clear` 清空日志。

在命令框按 ↑ / ↓ 可浏览本次运行提交过的命令。选中的命令可以修改，再按 Enter 执行。向下回到最新位置会恢复原先未提交的草稿。

## 桌面菜单

macOS 在屏幕顶部显示 AXMol 菜单，Windows 在 AXMol 窗口顶部显示菜单。

| 菜单 | 常用操作 |
| --- | --- |
| **File** | 打开结构、会话或地图，添加结构，绑定轨迹，保存会话和视口 PNG。**Show Import Panel** 打开对象列表和文本导入。 |
| **Selection** | 全选、清除或反选活动结构的原子。 |
| **View** | 切换透视和正交投影，适配场景大小，打开场景和光照面板。 |
| **Representation** | 开关 Cartoon、Sticks、Surface 等表示，按链、元素或标量着色，打开表示参数面板。 |
| **Measurements** | 打开测量面板，在视口中拾取原子并查看结果。 |

左栏专用于日志和命令。通过 **View → Show Scene Panel** 可查看活动结构、原子与键数、二级结构来源、记录和轨迹帧。其他面板也从相应菜单按需打开，每次显示一个，点面板标题栏的 × 关闭。原生菜单不可用时，窗口顶部的 **Panels** 菜单提供面板入口。

在右侧分子视口内拖动可旋转、滚动可缩放、点击可拾取。拖动离开视口或经过浮窗时，旋转暂停，移回视口后从当前位置继续。左栏的滚动用于查看日志。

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
| 选择与保存 | `select chain A and name CA`、`create trace, chain A and name CA`、`select trace` | 选择 Cα、保存命名选区并重新调用。`unselect` 清除当前选区高亮。 |
| 着色 | `color by chain`、`color by element` | 按链或元素着色，也可简写为 `color chain` 或 `color element`。 |
| 表示与颜色 | `show sticks, ligand`、`hide everything`、`color cyan` | 可给表示指定表达式。`color cyan` 应用于当前选区，空选区时应用到整个活动结构。 |
| 测量 | `dist 0 1`、`measure bend angle 0 1 2`、`measure list` | 使用活动记录的原子索引，从 0 起计。距离以 Å 显示，角度以度显示。 |
| 轨迹 | `attach_xtc "trajectory.xtc"`、`play 12`、`pause` | 先加载与轨迹源原子顺序一致的 GRO 或 PDB。 [其他轨迹与支持范围](../benchmark-grounded-method-research/rust-molecular-viewer/implementation-plan.md#file-format-expansion) |
| 结构与会话 | `export_structure model.pdb`、`save_session "work.axmol"`、`open_session "work.axmol"` | 分别写出活动结构、保存工作状态、恢复会话。 [会话格式与限制](../benchmark-grounded-method-research/rust-molecular-viewer/session-format.md) |
| 投影、视角与 PNG | `projection orthographic`、`projection perspective`、`view top`、`save molecule.png` | 切换投影或视角，并保存当前分子视口。 |

`open "molecule.xyz"` 可加载普通 XYZ，多个数据块用 `record N` 切换。`show lines` 显示键级和端点颜色，点击线框中的键可在日志查看键级、来源和端点。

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
