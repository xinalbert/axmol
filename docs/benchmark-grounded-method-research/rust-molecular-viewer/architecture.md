# AXMol：Rust 分子可视化软件评估与架构建议

当前实现（2026-12-04）：五个包共用根 workspace。`axmol-app` 的桌面二进制通过 `axmol-io` 导入、`axmol-select` 解析表达式，在本地 scene 上求值并用 CPU 光栅器绘制。`axmol-app` 提供独立的 Document/scene selection，`axmol-render` 提供 M0 的 wgpu 球体 pass。两者与桌面的目标接入关系见第 4 节。基础 mmCIF adapter 覆盖 `_atom_site`、`_cell` 和 `_struct_conn`，显式 PBC 限同一未平移实例和相容 cell。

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

workspace 内有五个 Cargo 包，应用领域库与桌面二进制是同一包的两个目标。command、scene、jobs、session 先作为模块存在，出现独立复用需求后再拆 crate。

```text
axmol/
  Cargo.toml                         # virtual workspace
  crates/axmol-core/                    # ID、拓扑、坐标、属性、科学基础运算
  crates/axmol-io/                      # 格式适配、导入诊断、帧源
  crates/axmol-select/                  # AST、求值、属性索引和空间查询
  crates/axmol-app/src/lib.rs           # Document 与 scene selection
  crates/axmol-app/src/main.rs          # eframe/egui 宿主（desktop feature）
  crates/axmol-render/                  # wgpu 资源、pass、shader、readback
  docs/
```

`axmol-app` 内部先安排 `representation/`，其中几何计算不能依赖 egui/wgpu。到 cartoon 阶段，若需要独立基准与离线复用，再抽出 `axmol-repr`。暂不为 sphere、stick、cartoon 各建 crate。

静态依赖要求：`core` 不依赖其他项目 crate；`io/select` 依赖 `core`；`app` 依赖 `core/io/select`；`render` 只依赖 `core` 中的基础类型和自身渲染输入协议；应用包内的桌面目标负责把领域数据转成 renderer 输入。关闭 `desktop` feature 后，应用包的依赖树只有 core 和 select。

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

这里画的是运行时数据流，不是每条边都代表 Cargo 依赖。避免让 renderer 为了获取数据而反向查询 Document，也避免把完整 Document 每帧复制给 renderer。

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
- `AtomKey` 是拓扑内稳定身份；`AtomIndex` 是当前紧凑数组的位置。仅在拓扑不可变时可以稳定映射，不能向外暴露裸下标作为永久身份。
- `ObjectKey` 建议使用带代数的运行时句柄；会话使用持久 Object UUID 和可序列化 atom key，并在加载时重建运行时映射。
- 多个对象可以共享 `Arc<Topology>`；每个场景实例另有 transform 和 InstanceId。
- 内部 frame/state 从 0 开始；面向用户的状态编号从 1 开始，命令边界统一转换。

### 5.2 拓扑与坐标

初期 CPU 坐标建议使用 f64，GPU 数据使用相对局部原点的 f32。这样测量计算不必依赖 GPU 精度；代价是单帧 CPU 坐标内存增加，应通过有界帧缓存解决。后续确有必要再加入显式 f32 帧存储策略，并记录精度行为。

`present` 使缺失坐标不必用 NaN 哨兵表示。帧数组按当前 topology 索引对齐；不存在的坐标不得参与包围盒、距离、选择或 GPU 实例生成。occupancy、B-factor 等可能随 model 变化的观察属性放在帧属性中，允许共享默认列并用 override 节省内存。

固定拓扑轨迹可以复用拓扑；每帧携带 `TopologyId` 和 `TopologyRevision`，两者共同校验兼容性。多个 MODEL 不保证原子集合和顺序相同。导入器先按化学身份匹配，再选择共享拓扑加缺失掩码，或拆成独立结构；不得只按行号叠帧。PyMOL 的测试已有不同 model 原子数不同的案例。[P5]

### 5.3 元数据和化学语义

残基需要同时保存内部 ID、`auth_seq_id`、`label_seq_id`、插入码；链保存 `auth_asym_id` 和 `label_asym_id`。字符串编号和缺失值应原样保留，数值范围比较使用可解析的数值投影。不要把所有 chain 压成一个 char。[P6]

建议把反复出现的 atom name、residue name、chain name 做字符串池化；坐标、颜色、半径和掩码保持连续数组。首期不追求所有字段完全 SoA，避免 accessor 复杂度超过收益。

altloc 必须保留，并给出明确活动构象策略。同一残基关联原子的构象选择应保持一致，不能逐原子挑最高 occupancy 后拼出不存在的混合构象。显式兼容的空白 altloc 原子可与选定构象共用；推断键必须遵守构象兼容规则。

