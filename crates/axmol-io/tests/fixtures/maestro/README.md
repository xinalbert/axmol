# Maestro 回归样本

`rdkit.mae` 和 `1crn-rdkit.mae` 由 RDKit 2026.09.3 写出。从本目录运行以下脚本可以复现。三个小分子记录分别验证形式电荷和分离离子、三键、以及没有键表的单原子结构。蛋白样本验证 1CRN 的 327 个原子、337 条显式键和 46 个残基。 [RDKit Maestro 写入器](https://www.rdkit.org/docs/source/rdkit.Chem.rdmolfiles.html) · [RCSB 1CRN](https://www.rcsb.org/structure/1CRN)

```python
from rdkit import Chem

examples = [
    (
        'Sodium "acetate"',
        "CC(=O)[O-].[Na+]",
        [(0., 0., .25), (1.5, 0., .25), (2.2, 1.05, .25),
         (2.2, -1.05, .25), (-2., -.5, .75)],
    ),
    ("Ethyne", "C#C", [(0., 0., -.5), (1.2, 0., -.5)]),
    ("Neon", "[Ne]", [(0., 0., 0.)]),
]
with Chem.MaeWriter("rdkit.mae") as writer:
    for name, smiles, positions in examples:
        molecule = Chem.MolFromSmiles(smiles)
        molecule.SetProp("_Name", name)
        conformer = Chem.Conformer(molecule.GetNumAtoms())
        conformer.Set3D(True)
        for index, position in enumerate(positions):
            conformer.SetAtomPosition(index, position)
        molecule.AddConformer(conformer)
        writer.write(molecule)

protein = Chem.MolFromPDBFile("../rcsb/1crn.pdb", removeHs=False)
with Chem.MaeWriter("1crn-rdkit.mae") as writer:
    writer.write(protein)
```

`residue-fields.mae` 是独立手写样本，覆盖列顺序改变、双向重复键、跨行值、残基插入码、旧版形式电荷拼写和可缺省的部分电荷。测试用 `rdkit.mae` 生成 gzip 样本，并检查 `.maegz` 和 `.mae.gz` 的扩展名分派。
