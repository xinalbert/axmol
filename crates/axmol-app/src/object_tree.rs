//! Scene organization uses source IDs that survive record and frame changes.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

pub(super) type NodeId = u32;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Palette {
    Element,
    Chain,
    Solid([f32; 3]),
}

impl Palette {
    pub(super) fn apply(self, molecule: &mut crate::Molecule) {
        match self {
            Self::Element => molecule.color_cpk(),
            Self::Chain => molecule.color_chain(),
            Self::Solid(rgb) => molecule.color_all(rgb),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Node {
    pub id: NodeId,
    pub name: String,
    pub parent: Option<NodeId>,
    pub visible: bool,
    pub group: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub label: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette: Option<Palette>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub representations: BTreeMap<crate::Representation, bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct ObjectTree(Vec<Node>, #[serde(skip)] NodeId);

impl ObjectTree {
    const LIMIT: usize = 4096;

    pub fn nodes(&self) -> &[Node] {
        &self.0
    }

    pub fn node(&self, id: NodeId) -> Result<&Node, String> {
        self.0
            .iter()
            .find(|node| node.id == id)
            .ok_or_else(|| format!("unknown scene node {id}; use scene list"))
    }

    pub fn node_mut(&mut self, id: NodeId) -> Result<&mut Node, String> {
        self.0
            .iter_mut()
            .find(|node| node.id == id)
            .ok_or_else(|| format!("unknown scene node {id}; use scene list"))
    }

    pub fn add_source(&mut self, name: &str) -> Result<NodeId, String> {
        let name: String = name
            .trim()
            .chars()
            .take(240)
            .map(|ch| if ch.is_control() { ' ' } else { ch })
            .collect();
        self.add(
            if name.trim().is_empty() {
                "Molecule"
            } else {
                &name
            },
            false,
        )
    }

    pub fn add(&mut self, name: &str, group: bool) -> Result<NodeId, String> {
        let name = validate_name(name)?.to_owned();
        if self.0.len() >= Self::LIMIT {
            return Err("scene has reached its object and group limit".into());
        }
        let id = self
            .0
            .iter()
            .map(|node| node.id)
            .max()
            .unwrap_or(0)
            .max(self.1)
            .checked_add(1)
            .ok_or("scene node IDs exhausted")?;
        self.1 = id;
        self.0.push(Node {
            id,
            name,
            parent: None,
            visible: true,
            group,
            label: false,
            palette: None,
            representations: BTreeMap::new(),
        });
        Ok(id)
    }

    pub fn visible(&self, id: NodeId) -> bool {
        self.node(id)
            .is_ok_and(|node| node.visible && self.ancestors(id).all(|parent| parent.visible))
    }

    pub fn ancestors(&self, id: NodeId) -> impl Iterator<Item = &Node> {
        std::iter::successors(self.node(id).ok().and_then(|node| node.parent), |parent| {
            self.node(*parent).ok()?.parent
        })
        .take(self.0.len())
        .filter_map(|parent| self.node(parent).ok())
    }

    pub fn is_plain_source(&self, id: NodeId, name: &str) -> bool {
        let mut plain = Self::default();
        plain.add_source(name) == Ok(id) && plain.0 == self.0
    }

    pub fn keep_new_sources(&mut self, current: &Self) {
        self.1 = self.1.max(current.1);
        for node in current.nodes().iter().filter(|node| !node.group) {
            if self.node(node.id).is_err() {
                let mut node = node.clone();
                node.parent = None;
                self.0.push(node);
            }
        }
    }

    pub fn targets(&self, id: NodeId) -> Result<Vec<NodeId>, String> {
        if !self.node(id)?.group {
            return Ok(vec![id]);
        }
        Ok(self
            .0
            .iter()
            .filter(|node| !node.group && self.ancestors(node.id).any(|parent| parent.id == id))
            .map(|node| node.id)
            .collect())
    }

    pub fn rename(&mut self, id: NodeId, name: &str) -> Result<(), String> {
        validate_name(name)?.clone_into(&mut self.node_mut(id)?.name);
        Ok(())
    }

    pub fn move_into(&mut self, id: NodeId, parent: Option<NodeId>) -> Result<(), String> {
        let old_parent = self.node(id)?.parent;
        if let Some(parent) = parent {
            if !self.node(parent)?.group {
                return Err("the destination must be a group".into());
            }
            if id == parent || self.ancestors(parent).any(|node| node.id == id) {
                return Err("a group cannot contain itself".into());
            }
        }
        self.node_mut(id)?.parent = parent;
        if let Err(error) = self.validate_depth() {
            self.node_mut(id)?.parent = old_parent;
            return Err(error);
        }
        Ok(())
    }

    pub fn place_before(&mut self, id: NodeId, before: NodeId) -> Result<(), String> {
        if id == before {
            return Ok(());
        }
        let parent = self.node(before)?.parent;
        self.move_into(id, parent)?;
        let index = self
            .0
            .iter()
            .position(|node| node.id == id)
            .ok_or("missing scene node")?;
        let node = self.0.remove(index);
        let index = self
            .0
            .iter()
            .position(|node| node.id == before)
            .ok_or("missing scene destination")?;
        self.0.insert(index, node);
        Ok(())
    }

    pub fn sort_rows(&self) -> Vec<(usize, &Node)> {
        fn visit<'a>(
            tree: &'a ObjectTree,
            parent: Option<NodeId>,
            depth: usize,
            rows: &mut Vec<(usize, &'a Node)>,
        ) {
            for node in tree.0.iter().filter(|node| node.parent == parent) {
                rows.push((depth, node));
                if node.group {
                    visit(tree, Some(node.id), depth + 1, rows);
                }
            }
        }
        let mut rows = Vec::with_capacity(self.0.len());
        visit(self, None, 0, &mut rows);
        rows
    }

    pub fn ungroup(&mut self, id: NodeId) -> Result<(), String> {
        let node = self.node(id)?;
        if !node.group {
            return Err("only groups can be dissolved".into());
        }
        let parent = node.parent;
        self.0.retain(|node| node.id != id);
        for node in &mut self.0 {
            if node.parent == Some(id) {
                node.parent = parent;
            }
        }
        Ok(())
    }

    pub fn validate(&self, sources: &HashSet<NodeId>) -> Result<(), String> {
        let mut ids = HashSet::new();
        if self.0.len() > Self::LIMIT {
            return Err("too many scene nodes".into());
        }
        for node in &self.0 {
            validate_name(&node.name)?;
            if node.id == 0 || !ids.insert(node.id) || node.group == sources.contains(&node.id) {
                return Err("invalid scene group or source ID".into());
            }
            if let Some(parent) = node.parent
                && (!self.node(parent)?.group || parent == node.id)
            {
                return Err("invalid scene parent group".into());
            }
            if node.group && node.label {
                return Err("scene labels must belong to source objects".into());
            }
            if node.group && node.palette.is_some()
                || matches!(node.palette, Some(Palette::Solid(rgb)) if !rgb.into_iter().all(|v| (0.0..=1.0).contains(&v)))
            {
                return Err("invalid scene node color".into());
            }
            if (node.group && !node.representations.is_empty())
                || node
                    .representations
                    .contains_key(&crate::Representation::Surface)
            {
                return Err("invalid scene node representation".into());
            }
        }
        if !sources.is_subset(&ids) {
            return Err("scene sources do not match the object tree".into());
        }
        self.validate_depth()
    }

    fn validate_depth(&self) -> Result<(), String> {
        if self.0.iter().any(|node| {
            self.ancestors(node.id).take(33).count() > 32
                || self.ancestors(node.id).any(|parent| parent.id == node.id)
        }) {
            return Err("scene hierarchy is cyclic or deeper than 32 levels".into());
        }
        Ok(())
    }
}

fn validate_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 240 || name.chars().any(char::is_control) {
        return Err("scene name must contain 1–240 printable characters".into());
    }
    Ok(name)
}
