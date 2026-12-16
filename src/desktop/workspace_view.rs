use super::*;
use crate::{
    engine::OpenedDirectory,
    recent::{display_path, path_key, same},
    workspaces::{self, Change, Store},
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

mod groups;
mod scenario;

pub(super) const RAIL_WIDTH: f32 = 52.;
const DOCKED_WIDTH: f32 = 212.;
const EXPANDED_WIDTH: f32 = 244.;

#[derive(Clone, Copy)]
pub(super) enum Open {
    Folder,
    Pinned,
}

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
enum SidebarControl {
    Repositories,
    Open(usize),
    Unpin(usize),
    Move(usize),
    Edit(u64),
    NewGroup,
}

impl SidebarControl {
    fn id(self) -> ElementId {
        match self {
            Self::Repositories => "workspace-repositories".into(),
            Self::Open(index) => ("workspace-open-pin", index).into(),
            Self::Unpin(index) => ("workspace-unpin", index).into(),
            Self::Move(index) => ("workspace-move", index).into(),
            Self::Edit(id) => ("workspace-group", id).into(),
            Self::NewGroup => "workspace-new-group".into(),
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    pub(super) store: Store,
    loaded: bool,
    pub(super) saving: bool,
    pub(super) opening: bool,
    pub(super) welcome: bool,
    pub(super) expanded: bool,
    docked: bool,
    collapsed: bool,
    pub(super) short: bool,
    wide: bool,
    header_hovered: bool,
    window_hovered: bool,
    drafts: HashMap<String, crate::update::CommitDraft>,
    scenario: scenario::State,
    group_dialog: Option<groups::Dialog>,
}

impl Desktop {
    pub(super) fn load_workspaces(cx: &mut Context<Self>) {
        cx.spawn(async |view, cx| {
            let result = cx
                .background_executor()
                .spawn(async { workspaces::file().and_then(|path| Store::load(&path)) })
                .await;
            let _ = view.update(cx, |v, cx| {
                match result {
                    Ok(store) => v.workspaces.store = store,
                    Err(error) => v.notice = format!("Unable to load pinned repositories: {error}"),
                }
                v.workspaces.loaded = true;
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn repository_switch_busy(&self) -> bool {
        self.engine.switching_blocked()
            || self.external_merge_busy()
            || self
                .composer
                .as_ref()
                .is_some_and(|composer| composer.busy())
    }

    pub(super) fn open_repository(
        &mut self,
        path: PathBuf,
        open: Open,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.workspaces.opening || self.picking_directory {
            return;
        }
        if self
            .engine
            .repository_root()
            .is_some_and(|root| same(root, &path))
        {
            self.resume_repository(cx);
            return;
        }
        if self.repository_switch_busy() {
            self.notice = "Wait for the active operation before switching repositories.".into();
            cx.notify();
            return;
        }
        let start = Instant::now();
        self.workspaces.opening = true;
        self.notice.clear();
        cx.spawn_in(window, async move |view, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    OpenedDirectory::read(&path, matches!(open, Open::Pinned))
                        .map_err(|error| format!("Unable to open {}: {error}", display_path(&path)))
                })
                .await;
            let _ = view.update_in(cx, |v, window, cx| {
                v.workspaces.opening = false;
                match result {
                    Ok(directory) if !v.repository_switch_busy() => {
                        if v.engine
                            .repository_root()
                            .is_none_or(|root| !same(root, directory.root()))
                        {
                            v.switch_repository(directory, start, window, cx);
                        }
                        v.workspaces.welcome = false;
                    }
                    Ok(_) => {
                        v.notice =
                            "Wait for the active operation before switching repositories.".into()
                    }
                    Err(error) => v.notice = error,
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn switch_repository(
        &mut self,
        directory: OpenedDirectory,
        start: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = path_key(directory.root());
        if let Some(root) = self.engine.repository_root() {
            let draft = crate::update::CommitDraft::capture(&self.engine.app);
            self.workspaces.drafts.insert(path_key(root), draft);
        }
        self.ai_repository_changed();
        self.engine = self.engine.open_directory(directory, start);
        crate::update::restore_draft(&mut self.engine, self.workspaces.drafts.remove(&key));
        self.composer = None;
        self.operations = operations::Panel::new(window, cx);
        self.graph_hover = Default::default();
        self.graph_selected_path = Default::default();
        self.base_diff = Default::default();
        self.multi_details = Default::default();
        self.selected_commits.clear();
        self.diff_find = Default::default();
        self.ref_storage = Default::default();
        self.stashes = Default::default();
        self.cleanup = Default::default();
        self.branch_views = Default::default();
        self.status_panel = None;
        self.feedback = None;
        self.context_menu = None;
        self.context_menu_group = None;
        self.pending_discard = None;
        self.discard_batch = None;
        self.settings_identity = None;
        self.settings_loaded = false;
        self.branches_loaded = false;
        self.search_field = "";
        self.wrap_anchor = None;
        self.wrap_layout = Default::default();
        self.selection = Default::default();
        self.graph_scroll = UniformListScrollHandle::new();
        self.files_scroll = UniformListScrollHandle::new();
        self.branches_scroll = UniformListScrollHandle::new();
        self.diff_files_scroll = UniformListScrollHandle::new();
        self.diff_scroll = UniformListScrollHandle::new();
        self.diff_horizontal = crate::desktop_scroll::DiffScroll::new(self.diff_scroll.clone());
        self.search
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.branch_filter
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.new_branch.update(cx, |state, cx| {
            state.set_value(self.engine.app.pending.branch.value.clone(), window, cx)
        });
        self.sync_inputs(window, cx);
    }

    fn change_workspace(&mut self, change: Change, cx: &mut Context<Self>) {
        if !self.workspaces.loaded || self.workspaces.saving {
            return;
        }
        self.workspaces.saving = true;
        self.notice.clear();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_executor()
                .spawn(
                    async move { workspaces::file().and_then(|path| Store::update(&path, change)) },
                )
                .await;
            let _ = view.update(cx, |v, cx| {
                v.workspaces.saving = false;
                match result {
                    Ok(store) => {
                        v.workspaces.store = store;
                        v.workspaces.group_dialog = None;
                    }
                    Err(error) => v.notice = format!("Unable to save workspace: {error}"),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn pinned(&self, path: &Path) -> bool {
        self.workspaces.store.pins().any(|pin| same(pin, path))
    }

    pub(super) fn pin_button(
        &self,
        id: impl Into<ElementId>,
        path: &Path,
        cx: &Context<Self>,
    ) -> Button {
        let pinned = self.pinned(path);
        let path = path.to_path_buf();
        workspace_icon(
            id,
            if pinned { "pinned" } else { "pin" },
            if pinned {
                "Unpin repository"
            } else {
                "Pin repository"
            },
        )
        .selected(pinned)
        .disabled(!self.workspaces.loaded || self.workspaces.saving)
        .on_click(cx.listener(move |v, _, _, cx| v.toggle_pin(path.clone(), cx)))
    }

    pub(super) fn repository_title(&self, cx: &Context<Self>) -> Stateful<Div> {
        let pin = self
            .engine
            .repository_root()
            .filter(|_| self.workspaces.header_hovered);
        row()
            .id("repository-title")
            .relative()
            .max_w_full()
            .h(px(24.))
            .gap_1()
            .on_hover(cx.listener(|v, hovered, _, cx| v.set_header_hover(*hovered, cx)))
            .on_mouse_move(cx.listener(|v, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button.is_none() {
                    v.set_header_hover(true, cx);
                }
            }))
            .children(self.workspace_probe(scenario::Part::RepositoryTitle, false))
            .child(
                div()
                    .window_control_area(WindowControlArea::Drag)
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(self.engine.app.repo_name.clone()),
            )
            .children(pin.map(|path| {
                let pinned = self.pinned(path);
                let path = path.to_path_buf();
                let button = workspace_icon(
                    "repository-pin",
                    if pinned { "pinned" } else { "pin" },
                    if pinned {
                        "Unpin repository"
                    } else {
                        "Pin repository"
                    },
                )
                .custom(
                    gpui_component::button::ButtonCustomVariant::new(cx)
                        .hover(rgb(palette().control).into())
                        .active(rgb(palette().line).into()),
                )
                .text_color(rgb(palette().muted))
                .disabled(!self.workspaces.loaded || self.workspaces.saving)
                .on_click(cx.listener(move |v, _, _, cx| v.toggle_pin(path.clone(), cx)));
                div()
                    .relative()
                    .flex_shrink_0()
                    .children(self.workspace_probe(scenario::Part::HeaderPin, pinned))
                    .child(button)
            }))
    }

    fn set_header_hover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if self.workspaces.header_hovered != hovered {
            self.workspaces.header_hovered = hovered;
            cx.notify();
        }
    }

    fn toggle_pin(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let change = if self.pinned(&path) {
            Change::Unpin(path)
        } else {
            Change::Pin(path)
        };
        self.change_workspace(change, cx);
    }

    pub(super) fn resume_repository(&mut self, cx: &mut Context<Self>) {
        if !self.engine.landing() && !self.workspaces.opening {
            self.workspaces.welcome = false;
            self.notice.clear();
            cx.notify();
        }
    }

    pub(super) fn show_welcome(&mut self, cx: &mut Context<Self>) {
        self.workspaces.welcome = true;
        self.workspaces.header_hovered = false;
        self.notice.clear();
        cx.notify();
    }

    pub(super) fn sidebar_width(&self) -> f32 {
        if self.workspaces.docked {
            DOCKED_WIDTH
        } else {
            RAIL_WIDTH
        }
    }

    pub(super) fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        if self.workspaces.wide {
            self.workspaces.collapsed = !self.workspaces.collapsed;
            self.workspaces.expanded = false;
        } else {
            self.workspaces.expanded = !self.workspaces.expanded;
        }
        cx.notify();
    }

    pub(super) fn compact_workspace_graph(&self, window: &Window) -> bool {
        window.viewport_size().width - px(self.sidebar_width()) < px(960.)
    }

    pub(super) fn workspace_subject_probe(&self) -> Option<AnyElement> {
        self.workspace_probe(scenario::Part::Subject, false)
    }

    pub(super) fn workspace_recent_probe(&self) -> Option<AnyElement> {
        self.workspace_probe(scenario::Part::Recents, false)
    }

    pub(super) fn workspace_resume_probe(&self) -> Option<AnyElement> {
        self.workspace_probe(scenario::Part::Resume, false)
    }

    pub(super) fn workspace_changes_probe(&self) -> Option<AnyElement> {
        self.workspace_probe(scenario::Part::Changes, self.engine.app.pending.selected)
    }

    pub(super) fn workspace_hover_changed(&mut self, window: &Window) {
        self.workspaces.short = window.viewport_size().height < px(680.);
        self.workspaces.wide = window.viewport_size().width >= px(1200.);
        self.workspaces.docked = self.workspaces.wide && !self.workspaces.collapsed;
        let hovered = window.is_window_hovered();
        if self.workspaces.window_hovered && !hovered {
            self.workspaces.expanded = false;
            self.workspaces.header_hovered = false;
        }
        self.workspaces.window_hovered = hovered;
    }

    pub(super) fn workspace_body(
        &self,
        content: impl IntoElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        row()
            // GPUI's focus listener prevents the native mouse-down default.
            // Keep it below the title bar so Windows can move and manage the window.
            .track_focus(&self.select_focus)
            .relative()
            .flex_1()
            .w_full()
            .min_h_0()
            .gap_0()
            .child(div().w(px(self.sidebar_width())).flex_shrink_0())
            .child(
                column()
                    .relative()
                    .children(self.workspace_probe(scenario::Part::Content, false))
                    .flex_1()
                    .h_full()
                    .mr(px(6.))
                    .rounded_lg()
                    .bg(rgb(palette().bg))
                    .overflow_hidden()
                    .child(content),
            )
            .child(self.workspace_sidebar(window, cx))
    }

    fn set_workspace_hover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if self.workspaces.expanded != hovered {
            self.workspaces.expanded = hovered;
            cx.notify();
        }
    }

    fn workspace_sidebar(&self, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = palette();
        let expanded = self.workspaces.docked || self.workspaces.expanded;
        let welcome = self.workspaces.welcome || self.engine.landing();
        let current = self.engine.repository_root();
        let store = &self.workspaces.store;
        let mut group_offset = store.repositories.len();
        let mut duplicates = HashMap::new();
        let mut active_pin = None;
        for (i, path) in store.pins().enumerate() {
            if active_pin.is_none() && current.is_some_and(|root| same(root, path)) {
                active_pin = Some(i);
            }
            *duplicates.entry(repo_name(path)).or_insert(0) += 1;
        }
        column()
            .id("workspace-rail")
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .w(px(if self.workspaces.docked {
                DOCKED_WIDTH
            } else if expanded {
                EXPANDED_WIDTH
            } else {
                RAIL_WIDTH
            }))
            .gap(px(if self.workspaces.short { 2. } else { 4. }))
            .py_1()
            .px(px(if self.workspaces.docked { 10. } else { 5. }))
            .when(expanded && !self.workspaces.docked, |rail| {
                rail.bg(rgb(colors.chrome)).rounded_r_lg().shadow_lg()
            })
            .occlude()
            .on_hover(cx.listener(|v, hovered, _, cx| v.set_workspace_hover(*hovered, cx)))
            // GPUI can retain the element's hover flag when the pointer leaves the window.
            .on_mouse_move(cx.listener(|v, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button.is_none() {
                    v.set_workspace_hover(true, cx);
                }
            }))
            .children(self.workspace_probe(scenario::Part::Sidebar, self.workspaces.expanded))
            .when(!self.engine.landing(), |rail| {
                rail.child(self.navigation(expanded, cx))
                    .child(workspace_separator())
            })
            .child(
                row()
                    .h(px(30.))
                    .flex_shrink_0()
                    .gap_0()
                    .child(
                        row()
                            .w(px(42.))
                            .justify_center()
                            .child(icon("pin").size(px(15.)).text_color(rgb(colors.muted))),
                    )
                    .when(expanded, |r| {
                        r.child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Pinned"),
                        )
                        .child(div().flex_1())
                        .child(
                            self.sidebar_icon(
                                SidebarControl::NewGroup,
                                "plus",
                                "New group",
                                self.workspaces.loaded && !self.workspaces.saving,
                                window,
                                cx,
                            )
                            .w(px(92.))
                            .flex_basis(px(92.))
                            .gap_1()
                            .text_size(px(12.))
                            .text_color(rgb(colors.muted))
                            .child("New group")
                            .on_click(cx.listener(|v, _, w, cx| v.edit_group(None, w, cx))),
                        )
                    }),
            )
            .child(
                column()
                    .id("workspace-pins")
                    .flex_1()
                    .overflow_y_scroll()
                    .overflow_x_hidden()
                    .gap_1()
                    .when(
                        expanded
                            && current.is_none()
                            && store.groups.is_empty()
                            && store.repositories.is_empty(),
                        |list| {
                            list.child(
                                caption("Pin a recent repository to keep it here.")
                                    .px_3()
                                    .py_1(),
                            )
                        },
                    )
                    .when(
                        !store.groups.is_empty() && !store.repositories.is_empty(),
                        |list| list.child(self.group_heading(None, window, cx)),
                    )
                    .children(store.repositories.iter().enumerate().map(|(i, path)| {
                        self.workspace_pin(i, path, active_pin, &duplicates, window, cx)
                    }))
                    .children(store.groups.iter().map(|group| {
                        let start = group_offset;
                        group_offset += group.repositories.len();
                        column()
                            .gap_1()
                            .flex_shrink_0()
                            .child(self.group_heading(Some(group), window, cx))
                            .children(group.repositories.iter().enumerate().map(|(i, path)| {
                                self.workspace_pin(
                                    start + i,
                                    path,
                                    active_pin,
                                    &duplicates,
                                    window,
                                    cx,
                                )
                            }))
                    }))
                    .when_some(
                        current.filter(|_| expanded && active_pin.is_none()),
                        |list, path| {
                            let path = path.to_path_buf();
                            list.child(
                                Button::new("pin-current")
                                    .small()
                                    .ghost()
                                    .flex_shrink_0()
                                    .label("Pin this repository")
                                    .icon(gpui_component::Icon::default().path("rustle/pin"))
                                    .disabled(!self.workspaces.loaded || self.workspaces.saving)
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        v.toggle_pin(path.clone(), cx)
                                    })),
                            )
                        },
                    ),
            )
            .child(workspace_separator())
            .child(
                row()
                    .relative()
                    .gap_0()
                    .flex_shrink_0()
                    .child(
                        self.sidebar_control(
                            SidebarControl::Repositories,
                            welcome,
                            true,
                            window,
                            cx,
                        )
                        .h(px(35.))
                        .gap_0()
                        .rounded_lg()
                        .when(welcome, |s| s.font_weight(FontWeight::SEMIBOLD))
                        .child(
                            row().w(px(40.)).justify_center().child(
                                icon("repositories")
                                    .size(px(17.))
                                    .text_color(rgb(colors.accent)),
                            ),
                        )
                        .when(expanded, |s| {
                            s.child(div().ml(px(1.)).child("Repositories"))
                        })
                        .tooltip(|window, cx| {
                            gpui_component::tooltip::Tooltip::new(
                                "Browse recent and pinned repositories",
                            )
                            .build(window, cx)
                        })
                        .on_click(cx.listener(|v, _, _, cx| v.show_welcome(cx))),
                    )
                    .children(self.workspace_probe(scenario::Part::Repositories, welcome)),
            )
            .child(
                row()
                    .id("open-workspace")
                    .relative()
                    .children(self.workspace_probe(scenario::Part::OpenFolder, false))
                    .h(px(35.))
                    .gap_0()
                    .flex_shrink_0()
                    .rounded_lg()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(palette().hover)))
                    .child(
                        row()
                            .w(px(42.))
                            .justify_center()
                            .child(icon("folder").size(px(17.)).text_color(rgb(colors.warning))),
                    )
                    .when(expanded, |s| {
                        s.child(div().flex_1().child("Open repository"))
                            .child(caption("Ctrl+O").mr_2())
                    })
                    .tooltip(|w, cx| {
                        gpui_component::tooltip::Tooltip::new("Open repository  ·  Ctrl+O")
                            .build(w, cx)
                    })
                    .on_click(cx.listener(|v, _, w, cx| v.pick_directory(w, cx))),
            )
            .when(!self.engine.landing(), |s| {
                s.child(self.settings_entry(expanded, cx))
            })
    }

    fn workspace_pin(
        &self,
        i: usize,
        path: &Path,
        active_pin: Option<usize>,
        duplicates: &HashMap<String, usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let expanded = self.workspaces.docked || self.workspaces.expanded;
        let can_open = !self.workspaces.opening && !self.picking_directory;
        let selected = !self.workspaces.welcome && active_pin == Some(i);
        let name = repo_name(path);
        let parent = duplicates
            .get(&name)
            .is_some_and(|count| *count > 1)
            .then(|| checkout_parent(path));
        let glyph = workspace_glyph(path, &name, parent.as_deref());
        let label = expanded.then_some((name, parent));
        row()
            .relative()
            .gap_0()
            .h(px(40.))
            .flex_shrink_0()
            .rounded_md()
            .children(self.workspace_probe(scenario::Part::Pin(i), selected))
            .child(
                self.sidebar_control(SidebarControl::Open(i), selected, can_open, window, cx)
                    .child(workspace_item(glyph, label))
                    .tooltip({
                        let path = display_path(path);
                        move |window, cx| {
                            gpui_component::tooltip::Tooltip::new(path.clone()).build(window, cx)
                        }
                    })
                    .when(can_open, |item| {
                        let open = path.to_path_buf();
                        item.on_click(cx.listener(move |v, _, window, cx| {
                            v.open_repository(open.clone(), Open::Pinned, window, cx);
                        }))
                    }),
            )
            .when(expanded, |item| {
                let enabled = !self.workspaces.saving;
                let unpin = path.to_path_buf();
                let move_pin = unpin.clone();
                item.child(
                    self.sidebar_icon(
                        SidebarControl::Unpin(i),
                        "pinned",
                        "Unpin repository",
                        enabled,
                        window,
                        cx,
                    )
                    .when(enabled, |button| {
                        button.on_click(cx.listener(move |v, _, _, cx| {
                            v.change_workspace(Change::Unpin(unpin.clone()), cx);
                        }))
                    }),
                )
                .when(!self.workspaces.store.groups.is_empty(), |item| {
                    item.child(
                        self.sidebar_icon(
                            SidebarControl::Move(i),
                            "folder",
                            "Move to group",
                            enabled,
                            window,
                            cx,
                        )
                        .when(enabled, |button| {
                            button.on_click(cx.listener(move |v, _, window, cx| {
                                v.move_pin_to_group(move_pin.clone(), window, cx);
                            }))
                        }),
                    )
                })
            })
            .children(workspace_selection_marker(selected))
    }

    fn sidebar_icon(
        &self,
        control: SidebarControl,
        asset: &str,
        title: &'static str,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.sidebar_control(control, false, enabled, window, cx)
            .flex_none()
            .flex_basis(px(24.))
            .size(px(24.))
            .justify_center()
            .child(icon(asset).size(px(14.)).text_color(rgb(palette().muted)))
            .tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(title).build(window, cx)
            })
    }

    fn sidebar_control(
        &self,
        control: SidebarControl,
        selected: bool,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = palette();
        let id = control.id();
        row()
            .id(id.clone())
            .relative()
            .flex_1()
            .h(px(40.))
            .rounded_md()
            .border_1()
            .border_color(rgba(0))
            .when(selected, |button| button.bg(rgb(colors.surface)))
            .when(enabled, |button| {
                let focus = window
                    .use_keyed_state(id, cx, |_, cx| cx.focus_handle())
                    .read(cx)
                    .clone()
                    .tab_index(0)
                    .tab_stop(true);
                button
                    .track_focus(&focus)
                    .cursor_pointer()
                    .hover(|s| {
                        s.bg(rgb(if selected {
                            colors.surface
                        } else {
                            colors.hover
                        }))
                    })
                    .active(|s| s.bg(rgb(colors.selected)))
                    .focus(|s| s.border_color(rgb(colors.muted)))
                    .children(
                        focus
                            .is_focused(window)
                            .then(|| {
                                self.workspace_probe(scenario::Part::SidebarFocus(control), true)
                            })
                            .flatten(),
                    )
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            })
    }
}

fn workspace_separator() -> Div {
    div()
        .h(px(1.))
        .mx_2()
        .my_1()
        .flex_shrink_0()
        .bg(rgb(palette().line))
}

fn workspace_item(glyph: impl IntoElement, label: Option<(String, Option<String>)>) -> Div {
    row()
        .gap_0()
        .flex_1()
        .child(
            row()
                .justify_center()
                .w(px(39.))
                .flex_shrink_0()
                .child(glyph),
        )
        .when_some(label, |row, (name, detail)| {
            row.child(
                column()
                    .flex_1()
                    .overflow_hidden()
                    .items_start()
                    .text_size(px(13.))
                    .line_height(px(17.))
                    .child(div().truncate().max_w_full().child(name))
                    .children(detail.map(|text| caption(text).truncate().max_w_full())),
            )
        })
}

fn workspace_selection_marker(selected: bool) -> Option<Div> {
    selected.then(|| {
        div()
            .absolute()
            .left(px(1.))
            .top(px(11.))
            .w(px(2.))
            .h(px(18.))
            .rounded_full()
            .bg(rgb(palette().accent))
    })
}

fn workspace_glyph(path: &Path, name: &str, parent: Option<&str>) -> AnyElement {
    let colors = palette();
    let Some(initial) = name.chars().find(|c| c.is_alphanumeric()) else {
        return icon("folder")
            .text_color(rgb(colors.muted))
            .into_any_element();
    };
    let mut label = initial.to_uppercase().to_string();
    if let Some(initial) = parent.and_then(|parent| parent.chars().find(|c| c.is_alphanumeric())) {
        label.extend(initial.to_uppercase());
    }
    let foreground = {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash = DefaultHasher::new();
        path_key(path).hash(&mut hash);
        colors.colors[hash.finish() as usize % colors.colors.len()]
    };
    div()
        .size(px(25.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .bg(rgba((foreground << 8) | 0x1c))
        .text_color(rgb(foreground))
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(if label.len() > 1 { 10. } else { 13. }))
        .child(label)
        .into_any_element()
}

fn workspace_icon(id: impl Into<ElementId>, asset: &str, title: &'static str) -> Button {
    Button::new(id)
        .small()
        .ghost()
        .flex_shrink_0()
        .icon(gpui_component::Icon::default().path(format!("rustle/{asset}")))
        .tooltip(title)
}

pub(super) fn repo_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

pub(super) fn checkout_parent(path: &Path) -> String {
    path.parent()
        .and_then(Path::file_name)
        .map(|parent| parent.to_string_lossy().into_owned())
        .unwrap_or_else(|| display_path(path))
}
