# AXMol Python 预览

Python 包使用 AXMol 的 Rust 会话，可以在脚本中加载本地结构、选择原子、着色、切帧、测距和导出 PNG。当前预览 wheel 面向 macOS arm64，兼容 CPython 3.11 起的常规解释器。所有命令都可无窗口运行。PNG 导出需要 wgpu 可用的图形设备。

## 构建和安装

在仓库根目录使用 Rust 工具链、Cargo 和 uv 构建 wheel。uv 可按需安装 CPython 3.11。

```sh
uv run --no-project --python 3.11 --with 'maturin>=1.9.3,<2' maturin build --release --out dist
uv venv --python 3.11 .venv
uv pip install --python .venv/bin/python dist/axmol-0.1.0-cp311-abi3-macosx_11_0_arm64.whl
```

已有 wheel 时，可在相应 Python 环境中用 `pip install` 安装该文件。

## 加载、选择和测距

从仓库根目录运行示例。两个会话各自持有对象、命名选区和当前帧，退出 `with` 时释放。两个文件中的 A 链各有 46 个 Cα 原子。

```python
from pathlib import Path

from axmol import Session

fixtures = Path("crates/axmol-io/tests/fixtures/rcsb")
with Session() as pdb, Session() as cif:
    report = pdb.cmd.load(fixtures / "1crn.pdb", name="crambin")
    cif.cmd.load(fixtures / "1crn.cif", name="crambin")

    pdb.cmd.select("trace", expr="chain A and name CA")
    print(report.name, pdb.cmd.count(selection="trace"))
    print(cif.cmd.count(selection="chain A and ca"))
    pdb.cmd.color("cyan", selection="trace")

    start = "chain A and resi 1 and name CA"
    end = "chain A and resi 2 and name CA"
    print(pdb.cmd.distance(start=start, end=end))
    print(cif.cmd.distance(start=start, end=end))
```

- `load` 返回对象名、原子数、键数、帧数、记录数和导入诊断。默认用文件名作为对象名。设置 `replace=True` 可以替换同名对象。
- `select` 保存当时的原子成员。切帧保留成员，替换成员所属的对象后需要重新选择。直接传给 `count`、`color` 或 `distance` 的表达式在执行时求值。
- `show("cartoon", selection="chain A")` 为 A 链打开 cartoon。`show` 和 `hide` 支持 `sticks`、`spheres` 和 `cartoon`，选区默认 `all`。`cartoon` 按整残基应用。
- `color` 支持颜色名、`"chain"`、`"element"` 和 0–1 范围的 RGB 元组。默认选择所有原子。
- `frame(2, object_name="ensemble")` 切换多帧对象的当前帧。帧号从 1 开始。
- `distance` 在场景坐标中计算笛卡尔距离，返回 Å。每端需要唯一匹配一个在当前帧有坐标的原子。

用 `help(Session)` 查询会话方法，在会话内用 `help(pdb.cmd.distance)` 查看参数和示例。可以捕获 `axmol.AXMolError` 统一处理命令错误，也可以按 `LoadError`、`SelectionError`、`ColorError`、`FrameError`、`MeasurementError` 和 `SessionClosedError` 分别处理。

## 编辑结构

以下示例载入一个结构副本，在 B 链创建残基，添加原子、修改坐标，再按选择删除整个残基。编辑方法返回对象当前的 `(原子数, 残基数)`，坐标单位为 Å。

```python
from pathlib import Path

from axmol import Session

source = Path("crates/axmol-io/tests/fixtures/rcsb/1crn.pdb")
with Session() as scene:
    scene.cmd.load(source, name="sample")
    residue = "chain B and resi 101"
    scene.cmd.add_residue(
        "sample", chain="B", number=101, name="GLY", atom_name="CA",
        element="C", position=(20.0, 10.0, 5.0),
    )
    scene.cmd.add_atom(
        "sample", selection=residue, name="N", element="N",
        position=(18.0, 10.0, 5.0),
    )
    scene.cmd.set_atom(
        "sample", selection=f"{residue} and name CA", position=(20.5, 10.0, 5.0),
    )
    pair = f"{residue} and name CA+N"
    scene.cmd.add_bond("sample", selection=pair, order="single")
    scene.cmd.set_bond("sample", selection=pair, order="double")
    scene.cmd.delete_bond("sample", selection=pair)
    scene.cmd.rename_residue("sample", selection=residue, name="ALA")
    scene.cmd.delete_atoms("sample", selection=f"{residue} and name N")
    scene.cmd.delete_residues("sample", selection=residue)
    scene.cmd.delete_object("sample")
```

新增原子要求单帧记录。多帧内嵌记录中，原子名称和元素更改、残基改名、键的修改及删除操作应用于共享拓扑，坐标更改应用于当前帧。附加轨迹的记录和 PDBQT 记录不支持这些编辑。命名选区保留仍在结构中的原子。键编辑要求在指定对象中恰好选中两个原子，支持 `single`、`double`、`triple` 和 `aromatic`。 [桌面命令与编辑范围](desktop-commands.md#编辑结构)

## 无窗口导出 PNG

```python
from pathlib import Path

from axmol import Session

source = Path("crates/axmol-io/tests/fixtures/rcsb/1crn.pdb")
with Session() as scene:
    scene.cmd.load(source)
    scene.cmd.color("cyan", selection="chain A")
    scene.cmd.projection("orthographic")
    scene.cmd.fit(selection="chain A")
    report = scene.cmd.png("crambin.png", width=641, height=480)
    print(report.path, report.width, report.height, report.backend)
```

`fit()` 使用当前帧中所选原子的坐标，导出时按图像宽高比取景。切帧后可以重新调用 `fit()`。省略 `fit()` 时自动对所有对象取景，默认使用透视投影。PNG 的空白区域透明，最大 16,777,216 像素，单边尺寸受图形设备限制。成功编码后替换目标文件。取景失败抛出 `ViewError`，选择语法错误抛出 `SelectionError`，GPU 或导出失败抛出 `ExportError`。

## 运行 `.axm` 脚本

把下列内容保存为 `crambin.axm`，与示例的 `1crn.pdb` 放在同一目录。每行一条命令，支持整行 `#` 注释。脚本中的相对路径从脚本所在的目录解析。

```text
load "1crn.pdb" --name crambin
select trace --expr "object crambin and chain A and ca"
count --selection trace
hide cartoon --selection "object crambin"
show spheres --selection trace
color cyan --selection trace
measure distance --from "trace and resi 1" --to "trace and resi 2"
view projection orthographic
view fit --selection trace
export png crambin.png --width 641 --height 480
```

在安装 wheel 的环境中运行。脚本输出 46 个匹配原子及 `3.793881 Å` 的距离，并在脚本目录写入 `crambin.png`。

```sh
axmol run crambin.axm
python -m axmol run crambin.axm
axmol help measure distance
```

脚本遇到错误时报告文件与行号并停止，保留已执行的命令。CLI 用退出码 `2` 表示命令参数或引号错误，用 `1` 表示读取或执行失败。带空格的对象名可写成 `--expr 'object "crambin copy" and ca'`。 [命令参考](commands.md)
