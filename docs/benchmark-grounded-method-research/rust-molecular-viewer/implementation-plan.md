# AXMol 实施计划

截至 2026-12-04，M0 双球原型已从 workspace 移除，桌面 wgpu 后端由 eframe 管理。根 workspace 的桌面入口现运行 CPU 分子视口，已接入真实文件导入、选择、测量和 PNG 输出。GPU 分子表示、GPU picking/readback 与性能验收仍待实施。基础 mmCIF 和 PBC 的边界见[当前进度](../../project-implementation-tracker/current.md)，源码入口见[源码布局](../../../crates/README.md)。

架构依据见 [架构评估](architecture.md)，参考代码和来源见 [来源记录](source-tracking.md)。本计划以一名熟悉 Rust、具备基础 GPU 开发经验的开发者全职投入为估算假设；工期是规划判断，非 benchmark 或交付承诺。

## 1. 里程碑和退出条件

| 阶段 | 建议范围 | 完成条件 | 粗估投入 |
| --- | --- | --- | --- |
| M0 技术原型 | 宿主、深度、offscreen、输入、导入样本、最小命令 | 能加载含身份信息的分子，旋转、拾取、报告原子；通过 DPI/resize；确定宿主和 parser | 1-2 人周 |
| M1 数据闭环 | workspace/core/io；PDB/mmCIF；帧、编号、altloc、键来源 | 异常 fixture 全部有确定结果，未知/缺失不静默丢失；命令可无 GUI 测试 | 2-3 人周 |
| M2 可用 Viewer | 球棒线、多个对象、选择、测量、控制台、会话、PNG、基础撤销 | 从加载到选配体、着色、测距、保存恢复可完整完成；性能目标校准并记录 | 3-5 人周 |
| M3 科研表达 | 蛋白 cartoon、二级结构来源、VdW/SAS 表面、透明/高亮 | 断链正确；表面 kind 与参数可追溯；可取消、旧任务结果不覆盖新状态 | 4-7 人周 |
| M4 轨迹与发行 | 固定拓扑帧源、预读、seek、PBC 策略、三平台回归和打包 | 内存有界、帧身份正确；安装/字体/文件路径/设备丢失有验证 | 3-6 人周 |
| M5 高级能力 | SES、体数据、Python API、离线高质量出图、编辑 | 各项独立需求与算法验证通过 | 不在本轮可靠估算范围内 |

M0-M2 合计约 6-10 人周，达到有边界的可用 viewer；M0-M4 约 13-23 人周，尚不等于替代完整 PyMOL。若需要从头学习图形管线、重写完整 mmCIF parser 或实现 SES，应重新估算。已完成的 core 基础不替代 M0 的端到端原型验收，后续仍以 M0 的实际产出校准时间。

## 2. M0 的具体任务

1. 在根目录建立 virtual workspace，成员源码位于 `crates/axmol-*`，再建立工具链锁。按同一个 egui 发布系列选择 egui/eframe/wgpu/winit，使用 `cargo tree -d` 检查重复依赖，并确认跨 API 传递的是兼容的 wgpu 类型。
2. eframe wgpu 宿主展示一个离屏分子视口，独立 color/depth pass，接入 egui 面板。先验证两个遮挡球，再用真实小分子。

M0 曾用双球原型验证 color/depth pass。当前桌面程序对真实分子使用 CPU 光栅器，PNG 读取含 egui 叠加层的显示帧。

3. 实现最小 OrbitCamera，支持透视和正交；覆盖右手系、深度约定、zoom、clip、DPI 和窗口坐标到 viewport 坐标变换。
4. 创建最小 `Command::Load`、`Command::Select`、`Command::Color` 与 Document。相同操作从按钮和测试入口得到同样的领域状态。
5. PDB adapter 已覆盖作者编号、插入码、altloc、occupancy、B-factor、CRYST1、CONECT 及按身份匹配的多 model；基础 mmCIF adapter 已覆盖 `_atom_site`、`_cell`、`_struct_conn` 与同一 identity 的多 model 对齐。固定的 RCSB 1CRN PDB/mmCIF snapshot 已验证这些当前范围；其余 mmCIF category 或第三方 parser 的适配成本尚未评估。
6. 球实例绘制与 CPU 初始拾取；另做小型整数 ID pass/readback 验证，避免后期才发现宿主限制。
7. 运行固定 10k/100k 合成球场景，测首帧、p95 帧时、近景覆盖影响；记录结果，不提前接受“百万原子”宣传指标。
8. 决策记录：宿主保留 eframe 或切到 winit，说明具体证据；解析器采用/补充/更换，列未覆盖语义。

M0 不需要漂亮的全套菜单，但必须覆盖科学身份和输入/渲染接入；它应形成随后可保留的垂直功能链。

