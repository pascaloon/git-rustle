//! The set of files changed between two commits, with the sidebar tree and
//! per-file line counts that stream in from the stats worker. Shared by the
//! details panel (commit vs. parent) and the full-screen diff view.

use std::sync::Arc;

use gix::ObjectId;

use super::filetree::FileTree;
use super::{FileChange, Stat, TreeDiff};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckState {
    Unchecked,
    Checked,
    Mixed,
}

#[derive(Debug)]
pub struct ChangeSet {
    /// Identifies this set in worker messages.
    pub key: u32,
    /// `None` means the empty tree (root commit).
    pub old: Option<ObjectId>,
    pub new: ObjectId,
    /// Keep provider provenance with the diff, independently of graph refreshes.
    pub remote_source: Option<Box<RemoteSource>>,
    pub files: Arc<Vec<FileChange>>,
    pub tree: FileTree,
    /// Tree diff requested from the worker.
    pub requested: bool,
    /// Tree diff arrived (possibly with no files).
    pub loaded: bool,
    pub error: Option<String>,
    /// Per-file stats; `None` until computed.
    pub stats: Vec<Option<Stat>>,
    pub stats_pending: usize,
    pub checked: Option<Vec<bool>>,
    checked_files: usize,
    check_totals: Vec<(usize, usize)>,
    /// Per-node totals (folders sum their descendants) and whether any
    /// descendant has counts yet.
    totals: Vec<(u32, u32, bool)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteSource {
    pub remote: crate::remote::Remote,
    pub old_remote: Option<crate::remote::Remote>,
    pub compare: bool,
}

impl ChangeSet {
    pub fn new(key: u32, old: Option<ObjectId>, new: ObjectId) -> Self {
        ChangeSet {
            key,
            old,
            new,
            remote_source: None,
            files: Arc::new(Vec::new()),
            tree: FileTree::default(),
            requested: false,
            loaded: false,
            error: None,
            stats: Vec::new(),
            stats_pending: 0,
            checked: None,
            checked_files: 0,
            check_totals: Vec::new(),
            totals: Vec::new(),
        }
    }

    pub fn set_tree(&mut self, result: Result<TreeDiff, String>) {
        match result {
            Ok(td) => {
                self.tree = FileTree::build(&td.files);
                self.stats = vec![None; td.files.len()];
                self.stats_pending = td.files.len();
                self.totals = vec![(0, 0, false); self.tree.nodes.len()];
                self.files = Arc::new(td.files);
            }
            Err(e) => self.error = Some(e),
        }
        self.loaded = true;
    }

    pub fn enable_checks(&mut self) {
        self.checked = Some(vec![true; self.files.len()]);
        self.recompute_checks();
    }

    pub fn set_all_checked(&mut self, checked: bool) {
        if let Some(values) = &mut self.checked {
            values.fill(checked);
        }
        self.recompute_checks();
    }

    pub fn toggle_checked(&mut self, node: usize) {
        let target = self
            .check_totals
            .get(node)
            .is_some_and(|&(yes, total)| yes != total);
        let Some(values) = &mut self.checked else {
            return;
        };
        let mut stack = vec![node];
        while let Some(index) = stack.pop() {
            let item = &self.tree.nodes[index];
            if let Some(file) = item.file {
                values[file] = target;
            } else {
                stack.extend_from_slice(&item.children);
            }
        }
        self.recompute_checks();
    }

    pub fn recompute_checks(&mut self) {
        self.checked_files = 0;
        self.check_totals = vec![(0, 0); self.tree.nodes.len()];
        let Some(values) = &self.checked else { return };
        for (i, node) in self.tree.nodes.iter().enumerate() {
            if let Some(file) = node.file {
                self.checked_files += usize::from(values[file]);
                let mut parent = Some(i);
                while let Some(index) = parent {
                    self.check_totals[index].0 += usize::from(values[file]);
                    self.check_totals[index].1 += 1;
                    parent = self.tree.nodes[index].parent;
                }
            }
        }
    }

    pub fn check_state(&self, node: usize) -> Option<CheckState> {
        self.checked.as_ref()?;
        let (yes, total) = self.check_totals.get(node).copied().unwrap_or_default();
        Some(if yes == 0 {
            CheckState::Unchecked
        } else if yes == total {
            CheckState::Checked
        } else {
            CheckState::Mixed
        })
    }

    pub fn checkbox(&self, node: usize) -> Option<&'static str> {
        self.check_state(node).map(|state| match state {
            CheckState::Unchecked => "[ ] ",
            CheckState::Checked => "[x] ",
            CheckState::Mixed => "[-] ",
        })
    }

    pub fn checked_count(&self) -> usize {
        self.checked_files
    }

    /// Stats are only needed when there are files without them.
    pub fn wants_stats(&self) -> bool {
        self.loaded && self.stats_pending > 0
    }

