## 2026-12-04 GPU 等值面提取策略

- 检索问题：GPU 10a 如何稳定处理相邻立方网格的等值面共享边界。
- 检索原因：原计划采用 Marching Cubes 33。实现时需要核实该路径是否适合当前单次 compute、原子归属和固定输出容量的设计。
- 来源列表：[Merry 与 Held 2011 技术报告，第 3.5 节](https://pubs.cs.uct.ac.za/id/eprint/737/1/mls-cpu-techrep.pdf#page=6)；[Carneiro、Silva 与 Kaufman，Tetra-Cubes，SIBGRAPI 1996](https://www.visgraf.impa.br/sibgrapi96/trabs/pdf/a26.pdf)。同时检查本地 Mol* 固定提交中的 Marching Cubes 33 GPU 实现和容量管理，未执行 Mol* 测试。
- 关键结论：立方单元独立分类可能对共享面产生不一致三角连接。把立方单元按一致的六四面体方案拆分可在共享面使用一致对角线，减少该类拓扑歧义；代价是三角形数增加。AXMol 采用固定 Freudenthal 分解、全局格点边端排序、原子归属映射和整网格容量失败。
- 对实施计划的影响：首版 10a 的网格提取从 Marching Cubes 33 改为六四面体。数值准确度和闭合边在 Metal 适配器上实测，性能开销保留为后续基准问题。
- 未解决问题：大分子上的提取帧时、显存占用和结构简化策略尚未测量；未与 Marching Cubes 33 做同机速度对比。

## 2026-12-05 SES 探针距离和外部连通性

- 检索问题：SES 如何在膨胀后的原子球边界上恢复接触面和再入面。
- 检索原因：确定 10c 对外部探针中心、封闭空腔与再入几何的处理方法。
- 来源列表：[Xu 与 Zhang，EDTSurf，2009，Methods](https://journals.plos.org/plosone/article?id=10.1371/journal.pone.0008140)。另查本地 ChimeraX 提交 `1d862c609de6a7de8779e75046783bd896e034f6` 的 `ses_surface_geometry`。
- 关键结论：EDTSurf 描述以膨胀和距离腐蚀求 SES。核查的 ChimeraX 实现以第一次等值面的顶点作探针中心，并对第二次提取的连通片作筛选。
- 对实施计划的影响：CPU 在膨胀球外判断探针中心是否可与外界连通，再插值得到轴向边界样本。GPU 计算有限范围内到边界样本的欧氏距离。定量依据使用连续解析构型和 CPU 全种子搜索。
- 未解决问题：与 Mol* 或 ChimeraX 在相同原子、半径、间距及空腔策略下的真实结构定量对照待做。
