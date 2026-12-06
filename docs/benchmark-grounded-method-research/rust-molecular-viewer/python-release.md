# Python 分发构建与验收

使用 Rust 1.97.1、目标平台的 C 工具链和 maturin 1.16.0。所有平台的 wheel 使用同一个 sdist、同一份 Cargo.lock 和 CPython 3.11 的稳定 ABI。C 编译器和归档器用于构建随包链接的 InChI 参考库。 [maturin 分发指南](https://www.maturin.rs/distribution.html)

## 从源码包构建

在仓库根目录生成一份源码包，保留归档供各平台构建和复查。以下示例使用当前 `0.1.0` 预览版本。

```sh
uv run --no-project --python 3.11 --with maturin==1.16.0 maturin sdist --out dist
tar -tzf dist/axmol-0.1.0.tar.gz
```

将归档复制到目标构建环境。macOS 使用 Xcode Command Line Tools。在解包目录运行下面的命令。Linux x86_64 在 `quay.io/pypa/manylinux_2_28_x86_64` 中使用该镜像的 CPython 3.11，将最后一行改为带 `--compatibility manylinux_2_28 --auditwheel check` 的命令。构建命令必须完成动态链接库与 glibc 符号检查。 [PyPA manylinux 镜像](https://github.com/pypa/manylinux#manylinux)

```sh
python3.11 -m venv .release-build
. .release-build/bin/activate
python -m pip install maturin==1.16.0
maturin build --release --locked --interpreter python --out wheelhouse
```

Windows x64 使用带 C++ 工具和 Windows SDK 的 Visual Studio Build Tools。解包后，在 x64 开发者 PowerShell 中运行下列命令。maturin 的 `--auditwheel` 用于 Linux manylinux 合规检查。Windows wheel 还需在 Windows 主机安装后运行测试，并用 Visual Studio 的 `dumpbin /DEPENDENTS` 检查解包后的 `.pyd` 依赖。

```powershell
py -3.11 -m venv .release-build
& ./.release-build/Scripts/python.exe -m pip install maturin==1.16.0
& ./.release-build/Scripts/maturin.exe build --release --locked --target x86_64-pc-windows-msvc --interpreter ./.release-build/Scripts/python.exe --out wheelhouse
$wheel = Get-ChildItem wheelhouse\*.whl | Select-Object -First 1
$extract = Join-Path $PWD 'wheelhouse\unpacked'
& ./.release-build/Scripts/python.exe -m zipfile -e $wheel.FullName $extract
Get-ChildItem (Join-Path $extract 'axmol') -Filter '*.pyd' | ForEach-Object { dumpbin /DEPENDENTS $_.FullName }
```

## 检查制品和运行

1. 用 `twine check --strict` 检查本次生成的 sdist 和各 wheel。源码包应有 workspace 清单、Cargo.lock、Rust 和 Python 源码、类型声明、发行说明和许可文件。wheel 中的 `License-File` 路径应与 `.dist-info/licenses/` 的内容相符。保留 maturin 生成的 CycloneDX SBOM 供核对锁定的 Rust 依赖。 [Wheel 规范](https://packaging.python.org/en/latest/specifications/binary-distribution-format/#the-dist-info-licenses-directory)
2. 切换到源码树之外，在干净的 CPython 3.11 和较新的常规 CPython 虚拟环境分别安装 wheel。使用该环境的 Python 运行 `python -I /path/to/checkout/python/tests/test_session.py -v`。测试读取 checkout 的 1CRN 和多帧夹具，覆盖导入、选择、脚本入口、中文与带空格路径、帮助、类型信息及许可声明。
3. 有图形设备时设置 `AXMOL_TEST_GPU=1` 复跑同一测试。可用 `WGPU_BACKEND=metal`（macOS）、`vulkan`（Linux）或 `dx12`（Windows）指定后端。在相应设备检查实际后端和设备类型，并记录 PNG 尺寸、图像结果与可重复性。容器或软件 Vulkan 的结果应记录其实际适配器。
4. 确定公开分发名与项目发行许可，逐平台核对 SBOM 中的依赖许可及动态库声明。当前 `axmol` 是预览的分发名，PyPI 与 TestPyPI 的项目 JSON 查询均返回 404。另有公开的 Axmol 游戏引擎。 [Axmol 游戏引擎](https://github.com/axmolengine/axmol)

当前 macOS wheel 的 CycloneDX SBOM 收录 461 个组件，其中 458 个带 SPDX 许可表达式。3 个项目内部 crate 尚无许可元数据，仓库也未声明项目自身的发行许可。DSSP BSD-2-Clause 和 InChI MIT 声明已随 sdist 与 wheel 收录。公开发行仍需项目方确认分发名和项目许可，并补齐内部 crate 的许可元数据。
