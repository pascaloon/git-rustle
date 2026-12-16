//! The pending inspector and keyboard shortcut share a single submit guard.
//! The worker still verifies HEAD, ref names and the index against Git.
use super::*;

impl Desktop {
    pub(super) fn commit_blocker(&self) -> Option<&'static str> {
        let app = &self.engine.app;
        let pending = &app.pending;
        if !pending.selected || !matches!(app.mode, Mode::Graph) || app.inspected_id().is_some() {
            return Some("Select pending changes first");
        }
        if pending.busy || pending.request.is_some() {
            return Some("Committing changes…");
        }
        if self.discard_batch.is_some() || self.pending_discard.is_some() {
            return Some("Cancel discard before committing");
        }
        if pending.snapshot.conflicts || self.engine.operations.conflict.is_some() {
            return Some("Resolve conflicts before committing");
        }
        if self.engine.operation_busy
            || self.engine.repository_edit_busy
            || app.branches.busy
            || app.checkout_request.is_some()
            || self.external_merge_busy()
        {
            return Some("Waiting for the current Git operation");
        }
        // A two-second background poll may be in flight even when the current
        // selection is usable. The commit worker checks HEAD and the index.
        if !pending.known {
            return Some("Refreshing changes…");
        }
        if app
            .active_changes()
            .is_none_or(|cs| cs.checked_count() == 0)
        {
            return Some("Select at least one file");
        }
        let branch = pending.branch.value.trim();
        if !branch.is_empty() {
            if pending.snapshot.branch.as_deref() == Some(branch) {
                return Some("Clear the branch field to use this branch");
            }
            if branch.starts_with('-')
                || branch == "HEAD"
                || gix::validate::reference::name_partial(branch.into()).is_err()
            {
                return Some("Choose a valid new branch name");
            }
        }
        if pending.description.value.trim().is_empty() {
            return Some("Enter a commit message");
        }
        None
    }

    pub(super) fn commit_checked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.commit_blocker().is_none() {
            self.action(Action::Commit, window, cx);
        }
    }

    pub(super) fn commit_form(&self, compact: bool, cx: &Context<Self>) -> Div {
        let app = &self.engine.app;
        let pending = &app.pending;
        let count = app.active_changes().map_or(0, |cs| cs.checked_count());
        let reason = self.commit_blocker();
        let busy = pending.busy || pending.request.is_some();
        let branch = pending.branch.value.trim();
        let detached = branch.is_empty() && pending.snapshot.branch.is_none();
        let target = if !branch.is_empty() {
            format!("Create {branch}")
        } else if let Some(name) = &pending.snapshot.branch {
            format!("On {name}")
        } else {
            "Detached HEAD".into()
        };
        let target_color = if detached {
            palette().warning
        } else {
            palette().text
        };
        let label = match count {
            _ if busy => "Committing…".into(),
            0 => "Commit".into(),
            1 => "Commit 1 file".into(),
            n => format!("Commit {n} files"),
        };
        let feedback = if pending.error
            || (!pending.status.is_empty() && !busy && pending.description.value.is_empty())
        {
            pending.status.lines().next().unwrap_or_default()
        } else {
            ""
        };
        column()
            .px_3()
            .py_2()
            .gap_2()
            .flex_shrink_0()
            .child(
                row()
                    .gap_1()
                    .child(icon("commit").size(px(19.)).text_color(rgb(palette().accent)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(15.))
                            .child("Commit changes"),
                    )
                    .child(self.button("inspect-pending", "View diff", Action::Diff, cx))
                    .child(self.ai_button("ai-commit", "Draft a message for the selected files", crate::ai::Task::Commit, cx)),
            )
            .child(
                themed_input(&self.description)
                    .disabled(busy)
                    .h(px(if compact { 78. } else { 114. })),
            )
            .child(
                themed_input(&self.new_branch)
                    .prefix(icon("branch-add").text_color(rgb(palette().muted)))
                    .disabled(busy),
            )
            .child(
                row()
                    .gap_1()
                    .child(icon("branch").text_color(rgb(target_color)))
                    .child(
                        div().id("commit-target")
                            .flex_1().min_w_0().truncate()
                            .text_size(px(13.)).text_color(rgb(target_color))
                            .child(target.clone())
                            .tooltip(move |w, cx| {
                                gpui_component::tooltip::Tooltip::new(if detached {
                                    "Enter a new branch name to keep this commit on a branch".into()
                                } else { target.clone() }).build(w,cx)
                            }),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_shrink_0()
                            .children(self.graph_feature_probe(0, if reason.is_some() { 17 } else { 18 }))
                            .child(
                                Button::new("commit")
                                    .primary()
                                    .label(label)
                                    .disabled(reason.is_some())
                                    .tooltip(reason.unwrap_or("Commit selected files (Ctrl+Enter)"))
                                    .on_click(cx.listener(|v, _, window, cx| v.commit_checked(window, cx))),
                            ),
                    ),
            )
            .child(
                row()
                    .h(px(20.))
                    .gap_1()
                    .child(caption(reason.unwrap_or("Commit with Ctrl+Enter")).flex_1().min_w_0().truncate())
                    .child(help_icon("commit-files-help", "Commits the entire working copy of each checked file, including unstaged edits. Unchecked files keep their staged and unstaged changes.")),
            )
            .when(!feedback.is_empty(), |s| {
                s.child(
                    row().id("commit-feedback")
                        .h(px(26.)).gap_1()
                        .child(caption(feedback.to_owned()).flex_1().min_w_0().truncate()
                            .text_color(rgb(if pending.error { palette().removed } else { palette().added })))
                        .when(pending.error, |s| s
                            .cursor_pointer()
                            .child(caption("Details"))
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.toggle_status_panel(status::Panel::Details);
                                cx.notify();
                            }))),
                )
            })
    }
}
