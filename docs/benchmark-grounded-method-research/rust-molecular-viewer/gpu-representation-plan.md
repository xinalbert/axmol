# Cartoon 与分子表面的 GPU 实施计划

## 需求与范围

AXMol 已有由 eframe 管理的 wgpu 分子视口。球体、圆柱和线段输出颜色、反向深度和整数拾取 ID，再由 egui 合成。同一视口已能叠加蛋白 cartoon、ribbon 和配体 sticks，下一阶段接入明确标注类型的分子表面。GPU 承担默认绘制、着色和拾取，表面场与网格生成优先用 WGSL compute。CPU 辅助身份与选择、二级结构、主链控制数据、任务调度、小规模数值对照及受支持的绘制回退。[当前视口架构](architecture.md#10-渲染与交互边界) · [已有 Metal 基准](implementation-plan.md#macos-metal-视口基准)

## PyMOL 参考行为

读取用户指定的 PyMOL 源码树，提交为 `580fce6523f51860661a26d502c1883d53c20535`。另用安装的 PyMOL 3.1.0 对同一份 1CRN 做六张固定视角参考图。源码核查与参考图对应不同版本，参考图由 PyMOL 的离线 `ray` 路径生成。 [版本、函数与复现条件](source-tracking.md#pymol-gpu-representation-sources)

| 表示 | PyMOL 的用途与做法 | AXMol 计划 |
| --- | --- | --- |
| Cartoon | 先按主链和二级结构组织路径，再采样、修正截面方向并挤出。蛋白螺旋、β 链箭头、loop 有各自截面。核酸另有主链和碱基环路径。 | 先做蛋白三类截面及残基拾取。CPU 准备稳定的路径标架，GPU 挤出并绘制。 |
| Ribbon / trace | 主链轨迹的简化视图，支持插值和平滑，也有简单的 Cα trace。 | 复用同一分段数据，用 GPU 恒宽线或细圆管显示。为只有 Cα 的结构提供显式 trace。 |
| Surface | 默认 `surface_solvent=0` 显示 SES，`1` 显示 SAS。实现先构造溶剂采样点，按模式处理探针、空腔及点清理，再三角化。默认探针半径为 1.4 Å。 | 先交付显式 VdW/SAS，随后交付 SES。只有 SES 通过独立验收后，才让兼容 PyMOL 的 `show surface` 暗含 SES。 |
| Mesh / dots | `RepMesh` 由标量场提取等值网格线。原子 `dots` 按半径进行球面点采样，可选择使用溶剂探针并过滤被遮蔽的点。 | 先做同一分子表面的 GPU 网格线显示和 VdW/SAS 采样点。外部体数据的等值线、等值面使用独立数据类型和入口。 |
| Putty / 核酸 cartoon | Putty 按选定标量调整管径。核酸可以绘制主链、支杆和碱基环。 | Putty 复用截面和着色管线，明确标量来源。核酸单列 P/C4′ 锚点、链连续性和碱基方向的验收。 |

参考图中，cartoon 能直接看出螺旋和 β 链方向，ribbon 保留骨架走向。相同探针下 SAS 的外包轮廓比 SES 更鼓。这组图用于检查表示语义和形态。面积、体积、拓扑和帧时由各自的测试判定。 [PyMOL Surface 设置](https://pymolwiki.org/Surface_solvent)

## Mol* 源码参考

定向核查用户提供的 Mol* 提交 `5ecef8705`。这版代码位于 `packages/graphics`、`packages/core` 和 `packages/model`，Gaussian surface 已有 WebGPU compute 路径。Mol* 的显示文档也把 Gaussian Surface 和 Molecular Surface 列为独立表示。 [源码位置与核查范围](source-tracking.md#molstar-gpu-representation-sources) · [Mol* 显示文档](https://molstar.org/viewer-docs/faqs-scenarios/)

| Mol* 做法 | AXMol 可采用的部分 |
| --- | --- |
| Cartoon 由 `polymer-trace`、`polymer-gap`、核酸环和方向楔形等 visual 组成。CPU 逐残基创建网格，区分实际链端和二级结构转换，β 箭头出现在 strand 末端，并给每段写离散 group。 | 7a–7b 采用同样的分段与归属思路。先交付主链和蛋白截面，把断链提示、核酸和方向箭头作为可选图元。保留 CPU 路径控制数据，WGSL 执行挤出和绘制。 |
| Molecular surface 在 CPU 用邻域网格、原子球面投影和原子对的探针圆采样生成标量场及归属场，按 probe 值提取网格后由 GPU 绘制。另提供整结构与按 unit 的视觉入口。 | 把球面与环面投影作为 10c 的第二套 SES 数值对照，与 EDT 和 PyMOL 参考图各自验证。匹配原子半径、探针、采样间距和空腔设置。首版表面以显式选定的整体原子集合计算，按链或按实例分算时保留粒度标识，避免在链间界面上混用。 |
| Gaussian surface 在 WebGPU 上计算 3D 密度，再计数、分配页并写出网格。GPU 生成间接绘制参数，CPU 异步读取少量计数和容量状态。旧 WebGL 路径用纹理图集与直方图金字塔。 | 10a 优先复用 WebGPU 路径的 GPU 驻留与异步诊断思路。AXMol 首版用有上限的普通缓冲，GPU 做计数、扫描、写出和间接绘制。容量不足的本次结果不发布，必要时按预算重新提取。共享分页缓冲等到多表面或轨迹实测需要再评估。 |
| 透明路径提供 weighted blended OIT 和 dual depth peeling。设备能力、透明附件与不透明深度分别处理。 | 10b 先在可用适配器验证 WBOIT 所需的浮点混合与多附件。用固定视角对照图确认配体透视和层序，有明确质量缺口时再比较 depth peeling 的成本。透明拾取沿用单独的整数深度判定。 |

Mol* 的 Gaussian 密度作为独立视觉模式候选。AXMol 的 10a 继续使用 VdW/SAS 的球并集场和既定拓扑验收。GPU 构建失败时，沿用有诊断的回退入口。Mol* 注释里的小模型切换阈值作为测试规模线索，AXMol 的边界以本机预算和测量为准。

## ChimeraX 源码参考

ChimeraX 的 ribbon 实现确认了三个可独立调整的部分：每个残基的显示掩码、由主链与二级结构决定的截面，以及三角面到残基的拾取映射。它对 strand 末端的截面缩窄做局部处理，以减少扭曲。AXMol 用残基归属控制已采样曲线的可见性，后续用短 strand 和发夹的侧视图核对变宽、收尖和连续性。

ChimeraX 将表面计算的原子集合与显示的 patch 分开。10a 用同一份网格切换 patch 并断言几何缓存未重算，再改变目标集合检查链间界面确实变化。10c 可加入 ChimeraX 两次等值面的离散参考，记录其探针顶点采样与连通片过滤对误差的影响。10a 的面积校验仍使用解析样例和收敛测试。 [源码版本和函数](source-tracking.md#chimerax-representation-sources)

## 开发顺序

| 子项 | GPU 交付 | CPU 辅助与前置 | 完成条件 |
| --- | --- | --- | --- |
| 12a · 共用三角面管线 | 在现有离屏视口加入三角面 pipeline，与球棒共享相机、裁剪、反向深度、`R32Uint` ID 和 PNG 合成 | 准备一个带归属的固定三角面。扩展拾取查询，使 ID 能定位到对象、实例、帧和命中类型 | 同一画面中的三角面与球棒前后互遮正确。已知点拾取精确，变帧、切换选择或 resize 后旧请求失效。视口 PNG 与整窗对应区域一致 |
| 7a · 主链与 trace | GPU 绘制按选择显示的主链轨迹，供 cartoon 和 ribbon 共用 | 接续第 3–6 项中必要的表示掩码、二级结构注释、残基身份和主链分段。先完成单分子中蛋白与配体共显 | 缺失坐标、断链、插入码和互斥 altloc 因预定策略得到独立连续段。短段和 Cα-only 样本有确定输出 |
| 7b · 蛋白 cartoon | GPU 挤出并绘制螺旋、β 链箭头和 loop，支持着色、残基拾取和 PNG | CPU 解析文件注释并准备采样标架。计算赋值仍走第 5 项的 DSSP 路线 | 1CRN 的两段螺旋和两条 β 链按输入区间显示，箭头指向链前进方向。断链处无跨接三角面。cartoon 与配体 sticks 可共显 |
| 10a · VdW / SAS | GPU 计算分块隐式场、提取三角面、直接绘制，并显示实际表面类型 | CPU 负责目标原子、半径来源、探针、分块预算与解析对照。依赖 12a，可在 7a–7b 之外推进 | 单球、相交双球、近接双球及闭腔样例通过面积、体积、网格接缝与可达性检查。参数变更触发对应重算，预算超限可诊断 |
| 10b · 网格、采样点与透明 | GPU 绘制分子网格线、采样点和透明层，透明拾取使用独立深度判定 | 复用 10a 的目标和已验证的几何数据。CPU 准备测试场景和透明排序对照 | 网格叠加无明显深度闪烁。点模式保留类型标识。透明层通过两层交叠、前景遮挡和拾取测试 |
| 10c · SES | 试做外部探针可达域与距离变换的 GPU 路径，再用现有三角面 pass 显示 | 先建立独立 EDT/reference 对照，定义封闭空腔、接触面与再入面。依赖 10a 的分块与预算 | 单球 SES 回到原子半径。两球与三球样例出现预期的接触及再入区域。对照定义一致的 SES 参考，报告不同网格间距下的误差 |
| 7c / 10d · 扩展 | Putty、核酸 cartoon、Gaussian 视觉表面、标量着色和外部体数据按各自需求接入 GPU 绘制 | Putty 保留 B-factor 或用户标量来源。核酸用独立的主链和碱基输入。Gaussian 记录平滑度和等值参数，体数据保留坐标网格、场名称和单位 | 验收缺值、碱基方向、链断点和等值单位。每种表示保留自己的拾取语义 |

### 首批桌面实现

- 第 7a–7b 项支持蛋白 `show cartoon` 和 `show ribbon`，也支持按选区开启，例如 `show cartoon, chain A` 与 `show sticks, ligand`。先执行 `hide everything` 可清空已有表示。`ligand` 在当前桌面按含碳且不属于已识别聚合物和溶剂的残基求值。文件无二级结构注释的完整主链采用 coil。只有 Cα 的连续主链用 ribbon，孤立锚点没有可挤出的路径。
- PDB 和 mmCIF 保留文件注释、归属和行号，mmCIF 优先用 label 端点，同一残基的重叠标注使用文件中的第一条。分段检查 `TER`、坐标、构象和肽键。无显式肽键时要求序列相邻、Cα 距离在 0.2–4.8 Å、C–N 距离在 0.9–1.9 Å。Cα-only trace 的距离范围为 2.0–4.5 Å。按残基选取一套可用构象，允许共享空 altloc，完整候选按 N/Cα/C 的占有率之和选取，平局保留空标签或字典序最小值。
- 主链每条边采样 8 段，活动帧最多 250,000 个跨度。CPU 缓存中心和方向，GPU 用八边形截面挤出、封端，使用与球棒相同的颜色、反向深度、整数 ID 附件。相机变化复用已上传的控制数据。颜色与选区变化更新绘制数据，复用已采样曲线。拾取解析为活动结构中的残基，测距使用其当前 Cα。CPU 光栅回退可绘制原有球棒和线框。
- 第 12a 项已接入共用三角面着色和拾取的主链入口。GPU 直接生成的通用表面网格与多对象拾取有各自的后续接入和验收。

### Cartoon 几何与归属

- CPU 先确定聚合物、有效构象和连续主链。完整蛋白用每个残基的 N、Cα、C 及可用的 O 建立路径和方向。连续性以可信肽键为先。缺键时才用有记录的序列和距离规则。文件注释、DSSP 和未知三类来源分开保存，未知残基用 coil 外观显示。Cα-only trace 使用自己的分段规则。 [二级结构计划](implementation-plan.md#dssp-assignment)
- 首版路径用向心 Catmull–Rom，重复锚点和过短段用线性段或跳过退化单元。根据 N/C/O 定向，再用低旋转标架沿路径传递，避免近直线处截面翻转。CPU 只在输入或几何质量变化时准备中心、截面基向量及残基归属。GPU 用共享截面模板挤出圆管、带状截面和箭头。若后续轨迹实测受控制数据准备限制，再把可并行的采样搬入 compute。 [向心样条](https://www.cemyuksel.com/research/catmullrom_param/) · [低旋转标架](https://hub.hku.hk/handle/10722/152386)
- 在残基边界为三角面指定稳定、离散的归属，避免在着色器内插值拾取 ID。颜色和选择掩码按稳定残基索引更新。相机旋转或重新着色复用几何。对选区内残基显示 cartoon 时，基于全链建立路径，再按归属控制可见面，保持截面的几何位置稳定。

### 表面类型、预算与透明

- VdW 用原子球并集的边界。SAS 用探针中心可到达的膨胀球边界，场可写为 `min_i(length(x-c_i) - (r_i+p))`，其中位置、原子半径和探针半径均用 Å。VdW 取 `p=0`。SAS 首轮先验证膨胀球网格，再加外部连通判定，并以是否包含封闭空腔标注结果。网格计算目标、参与原子的半径表和氢原子策略显式记录。几何裁切与改变原子集合后重算分别处理。 [EDTSurf 科学定义与计算流程](https://journals.plos.org/plosone/article?id=10.1371/journal.pone.0008140)
- CPU 为有重叠边界的网格块准备原子候选及资源上限。GPU 做场采样、每格计数、扫描和网格写入，网格缓冲直接交给绘制。跨块共享采样坐标和解歧规则。采用可检查歧义的 Marching Cubes 方案，防止裂缝。资源不足时报告拟使用的网格间距和失败原因。几何或目标变化启动有 revision 的任务，过期结果释放，当前视口保持可交互。 [Marching Cubes 33](https://thomas.lewiner.org/pub/marching_cubes_jgt.html)
- SES 单列可达探针中心和再入几何，先以小样例核对距离变换，再评估 Metal 上的 GPU 实现。透明先验证少量固定层，交错三角面增加时评估 weighted blended OIT。它适用于近似混合，需核对层次与比对图。保留不透明深度，在线性色彩空间累积透明颜色。整数拾取单独执行深度测试。用透过表面仍能看见配体和前景遮挡正确作验收。 [EDT 表面](https://journals.plos.org/plosone/article?id=10.1371/journal.pone.0008140) · [Weighted blended OIT](https://jcgt.org/published/0002/02/09/)

## 对照与验收

| 验收组 | 样本与可观测结果 |
| --- | --- |
| Cartoon 语义 | 仓库 1CRN 的标注覆盖 A 链 29/46 个残基，其中 A7–19、A23–30 为螺旋，A1–4、A32–35 为 β 链。对每段取已知残基验证 ID。另加断链、短段、插入码、活动 altloc、Cα-only 和混合配体样例。核酸阶段加入 1BNA 与人为断链样例。 [1CRN](../../../crates/axmol-io/tests/fixtures/rcsb/1crn.pdb) · [1BNA](https://www.rcsb.org/structure/1BNA) |
| 表面数值 | 单球半径 `r` 的 VdW/SES 面积为 `4πr²`，SAS 为 `4π(r+p)²`。体积以对应半径代入 `4πR³/3`。预设用 `r=1.7 Å`、`p=1.4 Å`、网格间距 0.5、0.25、0.125 Å 测收敛。首版验收目标为 0.25 Å 下单球面积和体积各在解析值的 2% 以内。等半径相交双球的外表面积以 `4πR²+2πRd` 核对，其中 `0<d<2R`。闭腔及跨块样例核对连通性、接缝和 GPU/CPU 参考误差。 |
| 渲染交互 | Metal 上验证默认 GPU 路径。检查与棒状配体的遮挡、半透明行为、旋转、测距文字、DPI、拾取失效与 PNG 裁剪。surface 命中返回表面位置及图元，最近原子作为有明确定义的辅助查询。表面任务测试还要覆盖输出为空、容量超限、旧请求晚到和新请求重算。 |
| 性能 | 先复用 1CRN、1TII、1920×1080 与相机序列，再扩展较大样本。Release 分别记录 CPU 准备、首次 GPU 网格生成、稳态绘制 p50/p95、拾取延迟、内存和三角面数。用可观察计数验证旋转及调整颜色时网格重建次数为零。区分网格生成、GPU pass 与实际窗口帧时。 [现有基准条件](implementation-plan.md#macos-metal-视口基准) |

EDTSurf 提供在其论文条件下与 MSMS 的表面比较。QuickSurf 则使用 GPU 计算高斯密度并提取等值面，为 GPU 分块与绘制流程提供参考。两者的场定义、测试平台和数据不同。当前没有在同一台 AXMol 目标机上对 PyMOL 与候选路线做性能对测，迁移顺序以科学语义、可复用 GPU 管线和本地验证成本为依据。 [EDTSurf 对照](https://journals.plos.org/plosone/article?id=10.1371/journal.pone.0008140) · [QuickSurf 原始论文入口](https://tcbg.illinois.edu/Publications/Papers/paper.cgi?tbcode=KRON2012)
