# DSSP 4.6.1 reference fixtures

The PDB fixtures retain the original author residue identities, coordinates in
Å, and occupancies for the protein backbone atoms N, Cα, C, and O. They retain
the header, crystal cell, and chain terminators. The TSV rows come from the
separately published PDB-REDO legacy tables dated 2026-04-21. Both sources were
retrieved on 2026-12-05.

| Fixture | Coverage | Coordinate and reference sources |
| --- | --- | --- |
| 1UBQ | 76 residues. The isolated antiparallel bridge A:22–A:55 has code B. The parallel pair A:4–A:66 has code E. Consecutive 4-turns starting at A:22 and A:23 feed the α helix. The isolated 4-turn A:37–A:41 overlaps the 3₁₀ helix A:38–A:40. Pro37 accepts a backbone hydrogen bond and contributes no backbone N–H donor. | [RCSB](https://www.rcsb.org/structure/1UBQ) · [PDB-REDO DSSP](https://pdb-redo.eu/dssp/db/pdb_00001ubq/legacy) |
| 1TTA | 254 residues. The isolated parallel bridge A:99–A:101 has code B. Nine antiparallel pairs span two chains, including A:88–B:95. | [RCSB](https://www.rcsb.org/structure/1TTA) · [PDB-REDO DSSP](https://pdb-redo.eu/dssp/db/pdb_00001tta/legacy) |
| 1FHA | 170 assigned residues. The π helix A:134–A:138 has code I between two H residues. A:5 lacks N and A:184 lacks O. | [RCSB](https://www.rcsb.org/structure/1FHA) · [PDB-REDO DSSP](https://pdb-redo.eu/dssp/db/pdb_00001fha/legacy) |

The TSV columns are the author chain and residue number with insertion code,
the DSSP assignment, the 3-, 4-, and 5-turn markers, and the sorted bridge
partners with orientation. Dots represent blanks. BP1 and BP2 are DSSP table
row numbers, which are resolved to author residue identities. The bridge
labels encode parallel pairs in lowercase and antiparallel pairs in uppercase.
[DSSP v4.6.1 legacy writer](https://github.com/PDB-REDO/dssp/blob/v4.6.1/libdssp/src/dssp-io.cpp)

| Entry | Original PDB SHA-256 | Original DSSP SHA-256 |
| --- | --- | --- |
| 1UBQ | `d4a6812d8951cf6594e6a0763f089e35f5a80b62acb3c117b2c5565228a7b161` | `56e349f5b0390ddb4f20bc7a48a71944c1138c8478919bc66990fdabd6fae525` |
| 1TTA | `dd4f8910233e29f6484018cef65b9050891d69165112bff3ea6762c429642099` | `0ee4aafc60b1c4ad02b1edf62ab521d77a3fd6938d576ad9c6f2f8618897c91d` |
| 1FHA | `a915c7cc2b1877896c50017f91f7a3f63c08de10bf2bccc1505ad75c88388505` | `c3df53b67887f0db6133e463baeea43fab7a7c013c66b970b992946ca996e799` |

Run with `mkdssp` 4.6.1 on `PATH` or set `AXMOL_MKDSSP` to its executable.
The tests read the reference files locally. The 1UBQ chain-break test inserts
a `TER` record after A:25 while retaining the original coordinates.

```sh
cargo test --locked -p axmol-app --bin axmol-desktop-app representation::dssp::tests -- --include-ignored
```