## 3. M1-M2 验收脚本

以下是拟议命令子集，不表示当前可运行，也不表示完整 PyMOL 语法兼容：

```text
load "crates/test-data/protein-ligand.cif", complex
select ligand, organic
show sticks, ligand
color green, ligand
select pocket, byres (polymer within 5 of ligand)
show spheres, pocket
zoom ligand
save_session "roundtrip.axmol"
export_png "view.png"
```

验收记录应包含对象/原子身份、选择成员、表示掩码、颜色策略和摄像机，而不仅是截图。额外完成鼠标选两个原子测距，支持撤销，以及关闭后重新打开会话。

`organic` 的 fixture 要给出明确化学分类参考。`within` 必须包含等于阈值、空选择、对象变换、两对象相同 atom serial、不同链相同残基编号等用例。

异步验收：加载过程中仍能旋转已有对象；加载取消不生成半成品；删除对象后旧任务不能使对象重新出现；连续切换 surface 参数只有最后有效版本可以提交。

## 4. 科学正确性测试集

| 类别 | 最小覆盖 |
| --- | --- |
| 原子身份 | 重复 serial、多对象、重排序、空链、多字符链、作者/标准编号不一致 |
| 残基 | 负编号、插入码、缺失残基、同号不同链、非聚合物缺失 label_seq_id |
| 构象与模型 | altloc、同残基一致构象选择、MODEL 原子数不同、MODEL 行顺序不同 |
| 成键 | 显式单/双/芳香键、未知键级、金属配位、跨残基键、构象不兼容 |
| 选择 | 布尔优先级、括号、byres、within/around 差异、命名选择循环、过期集合 |
| 坐标 | angstrom 单位、非有限值诊断、缺失掩码、对象变换、PBC 开关 |
| Cartoon | 断链、单残基短段、未知二级结构、近直线曲线、网格归属 |
| Surface | 单球和双球、网格收敛、probe=0、空腔、取消、内存预算 |

PyMOL 可复用为行为参考的本地测试入口：`testing/tests/api/cif.py`、`testing/tests/api/selecting.py`、`testing/tests/api/test_selecting.py`。fixture 接入项目时使用固定样本与来源摘要，测试不依赖另一台机器上的绝对目录。

## 5. 性能与跨平台验收

建议独立测量导入、归一化、索引构建、CPU 几何、GPU 上传、GPU pass、readback、端到端交互。每项指标说明计时边界，记录中位数与尾部延迟，release 构建重复执行。

MVP 先使用 1k/10k/100k 原子场景；百万原子用于压力测试，不与普通可用性绑定。100k 场景目标为基准机 1080p、指定画质与键数下 p95 不高于 33 ms；达不到则依据瓶颈调整实现或明确降低画质，不改写测试定义掩盖结果。

Windows/Linux 至少在 M0 做一次 GPU 冒烟验证，完整发行放在 M4。验证字体与中文输入、剪贴板、拖放、文件路径、HiDPI、多显示器、睡眠恢复和无可用 GPU 时的错误提示。renderer 应允许在缺少可选 GPU 特性时降级，基础显示不依赖 compute culling/indirect draw。

缓存验收必须有可观察计数：改颜色不重新生成表面，相机旋转不重建原子拓扑，连续播放不无限缓存帧，关闭对象能释放相关 CPU/GPU 资源。

## 6. M3-M4 特别约束

cartoon 的二级结构来源写入 provenance；外部文件注释与算法推断分开，不能不作说明地混用。蛋白和核酸分开验收。

surface 的构建模式、分辨率、probe、半径表、空腔规则、平滑和算法版本进入会话及缓存键。SAS 完成不等于 SES 完成。

trajectory 的 FrameSource 提供帧数（可未知）、读取/seek 能力和帧身份验证。帧缓存按字节预算而非仅按帧数限制；可 seek 与仅顺序读取分别报告能力。播放跳帧策略不影响指定帧科学分析；不同 topology 必须拆分或显式映射。

MVP 的格式读取不包含结构修复、质子化、力场计算、MD 模拟或 docking；后续可通过独立工具/API 接入，避免把计算工作流放入 UI 事件或 render pass。

## 7. 架构验收清单

- core、select、io 和领域命令能够不创建窗口进行测试。
- renderer 不读取 PDB/mmCIF，不访问应用 Document，不修改化学数据。
- GUI 控件产生 typed Command；文本命令最终进入同一执行器。
- 领域身份、运行时数组索引和 GPU pick ID 分离。
- 每类缓存明确列出依赖版本；后台结果提交时核对版本。
- 保存的是可迁移 schema，GPU 数据通过源状态重建。
- 不为未来插件系统、ECS、通用 render graph 或网络协作提前建立复杂框架。
