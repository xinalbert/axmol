"""Exercise the public Python API against an installed AXMol wheel."""

import math
import os
import pydoc
import struct
import subprocess
import sys
import sysconfig
import unittest
from importlib.metadata import distribution, version
from inspect import signature
from pathlib import Path
from shutil import copyfile
from tempfile import TemporaryDirectory

import axmol

CRATES = Path(__file__).resolve().parents[2] / "crates"
RCSB = CRATES / "axmol-io/tests/fixtures/rcsb"
ENSEMBLE = CRATES / "axmol-app/tests/fixtures/measurements.pdb"


class SessionTests(unittest.TestCase):
    """Verify the installed API, session lifetime, and molecular queries."""

    def test_edit_residues_atoms_and_delete_one_object(self) -> None:
        with axmol.Session() as scene:
            scene.cmd.load(RCSB / "1crn.cif", name="protein")
            scene.cmd.load(ENSEMBLE, name="ensemble")
            scene.cmd.select("original", expr="all")
            self.assertEqual(
                scene.cmd.add_residue(
                    "protein",
                    chain="B",
                    number=7,
                    name="HOH",
                    atom_name="O",
                    element="O",
                    position=(9.0, 0.0, 0.0),
                ),
                (328, 47),
            )
            self.assertEqual(
                scene.cmd.add_atom(
                    "protein",
                    selection="chain B and resi 7",
                    name="H1",
                    element="H",
                    position=(10.0, 0.0, 0.0),
                ),
                (329, 47),
            )
            self.assertEqual(
                scene.cmd.set_atom(
                    "protein",
                    selection="name H1 and chain B",
                    name="H2",
                    position=(11.0, 0.0, 0.0),
                ),
                (329, 47),
            )
            self.assertEqual(
                scene.cmd.distance(
                    start="chain B and name O", end="name H2 and chain B"
                ),
                2.0,
            )
            self.assertEqual(
                scene.cmd.rename_residue("protein", selection="chain B", name="WAT"),
                (329, 47),
            )
            self.assertEqual(scene.cmd.count(selection="resn WAT and chain B"), 2)
            pair = "chain B and name O+H2"
            self.assertEqual(
                scene.cmd.add_bond("protein", selection=pair, order="single"),
                (329, 47),
            )
            with self.assertRaisesRegex(axmol.AXMolError, "already connects"):
                scene.cmd.add_bond("protein", selection=pair, order="single")
            with self.assertRaisesRegex(axmol.AXMolError, "expected two atoms"):
                scene.cmd.delete_bond("protein", selection="chain B and name O")
            self.assertEqual(
                scene.cmd.set_bond("protein", selection=pair, order="double"),
                (329, 47),
            )
            self.assertEqual(
                scene.cmd.delete_bond("protein", selection=pair),
                (329, 47),
            )
            with self.assertRaisesRegex(axmol.AXMolError, "no bond connects"):
                scene.cmd.delete_bond("protein", selection=pair)
            self.assertEqual(
                scene.cmd.delete_atoms("protein", selection="chain B and name H2"),
                (328, 47),
            )
            self.assertEqual(
                scene.cmd.delete_residues("protein", selection="chain B and name O"),
                (327, 46),
            )
            with self.assertRaises(axmol.AXMolError):
                scene.cmd.delete_atoms("protein", selection="all")
            self.assertEqual(scene.cmd.count(selection="original"), 331)
            scene.cmd.delete_object("ensemble")
            self.assertEqual(scene.cmd.count(selection="original"), 327)

    def test_installed_wheel_retains_bundled_notices(self) -> None:
        installed = distribution("axmol")
        notices = {
            "crates/axmol-app/src/representation/dssp/DSSP-LICENSE": "Copyright (c) 2020 NKI/AVL, Netherlands Cancer Institute",
            "licenses/InChI-LICENSE.txt": "Copyright (c) 2024 InChI Project",
        }
        recorded_files = installed.files or []
        for relative_path, copyright_notice in notices.items():
            with self.subTest(notice=relative_path):
                self.assertIn(
                    relative_path, installed.metadata.get_all("License-File", [])
                )
                matching_files = [
                    file
                    for file in recorded_files
                    if file.as_posix().endswith(f".dist-info/licenses/{relative_path}")
                ]
                self.assertEqual(len(matching_files), 1)
                self.assertIn(
                    copyright_notice,
                    Path(matching_files[0].locate()).read_text(encoding="utf-8"),
                )

    def test_pdb_and_cif_sessions_are_independent(self) -> None:
        with (
            TemporaryDirectory() as temp,
            axmol.Session() as pdb,
            axmol.Session() as cif,
        ):
            path = Path(temp) / "晶体 1crn.pdb"
            copyfile(RCSB / "1crn.pdb", path)
            pdb_report = pdb.cmd.load(path, name="crambin")
            cif_report = cif.cmd.load(str(RCSB / "1crn.cif"))
            self.assertEqual(pdb_report.name, "crambin")
            self.assertEqual(cif_report.name, "1crn")
            for report in (pdb_report, cif_report):
                self.assertEqual(
                    (report.atoms, report.frames, report.record, report.record_count),
                    (327, 1, 1, 1),
                )
            self.assertEqual(pdb.cmd.select("trace", expr="chain A and name CA"), 46)
            self.assertEqual(cif.cmd.select("trace", expr="chain A and name N"), 46)
            self.assertEqual(pdb.cmd.count(selection="trace and ca"), 46)
            self.assertEqual(cif.cmd.count(selection="trace and ca"), 0)
            self.assertEqual(pdb.cmd.color("cyan", selection="trace"), 46)
            self.assertEqual(cif.cmd.color((0.25, 0.5, 1), selection="trace"), 46)

            start = "chain A and resi 1 and name CA"
            end = "chain A and resi 2 and name CA"
            expected = math.dist((16.967, 12.784, 4.338), (13.856, 11.469, 6.066))
            self.assertAlmostEqual(pdb.cmd.distance(start=start, end=end), expected)
            self.assertAlmostEqual(cif.cmd.distance(start=start, end=end), expected)
            pdb.close()
            self.assertEqual(cif.cmd.count(), 327)

    def test_frame_switch_changes_distance_and_preserves_named_members(self) -> None:
        with axmol.Session() as scene, axmol.Session() as independent:
            report = scene.cmd.load(ENSEMBLE, name="ensemble")
            independent.cmd.load(ENSEMBLE, name="ensemble")
            self.assertEqual(report.frames, 2)
            self.assertEqual(scene.cmd.select("endpoint", expr="name C1"), 1)
            self.assertEqual(scene.cmd.distance(start="endpoint", end="name C2"), 1.0)
            self.assertEqual(scene.cmd.frame(2, object_name="ensemble"), 2)
            self.assertEqual(scene.cmd.distance(start="endpoint", end="name C2"), 2.0)
            self.assertEqual(
                independent.cmd.distance(start="name C1", end="name C2"), 1.0
            )
            self.assertEqual(scene.cmd.distance(start="endpoint", end="endpoint"), 0.0)
            with self.assertRaises(axmol.FrameError):
                scene.cmd.frame(0, object_name="ensemble")
            self.assertEqual(scene.cmd.distance(start="endpoint", end="name C2"), 2.0)
            for invalid_endpoint in ("none", "all"):
                with (
                    self.subTest(endpoint=invalid_endpoint),
                    self.assertRaises(axmol.MeasurementError),
                ):
                    scene.cmd.distance(start=invalid_endpoint, end="endpoint")
            with self.assertRaises(axmol.SelectionError):
                scene.cmd.distance(start="name CA | |", end="endpoint")

    def test_load_diagnostics_and_command_errors(self) -> None:
        path = CRATES / "axmol-app/assets/1tii.pdb"
        with TemporaryDirectory() as temp, axmol.Session() as scene:
            report = scene.cmd.load(path, name="original")
            self.assertEqual(report.atoms, 5684)
            self.assertTrue(report.diagnostics)
            self.assertTrue(
                any(
                    diagnostic.line > 0 and "duplicate CONECT" in diagnostic.message
                    for diagnostic in report.diagnostics
                )
            )
            scene.cmd.select("groups", expr="all")
            missing = Path(temp) / "缺少 文件.pdb"
            with self.assertRaises(axmol.LoadError) as error:
                scene.cmd.load(missing, name="original", replace=True)
            self.assertIn(str(missing), str(error.exception))
            self.assertEqual(scene.cmd.count(selection="groups"), 5684)
            with self.assertRaises(axmol.ColorError):
                scene.cmd.color((0, float("nan"), 1))
            with self.assertRaises(axmol.SelectionError):
                scene.cmd.color("cyan", selection="name C1 or")
            scene.cmd.load(ENSEMBLE, name="original", replace=True)
            self.assertEqual(scene.cmd.count(), 4)
            with self.assertRaises(axmol.SelectionError):
                scene.cmd.count(selection="groups")

    def test_closed_commands_and_installed_help(self) -> None:
        self.assertEqual(axmol.__version__, version("axmol"))
        self.assertTrue(Path(axmol.__file__).with_name("py.typed").is_file())
        with axmol.Session() as scene:
            commands = scene.cmd
            self.assertIs(commands, scene.cmd)
            self.assertEqual(str(signature(commands.distance)), "(*, start, end)")
            self.assertIn("in Å", pydoc.render_doc(commands.distance))
        scene.close()
        with self.assertRaises(axmol.SessionClosedError):
            commands.count()
        with self.assertRaisesRegex(RuntimeError, "caller failure"), axmol.Session():
            raise RuntimeError("caller failure")

    def test_installed_script_entry_points_match_session_commands(self) -> None:
        with TemporaryDirectory() as temp, axmol.Session() as scene:
            directory = Path(temp)
            source = directory / "晶体 sample.pdb"
            copyfile(RCSB / "1crn.pdb", source)
            script = directory / "crambin.axm"
            commands = (
                'load "晶体 sample.pdb" --name "crambin sample"\n'
                "select trace --expr 'object \"crambin sample\" and chain A and ca'\n"
                "count --selection trace\n"
                "hide cartoon\n"
                "hide sticks\n"
                "show spheres --selection trace\n"
                "color cyan --selection trace\n"
                'measure distance --from "trace and resi 1" --to "trace and resi 2"\n'
            )
            script.write_text(commands, encoding="utf-8")

            scene.cmd.load(source, name="crambin sample")
            scene.cmd.select("trace", expr='object "crambin sample" and chain A and ca')
            count = scene.cmd.count(selection="trace")
            scene.cmd.hide("cartoon")
            scene.cmd.hide("sticks")
            self.assertEqual(scene.cmd.show("spheres", selection="trace"), count)
            self.assertEqual(scene.cmd.color("cyan", selection="trace"), count)
            distance = scene.cmd.distance(
                start="trace and resi 1", end="trace and resi 2"
            )

            module = [sys.executable, "-I", "-m", "axmol"]
            cli_name = "axmol.exe" if sys.platform == "win32" else "axmol"
            console = [str(Path(sysconfig.get_path("scripts")) / cli_name)]
            output = []
            for entry in (module, console):
                result = subprocess.run(
                    [*entry, "run", str(script)],
                    cwd=directory.parent,
                    capture_output=True,
                    text=True,
                    encoding="utf-8",
                    check=True,
                )
                self.assertIn(str(count), result.stdout.splitlines())
                self.assertIn(f"{distance:.6f} Å", result.stdout.splitlines())
                output.append(result.stdout)
            self.assertEqual(output[0], output[1])

            script.write_text(commands + "show\ncount\n", encoding="utf-8")
            result = subprocess.run(
                [*module, "run", str(script)],
                cwd=directory.parent,
                capture_output=True,
                text=True,
                encoding="utf-8",
                check=False,
            )
            self.assertEqual(result.returncode, 2)
            self.assertIn(f"{script}:9:", result.stderr)
            self.assertEqual(result.stdout, output[0])

    def test_fit_and_png_errors(self) -> None:
        with TemporaryDirectory() as temp, axmol.Session() as scene:
            path = Path(temp) / "empty.png"
            with self.assertRaisesRegex(axmol.ViewError, "no plottable coordinates"):
                scene.cmd.fit()
            with self.assertRaisesRegex(axmol.ExportError, "positive pixel count"):
                scene.cmd.png(path, width=-1, height=25)
            with self.assertRaisesRegex(axmol.ExportError, "no plottable coordinates"):
                scene.cmd.png(path, width=33, height=25)
            self.assertFalse(path.exists())

    @unittest.skipUnless(
        os.environ.get("AXMOL_TEST_GPU") == "1", "requires a windowless GPU adapter"
    )
    def test_export_png_from_installed_wheel(self) -> None:
        with TemporaryDirectory() as temp, axmol.Session() as scene:
            scene.cmd.load(RCSB / "1crn.pdb")
            scene.cmd.color("cyan", selection="chain A")
            self.assertEqual(scene.cmd.projection("orthographic"), "orthographic")
            self.assertEqual(scene.cmd.fit(selection="chain A and ca"), 46)
            path = Path(temp) / "晶体 1crn.png"
            report = scene.cmd.png(path, width=641, height=480)
            self.assertEqual(
                (report.path, report.width, report.height), (path, 641, 480)
            )
            self.assertTrue(report.backend)
            png = path.read_bytes()
            self.assertEqual(png[:8], b"\x89PNG\r\n\x1a\n")
            self.assertEqual(struct.unpack(">II", png[16:24]), (641, 480))
            scene.cmd.png(path, width=641, height=480)
            self.assertEqual(path.read_bytes(), png)
            with self.assertRaises(axmol.ExportError):
                scene.cmd.png(path / "invalid.png", width=41, height=40)
            self.assertEqual(path.read_bytes(), png)


if __name__ == "__main__":
    unittest.main()