键应至少保存 `order`、`kind` 和 `source`。区分共价键、配位连接，以及未知键级；输入文件、化学组件字典、几何推断的来源不能混为一谈。建议优先采用可靠显式连接和模板，冲突给诊断；距离推断只作为受约束的兜底，使用共价半径与价态/构象规则，不把 VdW 半径直接当成成键半径。PyMOL CIF reader 单独处理组件键和 struct_conn。[P6]

`polymer/organic/solvent/ion` 应建立明确分类表和推断来源。不能把 HETATM 等同于 ligand，也不能把未知化合物悄悄归入某类。

## 6. 文件层：选择适配器，不泄漏第三方模型

建议统一入口返回 `ImportResult { structures, warnings, provenance }`。warnings 包含格式、字段/记录位置、严重程度和是否影响科学解释；遇到不支持的必需语义时应失败或降级并明确报告。

当前 `axmol-io` 的零依赖 mmCIF adapter 已实现 tokenizer、loop 表和 `_atom_site` 归一化，并保留 author/label 编号、插入码、altloc、source ID、元素、formal charge、model correspondence、`_cell` 与显式 `_struct_conn`。它不读取 fractional coordinate、`chem_comp_bond`、assembly、二级结构或任意 CIF category，也不提供写出；这些能力不能因基础 adapter 已存在而被视为已完成。

PDB/mmCIF 先做解析器评估。pdbtbx 可作为纯 Rust 候选，但其 README 明确列出多类元数据与连接/二级结构支持缺口，因此不能仅凭“支持 mmCIF”就认定满足 PyMOL 类需求。[E7]

建议以固定 fixture 比较第三方 parser 和项目补充解析所需成本。允许复用 tokenizer/parser，归一化层由 AXMol 控制；若必须通过大量补丁才能保留字段，再考虑更换后端。外部库的数据类型不进入 core 的公共 API。

优先级：PDB/mmCIF -> SDF -> XYZ/MOL2 -> XTC/DCD 等轨迹。SDF/MOL2 的显式键级与立体信息应保留；XYZ 无键语义时必须标明推断行为。格式写出和读取分别列能力，支持读取不代表无损 round-trip。

为文件、解压、轨迹帧数和表面内存设置预算；超预算显示诊断并允许取消。会话保存采用版本化的显式数据 schema，包含来源路径/内容摘要、导入策略、对象、选择、表示和视图；不保存 GPU 句柄。引用源文件变化时要求重新导入或报告，不按旧数组下标恢复选择。

## 7. 文档状态与命令执行

建议状态分为四类：

| 状态 | 内容 | 所有者 |
| --- | --- | --- |
| Document | 对象、结构引用、命名选择、表示配置、测量 | axmol-app |
| ViewState | camera、viewport、clip、显示帧、活动工具 | axmol-app 的视图模块 |
| UiState | 面板展开、输入草稿、hover、布局 | desktop |
| DerivedState | 空间索引、几何、GPU buffer、readback | 各计算模块和 renderer |

第一条 `load/show/color/select` 功能就经过相同命令执行器。建议接口返回状态变更、可撤销补丁和需要执行的任务描述。GUI 直接产生 typed Command，文本入口只负责词法、语法、参数绑定和错误定位。

处理流程：解析 -> 解析对象/选择引用 -> 校验 -> 原子提交状态变化 -> 发出变更通知和任务。业务修改失败时不留下半个对象或半套样式。

轨迹播放 tick、鼠标 hover 等瞬时事件不写入撤销历史；一段相机拖动或滑条调整合并为一次可撤销操作。撤销保存相关状态的前后补丁，不复制所有帧和 GPU 资源。

异步 `load` 的 history 在导入成功提交时形成。撤销或删除对象应取消相关任务，并使旧结果无法复活对象。脚本中的 `load` 默认等待成功或失败后再执行依赖它的下一命令；GUI 文件加载可以非阻塞。

首期命令子集建议：`load / delete / show / hide / color / select / zoom / distance / save_session / export_png`。路径支持空格与引号，选择表达式保留括号。PyMOL 是行为参考，兼容项通过 fixture 明确列出；未支持的命令报错，不宣称完整 PyMOL 兼容。[P7]

## 8. 选择系统

建议采用 `tokens -> AST -> query plan -> AtomSet`，先用递归下降或现成 parser 库处理明确的小语法。`AtomSet` 按对象存位图，附 topology revision，不能跨不同原子顺序直接做位运算。

