//! The navigation and command bar share one backdrop. Only the work area scrolls.
use super::*;
use crate::appearance::ThemeChoice;

pub(super) fn backdrop() -> Background {
    let warm = match current_theme() {
        ThemeChoice::Dark => 0x4a3431,
        ThemeChoice::Light => 0xfadbc9,
    };
    linear_gradient(
        125.,
        linear_color_stop(rgb(palette().chrome), 0.),
        linear_color_stop(rgb(warm), 1.),
    )
}

// Hand the native hit tests to Windows so dragging, snapping and the
// close-request callback use the same paths as the system title bar.
fn drag_region() -> Div {
    div()
        .flex_1()
        .h_full()
        .window_control_area(WindowControlArea::Drag)
}

fn window_controls(maximized: bool) -> Div {
    row().gap_0().h_full().flex_shrink_0().children(
        [
            ("minimize", WindowControlArea::Min),
            (
                if maximized { "restore" } else { "maximize" },
                WindowControlArea::Max,
            ),
            ("close", WindowControlArea::Close),
        ]
        .into_iter()
        .map(|(symbol, area)| {
            row()
                .id(symbol)
                .h_full()
                .w(px(38.))
                .justify_center()
                .window_control_area(area)
                .hover(move |s| {
                    s.bg(rgb(match (symbol, current_theme()) {
                        ("close", ThemeChoice::Light) => 0xffb9bc,
                        ("close", ThemeChoice::Dark) => 0xb22935,
                        _ => palette().hover,
                    }))
                })
                .child(icon(symbol).size(px(16.)))
        }),
    )
}

impl Desktop {
    pub(super) fn current_tab(&self) -> Tab {
        let app = &self.engine.app;
        if self.composer.as_ref().is_some_and(|c| c.active) {
            Tab::Request
        } else if let Some(tab) = self.operations.tab {
            tab
        } else if self.cleanup.open {
            Tab::Cleanup
        } else if self.stashes.open {
            Tab::Stashes
        } else if app.settings.open {
            Tab::Settings
        } else if app.branches.open {
            Tab::Branches
        } else if matches!(app.mode, Mode::Diff(_)) {
            Tab::Diff
        } else {
            Tab::Graph
        }
    }

    pub(super) fn workspace_header(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let welcome = self.engine.landing() || self.workspaces.welcome;
        let compact = self.compact_workspace_graph(window);
        let (next, symbol, hint) = match current_theme() {
            ThemeChoice::Dark => (ThemeChoice::Light, "sun", "Switch to light theme"),
            ThemeChoice::Light => (ThemeChoice::Dark, "moon", "Switch to dark theme"),
        };
        let search = !welcome && self.current_tab() == Tab::Graph;
        row()
            .h(px(54.))
            .flex_shrink_0()
            .pl_3()
            .gap_2()
            .child(
                row()
                    .w(px(if self.sidebar_width() > 100. {
                        192.
                    } else {
                        76.
                    }))
                    .flex_shrink_0()
                    .gap_2()
                    .h_full()
                    .child(
                        row()
                            .window_control_area(WindowControlArea::Drag)
                            .flex_1()
                            .h_full()
                            .child(img("rustle/app-icon.png").size(px(24.)).flex_shrink_0())
                            .when(self.sidebar_width() > 100., |s| {
                                s.child(div().font_weight(FontWeight::SEMIBOLD).child("Git Rustle"))
                            }),
                    )
                    .child(
                        Button::new("toggle-sidebar")
                            .small()
                            .ghost()
                            .icon(gpui_component::Icon::default().path("rustle/sidebar"))
                            .tooltip(if self.sidebar_width() > 100. || self.workspaces.expanded {
                                "Collapse sidebar"
                            } else {
                                "Expand sidebar"
                            })
                            .on_click(cx.listener(|v, _, _, cx| v.toggle_sidebar(cx))),
                    ),
            )
            .when(!welcome, |s| {
                let path = self.engine.repository_path();
                let short = if path.chars().count() > if compact { 24 } else { 42 } {
                    self.engine
                        .repository_root()
                        .map(|p| {
                            format!(
                                "…\\{}\\{}",
                                workspace_view::checkout_parent(p),
                                workspace_view::repo_name(p)
                            )
                        })
                        .unwrap_or_default()
                } else {
                    path.clone()
                };
                s.child(
                    row()
                        .flex_1()
                        .overflow_hidden()
                        .gap_2()
                        .h_full()
                        .children(self.provider_icon())
                        .child(
                            column()
                                .flex_1()
                                .items_start()
                                .child(
                                    row()
                                        .w_full()
                                        .gap_0()
                                        .child(self.repository_title(cx))
                                        .child(drag_region()),
                                )
                                .child(
                                    caption(short)
                                        .id("repository-path")
                                        .window_control_area(WindowControlArea::Drag)
                                        .w_full()
                                        .truncate()
                                        .tooltip(move |w, cx| {
                                            gpui_component::tooltip::Tooltip::new(path.clone())
                                                .build(w, cx)
                                        }),
                                ),
                        ),
                )
            })
            .when(welcome, |s| s.child(drag_region()))
            .when(search, |s| s.child(self.search_box(compact, cx)))
            .child(
                Button::new("quick-commands")
                    .small()
                    .ghost()
                    .flex_shrink_0()
                    .icon(gpui_component::Icon::default().path("rustle/command"))
                    .when(!search, |button| button.label("Commands"))
                    .child(
                        caption("Ctrl+K")
                            .px_1()
                            .rounded_md()
                            .bg(rgb(palette().panel)),
                    )
                    .tooltip("Commands and repositories  ·  Ctrl+K")
                    .on_click(cx.listener(|v, _, window, cx| v.open_commands(window, cx))),
            )
            .child(
                row()
                    .flex_1()
                    .h_full()
                    .justify_end()
                    .gap_1()
                    .child(drag_region())
                    .when(!welcome, |r| {
                        r.child(self.button("explorer", "", Action::Explorer, cx))
                            .child(self.button("terminal", "", Action::Terminal, cx))
                            .child(toolbar_separator())
                    })
                    .child(
                        Button::new("quick-theme")
                            .small()
                            .ghost()
                            .icon(gpui_component::Icon::default().path(format!("rustle/{symbol}")))
                            .tooltip(hint)
                            .disabled(self.appearance.busy)
                            .on_click(
                                cx.listener(move |v, _, w, cx| v.set_appearance_theme(next, w, cx)),
                            ),
                    ),
            )
            .when(cfg!(target_os = "windows"), |s| {
                s.child(window_controls(window.is_maximized()))
            })
    }

