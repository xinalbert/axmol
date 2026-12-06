# GROMACS 2025.2 TPR fixtures

Both water files contain four TIP3P waters. Generate them with the mixed-precision and double-precision builds of GROMACS 2025.2 using `../water-topology.gro`, `water.top` and `connectivity.mdp`.

```sh
gmx grompp -f connectivity.mdp -c ../water-topology.gro -p water.top -o tpr-2025.2-mixed.tpr
gmx_d grompp -f connectivity.mdp -c ../water-topology.gro -p water.top -o tpr-2025.2-double.tpr
gmx grompp -f connectivity.mdp -c connectivity.gro -p connectivity.top -o tpr-2025.2-connectivity.tpr
```

Use the corresponding GROMACS build to inspect each file with `dump -s <file> -sys -nr`. The water samples cover atom order, the A-state charges and types, starting positions, the box, and both O–H connections from each SETTLE entry. The connectivity sample contains two instances of a three-atom template separated by a monatomic template. It covers bonded and non-connecting constraints and a triclinic box. The topology templates use local residue numbers. The flattened `gmx dump -sys` output may renumber residues.
