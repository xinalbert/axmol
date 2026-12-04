# Plan

1. [todo] Triage the reference binary and open it as the active target — so every later read is against the right module
2. [todo] Recover the settings table from the global init function and bind index to row order — connect_cutoff 0.35, index equals the zero-based row number
3. [todo] Read _ElementTable at 0x414310, records of 18 bytes: name, symbol, vdw, mass — the same table drives drawing size and connectivity
4. [todo] Walk ObjectMoleculeConnect at 0x24bfb8 for the bond rule, cutoff, short-distance guard, valence cap 6 — minus one half confirmed against the lifter's minus 0.4
5. [todo] Decode ColorReset at 0x11be04 into the named-colour palette — 149 triples, nitrogen 0.2/0.2/1.0 after the dup trap
6. [todo] Read the shipped setting_help.csv as corroboration and for prose — 702 records; auto_classify_atoms at record 19 gives the four classes
7. [todo] Walk the residue-name character tries in the AtomInfoKnown functions — 27 protein, 10 water, 12 nucleic, 5 PNA names
8. [blocked] Resolve which SelectorClassifyAtoms counter sets class flag 0x08000080 (organic versus inorganic versus solvent filing) — the counter-to-class mapping around 0x327520 was not resolved; Rizin is not installed, so this needs a fresh objdump walk
9. [done] Bind all 52 original sheet rows to measured app behaviour in the M1 selftest — answered the earlier verdict that the sheet is readable but behaviour unverified
10. [done] Make the running program itself consume the sheet: sheet.rs, the values and selftest commands, a 53rd row, mutation-tested — answers the round-3 verdict that a source literal or core-loop self-test cannot establish the build uses the values
11. [done] Keep docs and report files in step with the code — MECHANICS.md is 537 lines with a refreshed 55-line appendix, selftest-report.txt regenerated from the current binary
12. [todo] Decide whether AXMol should adopt the cutoff scaling that it currently skips — recorded divergence; the target scales connect_cutoff, AXMol applies 0.35 flat
