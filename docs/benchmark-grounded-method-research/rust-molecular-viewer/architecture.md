# AXMol：Rust 分子可视化软件评估与架构建议

六个包共用根 workspace。`axmol-app` 的桌面二进制通过 `axmol-io` 导入，并使用 `axmol-select` 解析表达式、在应用层场景上求值，再由 wgpu 默认绘制分子。库目标提供文档、场景选择和独立会话。`axmol-python` 向 CPython 提供同一套无窗口命令。eframe 管理桌面 wgpu 后端，分子图层用于透明 PNG 和窗口预览。基础 mmCIF adapter 覆盖 `_atom_site`、`_cell`、`_struct_conn` 和蛋白二级结构注释，显式 PBC 限同一未平移实例和相容 cell。

本文以项目初始空仓库为起点，以用户提供的本地 PyMOL 源码为主要行为参考。原始证据、文件位置和版本见 [来源记录](source-tracking.md)，任务顺序和完成条件见 [实施计划](implementation-plan.md)。标为“建议”的内容是本项目的设计决策，不代表已有实现或实测结论。项目规则见 [AGENTS.md](../../../AGENTS.md)，源码位置以 [源码布局](../../../crates/README.md) 为准。

## 1. 需求定义与总体判断

**建议采用 Rust + egui + 独立 wgpu 分子渲染器。窗口宿主先验证 eframe 的 wgpu 后端，通过技术原型后再决定是否自行管理 winit。**

这个项目可行，但“能显示分子”和“可替代 PyMOL 的科研工作台”是两个工程量级。前者主要验证渲染与交互；后者还取决于文件语义、选择语义、科学算法正确性、会话恢复和跨平台稳定性。不能以画出十万个球作为后者已经可行的充分证据。

建议的初期产品范围：

- 本地桌面应用，先以 macOS 为主要开发平台，尽早验证 Windows 和 Linux 的渲染路径。
- 首个可用版本支持 PDB/mmCIF、多个对象、球/棒/线、选择、原子信息、距离测量、命令子集、PNG 和会话保存。
- 下一阶段支持蛋白 cartoon、显式命名的 VdW/SAS 表面、固定拓扑轨迹。
- SES、核酸专用 cartoon、体数据、结构编辑、高质量离线渲染、Python 接口放在后续阶段。
- 暂不承诺完整 PyMOL 命令、Python API、PSE 会话、插件兼容，以及百万原子下任意表示实时交互。

用户已确认以该方案建立项目文档和规范，源码统一放在 src。上述阶段范围作为当前实施基线；性能预算、依赖版本和宿主选择仍需原型校准，不视为不可调整的产品限制。

## 2. 检索范围与选型依据

本轮读取了本地 PyMOL 数据结构、选择入口、表示失效、拾取、CIF 解析和部分测试；远程读取 egui/eframe、Slint、Rust Mol Viewer、pdbtbx 的官方仓库。未编译这些参考项目，未全面审计其算法。

| 候选方案 | 本轮证据 | 对 AXMol 的建议 |
| --- | --- | --- |
| eframe + egui + 自有 wgpu renderer | 官方代码提供 wgpu 后端，callback 有 prepare/finish_prepare/paint 阶段 [E1, E2] | 优先验证，减少窗口宿主管理工作；渲染器保持独立 |
| winit + egui-winit + egui-wgpu + 自有 renderer | egui 的接口允许自定义 GPU 命令；Rust Mol Viewer 使用该类组合 [E1, E3] | 作为同一渲染器的另一宿主；若原型发现确切生命周期限制则采用 |
| Slint + wgpu | 官方已有 wgpu_texture 示例；本轮示例清单使用 unstable-wgpu-30 特性 [E6] | 可行候选，不应断言“不支持复杂 3D”；需要额外核查目标发布版本和集成稳定性 |
| Bevy + egui | 用户提供了相关文档，本轮未取得足够已核实的项目级比较证据 | 暂不作为首选，也不作性能或长期维护能力较差的结论 |
| Iced / Tauri | 本轮未完成相同范围的原型验证 | 暂不引入；这是缩小工程范围的选择，不是能力否定 |

选择 egui 的理由是与自有 wgpu 渲染器组合有直接的官方接口证据，适合本项目的工作重心；**没有发现可靠、同硬件同分子同画质的公开 benchmark，支持这些 GUI 方案之间的性能排序。** 本轮结论属于架构适配判断。

不要把原文中的 `...` 换成各个 crate 独立的“最新版本”。实施时从一个已发布的 egui/eframe 版本出发，匹配其 wgpu/winit 依赖，记录 Rust 工具链并提交 Cargo.lock。远程 main/master 的接口存在，不等于对应稳定版已经发布。Rust Mol Viewer 的清单使用 egui 0.29、wgpu 22.0，它只可用作其项目的版本证据。[E3]

## 3. 对原方案的关键修正

