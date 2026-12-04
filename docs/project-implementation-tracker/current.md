# 当前项目实施记录

## 当前目标

- 目标 ID：20261204-gpu-protein-representations
- 目标：在默认 wgpu 视口实现蛋白 cartoon、ribbon 和残基拾取。
- 交付物：[GPU 表示计划](../benchmark-grounded-method-research/rust-molecular-viewer/gpu-representation-plan.md#开发顺序)第 12a、7a 和 7b 项的首批桌面功能。

## 项目边界

- 根目录：`<repo-root>`
- 当前范围：PDB/mmCIF 文件注释、蛋白主链抽样、GPU 截面挤出与合成、同一结构内按选区共显、PNG。
- 不在本轮范围内：DSSP、核酸、VdW/SAS、SES、透明、多对象渲染。

## 当前状态

- 阶段：已完成
- 开工判定：允许开工
- 是否需要联网：否
- 多 agent：未使用

## 活动计划

| Step | Status | Deliverable | Verification | Notes |
| --- | --- | --- | --- | --- |
| C1 | completed | 文件注释与主链控制数据 | 1CRN PDB/mmCIF、主链断点、短段和 altloc | CPU 准备 |
| C2 | completed | GPU 挤出与残基拾取、桌面控制 | Metal 深度/ID、作用域、PNG | GPU 绘制 |
| C3 | completed | 原生回归与文档同步 | workspace 和适用原生测试 | 记录后续表面阶段 |

## 已完成

- PDB 的 `HELIX/SHEET`、`TER` 与 mmCIF 的蛋白螺旋和 β 链区间接入归一化导入。1CRN 的两个输入都得到 4 段、29 个带标注的残基。
- 桌面支持 `cartoon`、`ribbon`、按选区控制表示和配体 sticks 共显。CPU 准备并缓存帧内主链控制数据，WGSL 挤出截面并绘制，与球棒共用颜色、深度和拾取附件。残基测距使用当前 Cα。
- 按提交 `1d862c60` 查阅 ChimeraX 的截面、残基拾取、计算／显示原子集合和 SES 对照方法，补充 GPU 表示计划。 [ChimeraX 源码记录](../benchmark-grounded-method-research/rust-molecular-viewer/source-tracking.md#chimerax-representation-sources)

## 验证

- 已完成：54 项 workspace 常规测试、5 项原生 GPU 测试、4 项 macOS 原生窗口回归、4 项无 desktop 库测试、Rust 格式检查及 IO 严格 Clippy。Apple M4 Metal 上验证残基 ID、与球棒互相遮挡、断链、altloc、插入码、Cα trace 和视口 PNG 裁剪。Release 构建完成 1CRN cartoon 与 ribbon 原生出图。
- 未完成：桌面严格 Clippy 由已有 `axmol-select` 的 `manual_slice_fill` 告警阻塞。新表示的 Windows/Linux 原生验证和独立性能基准待执行。

## 风险与阻塞

- 首版使用单活动结构与帧，采用文件二级结构注释。每帧最多 250,000 个主链跨度。CPU 光栅回退覆盖球棒和线框。

## 下一步

- 第 10a 项接入 GPU 驻留的通用三角网格，实施 VdW/SAS 场与等值面生成。继续独立验收透明和 SES。
- [AXMol 会话文件 v1](../benchmark-grounded-method-research/rust-molecular-viewer/session-format.md) 已有版本与兼容规格，读写实现待推进。

## 最后更新时间

- 2026-12-04 17:51 +0800
