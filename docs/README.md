# 项目文档

## 使用

- [桌面命令速查](user-guide/desktop-commands.md)涵盖当前控制台、启动参数、脚本式调用和第一张 PNG。
- 安装 macOS arm64 预览 wheel，用独立会话加载、选择和测距，或运行 `.axm`。 [Python 快速开始](user-guide/python-quickstart.md)
- 查询 `.axm`、桌面 `ax` 与 `Session.cmd` 共用的命令和参数。 [AXMol 命令参考](user-guide/commands.md)

## 设计与实施

| 文档 | 用途 |
| --- | --- |
| [架构评估](benchmark-grounded-method-research/rust-molecular-viewer/architecture.md) | 技术选择、数据模型、模块、渲染和任务机制 |
| [实施计划](benchmark-grounded-method-research/rust-molecular-viewer/implementation-plan.md) | M0-M5、验收用例和规划估算 |
| [Python 包、命令与帮助计划](benchmark-grounded-method-research/rust-molecular-viewer/python-api-plan.md) | `Session`、`.axm`、命令参考、wheel 与离屏 GPU 的设计和验收 |
| [源码布局](../crates/README.md) | workspace 成员、shader 和测试的位置 |
| [文献与源码](benchmark-grounded-method-research/rust-molecular-viewer/references.md) | 按算法与阶段组织的阅读入口 |
| [来源记录](benchmark-grounded-method-research/rust-molecular-viewer/source-tracking.md) | 来源版本、访问范围与证据缺口 |
| [GPU 表示计划](benchmark-grounded-method-research/rust-molecular-viewer/gpu-representation-plan.md) | Cartoon、VdW/SAS、SES 与 GPU 表面实施及验收 |

## 开发与进度

- [AGENTS.md](../AGENTS.md)：项目规则及本地 skills 路由。
- [项目地图](project-implementation-tracker/project-map.md)：文件定位。
- [当前状态](project-implementation-tracker/current.md)：本轮目标、完成范围和下一步。
- [2026-09 变更记录](project-implementation-tracker/changes/2026/09.md)：已发生的决策与验证。

架构和路线是设计规范，当前状态是实现进度依据；不要把计划中的功能当成已实现能力。
