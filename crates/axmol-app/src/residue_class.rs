/// Standard amino-acid residues plus the modified and alias forms the target
/// accepts. Transcribed branch by branch from `AtomInfoKnownProteinResName`
/// @0x1ab5d4 in `_cmd.cpython-311-darwin.so`: a binary trie on the first
/// character with per-letter nodes, three of which are bitmasks on the third
/// character (`0xfd` for AS{N,P}, `0x881` for GL{N,U,Y}, `0x9003` for
/// HI{D,E,P,S}); the M node accepts MET/MEE/MSE and the P node PHE/PRO/PTR. See MECHANICS.md section 4; evidence
/// `ev_0e28b8fc633e69a8dac8158434a6cc22744aa0b2182058421dc2c4ba710d1396`.
/// Label: observed. The target compares uppercase ASCII only (case-sensitive);
/// we match case-insensitively on purpose so lowercase input still works.
pub fn is_protein_residue(name: &str) -> bool {
    const AA: [&str; 27] = [
        "ALA", "ARG", "ASN", "ASP", "CYS", "CYX", "GLN", "GLU", "GLY", "HID", "HIE", "HIP", "HIS",
        "ILE", "LEU", "LYS", "MET", "MEE", "MSE", "PHE", "PRO", "PTR", "SER", "THR", "TRP", "TYR",
        "VAL",
    ];
    AA.iter().any(|a| a.eq_ignore_ascii_case(name))
}

/// Water and the common water models, from `AtomInfoKnownWaterResName`
/// @0x1ab420 (MECHANICS.md section 4). Label: observed.
pub fn is_water_residue(name: &str) -> bool {
    crate::elements::WATER_RESIDUES
        .iter()
        .any(|w| w.eq_ignore_ascii_case(name))
}

/// Synthetic-DNA residue names: the five string views `AtomInfoKnownPNAResName`
/// @0x1ab974 reads straight out of `__const` 0x4142c0. Label: observed.
pub fn is_pna_residue(name: &str) -> bool {
    const PNA: [&str; 5] = ["APN", "CPN", "GPN", "TPN", "IPN"];
    PNA.iter().any(|p| p.eq_ignore_ascii_case(name))
}

/// Nucleic-acid residues, from `AtomInfoKnownNucleicResName` @0x1ab8fc: it
/// first calls the PNA test, then skips one optional leading `D` (the `csel` at
/// 0x1ab934) and requires the next character to land on a bit of the mask
/// 0x00180145 (bits 0,2,6,8,19,20 = A C G I T U) with the name ending right
/// there (`ldrb w8,[x8,#1]` / `cbz` at 0x1ab95c). So exactly A C G I T U and
/// DA DC DG DI DT DU, plus the five PNA names. See MECHANICS.md section 4;
/// evidence `ev_ad51fc013ee9fc27a3240f71786ad12302d011ec83d6cc22c9b845a30cb66b7f`.
/// Label: observed.
pub fn is_nucleic_residue(name: &str) -> bool {
    is_pna_residue(name) || is_nucleic_base(name)
}

/// The shared optional-`D` + single-base-letter test used by both the nucleic
/// and the polymer predicates.
fn is_nucleic_base(name: &str) -> bool {
    let up = name.to_ascii_uppercase();
    let base = up.strip_prefix('D').unwrap_or(&up);
    matches!(base, "A" | "C" | "G" | "I" | "T" | "U")
}

/// `polymer` in the target: `AtomInfoKnownPolymerResName` @0x1ab54c calls the
/// protein test, then the PNA test, then the *same* optional-`D` base-letter
/// block as the nucleic function - so polymer = protein + nucleic, with no
/// extra names. Label: observed.
pub fn is_polymer_residue(name: &str) -> bool {
    is_protein_residue(name) || is_nucleic_residue(name)
}
