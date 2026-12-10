# AXMol Python 包与命令计划

对应 M5 的 `API1`。步骤 1 至 4 已交付，macOS arm64 预览包、命令脚本和桌面入口均可取景、切换投影并导出 PNG。 [Python 快速开始](../../user-guide/python-quickstart.md) · [命令参考](../../user-guide/commands.md)

## 1. 可行性与首版目标

建议交付 `import axmol`、独立的 `Session`、`session.cmd` 方法，以及运行 AXMol 命令脚本的 `axmol run`。首版闭环是加载本地结构、命名选区、选择表示及着色、调整相机、测距并生成 PNG。项目使用自己的选择语法和 `.axm` 脚本。PyMOL 的 `pymol.cmd` 提供快捷命令，`pymol2.PyMOL` 支持多个独立实例及上下文管理，可借鉴这种调用方式。PyMOL 的 `.pml`、`.pse`、完整选择/设置兼容、Ray tracing 和 Python 嵌入式桌面窗口放在后续独立评估。 [PyMOL 命令模块](https://github.com/schrodinger/pymol-open-source/blob/46530027e68dcda561c2126c8e65be8e3102ccc5/modules/pymol/cmd.py) · [PyMOL 实例管理](https://github.com/schrodinger/pymol-open-source/blob/46530027e68dcda561c2126c8e65be8e3102ccc5/modules/pymol2/__init__.py#L537)

| 当前入口 | 对 Python 的影响 |
| --- | --- |
| `axmol_app::commands::Session` | 关闭 `desktop` feature 即可独立执行载入、命名选区、计数、着色、切帧和测距。命令返回类型化结果与错误，使用 `Document` 的场景和原子身份。 [Rust 会话](../../../crates/axmol-app/src/commands.rs) · [Cargo 特性](../../../crates/axmol-app/Cargo.toml) |
| `axmol.Session` | PyO3 绑定执行上述命令，提供上下文管理、导入诊断、细分异常和类型声明。macOS arm64 预览 wheel 已用 CPython 3.11 和 3.14 安装验证。 [Python 绑定](../../../crates/axmol-python/src/lib.rs) |
| 桌面控制台和后台载入 | 与无窗口会话共用结构导入和注册、选择语法解析与调色板。`ax` 将共享命令应用到当前桌面对象及其视口样式。既有桌面打开与追加入口负责后台导入。 [桌面适配](../../../crates/axmol-app/src/bin/axmol-desktop-app/commands/command_console.rs) · [实施进度](../../project-implementation-tracker/current.md) |
| `offscreen` feature 与 wgpu renderer | 窗口和离屏导出共用渲染器与相机。无窗口导出独立申请设备，读回颜色纹理并编码 PNG。桌面 `save` 读取 eframe 合成结果。 [离屏导出](../../../crates/axmol-app/src/gpu/offscreen.rs) · [桌面截图](../../../crates/axmol-app/src/bin/axmol-desktop-app/view/capture.rs) |

## 2. Rust 与 Python 的边界

```text
桌面控件、控制台和脚本 ──────┐
Python Session.cmd ──────────┼─> Rust 类型化命令 ─> 应用会话 ─> Document
axmol run ─> .axm 解析器 ────┘                         │
                                             场景与相机快照
                                                       │
                                           桌面 GPU 或离屏 GPU
```

- 在 `axmol-app` 库增加会话执行入口。`Document` 管对象、帧及选区，应用会话管相机、样式与命令执行。文本入口负责解析，Python 参数直接构造同一类型化命令。渲染器读取场景快照。沿用 `axmol-core`、`axmol-io` 和 `axmol_app::select` 的数据及科学语义。提取时用同一 fixture 核对桌面当前选区、命名选区和场景选区的行为，明确每个新命令的作用域。
- 用 PyO3 把 Rust 包成进程内扩展，maturin 构建 wheel 和 sdist。新增 `crates/axmol-python` 作为薄绑定，包入口在根 `pyproject.toml`，`python/axmol/` 存放公开 API、CLI 和类型信息。绑定模块为 `axmol._native`，通过 `manifest-path`、`python-source` 和 `module-name` 定位。版本从绑定 crate 的发布版本派生。`axmol` CLI 通过 `[project.scripts]` 注册，`python -m axmol` 使用同一个入口。 [maturin 混合布局](https://www.maturin.rs/project_layout) · [PyO3 构建与分发](https://pyo3.rs/main/building-and-distribution)
- 每个 `Session` 持有自己的 Rust 状态。`with Session()` 管理生命周期，`close()` 可重复调用，关闭后调用返回明确错误。导入模块或创建会话时无需窗口和 GPU。首版命令同步返回，同一会话串行执行。纯 Rust 的导入、分析及读回可以释放 GIL，确保同会话操作的顺序，并在获取 Python 对象前释放 Rust 锁。 [PyO3 线程与锁](https://pyo3.rs/main/free-threading.html)
- GPU 在首次导出时初始化。无窗口 adapter 创建渲染目标，沿用桌面的表示和相机。PNG 编码使用去除行填充后的 RGBA 像素。导出尺寸以像素计，画面包含 3D 场景。设备不可用时返回诊断。

## 3. AXMol 命令契约

命令脚本用 UTF-8 `.axm`，每行一条命令，支持单双引号和整行 `#` 注释。带空格的路径和选择表达式使用引号，引号内只转义匹配的引号和反斜杠，允许用单引号保留路径中的双引号，用 `/` 表达可移植的路径。`.axm` 的相对路径以脚本目录为基准，直接调用以当前工作目录为基准。CLI 提供 `axmol help measure distance` 检索参数。内置脚本命令可通过桌面控制台的 `ax` 前缀调用，例如 `ax load "1crn.pdb" --name crambin`，便于逐条迁移同名桌面命令。

| `.axm` 命令 | Python `scene.cmd` | 结果及约定 |
| --- | --- | --- |
| `load PATH --name NAME` | `load(path, name=...)` | 从文件中第一条含坐标的结构记录新增一个对象，默认用文件主名。结果提供记录序号、结构记录总数、对象名、原子和帧统计及导入诊断。重名报错，显式 `--replace` / `replace=True` 才替换同名对象。 |
| `select NAME --expr EXPR` | `select(name, expr=...)` | 保存匹配成员，返回成员数。切帧和追加其他对象保留成员身份。重新执行 `select` 更新成员。 |
| `count --selection EXPR` | `count(selection=...)` | 返回选区成员数，包括在当前帧缺少坐标的成员。可传命名选区或表达式，默认 `all`。 |
| `show REP --selection EXPR`、`hide REP --selection EXPR` | `show(rep, selection=...)`、`hide(rep, selection=...)` | 添加或移除指定选区的表示。首批验收 `sticks`、`spheres` 和蛋白 `cartoon`。`cartoon` 按残基生效，纳入规则固化为测试。 |
| `color COLOR --selection EXPR` | `color(color, selection=...)` | 更新匹配原子的颜色，首版支持命名色、`r,g,b`（每分量 0–1）、`element` 和 `chain`。Python 的 RGB 用三元组。沿用各表示的颜色取样规则。 |
| `frame N --object NAME` | `frame(number, object_name=...)` | 为指定对象切换活动帧。公开帧号从 1 起计。越界时保留原帧。 |
| `measure distance --from EXPR --to EXPR` | `distance(start=..., end=...)` | 两端各匹配一个有坐标的场景原子，返回以 Å 计的普通场景距离。夹角、二面角和显式 PBC 可沿用后续验证的应用契约。 |
| `view fit --selection EXPR` | `fit(selection=...)` | 取当前帧内有坐标成员的包围范围来调整相机。PNG 出图前可显式调用。 |
| `view projection MODE` | `projection(mode)` | 默认透视，`orthographic` 切换正交投影。 |
| `export png PATH --width N --height N` | `png(path, width=..., height=...)` | 生成给定像素尺寸的 PNG，返回路径及实际后端。完整编码后替换目标文件。 |
| `export structure PATH --object NAME` | `export_structure(path, object_name=...)` | 扩展阶段复用 `axmol-io` 写出能力，文档按格式列出保留字段和帧范围。 |
| `session save PATH`、`session open PATH` | `save_session(path)`、`open_session(path)` | DOC1 完成后接入 `.axmol` 多对象往返，验证对象、帧、样式、选区及相机。 |

`--expr` 和 `--selection` 共用场景选择解析。其中 `chain` 对应作者链 ID，`resi` 对应作者残基编号，`label_resi` 对应标签残基编号。`object NAME` 可缩小到特定对象。新选区可替换同名选区，保留字禁止用作选区名。命名选区按实例及拓扑原子身份保存，切帧和追加对象后仍指向原来的成员。成员即使在活动帧缺少坐标，仍计入 `count`。替换同名对象后，引用旧对象成员的选区报告失效。临时求值结果仍由场景版本校验。 [AXMol 选择语法](../../../crates/axmol-app/src/select.rs) · [场景选择执行](../../../crates/axmol-app/src/lib.rs)

单条命令先验证再提交。载入和导出错误包含路径及原因，选择错误包含表达式和可用的解析位置。Python 映射到 `AXMolError` 系列异常，CLI 报告失败退出码，桌面显示同一诊断。脚本失败时报文件名和行号并停止，之前成功执行的命令仍然生效。源代码入口共用命令定义与帮助元数据。

### Python 与脚本出图

`figure.axm` 由 `axmol run figure.axm` 执行。

```text
load "1crn.pdb" --name crambin
select trace --expr "object crambin and chain A and name CA"
count --selection trace
show sticks --selection "object crambin"
color cyan --selection trace
view fit --selection "object crambin"
export png "crambin.png" --width 1200 --height 900
```

```python
from axmol import Session

with Session() as scene:
    scene.cmd.load("1crn.pdb", name="crambin")
    scene.cmd.select("trace", expr="object crambin and chain A and name CA")
    print(scene.cmd.count(selection="trace"))
    scene.cmd.show("sticks", selection="object crambin")
    scene.cmd.color("cyan", selection="trace")
    scene.cmd.fit(selection="object crambin")
    scene.cmd.png("crambin.png", width=1200, height=900)
```

### 用户自己的命令

首版可用普通 Python 函数组织重复操作。后续添加会话级 `register_command` 与 `call_command`，用户可为函数指定命令名、具名参数和帮助。采用命名空间前缀（例如 `lab.count_ca`），重复注册明确报错，回调操作使用 `scene.cmd`。先在 Python 中显式调用回调，`.axm` 的命令集保持声明式。可在独立会话稳定后再评估 `from axmol import cmd` 的默认会话快捷入口。

```python
from axmol import Session


def count_ca(scene: Session, *, selection: str = "all") -> int:
    return scene.cmd.count(selection=f"({selection}) and name CA")


with Session() as scene:
    scene.cmd.load("1crn.pdb", name="crambin")
    scene.register_command("lab.count_ca", count_ca)
    print(scene.call_command("lab.count_ca", selection="object crambin"))
```

## 4. 帮助与用户文档

桌面 `help` 提供现有控制台和启动示例。桌面 `ax help` 与 `axmol help` 共用 Rust 命令描述，`axmol help --markdown` 从该描述生成命令参考。 [命令元数据](../../../crates/axmol-app/src/commands/script/metadata.rs) · [桌面命令速查](../../user-guide/desktop-commands.md)

| 查询入口 | 当前行为及扩展 |
| --- | --- |
| `axmol --help`、`axmol run --help` | 显示入口、启动参数、脚本使用方式及一条例子。查询帮助时直接退出，无需创建会话或初始化 GPU。 |
| `axmol help`、`axmol help measure distance` | 总览按用途列出内置命令。命令页显示语法、参数类型和默认值、有效范围、单位、结果及一条例子。未知命令提示最接近的合法名称，退出码为 2。 |
| 桌面 `ax help`、`ax help measure distance` | 从同一份共享描述获取内容，按桌面入口渲染例子。既有 `help` 继续列出当前桌面命令，并在新命令上线后指向 `ax help`。 |
| `help(scene.cmd)`、`help(scene.cmd.load)` | 预览包显示已交付方法的签名、参数、结果、异常和示例。自定义命令注册后可查询该会话中的名字、参数和帮助。 |

首批以载入、选择、着色三条命令作为样本。Rust 命令定义同时提供命令路径、简述、参数类型、必填项、默认值、可选值和单位等描述。CLI 和桌面用它生成帮助及无效参数提示。命令参考的语法表从同一来源生成，Python docstring 补充绑定专属的签名、返回类型和异常。CLI 的启动选项由对应入口定义。发布时检查命令参考、可调用命令和 Python 签名一致。

| 文档入口 | 内容 | 交付时机 |
| --- | --- | --- |
| 根 README 与 `docs/README.md` | README 提供安装或启动命令以及指向教程的入口。索引按已交付使用说明和设计计划分别链接。 | Python 预览安装通过后加入预览入口，正式安装说明随发行加入。 |
| `docs/user-guide/desktop-commands.md` | 桌面控制台、启动参数、视口与整窗 PNG 示例。 | 已建立，命令迁移时更新。 |
| [Python 快速开始](../../user-guide/python-quickstart.md) | 安装 wheel，示范独立会话、选择、着色、测距和 GPU 导出。 | 本地预览已交付。 |
| [AXMol 命令参考](../../user-guide/commands.md) | 逐条给出 `.axm` 命令、Python 对应方法、用法及返回值。 | 脚本、相机与导出命令已交付。 |

帮助测试核对命令列表完整、别名和参数默认值可用、未知帮助主题和参数错误有退出码、查询无需打开图形窗口。文档测试用仓库的 1CRN 样本，在源码目录之外安装 wheel，跑教程中的 Python 与 `.axm` 示例并比较选区计数。GPU 发布关卡执行出图示例并核对尺寸及分子像素。新增公开命令时一起提交命令描述、Python 文档和命令参考更新。

## 5. 实施顺序与验收

| 顺序 | 交付 | 验收 |
| --- | --- | --- |
| 1. 承接 CMD1（已完成） | `axmol-app` 库提供结构载入、命名选区、计数、着色和切帧。桌面复用导入和注册、选择解析与调色板。 | 1CRN 的 46 个 Cα 成员与全体 327 个原子的着色逐原子一致。回归覆盖切帧、追加、缺坐标成员、替换失效、坏文件及命令错误回滚。默认工作区测试与关闭 `desktop` feature 的应用测试通过。 |
| 2. Python 预览（已完成） | PyO3/maturin 构建 `Session` 和 `load/select/count/color/frame/distance`，交付 macOS arm64 wheel 和 sdist。 | 同一 wheel 在源码树外的 CPython 3.11.15 和 3.14.9 中通过测试，覆盖会话隔离、PDB 与 mmCIF 距离对照、切帧、失败回滚、导入诊断和帮助。 [安装回归](../../../python/tests/test_session.py) |
| 3. 命令脚本与帮助（已完成） | `.axm`、`axmol run/help`、`python -m axmol`、桌面 `ax`、`show/hide`、命令参考和教程。 | 1CRN 在三种入口选出相同的 46 个 Cα，测距为 3.793881 Å。macOS 原生窗口回归检查共享脚本显示和隐藏青色球体的像素变化。CPython 3.11 与 3.14 安装回归覆盖脚本相对路径、引号及报错停止。 |
| 4. 首版离屏 GPU（已完成） | 共享几何与 wgpu 渲染器，交付 `view fit`、`view projection` 和 `export png`。 | 1CRN 在 Metal 上通过透视 cartoon、正交青色球体、非对齐行宽、重复导出和错误诊断测试。macOS 原生窗口回归和两个 Python 版本的干净安装回归通过。 [脚本回归](../../../crates/axmol-app/tests/script_commands.rs) · [安装回归](../../../python/tests/test_session.py) |
| 5. 发布与扩展（发行准备中） | 首个公开版本覆盖步骤 1–4。之后根据 DOC1 接入结构导出与多对象会话，根据 JOB1 接入可取消的任务。后续可扩展用户命令注册、NumPy 坐标批量读出和可选桌面联动。 | macOS arm64 已从 sdist 重建，源码包和 wheel 均带 DSSP 与 InChI 声明。公开发行需确认分发名、项目许可并按实测结果标记平台支持。自定义命令覆盖实例隔离、重名和回调错误传播。 [分发构建与验收](python-release.md) |

CPython 3.11 起的常规解释器作为首版目标，优先验证 `abi3-py311`。wheel 仍按操作系统和架构构建。macOS arm64 先完成安装和 GPU 验证，Linux x86_64 和 Windows x64 分批核验 wheel、运行库和 GPU 后端。Linux wheel 按 maturin 的 manylinux 规则审计。各公开平台均在干净环境检查导入、脚本、中文/带空格路径与类型信息，并单列真实 GPU 验证覆盖。 [PyO3 ABI](https://pyo3.rs/main/building-and-distribution#py_limited_apiabi3abi3t) · [maturin 分发](https://www.maturin.rs/distribution)

工期粗估为 4–7 人周，按一名熟悉 Rust 和 wgpu 的开发者完成步骤 1–4、macOS 首个平台验收计算。先用 CMD1 的提取范围与第一个 wheel 构建校准工期。宽平台分发、DOC1/JOB1 和后续扩展另行估算。
