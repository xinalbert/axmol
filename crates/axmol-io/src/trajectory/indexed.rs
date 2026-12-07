use std::collections::VecDeque;
use std::fs::Metadata;
use std::io::{BufReader, Seek, SeekFrom};
use std::sync::Mutex;
use std::time::SystemTime;

use super::{
    Arc, CoordinateFrame, DECODED_BYTE_LIMIT, DecodeError, File, ImportResult, MdcrdBox, Path,
    Topology, TrajectoryFormat, TrajectoryImportError, TrajectorySource, decoded_frame_bytes,
    invalid, io, trajectory_reference_cell, trajectory_topology,
};
use super::{dcd, mdcrd, netcdf};
use crate::{trr, xtc};

const FRAME_LIMIT: usize = 1_000_000;
const CACHE_FRAME_LIMIT: usize = 64;

#[cfg(test)]
mod tests;

#[derive(Debug, PartialEq, Eq)]
struct FileStamp {
    length: u64,
    modified: SystemTime,
}

impl FileStamp {
    fn from_metadata(metadata: &Metadata, format: TrajectoryFormat) -> io::Result<Self> {
        if !metadata.is_file() {
            return Err(invalid(format!("indexed {format} requires a regular file")));
        }
        Ok(Self {
            length: metadata.len(),
            modified: metadata.modified()?,
        })
    }

    fn check(&self, file: &File, format: TrajectoryFormat) -> io::Result<()> {
        if *self != Self::from_metadata(&file.metadata()?, format)? {
            return Err(invalid(format!(
                "{format} changed since indexing; attach the file again"
            )));
        }
        Ok(())
    }
}

#[derive(Debug)]
pub(crate) struct IndexedTrajectory {
    offsets: FrameOffsets,
    format: TrajectoryFormat,
    decoder: Decoder,
    topology: (axmol_core::TopologyId, axmol_core::TopologyRevision),
    stamp: FileStamp,
    cache_capacity: usize,
    file: Mutex<IndexedFile>,
}

#[derive(Debug)]
enum FrameOffsets {
    Scanned(Vec<(u64, usize)>),
    Records(netcdf::Records),
}

impl FrameOffsets {
    fn len(&self) -> usize {
        match self {
            Self::Scanned(offsets) => offsets.len(),
            Self::Records(records) => records.len,
        }
    }

    fn get(&self, index: usize) -> Option<(u64, usize)> {
        match self {
            Self::Scanned(offsets) => offsets.get(index).copied(),
            Self::Records(records) => (index < records.len)
                .then(|| (records.first + records.stride * index as u64, index + 1)),
        }
    }
}

#[derive(Debug)]
enum Decoder {
    Xtc,
    Trr,
    Dcd(dcd::Header),
    AmberNetcdf(netcdf::Header),
    AmberAscii(mdcrd::Layout),
}

type PreparedIndex = (Decoder, FrameOffsets, Vec<i32>, Vec<String>);

impl Decoder {
    fn index(
        reader: &mut BufReader<File>,
        atoms: usize,
        file_len: u64,
        format: TrajectoryFormat,
        settings: &IndexSettings<'_>,
    ) -> Result<PreparedIndex, DecodeError> {
        let decoder = match format {
            TrajectoryFormat::Xtc => Self::Xtc,
            TrajectoryFormat::Trr => Self::Trr,
            TrajectoryFormat::Dcd => Self::Dcd(
                dcd::Header::read(reader, atoms, file_len).map_err(|error| (None, error))?,
            ),
            TrajectoryFormat::AmberAscii => {
                let index = mdcrd::Layout::index(
                    reader,
                    atoms,
                    settings.mdcrd_box,
                    settings.reference_angles,
                    FRAME_LIMIT,
                    settings.cancelled,
                )?;
                return Ok((
                    Self::AmberAscii(index.layout),
                    FrameOffsets::Scanned(index.offsets),
                    Vec::new(),
                    index.notes,
                ));
            }
            TrajectoryFormat::AmberNetcdf => Self::AmberNetcdf(
                netcdf::Header::read(reader, atoms, file_len, FRAME_LIMIT)
                    .map_err(|error| (None, error))?,
            ),
        };
        let (offsets, steps, notes) = if let Self::AmberNetcdf(header) = &decoder {
            (
                FrameOffsets::Records(header.records),
                Vec::new(),
                header.notes.clone(),
            )
        } else {
            let scanned = scan_frames(
                reader,
                &decoder,
                file_len,
                format,
                atoms,
                settings.cancelled,
            )?;
            (
                FrameOffsets::Scanned(scanned.offsets),
                scanned.steps,
                scanned.notes,
            )
        };
        Ok((decoder, offsets, steps, notes))
    }

