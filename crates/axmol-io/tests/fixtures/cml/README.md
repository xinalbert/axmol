# CML 回归样本

`sodium-acetate.cml` 由 RDKit 2026.09.3 写出。样本覆盖带同位素标记和显式离子电荷的二维坐标。

```python
from rdkit import Chem
from rdkit.Chem import rdDepictor

molecule = Chem.MolFromSmiles("[13CH3]C(=O)[O-].[Na+]")
molecule.SetProp("_Name", "Labeled sodium acetate")
rdDepictor.Compute2DCoords(molecule)
Chem.MolToCMLFile(molecule, "sodium-acetate.cml")
```

`openbabel-compact.cml` 由 Open Babel 3.1.0 从仓库自带的合成 SDF 写出。下列命令从本目录执行。

```sh
obabel -isdf ../ligands/records.sdf -ocml -xa -xA > openbabel-compact.cml
```

`arrays.cml` 是手写几何样本。第 1 条记录同时提供二维和三维坐标，使用芳香键和带前缀的 XML 元素。第 2 条记录复用第 1 条记录的一个原子 ID，并提供相邻但无显式键的原子。
