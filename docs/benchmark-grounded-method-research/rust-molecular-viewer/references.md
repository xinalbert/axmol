# AXMol 文献与源码阅读索引

更新：2026-09-15。为实施建立阅读入口，不是完成算法复现或全面文献综述的声明。读取深度和失败记录见 [source-tracking.md](source-tracking.md)。

## 基础文献

### R1：蛋白二级结构

Kabsch, W.; Sander, C. (1983). *Dictionary of protein secondary structure: Pattern recognition of hydrogen-bonded and geometrical features*. Biopolymers, 22(12), 2577-2637. DOI: `10.1002/bip.360221211`。[出版方页面与摘要](https://onlinelibrary.wiley.com/doi/10.1002/bip.360221211)

用途：M3 的二级结构赋值依据。本文方法利用坐标中的氢键与几何模式识别二级结构；它与显示端生成平滑 ribbon 网格是不同步骤。实施前阅读具体判定规则、缺失主链处理和类别映射，再确定采用外部实现还是自有算法。

核查状态：已核对题录与摘要，未通读全文或运行 DSSP。下一步验证属于 M3；不得把文件 HELIX/SHEET 注释与计算结果无说明地混合。

### R2：分子表面

Connolly, M. L. (1983). *Solvent-accessible surfaces of proteins and nucleic acids*. Science, 221(4612), 709-713. DOI: `10.1126/science.6879170`。[PubMed 题录与原论文摘要](https://pubmed.ncbi.nlm.nih.gov/6879170/)

用途：M3/M5 表面算法的基础阅读。摘要介绍分子平滑轮廓的解析构造及面积、体积计算。具体实现仍需核对探针、接触/再入表面和空腔约定，不能只凭论文标题给某种网格贴 SAS 或 SES 标签。

核查状态：已核对题录与摘要，出版方正文访问返回 403；未核实全文公式或复现数值结果。当前 VdW/SAS 原型与后续 SES 验证仍按架构中的独立阶段执行。

### R3：等值面提取

Lorensen, W. E.; Cline, H. E. (1987). *Marching Cubes: A High Resolution 3D Surface Construction Algorithm*. Computer Graphics, 21(4), 163-169。[原论文 PDF，Columbia 托管](https://www.cs.columbia.edu/~cxz/teaching/E6998_f16/lorenson-and-cline-1987.pdf)

用途：M3 从标量场生成三角网格。论文以局部体素配置确定拓扑，并插值顶点、利用梯度构造法线。AXMol 需另外验证边界、退化配置、网格拼接和分辨率收敛；等值面提取本身不决定分子表面的科学含义。

核查状态：已取得 PDF 文本并核查题录、摘要及算法入口章节；未完成全部配置或实现验证。检索出现会议版与期刊版 DOI，此处保留已核实的原论文链接，不混用版本。

AXMol 10a 首版实际采用六四面体立方分解。单元内四面体使用同一个空间对角线，邻接单元共享面因此使用同一对角线。该路径旨在统一面内三角划分和避免不一致接缝，不复现 Marching Cubes 33 的拓扑判定，也会产生更多三角形。六四面体等值面提取的拓扑处理依据见 [Merry 与 Held，MLS reconstruction from noisy point sets（2011 技术报告）](https://pubs.cs.uct.ac.za/id/eprint/737/1/mls-cpu-techrep.pdf#page=6) 与 [Carneiro、Silva、Kaufman，Tetra-Cubes（SIBGRAPI 1996）](https://www.visgraf.impa.br/sibgrapi96/trabs/pdf/a26.pdf)。AXMol 的性能、接缝和数值表现仍按本地 adapter 验证，来源引用不表示实现已验证。

## 源码与工程资料

| 主题 | 入口 | 建议关注 |
| --- | --- | --- |
| PyMOL 数据模型 | 本地 `layer2/ObjectMolecule.h`、`CoordSet.h` | 拓扑/帧/索引映射 |
| PyMOL 表示 | `layer1/Rep.h`、`layer2/RepCartoon.cpp`、`RepSurface.cpp` | 表示失效、主链与表面流程 |
| PyMOL 选择与拾取 | `layer3/Selector.cpp`、`layer1/Picking.h` | 身份、状态、选择语义 |
| PyMOL 导入及回归 | `layer2/CifMoleculeReader.cpp`、`testing/tests/api/cif.py` | 编号、连接、不同 model 原子集合 |
| egui GPU 接入 | [Callback 实现](https://github.com/emilk/egui/blob/main/crates/egui-wgpu/src/renderer.rs) | prepare/paint、命令提交与纹理生命周期 |
| 桌面宿主 | [eframe 清单](https://github.com/emilk/egui/blob/main/crates/eframe/Cargo.toml) | 后端及发布版本依赖兼容 |
| Rust 分子渲染参考 | [Rust Mol Viewer](https://github.com/Tyxop/Rust-mol-viewer) | 实例化、表示和轨迹；能力自述不等于独立验证 |
| 导入候选 | [pdbtbx](https://github.com/douweschulte/pdbtbx) | 所需字段的保留情况，而非只看格式名称 |

PyMOL 路径均相对于用户提供的参考根目录，绝对位置与基础提交记录在 [来源记录](source-tracking.md)。这些工程入口沿用初次评估的读取结果，本次未重新验证其分支现状。

## 阅读顺序与记录要求

1. M0/M1：先读数据结构、CIF reader、相关测试和 egui callback，落实数据身份与宿主边界。
2. M3 cartoon：读 R1 与主链表示源码，再确定几何算法和测试样本。
3. M3 surface：读 R2/R3 与表面源码，先定义科学类型，再选择场构造和网格提取方法。
4. M5 SES：补充原始方法、可维护实现及数值对照；本索引中的摘要级阅读不足以完成算法选型。

后续新增引用记录标题、作者/维护者、年份或 commit、DOI/URL、读取范围、适用模块及验证问题。正文依据不足时标明未核实，不把论文引用当成实现已正确的证明。
