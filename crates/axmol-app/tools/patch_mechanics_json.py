import json
d=json.load(open('../mechanics.json'))
EV_SET="ev_dbfd479fed555e15b3baf5f5c9b0d4d4272716c86c7789cd96fd053d8584f546"
EV_TAB="ev_979b4b54d7faf5244ec8f8fc2507e10994fdabc78b94510746cf5109fee308a0"
EV_CON="ev_687532ee4ade11cd10dbefc19f6f5a6f392feb601c91759fabe76bb3fe663a80"
EV_FUN="ev_7ddc1386b41a9c2d1275ca0b1d551915e240976e0bee6091ba8c45b883421aac"
EV_COL="ev_8aa7caf423e70a78c742f77759382a01fd536f74bac0f878a43d99f5f5c7fc7b"
EV_WAT="ev_4e79406e230763aa2ba043e1e8a045de1ff20d00bee6ff17085e4d8e146904f8"
EV_NUC="ev_ad51fc013ee9fc27a3240f71786ad12302d011ec83d6cc22c9b845a30cb66b7f"
EV_POL="ev_2b3429b0c358dcfb3f159a8b0608f6af88098d7d3755b1f7ca91a27655e57623"
EV_KW ="ev_2618cca1c9b7017249157fe466c28db6f1e4bcaa16af5266535a7d80a38d4354"
EV_CSV="ev_45e62e2a046238efeb810a10f3ecb0022370dd7987e7e2414369c979dacde344"
EV_BUILD="ev_ac5b81a9070d57c4d9b5b17b1218a958124e24aaaf02632556296e81af558ef9"

d['version']=2
d['how_to_read_this']=("Every entry carries a source label: observed = read directly out of the target's "
 "bytes or disassembly, derived = worked out from observed facts, estimated = a best guess kept because "
 "nothing in the target settles it. Each also names the function and address it came from plus an ev_ "
 "evidence id. The target was never executed: this is a static, register-level read, so nothing here "
 "shows that code actually ran. See decompiled_functions for one row per value.")

d['settings_table_layout']['index_convention']=("The setting index is the 0-based ROW NUMBER of the table, "
 "which equals (line number of tools/settings_table.tsv - 1). Pinned by two accessor agreements inside "
 "ObjectMoleculeConnect @0x24bfb8: _SettingGetIi(0xb3)=179 lands on row 179 connect_mode, declared int, "
 "and _SettingGetIf(0xb6)=182 lands on row 182 connect_cutoff, declared float.")
d['settings_table_layout']['evidence']=EV_TAB
d['settings_table_layout']['caveat']=("The u16 written at +0x08 is NOT the public setting index: ambient, "
 "direct, reflect, power, specular and field_of_view all carry 259 there, and stick_radius and line_width "
 "both carry 1539. Column 1 of tools/settings_table.tsv is therefore corrupt and was withdrawn; use the "
 "row number instead.")

idx={'solvent_radius':5,'ambient':8,'direct':9,'reflect':10,'stick_radius':22,'line_width':45,'specular':85,
     'cgo_line_width':129,'valence_size':135,'sphere_scale':155,'field_of_view':152,'connect_mode':179,
     'connect_cutoff':182,'stick_quality':None,'depth_cue':None,'power':None,'ray_trace_frames':None,
     'transparency':None,'surface_quality':None,'min_mesh_spacing':None}
newdef=[]
for row in d['defaults']:
    n=row['name']
    if n=='bonding_vdw_cutoff':
        continue
    if n=='field_of_view':
        row['setting_index']=152; row['source']='observed'
        row['note']=("Recovered table row 153 (index 152) holds 20 with the f32 bit pattern 1101004800 = 20.0; "
                     "data/setting_help.csv independently says (float: 1-179: default: 20.0). An earlier draft "
                     "of this file called fov estimated and claimed no row existed - a bad grep, withdrawn.")
        row['evidence']=EV_SET
    elif n=='line_width':
        row['setting_index']=45; row['observed_default']=1.49
        row['note']="Read twice, once from literal-pool slot 0x3da150; the CSV prose says 1.4, the binary value is shipped."
    elif n in ('background_rgb','selection_rgb'):
        row['source']='estimated'
        row['note']=("Not a row in the settings table: the target resolves colours by name at run time. "
                     "selection_rgb now uses the palette entry closest to the target's own yellow-ish "
                     "selection colour and stays a design choice of this rebuild.")
    else:
        if row.get('setting_index') is None: row['setting_index']=idx.get(n)
    newdef.append(row)
