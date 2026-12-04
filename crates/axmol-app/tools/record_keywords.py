#!/usr/bin/env python3
"""Fold the selection-keyword findings into mechanics.json (idempotent)."""
import json
import os

p = os.path.join(os.path.dirname(__file__), "..", "mechanics.json")
m = json.load(open(p))
cc = m["command_console"]

cc["selection_grammar"] = (
    "chain A | /A  |  elem C | element C  |  name CA  |  resi 10-20 | .10  |  "
    "protein, polymer, organic, inorganic, solvent, het, ions, all, none  |  and / or / not  |  "
    "all within 4.0 of X  |  X around 5.0 (postfix)  |  byres X  |  a name made with 'create'"
)

cc["selection_keywords"] = {
    "source": "observed",
    "evidence": "ev_2618cca1c9b7017249157fe466c28db6f1e4bcaa16af5266535a7d80a38d4354",
    "where": "__data near file offset 8653136 (vm 0x840950) of _cmd.cpython-311-darwin.so",
    "found_by": "native_bytes_find for the hex of 'polymer.nucleic\\0' - exactly one match",
    "words": [
        "fixed", "fxd.", "restrained", "rst.", "polymer", "pol.", "polymer.protein",
        "polymer.nucleic", "organic", "org.", "inorganic", "ino.", "solvent", "sol.",
        "resname", "resn", "guide", "present", "pr.",
    ],
    "note": ("the keyword names and their dotted short forms are facts about the target; "
             "what each one computes was taken from the target's setting help, not its code"),
}

cc["atom_classes"] = {
    "source": "derived",
    "authority": ("data/setting_help.csv row 38, auto_classify_atoms: 'classifying atoms as polymer, "
                  "organic, solvent, or inorganic' - four separate classes"),
    "definitions": {
        "polymer": ("residue name is one of the 20 standard amino acids (polymer.protein) or a "
                    "nucleotide (polymer.nucleic); the amino-acid list was seen in the target's own "
                    "settings literals, the nucleotide list is estimated"),
        "organic": "a residue that contains at least one carbon atom and is not water",
        "solvent": "residue name in HOH, DOD, TIP3, TIP4, SOL, WAT (estimated list)",
        "inorganic": "neither organic nor solvent - ions and metals",
    },
    "corrections_made": [
        "organic first meant 'element is C/H/O/N/S/P' and selected all 5684 atoms, because every water carries an oxygen",
        "inorganic first meant 'not organic' and so swallowed the solvent class (215 atoms); the CSV names four separate classes, so it must not",
        "the keyword list existed twice, in main.rs and selection.rs, with different bodies - the crate parses an unknown bare word as Named, so selection.rs was the copy that actually ran",
    ],
    "test": {
        "fixture": "assets/classify_fixture.pdb",
        "composition": "1 alanine (5 atoms) + 1 HOH + one residue each of NA, CL, MG = 9 atoms",
        "why": "1tii holds only protein and ordered water, so ions and inorganic matter are unreachable with it",
        "observed": {
            "protein": 5, "organic": 5, "inorganic": 3, "solvent": 1,
            "ions": 3, "het": 4, "polymer": 5, "polymer.nucleic": 0,
        },
        "partition_check": "organic 5 + solvent 1 + inorganic 3 = 9, the atom count exactly",
    },
    "still_estimated": ("which residue names the target files into each class - only the class names and "
                        "the four-class sentence were read, never the code that fills them"),
}

d = cc.setdefault("tested_counts", {})
d["how"] = ("./target/release/axmol-desktop-app --run ... --screenshot, every count cross-checked with "
            "awk on the file's own fixed PDB columns")
d["elem C"] = 3405
d["elem N"] = 956
d["elem O"] = 1278
d["elem S"] = 45
d["element_sum_check"] = "3405 + 956 + 1278 + 45 = 5684, every atom in the file"
d["protein"] = 5469
d["het"] = 215
d["solvent"] = 215
d["water"] = 215
d["organic"] = 5469
d["inorganic"] = 0
d["ions"] = 0
d["chain C"] = 290
d["resi 5-15 and elem C"] = 331
d["byres elem S"] = 336
d["why_awk"] = ("self-consistency proves nothing - the file's columns are the outside reference. "
                "An earlier note here carried elem S 50 / byres 330 / het 1101 / protein 4583, which came "
                "from a stale build and from grep matching an echoed command line rather than its result")

json.dump(m, open(p, "w"), indent=1)
print("mechanics.json keys:", len(m), "console keys:", len(cc))
