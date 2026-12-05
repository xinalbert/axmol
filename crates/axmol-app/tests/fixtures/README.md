# Desktop regression fixtures

`1bna.pdb` is the unmodified RCSB PDB entry 1BNA (version 1.3), retrieved on
2026-12-05 for DNA cartoon geometry, picking, and desktop PNG tests.
SHA-256: `df42f1506792f191b957227b061360652adcf6f813eb69d9ec553067ea584670`.
[Entry](https://www.rcsb.org/structure/1BNA) · [PDB download](https://files.rcsb.org/download/1BNA.pdb)

`linear.dx` is a synthetic scalar grid with independent axis spacings and a
nonzero origin. It samples the linear field `x + 2y + 4z` in coordinates
relative to that origin, for predictable isosurface positions and normals.

`session-1.0.axmol` is a frozen session emitted by the desktop
`save_session` command from the [SDF fixture](../../../axmol-io/tests/fixtures/ligands/records.sdf)
with record 2 active. It covers multi-record structure and view recovery
against the published [session schema](../../../../docs/benchmark-grounded-method-research/rust-molecular-viewer/session-1.0.schema.json).

`measurements.pdb` has two synthetic frames with a 90° angle and torsions of
−90° and +90°. `session-1.1.axmol` is a frozen desktop session from this fixture
with frame 2 active and three named measurements.
[Schema 1.1](../../../../docs/benchmark-grounded-method-research/rust-molecular-viewer/session-1.1.schema.json)