for n,v,t in (('connect_cutoff',0.35,'float'),('connect_mode',1,'int')):
    newdef.append({"name":n,"kind":t,"observed_default":v,"axmol_start_value":v,"source":"observed",
      "setting_index":182 if n=='connect_cutoff' else 179,
      "evidence":EV_SET,"read_at":"ObjectMoleculeConnect @0x24bfb8, 0x24c054 (_SettingGetIf) / 0x24c09c (_SettingGetIi)",
      "note":("Binary default 0.35 for connect_cutoff; data/setting_help.csv states 0.4, so the two disagree and "
              "the value actually stored in the code is used. connect_mode selects how neighbours are enumerated; "
              "modes 4 and 2 are special-cased at 0x24c060-0x24c06c but what each mode number means is not decoded.")}
      )
d['defaults']=newdef

d['bonding']={
 "function":"ObjectMoleculeConnect","address":"0x24bfb8","size_bytes":3788,"source":"observed",
 "evidence":[EV_CON,EV_FUN,EV_SET],
 "rule":"bond when dist <= (vdw_i + vdw_j)/2 + connect_cutoff, with connect_cutoff 0.35 (setting index 182)",
 "rule_addresses":"test at 0x24c484-0x24c494: s1=(vdw_i+vdw_j)*s13 then s0=dist+s1, compared against the cutoff",
 "half_constant":"-0.5, from the instruction 'fmov s13, #-0.5' at 0x24c184. The clean-room lifter's pseudocode rendered this as -0.4; the raw instruction says -0.5 and that is what is shipped. An earlier draft of MECHANICS.md wrote the rule as 80% of the vdW sum - withdrawn, it was not equivalent.",
 "radii_field":"f32 at atom+0x38, loaded from _ElementTable @0x414310",
 "distance_arithmetic":"computed in double precision at 0x24c414-0x24c460 (ldp s,s / fcvt d / fsub / fmadd / fsqrt), zero-guarded by fcmp d0,#0.0 with fcsel, then narrowed back to f32",
 "minimum_separation":"pairs closer than 1e-4 angstrom are skipped, not bonded (0x24c464-0x24c474, fmov s1,#0xb71738d1 = 0.0001f)",
 "margin_chain":[
   {"condition":"atom i is hydrogen","effect":"cutoff - 0.2","address":"0x24c4a4 (fcsel)"},
   {"condition":"both atoms hydrogen","effect":"never bonded","address":"0x24c4b4 (b.ne)"},
   {"condition":"either atom is sulfur","effect":"cutoff + 0.2","address":"0x24c4c4"},
   {"condition":"atom i is sulfur","effect":"cutoff + 0.2","address":"0x24c4dc"},
   {"condition":"atom j is hydrogen","effect":"the -0.2 branch wins","address":"0x24c4e8"}
 ],
 "margin_immediates":{"0.2":"0x3e4ccccd","-0.2":"0xbe4ccccd","2.5":"0x40200000 (s10 = cutoff+2.5, used once at 0x24c274 as a neighbour-search radius with s15 = +/-1.0; the use is not fully documented)"},
 "atomic_number_field":"byte at atom+0x71, the same field compared against 1 (H) and 0x10 (S) here",
 "valence_budget":"AtomInfoGetExpectedValence @0x1aee24, clamped by cmp w0,#0 / csel w8,#6,w0,lt at 0x24c1dc-0x24c1e4, decremented per bond at 0x24c72c-0x24c75c (0xfe marks saturated)",
 "connect_mode":"index 179, read only when the caller passes mode<0; a mode byte >=1 additionally requires both atoms to share the int32 at atom+0xc (0x24c4f0-0x24c508), i.e. the same fragment",
 "in_loop_class_tests":"water and polymer name tests are called inside the pair loop at 0x24c590, 0x24c5e4, 0x24c60c",
 "sparse_file_handling":d['bonding'].get('sparse_file_handling',{}),
 "verification":[
   {"probe":"2.000 A C-C","expected":"bonded ((1.7+1.7)/2+0.35 = 2.05 >= 2.0)","observed":"1 bond","source":"observed on this rebuild","evidence":EV_BUILD},
   {"probe":"4.200 A C-C","expected":"not bonded","observed":"0 bonds","source":"observed on this rebuild","evidence":EV_BUILD},
   {"probe":"2.300 A S-S","expected":"bonded only with the sulfur +0.2 bonus (limit 2.1)","observed":"1 bond","source":"observed on this rebuild","evidence":EV_BUILD},
   {"probe":"1.700 A C-H","expected":"not bonded (limit 1.55 after -0.2)","observed":"0 bonds","source":"observed on this rebuild","evidence":EV_BUILD},
   {"probe":"1.300 A H-H","expected":"never bonded","observed":"0 bonds after the exclusion was added","source":"observed on this rebuild","evidence":EV_BUILD,"note":"This was a real bug found by the probe: the H-H exclusion documented in MECHANICS.md was missing from the code, and 1.300 A H-H used to bond."},
   {"probe":"two atoms 0.00005 A apart","expected":"skipped","observed":"0 bonds","source":"observed on this rebuild","evidence":EV_BUILD},
   {"probe":"assets/1tii.pdb","expected":"5684 atoms","observed":"5575 bonds, sampled N-CA 1.49 A","source":"observed on this rebuild","evidence":EV_BUILD}
 ],
 "limit":"1tii.pdb carries 12 CONECT records and the reader imports them, so on that file the file's own connectivity dominates; the rule above is therefore verified on the CONECT-free probes, not on 1tii."
}
d['bonding'].pop('bonding_vdw_cutoff',None)
d['colours']={
 "function":"ColorReset","address":"0x11be04","wrapper":"ColorInit @0x1308f0 (33 instructions)","source":"observed",
 "evidence":[EV_COL,EV_CON],
 "counts":{"name_sites":176,"triples_decoded":149,"name_sites_without_decoded_triple":27,"table_rows_in_app":147},
 "method":"Each colour is one block of straight-line code: the name is materialised (add x8, x8, #0x.. ; \"name\"), then the three floats are staged into the 12-byte stack slot at [x19,#-0x20], -0x1c, -0x18. The palette is a hash map assembled at run time, which is why no contiguous table of RGB triples exists to byte-search for.",
 "decoder_traps":[
   "a 64-bit store (stur dN, or stur xzr) at -0x20 fills TWO slots, red and green; counting one value per store loses a channel. black and blue use stur xzr, which a decoder knowing only wzr misses entirely",
   "immediates are often composed with mov/movk pairs, and movi vN.2s,#b,lsl #24 / fmov vN.2s,#imm also stage values; ignoring them yields wrong triples (one early pass reported carbon 0.2/0.784/0.0 and nitrogen 0/1/0)",
   "the value load can precede the name site, so a window that starts at the name loses the defining load and the neighbour's value leaks in - the cause of the two passes that disagreed on 2 of 133 names"
 ],
 "cross_validation":"Two independent decoder passes agree on 131 of 133 common names within 0.02; all decoded triples lie in 0.0-1.0; the definitional colours come out exact (white #FFFFFF, black #000000, blue #0000FF, green #00FF00, grey #808080, orange #FF8000, pink #FFA6D9).",
 "observed_values":{
   "carbon":[0.2,1.0,0.2],"hydrogen":[0.9,0.9,0.9],"nitrogen":[0.0,0.0,1.0],"oxygen":[1.0,0.3,0.3],
   "sulfur":[0.9,0.775,0.25],"phosphorus":[1.0,0.502,0.0],"iron":[0.878,0.4,0.2],"zinc":[0.49,0.502,0.69],
   "sodium":[0.671,0.361,0.949],"chlorine":[0.122,0.941,0.122],
   "white":[1.0,1.0,1.0],"black":[0.0,0.0,0.0],"blue":[0.0,0.0,1.0],"green":[0.0,1.0,0.0]},
 "carbon_is_green":"The target's carbon is 0.2/1.0/0.2, a bright green, not the grey of conventional CPK tables. AXMol ships the observed value, so its carbon looks green.",
 "unresolved":{"names":"27 name sites have no decoded triple: cyan, yellow, magenta, dash, hotpink, chartreuse, limegreen, teal, tv_green and the remaining dark*/light* variants. Their blocks build values through ldp pairs and overlapping loads that the shipped decoder skips.",
   "still_missing":["red","cyan","yellow","magenta"]},
 "derived_additions":{
   "red":[1.0,0.0,0.0],"cyan":[0.0,1.0,1.0],"yellow":[1.0,1.0,0.0],"magenta":[1.0,0.0,1.0],
   "source":"derived","note":"cyan, yellow and magenta DO have name sites (0x11c734, 0x11c8c4, 0x11cbdc) but their staging code was not decoded with confidence, and red has no staging site in this function at all (a red C string exists at 0x3b77c3 beside green and blue, so the name is in the binary). The triples shipped for these four are the definitions of the words in an RGB palette, not values read from the target. They are listed first in NAMED_COLORS with this note in the source."},
 "not_observed":"ColorReset maps name -> RGB. It does not show that the target paints element C with the colour named carbon; that element-to-name choice lives on the Python side, which this project did not decompile. The triples are observed, the element mapping is inferred.",
 "superseded":"An earlier version of this file, and unknown unk_ddccc285f1c8a3b7, said the palette was estimated because a byte scan found no element-to-colour table. The scan was correct and the conclusion wrong: the palette is assembled at run time, so there is no table to find. See MECHANICS.md section 9."
}
d['elements_table']['address']='0x414310'
d['elements_table']['address_note']="An earlier draft said 0x414300, which is 0x10 short and reads one record early; 0x414310 is the value of the local symbol _ElementTable."
d['elements_table']['rows_file']="tools/elements_observed.tsv (header + 118 elements)"
d['elements_table']['used_by_axmol']="scene.rs sizes each drawn sphere from this vdw radius times sphere_scale (default 1.0); it replaced an invented display-radius formula."

