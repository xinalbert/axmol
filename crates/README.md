# 源码布局

四个 Rust crate 共用仓库根目录的 virtual workspace 和 `Cargo.lock`。

| Crate | 职责 | 主要入口 |
| --- | --- | --- |
| [axmol-core](axmol-core/src/lib.rs) | 稳定身份、分子拓扑、坐标帧和晶胞 | `identity.rs`、`topology.rs`、`frame.rs`、`unit_cell.rs` |
| [axmol-io](axmol-io/src/lib.rs) | 格式适配、归一化结构、诊断和读写 | `file.rs` 路由文件，`export/` 写出结构，`gromacs/` 读取 GRO、TOP／ITP 和 TPR，`ligand/` 读取小分子及分子图。`trajectory/` 包含 XTC、TRR、DCD、AMBER 轨迹、磁盘索引和帧投影。 |
| [axmol-app](axmol-app/src/lib.rs) | 应用库和桌面程序 | 库侧由 `document.rs`、`select.rs` 和 `commands/` 提供场景与命令，`representation/`、`surface/`、`render_data.rs`、`gpu/` 和 `raster/` 提供共享绘制代码。 |
| [axmol-python](axmol-python/src/lib.rs) | PyO3 原生扩展 | `lib.rs` 注册 `axmol._native`，`session.rs` 管理会话入口，`commands.rs` 桥接应用命令，`reports.rs` 和 `error.rs` 转换返回值与异常。 |

桌面源码位于 [axmol-desktop-app](axmol-app/src/bin/axmol-desktop-app/main.rs)，使用同一包的应用库。

| 桌面模块 | 职责 |
| --- | --- |
| `main.rs`、`startup.rs`、`app.rs`、`window.rs` | 应用状态、启动参数、共用应用操作和 eframe 生命周期 |
| `commands/` | 类型化命令、控制台解析和分派、命令帮助与设置 |
| `interaction/` | 鼠标模式、选择、测量、标签和原子拖动 |
| `panels/` | 面板、原生与 egui 菜单、表示控件和颜色输入 |
| `tasks/` | 导入、导出、DSSP、播放和轨迹平滑任务 |
| `view/` | 视口输入与合成、拾取、截图、分子图、体数据和视频 |
| `workspace/`、`session/` | 对象树、桌面场景、撤销历史和会话持久化 |

`axmol-app` 默认启用 `desktop`。通过 `--no-default-features` 可构建 `axmol` 命令行和 `axmol_app::commands::Session`。桌面和 Python 均使用 `offscreen` feature 提供的 wgpu 绘制及 PNG 导出。

Rust 和 WGSL 位于所属 crate 的 `src/`。集成测试、测试数据和示例分别在 `tests/`、`tests/fixtures/` 和 `examples/`。桌面运行时演示数据在 `axmol-app/assets/`。架构边界和导航规则见 [架构设计](../docs/benchmark-grounded-method-research/rust-molecular-viewer/architecture.md)及[项目地图](../docs/project-implementation-tracker/project-map.md)。
