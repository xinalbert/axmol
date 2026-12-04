# AXMol

使用 Rust 构建的分子三维可视化桌面项目，逐步实现 PyMOL 风格的分子显示、选择、命令和科研交互。

Cargo workspace 的四个包位于 `crates/`。`axmol-app` 同时提供领域库和桌面程序 `axmol-desktop-app`。桌面支持 PDB、基础 mmCIF、SDF/MOL 和 MOL2 导入，通过 wgpu 绘制球棒、线框、蛋白 cartoon 和 ribbon，并支持原子与残基拾取、测距和 PNG 导出。领域库提供文档与场景选择模型。[文件支持范围](docs/benchmark-grounded-method-research/rust-molecular-viewer/implementation-plan.md#file-format-expansion)

- [开发与 agent 规则](AGENTS.md)
- [源码布局](crates/README.md)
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

**Representation** 面板提供 GPU 分子表面，默认类型为 VdW。可用 `show surface, chain A` 为 A 链开启表面，再用 `surface_mode sas` 或 `surface_mode ses` 切换类型。SAS 和 SES 使用 1.4 Å 探针。三种类型都支持 `surface_display solid` 和 `surface_display wireframe`，VdW 与 SAS 还支持 `dots`。网格间距 `surface_spacing` 默认为 0.5 Å，可设为 0.25 到 1.0 Å，透明度 `surface_opacity` 可设为 0.05 到 1.0。表面模式及适配器要求见[表面计划与验收](docs/benchmark-grounded-method-research/rust-molecular-viewer/gpu-representation-plan.md#表面类型预算与透明)。

```text
show surface, chain A
surface_mode sas
set surface_spacing 0.25
surface_display wireframe
surface_display dots
set surface_dot_spacing 1.5
set surface_opacity 0.5
```

在 **Load** 面板输入文件路径，或通过 `--open` 打开。支持 `.gz` 压缩输入。多记录文件可用侧栏 **Record** 或控制台的 `record 2` 切换；多模型结构可用 `frame 2` 切帧。控制台的 `properties` 显示 SDF 数据字段，`atoms` 显示可用的电荷和源原子类型。

桌面控制台的 `save view.png`、`png view.png` 和 **Save PNG** 按钮按实际显示尺寸导出分子视口，包括选择高亮和测量文字。`--screenshot` 保存含侧栏的完整窗口。两种输出都取自 eframe 合成的画面，需要可绘制的桌面窗口。以下命令在同一帧保存两张图。

```sh
cargo run --locked -p axmol-app -- --run "dist 0 1" --run "save view.png" --screenshot window.png
```

单独测试领域库可运行 `cargo test --locked -p axmol-app --no-default-features --lib`。其他包只使用库时，可在依赖声明中设置 `default-features = false`。
