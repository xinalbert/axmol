# AXMol 项目规则

适用于本仓库。使用标准文件名 `AGENTS.md` 作为项目 agent 指令入口。用户当前明确指令优先于项目惯例；更新约定时同步对应文档，不把例行实现选择转成额外审批步骤。

## 开始工作

先读 [项目地图](docs/project-implementation-tracker/project-map.md) 与 [当前进度](docs/project-implementation-tracker/current.md)，再定位任务文件与适用 skill。小改动只读取相关章节，不每次扫描完整 PyMOL 工作树或全部文档。

当前根 workspace 包含六个 Cargo 包。`axmol-analysis` 只依赖 `axmol-core`，提供独立的 DSSP 和 SASA 计算。`axmol-select` 只依赖 `axmol-core`，提供单拓扑表达式求值、原子和残基选择。`axmol-app` 的库目标提供 Document、scene selection、公开的 `select` 模块和 `commands::Session`。用 `--no-default-features` 可构建无窗口命令入口，读取结构、保存和计数选区、着色、切帧及测距。`axmol-python` 将该会话提供给 CPython 3.11 及以上版本。桌面目标 `axmol-desktop-app` 与库共用导入、结构注册、选择解析和调色板。`desktop` feature 默认启用，桌面使用 eframe 和 wgpu 分子视口，附有 CPU 回退。分子 PNG 在透明目标上合成，整窗截图记录带预览背景的应用界面。桌面球棒、线框、cartoon、ribbon 和表面使用整数附件异步拾取。mmCIF 支持 adapter 明列的 `_atom_site`、`_cell`、`_struct_conn`、`_struct_conf` 蛋白螺旋与 `_struct_sheet_range`。显式 PBC 属于 `axmol-app`，仅适用于同一未平移实例和相容 unit cell。

## 临时文件与构建目录

- `/Volumes/albert_xin/dev-data/` 存在时，将临时项目、临时克隆、性能测试和临时构建产物放在该目录下，临时文件使用其 `tmp/` 子目录。该目录不存在时，统一使用当前仓库根目录的 `temp/`，按需创建。
- 构建和测试时将 `TMPDIR` 指向选定的临时文件目录。调用 `mktemp` 时显式传入该目录下的绝对路径模板。禁止主动向 `/tmp`、`/private/tmp` 或 `/var/tmp` 写入大型构建产物。
- Cargo 优先使用外接盘上项目自己的 `target/`。内置盘上的工作副本使用独立的 `CARGO_TARGET_DIR`，优先放在 `/Volumes/albert_xin/dev-data/` 下，回退时使用当前仓库的 `temp/target/`。临时工作副本的构建产物放在该副本的临时目录内。
- 临时构建完成后清理本次创建的可再生产物。按本次任务的路径清理，保留项目常用构建缓存和已有文件。

## 源码与模块边界

- workspace 成员位于 `crates/`，各包的 Rust 源码和 WGSL 放在包内 `src/`，集成测试和示例分别放在包内 `tests/` 和 `examples/`；根目录 `Cargo.toml` 是 virtual workspace。路径以 [源码布局](crates/README.md) 为准。
- `core` 不依赖其他项目 crate。`io`、`select` 与 `analysis` 依赖 `core`。`app` 依赖 `core/io/select/analysis`，并通过 `axmol_app::select` 继续导出选择 API。桌面和 Python 在 `offscreen` feature 中复用 wgpu 出图，纯领域构建可关闭默认 feature。eframe 负责桌面的合成显示和截图。不得产生循环依赖。
- GUI 不解析分子文件，不直接修改领域状态；业务修改进入 typed Command。Renderer 不推断化学语义、不查询或修改 Document。
- 改变场景、相机、表示、测量、播放或面板设置的鼠标操作必须有等价的控制台命令，提交时在左栏以 `> 命令` 回显，整行可复制重放。拖动、滚轮和滑块实时更新，手势结束时记录最终值。悬停、滚动浏览及系统窗口管理属于界面导航。
- 拓扑、坐标帧、显示配置、派生缓存分开；稳定身份、数组索引、GPU pick ID 分开。
- 桌面分子渲染默认使用 wgpu。新增表示、视口效果和分子出图以 GPU 路径交付和验收。CPU 光栅仅用于 GPU 分子路径不可用时的回退，也可通过 `--cpu-viewport` 显式复现回退。
- 表示数据准备可在 CPU 上进行，先放在 `axmol-app` 的 representation 模块，独立于 egui/wgpu。需要独立复用时再拆 crate。

