//! Selection is defined by Git ancestry. Geometry only decides which strokes
//! connect the resulting nodes in the current (possibly filtered) graph.
use super::hover::{GLYPH, Row};
use super::layout::CellKind::*;
use crate::model::History;
use gix::ObjectId;
use std::collections::HashSet;

pub const UP: u8 = 4;
pub const DOWN: u8 = 8;
pub const LEFT: u8 = 16;
pub const RIGHT: u8 = 32;
const ON_TOPIC: u8 = 64;

// History is in child-before-parent order. Keep only the frontier of each
// walk, and extend the protected-reachability cache only as far as requested.
#[derive(Default)]
pub struct Boundaries {
    frontier: HashSet<ObjectId>,
    protected: Vec<bool>,
}
impl Boundaries {
    pub fn new(tips: HashSet<ObjectId>) -> Self {
        Self {
            frontier: tips,
            protected: Vec::new(),
        }
    }
    pub fn contains(&mut self, history: &History, index: usize) -> bool {
        while self.protected.len() <= index && !self.frontier.is_empty() {
            let i = self.protected.len();
            let reached = self.frontier.remove(&history.commits[i].id);
            if reached {
                self.frontier.extend(history.parents(i));
            }
            self.protected.push(reached);
        }
        self.protected.get(index).copied().unwrap_or(false)
    }

    pub fn ancestors(
        &mut self,
        history: &History,
        start: usize,
        ids: &[ObjectId],
        pending: bool,
        mut visible: impl FnMut(usize) -> Option<usize>,
    ) -> Vec<(usize, bool)> {
        let mut wanted: HashSet<_> = ids.iter().copied().collect();
        let mut nodes = Vec::new();
        for (index, record) in history.commits.iter().enumerate().skip(start) {
            if wanted.is_empty() {
                break;
            }
            if !wanted.remove(&record.id) {
                continue;
            }
            if self.contains(history, index) {
                // A protected base is outside the topic. Only a direct click
                // on it gets a marker, never an incoming or outgoing halo.
                if !pending
                    && ids.contains(&record.id)
                    && let Some(row) = visible(index)
                {
                    nodes.push((row, false));
                }
                continue;
            }
            if let Some(row) = visible(index) {
                nodes.push((row, true));
            }
            wanted.extend(history.parents(index));
        }
        nodes
    }
}

#[derive(Default)]
pub struct Path {
    first: usize,
    offsets: Vec<usize>,
    flags: Vec<u8>,
}

impl Path {
    pub fn row(&self, row: usize) -> &[u8] {
        let Some(i) = row.checked_sub(self.first) else {
            return &[];
        };
        let Some(pair) = self.offsets.get(i..i.saturating_add(2)) else {
            return &[];
        };
        &self.flags[pair[0]..pair[1]]
    }

    #[cfg(test)]
    pub fn as_ptr(&self) -> *const u8 {
        self.flags.as_ptr()
    }

    pub fn build<'a>(&mut self, nodes: &[(usize, bool)], at: impl Fn(usize) -> Option<Row<'a>>) {
        self.offsets.clear();
        self.flags.clear();
        let Some(&(first, _)) = nodes.first() else {
            return;
        };
        self.first = first;
        let last = nodes.last().unwrap().0;
        let mut total = 0;
        self.offsets.push(0);
        for i in first..=last {
            total += at(i).map_or(0, |r| r.cells.len());
            self.offsets.push(total);
        }
        self.flags.resize(total, 0);
        for &(i, on_topic) in nodes {
            if let Some(row) = at(i)
                && row.node_lane < row.cells.len()
            {
                self.flags[self.offsets[i - first] + row.node_lane] =
                    GLYPH | if on_topic { ON_TOPIC } else { 0 };
            }
        }
        // Reverse pass: an outgoing edge is eligible only if its projected
        // parent is highlighted. Search can hide the actual protected boundary.
        let mut lanes = Vec::new();
        for i in (first..=last).rev() {
            let Some(row) = at(i) else {
                lanes.clear();
                continue;
            };
            let marks = &mut self.flags[self.offsets[i - first]..self.offsets[i - first + 1]];
            lanes.resize(marks.len(), false);
            let node = marks.get(row.node_lane).copied().unwrap_or(0);
            for (k, cell) in row.cells.iter().enumerate() {
                let kind = cell.kind();
                if lanes[k]
                    && row.has_parents
                    && node & ON_TOPIC != 0
                    && matches!(
                        kind,
                        Node | MergeNode
                            | StartToLeft
                            | StartToRight
                            | JoinFromLeft
                            | JoinFromRight
                    )
                {
                    marks[k] |= DOWN;
                    span(marks, k, row.node_lane);
                }
                match kind {
                    Node | MergeNode | EndFromLeft | EndFromRight => {
                        lanes[k] = node & ON_TOPIC != 0
                    }
                    StartToLeft | StartToRight | Empty | Horizontal => lanes[k] = false,
                    _ => {}
                }
            }
        }
        // Forward pass: distinguish entering and leaving a node. This keeps
        // the halo off descendants above the anchor and parents below a stop.
        lanes.clear();
        for i in first..=last {
            let Some(row) = at(i) else {
                lanes.clear();
                continue;
            };
            let marks = &mut self.flags[self.offsets[i - first]..self.offsets[i - first + 1]];
            lanes.resize(marks.len(), false);
            for (k, cell) in row.cells.iter().enumerate() {
                marks[k] &= !ON_TOPIC;
                if lanes[k] {
                    match cell.kind() {
                        Node | MergeNode => marks[k] |= UP,
                        EndFromLeft | EndFromRight => {
                            marks[k] |= UP;
                            span(marks, k, row.node_lane);
                        }
                        Vertical | Cross | JoinFromLeft | JoinFromRight => marks[k] |= UP | DOWN,
                        _ => {}
                    }
                }
                lanes[k] = marks[k] & DOWN != 0;
            }
        }
    }
}

fn span(marks: &mut [u8], a: usize, b: usize) {
    for col in a.min(b)..a.max(b) {
        marks[col] |= RIGHT;
        marks[col + 1] |= LEFT;
    }
}
