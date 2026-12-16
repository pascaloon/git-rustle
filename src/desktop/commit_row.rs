//! One commit-row renderer shared by the graph and workflow commit lists.
use super::*;

const SHA_WIDTH: f32 = 72.;
const AUTHOR_WIDTH: f32 = 150.;
const DATE_WIDTH: f32 = 62.;
pub(super) const HEIGHT: f32 = 36.;

pub(super) fn heading(graph_width: f32, compact: bool) -> Div {
    let label = |title: &'static str| {
        caption(title)
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .flex_shrink_0()
    };
    row()
        .h(px(34.))
        .pl_2()
        .pr(px(24.))
        .flex_shrink_0()
        .border_b_1()
        .border_color(rgb(palette().inspector_line))
        .child(
            div()
                .w(px(graph_width))
                .flex_shrink_0()
                .child(icon("graph").size(px(15.)).text_color(rgb(palette().muted))),
        )
        .child(label("Commit").w(px(SHA_WIDTH)))
        .child(label("Message").flex_1().min_w_0().truncate())
        .when(!compact, |s| {
            s.child(label("Author").w(px(AUTHOR_WIDTH)))
                .child(label("Date").w(px(DATE_WIDTH)).text_right())
        })
}

pub(super) fn working_tree() -> Div {
    row()
        .w(px(SHA_WIDTH))
        .gap_1()
        .flex_shrink_0()
        .text_size(px(12.))
        .child(
            icon("computer")
                .size(px(15.))
                .text_color(rgb(palette().accent)),
        )
        .child("Local")
}

impl Desktop {
    pub(super) fn empty_history(&self) -> Div {
        use crate::app::LoadState;
        let app = &self.engine.app;
        let (symbol, title, help) = if app.search.active() {
            if app.search.busy {
                ("search", "Searching commits…", "")
            } else if let Some(error) = app.search.result.as_ref().and_then(|s| s.error.as_deref())
            {
                ("shield-alert", "Couldn’t search commits", error)
            } else {
                (
                    "search",
                    "No matching commits",
                    "Try another search or press Esc to clear it.",
                )
            }
        } else {
            match &app.load {
                LoadState::Error(error) => {
                    ("shield-alert", "Couldn’t load history", error.as_str())
                }
                LoadState::Complete | LoadState::Cached => (
                    "graph",
                    "No commits yet",
                    "Changes in your working tree will appear here.",
                ),
                _ => ("history", "Loading history…", ""),
            }
        };
        column()
            .h_full()
            .items_center()
            .justify_center()
            .gap_2()
            .px_4()
            .child(icon(symbol).size(px(30.)).text_color(rgb(palette().muted)))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
            .when(!help.is_empty(), |s| {
                s.child(caption(help.to_owned()).text_center())
            })
    }