## 项目 Skills

Skills 位于 `.agents/skills/`，只约束本项目。若当前环境没有自动列出，按下表直接读取相应 `SKILL.md`；不为本项目修改全局 skills。跨边界任务可以组合使用，纯文档编辑不必加载算法 skill。

| 任务 | Skill |
| --- | --- |
| 原子身份、拓扑、导入、轨迹数据、选择语义 | [axmol-molecular-data](.agents/skills/axmol-molecular-data/SKILL.md) |
| 球棒共享绘制数据、cartoon、surface、几何缓存 | [axmol-representations](.agents/skills/axmol-representations/SKILL.md) |
| wgpu、shader、相机、异步拾取、PNG 合成、CPU/GPU 验证与基准 | [axmol-wgpu-rendering](.agents/skills/axmol-wgpu-rendering/SKILL.md) |
| Command、后台任务、撤销、会话、egui 交互 | [axmol-app-workflow](.agents/skills/axmol-app-workflow/SKILL.md) |

## 实施与验证

- 从 [实施计划](docs/benchmark-grounded-method-research/rust-molecular-viewer/implementation-plan.md) 对应阶段选任务。跨模块工作先更新当前计划；小修复不扩写整套路线。完成后记录真实交付与验证。
- 只在用户或适用指令明确要求时启用多 agent，不因任务较大自动委派。
- 建立 workspace 时选择相互兼容的发布版依赖，记录工具链，提交应用 Cargo.lock；不分别追逐 egui/wgpu/winit 最新版本。
- Rust 改动在 workspace 存在后运行 `cargo fmt --all -- --check`、受影响 crate 的 `cargo test -p <package>` 与 `cargo clippy -p <package> --all-targets -- -D warnings`；跨 crate 契约变化再扩大至 workspace。按实际 feature/backend 验证，不无条件启用互斥特性。
- 文件和用户输入错误返回可诊断 Result，不能通过 panic 或忽略字段掩盖。新增 unsafe/FFI 仅用于有证据的需求，说明边界、不变量和验证。
- 算法测试覆盖科学语义和真实回归；渲染变更增加相关 GPU/视觉验证。纯文档变更检查链接、格式和一致性，不运行无关基准。
- 分子几何、着色、遮挡、透明度、拾取和分子 PNG 优先用无窗口的 wgpu 离屏测试验收。锁屏、远程会话或桌面不可用时，直接跑离屏检查，无需解锁或启动桌面应用。只有涉及整窗合成、原生菜单或窗口输入等宿主行为时，才补跑相关窗口测试。离屏和窗口结果按实际覆盖范围记录。 [复跑命令](.agents/skills/axmol-wgpu-rendering/references/viewport-validation.md)
- 缺 GPU、平台或依赖时如实报告；编译通过不等于功能测试通过。

## 科学证据与参考代码

使用 [文献索引](docs/benchmark-grounded-method-research/rust-molecular-viewer/references.md) 和 [来源记录](docs/benchmark-grounded-method-research/rust-molecular-viewer/source-tracking.md) 定位原始证据。PyMOL、Mol* 和 ChimeraX 用于对照表示行为与算法，外部源码以只读方式核查。

涉及选择、成键、二级结构、SAS/SES 等变化，写清输入、单位、适用范围及误差/兼容验证。引用标明版本或 DOI 与核查范围；性能声明带测量条件。仅有 README 宣传或摘要不能证明算法已经验证。

## 文档维护

README 保持为入口；架构、源码布局、路线在各自文档维护。改变目录或模块边界时同步引用与地图；当前状态只写当前事实，历史追加到月度记录。Skill 保持触发范围清晰，不重复整份 AGENTS 或复制参考库手册。