当前 `axmol-select` 已实现 topology-bound `AtomSet`、递归下降 parser 和静态 evaluator；`axmol-app` 实现 document-owned object/instance scene、冻结或显式 live 的 named query、`within`/`around`/`byres` 与 PBC evaluator。已支持 `all`、`none`、`chain`、`resi`、`label_resi`、`name`、`element`、`object`、`instance`、bare named reference、括号和 `not/and/or`，优先级为 `not > and > or`；`chain` 与 `resi` 默认匹配 author 字段，`label_resi` 显式匹配 label 编号。空间计算使用 scene coordinate 和 angstrom；`around` 排除 source，`within` 包含临界值。PBC 必须显式选用，当前仅允许相同、未平移 instance 与相等 unit cell；缺失坐标不参与。没有空间索引、任意矩阵变换或 active-altloc 策略。

最小语义契约：

- 支持括号、`not`、`and`、`or`，布尔优先级为 `not > and > or`。
- `chain/resi/name/element` 是结构属性谓词；`chain` 和 `resi` 默认面向作者编号，另提供显式 label 编号选择器。
- `within`、`around`、`byres` 是独立 AST 节点，距离单位为 angstrom；复杂表达式要求或推荐括号，具体优先级在兼容规范中逐例测试。
- `A within d of B` 返回 A 的满足距离条件的成员；`B around d` 返回邻域并排除 B 本身。临界距离是否包含等号也写进规范。
- `byres(...)` 按真正 ResidueId 扩展，不能只按残基数字相等合并不同链和对象。
- 命名选择默认是执行时冻结的成员集合；另设显式 live query，逐帧空间选择才自动重算。
- 命名表达式引用要检测循环；导入/删除/拓扑变化后不能静默使用过期集合。

空间距离默认使用当前显示状态、应用对象/实例变换后的场景坐标，不启用 PBC minimum-image。PBC 是显式查询模式，需要相容的周期盒；assembly 副本需保留 instance 身份，不能把多个位置无条件折叠为同一个 AtomRef。

第一版先做原子级和残基级选择。assembly 暂只保留数据和实例接口；开放副本选择时扩展结果为 `(object, instance, atom)`，并明确命令是作用于单个实例还是共享结构。

属性查询缓存只依赖拓扑和属性 revision；空间查询还依赖 frame、坐标、transform 和 PBC 配置。先用 CPU 网格或空间树优化半径查询，避免每次 `within` 都做全量两两距离；并行化是否有收益要测量。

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

流程建议：识别聚合物与主链 -> 按缺失和断链切分 -> 读取/计算二级结构 -> 曲线采样 -> 稳定截面标架 -> 挤出网格 -> 残基归属。

不能只靠连续的 CA 列表跨缺失残基拉线；也不能从 C 原子名推断一切。采用 parallel-transport 等稳定标架的目的，是减少直线段和拐点处截面突然翻转；该选择仍需曲线 fixture 验证。缺失二级结构时先显示明确的 trace/coil，独立计算二级结构要单列算法和验证工作。核酸使用自己的主链/碱基表示规则。

### 9.2 Surface

建议以明确 surface kind 开始：

- VdW：原子半径球并集的边界。
- SAS：使用半径 `r_i + probe` 的球并集边界近似；溶剂可达性和内部空腔是否纳入必须另外定义。
- SES：需要处理探针排除区域与再入表面，不能把膨胀球边界直接标成 SES。

一个可验证的 VdW 隐式场为 `f(x) = min_i(||x - c_i|| - r_i)`，取零等值面。把半径换成 `r_i + probe` 得到膨胀球并集的零等值面；Marching Cubes 负责提取等值面，不能替代科学定义本身。不要把这个 min 场在所有区域都当成精确欧氏 signed distance。

首期使用 CPU 可取消任务、空间裁剪和网格预算，并选择经过验证的等值面库/实现。缓存键包含坐标、半径集合、probe、网格间距、target、空腔规则和算法版本。平滑会改变几何，默认关闭或明确记录；视觉平滑的网格不能无验证地用于面积和体积报告。

SES 作为独立里程碑，先用单球、相交双球、狭缝和空腔等解析/参考案例确定精度，再考虑 GPU compute。PyMOL 的表面源码包含独立探针、溶剂点和裁剪处理；Rust Mol Viewer README 则明确称其表面为 SAS。[P8, E4]

## 10. 渲染与交互边界

### 10.1 窗口宿主与 GPU 资源

建议 UI 和分子视口共享同一组 Device/Queue。renderer 接受 GPU 上下文、目标 TextureView、尺寸及渲染数据，不持有 Window，不负责文件访问。

首个原型优先采用独立离屏颜色/深度纹理：分子 pass 在 egui 主 pass 之前执行，UI 再显示同设备上的纹理。这样 depth、MSAA、picking 和导出更易独立；代价是纹理内存和一次合成。不得在显示路径中 GPU -> CPU -> GPU 来回复制图像。

