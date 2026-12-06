# 源码布局

Rust 源码位于本目录，共用根 virtual workspace 和 `Cargo.lock`。`axmol-app` 同时生成 `axmol_app` 库和 `axmol-desktop-app` 可执行文件。纯领域构建使用 `--no-default-features`，可用 `axmol_app::commands::Session` 执行无窗口命令。选择语法与静态求值位于 `axmol_app::select`。桌面和 `axmol-python` 均启用 `offscreen`，共享分子绘制和 PNG 导出。

```text
axmol/
  Cargo.toml                    # 根 virtual workspace，成员指向 crates/
  Cargo.lock                    # 应用依赖锁
  crates/
    axmol-core/                  # 已实现：身份、拓扑、坐标帧
      Cargo.toml
      src/lib.rs
    axmol-io/                    # 结构和轨迹的导入、归一化及诊断
      Cargo.toml
      src/lib.rs
      src/file.rs                # 路径分派、gzip 解压与文件错误
      src/export.rs              # PDB、mmCIF、MOL2、SDF/MOL 写出、帧和记录选择、gzip
      src/ligand/                # MDL 和 Tripos 适配器
      src/gro.rs                 # GRO 单快照
      src/xtc.rs                 # XTC 帧解码与显式结构绑定
      src/trr.rs                 # TRR 单、双精度坐标帧解码
      src/trajectory/dcd.rs      # DCD 文件头、记录校验和固定原子恢复
      src/trajectory/mdcrd.rs    # AMBER ASCII 定宽布局、磁盘帧偏移和晶胞
      src/trajectory/netcdf.rs   # AMBER 约定、时间与晶胞读帧
      src/trajectory/netcdf/classic.rs  # 经典 NetCDF 文件头和记录布局
      src/trajectory/indexed.rs  # 轨迹磁盘索引和解码缓存
      src/gromacs.rs             # GRO、XTC 和 TRR 共用的单位与晶胞转换
      src/secondary_structure.rs # PDB/mmCIF 注释映射到残基身份
    axmol-app/                   # 应用领域库与桌面程序
      Cargo.toml
      src/lib.rs                # Document、对象/实例、空间与命名选择
      src/commands.rs           # 无窗口会话、类型化命令与共用导入
      src/commands/view.rs      # 选区取景、投影和 PNG 命令
      src/select.rs             # 选择 AST、parser、AtomSet 与静态 topology evaluator
      src/main.rs               # egui 宿主、视口控件和命令
      src/playback.rs           # 轨迹播放和有界后台预读
      src/export_structure.rs   # 活动记录、帧和选区的结构导出
      src/representation.rs     # 蛋白主链分段、曲线和截面数据
      src/render_data.rs        # 球棒、线段与主链绘制数据
      src/gpu.rs                # wgpu 离屏颜色、深度和整数拾取附件
      src/gpu/offscreen.rs      # 无窗口设备、像素读回与 PNG 编码
      src/gpu/viewport.wgsl     # 实例化球棒、线段和主链挤出
      src/viewport.rs           # egui 纹理合成、视口像素映射和拾取调度
      src/raster.rs             # CPU 光栅参考与回退
      src/capture.rs            # 已合成画面的整窗保存与视口裁剪
      assets/                   # 内置演示分子与自检输入
      mechanics.json            # 自检编译时读取的参数表
      tools/                    # 截图和验证工具
    axmol-python/                # PyO3 绑定，依赖无桌面 feature 的应用库
      Cargo.toml
      src/lib.rs
  pyproject.toml                # maturin 构建和包元数据
  python/
    axmol/                      # Python 包入口、类型声明
    tests/                      # 安装 wheel 后的端到端回归
  docs/
  .agents/skills/
```

每个 crate 的集成测试放在其 `tests/`，示例放在其 `examples/`，均位于仓库 `crates/` 内。小 fixture 放在所属 crate 的 `tests/fixtures/`；多个 crate 确实共享时可放 `crates/test-data/`，它不是 workspace 成员。测试数据记录来源和预期值，大轨迹及生成结果不作为普通 fixture 入库。

根 Cargo.toml 不定义可执行 package，不通过自定义 `[lib] path` 绕开各 crate 的常规 `src/lib.rs`。只创建当前功能需要的成员，不提前生成无功能空壳。

模块职责与依赖以 [架构设计](../docs/benchmark-grounded-method-research/rust-molecular-viewer/architecture.md) 为准。增加 crate、移动源码或建立可运行入口时同步根 README 和项目地图。
