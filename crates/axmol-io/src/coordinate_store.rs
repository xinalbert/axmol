//! Immutable, lossless, frame-addressable scratch storage for coordinate edits.
//! Files live until the final shared handle (including undo history) is dropped.

use std::{
    fs::File,
    io::{self, BufWriter, Read, Seek, SeekFrom, Write},
    sync::{Arc, Mutex},
};

use axmol_core::{CoordinateFrame, FrameProperties, PositionAngstrom, Topology, UnitCell};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::{ImportedStructure, structure_edit::remap_frame};

const MAGIC: &[u8; 8] = b"AXCOORD1";
const DISK_LIMIT: u64 = 64 * 1024 * 1024 * 1024;
#[cfg(feature = "session")]
const HEX: &[u8; 16] = b"0123456789abcdef";

#[derive(Debug, Clone)]
pub struct CoordinateStore {
    file: Arc<NamedTempFile>,
    reader: Arc<Mutex<File>>,
    offsets: Arc<[u64]>,
    topology: Arc<Topology>,
    slots: Option<Arc<[Option<usize>]>>,
}

/// A private scratch writer. An incomplete/error/cancelled write is never installed.
pub struct CoordinateStoreWriter {
    file: NamedTempFile,
    writer: BufWriter<File>,
    offsets: Vec<u64>,
    frames: usize,
    topology: Arc<Topology>,
}

#[derive(Serialize, Deserialize)]
struct FrameData {
    positions: Vec<Option<PositionAngstrom>>,
    occupancy: Vec<Option<f32>>,
    b_factor: Vec<Option<f32>>,
    cell: Option<([f64; 3], [f64; 3])>,
    time: Option<f64>,
}

impl CoordinateStoreWriter {
    /// Creates a private temporary file; payloads are limited to 64 GiB per store.
    ///
    /// # Errors
    /// Returns an error for invalid frame counts or unavailable scratch storage.
    pub fn new(topology: Arc<Topology>, frames: usize) -> io::Result<Self> {
        if frames == 0 || frames > 1_000_000 {
            return Err(invalid("coordinate store requires 1–1000000 frames"));
        }
        let file = scratch_file()?;
        let mut writer = BufWriter::with_capacity(1024 * 1024, file.reopen()?);
        writer.write_all(MAGIC)?;
        writer.write_all(&(topology.atom_count() as u64).to_le_bytes())?;
        writer.write_all(&(frames as u64).to_le_bytes())?;
        for _ in 0..=frames {
            writer.write_all(&0_u64.to_le_bytes())?;
        }
        let start = writer.stream_position()?;
        Ok(Self {
            file,
            writer,
            offsets: vec![start],
            frames,
            topology,
        })
    }

    /// Writes one frame in order, preserving missing coordinates, scalar data and cell/time.
    ///
    /// # Errors
    /// Rejects incompatible or excess frames, exhausted storage and failed serialization.
    pub fn push(&mut self, frame: &CoordinateFrame) -> io::Result<()> {
        if self.offsets.len() > self.frames || !frame.is_compatible_with(&self.topology) {
            return Err(invalid("coordinate store frame count or topology differs"));
        }
        let indices = self
            .topology
            .atoms()
            .iter()
            .filter_map(|atom| self.topology.atom_index(atom.key()));
        let occupancy = indices
            .clone()
            .map(|i| frame.occupancy(i))
            .collect::<Vec<_>>();
        let b_factor = indices
            .clone()
            .map(|i| frame.b_factor(i))
            .collect::<Vec<_>>();
        let data = FrameData {
            positions: indices.map(|i| frame.position(i)).collect(),
            occupancy: if occupancy.iter().any(Option::is_some) {
                occupancy
            } else {
                Vec::new()
            },
            b_factor: if b_factor.iter().any(Option::is_some) {
                b_factor
            } else {
                Vec::new()
            },
            cell: frame
                .unit_cell()
                .map(|c| (c.lengths_angstrom(), c.angles_degrees())),
            time: frame.time_ps(),
        };
        rmp_serde::encode::write(&mut self.writer, &data).map_err(io::Error::other)?;
        let end = self.writer.stream_position()?;
        if end > DISK_LIMIT {
            return Err(invalid("coordinate edit exceeds the 64 GiB scratch limit"));
        }
        self.offsets.push(end);
        Ok(())
    }

