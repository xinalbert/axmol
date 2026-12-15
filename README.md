# AXMol

使用 Rust 构建的分子三维可视化桌面项目，逐步实现 PyMOL 风格的分子显示、选择、命令和科研交互。

Cargo workspace 的六个包位于 `crates/`。`axmol-app` 同时提供领域库和桌面程序 `axmol-desktop-app`，`axmol-select` 提供可独立使用的原子和残基选择。桌面支持 PDB、基础 mmCIF、SDF/MOL、MOL2 和 GRO 单快照导入，通过 wgpu 绘制球棒、线框、蛋白 cartoon 和 ribbon，并支持原子与残基拾取、测距和 PNG 导出。领域库提供文档与场景选择模型。[文件支持范围](docs/benchmark-grounded-method-research/rust-molecular-viewer/implementation-plan.md#file-format-expansion)

- [开发与 agent 规则](AGENTS.md)
- [源码布局与桌面模块导航](crates/README.md)
- [项目文档](docs/README.md)
- [架构评估](docs/benchmark-grounded-method-research/rust-molecular-viewer/architecture.md)
- [实施路线与验收](docs/benchmark-grounded-method-research/rust-molecular-viewer/implementation-plan.md)
- [文献与参考源码](docs/benchmark-grounded-method-research/rust-molecular-viewer/references.md)
- [当前进度](docs/project-implementation-tracker/current.md)

从仓库根目录启动桌面或运行桌面自检。

```sh
cargo run --locked -p axmol-app
cargo run --locked -p axmol-app -- --selftest
```

桌面默认使用 wgpu 绘制分子。可加 `--cpu-viewport` 显式启用 CPU 回退，排查渲染差异。

在视口拖动可像 PyMOL 默认轨迹球一样旋转分子。靠近中心拖动会翻转视角，沿外缘拖动会绕屏幕轴滚转，旋转可以连续越过正上方和正下方。用滚轮缩放，或用控制台 `view top` 等命令切换预设视角。

蛋白 cartoon 使用 PDB/mmCIF 文件的二级结构注释。使用 **Representation** 面板切换，或在控制台执行以下命令，显示 A 链 cartoon 和配体 sticks。Cα-only 数据使用 `show ribbon`。CPU 回退显示球棒和线框。

```text
hide everything
show cartoon, chain A
show sticks, ligand
```

用 `show putty, chain A` 按当前帧 Cα 的 B-factor 显示粗细可变的蛋白主链。较大的 B-factor 对应较粗的管径。 [半径规则与验收](docs/benchmark-grounded-method-research/rust-molecular-viewer/gpu-representation-plan.md#7c-putty)

标准 DNA/RNA 也使用 `show cartoon, chain A`。显示按链分段的主链、碱基支杆和底板，点击可拾取残基。 [核酸规则与验收](docs/benchmark-grounded-method-research/rust-molecular-viewer/gpu-representation-plan.md#7c-核酸-cartoon)

**Representation** 面板提供 VdW、SAS、SES 和 Gaussian GPU 表面。用 `show surface, chain A` 为 A 链开启表面，再用 `surface_mode` 切换类型。四种类型均支持实体和网格线，VdW 与 SAS 还支持点。用 `surface_spacing` 调整网格间距，用 `surface_opacity` 调整透明度。 [表面参数与适配器要求](docs/benchmark-grounded-method-research/rust-molecular-viewer/gpu-representation-plan.md#表面类型预算与透明)

```text
show surface, chain A
surface_mode sas
set surface_spacing 0.25
surface_display wireframe
surface_display dots
set surface_dot_spacing 1.5
set surface_opacity 0.5
```

用 `surface_mode gaussian` 显示密度等值面。`set gaussian_radius_scale 0.60` 设置原子密度的宽度比例，`set gaussian_isovalue 0.20` 设置等值。提高等值会缩小密度表面的包围范围。 [Gaussian 参数与验收](docs/benchmark-grounded-method-research/rust-molecular-viewer/gpu-representation-plan.md#10d-gaussian)

用 **Representation → Color by scalar** 按选区内的 B-factor、占有率或部分电荷着色。控制台可用 `color b_factor 10 50` 指定范围。没有选区时应用到整个结构。选区高亮可用 `unselect` 清除。 [标量着色规则](docs/benchmark-grounded-method-research/rust-molecular-viewer/gpu-representation-plan.md#10d-原子标量着色)

在 **Load** 面板输入文件路径，或通过 `--open` 打开。支持 `.gz` 压缩输入。多记录文件可用侧栏 **Record** 或控制台的 `record 2` 切换；多模型结构可用 `frame 2` 切帧。控制台的 `properties` 显示 SDF 数据字段，`atoms` 显示可用的电荷和源原子类型。

先打开与轨迹原子顺序一致的 GRO 或 PDB，再在 **Load** 面板输入 `.xtc`、`.trr`、`.dcd`、AMBER NetCDF（`.nc`）或 AMBER ASCII（`.mdcrd`）路径并点 **Attach trajectory**。控制台可用 `attach_xtc "trajectory.xtc"`、`attach_trr "trajectory.trr"`、`attach_dcd "trajectory.dcd"`、`attach_netcdf "trajectory.nc"` 或 `attach_mdcrd "trajectory.mdcrd"`。用侧栏播放按钮或 `play 12` 播放，用 `pause` 暂停，用 **Frame** 或 `frame 2` 跳帧。侧栏显示源文件提供的步号和时间。 [轨迹支持范围](docs/benchmark-grounded-method-research/rust-molecular-viewer/implementation-plan.md#file-format-expansion)

用 **Load → Add** 或 `append second.pdb` 将另一份结构加入同一视口。`objects` 列出对象 ID，`object 1` 切换活动对象。测量和分子表面以活动对象为范围。

用 `export_structure model.pdb` 导出活动记录的当前帧，或用 `--frame 2` 指定帧。`export_structure --all-frames --selected models.cif.gz` 将同一选区应用到活动记录的全部帧。写出支持 PDB、mmCIF、MOL2、MOL 和 SDF，后缀可加 `.gz`。导入 SDF 后，可用 `export_structure ligand.mol` 保存当前分子，或用 `export_structure --all-records ligands.sdf.gz` 保存文件中的全部分子与数据项。 [结构写出字段与限值](docs/benchmark-grounded-method-research/rust-molecular-viewer/implementation-plan.md#structure-and-session-save)

用 `save_session "work.axmol"` 保存一个源文件的内嵌结构、全部已导入帧和当前工作视图，用 `open_session "work.axmol"` 恢复。桌面的 **Load** 面板可输入同一路径并使用 **Save session** 或 **Open**。原结构文件移走后仍可重开。保存前需关闭当前 OpenDX 体数据。 [AXMol 会话格式](docs/benchmark-grounded-method-research/rust-molecular-viewer/session-format.md)

绑定 XTC 后，可用 **Save linked session** 或 `save_session --external-xtc "work.axmol"` 链接大型轨迹。搬迁时保持会话和 XTC 的相对目录关系。

在 **Measurements** 面板选类型、输入名称，再点 **Pick atoms** 按序拾取。控制台也可用 `measure bend angle 0 1 2` 或 `measure torsion dihedral 0 1 2 3` 创建命名测量，原子索引从 0 开始。`measure list` 显示活动帧上的数值，`measure delete bend` 删除指定测量。`undo` 或面板的撤销按钮可恢复上一次表示开关、局部表示掩码或命名测量编辑。命名测量随 `.axmol` 会话保存。

用 `open map.dx` 加载规则 OpenDX 标量网格，在 **Volume** 面板或用 `volume level 1.5` 调整等值。对于已知为 APBS 电势的地图，可用 `volume unit kBT/e` 标注单位。地图与分子共享空间坐标，点击等值面可查看场名和等值。 [OpenDX 支持范围](docs/benchmark-grounded-method-research/rust-molecular-viewer/gpu-representation-plan.md#10d-opendx-体数据)

使用 **File → Export Image** 或 `export_image` [导出图片](docs/user-guide/desktop-commands.md)，支持 PNG、JPEG、TIFF、SVG 和 PDF。`png view.png` 按实际显示尺寸导出分子视口，包括选择高亮和测量文字。`--screenshot` 保存含侧栏的完整窗口，默认保留当前应用的焦点。加上 `--capture-foreground` 可激活 AXMol 窗口，避免被遮挡。以下命令从同一帧保存两张图。

```sh
cargo run --locked -p axmol-app -- --capture-foreground --run "dist 0 1" --run "png view.png" --screenshot window.png
```

其他 Rust 项目可直接使用 `axmol-select` 筛选原子与残基，使用 `axmol-core` 查询规范化键。 [独立调用示例](crates/README.md#在其他-rust-项目中选择编辑和查键)

Rust 调用者可使用 `axmol_app::commands::Session` 加载结构、保存和计数选区、着色、切帧和测距。依赖声明中使用 `default-features = false` 可关闭桌面依赖。运行 `cargo test --locked -p axmol-app --no-default-features` 验证无窗口用法。 [Rust 示例与回归](crates/axmol-app/tests/session_commands.rs)

Python 预览包通过 `from axmol import Session` 调用同一会话。macOS arm64 可构建适用于 CPython 3.11 及以上版本的 wheel。 [安装与示例](docs/user-guide/python-quickstart.md)
