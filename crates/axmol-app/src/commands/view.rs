use std::path::{Path, PathBuf};

use crate::{DistanceMode, Document, elements, scene::FitPoint};

use super::{CommandError, SelectionQuery, Session};

/// Location, dimensions and graphics backend of a completed PNG export.
#[derive(Debug)]
pub struct PngReport {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub backend: &'static str,
}

/// Resolves the active-frame coordinates used by the view fit command.
///
/// # Errors
/// Reports invalid selections or selections without coordinates in viewport range.
pub fn selection_fit_points(
    document: &Document,
    selection: Option<&str>,
) -> Result<Vec<FitPoint>, CommandError> {
    let expression = selection.unwrap_or("all");
    let selection = SelectionQuery(expression).evaluate(document, DistanceMode::Cartesian)?;
    let mut points = Vec::new();
    for positioned in document.positions(&selection)? {
        let object = document.object(document.instance(positioned.instance)?.object)?;
        let atomic_number = object
            .topology()
            .atom(positioned.atom)
            .and_then(|atom| atom.element().atomic_number())
            .unwrap_or(0);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "viewport coordinates use f32"
        )]
        let position = positioned.position.map(|component| component as f32);
        if position.iter().all(|coordinate| coordinate.is_finite()) {
            points.push(FitPoint {
                position,
                radius: elements::vdw_radius(atomic_number),
            });
        }
    }
    if points.is_empty() {
        return Err(CommandError::Fit(format!(
            "selection {expression:?} has no plottable coordinates in the active frame"
        )));
    }
    Ok(points)
}

impl Session {
    pub(super) fn png(
        &mut self,
        path: &Path,
        figure: super::Figure,
    ) -> Result<PngReport, CommandError> {
        let size = figure.size;
        self.render_png(path, figure)
            .map(|backend| PngReport {
                path: path.to_owned(),
                width: size[0],
                height: size[1],
                backend,
            })
            .map_err(|message| CommandError::Png {
                path: path.to_owned(),
                message,
            })
    }

    #[cfg(not(feature = "offscreen"))]
    #[expect(clippy::unused_self, reason = "matches the GPU-enabled implementation")]
    fn render_png(&mut self, _: &Path, _: super::Figure) -> Result<&'static str, String> {
        Err("this AXMol build requires the offscreen feature for PNG export".into())
    }

    #[cfg(feature = "offscreen")]
    #[expect(
        clippy::cast_precision_loss,
        reason = "size is validated before camera projection"
    )]
    fn render_png(&mut self, path: &Path, figure: super::Figure) -> Result<&'static str, String> {
        use crate::{
            gpu::offscreen::{self, Image, Offscreen},
            render_data::{Geometry, RenderObject},
            representation::{Backbone, dssp},
            scene::{Molecule, Representation, Style, fit_points},
        };

        let size = figure.size;
        offscreen::validate_size(size)?;
        let default_points;
        let points = if let Some(points) = &self.fit {
            points
        } else {
            default_points =
                selection_fit_points(&self.document, None).map_err(|error| error.to_string())?;
            &default_points
        };
        let camera = fit_points(
            &self.camera,
            points.iter().copied(),
            size[0] as f32 / size[1] as f32,
        )
        .ok_or("selection exceeds the camera coordinate range")?;
        let style = Style {
            water_dots: true,
            ..Style::default()
        };
        let mut objects = Vec::new();
        for object in self.document.objects() {
            let source = self
                .sources
                .get(&object.key())
                .ok_or("missing render state for object")?;
            let mut molecule = Molecule::from_record_frame(
                &source.structure,
                source.frame_index,
                object.frame(),
                object.name(),
            )
            .map_err(|error| error.to_string())?;
            molecule.color.clone_from(&source.colors);
            for representation in super::ScriptRepresentation::ALL {
                molecule.representation_masks[representation.render_kind() as usize] =
                    Some(source.representations[representation as usize].clone());
            }
            let backbone = if molecule.has_representation(&style, Representation::Cartoon) {
                let annotation = source
                    .structure
                    .secondary_structure()
                    .is_empty()
                    .then(|| {
                        dssp::calculate(
                            object.topology(),
                            object.frame(),
                            source.structure.chain_terminations(source.frame_index),
                            &std::sync::atomic::AtomicBool::new(false),
                        )
                    })
                    .transpose()?;
                Some(Backbone::build_frame(
                    &source.structure,
                    source.frame_index,
                    object.frame(),
                    &molecule,
                    annotation.as_ref(),
                )?)
            } else {
                None
            };
            objects.push((object.key().get(), molecule, backbone));
        }
        let geometry = Geometry(
            objects
                .iter()
                .map(|(node, molecule, backbone)| RenderObject {
                    node: *node,
                    molecule,
                    style: &style,
                    backbone: backbone.as_ref(),
                }),
        );
        if self.offscreen.is_none() {
            self.offscreen = Some(Offscreen::new()?);
        }
        self.offscreen
            .as_mut()
            .ok_or("offscreen device is unavailable")?
            .write_figure(
                path,
                figure,
                &[],
                Image {
                    geometry,
                    surface_layers: &[],
                    camera: &camera,
                    style: &style,
                    size,
                    center: [0.0; 3],
                    volume: None,
                },
            )
    }
}
