# AXMol

使用 Rust 构建的分子三维可视化桌面项目，逐步实现 PyMOL 风格的分子显示、选择、命令和科研交互。

当前已建立架构、实施路线和开发规范，并完成零依赖 Rust workspace、`axmol-core` 数据模型、`axmol-io` 的 PDB/基础 mmCIF 导入，以及 `axmol-select` 的静态 topology 选择。mmCIF adapter 当前覆盖 `_atom_site`、`_cell` 与 `_struct_conn`，不等同于完整 CIF 语义或无损写出；选择当前不含空间、对象或命名语义，桌面应用、命令和渲染器尚未实现。源码统一放在 `crates/`。

- [开发与 agent 规则](AGENTS.md)
- [源码布局](crates/README.md)
- [项目文档](docs/README.md)
- [架构评估](docs/benchmark-grounded-method-research/rust-molecular-viewer/architecture.md)
- [实施路线与验收](docs/benchmark-grounded-method-research/rust-molecular-viewer/implementation-plan.md)
- [文献与参考源码](docs/benchmark-grounded-method-research/rust-molecular-viewer/references.md)
- [当前进度](docs/project-implementation-tracker/current.md)

拟采用 egui + 独立 wgpu renderer，先验证 eframe 宿主。依赖版本、解析器与性能在 M0 的后续原型中核实。
