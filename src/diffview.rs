//! Diff state shared by the desktop view and background workers.

use gix::ObjectId;

use crate::diff::changes::ChangeSet;
use crate::diff::filetree::TreeCursor;
use crate::diff::{FileChange, FileDiff, TreeDiff};
/// Work for the diff thread.
#[derive(Debug)]
pub enum DiffReq {
    Tree {
        key: u32,
        old: Option<ObjectId>,
        new: ObjectId,
        remote: Option<crate::remote::Remote>,
        old_remote: Option<crate::remote::Remote>,
        compare: bool,
    },
    File {
        view: u32,
        seq: u32,
        file: usize,
        change: FileChange,
    },
}

impl DiffReq {
    pub fn tree(changes: &ChangeSet) -> Self {
        let source = changes.remote_source.as_deref();
        Self::Tree {
            key: changes.key,
            old: changes.old,
            new: changes.new,
            remote: source.map(|s| s.remote.clone()),
            old_remote: source.and_then(|s| s.old_remote.clone()),
            compare: source.is_some_and(|s| s.compare),
        }
    }
}

pub struct DiffView {
    pub id: u32,
    pub changes: ChangeSet,
    pub cursor: TreeCursor,

    /// Change shown in the main panel.
    pub current: Option<usize>,
    pub diff: Option<FileDiff>,
    pub diff_for: Option<usize>,
    req_seq: u32,
    requested_for: Option<usize>,
}

impl DiffView {
    /// Open a view over `changes`, which may already be loaded (handed over
    /// from the details panel together with its cursor).
    pub fn new(id: u32, changes: ChangeSet, cursor: Option<TreeCursor>) -> Self {
        let mut v = DiffView {
            id,
            changes,
            cursor: cursor.unwrap_or_default(),
            current: None,
            diff: None,
            diff_for: None,
            req_seq: 0,
            requested_for: None,
        };
        if v.changes.loaded {
            v.cursor.clamp(&v.changes.tree);
            v.current = v
                .cursor
                .file(&v.changes.tree)
                .or_else(|| v.cursor.first_file(&v.changes.tree));
        }
        v
    }

    /// Requests that should be sent to the diff worker now.
    pub fn pending(&mut self) -> Vec<DiffReq> {
        let mut out = Vec::new();
        if !self.changes.requested {
            self.changes.requested = true;
            out.push(DiffReq::tree(&self.changes));
        }
        if let Some(cur) = self.current
            && self.diff_for != Some(cur)
            && self.requested_for != Some(cur)
            && let Some(change) = self.changes.files.get(cur)
        {
            self.req_seq += 1;
            self.requested_for = Some(cur);
            out.push(DiffReq::File {
                view: self.id,
                seq: self.req_seq,
                file: cur,
                change: change.clone(),
            });
        }
        out
    }

    pub fn set_tree(&mut self, result: Result<TreeDiff, String>) {
        self.changes.set_tree(result);
        self.cursor = TreeCursor::default();
        self.current = self.cursor.first_file(&self.changes.tree);
    }

    pub fn set_file_diff(&mut self, seq: u32, file: usize, result: Result<FileDiff, String>) {
        if seq != self.req_seq {
            return; // superseded
        }
        self.requested_for = None;
        if self.current != Some(file) {
            return;
        }
        self.diff_for = Some(file);
        self.diff = Some(match result {
            Ok(d) => d,
            Err(e) => FileDiff::message(format!("error: {e}")),
        });
    }

    pub fn set_syntax(
        &mut self,
        seq: u32,
        file: usize,
        syntax: std::sync::Arc<crate::diff::syntax::Syntax>,
    ) -> bool {
        if seq != self.req_seq || self.current != Some(file) || self.diff_for != Some(file) {
            return false;
        }
        let Some(diff) = &mut self.diff else {
            return false;
        };
        diff.syntax = Some(syntax);
        true
    }

    pub fn current_change(&self) -> Option<&FileChange> {
        self.current.and_then(|i| self.changes.files.get(i))
    }

    pub fn show(&mut self, file: Option<usize>) {
        if let Some(file) = file
            && self.current != Some(file)
        {
            self.current = Some(file);
            self.diff = None;
            self.diff_for = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::ChangeKind;

    fn id(b: u8) -> ObjectId {
        ObjectId::from_bytes_or_panic(&[b; 20])
    }

    fn change(path: &str) -> FileChange {
        FileChange {
            worktree: false,
            remote: None,
            path: path.to_string(),
            old_path: None,
            kind: ChangeKind::Modified,
            old: None,
            new: None,
        }
    }

    fn view() -> DiffView {
        let mut v = DiffView::new(1, ChangeSet::new(7, Some(id(1)), id(2)), None);
        let reqs = v.pending();
        assert!(matches!(reqs.as_slice(), [DiffReq::Tree { key: 7, .. }]));
        v.set_tree(Ok(TreeDiff {
            files: vec![change("src/a.rs"), change("src/b.rs"), change("top.rs")],
        }));
        v
    }

    #[test]
    fn first_file_is_shown_and_requested_once() {
        let mut v = view();
        // Visible: src, a.rs, b.rs, top.rs → first file is a.rs (index 0).
        assert_eq!(v.cursor.sel, 1);
        assert_eq!(v.current, Some(0));
        let reqs = v.pending();
        assert!(matches!(
            reqs.as_slice(),
            [DiffReq::File {
                file: 0,
                seq: 1,
                ..
            }]
        ));
        assert!(
            v.pending().is_empty(),
            "no duplicate request while in flight"
        );
        v.set_file_diff(1, 0, Ok(FileDiff::message("x".into())));
        assert_eq!(v.diff_for, Some(0));
        assert!(v.pending().is_empty());
    }

    #[test]
    fn stale_results_are_dropped() {
        let mut v = view();
        v.pending();
        v.show(Some(1));
        assert_eq!(v.current, Some(1));
        let reqs = v.pending();
        assert!(matches!(
            reqs.as_slice(),
            [DiffReq::File {
                file: 1,
                seq: 2,
                ..
            }]
        ));
        v.set_file_diff(1, 0, Ok(FileDiff::message("old".into())));
        assert!(v.diff.is_none());
        v.set_file_diff(2, 1, Ok(FileDiff::message("new".into())));
        assert_eq!(v.diff_for, Some(1));
    }

    #[test]
    fn late_syntax_cannot_color_another_file() {
        let mut v = view();
        v.pending();
        v.set_file_diff(1, 0, Ok(crate::diff::sidebyside::build(b"", b"fn a() {}")));
        assert!(!v.set_syntax(0, 0, Default::default()));
        assert!(!v.set_syntax(1, 1, Default::default()));
        assert!(v.diff.as_ref().unwrap().syntax.is_none());
        assert!(v.set_syntax(1, 0, Default::default()));
        v.show(Some(1));
        v.pending();
        assert!(!v.set_syntax(1, 0, Default::default()));
        assert!(v.diff.is_none());
    }

    #[test]
    fn preloaded_changes_open_at_the_cursor() {
        let mut cs = ChangeSet::new(3, Some(id(1)), id(2));
        cs.requested = true;
        cs.set_tree(Ok(TreeDiff {
            files: vec![change("src/a.rs"), change("src/b.rs"), change("top.rs")],
        }));
        let cursor = TreeCursor { sel: 3 };
        let mut v = DiffView::new(2, cs, Some(cursor));
        assert_eq!(v.current, Some(2), "top.rs under the cursor");
        let reqs = v.pending();
        assert!(
            matches!(reqs.as_slice(), [DiffReq::File { file: 2, .. }]),
            "no tree request"
        );
    }
}