d['residue_classes']={
 "source":"observed","method":"ldrb + compare against uppercase ASCII immediates; no tables, no string calls. Nothing was executed.",
 "protein":{"function":"AtomInfoKnownProteinResName","address":"0x1ab5d4","instructions":273,
   "accepted":["ALA","ARG","ASN","ASP","CYS","CYX","GLN","GLU","GLY","HID","HIE","HIP","HIS","ILE","LEU","LYS","MET","MEE","MSE","PHE","PRO","PTR","SER","THR","TRP","TYR","VAL"],
   "count":27,"evidence":[EV_FUN,EV_CON],
   "notes":[
     "AS? node 0x1ab878-0x1ab894 masks (s[2]-'N') by ~0xfd, accepting BOTH ASN and ASP; an earlier draft said ASN only, which wrongly excluded the most common acidic residue",
     "the M node accepts MEE: the s[2] compare at 0x1ab820 tests 'T' and falls through to 0x1ab834 testing 'E' on the same byte, sharing the tail with MET/MSE",
     "the P node accepts PHE, PRO and PTR (0x1ab8b0/0x1ab8c8/0x1ab8e0), so a phosphotyrosine cap counts as protein",
     "C node accepts CYS and CYX (0x1ab6c8/0x1ab6d4)"]},
 "water":{"function":"AtomInfoKnownWaterResName","address":"0x1ab420","instructions":75,"evidence":[EV_WAT],
   "accepted":["DOD","HOD","H2O","HOH","SPC","SOL","T3P","T4P","TIP","WAT"],
   "split":"signed compare against 'R' at 0x1ab424 with b.le routes names starting at or before R into the D/H path; then S at 0x1ab42c, T at 0x1ab434, W at 0x1ab43c",
   "t_branch":"s[1]-'3' must be <= 0x16 and survive and #0x7fffff then and #0xffc00003 (0x1ab4c8-0x1ab4e4), leaving bits 0,1,22 = '3','4','I'; then s[2]=='P'",
   "withdrawn":"'TIP3' and 'TIP4' were listed in an earlier version of this file and in the shipped table. They cannot pass: the trie requires a 4th... no third character 'P', so only T3P/T4P/TIP are accepted. HOD, T3P and T4P were also missing.",
   "test":{"fixture":"assets/wat_probe.pdb","residues":["DOH","TIP","XXX","HOD","T4P","SOL"],"select_solvent":4,"rejects":["DOH","XXX"],"evidence":EV_BUILD}},
 "nucleic":{"function":"AtomInfoKnownNucleicResName","address":"0x1ab8fc","instructions":30,"evidence":[EV_NUC],
   "flow":"calls AtomInfoKnownPNAResName first (0x1ab90c); else load one byte and at 0x1ab934 csel rewinds the pointer unless it was 'D' (so a leading D is skipped, not required), then (s[0]-'A') must be <= 0x14 and survive & 0x00180145, and 0x1ab95c requires the name to end there",
   "mask_letters":["A","C","G","I","T","U"],"accepted":["A","C","G","I","T","U","DA","DC","DG","DI","DT","DU"]},
 "pna":{"function":"AtomInfoKnownPNAResName","address":"0x1ab974","accepted":["APN","CPN","GPN","TPN","IPN"],
   "strings":"five string_views over __const 0x4142c0","evidence":"ev_22db29e9c5554e3205f0a38c5c83396c482c9a4607a1e6d3a6e4902c9476b22a"},
 "polymer":{"function":"AtomInfoKnownPolymerResName","address":"0x1ab54c","instructions":34,"evidence":[EV_POL],
   "flow":"calls the protein test and returns on a hit (0x1ab55c-0x1ab564), then the PNA test (0x1ab578), then the same skip-a-leading-D + mask 0x00180145 code as the nucleic function",
   "meaning":"polymer = protein UNION PNA UNION the one-letter nucleic names",
   "withdrawn":"An earlier note here read polymer as 'any name whose last letter is A C G I T U'. The mask is applied to the first letter after the optional D, and the name must end immediately, so a 3-letter residue name never qualifies on that test."},
 "case":"every immediate compared is uppercase ASCII, so the target is case-sensitive (observed); AXMol matches case-insensitively on purpose",
 "keyword_names":{"source":"observed","evidence":[EV_KW,EV_CSV],
   "where":"__data near file offset 8653136 (vm 0x840950), found by searching for 'polymer.nucleic', which occurs exactly once",
   "keywords":["fixed","fxd.","restrained","rst.","polymer","pol.","polymer.protein","polymer.nucleic","organic","org.","inorganic","ino.","solvent","sol.","resname","resn","guide","present","pr."]},
 "partition":{"source":"derived","evidence":[EV_CSV],
   "stated_by":"data/setting_help.csv row 38, auto_classify_atoms: 'classifying atoms as polymer, organic, solvent, or inorganic' - four separate classes",
   "implemented":"organic = a non-water residue containing carbon; solvent = a water residue; inorganic = neither",
   "test":{"fixture":"assets/classify_fixture.pdb (9 atoms: 1 alanine, 1 HOH, NA, CL, MG)","organic":5,"solvent":1,"inorganic":3,"ions":3,"polymer":5,"sum":"5+1+3 = 9, exactly the atom count"},
   "still_estimated":"which residues the target files into each class: only the keyword names and that one sentence were read, never the code that fills them"}}

