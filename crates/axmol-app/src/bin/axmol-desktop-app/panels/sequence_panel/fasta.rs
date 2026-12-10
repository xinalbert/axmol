use std::sync::Arc;

use axmol_io::{FASTA_RECORD_LIMIT, FastaRecord, TEXT_BYTE_LIMIT};
use egui::{RichText, TextStyle, Ui};

use crate::import_jobs::Mode;

use super::SequenceCommand;

#[derive(Default)]
pub(super) struct FastaPanel {
    records: Vec<(Arc<str>, FastaRecord)>,
    index: usize,
    bytes: usize,
    reset_scroll: bool,
}

impl FastaPanel {
    pub(super) fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    pub(super) fn load(
        &mut self,
        records: Vec<FastaRecord>,
        name: &str,
        mode: Mode,
    ) -> Result<(), String> {
        let bytes: usize = records
            .iter()
            .map(|record| record.header().len() + record.sequence().len())
            .sum();
        let (prior_bytes, prior_count) = match mode {
            Mode::Open => (0, 0),
            Mode::Append => (self.bytes, self.records.len()),
        };
        if prior_bytes + bytes > TEXT_BYTE_LIMIT || prior_count + records.len() > FASTA_RECORD_LIMIT
        {
            return Err(
                "FASTA collection is full. Open a file to replace the current records".into(),
            );
        }
        if mode == Mode::Open {
            self.records.clear();
        }
        self.index = prior_count;
        let source = Arc::<str>::from(name);
        self.records
            .extend(records.into_iter().map(|record| (source.clone(), record)));
        self.bytes = prior_bytes + bytes;
        self.reset_scroll = true;
        Ok(())
    }

    pub(super) fn select(&mut self, record: usize) -> Result<(), String> {
        if !(1..=self.records.len()).contains(&record) {
            return Err(format!(
                "FASTA record number must be between 1 and {}",
                self.records.len()
            ));
        }
        self.reset_scroll |= self.index != record - 1;
        self.index = record - 1;
        Ok(())
    }

    pub(super) fn draw(
        &mut self,
        ui: &mut Ui,
        has_structure: bool,
    ) -> Option<(SequenceCommand<'static>, Option<egui::Response>)> {
        let (source, record) = self.records.get(self.index)?;
        let total = self.records.len();
        let position = self.index + 1;
        let count = record.sequence().len();
        let action = ui
            .horizontal(|ui| {
                if has_structure && ui.button("Structure").clicked() {
                    return Some((SequenceCommand::Structure, None));
                }
                let mut selected = position;
                let control = (total > 1).then(|| {
                    ui.add(
                        egui::DragValue::new(&mut selected)
                            .range(1..=total)
                            .suffix(format!(" / {total}"))
                            .update_while_editing(false),
                    )
                    .on_hover_text("FASTA record number")
                });
                ui.label(format!("{count} symbols"));
                let header = record.header();
                let display = header.char_indices().nth(200).map_or_else(
                    || header.to_owned(),
                    |(end, _)| format!("{}…", &header[..end]),
                );
                ui.add(egui::Label::new(display).truncate())
                    .on_hover_ui(|ui| {
                        ui.label(source.as_ref());
                        if let Some((end, _)) = header.char_indices().nth(1000) {
                            ui.label(format!("{}…", &header[..end]));
                        } else {
                            ui.label(header);
                        }
                    });
                (selected != position).then_some((SequenceCommand::FastaRecord(selected), control))
            })
            .inner;
        let sequence = record.sequence();
        let digits = count.ilog10() as usize + 1;
        let font = TextStyle::Monospace.resolve(ui.style());
        let symbol_width = ui.fonts_mut(|fonts| fonts.glyph_width(&font, 'A')).max(1.0);
        let available = ui.available_width() - ui.spacing().scroll.allocated_width();
        let columns = symbols_per_row(available, symbol_width, digits);
        let row_height = ui.text_style_height(&TextStyle::Monospace);
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("fasta_records")
            .auto_shrink([false, false]);
        if std::mem::take(&mut self.reset_scroll) {
            scroll = scroll.vertical_scroll_offset(0.0);
        }
        scroll.show_rows(ui, row_height, count.div_ceil(columns), |ui, rows| {
            for row in rows {
                let start = row * columns;
                let end = (start + columns).min(count);
                let position = start + 1;
                // FASTA sequence symbols are validated ASCII in axmol-io.
                let symbols = &sequence[start..end];
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{position:>digits$}  {symbols}")).monospace(),
                    )
                    .truncate(),
                );
            }
        });
        action
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn symbols_per_row(width: f32, symbol_width: f32, digits: usize) -> usize {
    let columns = (width / symbol_width).floor() as usize;
    columns.saturating_sub(digits + 2).clamp(1, 160)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AxmolApp;

    #[test]
    fn desktop_fasta_uses_file_commands_without_changing_the_molecular_scene() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first sequence.fa");
        let second = dir.path().join("second.fasta");
        let broken = dir.path().join("malformed.fa");
        std::fs::write(&first, ">first\naCG-x\n>another\nMK*\n").unwrap();
        std::fs::write(&second, ">appended\nGGA\n").unwrap();
        std::fs::write(&broken, ">empty\n").unwrap();
        let mut app = AxmolApp::new(None, Vec::new(), None, Arc::default());
        app.run_command("sequence select 1");
        let selected = app.mol.as_ref().unwrap().selected.clone();
        let loaded = app.loaded.as_ref().unwrap().identity();

        for (verb, path) in [("open", &first), ("append", &second), ("open", &broken)] {
            app.run_command(&format!("{verb} {}", path.display()));
            app.wait_for_imports();
        }
        let panel = &app.sequence_panel;
        assert!(panel.showing_fasta(true));
        assert_eq!(panel.fasta.index, 2);
        assert_eq!(panel.fasta.records.len(), 3);
        assert_eq!(panel.fasta.records[2].1.header(), "appended");
        assert!(app.log.last().unwrap().contains("record has no sequence"));
        assert_eq!(app.loaded.as_ref().unwrap().identity(), loaded);

        app.run_command("sequence record 0");
        assert_eq!(app.sequence_panel.fasta.index, 2);
        app.run_command("sequence record 1");
        assert_eq!(app.sequence_panel.fasta.index, 0);
        app.run_command("sequence select 2");
        assert_eq!(app.mol.as_ref().unwrap().selected, selected);
        app.run_command("sequence structure");
        assert!(!app.sequence_panel.showing_fasta(true));
        app.run_command("sequence select 2");
        assert_ne!(app.mol.as_ref().unwrap().selected, selected);

        app.run_command("sequence fasta");
        app.run_command("sequence clear");
        assert!(app.sequence_panel.fasta.is_empty());
        assert_eq!(app.loaded.as_ref().unwrap().identity(), loaded);
    }
}
