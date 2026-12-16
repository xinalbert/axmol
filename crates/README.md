# 源码布局

六个 Rust crate 共用仓库根目录的 virtual workspace 和 `Cargo.lock`。

| Crate | 职责 | 主要入口 |
| --- | --- | --- |
| [axmol-core](axmol-core/src/lib.rs) | 稳定身份、分子拓扑、坐标帧和晶胞 | `topology.rs` 的层级遍历、`bond_graph.rs` 的成键邻居、`frame.rs` 的坐标帧 |
| [axmol-select](axmol-select/src/lib.rs) | 单拓扑选择与单帧空间查询 | 表达式、拓扑绑定的 `AtomSet`、`byres` 和 `NeighborSearch` |
| [axmol-analysis](axmol-analysis/src/lib.rs) | 单帧结构分析 | DSSP 蛋白二级结构、逐原子 SASA 及残基和链汇总、[残基间互作候选](axmol-analysis/src/interactions.rs) |
| [axmol-io](axmol-io/src/lib.rs) | 格式适配、归一化结构、诊断和读写 | `file.rs` 路由文件，`export/` 写出结构，`gromacs/` 读取 GRO、TOP／ITP 和 TPR，`ligand/` 读取小分子及分子图。`trajectory/` 包含 XTC、TRR、DCD、AMBER 轨迹、磁盘索引和帧投影。 |
| [axmol-app](axmol-app/src/lib.rs) | 应用库和桌面程序 | `document.rs` 和 `commands/` 提供场景与命令，`axmol_app::select` 继续导出 `axmol-select`。表示及绘制位于 `representation/`、`surface/`、`render_data.rs`、`gpu/` 和 `raster/`。 |
| [axmol-python](axmol-python/src/lib.rs) | PyO3 原生扩展 | `lib.rs` 注册 `axmol._native`，`session.rs` 管理会话入口，`commands.rs` 桥接应用命令，`reports.rs` 和 `error.rs` 转换返回值与异常。 |

## 在其他 Rust 项目中选择、编辑和查键

在调用方的 `Cargo.toml` 使用路径依赖。已有内存拓扑的程序只需 `axmol-select`，直接构建拓扑或引用 `BondOrder` 等类型时可另外声明 `axmol-core`。读取文件和编辑导入记录时加入 `axmol-io`。

```toml
[dependencies]
axmol-select = { path = "path/to/axmol/crates/axmol-select" }
axmol-io = { path = "path/to/axmol/crates/axmol-io" }
```

```rust
use axmol_io::{RecordEdit, import_file};
use axmol_select::{evaluate_selection, parse_selection};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let result = import_file("structure.cif")?;
    let structure = result.structures().first().ok_or("no structure records")?;
    let topology = structure.topology();
    let expression = parse_selection("byres (chain A and resi 10 and name CA)")?;
    let atoms = evaluate_selection(topology, &expression)?;
    let residues = atoms.residue_keys(topology)?;
    let keys: Vec<_> = atoms.atom_keys(topology)?.collect();
    println!("{} atoms in {} residues", keys.len(), residues.len());
    for bond in topology.bonds() {
        if atoms.contains_atom(topology, bond.atom_a())?
            && atoms.contains_atom(topology, bond.atom_b())?
        {
            println!("{:?} {:?} {:?}", bond.kind(), bond.order(), bond.source());
        }
    }
    if !residues.is_empty() {
        let edited = structure.edited(0, RecordEdit::DeleteResidues(&residues))?;
        println!("{} atoms after deletion", edited.structure.topology().atom_count());
    }
    Ok(())
}
```

`chain` 和 `resi` 使用作者编号，`label_resi` 使用标签残基编号。`byres` 按稳定残基身份扩展。命名选区、对象以及距离表达式由应用层场景求值。按两个原子键查连接可用 `Topology::bond_between(a, b)`，两种端点顺序等价。键级可为 `Unknown`，连接类型可为共价或配位，来源字段记录文件、组分字典或几何推断。查询范围是拓扑已存储的键，桌面显示时才推断的连接不在其中。编辑返回新记录，后续查询使用新记录的拓扑和原子键。 [选择 API](axmol-select/src/lib.rs) · [拓扑 API](axmol-core/src/topology.rs) · [记录编辑](axmol-io/src/structure_edit.rs)

### 查询结构层级和配体邻域

