# AXMol

使用 Rust 构建的分子三维可视化桌面项目，逐步实现 PyMOL 风格的分子显示、选择、命令和科研交互。

Cargo workspace 的四个包位于 `crates/`，每个包的 Rust 源码位于各自的 `src/`。`axmol-app` 同时提供领域库和桌面程序 `axmol-desktop-app`。桌面程序通过 `axmol-io` 导入 PDB/基础 mmCIF，通过 `axmol-select` 解析选择表达式，通过 wgpu 绘制球棒和线框，支持原子拾取、测距和 PNG 导出。领域库提供文档与场景选择模型。mmCIF 导入覆盖 `_atom_site`、`_cell` 和 `_struct_conn`，公开回归样本为 RCSB 1CRN。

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

桌面控制台的 `save view.png`、`png view.png` 和 **Save PNG** 按钮按实际显示尺寸导出分子视口，包括选择高亮和测量文字。`--screenshot` 保存含侧栏的完整窗口。两种输出都取自 eframe 合成的画面，需要可绘制的桌面窗口。以下命令在同一帧保存两张图。

```sh
cargo run --locked -p axmol-app -- --run "dist 0 1" --run "save view.png" --screenshot window.png
```

单独测试领域库可运行 `cargo test --locked -p axmol-app --no-default-features --lib`。其他包只使用库时，可在依赖声明中设置 `default-features = false`。
