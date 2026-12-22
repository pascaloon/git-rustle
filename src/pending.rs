//! Pending-change snapshots and the commit form. Git work runs in `git::worktree`.
use crate::diff::FileChange;
use gix::ObjectId;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub fingerprint: u64,
    pub stash_stamp: Option<u64>,
    pub head: Option<ObjectId>,
    pub branch: Option<String>,
    pub files: Vec<FileChange>,
    pub conflicts: bool,
}

#[derive(Debug, Clone)]
pub struct Request {
    pub head: Option<ObjectId>,
    pub branch: Option<String>,
    pub new_branch: String,
    pub description: String,
    pub files: Vec<FileChange>,
}

pub struct Pending {
    pub snapshot: Snapshot,
    pub known: bool,
    pub loading: bool,
    pub want_refresh: bool,
    pub busy: bool,
    pub request: Option<Request>,
    pub selected: bool,
    pub autofocus: bool,
    pub return_to_head: Option<ObjectId>,
    pub head_index: Option<usize>,
    pub searched: usize,
    pub description: String,
    pub checks: std::collections::HashMap<String, bool>,
    pub branch: String,
    pub status: String,
    pub error: bool,
}
impl Default for Pending {
    fn default() -> Self {
        Self {
            snapshot: Snapshot::default(),
            known: true,
            loading: false,
            want_refresh: false,
            busy: false,
            request: None,
            selected: false,
            autofocus: false,
            return_to_head: None,
            head_index: None,
            searched: 0,
            description: String::new(),
            checks: Default::default(),
            branch: String::new(),
            status: String::new(),
            error: false,
        }
    }
}
impl Pending {
    pub fn exists(&self) -> bool {
        !self.snapshot.files.is_empty()
    }
    pub fn row(&self) -> usize {
        self.head_index.unwrap_or(0)
    }
}