`Topology::residues_in_chain` 和 `atoms_in_residue` 按拓扑顺序遍历。`residues_by_author_id(chain, "42", Some("A"))` 精确匹配编号与插入码。`atoms_in_conformer` 返回共享原子及指定 altloc 的原子，例如 `Some("A")`。`CoordinateFrame::position_by_key` 用稳定原子键取坐标。 [层级 API](axmol-core/src/topology.rs) · [坐标帧](axmol-core/src/frame.rs)

调用方在上一节的 Cargo 依赖中加上 `axmol-core = { path = "path/to/axmol/crates/axmol-core" }`。下面的程序接收输入文件、配体表达式、周围原子的表达式和输出文件，导出配体及距离它 5 Å 内的整残基。

```rust
use axmol_core::BondGraph;
use axmol_io::{export_structure_file, import_file};
use axmol_select::{AtomSet, NeighborSearch, evaluate_selection, parse_selection};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [input, ligand_expr, environment_expr, output] = args.as_slice() else {
        return Err("usage: pocket INPUT LIGAND_EXPR ENVIRONMENT_EXPR OUTPUT".into());
    };
    let imported = import_file(input)?;
    let structure = imported.structures().first().ok_or("no structure records")?;
    let topology = structure.topology();
    let frame = structure.load_frame(0)?;
    let ligand = evaluate_selection(topology, &parse_selection(ligand_expr)?)?;
    let environment = evaluate_selection(topology, &parse_selection(environment_expr)?)?
        .difference(&ligand)?;
    if ligand.is_empty() {
        return Err("ligand selection is empty".into());
    }

    let graph = BondGraph::new(topology);
    for atom in ligand.atom_keys(topology)? {
        for (neighbor, bond) in graph.neighbors(atom).into_iter().flatten() {
            if atom < neighbor && ligand.contains_atom(topology, neighbor)? {
                println!("{atom} – {neighbor}: {:?} {:?}", bond.order(), bond.source());
            }
        }
    }

    let search = NeighborSearch::new(topology, &frame)?;
    let contacts = search.contacts_between(&ligand, &environment, 5.0)?;
    let neighbors = AtomSet::from_atom_keys(topology, contacts.iter().map(|hit| hit.second))?
        .expand_residues(topology)?;
    let mask = ligand.union(&neighbors)?.to_mask(topology)?;
    let atoms = export_structure_file(structure, 0, Some(&mask), output)?;
    println!("wrote {atoms} atoms to {output}");
    Ok(())
}
```

`BondGraph::connected_components` 可遍历全部已存储的键，或只按指定连接类型分组。孤立原子各自成组。`NeighborSearch` 在指定帧使用笛卡尔距离，单位是 Å，包含截止距离上的原子并跳过缺坐标原子。原子接触去除重复对和同一残基内互斥的 altloc 对。残基接触返回各对的最短原子距离。每个坐标帧可复用一个索引。 [键图](axmol-core/src/bond_graph.rs) · [空间查询](axmol-select/src/spatial.rs)

### 测量坐标和叠合结构

`axmol_core::geometry` 提供笛卡尔距离、夹角、有符号二面角和刚体最小二乘叠合。距离和 RMSD 用 Å，角度用度。叠合接收调用方已经匹配好的 `PointPair`，至少需要三对能确定旋转的坐标。已有对应原子键时，可用 `CoordinateFrame::position_by_key` 提取坐标。

```rust
use axmol_core::geometry::{PointPair, superpose};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mobile = [[0.0, 0.0, 0.0], [3.0, 0.0, 0.0], [0.0, 4.0, 0.0]];
    let pairs = mobile.map(|[x, y, z]| PointPair {
        mobile: [x, y, z],
        target: [9.0 - y, x - 2.0, z + 4.0],
    });
    let fit = superpose(&pairs)?;
    println!("RMSD {:.6} Å over {} pairs", fit.rmsd, fit.pairs);
    println!("R = {:?}, t = {:?}", fit.transform.rotation(), fit.transform.translation());
    Ok(())
}
```

`RigidTransform::apply_to_frame` 返回更新后的帧，保留缺坐标标记、占有率、时间和原晶胞参考轴。`refine_superposition` 可按 Å 截止距离剔除离群点并重新拟合。桌面的 `align` 先配对蛋白链，再调用相同的拟合接口。 [测量 API](axmol-core/src/geometry.rs) · [拟合 API](axmol-core/src/geometry/superposition.rs)