    fn needs_seed(&self) -> bool {
        matches!(self, Self::Dcd(header) if header.needs_seed())
    }
}

#[derive(Debug)]
struct IndexedFile {
    reader: BufReader<File>,
    frames: VecDeque<(usize, Arc<CoordinateFrame>)>,
    fixed_atom_seed: Option<Arc<CoordinateFrame>>,
}

struct ScannedFrames {
    offsets: Vec<(u64, usize)>,
    steps: Vec<i32>,
    notes: Vec<String>,
}

fn scan_frames(
    reader: &mut BufReader<File>,
    decoder: &Decoder,
    file_len: u64,
    format: TrajectoryFormat,
    atoms: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<ScannedFrames, DecodeError> {
    let mut offsets = Vec::new();
    let mut steps = Vec::new();
    let mut offset = reader.stream_position().map_err(|error| (None, error))?;
    let mut number = 0;
    let mut skipped = 0;
    let mut omitted = [false; 4];
    while offset < file_len {
        check_cancelled(cancelled).map_err(|error| (None, error))?;
        number += 1;
        let at_frame = |error| (Some(number), error);
        if number > FRAME_LIMIT {
            return Err(at_frame(invalid(format!(
                "{format} index exceeds {FRAME_LIMIT} frames"
            ))));
        }
        let layout = match decoder {
            Decoder::Xtc => xtc::scan_frame(reader, atoms),
            Decoder::Trr => trr::scan_frame(reader, atoms),
            Decoder::Dcd(header) => header.scan_frame(reader, atoms, number - 1, file_len - offset),
            Decoder::AmberNetcdf(_) | Decoder::AmberAscii(_) => Err(io::Error::other(
                "AMBER trajectories use a separate indexer",
            )),
        }
        .map_err(at_frame)?;
        let next = offset
            .checked_add(layout.scanned_bytes)
            .and_then(|end| end.checked_add(layout.payload_bytes))
            .filter(|&end| end <= file_len)
            .ok_or_else(|| at_frame(invalid(format!("truncated {format} frame payload"))))?;
        let skip = i64::try_from(layout.payload_bytes)
            .map_err(|error| at_frame(io::Error::other(error)))?;
        if skip != 0 {
            reader.seek_relative(skip).map_err(at_frame)?;
        }
        if layout.coordinates {
            offsets
                .try_reserve(1)
                .map_err(|error| at_frame(io::Error::other(error)))?;
            steps
                .try_reserve(1)
                .map_err(|error| at_frame(io::Error::other(error)))?;
            offsets.push((offset, number));
            steps.push(layout.step);
        } else {
            skipped += 1;
        }
        for (seen, present) in omitted.iter_mut().zip(layout.omitted) {
            *seen |= present;
        }
        offset = next;
    }
    if offsets.is_empty() {
        let detail = if skipped == 0 {
            "no frames"
        } else {
            "no coordinate frames"
        };
        return Err((None, invalid(format!("{format} contains {detail}"))));
    }
    let mut notes = Vec::new();
    if skipped != 0 {
        notes.push(format!(
            "{format} skipped {skipped} frame(s) without coordinates"
        ));
    }
    let fields: Vec<_> = ["virial", "pressure", "velocities", "forces"]
        .into_iter()
        .zip(omitted)
        .filter_map(|(field, seen)| seen.then_some(field))
        .collect();
    if !fields.is_empty() {
        notes.push(format!("{format} omitted {}", fields.join(", ")));
    }
    Ok(ScannedFrames {
        offsets,
        steps,
        notes,
    })
}

struct IndexSettings<'a> {
    mdcrd_box: MdcrdBox,
    reference_angles: Option<[f64; 3]>,
    cancelled: &'a dyn Fn() -> bool,
}

