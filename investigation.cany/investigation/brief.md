# Brief

**Question:** What are the actual functions and formulas inside PyMOL that implement what AXMol rebuilds (element radii and colours, bond inference, selection class keywords, sphere/stick/line drawing parameters, settings defaults), read from decompiled pseudocode rather than byte searches?

**Purpose:** Replace estimated/derived numbers with decompiled ground truth from the reference program.

**Targets:**
- /Volumes/albert_xin/Applications/Open-Source-PyMOL.app/Contents/Resources/lib/pymol/_cmd.cpython-311-darwin.so

**Constraints:**
- Deep mode: decompile with native_function_pseudocode, not just byte reads
- Only edit files under app/
- Never copy logos/brand names/long text; neutral AXMol
- Static evidence only - never claim the target's code ran

**Done when:** MECHANICS.md carries real function addresses with the decompiled formulas and rules; app code updated to match; cargo build green.