| 原方案中的假设或缺口 | 建议修正 | 影响 |
| --- | --- | --- |
| Atom 同时存元数据和 position | 将拓扑、坐标帧、逐帧属性分开 | 轨迹、模型切换、缓存和内存管理才有明确边界 |
| GUI/Renderer 共同操作 AppState | 文档状态由应用层单一写入，渲染器只接收派生数据 | 避免依赖循环、锁争用和视图状态污染科学数据 |
| 一种表示对应一种绘制 pipeline | 增加独立的表示计算层 | cartoon/surface 生成可在无 GUI、无 GPU 的条件下验证 |
| instancing 就能扩展到百万原子 | 将实例化作为基础，随后测量三角形量、像素覆盖和带宽 | 一次 draw call 仍可能处理过多顶点和片元 |
| 球半径膨胀 + Marching Cubes 可替代 PyMOL surface | 明确 VdW/SAS/SES 定义及精度 | 表面看起来平滑，不意味着科学含义相同 |
| picking 返回 atom_id | 返回对象、实例、状态和命中类型 | 多对象、assembly、键、cartoon、surface 才能正确定位 |
| command language 后期再加 | 最小 typed Command 和执行入口从第一条业务功能开始 | 避免 GUI 先产生一套难以回放的独立逻辑 |
| 解析 PDB/mmCIF 主要是读原子坐标 | 同时设计编号、构象、模型、连接和分类规则 | 导入错误会传递到 sticks、选择和科学测量 |

以上是设计建议。PyMOL 已存在的拓扑/坐标拆分、表示缓存与失效分级，以及带对象状态的拾取上下文，为其中的边界提供了具体参考。[P1-P4]

## 4. 推荐架构与 crate 边界

workspace 内有六个 Cargo 包。应用领域库与桌面二进制是同一包的两个目标，桌面专用源码位于 `axmol-app/src/bin/axmol-desktop-app/`。

```text
axmol/
  Cargo.toml                         # virtual workspace
  crates/axmol-core/                    # ID、拓扑、坐标、属性、科学基础运算
  crates/axmol-io/                      # 格式适配、导入诊断、帧源
  crates/axmol-analysis/src/lib.rs      # DSSP 与 SASA
  crates/axmol-select/src/lib.rs        # 选择 AST、parser、AtomSet 与静态求值
  crates/axmol-app/src/document.rs      # Document 与 scene selection，由 lib.rs 导出
  crates/axmol-app/src/bin/axmol-desktop-app/   # eframe/egui 宿主（desktop feature）
  crates/axmol-app/src/gpu.rs           # wgpu 分子颜色、深度和 atom ID
  crates/axmol-app/src/bin/axmol-desktop-app/view/viewport.rs      # egui 纹理、拾取调度与 CPU 回退
  crates/axmol-app/src/raster.rs        # CPU 光栅参考
  crates/axmol-app/src/bin/axmol-desktop-app/view/capture.rs       # 透明场景合成与整窗截图
  crates/axmol-python/src/lib.rs        # CPython 会话、命令与异常绑定
  docs/
```

`axmol-app` 内部先安排 `representation/`，其中几何计算不能依赖 egui/wgpu。到 cartoon 阶段，若需要独立基准与离线复用，再抽出 `axmol-repr`。暂不为 sphere、stick、cartoon 各建 crate。

`core` 不依赖其他项目 crate。`io`、`select` 与 `analysis` 各自只依赖一个项目 crate `core`。`app` 依赖 `core/io/select/analysis`。`axmol-python` 依赖关闭默认 feature 的 `axmol-app`。选择 parser、AST、`AtomSet` 和静态拓扑求值位于 `axmol-select`，应用库通过 `axmol_app::select` 继续导出它们并负责场景求值。桌面目标使用 wgpu 默认绘制，CPU 光栅器提供回退，eframe 负责合成。

