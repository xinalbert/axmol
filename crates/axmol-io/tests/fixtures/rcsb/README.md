# RCSB 1CRN fixture

This directory contains a pinned public snapshot of RCSB PDB entry `1CRN`
(crambin), retrieved on 2026-09-16 for parser regression tests.

- Source page: <https://www.rcsb.org/structure/1CRN>
- PDB download: <https://files.rcsb.org/download/1CRN.pdb>
- mmCIF download: <https://files.rcsb.org/download/1CRN.cif>
- PDB SHA-256: `42199a30a0701864a2a5cc76cd7f35cc544cd0e65fbcf63e03c166543249b811`
- mmCIF SHA-256: `23787562c427d7c1abe5420e86d5f1d0a6c7007dec1e8ce85645a6d69c32e8ba`
- BinaryCIF 0.3.0 download (2026-12-06): <https://models.rcsb.org/1crn.bcif.gz>
- BinaryCIF gzip SHA-256: `b03c7d11663c7f6b450cd7339b4abd42feb5a64ef025b151ebf107ad892df168`

The tests compare atom coordinates and metadata, chain and residue identity,
unit cell, three declared disulfide connections and four protein secondary
structure ranges. The text download on 2026-12-06 matched the pinned mmCIF
fixture byte for byte.