    pub(super) fn commit_row_shell(
        id: impl Into<ElementId>,
        selected: bool,
        compact: bool,
    ) -> Stateful<Div> {
        row()
            .id(id)
            .w_full()
            .h(px(if compact { 58. } else { HEIGHT }))
            .rounded(px(7.))
            .overflow_hidden()
            .px_2()
            .pr(px(if compact { 12. } else { 24. }))
            .gap_2()
            .bg(rgb(if selected {
                palette().selected
            } else {
                palette().bg
            }))
            .cursor_pointer()
            .hover(move |s| {
                s.bg(rgb(if selected {
                    palette().selected_hover
                } else {
                    palette().hover
                }))
            })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn commit_row_contents(
        &self,
        mut r: Stateful<Div>,
        id: gix::ObjectId,
        ghost: bool,
        subject: &str,
        author: &str,
        commit_time: i64,
        row_index: usize,
        compact: bool,
        hide_metadata: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let app = &self.engine.app;
        if compact {
            return r
                .child(
                    div()
                        .w(px(66.))
                        .flex_shrink_0()
                        .font_family("Cascadia Mono")
                        .text_size(px(12.))
                        .text_color(rgb(palette().accent))
                        .child(id.to_hex_with_len(8).to_string()),
                )
                .child(
                    column()
                        .flex_1()
                        .gap_1()
                        .overflow_hidden()
                        .child(div().text_ellipsis().child(subject.to_owned()))
                        .child(
                            row()
                                .text_size(px(11.))
                                .text_color(rgb(palette().muted))
                                .child(requests::avatar(self.avatars.image(&id), author, 18.))
                                .child(div().flex_1().text_ellipsis().child(author.to_owned()))
                                .child(crate::ui::time::format_relative(
                                    commit_time,
                                    crate::ui::time::now_unix(),
                                )),
                        ),
                );
        }
        let node_lane = if app.search.active() {
            app.search
                .result
                .as_ref()
                .and_then(|r| r.graph.get(row_index))
                .map_or(0, |row| row.1 as usize)
        } else {
            app.history_index(row_index)
                .and_then(|index| app.history.commits.get(index))
                .map_or(0, |record| record.node_lane as usize)
        };
        let on_path = self.graph_selected_path.node_on_path(row_index, node_lane);
        r = r.child(
            div()
                .w(px(SHA_WIDTH))
                .flex()
                .items_center()
                .relative()
                .children(self.graph_feature_probe(row_index, 0))
                .font_family("Cascadia Mono")
                .text_size(px(12.))
                .flex_shrink_0()
                .text_color(rgb(if ghost {
                    palette().muted
                } else {
                    palette().text
                }))
                .child(
                    div()
                        .when(on_path, |s| {
                            s.bg(rgba((palette().path_bg << 8) | 0x88))
                                .text_color(rgb(palette().accent_hover))
                                .rounded(px(5.))
                        })
                        .px_1()
                        .py(px(2.))
                        .child(self.matches.styled(id.to_hex_with_len(8).to_string())),
                ),
        );
        let mut middle = row()
            .relative()
            .children(self.graph_feature_probe(row_index, 1))
            .flex_1()
            .min_w_0()
            .overflow_hidden();
        let mut badges = row()
            .gap_1()
            .max_w(relative(0.58))
            .min_w_0()
            .overflow_hidden();
        let detached = app.head_id() == Some(id)
            && app
                .refs
                .as_ref()
                .is_some_and(|refs| refs.head_branch.is_none());
        if detached {
            badges = badges.child(
                row()
                    .id(("head-badge", row_index))
                    .relative()
                    .h(px(22.))
                    .gap_1()
                    .px_2()
                    .rounded(px(6.))
                    .flex_shrink_0()
                    .bg(rgb(palette().accent))
                    .text_color(rgb(palette().on_accent))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .children(self.filter_head_probe())
                    .children(self.graph_polish_checkout_probe("HEAD", true))
                    .child(
                        icon("head")
                            .size(px(14.))
                            .text_color(rgb(palette().on_accent)),
                    )
                    .child("HEAD")
                    .tooltip(|window, cx| {
                        gpui_component::tooltip::Tooltip::new("Detached HEAD · current checkout")
                            .build(window, cx)
                    }),
            );
        }
        let labels = app.labels.get(&id);
        if let Some(labels) = labels {
            for (label_index, label) in labels
                .iter()
                .filter(|label| label.name != "HEAD")
                .take(3)
                .enumerate()
            {
                let remote = label.kind == crate::git::RefKind::Remote;
                let current = !remote
                    && matches!(
                        label.kind,
                        crate::git::RefKind::Branch | crate::git::RefKind::Head
                    )
                    && app.head_id() == Some(id)
                    && app
                        .refs
                        .as_ref()
                        .and_then(|refs| refs.head_branch.as_deref())
                        == Some(label.name.as_str());
                let tag = label.kind == crate::git::RefKind::Tag;
                let color = if current {
                    palette().on_accent
                } else if remote {
                    palette().remote_text
                } else if tag {
                    palette().added
                } else {
                    palette().accent
                };
                badges = badges
                    .child(
                        row()
                            .id(("ref-badge", label_index))
                            .relative()
                            .tooltip({
                                let name = label.name.clone();
                                move |w, cx| {
                                    gpui_component::tooltip::Tooltip::new(name.clone()).build(w, cx)
                                }
                            })
                            .gap_1()
                            .rounded(px(6.))
                            .px(px(6.))
                            .h(px(22.))
                            .text_size(px(12.))
                            .flex_shrink_0()
                            .bg(rgb(if remote {
                                palette().remote_bg
                            } else if tag {
                                palette().added_bg
                            } else {
                                palette().selected
                            }))
                            .text_color(rgb(color))
                            .when(current, |badge| {
                                badge
                                    .px_2()
                                    .bg(rgb(palette().accent))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .children(self.filter_head_probe())
                                    .children(self.graph_polish_checkout_probe(&label.name, false))
                                    .children(self.graph_context_branch_probe(&label.name))
                                    .child(
                                        icon("head")
                                            .size(px(14.))
                                            .text_color(rgb(palette().on_accent)),
                                    )
                            })
                            .max_w(px(170.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .when(!remote && !current, |badge| {
                                badge.child(
                                    icon(if tag { "tag" } else { "branch" })
                                        .size(px(13.))
                                        .text_color(rgb(color)),
                                )
                            })
                            .when(remote, |badge| {
                                badge.child(
                                    div()
                                        .relative()
                                        .children(self.graph_polish_badge_probe(
                                            &label.name,
                                            label.remote_only,
                                        ))
                                        .child(
                                            icon(if label.remote_only {
                                                "cloud"
                                            } else {
                                                "computer"
                                            })
                                            .size(px(14.))
                                            .text_color(rgb(color)),
                                        ),
                                )
                            })
                            .child(div().min_w_0().truncate().child(if current {
                                gpui::StyledText::new(label.name.clone())
                            } else {
                                self.matches.styled(label.name.clone())
                            })),
                    )
                    .children(self.provider_badge(id, label.kind, &label.name, cx));
            }
        }
        if detached || labels.is_some() {
            middle = middle.child(badges);
        }
        let subject = SharedString::from(subject.to_owned());
        middle = middle.child(
            div()
                .flex_1()
                .min_w_0()
                .when(row_index == 1 && self.workspace_scenario(), |subject| {
                    subject.relative().children(self.workspace_subject_probe())
                })
                .truncate()
                .text_color(rgb(if ghost {
                    palette().muted
                } else {
                    palette().text
                }))
                .child(self.matches.styled(subject.clone()))
                .id(("commit-subject", row_index))
                .tooltip(move |w, cx| {
                    gpui_component::tooltip::Tooltip::new(subject.clone()).build(w, cx)
                }),
        );
        r = r.child(middle);
        if hide_metadata {
            return r;
        }
        r = r
            .child(
                row()
                    .w(px(AUTHOR_WIDTH))
                    .relative()
                    .children(self.graph_feature_probe(row_index, 2))
                    .flex_shrink_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(13.))
                    .text_color(rgb(palette().muted))
                    .child(requests::avatar(
                        self.avatars
                            .image(&id)
                            .or(self.avatars.scenario_image.as_ref()),
                        author,
                        22.,
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .text_ellipsis()
                            .child(self.matches.styled(author.to_owned())),
                    ),
            )
            .child(
                div()
                    .w(px(DATE_WIDTH))
                    .relative()
                    .children(self.graph_feature_probe(row_index, 3))
                    .flex_shrink_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_right()
                    .text_size(px(12.))
                    .text_color(rgb(palette().muted))
                    .child(crate::ui::time::format_relative(
                        commit_time,
                        crate::ui::time::now_unix(),
                    )),
            );

        r
    }

    pub(super) fn conflict_commit_row(
        &self,
        commit: &crate::git::operations::conflicts::Summary,
        selected: bool,
        side: usize,
        index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = commit.id;
        let parent = commit.parents.first().copied();
        self.commit_row_contents(
            Self::commit_row_shell(
                (
                    if side == 0 {
                        "incoming-commit"
                    } else {
                        "local-commit"
                    },
                    index,
                ),
                selected,
                true,
            ),
            id,
            false,
            &commit.subject,
            &commit.author_name,
            commit.commit_time,
            index,
            true,
            false,
            cx,
        )
        .on_click(
            cx.listener(move |v, _, window, cx| v.select_conflict_commit(id, parent, window, cx)),
        )
        .into_any_element()
    }

    pub(super) fn select_conflict_commit(
        &mut self,
        id: gix::ObjectId,
        parent: Option<gix::ObjectId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.engine.app.park_diff();
        self.engine.app.inspect_commit(Some((id, parent)));
        self.changed(cx);
        self.sync_inputs(window, cx);
    }

    pub(super) fn conflict_details(&self, cx: &mut Context<Self>) -> AnyElement {
        self.details_panel(true, false, cx)
    }
}
