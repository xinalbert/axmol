# AXMol Python 包与命令计划

2026-12-05。对应 M5 的 `API1`。本文给出拟议接口、实施顺序和发布验收。命令示例用于评审契约，当前仓库尚未实现这些 Python 入口。

## 1. 可行性与首版目标

建议交付 `import axmol`、独立的 `Session`、`session.cmd` 方法，以及运行 AXMol 命令脚本的 `axmol run`。首版闭环是加载本地结构、命名选区、选择表示及着色、调整相机、测距并生成 PNG。项目使用自己的选择语法和 `.axm` 脚本。PyMOL 的 `pymol.cmd` 提供快捷命令，`pymol2.PyMOL` 支持多个独立实例及上下文管理，可借鉴这种调用方式。PyMOL 的 `.pml`、`.pse`、完整选择/设置兼容、Ray tracing 和 Python 嵌入式桌面窗口放在后续独立评估。 [PyMOL 命令模块](https://github.com/schrodinger/pymol-open-source/blob/46530027e68dcda561c2126c8e65be8e3102ccc5/modules/pymol/cmd.py) · [PyMOL 实例管理](https://github.com/schrodinger/pymol-open-source/blob/46530027e68dcda561c2126c8e65be8e3102ccc5/modules/pymol2/__init__.py#L537)

| 当前入口 | 对 Python 的影响 |
| --- | --- |
| `axmol-app` 库的 `Document`、场景选区、命名快照、对象与活动帧 | 可以复用现有身份和选择语义。`axmol-io` 在 `axmol-app` 中当前随 `desktop` 启用，需为无窗口入口接通结构导入。 [场景库](../../../crates/axmol-app/src/lib.rs) · [Cargo 特性](../../../crates/axmol-app/Cargo.toml) |
| 桌面 `run_command`，以及进行中的 CMD1 载入、选择和着色命令 | 类型化是现成的起点。下一步将应用操作从 `AxmolApp` 提到库层，使执行可以返回类型化结果和错误。 [桌面命令入口](../../../crates/axmol-app/src/main.rs) · [CMD1 进度](../../project-implementation-tracker/current.md) |
| wgpu renderer、可复制的颜色纹理、无 surface 的测试设备 | 提供离屏复用点。桌面纹理注册依赖 eframe，当前用户 PNG 走窗口合成与截图。离屏还需独立设备初始化、颜色读回、相机与输出契约。 [GPU 实现](../../../crates/axmol-app/src/gpu.rs) · [GPU 测试](../../../crates/axmol-app/src/gpu/tests.rs) · [桌面截图](../../../crates/axmol-app/src/capture.rs) |

## 2. Rust 与 Python 的边界

```text
桌面控件、控制台和脚本 ──────┐
Python Session.cmd ──────────┼─> Rust 类型化命令 ─> 应用会话 ─> Document
axmol run ─> .axm 解析器 ────┘                         │
                                             场景与相机快照
                                                       │
                                           桌面 GPU 或离屏 GPU
```

- 在 `axmol-app` 库增加会话执行入口。`Document` 管对象、帧及选区，应用会话管相机、样式与命令执行。文本入口负责解析，Python 参数直接构造同一类型化命令。渲染器读取场景快照。沿用 `axmol-core`、`axmol-io` 和 `axmol-select` 的数据及科学语义。提取时用同一 fixture 核对桌面当前选区、命名选区和场景选区的行为，明确每个新命令的作用域。
- 用 PyO3 把 Rust 包成进程内扩展，maturin 构建 wheel 和 sdist。新增 `crates/axmol-python` 作为薄绑定，包入口在根 `pyproject.toml`，`python/axmol/` 存放公开 API、CLI 和类型信息。绑定模块为 `axmol._native`，通过 `manifest-path`、`python-source` 和 `module-name` 定位。版本从绑定 crate 的发布版本派生。`axmol` CLI 通过 `[project.scripts]` 注册，`python -m axmol` 使用同一个入口。 [maturin 混合布局](https://www.maturin.rs/project_layout) · [PyO3 构建与分发](https://pyo3.rs/main/building-and-distribution)
- 每个 `Session` 持有自己的 Rust 状态。`with Session()` 管理生命周期，`close()` 可重复调用，关闭后调用返回明确错误。导入模块或创建会话时无需窗口和 GPU。首版命令同步返回，同一会话串行执行。纯 Rust 的导入、分析及读回可以释放 GIL，确保同会话操作的顺序，并在获取 Python 对象前释放 Rust 锁。 [PyO3 线程与锁](https://pyo3.rs/main/free-threading.html)
- GPU 在首次导出时初始化。先从可共享的 wgpu 层提取设备与目标纹理入口，用无 surface 的 adapter 创建同类渲染目标，沿用表示和相机，完成读回、行对齐、颜色空间和 PNG 编码。离屏尺寸以像素计，默认不含桌面控件。首版 `export png` 默认 GPU，设备不可用时返回可诊断错误。CPU 回退由现有桌面策略处理，离屏 CPU 支持单独按表示能力验收。

## 3. AXMol 命令契约

命令脚本用 UTF-8 `.axm`，每行一条命令，支持单双引号和整行 `#` 注释。带空格的路径和选择表达式使用引号，引号内只转义匹配的引号和反斜杠，允许用单引号保留路径中的双引号，用 `/` 表达可移植的路径。`.axm` 的相对路径以脚本目录为基准，直接调用以当前工作目录为基准。CLI 提供 `axmol help measure distance` 检索参数。内置脚本命令可通过桌面控制台的 `ax` 前缀调用，例如 `ax load "1crn.pdb" --name crambin`，便于逐条迁移同名桌面命令。

| `.axm` 命令 | Python `scene.cmd` | 结果及约定 |
| --- | --- | --- |
| `load PATH --name NAME` | `load(path, name=...)` | 新增对象，返回对象名、原子/帧统计和导入诊断。重名报错，显式 `--replace` / `replace=True` 才替换同名对象。 |
| `select NAME --expr EXPR` | `select(name, expr=...)` | 保存匹配成员，返回成员数。切帧和追加其他对象保留成员身份。重新执行 `select` 更新成员。 |
| `count --selection EXPR` | `count(selection=...)` | 返回选区成员数，包括在当前帧缺少坐标的成员。可传命名选区或表达式，默认 `all`。 |
| `show REP --selection EXPR`、`hide REP --selection EXPR` | `show(rep, selection=...)`、`hide(rep, selection=...)` | 添加或移除指定选区的表示。首批验收 `sticks`、`spheres` 和蛋白 `cartoon`。`cartoon` 按残基生效，纳入规则固化为测试。 |
| `color COLOR --selection EXPR` | `color(color, selection=...)` | 更新匹配原子的颜色，首版支持命名色、`r,g,b`（每分量 0–1）、`element` 和 `chain`。Python 的 RGB 用三元组。沿用各表示的颜色取样规则。 |
| `frame N --object NAME` | `frame(number, object_name=...)` | 为指定对象切换活动帧。公开帧号从 1 起计。越界时保留原帧。 |
| `measure distance --from EXPR --to EXPR` | `distance(start=..., end=...)` | 两端各匹配一个有坐标的场景原子，返回以 Å 计的普通场景距离。夹角、二面角和显式 PBC 可沿用后续验证的应用契约。 |
| `view fit --selection EXPR` | `fit(selection=...)` | 取当前帧内有坐标成员的包围范围来调整相机。PNG 出图前可显式调用。 |
| `export png PATH --width N --height N` | `png(path, width=..., height=...)` | 生成给定像素尺寸的 PNG，返回路径及实际后端。完整编码后替换目标文件。 |
| `export structure PATH --object NAME` | `export_structure(path, object_name=...)` | 扩展阶段复用 `axmol-io` 写出能力，文档按格式列出保留字段和帧范围。 |
| `session save PATH`、`session open PATH` | `save_session(path)`、`open_session(path)` | DOC1 完成后接入 `.axmol` 多对象往返，验证对象、帧、样式、选区及相机。 |

`--expr` 和 `--selection` 共用场景选择解析。其中 `chain` 对应作者链 ID，`resi` 对应作者残基编号，`label_resi` 对应标签残基编号。`object NAME` 可缩小到特定对象。新选区可替换同名选区，保留字禁止用作选区名。目前 `Document` 的冻结选区随场景版本失效，连切帧也会更新版本。首版应将命名成员按稳定对象、实例、原子身份重新验证，同时保留版本校验给派生结果。同名替换后，含旧对象成员的选区报告失效。回归覆盖切帧、追加、同名替换和成员缺坐标。 [AXMol 选择语法](../../../crates/axmol-select/src/lib.rs) · [场景选择执行](../../../crates/axmol-app/src/lib.rs)

单条命令先验证再提交。载入和导出错误包含路径及原因，选择错误包含表达式和可用的解析位置。Python 映射到 `AXMolError` 系列异常，CLI 报告失败退出码，桌面显示同一诊断。脚本失败时报文件名和行号并停止，之前成功执行的命令仍然生效。源代码入口共用命令定义与帮助元数据。

### 同一流程的两个入口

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

当前桌面控制台的 `help` 在 `main.rs` 中维护一份整页文本，覆盖控制台命令。桌面程序的启动参数与控制台语法分别由不同入口处理。当前操作和例子见桌面速查。 [桌面实现](../../../crates/axmol-app/src/main.rs) · [桌面命令速查](../../user-guide/desktop-commands.md)

| 查询入口 | 拟交付行为 |
| --- | --- |
| `axmol --help`、`axmol run --help` | 显示入口、启动参数、脚本使用方式及一条例子。查询帮助时直接退出，无需创建会话或初始化 GPU。 |
| `axmol help`、`axmol help measure distance` | 总览按用途列出内置命令。命令页显示语法、参数类型和默认值、有效范围、单位、结果及一条例子。未知命令提示最接近的合法名称，退出码为 2。 |
| 桌面 `ax help`、`ax help measure distance` | 从同一份共享描述获取内容，按桌面入口渲染例子。既有 `help` 继续列出当前桌面命令，并在新命令上线后指向 `ax help`。 |
| `help(scene.cmd)`、`help(scene.cmd.load)` | Python 显示实际签名、参数、返回值、会抛出的异常和适用示例。自定义命令注册后可查询该会话中的名字、参数和帮助。 |

首批以载入、选择、着色三条命令作为样本。Rust 命令定义同时提供命令路径、简述、参数类型、必填项、默认值、可选值和单位等描述。CLI 和桌面用它生成帮助及无效参数提示。命令参考的语法表从同一来源生成，Python docstring 补充绑定专属的签名、返回类型和异常。CLI 的启动选项由对应入口定义。发布时检查命令参考、可调用命令和 Python 签名一致。

| 文档入口 | 内容 | 交付时机 |
| --- | --- | --- |
| 根 README 与 `docs/README.md` | README 提供安装或启动命令以及指向教程的入口。索引按已交付使用说明和设计计划分别链接。 | Python 预览安装通过后加入预览入口，正式安装说明随发行加入。 |
| `docs/user-guide/desktop-commands.md` | 桌面控制台、启动参数、视口与整窗 PNG 示例。 | 已建立，命令迁移时更新。 |
| `docs/user-guide/python-quickstart.md` | 安装 wheel、创建两个独立会话、以 1CRN 跑 Python 和 `.axm` 等价流程。GPU 章节说明平台、输出尺寸，以及找不到 GPU 时的报错。 | 预览先提供载入、选择与测距，首版发布时补齐出图。 |
| `docs/user-guide/commands.md` | 按载入、选择、显示、测量、相机、导出组织。逐条给出 `.axm` 命令、Python 对应方法、用法以及返回值。链接选择语义、格式和会话规范。 | `axmol help` 接通时发布首批命令页，其余随功能加入。 |

帮助测试核对命令列表完整、别名和参数默认值可用、未知帮助主题和参数错误有退出码、查询无需打开图形窗口。文档测试用仓库的 1CRN 样本，在源码目录之外安装 wheel，跑教程中的 Python 与 `.axm` 示例并比较选区计数。GPU 发布关卡执行出图示例并核对尺寸及分子像素。新增公开命令时一起提交命令描述、Python 文档和命令参考更新。

## 5. 实施顺序与验收

| 顺序 | 交付 | 验收 |
| --- | --- | --- |
| 1. 承接 CMD1 | 把载入、选择和着色的类型化执行提到 `axmol-app` 库。保留桌面适配，增加无窗口调用路径。 | 同一 fixture 在桌面与 Rust 无窗口路径选择相同原子。无效表达式、重名、坏文件和替换失败均保留旧状态。`cargo test -p axmol-app --no-default-features` 与默认桌面测试通过。 |
| 2. Python 预览 | 加入 PyO3/maturin，完成 `Session` 和 `load/select/count/frame/distance`，先在 macOS arm64 构建 wheel。 | 在源码树外用干净虚拟环境安装 wheel。两个会话加载不同文件并分别切帧、选择、关闭。用 PDB 与 mmCIF fixtures 核对命名选区、距离和导入诊断。最低与最高声明支持的 CPython 版本使用同一 wheel 验证。 |
| 3. 命令脚本与帮助 | 完成 `.axm`、`axmol run/help`、桌面 `ax` 前缀和样式命令，交付命令参考与简明教程。 | 同一流程在 Python、CLI 及桌面新入口产生相同选区、对象、样式和错误结果。覆盖引号、脚本相对路径、坏参数、失败行号与退出码。通过帮助、参考文档和既有桌面脚本的回归。 |
| 4. 首版离屏 GPU | 复用 wgpu 表示与相机，补 `view fit` 和 `export png`。先验收 macOS Metal。若正交投影由 CAM1 提供，离屏复用同一投影实现。 | `1crn.pdb` 无窗口可生成 PNG。验证图片尺寸、背景、非背景像素范围、表示与色彩。用非对齐宽度覆盖行填充。重复出图不累积设备资源，无 adapter、无坐标或非法尺寸均有诊断。桌面整窗 PNG 路径通过原有测试。 |
| 5. 发布与扩展 | 首个公开版本覆盖步骤 1–4。之后根据 DOC1 接入结构导出与多对象会话，根据 JOB1 接入可取消的任务。后续可扩展用户命令注册、NumPy 坐标批量读出和可选桌面联动。 | 发布前检查项目名和发行许可，确认 sdist 含所需 workspace 源码，安装 wheel 跑通同一脚本。后续按各平台实测结果标记 GPU 支持。自定义命令覆盖实例隔离、重名和回调错误传播。 |

CPython 3.11 起的常规解释器作为首版目标，优先验证 `abi3-py311`。wheel 仍按操作系统和架构构建。macOS arm64 先完成安装和 GPU 验证，Linux x86_64 和 Windows x64 分批核验 wheel、运行库和 GPU 后端。Linux wheel 按 maturin 的 manylinux 规则审计。各公开平台均在干净环境检查导入、脚本、中文/带空格路径与类型信息，并单列真实 GPU 验证覆盖。 [PyO3 ABI](https://pyo3.rs/main/building-and-distribution#py_limited_apiabi3abi3t) · [maturin 分发](https://www.maturin.rs/distribution)

工期粗估为 4–7 人周，按一名熟悉 Rust 和 wgpu 的开发者完成步骤 1–4、macOS 首个平台验收计算。先用 CMD1 的提取范围与第一个 wheel 构建校准工期。宽平台分发、DOC1/JOB1 和后续扩展另行估算。