pub(super) fn check_cancelled(cancelled: &dyn Fn() -> bool) -> io::Result<()> {
    if cancelled() {
        Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "trajectory indexing cancelled",
        ))
    } else {
        Ok(())
    }
}

impl IndexedTrajectory {
    #[cfg(test)]
    pub(super) fn build(
        file: File,
        topology: &Topology,
        cache_bytes: usize,
        format: TrajectoryFormat,
        mdcrd_box: MdcrdBox,
        reference_angles: Option<[f64; 3]>,
    ) -> Result<(Self, Vec<i32>, Vec<String>), DecodeError> {
        Self::build_cancellable(
            file,
            topology,
            cache_bytes,
            format,
            &IndexSettings {
                mdcrd_box,
                reference_angles,
                cancelled: &|| false,
            },
        )
    }

    fn build_cancellable(
        file: File,
        topology: &Topology,
        cache_bytes: usize,
        format: TrajectoryFormat,
        settings: &IndexSettings<'_>,
    ) -> Result<(Self, Vec<i32>, Vec<String>), DecodeError> {
        check_cancelled(settings.cancelled).map_err(|error| (None, error))?;
        let atoms = topology.atom_count();
        let bytes = decoded_frame_bytes(atoms)
            .ok_or_else(|| (None, invalid("decoded frame size overflow")))?;
        let cache_capacity = (cache_bytes / bytes).min(CACHE_FRAME_LIMIT);
        if cache_capacity == 0 {
            return Err((
                None,
                invalid(format!(
                    "one decoded {format} frame exceeds {cache_bytes} bytes"
                )),
            ));
        }
        let stamp =
            FileStamp::from_metadata(&file.metadata().map_err(|error| (None, error))?, format)
                .map_err(|error| (None, error))?;
        let mut reader = BufReader::new(file);
        let (decoder, offsets, steps, mut notes) =
            Decoder::index(&mut reader, atoms, stamp.length, format, settings)?;
        check_cancelled(settings.cancelled).map_err(|error| (None, error))?;
        stamp
            .check(reader.get_ref(), format)
            .map_err(|error| (None, error))?;
        let mut cache_capacity = cache_capacity;
        if let Decoder::Dcd(header) = &decoder {
            header.notes(offsets.len(), &mut notes);
            if header.needs_seed() {
                cache_capacity -= 1;
                if cache_capacity == 0 && offsets.len() > 1 {
                    return Err((
                        None,
                        invalid(format!(
                            "DCD fixed atom seed and one decoded frame exceed {cache_bytes} bytes"
                        )),
                    ));
                }
            }
        }
        let file = Mutex::new(IndexedFile {
            reader,
            frames: VecDeque::new(),
            fixed_atom_seed: None,
        });
        Ok((
            Self {
                offsets,
                format,
                decoder,
                topology: (topology.identity(), topology.revision()),
                stamp,
                cache_capacity,
                file,
            },
            steps,
            notes,
        ))
    }

    pub(super) fn frame_count(&self) -> usize {
        self.offsets.len()
    }

    pub(super) fn source_frame(&self, index: usize) -> Option<usize> {
        self.offsets.get(index).map(|(_, number)| number)
    }

