# AXMol 命令参考

使用 `axmol run FILE.axm` 执行脚本，使用 `axmol help COMMAND` 查询帮助。桌面控制台使用 `ax help COMMAND`。运行实例见 [Python 快速开始](python-quickstart.md) 和 [桌面命令速查](desktop-commands.md)。

## delete object

Remove one named object.

```text
delete object OBJECT
```

Python: `scene.cmd.delete_object("sample")`

- `OBJECT` — Exact object name.

Reports the deleted object.

```text
delete object sample
```

## h_add

Add missing hydrogens to standard protein residues in one inline frame using fixed protonation templates.

```text
h_add OBJECT [--selection EXPR]
```

Python: `scene.cmd.h_add("sample", selection="chain A")`

- `OBJECT` — Exact object name.
- `--selection` — Protein parent atoms to hydrogenate (default all).

Reports atom and residue totals. Existing coordinates are preserved.

```text
h_add sample --selection "chain A"
```

## atom add

Add an atom to a uniquely selected residue.

```text
atom add OBJECT --selection EXPR --name NAME --element SYMBOL --position X,Y,Z
```

Python: `scene.cmd.add_atom("sample", selection="chain A and resi 10", name="OXT", element="O", position=(1, 2, 3))`

- `OBJECT` — Exact object name.
- `--selection` — Selection evaluated against the named object.
- `--name` — Atom name.
- `--element` — Element symbol.
- `--position` — Cartesian coordinates in Å.

Reports the remaining atom and residue totals.

```text
atom add sample --selection "chain A and resi 10" --name OXT --element O --position 1,2,3
```

## atom set

Change one atom’s name, element or current-frame coordinates.

```text
atom set OBJECT --selection EXPR [--name NAME] [--element SYMBOL] [--position X,Y,Z]
```

Python: `scene.cmd.set_atom("sample", selection="chain A and resi 10 and name CA", position=(1, 2, 3))`

- `OBJECT` — Exact object name.
- `--selection` — Selection evaluated against the named object.
- `--name` — New atom name.
- `--element` — New element symbol.
- `--position` — New Cartesian coordinates in Å.

Reports the remaining atom and residue totals.

```text
atom set sample --selection "chain A and resi 10 and name CA" --position 1,2,3
```

## atom delete

Delete selected atoms and bonds incident to them.

```text
atom delete OBJECT --selection EXPR
```

Python: `scene.cmd.delete_atoms("sample", selection="elem H")`

- `OBJECT` — Exact object name.
- `--selection` — Selection evaluated against the named object.

Reports the remaining atom and residue totals.

```text
atom delete sample --selection "elem H"
```

## bond add

Add a covalent bond between two selected atoms.

```text
bond add OBJECT --selection EXPR --order ORDER
```

Python: `scene.cmd.add_bond("sample", selection="chain A and resi 10 and name C+OXT", order="single")`

- `OBJECT` — Exact object name.
- `--selection` — Select exactly two atoms in the named object.
- `--order` — One of single, double, triple or aromatic.

Reports the atom and residue totals.

```text
bond add sample --selection "chain A and resi 10 and name C+OXT" --order single
```

## bond set

Set the order of an existing covalent bond.

```text
bond set OBJECT --selection EXPR --order ORDER
```

Python: `scene.cmd.set_bond("sample", selection="chain A and resi 10 and name C+OXT", order="double")`

- `OBJECT` — Exact object name.
- `--selection` — Select exactly two atoms in the named object.
- `--order` — One of single, double, triple or aromatic.

Reports the atom and residue totals.

```text
bond set sample --selection "chain A and resi 10 and name C+OXT" --order double
```

## bond delete

Delete the bond between two selected atoms.

```text
bond delete OBJECT --selection EXPR
```

Python: `scene.cmd.delete_bond("sample", selection="chain A and resi 10 and name C+OXT")`

- `OBJECT` — Exact object name.
- `--selection` — Select exactly two atoms in the named object.

Reports the atom and residue totals.

```text
bond delete sample --selection "chain A and resi 10 and name C+OXT"
```

## residue add

Add a residue with its first atom. Create the named chain if needed.

```text
residue add OBJECT --chain ID --number N [--insertion CODE] --name NAME --atom-name NAME --element SYMBOL --position X,Y,Z
```

Python: `scene.cmd.add_residue("sample", chain="A", number=101, name="GLY", atom_name="CA", element="C", position=(1, 2, 3))`

- `OBJECT` — Exact object name.
- `--chain` — Author chain identifier.
- `--number` — Author residue number.
- `--insertion` — Optional residue insertion code.
- `--name` — Residue name.
- `--atom-name` — Name of the first atom.
- `--element` — Element symbol.
- `--position` — Cartesian coordinates in Å.

Reports the remaining atom and residue totals.

```text
residue add sample --chain A --number 101 --name GLY --atom-name CA --element C --position 1,2,3
```

## residue rename

Change the name of one selected residue.

```text
residue rename OBJECT --selection EXPR --name NAME
```

Python: `scene.cmd.rename_residue("sample", selection="chain A and resi 10", name="ALA")`

- `OBJECT` — Exact object name.
- `--selection` — Selection evaluated against the named object.
- `--name` — Residue name.

Reports the remaining atom and residue totals.

```text
residue rename sample --selection "chain A and resi 10" --name ALA
```

## residue delete

Delete every residue touched by the selection and its atoms and bonds.

```text
residue delete OBJECT --selection EXPR
```

Python: `scene.cmd.delete_residues("sample", selection="resn HOH")`

- `OBJECT` — Exact object name.
- `--selection` — Selection evaluated against the named object.

Reports the remaining atom and residue totals.

```text
residue delete sample --selection "resn HOH"
```

## load

Load the first coordinate-bearing record.

