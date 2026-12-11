use crate::{AtomKey, Bond, BondKind, Topology};

/// An adjacency index over the bonds stored in an immutable topology.
#[derive(Debug)]
pub struct BondGraph<'a> {
    topology: &'a Topology,
    adjacency: Vec<Vec<(usize, usize)>>,
}

impl<'a> BondGraph<'a> {
    /// Indexes both endpoints of each bond in topology bond order.
    #[must_use]
    pub fn new(topology: &'a Topology) -> Self {
        let mut adjacency = vec![Vec::new(); topology.atom_count()];
        for (index, bond) in topology.bonds().iter().enumerate() {
            let first = bond.atom_a().get() as usize - 1;
            let second = bond.atom_b().get() as usize - 1;
            adjacency[first].push((second, index));
            adjacency[second].push((first, index));
        }
        Self {
            topology,
            adjacency,
        }
    }

    /// Iterates over an atom's neighbors and their bonds, or returns `None` for an unknown atom.
    pub fn neighbors(
        &self,
        atom: AtomKey,
    ) -> Option<impl ExactSizeIterator<Item = (AtomKey, &'a Bond)> + '_> {
        let slot = self.topology.atom_index(atom)?.get();
        Some(self.adjacency[slot].iter().map(|&(neighbor, bond)| {
            (
                self.topology.atoms()[neighbor].key(),
                &self.topology.bonds()[bond],
            )
        }))
    }

    /// Returns components in topology order, including isolated atoms.
    ///
    /// Use `None` for all stored bonds or pass a connection kind to restrict traversal.
    #[must_use]
    pub fn connected_components(&self, kind: Option<BondKind>) -> Vec<Vec<AtomKey>> {
        let mut visited = vec![false; self.adjacency.len()];
        let mut pending = Vec::new();
        let mut components = Vec::new();
        for root in 0..visited.len() {
            if visited[root] {
                continue;
            }
            let mut component = Vec::new();
            visited[root] = true;
            pending.push(root);
            while let Some(slot) = pending.pop() {
                component.push(self.topology.atoms()[slot].key());
                for &(neighbor, bond) in &self.adjacency[slot] {
                    if !visited[neighbor]
                        && kind.is_none_or(|kind| self.topology.bonds()[bond].kind() == kind)
                    {
                        visited[neighbor] = true;
                        pending.push(neighbor);
                    }
                }
            }
            component.sort_unstable();
            components.push(component);
        }
        components
    }
}