    pub(super) fn navigation(&self, expanded: bool, cx: &Context<Self>) -> Div {
        let app = &self.engine.app;
        let p = palette();
        column()
            .gap(px(if self.workspaces.short { 2. } else { 4. }))
            .flex_shrink_0()
            .child(self.nav_entry(Tab::Graph, "graph", "Git Graph", p.accent, expanded, cx))
            .when(app.pending.exists(), |nav| {
                nav.child(self.changes_entry(expanded, cx))
            })
            .children(
                [
                    (Tab::Branches, "branch", "Branches", p.colors[1]),
                    (Tab::Stashes, "stash", "Stashes", p.colors[2]),
                    (Tab::Cleanup, "broom", "Cleanup", p.colors[3]),
                    (Tab::Request, "branch-add", "New PR / MR", p.colors[6]),
                    (Tab::Rebase, "graph", "Interactive rebase", p.colors[5]),
                    (Tab::Conflicts, "diff", "Conflicts", p.removed),
                    (Tab::Diff, "diff", "Diff", p.colors[8]),
                ]
                .into_iter()
                .filter(|(tab, ..)| match tab {
                    Tab::Diff => app.parked_diff.is_some() || matches!(app.mode, Mode::Diff(_)),
                    Tab::Request => self.composer.is_some(),
                    Tab::Rebase => {
                        self.operations.rebase_open || self.engine.operations.interactive_rebase
                    }
                    Tab::Conflicts => self.engine.operations.conflict.is_some(),
                    _ => true,
                })
                .map(|(tab, name, label, tint)| {
                    self.nav_entry(tab, name, label, tint, expanded, cx)
                }),
            )
    }

    fn changes_entry(&self, expanded: bool, cx: &Context<Self>) -> Stateful<Div> {
        let count = self.engine.app.pending.snapshot.files.len();
        let p = palette();
        row()
            .id("local-changes")
            .relative()
            .children(self.workspace_changes_probe())
            .h(px(if self.workspaces.short { 31. } else { 35. }))
            .gap_0()
            .flex_shrink_0()
            .rounded_lg()
            .cursor_pointer()
            .hover(|s| s.bg(rgb(p.hover)))
            .child(
                row()
                    .w(px(42.))
                    .justify_center()
                    .child(icon("file-text").size(px(17.)).text_color(rgb(p.warning))),
            )
            .when(expanded, |r| {
                r.child(div().flex_1().child("Changes")).child(
                    div()
                        .mr_2()
                        .px_2()
                        .rounded_full()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.accent))
                        .bg(rgb(p.selected))
                        .child(count.to_string()),
                )
            })
            .tooltip(move |w, cx| {
                gpui_component::tooltip::Tooltip::new(format!(
                    "Review and commit local changes ({count})  ·  Ctrl+4"
                ))
                .build(w, cx)
            })
            .on_click(cx.listener(|v, _, w, cx| v.show_changes(w, cx)))
    }

    pub(super) fn settings_entry(&self, expanded: bool, cx: &Context<Self>) -> Stateful<Div> {
        self.nav_entry(
            Tab::Settings,
            "settings",
            "Settings",
            palette().text,
            expanded,
            cx,
        )
    }

    fn nav_entry(
        &self,
        tab: Tab,
        name: &'static str,
        label: &'static str,
        tint: u32,
        expanded: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = palette();
        let active = !self.workspaces.welcome && self.current_tab() == tab;
        row()
            .id(("tab", tab as usize))
            .h(px(if self.workspaces.short { 31. } else { 35. }))
            .gap_0()
            .flex_shrink_0()
            .rounded_lg()
            .cursor_pointer()
            .when(active, |s| {
                s.bg(rgb(p.surface)).font_weight(FontWeight::SEMIBOLD)
            })
            .hover(move |s| s.bg(rgb(if active { p.surface } else { p.hover })))
            .child(
                row()
                    .w(px(42.))
                    .justify_center()
                    .child(icon(name).size(px(17.)).text_color(rgb(tint))),
            )
            .when(expanded, |s| s.child(label))
            .tooltip(move |w, cx| {
                let hint = match tab {
                    Tab::Graph => "Git Graph  ·  Ctrl+1",
                    Tab::Branches => "Branches  ·  Ctrl+2",
                    Tab::Stashes => "Stashes  ·  Ctrl+3",
                    Tab::Settings => "Settings  ·  Ctrl+,",
                    Tab::Cleanup => "Review branches and tags for cleanup",
                    _ => label,
                };
                gpui_component::tooltip::Tooltip::new(hint).build(w, cx)
            })
            .on_click(cx.listener(move |v, _, w, cx| {
                v.workspaces.welcome = false;
                v.action(Action::Tab(tab), w, cx)
            }))
    }
}