### 计算 DSSP 和溶剂可及面积

使用 `interactions::calculate(topology, frame, included, cancelled)` 计算单帧笛卡尔互作，不使用 PBC。`included` 用于选择构象，请保留完整残基、氢、水和金属位点周围的配位原子。调用 `report.between(topology, &left, &right)?` 可按两组 `AtomKey` 查询互作，基团中任一原子匹配即可，水桥按两端匹配。切帧或改变构象后重新计算。

`report.interactions` 包含 `Accepted` 与 `Uncertain`，仅需通过全部已实现判据的结果时按 `Status::Accepted` 过滤。`calculate_detailed` 另返回 8 Å 内的重原子接触、常见供体缺氢候选及 `decisions`。后者包含缺氢支持的待定水桥、被拒绝的二硫键和金属几何候选，不是所有排除项的完整日志。`features::perceive` 返回电荷组、烷基组及芳香环系。金属位点和配位腿共享 `site_fit`，提供配位数、理想几何和角度 RMS（度）。

默认规则参照 AX Inter `8c85e4d` 的 `config.py` 和 `interactions/`。使用标准残基名与输入共价拓扑识别基团，非标准芳环需显式芳香键。仅按残基名推断的电荷及阴离子–π 保持待定。缺失键或部分掩码会改变分组和几何判定。结果不表示结合能，尚未验证与 RDKit 特征感知的全量一致性。

添加 `axmol-analysis = { path = "path/to/axmol/crates/axmol-analysis" }`。已有拓扑和坐标的程序可直接调用分析函数。以下示例另用 `axmol-io` 读入结构文件。

```rust
use std::sync::atomic::AtomicBool;

use axmol_analysis::{dssp, sasa};
use axmol_io::import_file;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: analyze STRUCTURE")?;
    let imported = import_file(path)?;
    let record = imported.structures().first().ok_or("no structure records")?;
    let topology = record.topology();
    let frame = record.load_frame(0)?;
    let cancelled = AtomicBool::new(false);
    let ss = dssp::calculate(topology, &frame, record.chain_terminations(0), &cancelled)?;
    let area = sasa::calculate(topology, &frame, None, sasa::SasaOptions::default(), &cancelled)?;

    println!("DSSP assigned {} residues", ss.assigned_count());
    for (key, area) in area.residues() {
        if let Some(dssp::ResidueState::Complete { code, .. }) = ss.state(key) {
            println!("{key}\t{}\t{area:.2} Å²", code.as_char());
        }
    }
    println!("total {:.2} Å²", area.total());
    Ok(())
}
```

DSSP 使用一帧的 N、Cα、C、O 坐标，按残基返回原码、所用 altloc 或缺失主链状态。SASA 默认使用 1.4 Å 探针和每原子 960 个采样方向，结果以 Å² 表示。若同一残基的参与原子含多个 altloc，请传入包含共享原子及一个指定构象的掩码。这个掩码同时决定参与遮挡和报告的原子。使用自定义半径，或仅限制报告范围时，可调用 `sasa::calculate_spheres`。两项分析都使用提供的笛卡尔坐标。 [DSSP API](axmol-analysis/src/dssp.rs) · [SASA API](axmol-analysis/src/sasa.rs)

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

### 将已有 PDBQT 导出给 AutoDock Vina

通过 `import_file` 读入已准备好的 PDBQT，从 `structures()` 选择一个 pose，再传入零基帧号。刚性受体使用 `PdbqtExportMode::VinaRigidReceptor`。

```rust
use axmol_io::{PdbqtExportMode, StructureExportOptions, export_structure_file_with_options};

let atoms = export_structure_file_with_options(
    pose,
    0,
    None,
    "ligand.pdbqt",
    StructureExportOptions { pdbqt_mode: PdbqtExportMode::VinaLigand },
)?;
```

两种模式都要求写出完整 pose 到未压缩的 `.pdbqt`。写出保留原子的源序号、顺序、坐标（Å）、部分电荷（e）和 AutoDock 类型，省略 `MODEL`、`ENDMDL`、`CRYST1` 和 `CONECT`。配体保留一棵完整扭转树及 `TORSDOF`，并省略末尾的 `END`；刚性受体保留 `END`。适用范围为已准备好的单配体和刚性受体。 [Vina 1.2.7 解析器](https://github.com/forlilab/AutoDock-Vina/blob/v1.2.7/src/lib/parse_pdbqt.cpp)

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