    /// Publishes a complete store. No source file is modified.
    ///
    /// # Errors
    /// Rejects incomplete stores or failed index writes and file access.
    pub fn finish(mut self) -> io::Result<CoordinateStore> {
        if self.offsets.len() != self.frames + 1 {
            return Err(invalid("coordinate store is incomplete"));
        }
        self.writer.seek(SeekFrom::Start(24))?;
        for offset in &self.offsets {
            self.writer.write_all(&offset.to_le_bytes())?;
        }
        self.writer.flush()?;
        let reader = Arc::new(Mutex::new(self.file.reopen()?));
        Ok(CoordinateStore {
            file: Arc::new(self.file),
            reader,
            offsets: self.offsets.into(),
            topology: self.topology,
            slots: None,
        })
    }
}

impl CoordinateStore {
    #[must_use]
    pub fn frame_count(&self) -> usize {
        self.offsets.len() - 1
    }

    /// Size of the immutable disk payload (not resident coordinate memory).
    pub fn disk_bytes(&self) -> u64 {
        *self.offsets.last().unwrap_or(&0)
    }

    pub(crate) fn load(
        &self,
        frame: usize,
        topology: &Topology,
    ) -> io::Result<Arc<CoordinateFrame>> {
        let (&start, &end) = self
            .offsets
            .get(frame)
            .zip(self.offsets.get(frame + 1))
            .ok_or_else(|| invalid("coordinate store frame is outside range"))?;
        // Decode a single indexed payload from a slice. The generic Read
        // deserializer performs millions of tiny reads on a large frame,
        // even behind a BufReader. This buffer stays bounded to one frame;
        // opening a trajectory never materializes its full coordinate history.
        let length = usize::try_from(end - start).map_err(invalid)?;
        let mut payload = Vec::new();
        payload
            .try_reserve_exact(length)
            .map_err(io::Error::other)?;
        payload.resize(length, 0);
        {
            let mut file = self
                .reader
                .lock()
                .map_err(|_| io::Error::other("coordinate reader unavailable"))?;
            file.seek(SeekFrom::Start(start))?;
            file.read_exact(&mut payload)?;
        }
        let data: FrameData = rmp_serde::from_slice(&payload).map_err(io::Error::other)?;
        let mut properties = FrameProperties::empty();
        if !data.occupancy.is_empty() {
            properties = properties.with_occupancy(data.occupancy);
        }
        if !data.b_factor.is_empty() {
            properties = properties.with_b_factor(data.b_factor);
        }
        let mut frame =
            CoordinateFrame::from_optional_positions(&self.topology, data.positions, properties)
                .map_err(io::Error::other)?;
        if let Some((lengths, angles)) = data.cell {
            frame = frame.with_unit_cell(UnitCell::new(lengths, angles).map_err(io::Error::other)?);
        }
        if let Some(time) = data.time {
            frame = frame.with_time_ps(time).map_err(io::Error::other)?;
        }
        if let Some(slots) = &self.slots {
            frame = remap_frame(&frame, topology, &self.topology, slots, None, None)
                .map_err(io::Error::other)?;
        } else if !frame.is_compatible_with(topology) {
            return Err(invalid("coordinate store topology differs"));
        }
        Ok(Arc::new(frame))
    }

    pub(crate) fn project(&self, slots: &[Option<usize>]) -> io::Result<Self> {
        let previous_len = self
            .slots
            .as_ref()
            .map_or(self.topology.atom_count(), |s| s.len());
        if slots.iter().any(|s| s.is_none_or(|i| i >= previous_len)) {
            return Err(invalid("coordinate edits support retained atoms only"));
        }
        let mut projected = self.clone();
        projected.slots = Some(
            slots
                .iter()
                .map(|s| match &self.slots {
                    Some(previous) => previous[s.expect("validated atom slot")],
                    None => *s,
                })
                .collect::<Vec<_>>()
                .into(),
        );
        Ok(projected)
    }

    /// Copies current coordinates into a complete portable scratch file.
    ///
    /// # Errors
    /// Returns an error for unreadable frames or failed scratch/destination writes.
    pub fn write_to(
        &self,
        structure: &ImportedStructure,
        destination: &mut File,
    ) -> io::Result<()> {
        if self.slots.is_none() {
            io::copy(&mut self.file.reopen()?, destination)?;
        } else {
            let mut writer =
                CoordinateStoreWriter::new(structure.shared_topology(), structure.frame_count())?;
            for frame in 0..structure.frame_count() {
                writer.push(self.load(frame, structure.topology())?.as_ref())?;
            }
            let store = writer.finish()?;
            io::copy(&mut store.file.reopen()?, destination)?;
        }
        Ok(())
    }

