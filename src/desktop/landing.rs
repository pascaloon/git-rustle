//! The welcome screen deliberately does no repository probing while rendering.
use super::*;

impl Desktop {
    pub(super) fn pick_directory(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.picking_directory || self.workspaces.opening {
            return;
        }
        self.picking_directory = true;
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open repository".into()),
        });
        cx.spawn_in(window, async move |view, cx| {
            let result = paths.await;
            let _ = view.update_in(cx, |v, window, cx| {
                v.picking_directory = false;
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.into_iter().next() {
                            v.open_repository(path, workspace_view::Open::Folder, window, cx);
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => v.notice = "Unable to open the folder picker. Please try again.".into(),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn landing_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        if self.scenario_started
            && !self.scenario_presented
            && !self.engine.recents_loading
            && self.scenario.as_deref() == Some("landing-forget")
        {
            let weak = cx.entity().downgrade();
            window.on_next_frame(move |_, cx| {
                let _ = weak.update(cx, |v, _| {
                    v.scenario_presented = true;
                    v.engine.mark("forget repository frame");
                });
            });
        }
        if self.engine.landing() && !self.engine.has_presented() {
            let weak = cx.entity().downgrade();
            window.on_next_frame(move |_, cx| {
                let _ = weak.update(cx, |v, cx| {
                    v.engine.mark("landing frame");
                    v.engine.presented();
                    cx.notify();
                });
            });
        }
        let loading = self.workspaces.opening;
        column()
            .flex_1()
            .min_w_0()
            .h_full()
            .items_center()
            .text_color(rgb(palette().text))
            .text_size(px(14.))
            .p_6()
            .child(
                column()
                    .w(px(760.))
                    .max_w_full()
                    .h_full()
                    .gap_4()
                    .pt(px(if window.viewport_size().height >= px(760.) {
                        48.
                    } else {
                        4.
                    }))
                    .child(
                        row()
                            .relative()
                            .flex_shrink_0()
                            .h(px(166.))
                            .w_full()
                            .overflow_hidden()
                            .rounded_xl()
                            .bg(linear_gradient(
                                112.,
                                linear_color_stop(rgb(palette().panel), 0.),
                                linear_color_stop(rgb(palette().selected), 1.),
                            ))
                            .children(
                                [
                                    ("fork", palette().colors[2]),
                                    ("topic", palette().colors[1]),
                                    ("trunk", palette().accent),
                                ]
                                .into_iter()
                                .map(|(id, color)| {
                                    svg()
                                        .path(format!("rustle/{id}"))
                                        .absolute()
                                        .top(px(11.))
                                        .right_0()
                                        .w(px(384.))
                                        .h(px(144.))
                                        .text_color(rgb(color))
                                }),
                            )
                            .child(self.repository_actions(loading, cx)),
                    )
                    .when(!self.notice.is_empty(), |s| {
                        s.child(caption(self.notice.clone()).text_color(rgb(palette().removed)))
                    })
                    .child(self.recent_repositories(loading, cx)),
            )
    }

    fn repository_actions(&self, loading: bool, cx: &Context<Self>) -> Div {
        let disabled = loading || self.picking_directory;
        let open = Button::new("open-directory")
            .icon(gpui_component::Icon::default().path("rustle/folder"))
            .tooltip("Open a local Git repository  ·  Ctrl+O")
            .label(if loading {
                "Opening…"
            } else {
                "Open repository"
            })
            .disabled(disabled)
            .on_click(cx.listener(|v, _, w, cx| v.pick_directory(w, cx)));
        let body = column().pl_6().w(px(370.)).items_start().gap_2();
        let Some(root) = self.engine.repository_root() else {
            return body
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(27.))
                        .child("Repositories"),
                )
                .child(row().child(open.primary()).child(caption("Ctrl+O")));
        };
        let app = &self.engine.app;
        let branch = app
            .refs
            .as_ref()
            .and_then(|r| r.head_branch.as_deref())
            .unwrap_or("HEAD");
        let count = app.pending.snapshot.files.len();
        let state = if app.pending.error && count == 0 {
            "Status unavailable".into()
        } else if !app.pending.known {
            "Checking changes…".into()
        } else {
            match count {
                0 => "Working tree clean".into(),
                1 => "1 changed file".into(),
                _ => format!("{count} changed files"),
            }
        };
        let path = crate::recent::display_path(root);
        let mut title = workspace_view::repo_name(root);
        if self.engine.recents.iter().any(|recent| {
            recent.file_name() == root.file_name() && !crate::recent::same(recent, root)
        }) {
            title.push_str("  ·  ");
            title.push_str(&workspace_view::checkout_parent(root));
        }
        body.child(
            row()
                .w_full()
                .child(
                    div()
                        .id("resume-title")
                        .text_size(px(23.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_ellipsis()
                        .child(title)
                        .tooltip(move |w, cx| {
                            gpui_component::tooltip::Tooltip::new(path.clone()).build(w, cx)
                        }),
                )
                .child(self.pin_button("resume-pin", root, cx)),
        )
        .child(
            row()
                .gap_1()
                .child(
                    icon("branch")
                        .size(px(14.))
                        .text_color(rgb(palette().muted)),
                )
                .child(caption(branch.to_owned()).max_w(px(160.)).text_ellipsis())
                .child(caption("·"))
                .child(caption(state)),
        )
        .child(
            row()
                .pt_1()
                .child(
                    div()
                        .relative()
                        .children(self.workspace_resume_probe())
                        .child(
                            Button::new("resume-workspace")
                                .primary()
                                .icon(gpui_component::Icon::default().path("rustle/back"))
                                .label("Resume")
                                .tooltip("Return to your current view  ·  Esc")
                                .disabled(disabled)
                                .on_click(cx.listener(|v, _, _, cx| v.resume_repository(cx))),
                        ),
                )
                .child(open),
        )
    }

    fn recent_repositories(&self, loading: bool, cx: &mut Context<Self>) -> Div {
        column()
            .flex_1()
            .relative()
            .children(self.workspace_recent_probe())
            .gap_2()
            .child(
                row()
                    .h(px(32.))
                    .child(icon("history").text_color(rgb(palette().muted)))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Recently opened"),
                    )
                    .child(div().flex_1())
                    .when(!self.engine.recents.is_empty() || self.workspaces.store.pins().next().is_some(), |r| {
                        r.child(
                            Button::new("find-repository")
                                .small()
                                .ghost()
                                .icon(gpui_component::Icon::default().path("rustle/search"))
                                .label("Find repository")
                                .child(caption("Ctrl+P").px_1().rounded_md().bg(rgb(palette().panel)))
                                .disabled(loading || self.picking_directory || self.repository_switch_busy())
                                .tooltip("Search pinned and recent repositories by name or path  ·  Ctrl+P")
                                .on_click(cx.listener(|v, _, w, cx| v.open_repository_commands(w, cx))),
                        )
                    }),
            )
            .when(self.engine.recents_loading, |s| {
                s.child(caption("Loading recent repositories…"))
            })
            .when(!self.engine.recents_error.is_empty(), |s| {
                s.child(
                    div()
                        .text_color(rgb(palette().removed))
                        .child(self.engine.recents_error.clone()),
                )
            })
            .when(
                !self.engine.recents_loading && self.engine.recents.is_empty(),
                |s| {
                    s.child(
                        column()
                            .items_center()
                            .gap_2()
                            .py_6()
                            .rounded_lg()
                            .bg(rgb(palette().panel))
                            .child(
                                icon("project-folder")
                                    .size(px(32.))
                                    .text_color(rgb(palette().warning)),
                            )
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("No recent repositories"),
                            )
                            .child(caption(
                                "Open a local Git folder to see its history and working tree here.",
                            )),
                    )
                },
            )
            .child(
                column()
                    .id("recent-repositories")
                    .flex_1()
                    .overflow_y_scroll()
                    .gap_1()
                    .children(self.engine.recents.iter().enumerate().map(|(i, path)| {
                        let open_path = path.clone();
                        let forget_path = path.clone();
                        let name = workspace_view::repo_name(path);
                        let active = self
                            .engine
                            .repository_root()
                            .is_some_and(|root| crate::recent::same(root, path));
                        row()
                            .flex_shrink_0()
                            .gap_1()
                            .rounded_lg()
                            .bg(rgb(palette().panel))
                            .pr_2()
                            .child(
                                row()
                                    .id(("recent-open", i))
                                    .flex_1()
                                    .h(px(58.))
                                    .px_3()
                                    .rounded_md()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(palette().hover)))
                                    .tooltip({
                                        let path = crate::recent::display_path(path);
                                        move |window, cx| {
                                            gpui_component::tooltip::Tooltip::new(path.clone())
                                                .build(window, cx)
                                        }
                                    })
                                    .child(
                                        icon("project-folder")
                                            .size(px(22.))
                                            .text_color(rgb(palette().warning)),
                                    )
                                    .child(
                                        column()
                                            .flex_1()
                                            .overflow_hidden()
                                            .child(
                                                row()
                                                    .child(
                                                        div()
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_ellipsis()
                                                            .child(name),
                                                    )
                                                    .when(active, |r| {
                                                        r.child(
                                                            caption("Current")
                                                                .px_2()
                                                                .rounded_full()
                                                                .text_color(rgb(palette().accent))
                                                                .bg(rgb(palette().selected)),
                                                        )
                                                    }),
                                            )
                                            .child(
                                                caption(crate::recent::display_path(path))
                                                    .truncate(),
                                            ),
                                    )
                                    .on_click(cx.listener(move |v, _, window, cx| {
                                        if !v.picking_directory && !loading {
                                            v.open_repository(
                                                open_path.clone(),
                                                workspace_view::Open::Folder,
                                                window,
                                                cx,
                                            );
                                        }
                                    })),
                            )
                            .child(self.pin_button(("recent-pin", i), path, cx))
                            .child(
                                Button::new(("recent-forget", i))
                                    .small()
                                    .ghost()
                                    .icon(gpui_component::Icon::default().path("rustle/close"))
                                    .tooltip("Remove from Recents. Files and pins stay in place.")
                                    .disabled(loading || self.engine.recents_loading)
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        v.engine.forget_repository(forget_path.clone());
                                        cx.notify();
                                    })),
                            )
                    })),
            )
    }
}