```text
load PATH [--name NAME] [--replace]
```

Python: `scene.cmd.load(path, *, name=None, replace=False)`

- `PATH` — Local structure file. In scripts, paths are relative to the script directory.
- `--name` — Object name. Defaults to the file stem.
- `--replace` — Replace an object with the same name. Default: off.

Object name, atom, bond and frame totals, source record and diagnostics.

```text
load "1crn.pdb" --name crambin
```

## select

Save a selection by atom identity.

```text
select NAME --expr EXPR
```

Python: `scene.cmd.select(name, *, expr)`

- `NAME` — Name to assign or update. Reserved selection keywords are excluded.
- `--expr` — Selection expression, quoted when it contains spaces.

Number of selected atoms.

```text
select trace --expr "object crambin and chain A and name CA"
```

## count

Count selected members, including atoms with missing coordinates.

```text
count [--selection EXPR]
```

Python: `scene.cmd.count(*, selection=None)`

- `--selection` — Selection name or expression. Default: all.

Number of atoms.

```text
count --selection trace
```

## show

Enable a representation for a selection.

```text
show REP [--selection EXPR]
```

Python: `scene.cmd.show(rep, *, selection=None)`

- `REP` — sticks, spheres or cartoon. Cartoon applies to complete residues.
- `--selection` — Selection name or expression. Default: all.

Number of affected atoms after expanding cartoon selections to residues.

```text
show sticks --selection "object crambin"
```

## hide

Disable a representation for a selection.

```text
hide REP [--selection EXPR]
```

Python: `scene.cmd.hide(rep, *, selection=None)`

- `REP` — sticks, spheres or cartoon. Cartoon applies to complete residues.
- `--selection` — Selection name or expression. Default: all.

Number of affected atoms after expanding cartoon selections to residues.

```text
hide cartoon --selection "object crambin"
```

## color

Set colors for selected atoms.

```text
color COLOR [--selection EXPR]
```

Python: `scene.cmd.color(color, *, selection=None)`

- `COLOR` — Named color, element, chain, or r,g,b (finite components from 0 to 1).
- `--selection` — Selection name or expression. Default: all.

Number of affected atoms.

```text
color cyan --selection trace
```

## frame

Set an object's active frame.

```text
frame N --object NAME
```

Python: `scene.cmd.frame(number, *, object_name)`

- `N` — Integer frame number from 1 to the object's frame count.
- `--object` — Object named at load time.

One-based frame number.

```text
frame 1 --object crambin
```

## measure distance

Measure Cartesian distance between two atoms in the active frames.

```text
measure distance --from EXPR --to EXPR
```

Python: `scene.cmd.distance(*, start, end)`

- `--from` — First endpoint. Must match one atom with coordinates.
- `--to` — Second endpoint. Must match one atom with coordinates.

Distance in ångströms (Å).

```text
measure distance --from "resi 1 and name CA" --to "resi 2 and name CA"
```

## reinitialize

Reset the session or restore selected defaults.

```text
reinitialize [--scope NAME] [--target EXPR]
```

Python: `scene.cmd.reinitialize(scope='everything', target=None)`

- `--scope` — everything (default, clears session), settings, style, camera, colors, representations or selections.
- `--target` — Object or selection for style, colors or representations.

Reset scope.

```text
reinitialize --scope colors --target trace
```

## view fit

Frame the selected coordinates in the active frames.

```text
view fit [--selection EXPR]
```

Python: `scene.cmd.fit(*, selection=None)`

- `--selection` — Selection name or expression. Default: all.

Number of atoms with coordinates used to fit the camera.

```text
view fit --selection trace
```

## view projection

Set the camera projection.

```text
view projection MODE
```

Python: `scene.cmd.projection(mode)`

- `MODE` — perspective (default) or orthographic.

Active projection mode.

```text
view projection orthographic
```

## export png

Render the scene with wgpu to a PNG at the requested pixel size.

```text
export png PATH --width N --height N [--aa N] [--ao on|off]
```

Python: `scene.cmd.png(path, *, width, height, aa=1, ao=False)`

- `PATH` — PNG destination. In scripts, paths are relative to the script directory.
- `--width` — Image width in pixels.
- `--height` — Image height in pixels.
- `--aa` — Samples per pixel: 1 (default), 4 or 16.
- `--ao` — Screen-space ambient occlusion (default off).

Path, dimensions and actual GPU backend.

```text
export png crambin.png --width 641 --height 480
```

## export image

Render a molecular image. The filename selects the format.

```text
export image PATH [--width N] [--height N] [--width-mm W] [--height-mm H] [--dpi N] [--bg COLOR] [--quality N] [--aa N] [--ao on|off] [--shadows on|off]
```

Python: `scene.cmd.image(path, *, width=None, height=None, width_mm=None, height_mm=None, dpi=300, bg=None, quality=None, aa=1, ao=False, shadows=False)`

- `PATH` — Output filename ending in .png, .jpg, .jpeg, .tif, .tiff, .svg or .pdf.
- `--width` — Pixel width, paired with --height. Default size 2400 by 1600.
- `--height` — Pixel height.
- `--width-mm` — Physical width, paired with --height-mm instead of pixel dimensions.
- `--height-mm` — Physical height in millimetres.
- `--dpi` — Pixels per inch (default 300).
- `--bg` — white, black, #RRGGBB or transparent. JPEG defaults to white and requires opaque color.
- `--quality` — JPEG only, 1 to 100 (default 95).
- `--aa` — Samples per pixel: 1 (default), 4 or 16.
- `--ao` — Screen-space ambient occlusion (default off).
- `--shadows` — Screen-space contact shadows (default off).

Path, dimensions and rendering backend.

```text
export image figure.tiff --width-mm 180 --height-mm 120 --dpi 600 --aa 4
```
