# Hypotheses

## hyp_1 (Supported)

The values sheet is more than a readable list of numbers: every row it carries is also a behaviour the rebuilt program demonstrably has, so a build that ignored any row would fail a check instead of passing by luck.

Prediction: app/src/selftest.rs reports one measured check per sheet row and 52 of 52 rows pass with exit code 0; deliberately breaking the bonding code (change the cutoff, drop the half-sum, delete the hydrogen-hydrogen guard) makes the suite exit non-zero and names the rows affected.

Supporting: ev_ac5b81a9070d57c4d9b5b17b1218a958124e24aaaf02632556296e81af558ef9

- Prediction held exactly. Measured this session: ./target/release/axmol-desktop-app --selftest -> "selftest: 53 of 53 checks pass, 0 fail", exit 0 (52 sheet rows + a row-count guard), and cargo test -> 4 passed, 0 failed; debug and release builds emit no warning of ours. The falsification half was also tested, by mutating the bonding code three ways: CONNECT_CUTOFF 0.35 -> 0.45 broke exactly 1 row (bonding/connect_cutoff); replacing (vdw_i+vdw_j)*0.5 with the full sum broke 5 rows; deleting the hydrogen-hydrogen guard broke 1 row. Each mutation exited non-zero and named its rows, then was reverted. Remaining gap, stated rather than hidden: 4 of the 52 rows are labelled estimated and are checked as claims about the build's own defaults, not as copies of the target - including the organic/solvent/inorganic filing rule, whose target-side branch in SelectorClassifyAtoms @0x326a38 has not been walked in raw disassembly.
- Strengthened this turn: the claim is no longer only that each sheet row is measured, but that the built program itself reads the sheet. app/src/sheet.rs bakes mechanics.json in with include_str!, main.rs exposes `values` and `selftest` console commands that parse it at run time, and the 53rd row ("mechanics sheet consumed at run time") is checked by calling report() and asserting the printed text. Mutation-tested twice: changing rows.len() to rows.len()-1 gave "53 of 54 checks pass, 1 fail" exit 1, and rewording the bonding line failed the cutoff clause. One caveat kept honest: 4 of the 53 rows (including the organic/solvent/inorganic filing) remain flagged estimated, so "measured" applies to AXMol's own behaviour, not to a proof that every number matches the target's intent.
