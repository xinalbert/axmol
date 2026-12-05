use std::{
    fmt,
    num::{NonZeroU32, NonZeroU64},
    sync::atomic::{AtomicU64, Ordering},
};

macro_rules! define_key {
    ($name:ident, $display_name:literal) => {
        #[doc = concat!("Stable one-based ", $display_name, " identity within a topology.")]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name {
            topology: TopologyId,
            ordinal: NonZeroU32,
        }

        impl $name {
            /// Returns the one-based ordinal local to the owning topology.
            #[must_use]
            pub const fn get(self) -> u32 {
                self.ordinal.get()
            }

            pub(crate) const fn new(topology: TopologyId, ordinal: NonZeroU32) -> Self {
                Self { topology, ordinal }
            }

            pub(crate) fn local_index(self, topology: Option<TopologyId>) -> Option<usize> {
                (topology == Some(self.topology)).then(|| self.get() as usize - 1)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(
                    formatter,
                    concat!($display_name, "#{} in {}"),
                    self.get(),
                    self.topology
                )
            }
        }
    };
}

define_key!(AtomKey, "atom");
define_key!(ResidueKey, "residue");
define_key!(ChainKey, "chain");

/// Process-local identity of one immutable topology.
///
/// A frame binds to both this identity and a [`TopologyRevision`]. The identity
/// prevents frames from separate topologies with coincidentally matching atom
/// counts from being treated as compatible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TopologyId(NonZeroU64);

impl TopologyId {
    /// Returns the opaque process-local value.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0.get()
    }

    fn from_non_zero(raw: NonZeroU64) -> Self {
        Self(raw)
    }
}

impl fmt::Display for TopologyId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "topology#{}", self.get())
    }
}

static NEXT_TOPOLOGY_ID: AtomicU64 = AtomicU64::new(1);

pub(crate) fn allocate_topology_id() -> Option<TopologyId> {
    let raw = NEXT_TOPOLOGY_ID
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
            current.checked_add(1)
        })
        .ok()?;
    NonZeroU64::new(raw).map(TopologyId::from_non_zero)
}

/// Compact position of an atom in a topology-owned array.
///
/// This is efficient for frame storage but is not a portable or persistent atom
/// identity. Use [`AtomKey`] for references outside one immutable topology.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AtomIndex(usize);

impl AtomIndex {
    /// Returns the zero-based compact index.
    #[must_use]
    pub const fn get(self) -> usize {
        self.0
    }

    pub(crate) const fn from_usize(index: usize) -> Self {
        Self(index)
    }
}

impl fmt::Display for AtomIndex {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "atom-index#{}", self.get())
    }
}

/// Revision of an immutable topology used to reject incompatible frames and caches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TopologyRevision(u64);

impl TopologyRevision {
    /// The revision assigned to a newly built topology.
    pub const INITIAL: Self = Self(1);

    /// Returns the monotonic revision value.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for TopologyRevision {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "topology-revision#{}", self.get())
    }
}
