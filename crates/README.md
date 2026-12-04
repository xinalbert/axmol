# 源码布局

所有应用和库源码位于本目录，共用根 virtual workspace 和 `Cargo.lock`。`axmol-app` 同时生成 `axmol_app` 库和 `axmol-desktop-app` 可执行文件。默认启用 `desktop` feature，关闭后只构建依赖 core/select 的领域库。

```text
axmol/
  Cargo.toml                    # 根 virtual workspace，成员指向 crates/
  Cargo.lock                    # 应用依赖锁
  crates/
    axmol-core/                  # 已实现：身份、拓扑、坐标帧
      Cargo.toml
      src/lib.rs
    axmol-io/                    # 已实现：PDB 与基础 mmCIF 导入、归一化、诊断与 1CRN 回归 fixture
      Cargo.toml
      src/lib.rs
    axmol-select/                # 已实现：选择 AST、parser 与静态 topology evaluator
      Cargo.toml
      src/lib.rs
    axmol-app/                   # 应用领域库与桌面程序
      Cargo.toml
      src/lib.rs                # Document、对象/实例、空间与命名选择
      src/main.rs               # egui 宿主、CPU 分子视口、命令与截图
      assets/                   # 内置演示分子与自检输入
      mechanics.json            # 自检编译时读取的参数表
      tools/                    # 截图和验证工具
    axmol-render/                # 已实现 M0：独立 wgpu sphere/depth pass 与 camera
      Cargo.toml
      src/lib.rs
      src/shaders/              # WGSL
  docs/
  .agents/skills/
```

每个 crate 的集成测试放在其 `tests/`，示例放在其 `examples/`，均位于仓库 `crates/` 内。小 fixture 放在所属 crate 的 `tests/fixtures/`；多个 crate 确实共享时可放 `crates/test-data/`，它不是 workspace 成员。测试数据记录来源和预期值，大轨迹及生成结果不作为普通 fixture 入库。

根 Cargo.toml 不定义可执行 package，不通过自定义 `[lib] path` 绕开各 crate 的常规 `src/lib.rs`。只创建当前功能需要的成员，不提前生成无功能空壳。

模块职责与依赖以 [架构设计](../docs/benchmark-grounded-method-research/rust-molecular-viewer/architecture.md) 为准。增加 crate、移动源码或建立可运行入口时同步根 README 和项目地图。