d['decompiled_functions']=[
 {"value":"settings table layout and 255 recovered default rows","function":"___cxx_global_var_init","address":"0x19adac","extent":"0x19adac-0x1a0a00","evidence":EV_TAB,"source":"observed"},
 {"value":"setting index = 0-based row number","function":"ObjectMoleculeConnect","address":"0x24bfb8","detail":"_SettingGetIi(0xb3)=179 connect_mode int and _SettingGetIf(0xb6)=182 connect_cutoff float both agree with the row layout","evidence":[EV_CON,EV_SET],"source":"derived"},
 {"value":"connect_cutoff default 0.35","function":"___cxx_global_var_init","address":"row 182 (+0xb6)","evidence":EV_SET,"source":"observed","conflict":"data/setting_help.csv says 0.4"},
 {"value":"bond test dist <= (vdw_i+vdw_j)/2 + cutoff","function":"ObjectMoleculeConnect","address":"0x24c484-0x24c494","evidence":EV_CON,"source":"observed"},
 {"value":"the 0.5 halving constant","function":"ObjectMoleculeConnect","address":"0x24c184","detail":"fmov s13, #-0.5; the lifter's pseudocode rendered -0.4 and was wrong","evidence":EV_CON,"source":"observed"},
 {"value":"H/S margin chain","function":"ObjectMoleculeConnect","address":"0x24c4a4-0x24c4e8","evidence":EV_CON,"source":"observed"},
 {"value":"distance computed in double, then narrowed","function":"ObjectMoleculeConnect","address":"0x24c414-0x24c460","evidence":EV_CON,"source":"observed"},
 {"value":"skip pairs closer than 1e-4 A","function":"ObjectMoleculeConnect","address":"0x24c464-0x24c474","evidence":EV_CON,"source":"observed"},
 {"value":"bond budget clamped to 6","function":"ObjectMoleculeConnect","address":"0x24c1dc-0x24c1e4","evidence":EV_CON,"source":"observed"},
 {"value":"element names, symbols, vdW radii, masses","function":"_ElementTable","address":"0x414310","evidence":EV_TAB,"source":"observed"},
 {"value":"expected valence by atomic number","function":"AtomInfoGetExpectedValence","address":"0x1aee24","detail":"selector 0 -> jump table at 0x3dac1c, arms from 0x1aeeb8","evidence":EV_FUN,"source":"observed"},
 {"value":"protein residue names (27)","function":"AtomInfoKnownProteinResName","address":"0x1ab5d4","evidence":EV_CON,"source":"observed"},
 {"value":"water residue names (10)","function":"AtomInfoKnownWaterResName","address":"0x1ab420","evidence":EV_WAT,"source":"observed"},
 {"value":"nucleic residue names","function":"AtomInfoKnownNucleicResName","address":"0x1ab8fc","evidence":EV_NUC,"source":"observed"},
 {"value":"PNA residue names","function":"AtomInfoKnownPNAResName","address":"0x1ab974","evidence":EV_NUC,"source":"observed"},
 {"value":"polymer = protein union nucleic","function":"AtomInfoKnownPolymerResName","address":"0x1ab54c","evidence":EV_POL,"source":"observed"},
 {"value":"named colour palette (176 names, 149 triples)","function":"ColorReset","address":"0x11be04","evidence":EV_COL,"source":"observed"},
 {"value":"ColorReset is wrapped, not the entry point","function":"ColorInit","address":"0x1308f0","evidence":EV_COL,"source":"observed"},
 {"value":"selection keyword names","function":"(data only)","address":"vm 0x840950 / file 8653136","evidence":EV_KW,"source":"observed"},
 {"value":"four classification classes","function":"(data only)","address":"data/setting_help.csv row 38","evidence":EV_CSV,"source":"observed"},
 {"value":"element -> colour-name choice","function":"(python side)","address":None,"evidence":None,"source":"inferred","note":"not decompiled; ColorReset gives name->RGB only"},
 {"value":"background and selection RGB","function":None,"address":None,"evidence":None,"source":"estimated","note":"the target resolves these by colour name at run time"},
 {"value":"connect_mode 4 and 2 semantics","function":"ObjectMoleculeConnect","address":"0x24c060-0x24c06c","evidence":EV_CON,"source":"estimated","note":"the branches are located; what each mode means is not decoded - recorded as an open item"},
 {"value":"s10 = cutoff+2.5 neighbour radius","function":"ObjectMoleculeConnect","address":"0x24c274","evidence":EV_CON,"source":"observed","note":"the value and its single use are read; its purpose is not"},
 {"value":"AtomInfoType+0x6d selector tables 1/2/0xff","function":"AtomInfoGetExpectedValence","address":"0x3dae78 / 0x3daedc / 0x3daeb0","evidence":EV_FUN,"source":"estimated","note":"arrays located but the contents read as ASCII, so the 'valence table' reading was wrong; what they classify is unknown"}
]
d['unknowns']={"cpk_colour_table":"resolved - see colours; the palette is in ColorReset @0x11be04, there is no contiguous table to find",
  "still_open":["what each connect_mode value means","the meaning of the u16 at +0x08 in each settings row","what the valence selector tables at 0x3dae78/0x3daedc/0x3daeb0 classify","which residues the target files as organic / inorganic / solvent","the element-to-colour-name mapping (python side)","settings rows 0x1df, 0x1e0, 0x1e7, 0x149 are read but unnamed","27 colour names whose staging blocks were not decoded"]}
d['corroboration']['fov_agreement']="field_of_view 20.0 appears both in the recovered table (index 152) and in data/setting_help.csv; an earlier draft called it estimated - withdrawn."
json.dump(d,open('../mechanics.json','w'),indent=1)
print('keys now:',len(d),'defaults:',len(d['defaults']),'functions:',len(d['decompiled_functions']))