`axmol-analysis` 以拓扑和单个坐标帧为输入，计算按稳定残基键索引的 DSSP 赋值及按原子、残基、链汇总的 SASA。导入器提供源文件的链终止记录，应用层将 DSSP 赋值转为 Cartoon 样式，并将 SASA 标量送入属性色阶。调用方可独立配置 SASA 的探针、采样数及参与遮挡的原子。 [Rust 接口示例](../../../crates/README.md#计算-dssp-和溶剂可及面积)

```mermaid
flowchart TD
    UI[egui 菜单 / 对象树 / 控制台] --> CMD[typed Command]
    CMD --> APP[应用执行器]
    APP --> DOC[Document：分子 / 选择 / 表示 / 测量]
    APP --> JOB[后台任务：导入 / 几何 / 帧解码]
    JOB --> RESULT[携带版本的任务结果]
    RESULT --> APP
    DOC --> REPR[表示计算与缓存]
    REPR --> PACKET[CPU 渲染数据]
    PACKET --> BRIDGE[桌面渲染适配]
    BRIDGE --> GPU[wgpu Renderer]
    GPU --> PICK[拾取结果]
    PICK --> CMD
```

上图是接入 typed Command 后的目标运行时数据流。避免让 renderer 为了获取数据而反向查询 Document，也避免把完整 Document 每帧复制给 renderer。

## 5. 数据模型：先稳定身份，再考虑渲染格式

建议的概念接口如下，属于设计草图，省略的类型不表示已实现：

```rust,ignore
pub struct Structure {
    pub topology: Arc<Topology>,
    pub frames: FrameSourceId,
    pub provenance: ImportProvenance,
}

pub struct Topology {
    pub identity: TopologyId,
    pub atoms: AtomTable,
    pub residues: Vec<Residue>,
    pub chains: Vec<Chain>,
    pub bonds: Vec<Bond>,
    pub revision: TopologyRevision,
}

pub struct CoordinateFrame {
    pub topology_id: TopologyId,
    pub topology_revision: TopologyRevision,
    pub positions_angstrom: Vec<[f64; 3]>,
    pub present: AtomMask,
    pub properties: FrameProperties,
    pub cell: Option<UnitCell>,
    pub time_ps: Option<f64>,
}

pub struct AtomRef {
    pub object: ObjectKey,
    pub atom: AtomKey,
}
```

### 5.1 身份与索引

- 文件 serial、文件 atom id、作者残基号、Vec 下标、GPU picking ID 是不同概念。
- `AtomKey`、`ResidueKey` 和 `ChainKey` 包含所属拓扑的运行时身份与局部单基编号。构建器和拓扑查找会拒绝外部键。`AtomIndex` 表示当前拓扑紧凑数组中的位置，会话继续使用持久标识重建引用。
- `ObjectKey` 建议使用带代数的运行时句柄；会话使用持久 Object UUID 和可序列化 atom key，并在加载时重建运行时映射。
- 多个对象可以共享 `Arc<Topology>`；每个场景实例另有 transform 和 InstanceId。
- 内部 frame/state 从 0 开始；面向用户的状态编号从 1 开始，命令边界统一转换。

### 5.2 拓扑与坐标

初期 CPU 坐标建议使用 f64，GPU 数据使用相对局部原点的 f32。这样测量计算不必依赖 GPU 精度；代价是单帧 CPU 坐标内存增加，应通过有界帧缓存解决。后续确有必要再加入显式 f32 帧存储策略，并记录精度行为。

`present` 使缺失坐标不必用 NaN 哨兵表示。帧数组按当前 topology 索引对齐；不存在的坐标不得参与包围盒、距离、选择或 GPU 实例生成。occupancy、B-factor 等可能随 model 变化的观察属性放在帧属性中，允许共享默认列并用 override 节省内存。

固定拓扑轨迹可以复用拓扑；每帧携带 `TopologyId` 和 `TopologyRevision`，两者共同校验兼容性。多个 MODEL 不保证原子集合和顺序相同。导入器先按化学身份匹配，再选择共享拓扑加缺失掩码，或拆成独立结构；不得只按行号叠帧。PyMOL 的测试已有不同 model 原子数不同的案例。[P5]

导入记录与桌面 Document 通过 `Arc<Topology>` 共享同一份不可变拓扑。

独立 Rust 调用可从同一拓扑按稳定键遍历链和残基、按作者编号与插入码查找残基，以及按指定 altloc 读取同一残基的共享原子和对应构象。`BondGraph` 按需索引已存储的键，保留键级、连接类型和来源，并按全部连接或指定连接类型遍历连通分量。

`axmol_core::geometry` 提供笛卡尔距离、以度表示的夹角和有符号二面角，以及以 Å 表示 RMSD 的刚体最小二乘叠合。叠合接收已匹配点对，沿用 Horn 单位四元数方法。应用层负责对象选择、序列与原子配对、命令回显和坐标更新。

### 5.3 元数据和化学语义

残基需要同时保存内部 ID、`auth_seq_id`、`label_seq_id`、插入码；链保存 `auth_asym_id` 和 `label_asym_id`。字符串编号和缺失值应原样保留，数值范围比较使用可解析的数值投影。不要把所有 chain 压成一个 char。[P6]

建议把反复出现的 atom name、residue name、chain name 做字符串池化；坐标、颜色、半径和掩码保持连续数组。首期不追求所有字段完全 SoA，避免 accessor 复杂度超过收益。

altloc 必须保留，并给出明确活动构象策略。同一残基关联原子的构象选择应保持一致，不能逐原子挑最高 occupancy 后拼出不存在的混合构象。显式兼容的空白 altloc 原子可与选定构象共用；推断键必须遵守构象兼容规则。

桌面距离成键跳过同一残基内各自带有不同 altloc 标签的原子对。空白 altloc 可以参与成键，文件显式键照常读取。普通 GRO 仅为聚合物之间推断跨残基连接。成键按 Å 坐标将可参与的原子放入空间网格，按每个原子的最大成键距离查找候选。通过距离、元素和构象规则的原子对按原子下标顺序消耗价态。

键应至少保存 `order`、`kind` 和 `source`。区分共价键、配位连接，以及未知键级；输入文件、化学组件字典、几何推断的来源不能混为一谈。建议优先采用可靠显式连接和模板，冲突给诊断；距离推断只作为受约束的兜底，使用共价半径与价态/构象规则，不把 VdW 半径直接当成成键半径。PyMOL CIF reader 单独处理组件键和 struct_conn。[P6]

`polymer/organic/solvent/ion` 应建立明确分类表和推断来源。不能把 HETATM 等同于 ligand，也不能把未知化合物悄悄归入某类。

## 6. 文件层：选择适配器，不泄漏第三方模型

建议统一入口返回 `ImportResult { structures, warnings, provenance }`。warnings 包含格式、字段/记录位置、严重程度和是否影响科学解释；遇到不支持的必需语义时应失败或降级并明确报告。

当前 `axmol-io` 的 mmCIF adapter 已实现 tokenizer、loop 表和 `_atom_site` 归一化，并保留 author/label 编号、插入码、altloc、source ID、元素、formal charge、model correspondence、`_cell`、显式 `_struct_conn` 的共价和配位键、`_struct_conf` 蛋白螺旋和 `_struct_sheet_range`。`hydrog`、`saltbr` 等拓扑未表示的连接类型按类型报告导入诊断。小分子分数坐标使用 coreCIF 适配器。`chem_comp_bond` 支持组件键级，源文件声明的生物组装可按帧展开。

PDB/mmCIF 先做解析器评估。pdbtbx 可作为纯 Rust 候选，但其 README 明确列出多类元数据与连接/二级结构支持缺口，因此不能仅凭“支持 mmCIF”就认定满足 PyMOL 类需求。[E7]

建议以固定 fixture 比较第三方 parser 和项目补充解析所需成本。允许复用 tokenizer/parser，归一化层由 AXMol 控制；若必须通过大量补丁才能保留字段，再考虑更换后端。外部库的数据类型不进入 core 的公共 API。

路径入口通过 flate2 的 `zlib-rs` 后端解压 gzip，按内层格式交给对应的 reader。SDF/MOL 和 MOL2 复用现有拓扑和坐标帧，数据项、部分电荷、源原子/键类型及源立体标记随结构记录返回。桌面尊重配体文件的显式键表，并通过同一入口切换记录和帧。后续结构、轨迹、序列和写出任务见[实施计划第 11 项](implementation-plan.md#file-format-expansion)。

PDB 和 mmCIF 的独立 `Read` 入口与结构文件入口采用相同的 128 MiB 文本上限。可取消入口在 PDB 和 mmCIF 的解析与原子拓扑构建过程中检查取消。文本 CIF 的 token 借用源文本，loop 借用连续 token 切片。BinaryCIF 解码后将 token 按行存入连续数组，由同一归一化接口读取。归一化时临时原子身份及显式连接端点引用 token，返回的结构持有自身的字符串。

GRO 的解析和拓扑绑定、MDL 记录解析和归一化、OpenDX 的分块读取和标量解析会检查取消。SDF/MOL 的导入预算为 128 MiB 文本、1 万条记录和 200 万总原子。帧克隆共享坐标和属性，编辑位置时才复制坐标。会话容器在校验重复字段时读取版本，反序列化结束后释放解压缓冲，再重建场景。

FASTA 读写复用有界文本和 gzip 文件入口，使用独立的 `FastaRecord` 序列列表。结构读取可保留 PDB SEQRES 与 mmCIF／BinaryCIF 的组分声明，调用方也可从拓扑提取观察序列。桌面在导入工作线程完成读取后，将记录交给序列栏，由 `sequence` 命令切换当前记录和视图。

SMILES 和 InChI 导入共用 `axmol-io::MolecularGraphRecord`。SMILES 保留原子输入顺序，InChI 使用 IUPAC 参考库还原的原子顺序。记录保留来源标识和分子图字段，附带绘图用的位置。桌面导入线程负责解码、解析和生成二维布局，egui 合成显示并复用视口 PNG 导出。二维列表的生命周期为本次桌面运行，三维结构和会话使用有坐标的 `Document`。

InChI 解码在 `axmol-io` 内通过 chematic 的安全 Rust 接口完成。依赖静态链接 IUPAC 1.07.5，FFI 封装负责输入缓冲区和输出释放。AXMol 串行进入参考库，避免并发访问其中的静态状态。在二维布局前检查原子数和键数，输入按行返回诊断。

CML 使用 `axmol-io` 的配体记录归一化，比照每个分子的局部原子 ID 解析显式键。CML 原子 ID 写入源身份字段，坐标和键级与其他有坐标的结构统一进入 Document。XML 解析禁用 DTD，限制解码文本为 128 MiB，节点数和单个紧凑数组各限 100 万。失败的后台导入保留现有场景。

Maestro 解析器以完整 `f_m_ct` 为独立结构记录，将表行号作为源原子 ID，并通过显示拓扑保留链、残基和显式键。读取受 128 MiB 解码文本、2 百万原子、1 万条记录和单张键表 8 百万行的限制。文件与粘贴任务共用可取消的解析入口，完成后才提交到 Document。

为文件、解压、轨迹帧数和表面内存设置预算；超预算显示诊断并允许取消。结构 writer 接收拓扑、指定的坐标帧和可用源字段。应用层负责选区、当前帧、对象坐标系和目标路径。会话采用版本化文档，普通结构可随会话保存。外部引用包含内容摘要和绑定策略，引用变更时给出诊断。恢复以持久身份解析对象和原子，GPU 资源由文档与视图重新生成。[保存与写出计划](implementation-plan.md#structure-and-session-save)

会话文件分别记录容器版本和数据版本。新版通过显式迁移恢复早期会话。同主版本的未来文件只有在支持全部必需能力时才能兼容只读打开。磁盘字段定义、持久身份和验收见[AXMol 会话文件 v1](session-format.md)。

## 7. 文档状态与命令执行

建议状态分为四类：

| 状态 | 内容 | 所有者 |
| --- | --- | --- |
| Document | 对象、结构引用、命名选择、表示配置、测量 | axmol-app |
| ViewState | camera、viewport、clip、显示帧、活动工具 | axmol-app 的视图模块 |
| UiState | 面板展开、输入草稿、hover、布局 | desktop |
| DerivedState | 空间索引、几何、GPU buffer、readback | 各计算模块和 renderer |

`axmol_app::commands` 的无窗口 Rust `Session` 提供载入、选择、着色、切帧和测距。Python 直接执行这些类型化命令。桌面 `ax` 复用脚本解析和领域运算，由桌面执行器接入对象树与视图。桌面控制台和 `ax` 的命名选区都按来源、记录和稳定原子键存入桌面会话状态，脚本查询时绑定到 Document 实例。 [库层命令](../../../crates/axmol-app/src/commands.rs) · [桌面命名选区](../../../crates/axmol-app/src/bin/axmol-desktop-app/workspace/saved_selection.rs)

桌面 `native_menu.rs` 用 `muda 0.19` 安装 macOS AppKit 系统菜单和 Windows Win32 窗口菜单，用 `rfd 0.18` 调用原生文件对话框。平台回调只入队菜单事件，由 eframe 主线程调用现有 `Command`、`ViewEdit` 和会话入口。菜单勾选反映活动对象及相机状态。场景和设置由菜单按需打开。egui 侧栏显示日志与底部命令框，历史与草稿保存在运行期 UI 状态中。Windows FFI 限于在 eframe 的窗口创建回调中将菜单绑定到当前有效 HWND，菜单在 eframe 关闭窗口前释放。

处理流程：解析 -> 解析对象/选择引用 -> 校验 -> 原子提交状态变化 -> 发出变更通知和任务。业务修改失败时不留下半个对象或半套样式。

轨迹播放 tick、鼠标 hover 等瞬时事件不写入撤销历史；一段相机拖动或滑条调整合并为一次可撤销操作。撤销保存相关状态的前后补丁，不复制所有帧和 GPU 资源。

异步 `load` 的 history 在导入成功提交时形成。撤销或删除对象应取消相关任务，并使旧结果无法复活对象。脚本中的 `load` 默认等待成功或失败后再执行依赖它的下一命令；GUI 文件加载可以非阻塞。

首期命令子集建议：`load / delete / show / hide / color / select / zoom / distance / save_session / export_png`。路径支持空格与引号，选择表达式保留括号。PyMOL 是行为参考，兼容项通过 fixture 明确列出；未支持的命令报错，不宣称完整 PyMOL 兼容。[P7]

## 8. 选择系统

建议采用 `tokens -> AST -> query plan -> AtomSet`，先用递归下降或现成 parser 库处理明确的小语法。`AtomSet` 按对象存位图，附 topology revision，不能跨不同原子顺序直接做位运算。

当前 `axmol-select` 提供拓扑绑定的 `AtomSet`、递归下降 parser 和静态求值，支持返回匹配残基键以及按 `byres` 扩展整残基。应用库的 `Document` 实现 object/instance scene、冻结或显式 live 的 named query、`within`/`around`/`byres` 与 PBC evaluator。已支持 `all`、`none`、`chain`、`resi`、`label_resi`、`name`、`element`、`object`、`instance`、bare named reference、括号和 `not/and/or`，优先级为 `not > and > or`。`chain` 与 `resi` 默认匹配 author 字段，`label_resi` 显式匹配 label 编号。空间计算使用场景坐标，单位为 Å。`around` 排除源选区成员，`within` 包含临界值。显式 PBC 仅适用于同一未平移实例，且当前帧须带有晶胞。缺失坐标的原子跳过空间计算，仍可因拓扑属性匹配而计入选区。实例变换支持平移。

`axmol-select::NeighborSearch` 可在应用场景之外复用同一坐标帧的 k-d 树。它支持点邻域、两个选区间的原子接触及残基最短接触距离。距离采用帧内笛卡尔坐标，单位为 Å，包含截止距离并跳过缺失坐标。`AtomSet::to_mask` 校验拓扑后可接入选区写出。

最小语义契约：

- 支持括号、`not`、`and`、`or`，布尔优先级为 `not > and > or`。
- `chain/resi/name/element` 是结构属性谓词；`chain` 和 `resi` 默认面向作者编号，另提供显式 label 编号选择器。
- 带空格的对象名用 `object "chain A copy"` 引用。双引号内的值按字面匹配，未加引号的 `name N+CA` 仍表示列表。
- `within`、`around`、`byres` 是独立 AST 节点，距离单位为 angstrom；复杂表达式要求或推荐括号，具体优先级在兼容规范中逐例测试。
- `A within d of B` 返回 A 的满足距离条件的成员；`B around d` 返回邻域并排除 B 本身。临界距离是否包含等号也写进规范。
- `byres(...)` 按真正 ResidueId 扩展，不能只按残基数字相等合并不同链和对象。
- 命名选择默认是执行时冻结的成员集合；另设显式 live query，逐帧空间选择才自动重算。
- 命名表达式引用要检测循环；导入/删除/拓扑变化后不能静默使用过期集合。

空间距离默认使用当前显示状态、应用对象/实例变换后的场景坐标，不启用 PBC minimum-image。PBC 是显式查询模式，需要相容的周期盒；assembly 副本需保留 instance 身份，不能把多个位置无条件折叠为同一个 AtomRef。

启用 PBC 时，core 按晶胞基矢搜索全局最短镜像，正交晶胞直接逐轴取最短距离。斜晶胞按部分笛卡尔位移剪枝，遍历超出 4,096 步或数值无法解析时返回距离计算错误。

第一版先做原子级和残基级选择。assembly 暂只保留数据和实例接口；开放副本选择时扩展结果为 `(object, instance, atom)`，并明确命令是作用于单个实例还是共享结构。

较大的笛卡尔 `within` 和 `around` 查询复用 `axmol-select` 的 k-d 树，用当前帧目标原子的场景坐标建树，按 Å² 截止值剪枝。显式 PBC 在单个未平移实例的正交晶胞内按周期网格缩小候选范围，再用原始坐标调用 core 的最小镜像距离，以 Å 为单位判定是否命中。两条路径找到首个邻居即停止，均包含截止距离。小选区、斜晶胞、超出索引坐标范围的点和覆盖完整网格的周期查询走逐对检查。索引只在当次查询中使用。

场景布尔运算按实例键定位两侧位图，再按场景实例顺序生成结果。位图按字遍历置位的原子槽位。桌面命名选区按来源和记录分组，引用、恢复及独立表面构建直接定位当前显示记录的成员。

## 9. Representation：独立配置、独立计算、组合显示

建议每个对象有多个表示定义，而不是一个全局 `current_mode`：

```text
RepresentationSpec
  id / kind / target / visible
  geometry parameters
  color policy / per-atom overrides
  opacity / clipping / quality
```

例如同一个蛋白可以有 cartoon，配体有 sticks，金属有 spheres。Ball & Stick 是复用球和棒的样式预设，不另写一套成键和几何逻辑。

`show/hide` 修改目标原子的表示掩码；交叠显示请求合并，避免同一原子重复绘制。颜色优先级建议固定为：表示内显式原子覆盖 > 对象原子覆盖 > 表示颜色规则 > 默认元素色。隐藏与透明是不同状态。

表示计算输出 CPU 数据：球实例、键端点与索引、网格顶点/索引、pick 映射。renderer 只处理这些数据，不能自己推断氢键、成键或二级结构。

表面还需要区分 geometry target 与 display mask：隐藏部分原子并不自动等同于从剩余原子重算表面。建议通过显式 target/selection 定义重算范围，显示裁切作为独立操作。

### 9.1 Cartoon

CPU 识别聚合物、读取或计算二级结构，按缺失和断链切分主链并准备路径标架及残基归属。GPU 使用共享截面模板挤出、绘制并写入残基拾取 ID。 [Cartoon 分期与验收](gpu-representation-plan.md#cartoon-几何与归属)

不能只靠连续的 CA 列表跨缺失残基拉线；也不能从 C 原子名推断一切。采用 parallel-transport 等稳定标架的目的，是减少直线段和拐点处截面突然翻转；该选择仍需曲线 fixture 验证。缺失二级结构时先显示明确的 trace/coil，独立计算二级结构要单列算法和验证工作。核酸使用自己的主链/碱基表示规则。

### 9.2 Surface

建议以明确 surface kind 开始：

- VdW：原子半径球并集的边界。
- SAS：使用半径 `r_i + probe` 的球并集边界近似；溶剂可达性和内部空腔是否纳入必须另外定义。
- SES：需要处理探针排除区域与再入表面，不能把膨胀球边界直接标成 SES。

一个可验证的 VdW 隐式场为 `f(x) = min_i(||x - c_i|| - r_i)`，取零等值面。把半径换成 `r_i + probe` 得到膨胀球并集的零等值面；Marching Cubes 负责提取等值面，不能替代科学定义本身。不要把这个 min 场在所有区域都当成精确欧氏 signed distance。

首期由 CPU 准备原子候选、分块预算和任务 revision。VdW/SAS 场采样与网格提取优先用 GPU compute，生成的缓冲直接用于 GPU 绘制。缓存键包含坐标、半径集合、probe、网格间距、target、空腔规则及算法版本。平滑改变几何，默认关闭或明确记录。面积和体积使用独立数值验收。

SES 的 CPU 预处理标记外部探针中心并生成分桶边界样本。WGSL 在有限距离内计算最近样本的欧氏距离，输出沿用共用网格，法线来自场梯度。探针可达性和狭窄通道受网格间距约束。 [表面实现与验收](gpu-representation-plan.md#表面类型预算与透明)

## 10. 渲染与交互边界

### 10.1 窗口宿主与 GPU 资源

egui 和分子视口共享 eframe 提供的 Device 与 Queue。分子 renderer 接收 GPU 上下文、目标 TextureView、尺寸和渲染数据。

桌面宿主在提交 egui 主 pass 之前提交独立的分子 pass。它把离屏 `Rgba8Unorm` 纹理注册给 egui，交由同一设备直接采样。窗口大小变化时重新分配附件并更新纹理绑定。视口按物理像素对齐，空范围跳过绘制。

桌面分子颜色纹理保留前景透明度。egui 在预览背景上合成分子及场景标签。视口 PNG 使用相同的前景图层和视口像素尺寸，在透明目标上合成后以非预乘 RGBA 写出。整窗截图读取 eframe 的最终窗口画面。CPU 回退使用与 GPU 共用的球棒和线段绘制数据。

`offscreen` feature 允许命令会话和 Python 在首次出图时独立申请 wgpu 设备。视口与离屏导出共用分子几何、相机投影和绘制流程。离屏目标按指定像素尺寸分配，读回去掉行填充后写入 PNG。 [离屏实现](../../../crates/axmol-app/src/gpu/offscreen.rs)

### 10.2 渲染路径

新增分子表示、视口效果和分子出图以 GPU 路径为默认入口，包括 cartoon、surface 和透明绘制。GPU 分子路径不可用时才使用 CPU 光栅回退，`--cpu-viewport` 可用于显式复现。文件解析、选择求值、科学几何生成和绘制数据准备可以在 CPU 上运行，生成的数据交给 GPU 绘制。

球体和圆柱各用一个实例化屏幕四边形，WGSL 在每个覆盖像素上解析求交和着色。圆柱两端按轴向中点分色，连接处使用共享球形接头。分子 pass 单采样，采用 `Depth32Float` 反向深度和 0.001 Å 近裁剪。线框与测量线使用屏幕恒宽片元覆盖。只有表示、坐标、颜色或选择变化时重传分子实例，相机、光照和视口改变时更新 uniform。

选区轮廓在分子颜色和透明表面拾取完成后合成。GPU 读取可见片元 ID 及其选区标记，在背景侧和选区的遮挡边缘绘制一物理像素宽的轮廓。轮廓沿用最终分子纹理导出。点选和高亮开关可独立更新选区标记。

蛋白 cartoon 和 ribbon 缓存活动帧的主链曲线与标架，WGSL 实例化相邻截面之间的三角面，同一个分子 pass 让其与球棒互相遮挡。

后续按可见场景和性能测量安排透明、LOD、裁剪与间接绘制。透明表面需要验证近似算法与不透明深度的关系。

GPU 结构使用明确布局和字段对齐，独立于 CPU 领域类型；不能直接把含 Rust String 或任意 glam 类型的 Atom 内存上传。CPU -> GPU 转换处检查 stride、有限坐标、ID 范围和缓冲大小。

性能热点优先维护坐标/半径/颜色的分离缓冲；换帧尽量只上传坐标，换颜色不重建主链或表面。小型 MVP 允许整段相关 buffer 更新，先保证失效范围正确再优化局部上传。

### 10.3 Picking

CPU ray-sphere 适合早期球表示验证，但要尊重活动构象、显示半径、可见掩码、剪裁和遮挡。进入 sticks/cartoon 后，统一命中协议比算法先后更重要。

```text
PickHit = object + instance + state + target + request_revision
target  = Atom | Bond | Residue | SurfacePrimitive | Measurement
```

分子 pass 写颜色和单采样 `Rgba32Uint` 拾取附件，共享同一次深度测试。第一个分量是拾取槽位加一，0 表示背景或不可拾取图元。每个对象按原子、残基、键分配槽位。主链命中返回残基，测距以同一构象的 Cα 为代表。线框中表示同一键的半键、并行线与虚线共享槽位。

点击时异步复制一个拾取像素。重绘或 viewport/DPI 映射变化时清除旧请求。无精确命中时沿用邻近可见原子查询。对象和实例从当前场景的槽位映射解析。

分子表面用其余三个分量记录三角形或点的编号、视图深度和图元类型。每个可见来源缓存自己的表面几何，材质携带对应的场景拾取槽位偏移和透明度。切换活动对象造成槽位重排时更新材质，几何键相同则沿用已生成的网格。CPU 根据对应像素中心和相机投影反算 Å 坐标，并返回来源和着色使用的关联原子。图元编号仅在所属来源的当前几何内有效。透明表面共同参加独立的深度拾取 pass，返回最近可见的命中。

跨对象测量使用来源节点、记录和稳定原子键绑定端点，从各来源活动帧读取原始双精度坐标。屏幕标注使用同一端点解析到当前可见场景的位置，任一来源隐藏或坐标缺失时不绘制标注。会话在提交新场景前解析并验证所有持久端点。 [会话规格](session-format.md)

## 11. 后台任务与缓存失效

建议首期 UI 主线程同时拥有 Document 和 GPU 提交；文件解码、空间索引和 CPU 几何在工作线程执行。worker 接收不可变 Arc 快照并返回结果，不直接改 Document。不要从一开始用一个覆盖整个 AppState 的 Arc<Mutex<_>>。

CPU 计算可选 Rayon，有界 I/O worker 和消息通道负责加载；尚无网络和复杂异步 I/O 需求时，不强制引入 Tokio。长任务必须能取消、报告进度、限制内存，并避免同时占满所有核心影响 UI。

任务标识建议含 `object generation + topology revision + coordinate revision + representation revision + parameter hash`。结果提交前重新核对；对象被删除、重新导入、切帧或改变参数后，旧结果必须失效。进度消息可以合并，队列不能无限增长。

桌面以一个 I/O worker 串行处理最多 16 项导入，以另一个 worker 准备当前可见对象的分子表面。轨迹索引提交校验活动节点、记录、拓扑身份和版本。表面结果按所属节点及几何缓存键核对，GPU 上传和调度留在渲染线程。取消后忽略 worker 的结果，较长的读取和几何阶段通过检查点及时退出。旧会话 XTC 引用在后台恢复索引及核验内容指纹。 [后台任务用法](../../user-guide/desktop-commands.md#后台任务)

DSSP 同时最多一个在途计算，按活动对象、其余可见对象的顺序计算。多帧记录缓存一次参考赋值，各帧的主链几何使用自己的坐标。结果按对象和记录的版本核对，单帧记录还核对坐标快照。切换焦点仍可更新原对象。编辑坐标、替换轨迹或 `dssp on` 使旧参考失效。隐藏的非活动源延后计算，脚本和出图等待全部当前需要的赋值。

多帧记录的可见蛋白在主链片段缺失或 Surface 初次生成时可用当前帧的原子预览。后续 Surface 更新保留上一张完成的网格，直到同一对象的新网格通过 GPU 状态校验。固定网格可复用未变场块、三角面和拾取归属。 [表面增量更新](gpu-representation-plan.md#首次显示和轨迹中的表面更新)

同一记录切帧时，完整成键对象和 GRO 轨迹在视口原位更新坐标、存在掩码和包围盒，复用原子元数据和显示键。GRO 轨迹的距离补键使用第 1 帧，重新绑定时重新推断，内嵌或链接会话按相同规则重建。

轨迹 `smooth` 是坐标编辑：小记录使用内存路径，大索引记录由 `smooth/streaming.rs` 在后台执行有界帧缓存与不可变磁盘轮次。`axmol-io::CoordinateStore` 保留 f64 坐标、存在掩码及帧属性，提供按帧随机读取及原子删减投影，最后一个共享句柄释放时清理临时文件。PBC 先顺序展开，再窗口平均并包回；缓存预算与总帧数无关。桌面 `trajectory_smooth.rs` 捕获坐标版本，全部对象完成并仍匹配后原子提交，刷新派生缓存；撤销共享原始索引源或磁盘结果。播放、测量和导出统一调用 `ImportedStructure::load_frame`。取消或失败不提交部分结果，原始轨迹不写回。大 XTC 关联会话用 1.26 坐标附属文件保存编辑结果。

| 变化 | 应失效的内容 | 通常可保留 |
| --- | --- | --- |
| 相机移动 | 投影、屏幕拾取；启用时的视锥剔除 | 化学拓扑、物体空间几何 |
| 颜色变化 | 颜色缓冲；颜色相关图层 | 表面/主链几何 |
| 球/棒可见掩码变化 | 实例索引、pick 映射 | 原始坐标与键 |
| 同拓扑换帧 | 坐标、空间索引、坐标相关几何与拾取 | 静态属性选择和键拓扑 |
| surface probe 或网格间距变化 | 对应表面几何 | 其他表示 |
| 对象 transform 变化 | 世界包围盒、空间选择、拾取 | 物体空间网格 |
| 拓扑变化 | 身份映射以外的相关索引、选择校验、几何 | 明确不依赖该拓扑的其他对象 |

PyMOL 的 Rep.h 提供分级失效参考；AXMol 更适合用显式依赖 revision 表达，而不是机械搬运其整数级别。[P3]

## 12. Benchmark 与验证设计

AXMol 的 CPU 与 Metal 分子视口已有[同机对照基准](implementation-plan.md#macos-metal-视口基准)。框架选型阶段未找到可靠来源支持“百万原子一定实时”或“egui 比 Slint/Bevy 快”的项目级判断。Rust Mol Viewer 自述的加速数字不能直接用于本项目预算；本轮读到的 benchmark.rs 包含 CPU Instant 计时辅助，单凭该文件不足以证明完整 GPU 执行时间测量。[E4, E5]

建议建立以下可复现实验，而不是给框架主观评分：

| 数据组 | 用途 | 核心指标 |
| --- | --- | --- |
| 小分子、金属、altloc、缺失残基和混合编号 | 科学与解析正确性 | 原子身份、键、选择结果、错误报告 |
| 1k / 10k / 100k 原子静态场景 | 交互和扩展性 | p50/p95 帧时、UI 延迟、CPU/GPU 内存 |
| 同原子数、不同近景覆盖与键数 | 检查片元/几何瓶颈 | GPU pass 时间、实例数、三角形数 |
| 1M 原子压力场景 | 找资源边界 | 首帧时间、峰值内存、取消和降级行为 |
| 固定拓扑多帧轨迹 | 流式能力 | seek 延迟、帧吞吐、长时内存是否有界 |
| 解析几何与参考表面 | 几何精度 | 位置/法线误差、拓扑、面积体积收敛 |

每次记录 fixture hash、原子与键数、viewport 物理尺寸、画质、硬件、驱动、GPU backend、工具链、依赖锁、release 构建、预热和运行次数。合成数据只用于性能，真实结构和异常小 fixture 用于语义验证。

初始产品目标建议：在选定基准机、1920x1080、明确球棒画质下，100k 原子交互 p95 帧时间不高于 33 ms；常用操作响应不高于 100 ms。它们是待原型校准的验收目标，不是已有能力。100k 原子的键数和近景覆盖必须同时限定，否则指标不可比较。

CPU encode/submit 耗时不等于 GPU 执行耗时。若 adapter 支持 timestamp query，记录 GPU pass 时间；不支持时明确指标类别，并分别测端到端时间。跨后端图像采用容差比较，整数拾取和科学身份采用精确比较。

从 PyMOL 测试中挑选少量明确语义作参考，优先比较规范化原子身份和选择成员；不以像素完全一致作为所有渲染实现的正确性标准。[P5, P7]

## 13. 实施结论与未决项

先投入一个短原型验证三个问题：完整坐标/编号导入、独立多 pass renderer 的宿主集成、从 GUI 到 Command 到选择/拾取的闭环。它们通过后再进入高成本 cartoon 与 surface。

建议立即采用的边界：独立 core、拓扑/帧分离、身份/索引分离、单一命令执行入口、表示计算/GPU 渲染分离、有界后台任务、revision 失效规则。

建议通过原型决定：eframe 或自有 winit、解析器后端、实际画质预算、CPU/GPU buffer 布局及空间索引。

需要后续产品确认但不阻止首个原型的事项：首发操作系统范围、是否允许底层算法 FFI、是否要求 Python API、PyMOL 兼容级别、目标硬件、实际轨迹大小、离线出图质量。默认按前述纯 Rust 桌面 MVP 范围推进。
