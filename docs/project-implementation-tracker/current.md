# 当前项目实施记录

## 当前目标

- 目标 ID：20260915-core-foundation
- 目标：实施 AXMol 的最小 core crate，固化拓扑、身份和坐标帧契约。
- 交付物：根 virtual workspace、`src/axmol-core`、领域单元测试、更新后的项目地图与变更记录。

## 项目边界

- 根目录：`<repo-root>`
- 当前范围：`axmol-core` 的稳定键、拓扑、坐标帧、帧属性、周期盒与单元测试；建立零依赖 workspace。
- 不在本轮范围内：PDB/mmCIF 解析、选择器、命令/UI、wgpu、轨迹帧源、渲染基准、修改 PyMOL、发布与提交。

## 当前状态

- 阶段：已完成
- 开工判定：允许开工
- 是否需要联网：否
- 多 agent：未使用

## 活动计划

| Step | Status | Deliverable | Verification | Notes |
| --- | --- | --- | --- | --- |
| C1 | completed | `axmol-core` 领域模型与 workspace | `cargo fmt`、10 个核心单元测试 | 零第三方依赖 |
| C2 | completed | core 的 lint 与 workspace 验证 | `cargo clippy`、`cargo test --workspace` | Rust 1.97.1 |
| C3 | completed | 项目地图、文档和月度变更 | tracker、链接与工作区状态校验 | M0 其余工作不实现 |

## 已完成

- 已完成项目规范、文献、路线和技能约束；其状态见月度变更记录。
- 已确认 core 的数据边界：文件身份、稳定键、紧凑索引和 GPU pick ID 分离；拓扑与坐标帧分离。
- 已建立根 virtual workspace、`src/axmol-core`、根锁文件和编译输出忽略规则。
- 已实现 topology identity/revision、chain/residue/atom/bond 的完整性校验、source identity/altloc/charge 保存，以及带缺失掩码、逐帧属性和周期盒的坐标帧。
- 已补充核心回归测试：相同原子数的不同 topology 不兼容，缺失坐标不参与边界，替代构象和源原子标识被保留。

## 验证

- 已完成：`cargo fmt --all -- --check`、`cargo test --workspace`（10 passed）、`cargo clippy --workspace --all-targets -- -D warnings`；项目地图、环境审计与月度记录已同步。
- 未完成：端到端 M0 验收，包括 GUI 宿主、真实 PDB/mmCIF 导入、视口、相机和 picking。

## 风险与阻塞

- 无本轮阻塞。`TopologyId` 当前是进程内 identity；跨会话持久 identity 由后续 app/session 层定义。

## 下一步

- 实施 M0 的导入、窗口宿主与拾取闭环；优先建立 `axmol-io` 的 PDB/mmCIF 归一化与诊断契约。

## 最后更新时间

- 2026-09-15 18:19 +0800
