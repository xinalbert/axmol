# 分子属性着色方法对照

2026-12-08 核查 Discovery Studio 的公开产品和社区资料，以及 ChimeraX 用户指南和源码（提交 `ce6f2b3fe31388d98a76a9a435da8a91a61179bb`）。范围包括属性的计算对象、单位、表面取值和 `C` 菜单的着色范围。

| 属性 | Discovery Studio | ChimeraX 及可复现参考 |
| --- | --- | --- |
| 芳香性 | 官方确认有受体相互作用表面。公开应用论文图 4 用 **Edge / Face** 作图例，能确认它展示方向类别。具体环识别、角度和权重未查到。 [产品说明](https://www.3ds.com/products/biovia/discovery-studio/visualization) · [论文图 4](https://pmc.ncbi.nlm.nih.gov/articles/PMC10951604/pdf/#page=6) | 可用明确的化学模型判断环和原子的芳香性，例如 RDKit 规则考虑原子环境、π 电子数和稠合环。若要标出表面的 Face / Edge，可另行定义以芳香环质心和法向为基准的空间投影，并公开角度及距离规则。 [RDKit 芳香性说明](https://www.rdkit.org/docs/RDKit_Book.html#aromaticity) |
| 电荷 | 公开资料不足以确认 **Display Receptor Surfaces → Charge** 的具体赋值或投影。另有商业模块的 CHARMM、溶剂与电离计算，适用各自协议。 [BIOVIA 蛋白溶解度白皮书](https://www.3ds.com/fileadmin/PRODUCTS-SERVICES/BIOVIA/PDF/biovia-discovery-studio-protein-solubility.pdf) | `coulombic` 从各原子的部分电荷和距离求库仑电势。默认介电项随距离变化（ε = 4d），在表面顶点沿法向外移 1.4 Å 处取值，默认阈值 −10 / 0 / +10 kcal/(mol·e)，红 / 白 / 蓝。标准残基查电荷表，必要时用 Antechamber 为非标准残基赋电荷。 [用户指南](https://www.rbvi.ucsf.edu/chimerax/docs/user/commands/coulombic.html) · [命令实现](https://github.com/RBVI/ChimeraX/blob/ce6f2b3fe31388d98a76a9a435da8a91a61179bb/src/bundles/coulombic/src/cmd.py#L28-L39) |
| 疏水性 | BIOVIA 社区另有 **Protein → Hydrophobicity** 加 **Surface → Parent Color** 的工作流，明确把氨基酸残基尺度映射到表面。该帖未注明尺度名称。 **Display Receptor Surfaces** 的独立面板使用的尺度、平滑和采样仍未核实。 [BIOVIA 操作说明](https://3dswym.3dexperience.3ds.com/question/biovia-drug-discovery-development/color-surface-by-hydrophobicity_0yBv4X0bTT6LX5y3O0H3zQ) | ChimeraX 可以导入 Kyte–Doolittle 残基属性走 `color byattribute`，也可运行蛋白 `mlp`，按原子亲脂片段系数和距离衰减计算空间场。默认 Fauchère 权重为 `exp(-d)`，截断 5 Å，网格间距 1 Å。非蛋白原子不参与这套蛋白 MLP。 [官方示例](https://rbvi.github.io/chimerax-recipes/surface_residues/surface_residues.html) · [MLP 指南](https://www.rbvi.ucsf.edu/chimerax/docs/user/commands/mlp.html) · [实现](https://github.com/RBVI/ChimeraX/blob/ce6f2b3fe31388d98a76a9a435da8a91a61179bb/src/bundles/mlp/_mlp/mlp.cpp#L85-L101) |
| 可电离性 | 公开应用论文图例为 **Acidic / Basic**。具体识别规则、适用官能团、阈值或 pH 依赖未查到。 [论文图 4](https://pmc.ncbi.nlm.nih.gov/articles/PMC10951604/pdf/#page=6) | 可借鉴 RDKit SMARTS 定义酸性或碱性位点，保留中性或未识别状态。若需要指定 pH 下的质子化比例，另用环境相关的 pKa 预测，例如蛋白 PROPKA3，并记录假设。 [RDKit 特征规则](https://github.com/rdkit/rdkit/blob/master/Docs/Book/data/MinimalFeatures.fdef) · [PROPKA3 原论文](https://doi.org/10.1021/ct100578z) |
| SAS / SASA | 官方社区确认显示整分子、逐残基及侧链溶剂可及面积。计算方法由本机 **Structure → Solvent Accessibility → Solvent Accessible Surface** 的 Theory 文档说明，社区帖明确称其为 DS 内部方法。公开贴文没有给出数值实现。 [BIOVIA SASA 说明](https://3dswym.3dexperience.3ds.com/post/biovia-drug-discovery-development/info-solvent-accessible-surface-area-calculation_-rX-U73qQs6mvM8no-qthw) | `measure sasa` 将选定输入原子的半径加 1.4 Å，计算相交球并集的各球外露面积。面积单位 Å²，逐残基面积为原子面积之和。当前源码使用解析面积例程，极少数退化交点可返回失败。选定计算原子之外的原子不参与遮挡，另可用 `sum` 指定汇总子集。 [命令源码](https://github.com/RBVI/ChimeraX/blob/ce6f2b3fe31388d98a76a9a435da8a91a61179bb/src/bundles/surface/src/measure_sasacmd.py#L25-L77) · [面积例程](https://github.com/RBVI/ChimeraX/blob/ce6f2b3fe31388d98a76a9a435da8a91a61179bb/src/bundles/surface/src/sasa.py#L481-L494) |

## 与 AXMol 的对应

- **跨表示的属性映射。** `C → Surface` 与全部表示复用同一属性、色阶和选择。将原子值映射到原子、键端和表面所属原子。原子级属性应用到 cartoon 时，先求有效原子值的残基平均，再通过色阶转换。残基级属性直接取残基值。ChimeraX 的属性着色采用此类语义。 [ChimeraX color byattribute](https://www.rbvi.ucsf.edu/chimerax/docs/user/commands/color.html#byattribute)
- **空间场。** 在 Surface 区提供独立的 Coulombic ESP 和蛋白 MLP，明确显示方法、单位、输入和取样面的偏移。部分电荷、形式电荷和残基名义电荷各自命名。ESP 可先支持带已知部分电荷的输入，并记录每份电荷的来源。芳香环方向投影需要定义并验证角度和距离，可用平面环的正上方、侧面和远处作为基准。
- **色阶与预设。** 连续量使用低、中、高三个显式数值和三个颜色。可先配 ESP 红白蓝、Kyte–Doolittle 蓝白橙、SASA 顺序色阶。酸性／中性／碱性和芳香 Edge／无类别／Face 使用分类色卡。分类规则及判定阈值单独定义。
- **面积基准。** 用单球、两球相交及包含情况验证面积和遮挡规则。再用 1CRN、一个多链复合物与 FreeSASA 或 ChimeraX 比较，固定原子集合、元素半径、探针、氢原子、配体与水策略，分原子和残基比较误差。已对 256、512 和 960 点做收敛对照。 [Shrake–Rupley 1973](https://doi.org/10.1016/0022-2836(73)90011-9) · [FreeSASA](https://pmc.ncbi.nlm.nih.gov/articles/PMC4776673/)
- **发布范围。** AXMol 已接入原子与残基三点色阶、Cartoon 残基平均、标准蛋白侧链电离位点及 Surface Coulombic。Coulombic 使用导入部分电荷，每对象的直接求和上限为 8192 个原子。蛋白 MLP、按芳香环方向投影的 Face／Edge，以及 pKa 相关质子化仍列为后续选项。

尚未找到将 Discovery Studio 原生五种表面与 ChimeraX 在相同输入及参数下逐点比较的公开基准。上述方法对照使用各自文档、ChimeraX 固定提交与原始论文。


## SASA 与 Metal 实测

2026-12-08 在 Apple M4 上读取项目的 1CRN 和 1TII 夹具。FreeSASA 2.2.1 用 Lee–Richards、500 slices。两个程序使用同一份 AXMol 浮点坐标、元素半径、1.4 Å 探针及完整原子集合。误差单位为 Å²。

| 结构 | 原子数 | AXMol 960 点总面积 | FreeSASA 总面积 | 原子 MAE | 残基 MAE |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1CRN | 327 | 2970.152 | 2971.227 | 0.103 | 0.275 |
| 1TII | 5684 | 26513.775 | 26501.630 | 0.061 | 0.201 |

1CRN 在 256、512、960 点下的原子 MAE 分别为 0.278、0.158、0.103 Å²，1TII 分别为 0.168、0.099、0.061 Å²。首版采用 960 点。在 Metal 上核对了表面疏水性、原子 SASA、Cartoon 及正负电荷 PQR 的 Coulombic 输出。相同取景和几何下重新着色改变 RGB，alpha 逐像素一致。1.35 会话重开后的 Cartoon 与 Coulombic PNG 均逐 RGBA 字节一致。