    pub(super) fn load(
        &self,
        index: usize,
        topology: &Topology,
    ) -> io::Result<Arc<CoordinateFrame>> {
        if self.topology != (topology.identity(), topology.revision()) {
            return Err(invalid(format!(
                "topology differs from the {} attachment",
                self.format
            )));
        }
        let (offset, _) = self
            .offsets
            .get(index)
            .ok_or_else(|| invalid(format!("frame must be 1–{}", self.offsets.len())))?;
        let mut file = self
            .file
            .lock()
            .map_err(|_| io::Error::other(format!("{} reader lock poisoned", self.format)))?;
        self.stamp.check(file.reader.get_ref(), self.format)?;
        if index == 0
            && let Some(seed) = &file.fixed_atom_seed
        {
            return Ok(Arc::clone(seed));
        }
        if let Some(slot) = file.frames.iter().position(|(cached, _)| *cached == index) {
            let entry = file
                .frames
                .remove(slot)
                .ok_or_else(|| io::Error::other(format!("{} cache entry missing", self.format)))?;
            let frame = Arc::clone(&entry.1);
            file.frames.push_back(entry);
            return Ok(frame);
        }
        if file.frames.len() == self.cache_capacity {
            file.frames.pop_front();
        }
        // Discard read-ahead before checking and decoding a newly requested frame.
        file.reader.seek(SeekFrom::Start(offset))?;
        let IndexedFile {
            reader,
            fixed_atom_seed,
            ..
        } = &mut *file;
        let frame = match &self.decoder {
            Decoder::Xtc => xtc::decode_frame(reader, topology).map(|(frame, _)| frame),
            Decoder::Trr => trr::decode_frame(reader, topology),
            Decoder::Dcd(header) => {
                header.decode_frame(reader, topology, index, fixed_atom_seed.as_deref())
            }
            Decoder::AmberNetcdf(header) => header.decode_frame(reader, topology, offset),
            Decoder::AmberAscii(layout) => layout.decode(reader, topology),
        }?;
        self.stamp.check(file.reader.get_ref(), self.format)?;
        let frame = Arc::new(frame);
        if index == 0 && self.decoder.needs_seed() {
            file.fixed_atom_seed = Some(Arc::clone(&frame));
        } else {
            file.frames.push_back((index, Arc::clone(&frame)));
        }
        Ok(frame)
    }

    #[cfg(feature = "session")]
    pub(super) fn sha256(&self, path: &Path, cancelled: &impl Fn() -> bool) -> io::Result<String> {
        use sha2::{Digest, Sha256};
        use std::fmt::Write;
        use std::io::BufRead;

        let mut file = self
            .file
            .lock()
            .map_err(|_| io::Error::other(format!("{} reader lock poisoned", self.format)))?;
        let identity = same_file::Handle::from_file(file.reader.get_ref().try_clone()?)?;
        let check_path = || {
            if same_file::Handle::from_path(path)? != identity {
                return Err(invalid(format!(
                    "{} path was replaced since indexing",
                    self.format
                )));
            }
            Ok(())
        };
        check_path()?;
        self.stamp.check(file.reader.get_ref(), self.format)?;
        file.reader.seek(SeekFrom::Start(0))?;
        let mut hash = Sha256::new();
        loop {
            if cancelled() {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "trajectory verification cancelled",
                ));
            }
            let bytes = file.reader.fill_buf()?;
            if bytes.is_empty() {
                break;
            }
            hash.update(bytes);
            let length = bytes.len();
            file.reader.consume(length);
        }
        self.stamp.check(file.reader.get_ref(), self.format)?;
        check_path()?;
        let mut hex = String::with_capacity(64);
        for byte in hash.finalize() {
            write!(hex, "{byte:02x}").map_err(io::Error::other)?;
        }
        Ok(hex)
    }
}

impl ImportResult {
    // First attachment for a paired topology without a coordinate snapshot.
    pub(crate) fn bind_topology_trajectory(
        &mut self,
        path: &Path,
        format: TrajectoryFormat,
        mdcrd_box: MdcrdBox,
        cancelled: &impl Fn() -> bool,
    ) -> Result<(), TrajectoryImportError> {
        let binding = TrajectoryBinding {
            topology: self.structures[0].shared_topology(),
            reference_cell: None,
            path: path.to_path_buf(),
            format,
            mdcrd_box,
        };
        let prepared = binding.prepare(cancelled)?;
        self.install_trajectory(0, prepared)?;
        Ok(())
    }

