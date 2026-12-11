# 源码布局

四个 Rust crate 共用仓库根目录的 virtual workspace 和 `Cargo.lock`。

| Crate | 职责 | 主要入口 |
| --- | --- | --- |
| [axmol-core](axmol-core/src/lib.rs) | 稳定身份、分子拓扑、坐标帧和晶胞 | `identity.rs`、`topology.rs`、`frame.rs`、`unit_cell.rs` |
| [axmol-io](axmol-io/src/lib.rs) | 格式适配、归一化结构、诊断和读写 | `file.rs` 路由文件，`export/` 写出结构，`gromacs/` 读取 GRO、TOP／ITP 和 TPR，`ligand/` 读取小分子及分子图。`trajectory/` 包含 XTC、TRR、DCD、AMBER 轨迹、磁盘索引和帧投影。 |
| [axmol-app](axmol-app/src/lib.rs) | 应用库和桌面程序 | 库侧由 `document.rs`、`select.rs` 和 `commands/` 提供场景与命令，`representation/`、`surface/`、`render_data.rs`、`gpu/` 和 `raster/` 提供共享绘制代码。 |
| [axmol-python](axmol-python/src/lib.rs) | PyO3 原生扩展 | `lib.rs` 注册 `axmol._native`，`session.rs` 管理会话入口，`commands.rs` 桥接应用命令，`reports.rs` 和 `error.rs` 转换返回值与异常。 |

## 在其他 Rust 项目中使用 I/O

在调用方的 `Cargo.toml` 添加 `axmol-io = { path = "path/to/axmol/crates/axmol-io" }`。构建自有拓扑时也可直接引用同一工作区的 `axmol-core`。

| 用途 | Rust 入口 | 格式与边界 |
| --- | --- | --- |
| 序列读写 | `import_fasta_file`、`import_fasta_text`、`export_fasta_file` | 多条 FASTA，支持 gzip。可用 `FastaRecord::new` 构建记录。 |
| 链序列提取 | `declared_chain_sequences`、`observed_chain_sequences`、`ChainSequence::to_fasta` | PDB SEQRES 或 mmCIF／BinaryCIF 聚合物字段可包含缺坐标位置。观察序列从拓扑识别聚合物。FASTA 中无法归并的组分写作 X。 |
| 分子标识和二维图 | `import_graph_file_cancellable`、`export_graph_file`、`MolecularGraphRecord::identifier`、`export_mdl_depiction` | SMILES 与 InChI 支持读写及转换。可表达的二维图可写成 V3000 MOL/SDF。 |
| 结构和生物组装 | `import_file`、`assembly_ids`、`expand_assembly`、`export_structure_frames`、`export_topology_frames` | 从 PDB、mmCIF、BinaryCIF 的源声明按指定帧展开组装。结构支持 PDB、mmCIF、MOL/SDF、MOL2、XYZ、PQR、PDBQT 写出。PDBQT 需要完整源 pose，PQR 需要部分电荷和原子半径。XYZ 只保留原子元素和坐标。 |
| 固定拓扑轨迹 | `attach_indexed_trajectory`、`load_frame`、`export_trajectory` | 索引读取 XTC、TRR、DCD、AMBER NetCDF 和 MDCRD。TRR 和 DCD 可逐帧写出，分开提供同一原子顺序的拓扑。TRR 保留时间与晶胞，缺时间写零。DCD 使用单精度坐标和等步长。 |

结构和轨迹的 Rust 帧索引从零开始，坐标以 Å 表示。组装定义和声明序列从源结构文件读取。结构写出保存展开后的坐标，文件声明和会话字段沿用各格式的支持范围。 [接口文档](axmol-io/src/lib.rs) · [往返示例](axmol-io/tests/standalone_io.rs)

### 为 AutoDock Vina 准备 PDBQT

`axmol_io::vina::Meeko` 调用已安装的 Meeko 来分配 AutoDock 原子类型、部分电荷和配体扭转树。配体使用带显式氢的单分子三维 SDF 或 MOL2。刚性受体使用重原子完整的单模型 PDB 或 ENT，残基构象和质子化方案由调用方确定。输入可带 `.gz`，输出为 Vina 可读取的未压缩 `.pdbqt`。 [Vina 官方流程](https://autodock-vina.readthedocs.io/en/latest/docking_basic.html) · [Meeko 配体输入](https://meeko.readthedocs.io/en/develop/lig_prep_basic.html) · [Meeko 受体模板](https://meeko.readthedocs.io/en/develop/rec_overview.html)

```rust
use axmol_io::vina::{Meeko, PreparationError};

fn prepare() -> Result<(), PreparationError> {
    let meeko = Meeko::default();
    meeko.prepare_ligand("ligand-3d-with-hydrogens.sdf", "ligand.pdbqt")?;
    meeko.prepare_rigid_receptor("receptor.pdb", "receptor.pdbqt")?;
    Ok(())
}
```

`Meeko::default()` 从 PATH 查找两个准备脚本，`Meeko::new(ligand_script, receptor_script)` 可指向指定 Python 环境。输出经 PDBQT 读入器检查后按原文写入，失败保留已有文件。 [Rust 接口](axmol-io/src/vina.rs)

单配体入口会拒绝含多条记录的 SDF 或 MOL2。遇到化合价错误，返回 RDKit 的原子索引和报错。可以按索引核对源结构的键级、形式电荷和显式氢。 [RDKit 化合价规则](https://www.rdkit.org/docs/RDKit_Book.html#valence-calculation-and-allowed-valences)

### 用 SMILES 模板修复配体

`axmol_io::repair_ligand_sdf("bad.sdf", "CCO", "repaired.sdf")?` 通过 Chematic 校验乙醇模板，匹配重原子连接，并转移键级和形式电荷。SDF 和模板需描述同一个连通分子，逐原子显式氢数量和同位素应与模板一致。存在多个匹配时，各匹配必须给出相同的修改结果。 [修复接口](axmol-io/src/ligand/repair.rs) · [Chematic SMARTS](https://docs.rs/crate/chematic-smarts/1.2.13)

当前接受闭壳层有机小分子的单条三维 SDF，可读写 `.sdf.gz`。原子顺序、三维坐标和 SDF 数据字段随修复结果写出。带显式立体标记的模板和 SDF 会报告错误。修复仅需 Rust 依赖，之后可用 Meeko 将修复后的 SDF 转成 PDBQT。

## 桌面源码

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