egui 的 `paint` 位于其主 render pass 内，不适合作为任意额外 pass 的唯一入口；需利用 prepare 阶段或宿主预渲染安排自己的 pass。[E1] 原型必须验证命令提交顺序、资源生命周期、resize、DPI、最小化零尺寸、菜单覆盖和异步 readback。只有发现无法合理解决的宿主限制，再换自有 winit 循环。

此前的 M0 两球宿主采用该路径：`axmol-render` 在 `prepare` 阶段向独立 RGBA8Unorm/depth target 绘制两个实例化球，演示宿主再通过 native texture 显示到 egui；相机支持透视/正交、拖拽 orbit 和滚轮缩放。该宿主已由分子桌面程序取代。当前的分子视口使用 CPU 深度与 atom ID 缓冲，并将颜色缓冲作为 egui 纹理显示。

### 10.2 渲染路径

建议固定 pass 顺序，暂不自建通用 render graph 框架：opaque -> 可选透明 -> 高亮/轮廓 -> UI 合成；ID picking 按需单独执行，截图使用独立尺寸目标。是否 depth pre-pass、SSAO、OIT 都由阶段需求和测量决定。

球和棒先用共享 mesh + instancing。透明表面出现后再验证 weighted blended OIT 等近似方案；必须记录其近似行为和与不透明深度的关系。不要承诺按物体排序的 alpha blending 对交叠表面总是正确。

后续按实测瓶颈考虑解析球/圆柱 impostor、LOD、frustum culling、compute culling、indirect draw。impostor 必须输出与曲面一致的深度，并与裁剪、近裁剪面、正交/透视和拾取共享几何约定。

GPU 结构使用明确布局和字段对齐，独立于 CPU 领域类型；不能直接把含 Rust String 或任意 glam 类型的 Atom 内存上传。CPU -> GPU 转换处检查 stride、有限坐标、ID 范围和缓冲大小。

性能热点优先维护坐标/半径/颜色的分离缓冲；换帧尽量只上传坐标，换颜色不重建主链或表面。小型 MVP 允许整段相关 buffer 更新，先保证失效范围正确再优化局部上传。

### 10.3 Picking

CPU ray-sphere 适合早期球表示验证，但要尊重活动构象、显示半径、可见掩码、剪裁和遮挡。进入 sticks/cartoon 后，统一命中协议比算法先后更重要。

```text
PickHit = object + instance + state + target + request_revision
target  = Atom | Bond | Residue | SurfacePrimitive | Measurement
```

GPU picking 建议使用支持的整数 render target，0 表示背景，紧凑 ID 查表得到 PickHit。先采用单采样 ID pass；不能把 RGB 显示颜色当作科学身份，也不能对 ID 使用颜色混合或普通 MSAA 颜色 resolve。

读回异步执行，遵守所选 wgpu 版本的 copy/map 对齐与资源规则。请求记录 viewport/DPI/camera/scene/frame revision，结果回来时匹配版本，否则丢弃或重新请求。hover 限频，不因鼠标每次移动而同步等待 GPU。

surface 点击优先返回表面位置和 primitive，不伪称其必然属于一个原子；最近原子归属作为单独的可解释结果。透明对象是否可穿透选择也应成为确定的交互策略。PyMOL Picking 已把对象、状态和命中元素分开建模。[P4]

## 11. 后台任务与缓存失效

建议首期 UI 主线程同时拥有 Document 和 GPU 提交；文件解码、空间索引和 CPU 几何在工作线程执行。worker 接收不可变 Arc 快照并返回结果，不直接改 Document。不要从一开始用一个覆盖整个 AppState 的 Arc<Mutex<_>>。

CPU 计算可选 Rayon，有界 I/O worker 和消息通道负责加载；尚无网络和复杂异步 I/O 需求时，不强制引入 Tokio。长任务必须能取消、报告进度、限制内存，并避免同时占满所有核心影响 UI。

任务标识建议含 `object generation + topology revision + coordinate revision + representation revision + parameter hash`。结果提交前重新核对；对象被删除、重新导入、切帧或改变参数后，旧结果必须失效。进度消息可以合并，队列不能无限增长。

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

**本轮没有实测结果。** 未找到可靠来源支持“百万原子一定实时”或“egui 比 Slint/Bevy 快”的项目级判断。Rust Mol Viewer 自述的加速数字不能直接用于本项目预算；本轮读到的 benchmark.rs 包含 CPU Instant 计时辅助，单凭该文件不足以证明完整 GPU 执行时间测量。[E4, E5]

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