    /// Binds a seekable XTC by source atom order and returns its first decoded frame.
    ///
    /// Scans all frame headers and payload lengths. Coordinates of subsequent frames
    /// are validated when accessed. Successful reads share a latest-used frame cache.
    ///
    /// # Errors
    ///
    /// An incompatible topology, invalid index, oversized frame or unreadable first
    /// frame leaves the record untouched.
    pub fn attach_indexed_xtc(
        &mut self,
        record: usize,
        path: &Path,
    ) -> Result<Arc<CoordinateFrame>, TrajectoryImportError> {
        self.attach_indexed_trajectory(record, path, TrajectoryFormat::Xtc)
    }

    /// Binds a seekable TRR and returns the first frame containing coordinates.
    ///
    /// # Errors
    ///
    /// Invalid headers, incompatible topology or an unreadable first coordinate
    /// frame leave the record untouched.
    pub fn attach_indexed_trr(
        &mut self,
        record: usize,
        path: &Path,
    ) -> Result<Arc<CoordinateFrame>, TrajectoryImportError> {
        self.attach_indexed_trajectory(record, path, TrajectoryFormat::Trr)
    }

    /// Binds DCD coordinates by source atom order and returns the first frame.
    ///
    /// # Errors
    ///
    /// An incompatible topology, invalid record layout or unreadable first
    /// frame leaves the record untouched.
    pub fn attach_indexed_dcd(
        &mut self,
        record: usize,
        path: &Path,
    ) -> Result<Arc<CoordinateFrame>, TrajectoryImportError> {
        self.attach_indexed_trajectory(record, path, TrajectoryFormat::Dcd)
    }

    /// Binds AMBER `NetCDF` coordinates by source atom order and returns the first frame.
    ///
    /// # Errors
    /// An incompatible topology, invalid record layout or unreadable first
    /// frame leaves the record untouched.
    pub fn attach_indexed_netcdf(
        &mut self,
        record: usize,
        path: &Path,
    ) -> Result<Arc<CoordinateFrame>, TrajectoryImportError> {
        self.attach_indexed_trajectory(record, path, TrajectoryFormat::AmberNetcdf)
    }

    /// Binds AMBER ASCII coordinates with automatic or explicitly selected box layout.
    ///
    /// Three-length boxes use the original structure's cell angles, or 90° when absent.
    ///
    /// # Errors
    ///
    /// Invalid or ambiguous layouts, incompatible topology or an unreadable
    /// first frame leave the record untouched.
    pub fn attach_indexed_mdcrd(
        &mut self,
        record: usize,
        path: &Path,
        box_mode: MdcrdBox,
    ) -> Result<Arc<CoordinateFrame>, TrajectoryImportError> {
        self.attach_indexed(record, path, TrajectoryFormat::AmberAscii, box_mode)
    }

    /// Binds an indexed trajectory using a complete GRO or PDB in its source atom order.
    ///
    /// # Errors
    ///
    /// An incompatible topology, invalid index or unreadable first coordinate
    /// frame leaves the record untouched.
    pub fn attach_indexed_trajectory(
        &mut self,
        record: usize,
        path: &Path,
        format: TrajectoryFormat,
    ) -> Result<Arc<CoordinateFrame>, TrajectoryImportError> {
        self.attach_indexed(record, path, format, MdcrdBox::Auto)
    }

    fn attach_indexed(
        &mut self,
        record: usize,
        path: &Path,
        format: TrajectoryFormat,
        mdcrd_box: MdcrdBox,
    ) -> Result<Arc<CoordinateFrame>, TrajectoryImportError> {
        let binding = self.trajectory_binding(record, path, format, mdcrd_box)?;
        let prepared = binding.prepare(&|| false)?;
        self.install_trajectory(record, prepared)
    }

    /// Captures the topology and file arguments needed to index a trajectory on a worker.
    ///
    /// # Errors
    /// The record must have a complete compatible topology in source atom order.
    pub fn trajectory_binding(
        &self,
        record: usize,
        path: &Path,
        format: TrajectoryFormat,
        mdcrd_box: MdcrdBox,
    ) -> Result<TrajectoryBinding, TrajectoryImportError> {
        let failure = |source| TrajectoryImportError {
            path: path.to_path_buf(),
            frame: None,
            source,
        };
        let structure = self
            .structures
            .get(record)
            .ok_or_else(|| failure(invalid("no topology at the requested record")))?;
        trajectory_topology(structure, format).map_err(failure)?;
        Ok(TrajectoryBinding {
            topology: structure.shared_topology(),
            reference_cell: trajectory_reference_cell(structure),
            path: path.to_path_buf(),
            format,
            mdcrd_box,
        })
    }