    pub fn apply_stats(&mut self, chunk: &[(usize, Stat)]) {
        for &(file, stat) in chunk {
            if let Some(slot) = self.stats.get_mut(file)
                && slot.is_none()
            {
                *slot = Some(stat);
                self.stats_pending -= 1;
            }
        }
        self.recompute_totals();
    }

    fn recompute_totals(&mut self) {
        self.totals.iter_mut().for_each(|t| *t = (0, 0, false));
        // Files first, then propagate to ancestors.
        for (i, n) in self.tree.nodes.iter().enumerate() {
            let Some(file) = n.file else { continue };
            let Some(Some(Stat::Lines { added, removed })) = self.stats.get(file) else {
                continue;
            };
            let mut cur = Some(i);
            while let Some(c) = cur {
                let t = &mut self.totals[c];
                t.0 += added;
                t.1 += removed;
                t.2 = true;
                cur = self.tree.nodes[c].parent;
            }
        }
    }

    /// `Some((added, removed))` for a node, `None` when unknown (pending or binary).
    pub fn node_total(&self, node: usize) -> Option<(u32, u32)> {
        let n = &self.tree.nodes[node];
        match n.file {
            Some(file) => match self.stats.get(file).copied().flatten() {
                Some(Stat::Lines { added, removed }) => Some((added, removed)),
                _ => None,
            },
            None => self.totals.get(node).filter(|t| t.2).map(|t| (t.0, t.1)),
        }
    }

    /// Whole-set totals.
    pub fn total(&self) -> (u32, u32) {
        self.stats
            .iter()
            .flatten()
            .fold((0, 0), |(a, r), s| match s {
                Stat::Lines { added, removed } => (a + added, r + removed),
                Stat::Opaque => (a, r),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::ChangeKind;

    #[test]
    fn folder_checks_follow_descendants_and_mixed_click_selects_all() {
        let mut cs = ChangeSet::new(1, None, ObjectId::null(gix::hash::Kind::Sha1));
        cs.set_tree(Ok(TreeDiff {
            files: ["src/a.rs", "src/b.rs", "other.txt"]
                .map(|path| FileChange {
                    worktree: true,
                    remote: None,
                    path: path.into(),
                    old_path: None,
                    kind: ChangeKind::Modified,
                    old: None,
                    new: None,
                })
                .into(),
        }));
        let folder = cs.tree.nodes.iter().position(|n| n.name == "src").unwrap();
        let first = cs.tree.nodes.iter().position(|n| n.name == "a.rs").unwrap();
        assert_eq!(cs.check_state(folder), None);
        cs.enable_checks();
        assert_eq!(cs.check_state(folder), Some(CheckState::Checked));
        cs.toggle_checked(first);
        assert_eq!(cs.check_state(first), Some(CheckState::Unchecked));
        assert_eq!(cs.check_state(folder), Some(CheckState::Mixed));
        assert_eq!(cs.checked_count(), 2);
        cs.toggle_checked(folder);
        assert_eq!(cs.check_state(folder), Some(CheckState::Checked));
        assert_eq!(cs.checked_count(), 3);
        cs.toggle_checked(folder);
        assert_eq!(cs.check_state(folder), Some(CheckState::Unchecked));
        assert_eq!(cs.checked_count(), 1, "unrelated file stays selected");
        cs.set_all_checked(true);
        assert_eq!(cs.checked_count(), 3);
        cs.set_all_checked(false);
        assert_eq!(cs.checked_count(), 0);
    }

    #[test]
    fn totals_roll_up_to_folders() {
        let change = |p: &str| FileChange {
            worktree: false,
            remote: None,
            path: p.to_string(),
            old_path: None,
            kind: ChangeKind::Modified,
            old: None,
            new: None,
        };
        let mut cs = ChangeSet::new(1, None, ObjectId::null(gix::hash::Kind::Sha1));
        cs.set_tree(Ok(TreeDiff {
            files: vec![change("src/a.rs"), change("src/b.rs"), change("img.png")],
        }));
        assert!(cs.wants_stats());
        cs.apply_stats(&[
            (
                0,
                Stat::Lines {
                    added: 5,
                    removed: 1,
                },
            ),
            (2, Stat::Opaque),
        ]);
        assert_eq!(cs.stats_pending, 1);
        let src = cs.tree.visible[0].node;
        assert_eq!(cs.node_total(src), Some((5, 1)));
        cs.apply_stats(&[(
            1,
            Stat::Lines {
                added: 2,
                removed: 2,
            },
        )]);
        assert_eq!(cs.node_total(src), Some((7, 3)));
        assert_eq!(cs.total(), (7, 3));
        let img = cs.tree.visible[3].node;
        assert_eq!(cs.node_total(img), None, "binary has no counts");
        assert!(!cs.wants_stats());
        // Duplicate delivery is ignored.
        cs.apply_stats(&[(
            1,
            Stat::Lines {
                added: 9,
                removed: 9,
            },
        )]);
        assert_eq!(cs.total(), (7, 3));
    }
}