    /// SHA-256 of a portable coordinate file, with bounded reads and cancellation.
    ///
    /// # Errors
    /// Returns an error for cancellation, failed reads or failed seeks.
    #[cfg(feature = "session")]
    pub fn file_sha256(source: &mut File, cancelled: &impl Fn() -> bool) -> io::Result<String> {
        use sha2::{Digest, Sha256};
        source.rewind()?;
        let mut digest = Sha256::new();
        let mut buffer = vec![0; 1024 * 1024];
        loop {
            if cancelled() {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "coordinate hash cancelled",
                ));
            }
            let n = source.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            digest.update(&buffer[..n]);
        }
        source.rewind()?;
        let mut hex = String::with_capacity(64);
        for byte in digest.finalize() {
            hex.push(char::from(HEX[usize::from(byte >> 4)]));
            hex.push(char::from(HEX[usize::from(byte & 15)]));
        }
        Ok(hex)
    }

    /// Restores an independently owned store. Header, dimensions and offsets are checked.
    /// Coordinate semantics are validated on each frame read.
    ///
    /// # Errors
    /// Rejects malformed headers and offsets, excessive sizes, cancellation and I/O errors.
    pub fn read_from(
        source: &mut File,
        topology: Arc<Topology>,
        frames: usize,
        cancelled: &impl Fn() -> bool,
    ) -> io::Result<Self> {
        if frames == 0 || frames > 1_000_000 || source.metadata()?.len() > DISK_LIMIT {
            return Err(invalid("invalid coordinate store size"));
        }
        let mut header = [0; 24];
        source.read_exact(&mut header)?;
        if &header[..8] != MAGIC
            || u64::from_le_bytes(header[8..16].try_into().map_err(invalid)?)
                != topology.atom_count() as u64
            || u64::from_le_bytes(header[16..24].try_into().map_err(invalid)?) != frames as u64
        {
            return Err(invalid("coordinate store header or dimensions differ"));
        }
        let mut offsets = Vec::with_capacity(frames + 1);
        for _ in 0..=frames {
            let mut bytes = [0; 8];
            source.read_exact(&mut bytes)?;
            offsets.push(u64::from_le_bytes(bytes));
        }
        if offsets[0] != 24 + (frames as u64 + 1) * 8
            || offsets.windows(2).any(|w| {
                w[0] >= w[1]
                    || w[1] - w[0]
                        > (topology.atom_count() as u64)
                            .saturating_mul(48)
                            .saturating_add(1024)
            })
            || offsets[frames] != source.metadata()?.len()
        {
            return Err(invalid("invalid coordinate store offsets"));
        }
        source.rewind()?;
        let mut file = scratch_file()?;
        let mut buffer = vec![0; 1024 * 1024];
        loop {
            if cancelled() {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "coordinate restore cancelled",
                ));
            }
            let n = source.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            file.write_all(&buffer[..n])?;
        }
        let reader = Arc::new(Mutex::new(file.reopen()?));
        Ok(Self {
            file: Arc::new(file),
            reader,
            offsets: offsets.into(),
            topology,
            slots: None,
        })
    }
}

impl ImportedStructure {
    /// Installs complete lossless coordinates and retains source metadata and identity.
    ///
    /// # Errors
    /// Rejects changed topology/frame counts or unsupported PDBQT torsion trees.
    pub fn with_coordinate_store(&self, store: CoordinateStore) -> io::Result<Self> {
        if store.frame_count() != self.frame_count()
            || store.topology.identity() != self.topology().identity()
            || store.topology.revision() != self.topology().revision()
        {
            return Err(invalid(
                "coordinate store must preserve topology and frame count",
            ));
        }
        if self.provenance.format() == crate::ImportFormat::Pdbqt {
            return Err(invalid(
                "coordinate smoothing is unavailable for PDBQT torsion trees",
            ));
        }
        let mut result = self.clone();
        result.frames.clear();
        result.coordinate_store = Some(store);
        result.coordinate_revision = Arc::new(());
        Ok(result)
    }

    /// Whether two immutable snapshots address the same coordinate generation.
    #[must_use]
    pub fn same_coordinate_revision(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.coordinate_revision, &other.coordinate_revision)
    }

    #[must_use]
    pub fn coordinate_store(&self) -> Option<&CoordinateStore> {
        self.coordinate_store.as_ref()
    }
}

fn invalid(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

fn scratch_file() -> io::Result<NamedTempFile> {
    let directory = std::env::var_os("AXMOL_SCRATCH_DIR")
        .map_or_else(std::env::temp_dir, std::path::PathBuf::from);
    tempfile::Builder::new()
        .prefix("axmol-coordinates-")
        .tempfile_in(directory)
}
