use axmol_io::{ExportFrames, export_sdf_records, export_structure_frames};

use crate::AxmolApp;

pub(crate) const EXPORT_STRUCTURE_USAGE: &str =
    "export_structure [--selected] [--frame N | --all-frames] <path>";
pub(crate) const EXPORT_RECORDS_USAGE: &str = "export_structure --all-records <file.sdf[.gz]>";

impl AxmolApp {
    pub(crate) fn export_structure(&self, args: &str) -> Result<String, String> {
        let (file, (record, active_frame)) = self
            .loaded
            .as_ref()
            .and_then(|file| Some((file, file.active?)))
            .ok_or("load a molecule first")?;
        let structure = &file.result.structures()[record];
        let mut path = args;
        let mut selected = false;
        let mut frame = None;
        let mut all_records = false;
        loop {
            let end = path.find(char::is_whitespace).unwrap_or(path.len());
            let (option, rest) = path.split_at(end);
            let rest = rest.trim_start();
            match option {
                "--selected" if !selected => selected = true,
                "--frame" if frame.is_none() => {
                    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                    let (value, rest) = rest.split_at(end);
                    frame = Some(ExportFrames::One(
                        value
                            .parse::<usize>()
                            .ok()
                            .and_then(|value| value.checked_sub(1))
                            .ok_or("--frame requires a positive, one-based frame number")?,
                    ));
                    path = rest.trim_start();
                    continue;
                }
                "--all-frames" if frame.is_none() => frame = Some(ExportFrames::All),
                "--all-records" if !all_records => all_records = true,
                "--frame" | "--all-frames" => {
                    return Err("use --frame N or --all-frames once".into());
                }
                "--" => {
                    path = rest;
                    break;
                }
                other if other.starts_with("--") => {
                    return Err(format!("unexpected export option {other}"));
                }
                _ => break,
            }
            path = rest;
        }
        if let Some(quoted) = path.strip_prefix('"') {
            path = quoted
                .strip_suffix('"')
                .ok_or("close the quoted output path")?;
        }
        if path.is_empty() {
            let usage = if all_records {
                EXPORT_RECORDS_USAGE
            } else {
                EXPORT_STRUCTURE_USAGE
            };
            return Err(format!("usage: {usage}"));
        }
        if all_records {
            if selected || frame.is_some() {
                return Err(
                    "--all-records cannot be combined with --selected, --frame or --all-frames"
                        .into(),
                );
            }
            let count = export_sdf_records(file.result.structures(), path)
                .map_err(|error| error.to_string())?;
            return Ok(format!("exported {count} records to {path}"));
        }
        let selection = if selected {
            Some(
                self.mol
                    .as_ref()
                    .ok_or("load a molecule first")?
                    .selected
                    .as_slice(),
            )
        } else {
            None
        };
        let frame = frame.unwrap_or(ExportFrames::One(active_frame));
        let count = export_structure_frames(structure, frame, selection, path)
            .map_err(|error| error.to_string())?;
        Ok(match frame {
            ExportFrames::One(frame) => {
                format!("exported {count} atoms from frame {} to {path}", frame + 1)
            }
            ExportFrames::All => format!(
                "exported {count} atoms per frame across {} frames to {path}",
                structure.frame_count()
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::AxmolApp;
    use axmol_io::{ImportFormat, import_file};

    #[test]
    fn console_exports_active_record_to_mol_and_all_records_to_sdf() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(
            include_str!("../../../../../axmol-io/tests/fixtures/ligands/records.sdf"),
            ImportFormat::Sdf,
            "MDL records",
        );
        app.run_command("record 2");
        let directory = tempfile::tempdir().unwrap();
        let current = directory.path().join("active molecule.mol");
        let all = directory.path().join("all molecules.sdf.gz");
        app.run_command(&format!("export_structure \"{}\"", current.display()));
        app.run_command(&format!(
            "export_structure --all-records \"{}\"",
            all.display()
        ));
        assert!(app.log.last().unwrap().contains("exported 3 records"));
        assert_eq!(app.loaded.as_ref().unwrap().active, Some((1, 0)));
        let current = import_file(current).unwrap();
        assert_eq!(current.structures().len(), 1);
        assert_eq!(
            current.structures()[0].record().unwrap().name,
            "Explicit zero bonds"
        );
        assert!(
            app.export_structure(&format!("--selected --all-records \"{}\"", all.display()))
                .unwrap_err()
                .contains("--all-records cannot be combined")
        );
        let all = import_file(all).unwrap();
        assert_eq!(
            all.structures()
                .iter()
                .map(|record| record.record().unwrap().name.as_str())
                .collect::<Vec<_>>(),
            ["V2000 fields", "Explicit zero bonds", "V3000 fields"]
        );
    }

    #[test]
    fn console_exports_current_or_specified_frame_and_selected_atoms() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(
            concat!(
                "MODEL        1\n",
                "ATOM      1  N   ALA A   1      11.125   2.000   3.000                       N\n",
                "ATOM      2  CA  ALA A   1      12.125   2.000   3.000                       C\n",
                "ENDMDL\n",
                "MODEL        2\n",
                "ATOM      2  CA  ALA A   1      22.125   2.000   3.000                       C\n",
                "ATOM      1  N   ALA A   1      21.125   2.000   3.000                       N\n",
                "ENDMDL\n",
                "MODEL        3\n",
                "ATOM      8  O   GLY B   1      32.125   2.000   3.000                       O\n",
                "ENDMDL\n",
            ),
            ImportFormat::Pdb,
            "three models",
        );
        let directory = tempfile::tempdir().unwrap();
        let current = directory.path().join("current frame.pdb");
        let selected = directory.path().join("selected frame.pdb.gz");
        let all = directory.path().join("selected frames.mmcif.gz");
        app.run_command("frame 2");
        app.run_command(&format!("export_structure \"{}\"", current.display()));
        app.run_command("select name CA");
        app.run_command(&format!(
            "export_structure --frame 1 --selected \"{}\"",
            selected.display()
        ));
        app.run_command(&format!(
            "export_structure --selected --all-frames \"{}\"",
            all.display()
        ));
        assert!(
            app.log
                .last()
                .unwrap()
                .contains("per frame across 2 frames")
        );
        assert!(
            app.export_structure(&format!("--all-frames --frame 1 \"{}\"", all.display()))
                .unwrap_err()
                .contains("use --frame N or --all-frames once")
        );
        assert_eq!(app.loaded.as_ref().unwrap().active, Some((0, 1)));
        let current = import_file(current).unwrap();
        let selected = import_file(selected).unwrap();
        let all = import_file(all).unwrap();
        assert_eq!(all.structures().len(), 1);
        let all = &all.structures()[0];
        assert_eq!(all.topology().atoms().len(), 1);
        assert_eq!(all.topology().atoms()[0].name(), "CA");
        assert_eq!(all.frames().len(), 2);
        assert_eq!(
            all.frames()[1]
                .present_positions()
                .next()
                .unwrap()
                .1
                .map(f64::to_bits),
            [22.125_f64, 2.0, 3.0].map(f64::to_bits)
        );
        let current = &current.structures()[0];
        let selected = &selected.structures()[0];
        assert_eq!(current.topology().atoms().len(), 2);
        assert_eq!(selected.topology().atoms().len(), 1);
        assert_eq!(selected.topology().atoms()[0].name(), "CA");
        assert_eq!(
            current.frames()[0]
                .present_positions()
                .next()
                .unwrap()
                .1
                .map(f64::to_bits),
            [21.125_f64, 2.0, 3.0].map(f64::to_bits)
        );
        assert_eq!(
            selected.frames()[0]
                .present_positions()
                .next()
                .unwrap()
                .1
                .map(f64::to_bits),
            [12.125_f64, 2.0, 3.0].map(f64::to_bits)
        );
    }
}