    /// Installs a validated index and returns the first frame.
    ///
    /// # Errors
    /// A missing record or changed topology leaves the import untouched.
    pub fn install_trajectory(
        &mut self,
        record: usize,
        prepared: PreparedTrajectory,
    ) -> Result<Arc<CoordinateFrame>, TrajectoryImportError> {
        let failure = |source| TrajectoryImportError {
            path: prepared.source.path.clone(),
            frame: None,
            source,
        };
        let structure = self
            .structures
            .get_mut(record)
            .ok_or_else(|| failure(invalid("no topology at the requested record")))?;
        let topology = structure.topology();
        if prepared.topology != (topology.identity(), topology.revision()) {
            return Err(failure(invalid(
                "topology changed while indexing the trajectory",
            )));
        }
        structure.provenance.model_numbers = prepared.model_numbers;
        structure.chain_terminations.truncate(1);
        structure.frames = Vec::new();
        structure.coordinate_revision = Arc::new(());
        structure.coordinate_store = None;
        structure.trajectory_source = Some(prepared.source);
        Ok(prepared.first)
    }
}

/// A source-order topology snapshot and the requested trajectory attachment.
pub struct TrajectoryBinding {
    topology: Arc<Topology>,
    reference_cell: Option<axmol_core::UnitCell>,
    path: std::path::PathBuf,
    format: TrajectoryFormat,
    mdcrd_box: MdcrdBox,
}

/// Validated output ready to install into its source import.
pub struct PreparedTrajectory {
    pub(super) topology: (axmol_core::TopologyId, axmol_core::TopologyRevision),
    pub(super) model_numbers: Vec<Option<i32>>,
    pub(super) source: TrajectorySource,
    pub(super) first: Arc<CoordinateFrame>,
}

impl TrajectoryBinding {
    /// Reads the index and first frame, checking cancellation during scans.
    ///
    /// # Errors
    /// Returns an error for cancellation or an incompatible or unreadable trajectory.
    pub fn prepare(
        self,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<PreparedTrajectory, TrajectoryImportError> {
        let failure = |frame, source| TrajectoryImportError {
            path: self.path.clone(),
            frame,
            source,
        };
        check_cancelled(cancelled).map_err(|source| failure(None, source))?;
        let source_path =
            std::path::absolute(&self.path).map_err(|source| failure(None, source))?;
        let metadata = std::fs::metadata(&source_path).map_err(|source| failure(None, source))?;
        FileStamp::from_metadata(&metadata, self.format).map_err(|source| failure(None, source))?;
        let file = File::open(&source_path).map_err(|source| failure(None, source))?;
        let settings = IndexSettings {
            mdcrd_box: self.mdcrd_box,
            reference_angles: self.reference_cell.map(|cell| cell.angles_degrees()),
            cancelled,
        };
        let (index, steps, notes) = IndexedTrajectory::build_cancellable(
            file,
            &self.topology,
            DECODED_BYTE_LIMIT,
            self.format,
            &settings,
        )
        .map_err(|(frame, source)| failure(frame, source))?;
        let first = index
            .load(0, &self.topology)
            .map_err(|source| failure(index.source_frame(0), source))?;
        check_cancelled(cancelled).map_err(|source| failure(None, source))?;
        Ok(PreparedTrajectory {
            topology: index.topology,
            model_numbers: vec![None; index.frame_count()],
            source: TrajectorySource {
                format: self.format,
                reference_cell: self.reference_cell,
                notes: notes.into(),
                path: source_path,
                steps: steps.into(),
                index: Some(Arc::new(index)),
                projection: None,
            },
            first,
        })
    }
}
