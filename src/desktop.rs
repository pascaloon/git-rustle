//! Native desktop presentation. Lists construct only visible rows.
use crate::desktop_icons::icon;
use crate::desktop_text::{Matches, TextBlock};
use crate::desktop_theme::*;
use crate::{
    app::{Mode, RefreshMode},
    diff,
    engine::Engine,
    graph::layout::{CellKind, GraphCell},
};
use gpui::{prelude::*, *};
use gpui_component::{
    Disableable, Root, Selectable, Sizable,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState},
    menu::{DropdownMenu, PopupMenuItem},
    scroll::{Scrollbar, ScrollbarShow},
};
use std::time::{Duration, Instant};
mod ai;
mod appearance;
mod base_diff;
mod branch_views;
mod cleanup;
mod commands;
mod commit;
mod commit_row;
mod conflicts;
mod conflicts_bench;
mod diff_search;
mod external_tools;
mod filter_bench;
mod general_bench;
mod ghost_checkout_bench;
mod graph_context_bench;
mod graph_features_bench;
mod graph_polish;
mod hover;
mod image_cache;
mod improvement_bench;
mod landing;
mod multi_details;
mod operations;
mod pending_discard;
mod provider;
mod rebase;
mod ref_storage;
mod refresh_bench;
mod requests;
mod settings_view;
mod shell;
mod stashes;
mod status;
mod todo_bench;
mod toolbar_bench;
mod update;
mod workflow;
mod workspace_view;

pub fn run(mut engine: Engine) {
    let appearance = crate::appearance::Preferences::load().unwrap_or_default();
    engine.mark("GPUI initialization requested");
    // Drive local startup while DirectX/DirectWrite initialize on the main thread.
    // No network work or status polling starts until the first native frame.
    let ready = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop = ready.clone();
    let bootstrap = std::thread::Builder::new()
        .name("desktop-bootstrap".into())
        .spawn(move || {
            while !stop.load(std::sync::atomic::Ordering::Acquire) {
                engine.tick(None);
                std::thread::sleep(Duration::from_millis(1));
            }
            engine
        })
        .expect("start desktop bootstrap");
    let application = Application::new().with_assets(crate::desktop_icons::Assets);
    ready.store(true, std::sync::atomic::Ordering::Release);
    let mut engine = bootstrap.join().expect("desktop bootstrap");
    engine.mark("GPUI platform ready");
    application.run(move |cx: &mut gpui::App| {
        gpui_component::init(cx);
        crate::desktop_text::init(cx);
        engine.mark("GPUI components ready");
        crate::desktop_theme::apply(appearance.theme, cx);
        engine.mark(format!(
            "appearance {}",
            appearance.theme.label().to_lowercase()
        ));
        // Opt-in native layout coverage; ordinary launches retain their size.
        let minimum_cleanup_bench =
            std::env::var("GIT_RUSTLE_BENCH_WINDOW").is_ok_and(|value| value == "900x600");
        let initial_size = if minimum_cleanup_bench {
            size(px(900.), px(600.))
        } else {
            size(px(1440.), px(900.))
        };
        let bounds = Bounds::centered(None, initial_size, cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Git Rustle".into()),
                    appears_transparent: cfg!(target_os = "windows"),
                    ..Default::default()
                }),
                window_min_size: Some(size(px(900.), px(600.))),
                ..Default::default()
            },
            |window, cx| {
                let view = cx.new(|cx| Desktop::new(engine, window, cx));
                let weak = view.downgrade();
                window.on_window_should_close(cx, move |_, cx| {
                    weak.update(cx, |v, cx| {
                        if v.appearance.busy
                            || v.updates.installing
                            || v.composer.as_ref().is_some_and(|c| c.busy())
                            || v.engine.operation_busy
                            || v.engine.repository_edit_busy
                            || v.engine.recents_loading
                            || v.engine.app.pending.busy
                            || v.engine.app.branches.busy
                            || v.engine.app.settings.saving
                            || v.workspaces.saving
                            || v.tools_config_busy()
                        {
                            v.notice = "Waiting for the active operation to finish…".into();
                            v.close_requested = true;
                            cx.notify();
                            false
                        } else {
                            true
                        }
                    })
                    .unwrap_or(true)
                });
                cx.new(|cx| Root::new(view, window, cx))
            },
        )
        .expect("open GPUI window");
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Request,
    Rebase,
    Conflicts,
    Graph,
    Branches,
    Stashes,
    Cleanup,
    Diff,
    Settings,
}

fn refresh_action(control: bool) -> Action {
    if control {
        Action::ForceRefresh
    } else {
        Action::Refresh
    }
}

#[derive(Clone)]
enum Action {
    Ai(ai::Action),
    OpenProviderUrl(String),
    NewRequest(String),
    Operation(Box<operations::Action>),
    Stashes(Box<stashes::Action>),
    Tools(Box<external_tools::Action>),
    RefStorage(ref_storage::Action),
    Tab(Tab),
    Wrap,
    Explorer,
    Terminal,
    Refresh,
    ForceRefresh,
    Head,
    Branches,
    Settings,
    Diff,
    DiffBase,
    DiffBaseChoose,
    Checkout,
    CheckoutCommit(gix::ObjectId),
    Commit,
    CopySha1,
    CheckAll(bool),
    Select(usize, bool),
    SearchField(&'static str),
    Branch(usize),
    BranchSort(crate::branches::SortColumn),
    JumpBranch,
    File(usize),
    Check(usize),
    Expand(bool),
    Confirm(usize),
    CancelCheckout,
    SettingsTab(usize),
    SettingsRemote(usize),
    SettingsProvider(Option<&'static str>),
    SaveSettings,
    ForgetToken,
    ClearImages,
    CheckUpdates,
    AppearanceTheme(crate::appearance::ThemeChoice),
}

struct Desktop {
    commands: Option<commands::Palette>,
    appearance: appearance::State,
    ai: ai::State,
    updates: update::Updates,
    composer: Option<requests::Composer>,
    avatars: requests::Avatars,
    provider: provider::State,
    image_cache: image_cache::State,
    improvement_bench: improvement_bench::State,
    refresh_bench: refresh_bench::State,
    toolbar_bench: toolbar_bench::State,
    filter_bench: filter_bench::State,
    general_bench: general_bench::State,
    graph_polish: graph_polish::State,
    graph_hover: hover::State,
    graph_selected_path: hover::State,
    base_diff: base_diff::State,
    multi_details: multi_details::State,
    graph_features: graph_features_bench::State,
    graph_context: graph_context_bench::State,
    todo_bench: todo_bench::State,
    ghost_checkout_bench: ghost_checkout_bench::State,
    conflicts_bench: conflicts_bench::State,
    picking_directory: bool,
    workspaces: workspace_view::State,
    engine: Engine,
    operations: operations::Panel,
    stashes: stashes::State,
    cleanup: cleanup::State,
    branch_views: branch_views::State,
    title_project: String,
    tools: external_tools::State,
    ref_storage: ref_storage::State,
    search: Entity<InputState>,
    search_field: &'static str,
    matches: Matches,
    branch_matches: Matches,
    selected_commits: crate::desktop_selection::Commits,
    branch_filter: Entity<InputState>,
    description: Entity<InputState>,
    new_branch: Entity<InputState>,
    api: Entity<InputState>,
    project: Entity<InputState>,
    token: Entity<InputState>,
    graph_scroll: UniformListScrollHandle,
    diff_files_scroll: UniformListScrollHandle,
    context_menu: Option<Point<Pixels>>,
    context_menu_group: Option<&'static str>,
    pending_discard: Option<pending_discard::Menu>,
    discard_batch: Option<pending_discard::Batch>,
    discard_scenario: pending_discard::Scenario,
    settings_loaded: bool,
    branches_loaded: bool,
    graph_width: Option<f32>,
    resizing_graph: bool,
    word_wrap: bool,
    wrap_anchor: Option<usize>,
    wrap_layout: crate::desktop_wrap::Layout,
    files_scroll: UniformListScrollHandle,
    branches_scroll: UniformListScrollHandle,
    diff_scroll: UniformListScrollHandle,
    diff_horizontal: crate::desktop_scroll::DiffScroll,
    hovered_scroll: [bool; 8],
    notice: String,
    feedback: Option<(&'static str, Task<()>)>,
    status_panel: Option<status::Panel>,
    close_requested: bool,
    settings_identity: Option<(u32, usize, usize)>,
    draft_text: String,
    _subscriptions: Vec<Subscription>,
    _task: Option<Task<()>>,
    detail_id: Option<gix::ObjectId>,
    detail_text: Entity<TextBlock>,
    diff_path: Entity<TextBlock>,
    diff_find: diff_search::State,
    pane_width: f32,
    resizing: bool,
    diff_sidebar: f32,
    diff_resize_offset: Option<f32>,
    viewport_rows: [usize; 4],
    scenario: Option<String>,
    scenario_started: bool,
    command_phase: u8,
    scenario_presented: bool,
    scroll_step: usize,
    frame_samples: Vec<f64>,
    frame_start: Option<Instant>,
    selection: std::rc::Rc<std::cell::RefCell<crate::selectable::Selection>>,
    select_focus: FocusHandle,
}

fn column() -> Div {
    div().flex().flex_col().min_h_0().min_w_0()
}
fn row() -> Div {
    div().flex().items_center().min_w_0().gap_2()
}
fn caption(s: impl Into<SharedString>) -> Div {
    div()
        .text_color(rgb(palette().muted))
        .text_size(px(12.))
        .child(s.into())
}

// Guidance belongs beside its control, on demand; labels and live state stay visible.
fn field_label(id: &'static str, label: &'static str, help: &'static str) -> Div {
    row()
        .gap_1()
        .child(caption(label))
        .child(help_icon(id, help))
}

fn help_icon(id: &'static str, help: impl Into<SharedString>) -> impl IntoElement {
    Button::new(id)
        .xsmall()
        .ghost()
        .icon(gpui_component::Icon::default().path("rustle/info"))
        .tooltip(help)
}

fn section_heading(symbol: &'static str, title: &'static str) -> Div {
    row()
        .gap_2()
        .child(icon(symbol).text_color(rgb(palette().muted)))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
}

fn toolbar_separator() -> Div {
    div()
        .w(px(1.))
        .h(px(20.))
        .mx_1()
        .flex_shrink_0()
        .bg(rgb(palette().line))
}

fn settings_body() -> Div {
    column().w_full().flex_shrink_0().gap_1().p_3()
}

// A consistent inset field across panels, dialogs and the command bar.
fn themed_input(state: &Entity<InputState>) -> Input {
    Input::new(state).when(palette().input_bg != palette().bg, |input| {
        input.bg(rgb(palette().input_bg))
    })
}

fn themed_select<D: gpui_component::select::SelectDelegate + 'static>(
    state: &Entity<gpui_component::select::SelectState<D>>,
) -> gpui_component::select::Select<D> {
    gpui_component::select::Select::new(state).when(palette().input_bg != palette().bg, |select| {
        select.bg(rgb(palette().input_bg))
    })
}

// Checkout and Git operation dialogs share one shell and action alignment.
fn dialog_body(title: &'static str) -> Div {
    column().gap_4().child(
        div()
            .flex_shrink_0()
            .text_size(px(20.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(title),
    )
}
fn dialog_actions() -> Div {
    row().w_full().flex_shrink_0().justify_end().gap_2()
}
fn dialog_overlay(body: Div) -> Div {
    column()
        .absolute()
        .inset_0()
        .p_6()
        .items_center()
        .justify_center()
        .bg(rgba(0x0d101964))
        .occlude()
        .child(
            body.w(px(560.))
                .max_w_full()
                .max_h_full()
                .p_6()
                .bg(rgb(palette().surface))
                .rounded_xl()
                .border_1()
                .border_color(rgb(palette().line))
                .shadow_lg(),
        )
}

// Keep typed field prefixes working while the inset selector supplies the default.
// An empty input must clear the filter even when a field remains selected.
fn search_query(field: &str, text: &str) -> String {
    if text.trim().is_empty() {
        String::new()
    } else if matches!(text.trim_start().get(..2), Some("m:" | "a:" | "s:" | "f:")) {
        text.to_string()
    } else {
        format!("{field}{text}")
    }
}

fn search_has_terms(text: &str) -> bool {
    let text = text.trim();
    let terms = if matches!(text.get(..2), Some("m:" | "a:" | "s:" | "f:")) {
        &text[2..]
    } else {
        text
    };
    !terms.trim().is_empty()
}

#[derive(IntoElement)]
struct ToolbarFilter {
    input: Input,
    state: Entity<InputState>,
    active: bool,
    observer: Option<filter_bench::Observer>,
}

impl ToolbarFilter {
    fn prefix(mut self, prefix: impl IntoElement) -> Self {
        self.input = self.input.prefix(prefix);
        self
    }
}

impl RenderOnce for ToolbarFilter {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focused = self.state.read(cx).focus_handle(cx).is_focused(window);
        let border = if focused {
            palette().accent
        } else if self.active {
            palette().filter_active_border
        } else {
            palette().line
        };
        let background = if self.active {
            palette().filter_active_bg
        } else {
            palette().input_bg
        };
        if let Some(observer) = self.observer {
            observer.record(self.active, focused, border, background);
        }
        // Own the appearance so the clear-button suffix shares the warm tint.
        // Input's focus, editor, keyboard and mouse behavior remain unchanged.
        self.input
            .appearance(false)
            .border_1()
            .rounded_md()
            .border_color(rgb(border))
            .bg(rgb(background))
    }
}

fn toolbar_filter(
    input: &Entity<InputState>,
    active: bool,
    observer: Option<filter_bench::Observer>,
    cx: &App,
) -> ToolbarFilter {
    let element = themed_input(input)
        .small()
        .min_h(px(30.))
        .py_0()
        .cleanable(true)
        .when(input.read(cx).value().is_empty(), |s| {
            s.prefix(icon("search").text_color(rgb(palette().muted)))
        });
    ToolbarFilter {
        input: element,
        state: input.clone(),
        active,
        observer,
    }
}

impl Desktop {
    fn new_branch_action(&self) -> Action {
        Action::Operation(Box::new(operations::Action::Open(
            operations::Dialog::Create,
            self.engine
                .app
                .head_id()
                .map(|id| id.to_string())
                .unwrap_or_else(|| "HEAD".into()),
            format!("{} (HEAD)", self.current_branch()),
        )))
    }

    fn create_tag_action(&self) -> Option<(Action, bool)> {
        let app = &self.engine.app;
        if app.pending.selected {
            return None;
        }
        let id = self.selected_commits.checkout_target(app.selected_id())?;
        let enabled = !self.engine.operation_busy
            && !app.pending.busy
            && !app.branches.busy
            && !app.settings.saving
            && self.engine.operations.conflict.is_none()
            && !app.ghosts.contains_key(&id);
        Some((
            Action::Operation(Box::new(operations::Action::Open(
                operations::Dialog::CreateTag,
                id.to_string(),
                id.to_hex_with_len(12).to_string(),
            ))),
            enabled,
        ))
    }
    fn commit_menu(
        &self,
        position: Point<Pixels>,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let app = &self.engine.app;
        if app.branches.open {
            return self.provider_branch_menu(position, window, cx);
        }
        let count = self.selected_commits.ids(app.selected_id()).len();
        let enabled_diff = app.pending.selected || matches!(count, 1 | 2);
        let enabled_checkout = !app.pending.selected
            && self
                .selected_commits
                .checkout_target(app.selected_id())
                .is_some();
        let mut items = vec![
            (
                Action::Diff,
                "diff",
                if app.pending.selected {
                    "Diff pending changes"
                } else if count > 1 {
                    "Compare selected commits"
                } else {
                    "Diff commit"
                }
                .to_string(),
                enabled_diff,
            ),
            (
                Action::Checkout,
                "checkout",
                "Checkout…".into(),
                enabled_checkout,
            ),
        ];
        if !app.pending.selected && count == 1 {
            items.push((
                Action::DiffBase,
                "diff",
                "Diff against branch base".into(),
                !self.base_diff.busy,
            ));
            items.push((
                Action::DiffBaseChoose,
                "diff",
                "Diff against another base…".into(),
                !self.base_diff.busy,
            ));
        }
        if app.pending.selected {
            let enabled = !self.external_merge_busy()
                && !self.engine.operation_busy
                && !app.pending.busy
                && !app.branches.busy
                && !app.settings.saving
                && app.pending.known
                && !app.pending.snapshot.files.is_empty()
                && self.engine.operations.conflict.is_none();
            items.push((
                Action::Stashes(Box::new(stashes::Action::Create)),
                "stash",
                "Stash changes…".into(),
                enabled,
            ));
        }
        if let Some((action, enabled)) = self.create_tag_action() {
            items.push((action, "tag", "Create tag…".into(), enabled));
        }
        if enabled_checkout && let Some(id) = app.selected_id() {
            let target = id.to_string();
            let labels = app
                .refs
                .as_ref()
                .map(|r| {
                    r.refs
                        .iter()
                        .filter(|r| r.id == id && r.kind != crate::git::RefKind::Head)
                        .map(|r| r.name.clone())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let label = if labels.is_empty() {
                id.to_hex_with_len(12).to_string()
            } else {
                format!("{} · {}", labels.join(", "), id.to_hex_with_len(12))
            };
            let idle = !self.engine.operation_busy
                && !app.pending.busy
                && !app.branches.busy
                && !app.settings.saving
                && self.engine.operations.conflict.is_none()
                && !app.ghosts.contains_key(&id);
            let attached = app.refs.as_ref().is_some_and(|r| r.head_branch.is_some());
            items.push((
                Action::Operation(Box::new(operations::Action::Open(
                    operations::Dialog::Reset,
                    target.clone(),
                    label.clone(),
                ))),
                "branch",
                "Reset current branch here…".into(),
                idle && attached,
            ));
            if app.head_id() != Some(id) {
                for (dialog, title) in [
                    (operations::Dialog::Merge, "Merge into current branch…"),
                    (
                        operations::Dialog::Rebase,
                        "Rebase current branch onto this…",
                    ),
                ] {
                    items.push((
                        Action::Operation(Box::new(operations::Action::Open(
                            dialog,
                            target.clone(),
                            label.clone(),
                        ))),
                        "graph",
                        title.into(),
                        idle && attached,
                    ));
                }
            }
            items.push((
                Action::Operation(Box::new(operations::Action::Open(
                    operations::Dialog::Plan,
                    target.clone(),
                    label.clone(),
                ))),
                "graph",
                "Interactive rebase from here…".into(),
                idle && attached && !self.operations.rebase_open,
            ));
            if app.head_id() != Some(id) {
                items.push((
                    Action::Ai(ai::Action::Merge(target.clone(), label.clone())),
                    "sparkles",
                    "Merge into current branch with AI".into(),
                    idle && attached && !self.operations.rebase_open && self.ai_available(),
                ));
            }
            items.push((
                Action::Ai(ai::Action::Rebase(target, label)),
                "sparkles",
                "Rebase current branch onto this with AI".into(),
                idle && attached && !self.operations.rebase_open && self.ai_available(),
            ));
            if let Some(refs) = &app.refs {
                for branch in refs
                    .refs
                    .iter()
                    .filter(|r| graph_request_branch(refs, r, id))
                {
                    items.push((
                        Action::NewRequest(branch.name.clone()),
                        "branch",
                        format!("Create PR / MR from {}…", branch.name),
                        true,
                    ));
                    for (dialog, verb) in [
                        (operations::Dialog::Rename, "Rename"),
                        (operations::Dialog::Delete, "Delete"),
                    ] {
                        let enabled = idle
                            && (dialog != operations::Dialog::Delete
                                || refs.head_branch.as_ref() != Some(&branch.name));
                        items.push((
                            Action::Operation(Box::new(operations::Action::Open(
                                dialog,
                                branch.name.clone(),
                                branch.name.clone(),
                            ))),
                            "branch",
                            format!("{verb} {}…", branch.name),
                            enabled,
                        ));
                    }
                }
            }
        }
        self.provider_commit_items(&mut items);
        if !app.pending.selected {
            let commits = self.graph_cherry_pick_oids();
            let ready = !commits.is_empty()
                && !self.engine.operation_busy
                && !self.engine.repository_edit_busy
                && !app.pending.busy
                && !app.branches.busy
                && !app.settings.saving
                && self.engine.operations.conflict.is_none()
                && app.refs.as_ref().is_some_and(|r| r.head_branch.is_some());
            items.push((
                Action::Operation(Box::new(operations::Action::CherryPick(commits.clone()))),
                "graph",
                format!("Cherry-pick {} commit(s)…", commits.len()),
                ready,
            ));
            if let Some(id) = self.selected_commits.checkout_target(app.selected_id()) {
                items.push((
                    Action::CheckoutCommit(id),
                    "checkout",
                    "Checkout commit (detached HEAD)…".into(),
                    enabled_checkout && !self.engine.operation_busy,
                ));
            }
        }
        let mut top = Vec::new();
        let mut commit = Vec::new();
        let mut branch = Vec::new();
        let request_count = items
            .iter()
            .filter(|item| matches!(item.0, Action::NewRequest(_)))
            .count();
        for item in items {
            if graph_menu_top_item(&item.0, request_count) {
                top.push(item);
            } else if graph_menu_branch_item(&item.0, item.1, &item.2) {
                branch.push(item);
            } else {
                commit.push(item);
            }
        }
        let group = self.context_menu_group;
        self.graph_context_reset_actions();
        let selected = if group == Some("Commit") {
            commit.clone()
        } else if group == Some("Branch") {
            branch.clone()
        } else {
            Vec::new()
        };
        let commit_offset = top.len() as f32 * 36.;
        let branch_offset = commit_offset + if commit.is_empty() { 0. } else { 36. };
        let offset = if group == Some("Branch") {
            branch_offset
        } else {
            commit_offset
        };
        let child_height = |count: usize, offset: f32| {
            (count as f32 * 36. + 10.)
                .min((f32::from(window.viewport_size().height) - offset - 16.).max(46.))
        };
        let submenu_height = child_height(selected.len(), offset);
        let submenu_count = selected.len();
        let root_height =
            ((top.len() + usize::from(!commit.is_empty()) + usize::from(!branch.is_empty())) * 36
                + 10) as f32;
        // Reserve both group extents so opening a submenu never moves its parent.
        let reserved = root_height
            .max(commit_offset + child_height(commit.len(), commit_offset))
            .max(branch_offset + child_height(branch.len(), branch_offset));
        let height = root_height.max(offset + submenu_height);
        let mut root_x = position
            .x
            .min(window.viewport_size().width - px(328.))
            .max(px(8.));
        if root_x + px(648.) > window.viewport_size().width - px(8.) && root_x < px(332.) {
            root_x = px(8.);
        }
        let opens_left =
            root_x + px(648.) > window.viewport_size().width - px(8.) && root_x >= px(332.);
        let root_offset = if !selected.is_empty() && opens_left {
            324.
        } else {
            0.
        };
        let p = point(
            root_x - px(root_offset),
            position
                .y
                .min(window.viewport_size().height - px(reserved + 8.))
                .max(px(8.)),
        );
        deferred(
            div()
                .id("commit-menu")
                .absolute()
                .left(p.x)
                .top(p.y)
                .w(px(if selected.is_empty() { 320. } else { 648. }))
                .h(px(height))
                .on_mouse_down_out(cx.listener(|v, _, _, cx| {
                    v.context_menu = None;
                    v.context_menu_group = None;
                    cx.notify();
                }))
                .child(
                    column()
                        .absolute()
                        .left(px(root_offset))
                        .top_0()
                        .children(self.graph_context_probe(1))
                        .w(px(320.))
                        .p_1()
                        .bg(rgb(palette().surface))
                        .border_1()
                        .border_color(rgb(palette().line))
                        .rounded(px(11.))
                        .shadow_lg()
                        .occlude()
                        .children(
                            top.into_iter()
                                .enumerate()
                                .map(|(i, item)| self.graph_menu_item(i, item, cx)),
                        )
                        .children(
                            [("Commit", commit), ("Branch", branch)]
                                .into_iter()
                                .filter(|(_, items)| !items.is_empty())
                                .enumerate()
                                .map(|(index, (name, _))| {
                                    row()
                                        .id(SharedString::from(format!("graph-menu-group-{name}")))
                                        .relative()
                                        .children(self.graph_context_probe(if name == "Commit" {
                                            5
                                        } else {
                                            6
                                        }))
                                        .h(px(36.))
                                        .flex_shrink_0()
                                        .px_3()
                                        .gap_3()
                                        .rounded(px(7.))
                                        .when(index == 0, |s| {
                                            s.border_t_1().border_color(rgb(palette().line))
                                        })
                                        .cursor_pointer()
                                        .bg(rgb(if group == Some(name) {
                                            palette().selected
                                        } else {
                                            palette().surface
                                        }))
                                        .child(icon(if name == "Commit" {
                                            "graph"
                                        } else {
                                            "branch"
                                        }))
                                        .child(name)
                                        .child(div().flex_1())
                                        .child(
                                            icon("right")
                                                .size(px(14.))
                                                .text_color(rgb(palette().muted)),
                                        )
                                        .on_mouse_move(cx.listener(move |v, _, _, cx| {
                                            v.graph_menu_group_hover(name, cx);
                                        }))
                                        .on_click(cx.listener(move |v, _, _, cx| {
                                            cx.stop_propagation();
                                            v.graph_menu_group_hover(name, cx);
                                        }))
                                }),
                        ),
                )
                .when(!selected.is_empty(), |menu| {
                    menu.child(
                        column()
                            .relative()
                            .children(self.graph_context_probe(2))
                            .absolute()
                            .left(px(if opens_left { 0. } else { 324. }))
                            .top(px(offset))
                            .w(px(320.))
                            .max_h(px(submenu_height))
                            .id("commit-submenu")
                            .overflow_y_scroll()
                            .when(
                                self.scenario.as_deref() == Some("graph-branch-menu-edge"),
                                |menu| menu.track_scroll(&self.graph_context.submenu_scroll),
                            )
                            .p_1()
                            .bg(rgb(palette().surface))
                            .border_1()
                            .border_color(rgb(palette().line))
                            .rounded(px(11.))
                            .shadow_lg()
                            .occlude()
                            .children(selected.into_iter().enumerate().map(|(i, item)| {
                                self.graph_menu_item(i + 100, item, cx).children(
                                    (i + 1 == submenu_count)
                                        .then(|| self.graph_context_probe(10))
                                        .flatten(),
                                )
                            })),
                    )
                }),
        )
        .with_priority(3)
        .into_any_element()
    }

    fn graph_menu_item(
        &self,
        i: usize,
        (action, name, label, enabled): (Action, &'static str, String, bool),
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let destructive = matches!(
            &action,
            Action::Operation(op) if matches!(op.as_ref(), operations::Action::Open(
                operations::Dialog::Delete | operations::Dialog::Reset, ..
            ))
        );
        let tint = if !enabled {
            palette().muted
        } else if destructive {
            palette().removed
        } else {
            match name {
                "sparkles" => palette().colors[2],
                "branch" | "graph" => palette().remote_text,
                "tag" => palette().added,
                _ => palette().text,
            }
        };
        row()
            .id(("commit-menu-item", i))
            .relative()
            .children((i == 100).then(|| self.graph_context_probe(7)).flatten())
            .children(self.graph_context_safe_probe(&action))
            .h(px(36.))
            .flex_shrink_0()
            .px_3()
            .gap_3()
            .rounded(px(7.))
            .text_color(rgb(if enabled {
                palette().text
            } else {
                palette().muted
            }))
            .child(icon(name).text_color(rgb(tint)))
            .child(div().flex_1().min_w_0().truncate().child(label))
            .when(enabled, |s| {
                s.cursor_pointer()
                    .hover(move |s| {
                        s.bg(rgb(if destructive {
                            palette().removed_bg
                        } else {
                            palette().hover
                        }))
                    })
                    .on_click(cx.listener(move |v, _, w, cx| {
                        cx.stop_propagation();
                        v.graph_menu_activate(action.clone(), w, cx);
                    }))
            })
    }

    fn graph_menu_group_hover(&mut self, name: &'static str, cx: &mut Context<Self>) {
        if self.context_menu_group != Some(name) {
            self.context_menu_group = Some(name);
            cx.notify();
        }
    }

    fn graph_menu_activate(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        self.action(action, window, cx);
    }

    pub(super) fn graph_cherry_pick_oids(&self) -> Vec<String> {
        let app = &self.engine.app;
        let selected = self.selected_commits.ids(app.selected_id());
        if app.pending.selected || selected.iter().any(|id| app.ghosts.contains_key(id)) {
            return Vec::new();
        }
        let mut ordered = Vec::with_capacity(selected.len());
        for id in selected {
            let Some(index) = app.history.index_of(&id) else {
                return Vec::new();
            };
            ordered.push((index, id));
        }
        // History indices follow graph order (descendants first). Reverse only
        // the selected indices so replay remains oldest-first without walking
        // all loaded history when opening an ordinary single-commit menu.
        ordered.sort_unstable_by_key(|(index, _)| std::cmp::Reverse(*index));
        ordered.dedup_by_key(|(_, id)| *id);
        ordered.into_iter().map(|(_, id)| id.to_string()).collect()
    }

    fn poll_tool_discovery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tools_startup_pending()
            || !self.engine.external_tools_idle()
            || self.updates.installing
            || self.composer.as_ref().is_some_and(|c| c.busy())
            || !self.tools_startup_begin()
        {
            return;
        }
        self.engine.mark("external tools initialization requested");
        cx.spawn_in(window, async move |view, cx| {
            let result = cx
                .background_executor()
                .spawn(async { crate::external_tools::load_or_scan_once() })
                .await;
            let _ = view.update_in(cx, |v, window, cx| {
                v.engine.mark("external tools initialization ready");
                v.tools_hydrate(result, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn new(mut engine: Engine, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::load_workspaces(cx);
        let ai = ai::State::new(window, cx);
        let operations = operations::Panel::new(window, cx);
        engine.mark("GPUI window ready");
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search commits   (Ctrl+F)"));
        let branch_filter = cx
            .new(|cx| InputState::new(window, cx).placeholder("Filter branches or latest author…"));
        let description = cx.new(|cx| {
            InputState::new(window, cx)
                .multi_line(true)
                .placeholder("Summarize your changes")
        });
        let detail_text = cx.new(TextBlock::new);
        let diff_path = cx.new(TextBlock::new);
        let new_branch = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("New branch (optional)");
            state.set_value(engine.app.pending.branch.value.clone(), window, cx);
            state
        });
        let api = cx.new(|cx| InputState::new(window, cx).placeholder("API URL"));
        let project = cx.new(|cx| InputState::new(window, cx).placeholder("Project path"));
        let token = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("Access token")
        });
        let subscriptions = vec![
            cx.subscribe_in(&token, window, |v, state, event, window, cx| {
                if matches!(event, InputEvent::Focus)
                    && v.engine.app.settings.provider_index().is_some()
                    && state.read(cx).value() == crate::provider_settings::MASK
                {
                    window.defer(cx, |window, cx| {
                        window.dispatch_action(Box::new(gpui_component::input::SelectAll), cx);
                    });
                }
            }),
            cx.subscribe(&search, |v, state, event, cx| {
                if matches!(event, InputEvent::Change) {
                    v.graph_search_changed(&state.read(cx).value(), cx);
                }
            }),
            cx.subscribe(&branch_filter, |v, state, event, cx| {
                if matches!(event, InputEvent::Change) {
                    v.engine.app.branches.query = state.read(cx).value().to_string();
                    v.branch_matches = Matches::new(&v.engine.app.branches.query);
                    v.engine.app.branches.filter();
                    v.engine.app.branches.select(0);
                    v.changed(cx);
                }
            }),
            cx.subscribe(&description, |v, state, event, cx| {
                if matches!(event, InputEvent::Change) {
                    let was_blank = v.draft_text.trim().is_empty();
                    v.engine.app.pending.description.value = state.read(cx).value().to_string();
                    v.draft_text = v.engine.app.pending.description.value.clone();
                    if was_blank != v.draft_text.trim().is_empty() {
                        cx.notify();
                    }
                }
            }),
            cx.subscribe(&new_branch, |v, state, event, cx| {
                if matches!(event, InputEvent::Change) {
                    v.engine.app.pending.branch.value = state.read(cx).value().to_string();
                    cx.notify();
                }
            }),
        ];
        let task = cx.spawn_in(window, async move |view, cx| {
            loop {
                let Ok(messages) = view.update(cx, |v, _| v.engine.messages()) else { break; };
                let message =
                    futures_lite::future::or(async { messages.recv().await.ok() }, async {
                        Timer::after(Duration::from_millis(250)).await;
                        None
                    })
                    .await;
                if view
                    .update_in(cx, |v, window, cx| {
                        // A folder may have opened while this receiver was awaiting a message.
                        if !messages.same_channel(&v.engine.messages()) { return; }
                        let old = v.engine.app.graph_selected();
                        let saving = v.engine.app.settings.saving;
                        v.engine.tick(message);
                        v.poll_updates(cx);
                        v.sync_operations(window, cx);
                        v.ai_tick(window, cx);
                        v.sync_stashes(window, cx);
                        v.sync_diff_search(window, cx);
                        v.sync_cleanup(cx);
                        v.sync_avatars(cx);
                        v.sync_provider(cx);
                        v.poll_tool_discovery(window, cx);
                        if saving && !v.engine.app.settings.saving {
                            v.settings_identity = None;
                            v.avatars = Default::default();
                            v.invalidate_provider_search_labels();
                        }
                        if old != v.engine.app.graph_selected() {
                            v.graph_scroll.scroll_to_item(
                                v.engine.app.graph_selected(),
                                ScrollStrategy::Center,
                            );
                        }
                        v.sync_inputs(window, cx);
                        let dragging = v.selection.borrow().dragging;
                        if dragging {
                            v.scroll_selection(window, cx);
                        }
                        let remote_diff = matches!(v.scenario.as_deref(), Some("remote-diff" | "remote-pair"));
                        if !v.scenario_started && v.engine.autoquit_ready(Duration::from_millis(20))
                            && (!remote_diff || !v.engine.app.ghosts.is_empty())
                        {
                            v.scenario_started = true;
                            match v.scenario.as_deref() {
                                Some("commands" | "switcher" | "pull-help") => {
                                    v.command_phase = 1;
                                    cx.notify();
                                }
                                Some("landing-open") if v.engine.landing() => {
                                    if let Some(path) = std::env::var_os("GIT_RUSTLE_LANDING_REPO") {
                                        v.open_repository(path.into(), workspace_view::Open::Folder, window, cx);
                                    }
                                }
                                Some("landing-forget") if v.engine.landing() => {
                                    if let Some(path) = v.engine.recents.first().cloned() {
                                        v.engine.mark("forget repository requested");
                                        v.engine.forget_repository(path);
                                    }
                                }
                                Some("general-settings" | "general-tabs") => v.general_scenario_start(window, cx),
                                Some("branches-hierarchy" | "cleanup-review" | "cleanup-delete") => v.branch_cleanup_start(window, cx),
                                Some("ghost-checkout-existing" | "ghost-checkout-new" | "ghost-checkout-detached" | "ghost-checkout-menu") => v.ghost_checkout_start(cx),
                                Some("conflicts-merge" | "conflicts-rebase" | "conflicts-stash" | "conflicts-abort") => v.conflicts_start(cx),
                                Some("filter-visuals") => v.filter_scenario_start(window, cx),
                                Some("todo-graph" | "branch-sort" | "graph-hover" | "stash-panel" | "stash-apply" | "stash-delete" | "stash-create" | "external-tools" | "ref-storage") => v.todo_scenario_start(window, cx),
                                Some("toolbar-counts") => v.toolbar_scenario_start(window, cx),
                                Some("tag-dialog" | "tag-create") => {
                                    v.tag_scenario_start(v.scenario.as_deref() == Some("tag-create"), window, cx);
                                }
                                Some("operations" | "operations-create") => {
                                    v.operation_action(
                                        operations::Action::Open(
                                            operations::Dialog::Create,
                                            "HEAD".into(),
                                            "HEAD".into(),
                                        ),
                                        window,
                                        cx,
                                    );
                                    v.engine.mark("desktop operation requested");
                                    if v.scenario.as_deref() == Some("operations-create") {
                                        v.engine.request_operation(
                                            crate::git::operations::Request::Create {
                                                name: "bench-topic".into(),
                                                target: "HEAD".into(),
                                            },
                                        );
                                        v.engine.tick(None);
                                    }
                                }
                                Some("push-review" | "push-review-orange" | "push-review-red") => {
                                    v.engine.mark("desktop operation requested");
                                    v.operation_action(
                                        operations::Action::Open(
                                            operations::Dialog::Push,
                                            String::new(),
                                            String::new(),
                                        ),
                                        window,
                                        cx,
                                    );
                                }
                                Some("integrate-review" | "graph-menu") => {
                                    v.engine.mark("desktop operation requested");
                                    if let Some(id) = v.engine.app.selected_id() {
                                        if v.scenario.as_deref() == Some("graph-menu") {
                                            v.context_menu = Some(point(px(220.), px(210.)));
                                        } else {
                                            v.operation_action(
                                                operations::Action::Open(
                                                    operations::Dialog::Merge,
                                                    id.to_string(),
                                                    id.to_hex_with_len(12).to_string(),
                                                ),
                                                window,
                                                cx,
                                            );
                                        }
                                    }
                                }
                                Some("rebase-plan" | "rebase-scroll" | "rebase-edit") => {
                                    v.engine.mark("desktop operation requested");
                                    v.operation_action(
                                        operations::Action::Open(
                                            operations::Dialog::Plan,
                                            std::env::var("GIT_RUSTLE_REBASE_BASE").unwrap_or_else(|_| "HEAD~3".into()),
                                            "HEAD~3".into(),
                                        ),
                                        window,
                                        cx,
                                    );
                                    v.operation_action(operations::Action::Submit, window, cx);
                                }
                                Some("history" | "history-scroll" | "history-clear") => {
                                    v.engine.mark("desktop operation requested");
                                    v.operation_action(operations::Action::History, window, cx);
                                }
                                Some("status-panels") => {
                                    v.toggle_status_panel(status::Panel::Details);
                                    v.scroll_step = 1;
                                    v.frame_start = Some(Instant::now());
                                    cx.notify();
                                }
                                Some("update-available") => {
                                    v.scroll_step = 1;
                                    v.frame_start = Some(Instant::now());
                                    cx.notify();
                                }
                                Some("checkout-dialog") => {
                                    // This shared read-only scenario measures the
                                    // remaining detached confirmation, never a
                                    // now-unambiguous branch checkout.
                                    let id=v.engine.app.history.commits[1].id;
                                    v.engine.app.confirm_checkout(vec![crate::checkout::Request::Commit {id,remote:None}]);
                                    assert!(v.engine.app.checkout_confirmation.is_some());
                                    v.scroll_step = 1;
                                    v.frame_start = Some(Instant::now());
                                    cx.notify();
                                }
                                Some("avatar-cache" | "avatar-cache-busy") => {
                                    v.avatars = Default::default();
                                    v.reset_avatar_repository();
                                    // Exercise cached delivery behind a stuck network job.
                                    v.avatars.block_network_for_scenario(v.scenario.as_deref() == Some("avatar-cache-busy"));
                                    v.engine.mark("avatar cache requested");
                                    v.graph_scroll.scroll_to_item(0, ScrollStrategy::Top);
                                    cx.notify();
                                }
                                Some("scroll" | "graph-resize" | "avatar-scroll" | "avatar-reuse-scroll") => {
                                    if matches!(v.scenario.as_deref(), Some("avatar-scroll" | "avatar-reuse-scroll")) {
                                        let path = std::env::var_os("GIT_RUSTLE_AVATAR_FIXTURE").expect("avatar image fixture required");
                                        let bytes = std::fs::read(path).expect("read avatar fixture");
                                        let format = crate::remote::requests::image_format(&bytes).expect("PNG, JPEG or WebP avatar fixture");
                                        let image = std::sync::Arc::new(Image::from_bytes(format, bytes));
                                        if v.scenario.as_deref() == Some("avatar-reuse-scroll") {
                                            v.avatars.reuse_scenario_image = Some(image);
                                            v.avatars.seed_reuse_scenario();
                                        } else { v.avatars.scenario_image = Some(image); }
                                    }
                                    v.scroll_step = 1;
                                    v.frame_start = Some(Instant::now());
                                    v.graph_scroll.scroll_to_item(0, ScrollStrategy::Top);
                                    cx.notify();
                                }
                                Some("pending-diff") => v.action(Action::Diff, window, cx),
                                Some("commit-details" | "commit-diff") => {
                                    v.action(Action::Select(1, false), window, cx);
                                    if v.scenario.as_deref() == Some("commit-diff") {
                                        v.action(Action::Diff, window, cx);
                                    }
                                }
                                Some("branches") => v.action(Action::Branches, window, cx),
                                Some(
                                    "diff" | "diff-scroll" | "diff-pan" | "wrap-scroll" | "tabs",
                                ) => {
                                    v.action(Action::Head, window, cx);
                                    v.action(Action::Diff, window, cx);
                                }
                                Some("search" | "search-scroll") => {
                                    v.search
                                        .update(cx, |s, cx| s.set_value("m: merge", window, cx));
                                }
                                Some("settings" | "settings-project" | "settings-gitlab" | "settings-github" | "theme-toggle" | "settings-tabs" | "settings-cache" | "settings-cache-clear") => {
                                    v.action(Action::Settings, window, cx);
                                }
                                Some("compare") => {
                                    v.action(Action::Select(0, false), window, cx);
                                    v.action(Action::Select(1, true), window, cx);
                                    v.action(Action::Diff, window, cx);
                                }
                                Some("remote-diff" | "remote-pair") => {
                                    let remote_row = v.engine.app.history.commits.iter().position(|c| v.engine.app.ghosts.contains_key(&c.id)).unwrap();
                                    v.engine.mark("remote diff requested");
                                    v.action(Action::Select(remote_row, false), window, cx);
                                    if v.scenario.as_deref() == Some("remote-pair") {
                                        let head = v.engine.app.head_id().unwrap();
                                        let local_row = v.engine.app.history.index_of(&head).unwrap();
                                        v.action(Action::Select(local_row, true), window, cx);
                                    }
                                    v.action(Action::Diff, window, cx);
                                }
                                Some("request-branches" | "request-branches-menu") => {
                                    v.action(Action::NewRequest("FeatureA".into()), window, cx);
                                }
                                Some("request-open") => {
                                    let source = v.engine.app.refs.as_ref()
                                        .and_then(|r| r.head_branch.clone()).unwrap_or_default();
                                    v.action(Action::NewRequest(source), window, cx);
                                }
                                Some("request-compose" | "request-edit" | "request-tabs" | "request-clear") => {
                                    v.request_scenario(window, cx);
                                }
                                Some("compare-menu") => {
                                    v.action(Action::Select(0, false), window, cx);
                                    v.action(Action::Select(1, true), window, cx);
                                    v.action(Action::Checkout, window, cx);
                                    assert!(v.engine.app.checkout_confirmation.is_none());
                                    v.context_menu = Some(point(px(220.), px(210.)));
                                    cx.notify();
                                }
                                _ => v.improvement_scenario_start(window, cx),
                            }
                        }
                        v.improvement_scenario_tick(window, cx);
                        v.general_scenario_tick(window, cx);
                        v.appearance_scenario_tick(window, cx);
                        v.tools_tick(window, cx);
                        v.ai_scenario_tick(window, cx);
                        if v.scenario_started && v.scenario.as_deref() == Some("settings-cache-clear")
                            && !v.image_cache.busy && v.image_cache.stats.is_some()
                            && !v.image_cache.cleared
                        {
                            let root = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("isolated app data required"));
                            assert_eq!(std::fs::read_to_string(root.join("cache-benchmark-fixture")).unwrap(), "disposable image cache benchmark");
                            v.action(Action::ClearImages, window, cx);
                        }
                        if v.scenario_started && v.scenario.as_deref() == Some("history-clear")
                            && v.history_scenario_ready() && !v.engine.operation_error
                        {
                            v.engine.mark("desktop clear requested");
                            v.operation_action(operations::Action::ReviewClear, window, cx);
                            v.operation_action(operations::Action::ClearHistory, window, cx);
                        }
                        if v.scenario_started && v.scroll_step == 0 {
                            let ready = match v.scenario.as_deref() {
                                Some("history-scroll") => v.history_scenario_ready(),
                                Some("request-edit" | "request-tabs" | "request-clear") => v.composer.is_some(),
                                Some("rebase-scroll" | "rebase-edit") => v.rebase_scenario_ready(),
                                Some("settings-tabs") => {
                                    v.engine.app.settings.open && !v.engine.app.settings.busy
                                }
                                Some("search-scroll") => v
                                    .engine
                                    .app
                                    .search
                                    .result
                                    .as_ref()
                                    .is_some_and(|r| r.done && !r.rows.is_empty()),
                                Some("files-scroll") => v
                                    .engine
                                    .app
                                    .details_changes
                                    .as_ref()
                                    .is_some_and(|c| c.loaded && !c.tree.visible.is_empty()),
                                Some("diff-scroll" | "diff-pan" | "wrap-scroll" | "tabs") => {
                                    matches!(&v.engine.app.mode,
                                    Mode::Diff(d) if d.diff.as_ref().is_some_and(|d| d.syntax.is_some()))
                                }
                                _ => false,
                            };
                            if ready {
                                if v.scenario.as_deref() == Some("wrap-scroll") {
                                    v.action(Action::Wrap, window, cx);
                                }
                                v.scroll_step = 1;
                                v.frame_start = Some(Instant::now());
                                cx.notify();
                            }
                        }
                        if v.engine.app.needs_redraw {
                            v.engine.app.needs_redraw = false;
                            cx.notify();
                        }
                        let autoquit = std::env::var("GIT_RUSTLE_AUTOQUIT")
                            .ok()
                            .and_then(|s| s.parse().ok());
                        if autoquit.is_some_and(|ms| {
                            v.engine.autoquit_ready(Duration::from_millis(ms))
                                && (v.scenario.is_none() || v.scenario_presented)
                                && !v.tools_config_busy()
                        }) || (v.close_requested
                            && !v.updates.installing
                            && !v.composer.as_ref().is_some_and(|c| c.busy())
                            && !v.engine.operation_busy
                            && !v.engine.repository_edit_busy
                            && !v.engine.recents_loading
                            && !v.engine.app.pending.busy
                            && !v.engine.app.branches.busy
                            && !v.engine.app.settings.saving
                            && !v.workspaces.saving
                            && !v.tools_config_busy())
                        {
                            if let Some(path) = std::env::var_os("GIT_RUSTLE_DUMP") {
                                let _ = std::fs::write(path, v.snapshot(cx));
                            }
                            cx.quit();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        let diff_scroll = UniformListScrollHandle::new();
        let select_focus = cx.focus_handle();
        select_focus.focus(window);
        Self {
            commands: None,
            appearance: Default::default(),
            ai,
            updates: Default::default(),
            composer: None,
            avatars: Default::default(),
            provider: Default::default(),
            image_cache: Default::default(),
            improvement_bench: Default::default(),
            refresh_bench: Default::default(),
            toolbar_bench: Default::default(),
            filter_bench: Default::default(),
            general_bench: Default::default(),
            graph_polish: Default::default(),
            graph_hover: Default::default(),
            graph_selected_path: Default::default(),
            base_diff: Default::default(),
            multi_details: Default::default(),
            graph_features: Default::default(),
            graph_context: Default::default(),
            todo_bench: Default::default(),
            ghost_checkout_bench: Default::default(),
            conflicts_bench: Default::default(),
            picking_directory: false,
            workspaces: Default::default(),
            engine,
            operations,
            stashes: Default::default(),
            cleanup: Default::default(),
            branch_views: Default::default(),
            title_project: String::new(),
            tools: Default::default(),
            ref_storage: Default::default(),
            search,
            search_field: "",
            matches: Matches::default(),
            branch_matches: Matches::default(),
            selected_commits: Default::default(),
            branch_filter,
            description,
            new_branch,
            api,
            project,
            token,
            graph_scroll: UniformListScrollHandle::new(),
            diff_files_scroll: UniformListScrollHandle::new(),
            context_menu: None,
            context_menu_group: None,
            pending_discard: None,
            discard_batch: None,
            discard_scenario: pending_discard::Scenario::default(),
            settings_loaded: false,
            branches_loaded: false,
            graph_width: None,
            resizing_graph: false,
            word_wrap: false,
            wrap_anchor: None,
            wrap_layout: Default::default(),
            files_scroll: UniformListScrollHandle::new(),
            branches_scroll: UniformListScrollHandle::new(),
            diff_horizontal: crate::desktop_scroll::DiffScroll::new(diff_scroll.clone()),
            diff_scroll,
            hovered_scroll: [false; 8],
            notice: String::new(),
            feedback: None,
            status_panel: None,
            close_requested: false,
            settings_identity: None,
            draft_text: String::new(),
            _subscriptions: subscriptions,
            _task: Some(task),
            detail_id: None,
            detail_text,
            diff_path,
            diff_find: Default::default(),
            pane_width: 390.,
            resizing: false,
            diff_sidebar: 320.,
            diff_resize_offset: None,
            viewport_rows: [0; 4],
            scenario: std::env::var("GIT_RUSTLE_SCENARIO").ok(),
            scenario_started: false,
            command_phase: 0,
            scenario_presented: false,
            scroll_step: 0,
            frame_samples: Vec::new(),
            frame_start: None,
            selection: Default::default(),
            select_focus,
        }
    }
    fn sync_window_title(&mut self, window: &mut Window) {
        let title_project = if self.engine.landing() || self.workspaces.welcome {
            ""
        } else {
            &self.engine.app.repo_name
        };
        if self.title_project != title_project {
            self.title_project = title_project.to_owned();
            window.set_window_title(&if title_project.is_empty() {
                "Git Rustle".to_owned()
            } else {
                format!("{title_project} — Git Rustle")
            });
        }
    }
    fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_window_title(window);
        self.sync_multi_details(cx);
        if self.operations.tab != Some(Tab::Conflicts) {
            self.engine.app.inspect_commit(None);
        }
        self.sync_request_repository();
        let app = &self.engine.app;
        if app.pending.description.value != self.draft_text {
            self.draft_text = app.pending.description.value.clone();
            self.description
                .update(cx, |s, cx| s.set_value(self.draft_text.clone(), window, cx));
            self.new_branch.update(cx, |s, cx| {
                s.set_value(app.pending.branch.value.clone(), window, cx)
            });
        }
        if app.settings.open && !app.settings.busy {
            let key = (
                app.settings.session,
                app.settings.page,
                app.settings.project_selected,
            );
            if self.settings_identity != Some(key) {
                self.settings_identity = Some(key);
                if app.settings.page == 0 {
                    let project = app
                        .settings
                        .projects
                        .get(app.settings.project_selected)
                        .and_then(|d| {
                            d.project
                                .clone()
                                .or_else(|| d.remote().ok().map(|r| r.project))
                        })
                        .unwrap_or_default();
                    self.project
                        .update(cx, |s, cx| s.set_value(project, window, cx));
                } else if let Some(index) = app.settings.provider_index() {
                    let d = &app.settings.providers[index];
                    self.api
                        .update(cx, |s, cx| s.set_value(d.url.clone(), window, cx));
                    self.token
                        .update(cx, |s, cx| s.set_value(d.token_text(), window, cx));
                }
            }
        }
        let details = app
            .details
            .as_ref()
            .filter(|d| Some(d.id) == app.details_id());
        let id = details.map(|d| d.id);
        if id != self.detail_id {
            self.detail_id = id;
            let document = details
                .map(crate::desktop_details::document)
                .unwrap_or_default();
            self.detail_text.update(cx, |s, cx| {
                s.set_document(document, &app.search.text.value, cx)
            });
        }
        self.detail_text
            .update(cx, |s, cx| s.set_query(&app.search.text.value, cx));
        let path = match &app.mode {
            Mode::Diff(d) => d
                .current_change()
                .map(|c| c.path.clone())
                .unwrap_or_default(),
            _ => String::new(),
        };
        self.diff_path.update(cx, |s, cx| s.set(path, "", cx));
    }
    fn changed(&mut self, cx: &mut Context<Self>) {
        if self.operations.tab != Some(Tab::Conflicts) {
            self.engine.app.inspect_commit(None);
        }
        self.engine.app.needs_redraw = true;
        self.engine.tick(None);
        cx.notify();
    }
    fn graph_search_changed(&mut self, text: &str, cx: &mut Context<Self>) {
        let app = &mut self.engine.app;
        let was_active = app.search.active();
        let selected = self.selected_commits.last(app.selected_id());
        app.search.text.value = search_query(self.search_field, text);
        self.matches = Matches::new(&app.search.text.value);
        app.search.changed();
        if was_active
            && !app.search.active()
            && let Some(index) = selected.and_then(|id| app.history.index_of(&id))
        {
            app.select(index);
            self.graph_scroll
                .scroll_to_item(app.graph_selected(), ScrollStrategy::Center);
        }
        self.changed(cx);
    }
    fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.updates.open
            || self.engine.app.checkout_confirmation.is_some()
            || self.operations.modal_open()
            || self.composer.as_ref().is_some_and(|c| c.active)
            || self.operations.tab.is_some()
            || self.engine.app.settings.open
            || self.stashes.open
            || self.cleanup.open
        {
            return false;
        }
        if matches!(self.engine.app.mode, Mode::Diff(_)) {
            self.focus_diff_search(window, cx);
            return true;
        }
        let input = if self.engine.app.branches.open {
            &self.branch_filter
        } else {
            &self.search
        };
        input.update(cx, |s, cx| s.focus(window, cx));
        true
    }
    fn clear_active_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.updates.open
            || self.engine.app.checkout_confirmation.is_some()
            || self.operations.modal_open()
            || self.ref_storage.confirming
            || self.composer.as_ref().is_some_and(|c| c.active)
            || self.operations.tab.is_some()
            || self.engine.app.settings.open
            || self.stashes.open
            || self.cleanup.open
            || self.status_panel.is_some()
            || self.context_menu.is_some()
            || self.pending_discard.is_some()
        {
            return false;
        }
        if matches!(self.engine.app.mode, Mode::Diff(_)) && !self.engine.app.branches.open {
            if !self.diff_search_active() {
                return false;
            }
            self.clear_diff_search(window, cx);
        } else if self.engine.app.branches.open {
            if self.branch_filter.read(cx).value().trim().is_empty() {
                return false;
            }
            self.branch_filter
                .update(cx, |s, cx| s.set_value("", window, cx));
        } else {
            if !search_has_terms(&self.search.read(cx).value()) {
                return false;
            }
            self.search.update(cx, |s, cx| s.set_value("", window, cx));
        }
        true
    }
    fn scroll_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let bounds = self.diff_horizontal.bounds.get();
        let pointer = window.mouse_position();
        if pointer.x < bounds.left() || pointer.x > bounds.right() {
            return;
        }
        let down = pointer.y >= bounds.bottom();
        if !down && pointer.y >= bounds.top() {
            return;
        }
        let Mode::Diff(view) = &self.engine.app.mode else {
            return;
        };
        let Some(diff) = &view.diff else { return };
        let mut s = self.selection.borrow_mut();
        let Some((id, right)) = s.id else { return };
        if id != view.id || diff.rows.is_empty() {
            return;
        }
        let total = if self.word_wrap {
            self.wrap_layout.rows.len()
        } else {
            diff.rows.len()
        };
        let top =
            (-f32::from(self.diff_scroll.0.borrow().base_handle.offset().y) / 24.).max(0.) as usize;
        let top = if down {
            top.saturating_add(3)
        } else {
            top.saturating_sub(3)
        }
        .min(total.saturating_sub(1));
        self.diff_scroll.scroll_to_item(top, ScrollStrategy::Top);
        let end = if down {
            top + (f32::from(bounds.size.height) / 24.).floor().max(1.) as usize - 1
        } else {
            top
        }
        .min(total.saturating_sub(1));
        let wrapped = self.word_wrap.then(|| &self.wrap_layout.rows[end]);
        let source = wrapped.map_or(end, |r| r.source);
        if let diff::Row::Line { left, right: r } = &diff.rows[source]
            && let Some(line) = if right { r.as_ref() } else { left.as_ref() }
        {
            let span = wrapped.and_then(|r| r.sides[usize::from(right)].as_ref());
            s.end = (
                source,
                if down {
                    span.map_or(line.text.len(), |r| r.end)
                } else {
                    span.map_or(0, |r| r.start)
                },
            );
        }
        cx.notify();
    }
    fn action(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if let Action::Ai(action) = action {
            self.ai_action(action, window, cx);
            return;
        }
        if self.ai.show_result {
            return;
        }
        if matches!(
            action,
            Action::Commit
                | Action::Checkout
                | Action::CheckoutCommit(_)
                | Action::Confirm(_)
                | Action::Refresh
                | Action::ForceRefresh
        ) {
            self.clear_ai_feedback();
        }
        if matches!(action, Action::DiffBaseChoose) {
            self.start_base_diff_choose(cx);
            return;
        }
        if matches!(action, Action::DiffBase) {
            self.start_base_diff(None, cx);
            return;
        }
        if self.updates.open {
            return;
        }
        if let Action::AppearanceTheme(theme) = action {
            self.set_appearance_theme(theme, window, cx);
            return;
        }
        if self.ref_storage.confirming && !matches!(action, Action::RefStorage(_)) {
            return;
        }
        if let Action::RefStorage(action) = action {
            self.ref_storage_action(action, cx);
            return;
        }
        if self.engine.repository_edit_busy
            && matches!(
                action,
                Action::Commit
                    | Action::Checkout
                    | Action::CheckoutCommit(_)
                    | Action::Confirm(_)
                    | Action::SaveSettings
            )
        {
            return;
        }
        if self.status_panel == Some(status::Panel::Details) {
            self.status_panel = None;
        }
        if matches!(
            action,
            Action::SettingsTab(_)
                | Action::SettingsRemote(_)
                | Action::SaveSettings
                | Action::ForgetToken
        ) && self.settings_identity.is_some()
            && !self.engine.app.settings.busy
        {
            let s = &mut self.engine.app.settings;
            if s.page == 0 {
                if let Some(d) = s.projects.get_mut(s.project_selected) {
                    d.project = Some(self.project.read(cx).value().to_string());
                }
            } else if let Some(index) = s.provider_index() {
                let d = &mut s.providers[index];
                d.url = self.api.read(cx).value().to_string();
                d.set_token_text(self.token.read(cx).value().to_string());
            }
        }
        if matches!(action, Action::File(_) | Action::Diff) {
            *self.selection.borrow_mut() = Default::default();
            self.diff_horizontal.set_x(px(0.));
        }
        self.context_menu = None;
        self.context_menu_group = None;
        self.pending_discard = None;
        self.discard_batch = None;
        if let Action::OpenProviderUrl(url) = action {
            if crate::remote::requests::safe_web_url(&url) {
                cx.open_url(&url);
            }
            cx.notify();
            return;
        }
        if let Action::NewRequest(source) = action {
            self.open_request(source, window, cx);
            return;
        }
        if let Action::Stashes(action) = action {
            self.stash_action(*action, window, cx);
            return;
        }
        if let Action::Tools(action) = action {
            self.tools_action(*action, window, cx);
            return;
        }
        if let Some(c) = &mut self.composer {
            if let Action::Tab(tab) = action {
                c.active = tab == Tab::Request;
            } else if matches!(
                action,
                Action::Head
                    | Action::Branches
                    | Action::Settings
                    | Action::Diff
                    | Action::JumpBranch
            ) {
                c.active = false;
            }
        }
        if let Action::Operation(action) = action {
            self.operation_action(*action, window, cx);
            return;
        }
        if matches!(
            action,
            Action::Tab(_)
                | Action::Head
                | Action::Branches
                | Action::Settings
                | Action::Diff
                | Action::JumpBranch
        ) {
            self.stashes.open = matches!(action, Action::Tab(Tab::Stashes));
            self.cleanup.open = matches!(action, Action::Tab(Tab::Cleanup));
            self.operations.tab = match action {
                Action::Tab(tab @ (Tab::Rebase | Tab::Conflicts)) => Some(tab),
                _ => None,
            };
        }
        if self.engine.operation_busy
            && matches!(
                action,
                Action::Commit
                    | Action::Checkout
                    | Action::CheckoutCommit(_)
                    | Action::Confirm(_)
                    | Action::SaveSettings
            )
        {
            return;
        }
        if matches!(action, Action::ForceRefresh) {
            // A coalesced repository check must still queue a fresh stash list
            // when the preceding list is already in flight.
            self.invalidate_stashes();
            if self.engine.full_refresh_pending() {
                cx.notify();
                return;
            }
            self.refresh_provider();
        }
        if matches!(action, Action::Tab(Tab::Stashes | Tab::Cleanup)) {
            self.engine.app.park_diff();
            self.engine.app.settings.open = false;
            self.engine.app.branches.open = false;
            if matches!(action, Action::Tab(Tab::Stashes)) {
                self.stash_action(stashes::Action::Open, window, cx);
            } else {
                self.cleanup_action(cleanup::Action::Open, window, cx);
            }
            return;
        }
        let app = &mut self.engine.app;
        if matches!(
            action,
            Action::Select(_, _) | Action::Head | Action::JumpBranch
        ) {
            app.begin_navigation();
        }
        match action {
            Action::Ai(_) => unreachable!(),
            Action::OpenProviderUrl(_) => unreachable!(),
            Action::NewRequest(_) => unreachable!(),
            Action::Operation(_) => unreachable!(),
            Action::Stashes(_) => unreachable!(),
            Action::Tools(_) => unreachable!(),
            Action::RefStorage(_) | Action::DiffBase | Action::DiffBaseChoose => unreachable!(),
            Action::Refresh => app.request_refresh(RefreshMode::Smart),
            Action::ForceRefresh => app.request_refresh(RefreshMode::Full),
            Action::Head => {
                self.selected_commits.clear();
                if app.settings.saving {
                    return;
                }
                app.go_to_head();
                self.search.update(cx, |s, cx| s.set_value("", window, cx));
            }
            Action::Branches | Action::Tab(Tab::Branches) => {
                app.park_diff();
                app.settings.open = false;
                if !self.branches_loaded {
                    app.branches.show(app.refs.as_ref());
                    self.branches_loaded = true;
                } else {
                    app.branches.resume();
                }
            }
            Action::Settings | Action::Tab(Tab::Settings) => {
                app.park_diff();
                app.branches.open = false;
                if !self.settings_loaded {
                    app.settings.show();
                    self.settings_loaded = true;
                } else {
                    app.settings.open = true;
                }
            }
            Action::Tab(tab) => {
                app.settings.open = false;
                app.branches.open = false;
                app.branches.pending_jump = None;
                if tab == Tab::Diff {
                    app.resume_diff();
                } else {
                    app.park_diff();
                }
            }
            Action::Wrap => {
                let top = (-f32::from(self.diff_scroll.0.borrow().base_handle.offset().y) / 24.)
                    .max(0.) as usize;
                self.wrap_anchor = Some(if self.word_wrap {
                    self.wrap_layout.source(top)
                } else {
                    top
                });
                self.word_wrap = !self.word_wrap;
                self.diff_horizontal.set_x(px(0.));
            }
            Action::Explorer | Action::Terminal => {
                let terminal = matches!(action, Action::Terminal);
                let path = self.engine.repository_path();
                let weak = cx.entity().downgrade();
                cx.spawn(async move |_, cx| {
                    let result = cx
                        .background_executor()
                        .spawn(async move { crate::desktop_shell::open(&path, terminal) })
                        .await;
                    if let Err(error) = result {
                        let _ = weak.update(cx, |v, cx| {
                            v.notice = error;
                            cx.notify();
                        });
                    }
                })
                .detach();
                return;
            }
            Action::Select(i, control) => {
                let id = app.history_index(i).map(|i| app.history.commits[i].id);
                self.selected_commits.click(id, app.selected_id(), control);
                app.select_graph(i);
            }
            Action::SearchField(prefix) => {
                self.search_field = prefix;
                let text = self.search.read(cx).value().to_string();
                let text = text.trim();
                let value = if matches!(text.get(..2), Some("m:" | "a:" | "s:" | "f:")) {
                    text[2..].trim_start()
                } else {
                    text
                };
                self.search.update(cx, |s, cx| {
                    s.set_value(value.to_string(), window, cx);
                    s.focus(window, cx);
                });
            }
            Action::Diff => {
                if app.pending.selected {
                    app.open_diff();
                } else {
                    app.open_selected_diff(&self.selected_commits.ids(app.selected_id()));
                }
                self.diff_scroll.scroll_to_item(0, ScrollStrategy::Top);
            }
            Action::CheckoutCommit(id) => {
                if !app.pending.busy && !app.branches.busy && !self.engine.repository_edit_busy {
                    app.confirm_checkout(vec![crate::checkout::Request::Commit {
                        id,
                        remote: app.ghost_sources.get(&id).cloned(),
                    }]);
                }
            }
            Action::Checkout => {
                if !app.pending.selected
                    && let Some(id) = self.selected_commits.checkout_target(app.selected_id())
                {
                    app.confirm_commit_checkout(id);
                }
            }
            Action::Commit => app.request_commit(),
            Action::CopySha1 => {
                if let Some(id) = app.details_id() {
                    cx.write_to_clipboard(ClipboardItem::new_string(id.to_string()));
                    self.feedback("Commit SHA copied", cx);
                }
                return;
            }
            Action::CheckAll(value) => {
                if !app.pending.busy
                    && let Some(cs) = app.active_changes_mut()
                {
                    cs.set_all_checked(value);
                }
            }
            Action::Check(node) => {
                if !app.pending.busy
                    && let Some(cs) = app.active_changes_mut()
                {
                    cs.toggle_checked(node);
                }
            }
            Action::Expand(value) => {
                if let Some(cs) = app.active_changes_mut() {
                    cs.tree.set_all_expanded(value);
                }
            }
            Action::File(node) => {
                if let Some(cs) = app.active_changes_mut() {
                    if cs.tree.nodes[node].is_folder() {
                        cs.tree.toggle(node);
                    } else if let Some(file) = cs.tree.nodes[node].file {
                        if matches!(app.mode, Mode::Graph) {
                            app.open_diff();
                        }
                        if let Some(v) = app.diff_view_mut() {
                            v.show(Some(file));
                            self.operations.tab = None;
                        }
                        self.diff_scroll.scroll_to_item(0, ScrollStrategy::Top);
                    }
                }
            }
            Action::Branch(i) => app.branches.select(i),
            Action::BranchSort(column) => {
                app.branches.set_sort(column);
                self.branches_scroll
                    .scroll_to_item(app.branches.selected, ScrollStrategy::Center);
            }
            Action::JumpBranch => {
                self.selected_commits.clear();
                if let Some(target) = app.branches.chosen().map(|e| e.target.clone())
                    && let Ok(id) = gix::ObjectId::from_hex(target.sha.as_bytes())
                {
                    app.clear_search();
                    if let Some(i) = app.history.index_of(&id) {
                        app.select(i);
                        app.branches.open = false;
                    } else if target
                        .remote
                        .as_ref()
                        .is_some_and(|r| app.branches.remotes.contains_key(r))
                    {
                        app.branches
                            .preview_targets
                            .retain(|t| t.remote != target.remote || t.name != target.name);
                        app.branches.preview_targets.push(target);
                        app.branches.pending_jump = Some(id);
                        app.branches.preview_requested = true;
                        app.branches.status = "Loading remote history…".into();
                    }
                    self.search.update(cx, |s, cx| s.set_value("", window, cx));
                }
            }
            Action::CancelCheckout => app.checkout_confirmation = None,
            Action::Confirm(i) => {
                if !app.branches.busy
                    && !app.pending.busy
                    && let Some(dialog) = app.checkout_confirmation.take()
                {
                    app.checkout_request = dialog.choices.get(i).cloned();
                    if app.checkout_request.is_some() && !self.engine.operation_error {
                        self.engine.operation_status.clear();
                    }
                }
            }
            Action::SettingsTab(i) => {
                if !app.settings.busy && i <= ai::SETTINGS_PAGE {
                    app.settings.page = i;
                }
            }
            Action::SettingsRemote(i) => {
                if !app.settings.busy {
                    app.settings.project_selected = i;
                }
            }
            Action::SettingsProvider(provider) => {
                if !app.settings.busy
                    && let Some(d) = app.settings.projects.get_mut(app.settings.project_selected)
                {
                    d.provider = provider.map(str::to_string);
                }
            }
            Action::SaveSettings => app.settings.save_page(),
            Action::ClearImages => {}
            Action::CheckUpdates => {}
            Action::AppearanceTheme(_) => unreachable!(),
            Action::ForgetToken => {
                if !app.settings.busy
                    && let Some(index) = app.settings.provider_index()
                {
                    let d = &mut app.settings.providers[index];
                    d.forget = !d.forget;
                    d.token.clear();
                    self.settings_identity = None;
                }
            }
        }
        if matches!(action, Action::Head | Action::JumpBranch) {
            self.graph_scroll
                .scroll_to_item(app.graph_selected(), ScrollStrategy::Center);
        }
        if app.settings.page == crate::settings::GENERAL_PAGE
            && matches!(
                action,
                Action::Settings
                    | Action::Tab(Tab::Settings)
                    | Action::SettingsTab(crate::settings::GENERAL_PAGE)
                    | Action::ClearImages
            )
        {
            self.image_cache_request(matches!(action, Action::ClearImages), cx);
        }
        if matches!(action, Action::CheckUpdates) {
            self.request_update_check(cx);
        }
        self.engine
            .app
            .set_details_selection(&self.selected_commits.ids(self.engine.app.selected_id()));
        self.changed(cx);
        self.sync_inputs(window, cx);
    }
    fn checkout_choice(
        &self,
        index: usize,
        choice: &crate::checkout::Request,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        use crate::checkout::Request;
        let (symbol, action, target, description, branch) = match choice {
            Request::Branch(t) => (
                "branch",
                "SWITCH BRANCH",
                t.label(),
                if t.remote.is_some() {
                    "Use a local branch that tracks this remote."
                } else {
                    "Continue working on this branch."
                },
                true,
            ),
            Request::FetchBranch(t) => (
                "cloud",
                "PULL BRANCH",
                format!("Pull {}", t.name),
                "Fetch latest changes and check out this branch. Local updates must fast-forward.",
                true,
            ),
            Request::DetachedBranch(t) => (
                "commit",
                "DETACHED HEAD",
                t.label(),
                "Inspect the selected tip. Fetch this branch if its objects are missing.",
                false,
            ),
            Request::Commit { id, remote } => (
                "commit",
                "DETACHED HEAD",
                id.to_hex_with_len(12).to_string(),
                if remote.is_some() {
                    "Inspect this commit; download missing objects if needed."
                } else {
                    "Inspect this commit in detached HEAD mode."
                },
                false,
            ),
        };
        let full_target = match choice {
            Request::Commit { id, .. } => id.to_string(),
            _ => target.clone(),
        };
        row()
            .id(("choice", index))
            .w_full()
            .flex_shrink_0()
            .p_3()
            .gap_3()
            .rounded_md()
            .border_1()
            .border_color(rgb(palette().line))
            .bg(rgb(palette().control))
            .cursor_pointer()
            .hover(|s| {
                s.bg(rgb(palette().hover))
                    .border_color(rgb(palette().accent))
            })
            .tooltip(move |w, cx| {
                gpui_component::tooltip::Tooltip::new(format!("{full_target}\n{description}"))
                    .build(w, cx)
            })
            .child(
                row()
                    .size(px(36.))
                    .flex_shrink_0()
                    .justify_center()
                    .rounded_md()
                    .bg(rgb(if branch {
                        palette().selected
                    } else {
                        palette().panel
                    }))
                    .child(icon(symbol).size(px(20.)).text_color(rgb(if branch {
                        palette().accent
                    } else {
                        palette().muted
                    }))),
            )
            .child(
                column()
                    .flex_1()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(10.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(if branch {
                                palette().accent
                            } else {
                                palette().muted
                            }))
                            .child(action),
                    )
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_ellipsis()
                            .child(target),
                    ),
            )
            .child(icon("next").text_color(rgb(palette().muted)))
            .on_click(
                cx.listener(move |v, _, window, cx| v.action(Action::Confirm(index), window, cx)),
            )
    }

    fn button(
        &self,
        id: &'static str,
        text: impl Into<SharedString>,
        action: Action,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let icon_name = match action {
            Action::Refresh | Action::ForceRefresh => Some("refresh"),
            Action::Operation(ref a) => match a.as_ref() {
                operations::Action::Pull => Some("pull"),
                operations::Action::Open(operations::Dialog::Push, ..) => Some("push"),
                operations::Action::Open(operations::Dialog::Create, ..) => Some("branch-add"),
                _ => None,
            },
            Action::Settings => Some("settings"),
            Action::Wrap => Some("wrap"),
            Action::Explorer => Some("folder"),
            Action::Terminal => Some("terminal"),
            Action::Head => Some("head"),
            Action::Branches => Some("branch"),
            Action::Diff => Some("diff"),
            Action::Checkout => Some("checkout"),
            Action::CopySha1 => Some("copy"),
            Action::CheckAll(true) => Some("check-all"),
            Action::CheckAll(false) => Some("uncheck-all"),
            Action::Expand(true) => Some("expand"),
            Action::Expand(false) => Some("collapse"),

            _ => None,
        };
        let text: SharedString = text.into();
        let enabled = (!self.engine.repository_edit_busy
            || !matches!(
                action,
                Action::Commit
                    | Action::Checkout
                    | Action::CheckoutCommit(_)
                    | Action::Confirm(_)
                    | Action::SaveSettings
            ))
            && (!matches!(action, Action::ClearImages)
                || (self.engine.app.settings.page == crate::settings::GENERAL_PAGE
                    && !self.image_cache.busy
                    && self.image_cache.stats.is_some()))
            && (!matches!(action, Action::CheckUpdates) || self.update_check_enabled())
            && (!matches!(action, Action::Diff)
                || self.engine.app.pending.selected
                || matches!(
                    self.selected_commits
                        .ids(self.engine.app.selected_id())
                        .len(),
                    1 | 2
                ))
            && (!matches!(
                action,
                Action::SettingsTab(_)
                    | Action::SettingsRemote(_)
                    | Action::SettingsProvider(_)
                    | Action::SaveSettings
                    | Action::ForgetToken
            ) || !self.engine.app.settings.busy)
            && (!matches!(action, Action::Operation(_))
                || (!self.engine.operation_busy
                    && !self.engine.app.pending.busy
                    && !self.engine.app.branches.busy
                    && !self.engine.app.settings.saving)
                || matches!(&action, Action::Operation(a) if matches!(a.as_ref(), operations::Action::Cancel)))
            && (!matches!(action, Action::SaveSettings)
                || (self.engine.app.settings.provider_index().is_some()
                    || (self.engine.app.settings.page == 0
                        && !self.engine.app.settings.projects.is_empty())));
        let active = match action {
            Action::SettingsTab(i) => self.engine.app.settings.page == i,
            Action::SettingsProvider(provider) => self
                .engine
                .app
                .settings
                .projects
                .get(self.engine.app.settings.project_selected)
                .is_some_and(|d| d.provider.as_deref() == provider),
            Action::Wrap => self.word_wrap,
            _ => false,
        };
        let save = matches!(action, Action::SaveSettings | Action::Commit);
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .flex_shrink_0()
            .px_2()
            .h(px(30.))
            .rounded_md()
            .when(icon_name.is_none() || active || save, |s| {
                s.bg(rgb(if save && enabled {
                    palette().accent
                } else if active {
                    palette().selected
                } else {
                    palette().control
                }))
            })
            .when(save, |s| s.font_weight(FontWeight::SEMIBOLD).px_4())
            .text_color(rgb(if save && enabled {
                palette().on_accent
            } else if active {
                palette().accent
            } else if enabled {
                palette().text
            } else {
                palette().muted
            }))
            .when(enabled, |s| {
                s.cursor_pointer().hover(move |s| {
                    s.bg(rgb(if save {
                        palette().accent_hover
                    } else if active {
                        palette().selected_hover
                    } else {
                        palette().hover
                    }))
                })
            })
            .when_some(icon_name, |s, n| {
                s.child(icon(n).text_color(rgb(if !enabled {
                    palette().muted
                } else if active {
                    palette().accent
                } else {
                    palette().text
                })))
            })
            .when_some(icon_name, |s, n| {
                s.tooltip(move |w, cx| {
                    gpui_component::tooltip::Tooltip::new(match n {
                        "settings" => "Settings",
                        "refresh" => {
                            "Refresh Graph (F5). Ctrl+click or Ctrl+F5: Force Refresh all views"
                        }
                        "pull" => "Fetch and merge the current upstream branch",
                        "push" => "Review push for the current branch",
                        "wrap" => "Toggle word wrap",
                        "folder" => "Open in Explorer",
                        "terminal" => "Open in Windows Terminal",
                        "expand" => "Expand folders",
                        "collapse" => "Collapse folders",
                        "diff" => "Diff selected commits (one or two)",
                        "head" => "Go to pending changes, or HEAD when clean",
                        "checkout" => "Checkout",
                        "copy" => "Copy commit SHA",
                        "branch" => "Branches",
                        "branch-add" => "Create and check out a new branch",
                        "check-all" => "Select all files for commit",
                        "uncheck-all" => "Deselect all files",
                        _ => "Next file",
                    })
                    .build(w, cx)
                })
            })
            .when(!text.is_empty(), |s| s.child(text))
            .when(enabled, |s| {
                s.on_click(cx.listener(move |v, event: &ClickEvent, window, cx| {
                    let action = if matches!(action, Action::Refresh) {
                        refresh_action(event.modifiers().control)
                    } else {
                        action.clone()
                    };
                    v.action(action, window, cx)
                }))
            })
    }
    fn graph_toolbar(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let compact = self.compact_workspace_graph(window);
        let branch = self
            .engine
            .app
            .refs
            .as_ref()
            .and_then(|r| r.head_branch.clone());
        row()
            .relative()
            .children(self.todo_probe(0))
            .h(px(48.))
            .flex_shrink_0()
            .px_3()
            .child(
                row()
                    .id("graph-location")
                    .flex_1()
                    .h(px(32.))
                    .px_3()
                    .rounded_lg()
                    .bg(rgb(palette().panel))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(palette().hover)))
                    .child(icon("branch").text_color(rgb(palette().accent)))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(branch.unwrap_or_else(|| {
                                if self.engine.app.refs.is_some() {
                                    "Detached HEAD"
                                } else {
                                    "Loading…"
                                }
                                .to_owned()
                            })),
                    )
                    .child(icon("right").size(px(13.)).text_color(rgb(palette().muted)))
                    .child(caption("Git Graph").whitespace_nowrap())
                    .child(div().flex_1())
                    .child(icon("down").size(px(14.)).text_color(rgb(palette().muted)))
                    .tooltip(|w, cx| {
                        gpui_component::tooltip::Tooltip::new("Browse branches").build(w, cx)
                    })
                    .on_click(
                        cx.listener(|v, _, w, cx| v.action(Action::Tab(Tab::Branches), w, cx)),
                    ),
            )
            .child(
                row()
                    .relative()
                    .gap_1()
                    .children(self.toolbar_bounds_probe(2))
                    .child(self.button("head", "", Action::Head, cx))
                    .child(self.button("refresh", "", Action::Refresh, cx)),
            )
            .child(toolbar_separator())
            .child(
                row()
                    .relative()
                    .gap_1()
                    .children(self.toolbar_bounds_probe(3))
                    .child(self.button(
                        "pull",
                        if compact { "" } else { "Pull" },
                        Action::Operation(Box::new(operations::Action::Pull)),
                        cx,
                    ))
                    .child(self.button(
                        "push",
                        if compact { "" } else { "Push" },
                        Action::Operation(Box::new(operations::Action::Open(
                            operations::Dialog::Push,
                            String::new(),
                            String::new(),
                        ))),
                        cx,
                    )),
            )
            .child(toolbar_separator())
            .child(
                row()
                    .relative()
                    .children(self.toolbar_bounds_probe(4))
                    .child(self.button(
                        "create-branch",
                        if compact { "" } else { "Branch" },
                        self.new_branch_action(),
                        cx,
                    )),
            )
            .when(
                self.selected_commits
                    .ids(self.engine.app.selected_id())
                    .len()
                    > 1,
                |s| {
                    s.child(caption(format!(
                        "{} selected",
                        self.selected_commits
                            .ids(self.engine.app.selected_id())
                            .len()
                    )))
                },
            )
            .child(self.graph_count())
            .into_any_element()
    }
    fn graph_count(&self) -> Div {
        let app = &self.engine.app;
        let (total, matched) = self.toolbar_count_values();
        // Every search state reserves the widest possible count for this total.
        let digits = total.max(1).ilog10() as usize + 1;
        let characters = (digits + " commits".len()).max(digits * 2 + 1);
        let width = (characters as f32 * 7.2 + 8.).max(104.);
        let text = if app.search.active() {
            format!("{matched}/{total}")
        } else {
            format!("{total} commits")
        };
        div()
            .relative()
            .w(px(width))
            .flex_shrink_0()
            .text_right()
            .children(self.toolbar_bounds_probe(1))
            .child(caption(text).whitespace_nowrap())
    }
    fn graph(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let n = self.engine.app.graph_len();
        // Keep the header and virtualized body in lockstep, including while
        // resizing either pane or restoring the window on a smaller display.
        let available = f32::from(window.viewport_size().width) - self.sidebar_width() - 6.;
        let compact = self.compact_workspace_graph(window);
        let inspector = self
            .pane_width
            .min(available * if compact { 0.45 } else { 0.55 });
        let width = available - inspector - 5.;
        // A bounded sample keeps columns stable as the virtual list scrolls.
        let app = &self.engine.app;
        let lanes = if app.search.active() {
            app.search
                .result
                .as_ref()
                .and_then(|result| result.graph.iter().take(64).map(|row| row.0.len()).max())
        } else {
            app.history
                .commits
                .iter()
                .take(64)
                .map(|rec| rec.row.len as usize)
                .max()
        };
        let tracks = GraphColumn::new(lanes.unwrap_or(1), width, self.graph_width);
        let graph_width = tracks.width;
        // Leave room for both a branch badge and a readable subject.
        let compact = compact || width - graph_width < 600.;
        let list = uniform_list(
            "history",
            n,
            cx.processor(move |v, range: std::ops::Range<usize>, _, cx| {
                v.viewport_rows[0] = v.viewport_rows[0].max(range.len());
                v.reset_avatar_repository();
                let app = &v.engine.app;
                let changed = v.avatars.observe(range.clone().filter_map(|row| {
                    app.history_index(row)
                        .map(|i| v.engine.app.history.commits[i].id)
                }));
                if changed {
                    v.resolve_avatar_authors(cx);
                }
                v.engine.app.list_rows = range.len().max(1);
                v.engine.app.scroll = range.start;
                let selected_ids = v.selected_commits.ids(v.engine.app.selected_id());
                v.graph_selected_path
                    .select_many(&v.engine.app, range.clone(), &selected_ids);
                v.graph_hover
                    .update(&v.engine.app, range.clone(), &mut v.graph_selected_path);
                let app = &v.engine.app;
                range
                    .map(|row_index| {
                        let selected =
                            app.history_index(row_index)
                                .map_or(app.pending.selected, |i| {
                                    v.selected_commits
                                        .contains(app.history.commits[i].id, app.selected_id())
                                });
                        let mut r = Self::commit_row_shell(("commit", row_index), selected, false)
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |v, e: &MouseDownEvent, w, cx| {
                                    let id = v
                                        .engine
                                        .app
                                        .history_index(row_index)
                                        .map(|i| v.engine.app.history.commits[i].id);
                                    let selected = id.map_or(v.engine.app.pending.selected, |id| {
                                        v.selected_commits.contains(id, v.engine.app.selected_id())
                                    });
                                    if !selected {
                                        v.action(Action::Select(row_index, false), w, cx);
                                    }
                                    v.context_menu_group = None;
                                    v.context_menu = Some(e.position);
                                    cx.stop_propagation();
                                    cx.notify();
                                }),
                            )
                            .on_click(cx.listener(move |v, e: &ClickEvent, window, cx| {
                                v.action(
                                    Action::Select(row_index, e.modifiers().control),
                                    window,
                                    cx,
                                );
                                if e.click_count() == 2 && !e.modifiers().control {
                                    v.action(Action::Diff, window, cx);
                                }
                            }));
                        if let Some(i) = app.history_index(row_index) {
                            let rec = app.history.commits[i];
                            r = r
                                .when(v.scenario.as_deref() == Some("refresh-native"), |r| {
                                    r.relative()
                                })
                                .children(v.refresh_bench_probe(rec.id));
                            let ghost = app.ghosts.contains_key(&rec.id);
                            let (cells, lane, flags) = if app.search.active() {
                                app.search
                                    .result
                                    .as_ref()
                                    .and_then(|result| result.graph.get(row_index))
                                    .cloned()
                                    .unwrap_or_default()
                            } else {
                                (
                                    app.history.row_cells(i).to_vec(),
                                    rec.node_lane,
                                    app.history
                                        .remote_cells
                                        .get(rec.row.range())
                                        .unwrap_or_default()
                                        .to_vec(),
                                )
                            };
                            let node_lane = lane as usize;
                            let links = node_links(
                                app,
                                i,
                                row_index,
                                node_lane,
                                cells.get(node_lane).copied(),
                            );
                            let hovered = v
                                .graph_hover
                                .combined_row(&v.graph_selected_path, row_index);
                            r = r.child(
                                div()
                                    .relative()
                                    .w(px(graph_width))
                                    .h_full()
                                    .flex_shrink_0()
                                    .overflow_hidden()
                                    .child(graph_canvas(
                                        cells,
                                        flags,
                                        hovered,
                                        tracks,
                                        links,
                                        v.graph_polish_trace(row_index),
                                    ))
                                    .when(node_lane < tracks.capacity, |graph| {
                                        graph.child(
                                            div()
                                                .id(("commit-node-hover", row_index))
                                                .absolute()
                                                .left(px(tracks.x(node_lane) - tracks.pitch / 2.))
                                                .top(px((commit_row::HEIGHT - 16.) / 2.))
                                                .w(px(tracks.pitch))
                                                .h(px(16.))
                                                .on_hover(cx.listener(
                                                    move |v, entered: &bool, _, cx| {
                                                        v.hover_commit(row_index, *entered, cx);
                                                    },
                                                )),
                                        )
                                    }),
                            );
                            r = v.commit_row_contents(
                                r,
                                rec.id,
                                ghost,
                                app.history.subject(i),
                                app.history.author(i),
                                rec.commit_time,
                                row_index,
                                false,
                                compact,
                                cx,
                            );
                        } else {
                            let head = app
                                .pending
                                .head_index
                                .and_then(|i| app.history.commits.get(i).map(|rec| (i, rec)));
                            let lane = head.map_or(0, |(_, rec)| rec.node_lane as usize);
                            let incoming = head.is_some_and(|(index, rec)| {
                                index.checked_sub(1).is_some_and(|previous| {
                                    lane_connected(
                                        app.history.row_cells(previous).get(lane).copied(),
                                        app.history.commits[previous].parents.len != 0,
                                        app.history
                                            .row_cells(index)
                                            .get(rec.node_lane as usize)
                                            .copied(),
                                    )
                                })
                            });
                            let cells = pending_graph_cells(
                                head.map_or(&[], |(i, _)| app.history.row_cells(i)),
                                lane,
                            );
                            let flags = head.map_or_else(Vec::new, |(_, rec)| {
                                app.history
                                    .remote_cells
                                    .get(rec.row.range())
                                    .unwrap_or_default()
                                    .to_vec()
                            });
                            r = r
                                .relative()
                                .children(v.todo_probe(1))
                                .children(v.graph_feature_probe(0, 6))
                                .bg(rgb(if selected {
                                    palette().pending_selected
                                } else {
                                    palette().pending_bg
                                }))
                                .text_color(rgb(palette().accent))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(pending_graph_canvas(
                                    tracks,
                                    lane,
                                    incoming,
                                    cells,
                                    flags,
                                    v.graph_hover
                                        .combined_row(&v.graph_selected_path, row_index),
                                    v.graph_polish_trace(row_index),
                                ))
                                .child(commit_row::working_tree())
                                .child(div().min_w_0().truncate().child("Pending changes"))
                                .child(
                                    caption(app.pending.snapshot.files.len().to_string())
                                        .px(px(6.))
                                        .rounded_full()
                                        .bg(rgb(palette().control))
                                        .text_color(rgb(palette().text)),
                                );
                        }
                        r
                    })
                    .collect()
            }),
        )
        .track_scroll(self.graph_scroll.clone())
        .size_full();
        column()
            .flex_1()
            .h_full()
            .pl_2()
            .pr_1()
            .child(commit_row::heading(graph_width, compact))
            .when(n == 0, |s| s.child(self.empty_history()))
            .child(
                column()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .children(self.ghost_checkout_graph_probe())
                    .child(self.scroll_region(0, list, Scrollbar::vertical(&self.graph_scroll), cx))
                    .child(
                        div()
                            .id("graph-column-divider")
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(px(graph_width + 6.))
                            .w(px(5.))
                            .cursor_col_resize()
                            .hover(|s| s.bg(rgb(palette().selected_hover)))
                            .child(
                                div()
                                    .ml(px(2.))
                                    .w(px(1.))
                                    .h_full()
                                    .bg(rgb(palette().inspector_line)),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|v, _, _, cx| {
                                    v.resizing_graph = true;
                                    cx.stop_propagation();
                                }),
                            )
                            .tooltip(|w, cx| {
                                gpui_component::tooltip::Tooltip::new(
                                    "Drag to resize the graph · Double-click to fit",
                                )
                                .build(w, cx)
                            })
                            .on_click(cx.listener(|v, e: &ClickEvent, _, cx| {
                                if e.click_count() == 2 {
                                    v.graph_width = None;
                                    cx.notify();
                                }
                                cx.stop_propagation();
                            })),
                    ),
            )
            .into_any_element()
    }
    fn search_box(&self, compact: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let choices = [
            ("", "All fields"),
            ("m: ", "Message"),
            ("a: ", "Author"),
            ("s: ", "Commit SHA"),
            ("f: ", "Changed file"),
        ];
        let query = self.search.read(cx).value();
        let selected = choices
            .iter()
            .find(|(prefix, _)| !prefix.is_empty() && query.trim_start().starts_with(prefix.trim()))
            .or_else(|| {
                choices
                    .iter()
                    .find(|(prefix, _)| *prefix == self.search_field)
            })
            .copied()
            .unwrap_or(choices[0]);
        let view = cx.entity().downgrade();
        let selector = Button::new("search-field")
            .xsmall()
            .ghost()
            .label(match selected.0 {
                "s: " => "SHA",
                "f: " => "File",
                _ => selected.1,
            })
            .child(icon("down").size(px(12.)).text_color(rgb(palette().muted)))
            .tooltip("Search field")
            .dropdown_menu(move |mut menu, _, _| {
                for (prefix, title) in choices {
                    let view = view.clone();
                    menu = menu.item(
                        PopupMenuItem::new(title)
                            .checked(prefix == selected.0)
                            .on_click(move |_, window, cx| {
                                _ = view.update(cx, |v, cx| {
                                    v.action(Action::SearchField(prefix), window, cx);
                                });
                            }),
                    );
                }
                menu
            });
        div()
            .relative()
            .flex_1()
            .min_w(px(if compact { 292. } else { 320. }))
            .max_w(px(440.))
            .children(self.toolbar_bounds_probe(0))
            .child(
                toolbar_filter(
                    &self.search,
                    search_has_terms(&query),
                    self.filter_probe(0),
                    cx,
                )
                .prefix(
                    row()
                        .gap_2()
                        .child(
                            div()
                                .pr_1()
                                .border_r_1()
                                .border_color(rgb(palette().line))
                                .child(selector),
                        )
                        .when(query.is_empty(), |s| {
                            s.child(icon("search").text_color(rgb(palette().muted)))
                        }),
                ),
            )
    }
    fn scroll_region(
        &self,
        slot: usize,
        content: impl IntoElement,
        scrollbar: Scrollbar,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id(("scroll-region", slot))
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .on_hover(cx.listener(move |v, hovered, _, cx| {
                v.hovered_scroll[slot] = *hovered;
                cx.notify();
            }))
            .child(content)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(scrollbar.id(("scrollbar", slot)).scrollbar_show(
                        if self.hovered_scroll[slot] {
                            ScrollbarShow::Always
                        } else {
                            ScrollbarShow::Scrolling
                        },
                    )),
            )
    }
    fn files(&self, cx: &mut Context<Self>) -> AnyElement {
        let cs = match &self.engine.app.mode {
            Mode::Diff(v) => Some(&v.changes),
            Mode::Graph => self.engine.app.details_changes.as_ref(),
        };
        let count = cs.map_or(0, |c| c.tree.visible.len());
        let pending = cs.is_some_and(|cs| cs.checked.is_some());
        let narrow = matches!(self.engine.app.mode, Mode::Diff(_)) && self.diff_sidebar < 300.;
        let folders = cs.is_some_and(|cs| cs.tree.roots.len() != cs.tree.nodes.len());
        let checked = cs.map_or(0, |cs| cs.checked_count());
        let total = cs.map_or(0, |cs| cs.files.len());
        let error = cs.and_then(|c| c.error.clone());
        let loading = cs.is_none_or(|c| !c.loaded);
        let list = uniform_list(
            "files",
            count,
            cx.processor(|v, range: std::ops::Range<usize>, _, cx| {
                v.viewport_rows[1] = v.viewport_rows[1].max(range.len());
                let cs = match &v.engine.app.mode {
                    Mode::Diff(d) => &d.changes,
                    Mode::Graph => v.engine.app.details_changes.as_ref().unwrap(),
                };
                range
                    .map(|i| {
                        let visible = cs.tree.visible[i];
                        let node = visible.node;
                        let item = &cs.tree.nodes[node];
                        let selected = item.file.is_some()
                            && matches!(&v.engine.app.mode, Mode::Diff(d) if d.current == item.file);
                        let (glyph, tone) = change_icon(item.kind);
                        let mut r = row()
                            .id(("file", node))
                            .w_full()
                            .pr_3()
                            .h(px(34.))
                            .gap(px(6.))
                            .pl(px(8. + visible.depth as f32 * 14.))
                            .rounded(px(7.))
                            .overflow_hidden()
                            .when(selected, |s| s.bg(rgb(palette().selected)))
                            .cursor_pointer()
                            .hover(move |s| s.bg(rgb(if selected {palette().selected_hover} else {palette().hover})));
                        if let Some(check) = cs.check_state(node) {
                            r = r.child(v.file_checkbox(node, check, cx));
                        }
                        if item.is_folder() {
                            r = r.child(icon(if item.expanded { "down" } else { "next" }).size(px(12.)).text_color(rgb(palette().muted)));
                        }
                        let name = match (v.matches.files, item.file) {
                            (true, Some(file)) => v.matches.styled_filename(&cs.files[file].path, &item.name),
                            (true, None) => v.matches.styled(item.name.clone()),
                            _ => StyledText::new(item.name.clone()),
                        };
                        r.child(icon(glyph).text_color(rgb(tone)))
                        .when_some(item.file, |s, file| {
                            let path = cs.files[file].path.clone();
                            s.tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(format!("View diff · {path}")).build(w, cx))
                        })
                        .child(div().flex_1().min_w_0().truncate().child(name))
                        .when(!item.is_folder() || !item.expanded, |s| {
                            s.when_some(cs.node_total(node), |s, (a, r)| s.child(diff_stats(a, r)))
                        })
                        .when_some(item.kind, |s, kind| {
                            s.child(caption(kind.letter().to_string()).w(px(14.)).text_center().font_weight(FontWeight::SEMIBOLD).text_color(rgb(tone)))
                        })
                        .on_click(cx.listener(move |v, _, window, cx| {
                            v.action(Action::File(node), window, cx)
                        }))
                        .on_mouse_down(MouseButton::Right, cx.listener(move |v, event: &MouseDownEvent, _, cx| {
                            v.open_discard_menu(node, event.position, cx);
                            cx.stop_propagation();
                        }))
                    })
                    .collect()
            }),
        )
        .track_scroll(if matches!(self.engine.app.mode,Mode::Diff(_)) {self.diff_files_scroll.clone()} else {self.files_scroll.clone()})
        .size_full();
        column()
            .flex_1()
            .min_h(px(120.))
            .relative()
            .children(self.graph_feature_probe(0, 7))
            .child(
                row()
                    .h(px(44.))
                    .px_3()
                    .gap_1()
                    .flex_shrink_0()
                    .border_t_1()
                    .border_b_1()
                    .border_color(rgb(palette().inspector_line))
                    .child(
                        row()
                            .flex_1()
                            .overflow_hidden()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(if pending && !narrow { "Selected" } else { "Files" }))
                            .when_some(cs.filter(|cs| cs.loaded), |r, _| {
                                r.child(
                                    caption(if pending { format!("{checked}/{total}") } else { total.to_string() })
                                        .px(px(6.))
                                        .rounded_full()
                                        .bg(rgb(palette().control)),
                                )
                            }),
                    )
                    .when(pending, |s| {
                        let busy = self.engine.app.pending.busy;
                        s.child(Button::new("check-all").small().ghost()
                            .label(if narrow { "All" } else { "Select all" })
                            .disabled(busy || checked == total)
                            .tooltip("Include all files in the commit")
                            .on_click(cx.listener(|v,_,window,cx| v.action(Action::CheckAll(true),window,cx))))
                        .child(Button::new("uncheck-all").small().ghost()
                            .label("Clear")
                            .disabled(busy || checked == 0)
                            .tooltip("Uncheck all files without changing them")
                            .on_click(cx.listener(|v,_,window,cx| v.action(Action::CheckAll(false),window,cx))))
                    })
                    .when(folders && (!narrow || !pending), |s| {
                        s.child(self.button("expand", "", Action::Expand(true), cx))
                            .child(self.button("collapse", "", Action::Expand(false), cx))
                    }),
            )
            .when(loading, |s| {
                s.child(caption("Loading files…").px_4().pt_3())
            })
            .when(!loading && error.is_none() && count == 0, |s| {
                s.child(caption("No changed files").px_4().pt_3())
            })
            .when_some(error, |s, e| {
                s.child(caption(e).px_4().pt_3().text_color(rgb(palette().removed)))
            })
            .child(
                self.scroll_region(
                    1,
                    list,
                    Scrollbar::vertical(if matches!(self.engine.app.mode, Mode::Diff(_)) {
                        &self.diff_files_scroll
                    } else {
                        &self.files_scroll
                    }),
                    cx,
                )
                .mx_1()
                .mt_1(),
            )
            .when(pending, |s| {
                s.child(
                    row().h(px(38.)).px_2().gap_1().flex_shrink_0()
                        .border_t_1().border_color(rgb(palette().inspector_line))
                            .when(narrow && folders && self.discard_batch.is_none(), |s| {
                            s.child(self.button("expand", "", Action::Expand(true), cx))
                                .child(self.button("collapse", "", Action::Expand(false), cx))
                        })
                        .when(!narrow && self.discard_batch.is_none(), |s| {
                            s.child(
                                caption("Includes unstaged edits")
                                    .id("whole-file-hint")
                                    .pl_1()
                                    .min_w_0()
                                    .truncate()
                                    .tooltip(|w, cx| gpui_component::tooltip::Tooltip::new(
                                        "Each checked file is committed in full. Unchecked files keep their staged and unstaged changes."
                                    ).build(w, cx)),
                            )
                        })
                        // Keep the confirmation out of the first button's hit
                        // area so a stray double-click cannot discard files.
                        .when(self.discard_batch.is_some(), |s| {
                            s.children(self.discard_selected_button(cx))
                             .child(div().flex_1())
                             .child(
                                Button::new("cancel-discard").small().ghost().label("Cancel")
                                    .on_click(cx.listener(|v,_,_,cx| {
                                        v.discard_batch = None;
                                        cx.notify();
                                    })),
                            )
                        })
                        .when(self.discard_batch.is_none(), |s| {
                            s.child(div().flex_1()).children(self.discard_selected_button(cx))
                        }),
                )
            })
            .into_any_element()
    }
    fn file_checkbox(
        &self,
        node: usize,
        state: diff::changes::CheckState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        use diff::changes::CheckState;
        let disabled = self.engine.app.pending.busy;
        div()
            .id(("file-check-hitbox", node))
            .relative()
            .size(px(16.))
            .flex_shrink_0()
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                Checkbox::new(("file-check", node))
                    .checked(state != CheckState::Unchecked)
                    .disabled(disabled)
                    .on_click(cx.listener(move |v, _, window, cx| {
                        cx.stop_propagation();
                        v.action(Action::Check(node), window, cx);
                    })),
            )
            .when(state == CheckState::Mixed, |s| {
                // The component supplies focus, input and the box; paint a dash
                // over its checkmark for a partially selected folder.
                s.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            let opacity = if disabled { 0.5 } else { 1. };
                            let color: Hsla = rgb(palette().accent).into();
                            if disabled {
                                window.paint_quad(quad(
                                    Bounds::new(
                                        bounds.origin + point(px(1.), px(1.)),
                                        size(px(14.), px(14.)),
                                    ),
                                    px(3.),
                                    rgb(palette().bg),
                                    px(0.),
                                    rgb(palette().bg),
                                    BorderStyle::Solid,
                                ));
                            }
                            window.paint_quad(quad(
                                Bounds::new(
                                    bounds.origin + point(px(1.), px(1.)),
                                    size(px(14.), px(14.)),
                                ),
                                px(3.),
                                color.opacity(opacity),
                                px(0.),
                                color,
                                BorderStyle::Solid,
                            ));
                            window.paint_quad(fill(
                                Bounds::new(
                                    bounds.origin + point(px(4.), px(7.)),
                                    size(px(8.), px(2.)),
                                ),
                                rgb(palette().on_accent),
                            ));
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
            })
    }
    fn details(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.details_panel(false, self.compact_workspace_graph(window), cx)
    }
    fn details_panel(&self, workflow: bool, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let app = &self.engine.app;
        let mut panel = column()
            .w(px(self.pane_width))
            .when(self.sidebar_width() > 0., |panel| {
                panel.max_w(relative(if compact { 0.45 } else { 0.55 }))
            })
            .flex_shrink_0()
            .h_full()
            .bg(rgb(palette().panel))
            .border_l_1()
            .border_color(rgb(palette().inspector_line))
            .relative()
            .children(workflow.then(|| self.conflicts_probe(7)).flatten());
        if !workflow && app.pending.selected {
            panel = panel.child(self.commit_form(compact, cx));
        } else if !workflow && self.selected_commits.count(app.selected_id()) > 1 {
            panel = panel.child(self.multi_details_panel(cx));
        } else {
            panel = panel.child(
                column()
                    .h(relative(0.47))
                    // Leave room for one-line subjects, the signature and
                    // timestamp above the comparison actions at 900 × 600.
                    .min_h(px(if workflow { 214. } else { 248. }))
                    .flex_shrink_0()
                    .mx_3()
                    .my_3()
                    .rounded(px(10.))
                    .bg(rgb(palette().bg))
                    .border_1()
                    .border_color(rgb(palette().inspector_line))
                    .child(
                        row()
                            .h(px(46.))
                            .flex_shrink_0()
                            .pl_3()
                            .pr_2()
                            .gap(px(6.))
                            .border_b_1()
                            .border_color(rgb(palette().inspector_line))
                            .when(self.detail_id.is_none(), |s| {
                                s.child(caption("Commit details"))
                            })
                            .when_some(self.detail_id, |s, id| {
                                s.child(requests::avatar(
                                    self.avatars.image(&id),
                                    app.details
                                        .as_ref()
                                        .map(|d| d.author_name.as_str())
                                        .unwrap_or("?"),
                                    28.,
                                ))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(
                                            app.details
                                                .as_ref()
                                                .map(|d| d.author_name.clone())
                                                .unwrap_or_default(),
                                        ),
                                )
                                .child(
                                    div()
                                        .font_family("Cascadia Mono")
                                        .text_size(px(12.))
                                        .text_color(rgb(palette().accent))
                                        .child(id.to_hex_with_len(8).to_string()),
                                )
                                .child(self.button(
                                    "copy-sha1",
                                    "",
                                    Action::CopySha1,
                                    cx,
                                ))
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .px_3()
                            .py_3()
                            .when(self.detail_id.is_none(), |s| {
                                s.child(caption(if app.details_id().is_some() {
                                    "Loading commit details…"
                                } else {
                                    "No commit selected"
                                }))
                            })
                            .when(self.detail_id.is_some(), |s| {
                                s.child(self.detail_text.clone())
                            }),
                    )
                    .when(!workflow && self.detail_id.is_some(), |s| {
                        s.child(
                            row()
                                .h(px(40.))
                                .px_2()
                                .flex_shrink_0()
                                .border_t_1()
                                .border_color(rgb(palette().inspector_line))
                                .child(self.button("inspect-diff", "View diff", Action::Diff, cx))
                                .child(div().flex_1())
                                .child(
                                    Button::new("compare-base")
                                        .small()
                                        .ghost()
                                        .label("Compare with base…")
                                        .disabled(self.base_diff.busy)
                                        .tooltip(
                                            "Choose a branch and compare from the common ancestor",
                                        )
                                        .on_click(cx.listener(|v, _, w, cx| {
                                            v.action(Action::DiffBaseChoose, w, cx)
                                        })),
                                ),
                        )
                    }),
            );
        }
        if !workflow && !app.pending.selected && self.selected_commits.count(app.selected_id()) > 2
        {
            panel.into_any_element()
        } else {
            panel.child(self.files(cx)).into_any_element()
        }
    }
    fn diff_available_width(&self, window: &Window) -> f32 {
        // Exclude the workspace margin, split handle and border.
        f32::from(window.viewport_size().width) - self.sidebar_width() - 6. - 5. - 1.
    }
    fn diff(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        // Keep the diff readable after a window resize or sidebar toggle.
        let available = self.diff_available_width(window);
        self.diff_sidebar = self
            .diff_sidebar
            .clamp(200., (available - 320.).clamp(200., 600.));
        self.prepare_diff_search(window, cx);
        let Mode::Diff(view) = &self.engine.app.mode else {
            return div().into_any_element();
        };
        let top =
            (-f32::from(self.diff_scroll.0.borrow().base_handle.offset().y) / 24.).max(0.) as usize;
        let source_top = self.wrap_layout.source(top);
        let mut reflow = false;
        if self.word_wrap
            && let Some(diff) = &view.diff
        {
            let single = view.current_change().is_some_and(|c| {
                matches!(c.kind, diff::ChangeKind::Added | diff::ChangeKind::Deleted)
            });
            let width = (available - self.diff_sidebar) / if single { 1. } else { 2. } - 68.;
            let started = Instant::now();
            reflow =
                self.wrap_layout
                    .update(view.id, view.current.unwrap_or(0), diff, width, window);
            if reflow && self.scenario.as_deref() == Some("wrap-scroll") {
                let elapsed = started.elapsed().as_secs_f64() * 1000.;
                eprintln!("wrap layout {elapsed:.3} ms");
            }
        }
        if let Some(source) = self
            .wrap_anchor
            .take()
            .or_else(|| reflow.then_some(source_top))
        {
            self.diff_scroll.scroll_to_item(
                if self.word_wrap {
                    self.wrap_layout.visual(source)
                } else {
                    source
                },
                ScrollStrategy::Top,
            );
        }
        let n = if self.word_wrap && view.diff.is_some() {
            self.wrap_layout.rows.len()
        } else {
            view.diff.as_ref().map_or(0, |d| d.rows.len())
        };
        let single_sided = view
            .current_change()
            .is_some_and(|c| matches!(c.kind, diff::ChangeKind::Added | diff::ChangeKind::Deleted));
        let line_width = if self.word_wrap {
            0.
        } else {
            view.diff.as_ref().map_or(0., |d| d.max_width as f32 * 7.4)
        };
        let geometry = self.diff_horizontal.clone();
        let horizontal = self.diff_horizontal.clone();
        let list = uniform_list(
            "diff-lines",
            n,
            cx.processor(|v, range: std::ops::Range<usize>, _, _| {
                v.viewport_rows[2] = v.viewport_rows[2].max(range.len());
                let Mode::Diff(view) = &v.engine.app.mode else {
                    return Vec::new();
                };
                let Some(diff) = &view.diff else {
                    return Vec::new();
                };
                let kind = view.current_change().map(|c| c.kind);
                range
                    .map(|visual| {
                        let wrapped = v.word_wrap.then(|| &v.wrap_layout.rows[visual]);
                        let i = wrapped.map_or(visual, |r| r.source);
                        match &diff.rows[i] {
                            diff::Row::Line { left, right } => row()
                                .relative()
                                .children(v.ui_feature_probe(5))
                                .w_full()
                                .h(px(24.))
                                .gap_0()
                                .when(kind != Some(diff::ChangeKind::Added), |r| {
                                    r.child(diff_line(
                                        left.as_ref().filter(|_| {
                                            wrapped.is_none_or(|r| r.sides[0].is_some())
                                        }),
                                        (
                                            diff.syntax_line(false, left.as_ref()),
                                            &v.diff_find.query,
                                        ),
                                        (view.id, i, false, visual),
                                        wrapped.and_then(|r| r.sides[0].clone()),
                                        v.selection.clone(),
                                        v.select_focus.clone(),
                                        v.diff_horizontal.x.clone(),
                                    ))
                                })
                                .when(kind != Some(diff::ChangeKind::Deleted), |r| {
                                    r.child(diff_line(
                                        right.as_ref().filter(|_| {
                                            wrapped.is_none_or(|r| r.sides[1].is_some())
                                        }),
                                        (
                                            diff.syntax_line(true, right.as_ref()),
                                            &v.diff_find.query,
                                        ),
                                        (view.id, i, true, visual),
                                        wrapped.and_then(|r| r.sides[1].clone()),
                                        v.selection.clone(),
                                        v.select_focus.clone(),
                                        v.diff_horizontal.x.clone(),
                                    ))
                                }),
                            diff::Row::Separator { skipped } => row()
                                .w_full()
                                .h(px(24.))
                                .px_3()
                                .bg(rgb(palette().panel))
                                .child(
                                    icon("collapse")
                                        .size(px(14.))
                                        .text_color(rgb(palette().muted)),
                                )
                                .child(caption(format!("{skipped} unchanged lines"))),
                            diff::Row::Message(s) => {
                                row().w_full().h(px(24.)).px_3().child(caption(s.clone()))
                            }
                        }
                    })
                    .collect()
            }),
        )
        .track_scroll(self.diff_scroll.clone())
        .size_full();
        let files = if self.diff_search_active() {
            self.diff_search_results(cx)
        } else {
            column()
                .w(px(self.diff_sidebar))
                .flex_shrink_0()
                .h_full()
                .bg(rgb(palette().panel))
                .child(self.files(cx))
                .into_any_element()
        };
        let divider = div()
            .id("diff-divider")
            .w(px(5.))
            .h_full()
            .cursor_col_resize()
            .bg(rgb(palette().panel))
            .hover(|s| s.bg(rgb(palette().selected_hover)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, event: &MouseDownEvent, window, _| {
                    v.diff_resize_offset = Some(
                        f32::from(window.viewport_size().width - event.position.x) - v.diff_sidebar,
                    );
                }),
            );
        let content = column()
            .flex_1()
            .min_w_0()
            .h_full()
            .border_r_1()
            .border_color(rgb(palette().inspector_line))
            .child(
                row()
                    .px_3()
                    .min_h(px(44.))
                    .border_t_1()
                    .border_b_1()
                    .border_color(rgb(palette().inspector_line))
                    .when_some(view.current_change(), |s, change| {
                        let (glyph, tone) = change_icon(Some(change.kind));
                        s.child(icon(glyph).text_color(rgb(tone)))
                    })
                    .flex_shrink_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(px(24.))
                            .child(self.diff_path.clone()),
                    )
                    .when_some(view.diff.as_ref(), |s, d| {
                        s.child(diff_stats(d.added, d.removed))
                    })
                    .when_some(view.current_change(), |s, change| {
                        s.child(self.tools_diff_button(change, cx))
                    })
                    .child(self.button("word-wrap", "", Action::Wrap, cx)),
            )
            .children(self.tools_notice())
            .children(self.diff_search_selection())
            .when(n > 0 && !single_sided, |s| {
                s.child(
                    row()
                        .gap_0()
                        .flex_shrink_0()
                        .h(px(26.))
                        .bg(rgb(palette().panel))
                        .child(caption("Before").pl_3().flex_1())
                        .child(caption("After").pl_3().flex_1()),
                )
            })
            .when(n == 0, |s| {
                s.child(
                    caption(if !view.changes.loaded {
                        "Loading files…"
                    } else if view.changes.error.is_some() {
                        "Unable to load files"
                    } else if view.current.is_none() {
                        "No changed files"
                    } else if view.diff.is_none() {
                        "Loading diff…"
                    } else {
                        "No text changes"
                    })
                    .p_4(),
                )
            })
            .child(
                self.scroll_region(
                    2,
                    div()
                        .size_full()
                        .relative()
                        .child(
                            canvas(
                                move |bounds, _, _| {
                                    geometry.bounds.set(bounds);
                                    geometry.configure(
                                        bounds.size.width,
                                        px(line_width),
                                        single_sided,
                                    );
                                },
                                move |bounds, _, window, _| {
                                    // Capture before the vertical list can reinterpret an
                                    // X-only (or Shift+wheel) gesture as vertical scrolling.
                                    window.on_mouse_event(
                                        move |event: &ScrollWheelEvent, phase, window, cx| {
                                            if phase != DispatchPhase::Capture
                                                || !bounds.contains(&event.position)
                                            {
                                                return;
                                            }
                                            let delta = event.delta.pixel_delta(px(24.));
                                            let dx = if event.modifiers.shift && delta.x == px(0.) {
                                                delta.y
                                            } else {
                                                delta.x
                                            };
                                            if dx != px(0.) {
                                                horizontal.set_x(horizontal.x.get() + dx);
                                                window.refresh();
                                                cx.stop_propagation();
                                            }
                                        },
                                    );
                                },
                            )
                            .absolute()
                            .size_full(),
                        )
                        .child(list),
                    Scrollbar::new(&self.diff_horizontal),
                    cx,
                ),
            );
        column()
            .flex_1()
            .min_h_0()
            .child(
                row()
                    .w_full()
                    .pr_3()
                    .flex_shrink_0()
                    .child(div().flex_1().min_w_0().child(self.diff_search_bar(cx)))
                    .child(self.ai_button(
                        "ai-diff-summary",
                        "Summarize all files with AI",
                        crate::ai::Task::Summary,
                        cx,
                    )),
            )
            .child(
                row()
                    .relative()
                    .children(self.todo_probe(5))
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .gap_0()
                    .child(content)
                    .child(divider)
                    .child(files),
            )
            .into_any_element()
    }
    fn branches(&self, cx: &mut Context<Self>) -> AnyElement {
        self.branch_views_content(cx)
    }
    fn branch_sort_button(
        &self,
        id: &'static str,
        title: &'static str,
        column: crate::branches::SortColumn,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let sort = self.engine.app.branches.sort;
        row()
            .id(id)
            .gap_1()
            .cursor_pointer()
            .text_size(px(12.))
            .text_color(rgb(palette().muted))
            .hover(|s| s.text_color(rgb(palette().text)))
            .child(title)
            .when(sort.column == column, |s| {
                s.text_color(rgb(palette().text))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(
                        icon(if sort.descending {
                            "arrow-down"
                        } else {
                            "arrow-up"
                        })
                        .size(px(13.)),
                    )
            })
            .tooltip(|w, cx| {
                gpui_component::tooltip::Tooltip::new(
                    "Sort by this column. Click again to reverse.",
                )
                .build(w, cx)
            })
            .on_click(
                cx.listener(move |v, _, window, cx| {
                    v.action(Action::BranchSort(column), window, cx)
                }),
            )
    }
    fn scenario_ready(&self) -> bool {
        if matches!(
            self.scenario.as_deref(),
            Some("commands" | "switcher" | "pull-help")
        ) {
            return self.command_phase == 100;
        }
        if self.scenario.as_deref() == Some("theme-toggle") {
            return self.appearance_scenario_ready();
        }
        if let Some(ready) = self.ai_scenario_ready() {
            return ready;
        }
        if matches!(
            self.scenario.as_deref(),
            Some("graph-polish" | "graph-polish-detached")
        ) {
            return self.graph_polish.verified;
        }
        if self.scenario.as_deref() == Some("refresh-native") {
            return self.refresh_bench.verified;
        }
        if let Some(ready) = self.graph_context_ready() {
            return ready;
        }
        if let Some(ready) = self.ui_feature_ready() {
            return ready;
        }
        if let Some(ready) = self.branch_cleanup_ready() {
            return ready;
        }
        if matches!(
            self.scenario.as_deref(),
            Some(
                "graph-multiselect"
                    | "graph-selection-boundary"
                    | "ghost-files-github"
                    | "ghost-files-gitlab"
                    | "multi-details"
                    | "pending-graph"
                    | "stash-preview"
                    | "stash-file"
                    | "stash-pop"
                    | "dense-labels"
                    | "checkout-simple"
                    | "detached-commit"
                    | "diff-base"
                    | "diff-base-choose"
            )
        ) {
            return self.graph_features.verified;
        }
        if matches!(
            self.scenario.as_deref(),
            Some("pending-discard" | "pending-discard-selected")
        ) {
            return self.discard_scenario.verified;
        }
        if let Some(ready) = self.conflicts_ready() {
            return ready;
        }
        if let Some(ready) = self.ghost_checkout_ready() {
            return ready;
        }
        if let Some(ready) = self.todo_scenario_ready() {
            return ready;
        }
        if let Some(ready) = self.general_scenario_ready() {
            return ready;
        }
        if let Some(ready) = self.filter_scenario_ready() {
            return ready;
        }
        if let Some(ready) = self.toolbar_scenario_ready() {
            return ready;
        }
        if let Some(ready) = self.improvement_scenario_ready() {
            return ready;
        }
        let app = &self.engine.app;
        match self.scenario.as_deref() {
            Some("tag-dialog" | "tag-create") => {
                self.tag_scenario_ready(self.scenario.as_deref() == Some("tag-create"))
            }
            Some("history-clear") => {
                !self.engine.operation_busy
                    && self.engine.operations.labels.is_empty()
                    && self.engine.operation_status == "Undo history cleared."
            }
            Some(
                "operations" | "history" | "push-review" | "push-review-orange" | "push-review-red"
                | "integrate-review" | "graph-menu",
            ) => !self.engine.operation_busy,
            Some("operations-create") => {
                !self.engine.operation_busy
                    && self
                        .engine
                        .operations
                        .labels
                        .iter()
                        .any(|l| l == "Create branch bench-topic")
            }
            Some("rebase-plan") => {
                self.engine.operations.plan.is_some()
                    && self.operations.rebase_open
                    && !self.engine.operation_busy
            }
            Some("request-branches" | "request-branches-menu") => self.request_branches_ready(),
            Some("request-compose" | "request-open") => self.composer.is_some(),
            Some("settings-cache" | "settings-cache-clear") => {
                !app.settings.busy
                    && !self.image_cache.busy
                    && self.image_cache.stats.is_some()
                    && (self.scenario.as_deref() != Some("settings-cache-clear")
                        || self.image_cache.cleared)
            }
            Some("avatar-cache" | "avatar-cache-busy") => self.avatars.first_visible_ready(),
            Some(
                "history-scroll"
                | "rebase-scroll"
                | "rebase-edit"
                | "scroll"
                | "graph-resize"
                | "files-scroll"
                | "diff-scroll"
                | "diff-pan"
                | "search-scroll"
                | "wrap-scroll"
                | "tabs"
                | "settings-tabs"
                | "checkout-dialog"
                | "status-panels"
                | "request-edit"
                | "request-tabs"
                | "request-clear"
                | "avatar-scroll"
                | "avatar-reuse-scroll"
                | "update-available",
            ) => self.scroll_step > 121,
            Some("branches") => app.branches.open && !app.branches.activity_cache.is_empty(),
            Some(
                "diff" | "pending-diff" | "commit-diff" | "compare" | "remote-diff" | "remote-pair",
            ) => {
                matches!(&app.mode,Mode::Diff(v) if v.diff.as_ref().is_some_and(|d| d.syntax.is_some()))
            }
            Some("search") => app.search.result.as_ref().is_some_and(|r| r.done),
            Some("settings" | "settings-project" | "settings-gitlab" | "settings-github") => {
                app.settings.open
                    && !app.settings.busy
                    && self.appearance_settings_page() == Some(app.settings.page)
                    && !self.image_cache.busy
            }
            Some("pending") => app.pending.known && app.pending.selected,
            Some("commit-details") => {
                !app.pending.selected
                    && app.details.is_some()
                    && app
                        .details_changes
                        .as_ref()
                        .is_some_and(|changes| changes.loaded)
            }
            _ => true,
        }
    }
    fn snapshot(&self, cx: &gpui::App) -> String {
        if self.engine.landing() {
            return format!(
                "Git Rustle\nlanding page\nOpen Directory\nrecent_count={}\n{}\n{}\n",
                self.engine.recents.len(),
                self.engine
                    .recents
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join("\n"),
                self.engine.recents_error
            );
        }
        let app = &self.engine.app;
        format!(
            "Git Rustle\n{}\n{} commits\n{}\n{}\n{}\nviewport_rows={:?}\nsyntax_spans={}\ndiff_files={} diff_failed={}\ncheckout_choices={}\noperations={} cursor={} conflicts={}\n{}\n",
            app.repo_name,
            app.history.len(),
            app.details
                .as_ref()
                .map(|d| d.message.as_str())
                .unwrap_or_default(),
            app.ghost_status,
            app.pending.status,
            self.viewport_rows,
            match &app.mode {
                Mode::Diff(v) => v
                    .diff
                    .as_ref()
                    .and_then(|d| d.syntax.as_ref())
                    .map_or(0, |s| s.span_count()),
                _ => 0,
            },
            match &app.mode {
                Mode::Diff(v) => v.changes.files.len(),
                _ => 0,
            },
            matches!(&app.mode, Mode::Diff(v) if v.changes.error.is_some()),
            app.checkout_confirmation
                .as_ref()
                .map_or(0, |d| d.choices.len()),
            self.engine.operations.labels.len(),
            self.engine.operations.cursor,
            self.engine
                .operations
                .conflict
                .as_ref()
                .map_or(0, |c| c.files.len()),
            format_args!(
                "footer_panel={:?}\nupdate_available={} update_dialog={}\n{}\n{}\n{}\n{}\nimage_cache_bytes={} image_cache_images={} image_cache_busy={} image_cache_cleared={}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
                self.status_panel,
                self.updates.available.is_some(),
                self.updates.open,
                self.engine.operation_status,
                self.operations.summary(),
                self.request_summary(cx),
                self.avatars.summary(),
                self.image_cache.stats.map_or(0, |s| s.bytes),
                self.image_cache.stats.map_or(0, |s| s.images),
                self.image_cache.busy,
                self.image_cache.cleared,
                self.improvement_scenario_summary(),
                self.toolbar_scenario_summary(),
                self.filter_scenario_summary(),
                self.general_scenario_summary(),
                self.todo_scenario_summary(),
                self.ghost_checkout_summary(),
                self.conflicts_summary(),
                self.branch_cleanup_summary(),
                self.tools_icons_scenario_summary(),
            ),
        )
    }
}
impl Render for Desktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_window_title(window);
        self.workspace_hover_changed(window);
        self.workspace_scenario_schedule(window, cx);
        if self.engine.landing() || self.workspaces.welcome {
            let landing = self.landing_page(window, cx);
            let body = self.workspace_body(landing, window, cx);
            return column()
                .relative()
                .size_full()
                .capture_key_down(cx.listener(|v, e, window, cx| {
                    if !v.workspace_group_key(e, window, cx) {
                        v.workflow_key(e, window, cx);
                    }
                }))
                .font_family("Segoe UI")
                .text_size(px(14.))
                .text_color(rgb(palette().text))
                .bg(shell::backdrop())
                .child(self.workspace_header(window, cx))
                .child(body)
                .child(self.status_bar(cx))
                .children(self.status_details(cx))
                .children(self.operations_overlay(cx))
                .children(self.update_dialog(cx))
                .children(self.workspace_group_dialog(cx))
                .children(self.command_overlay(window, cx))
                .into_any_element();
        }
        self.sync_inputs(window, cx);
        let content = if self.composer.as_ref().is_some_and(|c| c.active) {
            self.request_content(window, cx)
        } else if self.operations.tab.is_some() {
            self.operations_content(cx)
        } else if self.cleanup.open {
            self.cleanup_content(cx)
        } else if self.stashes.open {
            self.stash_panel(cx)
                .unwrap_or_else(|| div().into_any_element())
        } else if self.engine.app.settings.open {
            self.settings(cx)
        } else if self.engine.app.branches.open {
            self.branches(cx)
        } else if matches!(self.engine.app.mode, Mode::Diff(_)) {
            self.diff(window, cx)
        } else {
            column()
                .flex_1()
                .child(self.graph_toolbar(window, cx))
                .child(
                    row()
                        .flex_1()
                        .min_h_0()
                        .items_start()
                        .gap_0()
                        .child(self.graph(window, cx))
                        .child(
                            div()
                                .id("pane-divider")
                                .w(px(5.))
                                .h_full()
                                .cursor_col_resize()
                                .bg(rgb(palette().bg))
                                .hover(|s| s.bg(rgb(palette().control)))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|v, _, _, _| v.resizing = true),
                                ),
                        )
                        .child(self.details(window, cx)),
                )
                .into_any_element()
        };
        self.toolbar_scenario_schedule(window, cx);
        self.command_scenario(window, cx);
        self.filter_scenario_schedule(window, cx);
        self.general_scenario_schedule(window, cx);
        self.appearance_scenario_schedule(window, cx);
        self.todo_scenario_schedule(window, cx);
        self.ghost_checkout_schedule(window, cx);
        self.conflicts_schedule(window, cx);
        self.discard_scenario_schedule(window, cx);
        self.graph_feature_schedule(window, cx);
        self.graph_polish_schedule(window, cx);
        self.graph_context_schedule(window, cx);
        self.branch_cleanup_schedule(window, cx);
        self.ui_feature_schedule(window, cx);
        self.refresh_bench_schedule(window, cx);
        self.request_branches_schedule(window, cx);
        let app = &self.engine.app;
        let dialog = app.checkout_confirmation.as_ref().map(|d| {
            dialog_overlay(
                dialog_body("Confirm checkout")
                    .relative()
                    .children(self.ghost_checkout_modal_probe())
                    .child(
                        column()
                            .id("checkout-options")
                            .gap_2()
                            .max_h(px(360.))
                            .overflow_y_scroll()
                            .children(
                                d.choices
                                    .iter()
                                    .enumerate()
                                    .map(|(i, c)| self.checkout_choice(i, c, cx)),
                            ),
                    )
                    .child(dialog_actions().child(self.button(
                        "cancel-checkout",
                        "Cancel",
                        Action::CancelCheckout,
                        cx,
                    ))),
            )
        });
        if self.scroll_step > 0 && self.scroll_step <= 121 {
            let weak = cx.entity().downgrade();
            window.on_next_frame(move |window, cx| {
                let _ = weak.update(cx, |v, cx| {
                    if let Some(start) = v.frame_start.take() {
                        v.frame_samples.push(start.elapsed().as_secs_f64() * 1000.);
                    }
                    v.scroll_step += 1;
                    if v.scroll_step <= 121 {
                        let handler_start = Instant::now();
                        match v.scenario.as_deref() {
                            Some("history-scroll") => v.history_scenario_scroll(v.scroll_step),
                            Some("request-edit" | "request-tabs" | "request-clear") => {
                                v.request_scenario_step(window, cx)
                            }
                            Some("rebase-scroll" | "rebase-edit") => {
                                v.rebase_scenario_step(v.scroll_step, window, cx);
                            }
                            Some("status-panels") => {
                                if matches!(v.scroll_step % 4, 1 | 2) {
                                    v.toggle_status_panel(status::Panel::Details);
                                } else {
                                    v.operation_action(operations::Action::History, window, cx);
                                }
                            }
                            Some("update-available") => {
                                v.updates.open = v.scroll_step % 2 == 1;
                            }
                            Some("settings-tabs") => {
                                v.action(Action::SettingsTab(v.scroll_step % 3), window, cx)
                            }
                            Some("general-tabs") => v.general_scenario_step(window, cx),
                            Some("files-scroll") => {
                                let n = v
                                    .engine
                                    .app
                                    .details_changes
                                    .as_ref()
                                    .map_or(0, |c| c.tree.visible.len());
                                v.files_scroll.scroll_to_item(
                                    (v.scroll_step * 7) % n.max(1),
                                    ScrollStrategy::Top,
                                );
                            }
                            Some("graph-resize") => {
                                v.graph_width = Some(if v.scroll_step.is_multiple_of(2) {
                                    84.
                                } else {
                                    420.
                                });
                            }
                            Some("tabs") => {
                                if v.scroll_step.is_multiple_of(2) {
                                    v.engine.app.park_diff();
                                } else {
                                    v.engine.app.resume_diff();
                                }
                            }
                            Some("wrap-scroll") => {
                                v.diff_scroll.scroll_to_item(
                                    (v.scroll_step * 37) % v.wrap_layout.rows.len().max(1),
                                    ScrollStrategy::Top,
                                );
                            }
                            Some("diff-scroll") => {
                                let n = match &v.engine.app.mode {
                                    Mode::Diff(d) => d.diff.as_ref().map_or(0, |d| d.rows.len()),
                                    _ => 0,
                                };
                                v.diff_scroll.scroll_to_item(
                                    (v.scroll_step * 37) % n.max(1),
                                    ScrollStrategy::Top,
                                );
                            }
                            Some("diff-pan") => v
                                .diff_horizontal
                                .set_x(-px(((v.scroll_step * 37) % 1600) as f32)),
                            _ => {
                                let row = (v.scroll_step * 37) % v.engine.app.graph_len().max(1);
                                v.graph_scroll.scroll_to_item(row, ScrollStrategy::Top);
                            }
                        }
                        v.frame_start = Some(if v.scenario.as_deref() == Some("history-scroll") {
                            handler_start
                        } else {
                            Instant::now()
                        });
                        cx.notify();
                    } else {
                        v.engine.mark("desktop scroll done (120 measured frames)");
                        cx.notify();
                        if let Some(path) = std::env::var_os("GIT_RUSTLE_FRAME_SAMPLES") {
                            let _ = std::fs::write(
                                path,
                                serde_json::to_vec_pretty(&v.frame_samples[1..]).unwrap(),
                            );
                        }
                    }
                });
            });
        }
        if self.scenario_started
            && self.scenario.is_some()
            && !self.workspace_scenario()
            && !self.scenario_presented
            && self.scenario_ready()
            && (!matches!(
                self.scenario.as_deref(),
                Some("avatar-cache" | "avatar-cache-busy")
            ) || self.avatars.first_visible_decoded(window, cx))
            && (!matches!(
                self.scenario.as_deref(),
                Some("provider-scroll" | "provider-menu")
            ) || self.provider_scenario_ready(window, cx))
            && (!matches!(
                self.scenario.as_deref(),
                Some("tool-icons" | "tool-icons-diff" | "tool-icons-merge")
            ) || self.tools_icons_scenario_ready(window, cx))
        {
            let weak = cx.entity().downgrade();
            window.on_next_frame(move |window, cx| {
                let _ = weak.update(cx, |v, cx| {
                    v.improvement_scenario_assert(window, cx);
                    if v.scenario.as_deref() == Some("filter-visuals") {
                        v.filter_scenario_assert();
                    }
                    v.general_scenario_assert();
                    v.todo_scenario_assert();
                    v.ghost_checkout_assert();
                    v.conflicts_assert();
                    v.branch_cleanup_assert();
                    if matches!(v.scenario.as_deref(), Some("tag-dialog" | "tag-create")) {
                        v.tag_scenario_assert(v.scenario.as_deref() == Some("tag-create"));
                    }
                    v.scenario_presented = true;
                    v.engine.mark("desktop scenario frame");
                });
            });
        }
        let weak = cx.entity().downgrade();
        if !self.engine.has_presented()
            && (!app.history.is_empty()
                || matches!(
                    app.load,
                    crate::app::LoadState::Complete
                        | crate::app::LoadState::Cached
                        | crate::app::LoadState::Error(_)
                ))
        {
            window.on_next_frame(move |_, cx| {
                let _ = weak.update(cx, |v, cx| {
                    v.engine.presented();
                    v.changed(cx);
                });
            });
        }
        column()
            .relative()
            .size_full()
            .capture_key_down(cx.listener(|v, e: &KeyDownEvent, window, cx| {
                if v.workspace_group_key(e, window, cx) || v.workflow_key(e, window, cx) {
                    return;
                }
                if v.ai.show_result {
                    if e.keystroke.key == "escape" {
                        v.ai_action(ai::Action::Close, window, cx);
                    }
                    if e.keystroke.modifiers.control && e.keystroke.key == "c" {
                        v.ai_action(ai::Action::Copy, window, cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                if e.keystroke.key == "f5" && !e.keystroke.modifiers.alt {
                    v.action(refresh_action(e.keystroke.modifiers.control), window, cx);
                    cx.stop_propagation();
                    window.prevent_default();
                    return;
                }
                if e.keystroke.key == "escape" && v.tools_picker_open() {
                    v.tools_action(external_tools::Action::ClosePicker, window, cx);
                    cx.stop_propagation();
                    window.prevent_default();
                    return;
                }
                if e.keystroke.key == "escape" && v.clear_active_filter(window, cx) {
                    cx.stop_propagation();
                    window.prevent_default();
                    return;
                }
                if e.keystroke.key == "escape"
                    && matches!(v.engine.app.mode, Mode::Diff(_))
                    && !v.engine.app.settings.open
                    && !v.engine.app.branches.open
                    && !v.operations.modal_open()
                    && !v.updates.open
                    && !v.ref_storage.confirming
                    && v.pending_discard.is_none()
                    && v.engine.app.checkout_confirmation.is_none()
                    && !v.composer.as_ref().is_some_and(|c| c.active)
                    && v.operations.tab.is_none()
                    && !v.stashes.open
                    && !v.cleanup.open
                    && v.status_panel.is_none()
                    && v.context_menu.is_none()
                {
                    v.select_focus.focus(window);
                    v.action(Action::Tab(Tab::Graph), window, cx);
                    cx.stop_propagation();
                    window.prevent_default();
                    return;
                }
                if e.keystroke.modifiers.control
                    && !e.keystroke.modifiers.alt
                    && !e.keystroke.modifiers.shift
                    && e.keystroke.key == "f"
                    && v.focus_search(window, cx)
                {
                    cx.stop_propagation();
                    window.prevent_default();
                }
            }))
            .on_key_down(cx.listener(|v, e: &KeyDownEvent, window, cx| {
                if v.ref_storage.confirming {
                    if e.keystroke.key == "escape" {
                        v.ref_storage_action(ref_storage::Action::Cancel, cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                if v.updates.open {
                    if e.keystroke.key == "escape" && !v.updates.installing {
                        v.updates.open = false;
                        cx.notify();
                    }
                    cx.stop_propagation();
                    return;
                }
                if e.keystroke.key == "escape" && v.status_panel.take().is_some() {
                    v.operations.dismiss_history_review();
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                if e.keystroke.key == "escape" && v.operations.dismiss() {
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                if e.keystroke.key == "escape"
                    && (v.pending_discard.take().is_some() | v.discard_batch.take().is_some())
                {
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                if e.keystroke.key == "escape" && v.context_menu.take().is_some() {
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                if v.select_focus.is_focused(window)
                    && e.keystroke.modifiers.control
                    && e.keystroke.key == "c"
                {
                    let s = v.selection.borrow();
                    if let Mode::Diff(view) = &v.engine.app.mode
                        && let Some(diff) = &view.diff
                    {
                        let text = s.copy(diff);
                        if !text.is_empty() {
                            cx.write_to_clipboard(ClipboardItem::new_string(text));
                        }
                    }
                    cx.stop_propagation();
                }
            }))
            .on_mouse_move(cx.listener(|v, e: &MouseMoveEvent, window, cx| {
                if v.resizing_graph && e.pressed_button == Some(MouseButton::Left) {
                    v.graph_width = Some(
                        (f32::from(e.position.x) - v.sidebar_width() - 16.).clamp(
                            28.,
                            (f32::from(window.viewport_size().width)
                                - v.sidebar_width()
                                - v.pane_width
                                - 250.)
                                .max(28.),
                        ),
                    );
                    cx.notify();
                }
                if let Some(offset) = v.diff_resize_offset
                    && e.pressed_button == Some(MouseButton::Left)
                {
                    v.diff_sidebar =
                        f32::from(window.viewport_size().width - e.position.x) - offset;
                    cx.notify();
                }
                if v.resizing && e.pressed_button == Some(MouseButton::Left) {
                    v.pane_width = (f32::from(window.viewport_size().width - e.position.x) - 6.)
                        .clamp(320., 800.);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|v, _, _, _| {
                    v.resizing_graph = false;
                    v.resizing = false;
                    v.diff_resize_offset = None;
                    v.selection.borrow_mut().dragging = false;
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|v, _, _, _| {
                    v.selection.borrow_mut().dragging = false;
                    v.resizing_graph = false;
                    v.resizing = false;
                    v.diff_resize_offset = None;
                }),
            )
            .bg(shell::backdrop())
            .text_color(rgb(palette().text))
            .font_family("Segoe UI")
            .text_size(px(14.))
            .child(self.workspace_header(window, cx))
            .child(self.workspace_body(content, window, cx))
            .child(self.status_bar(cx))
            .children(self.status_details(cx))
            .children(dialog)
            .children(self.base_diff_dialog(window, cx))
            .children(self.graph_feature_probe(0, 5))
            .children(self.graph_context_probe(3))
            .children(self.operations_overlay(cx))
            .children(self.context_menu.map(|p| self.commit_menu(p, window, cx)))
            .children(self.discard_menu(window, cx))
            .children(self.update_dialog(cx))
            .children(self.ref_storage_confirmation(cx))
            .children(self.ai_overlay(cx))
            .children(self.workspace_group_dialog(cx))
            .children(self.command_overlay(window, cx))
            .into_any_element()
    }
}

fn change_icon(kind: Option<diff::ChangeKind>) -> (&'static str, u32) {
    use diff::ChangeKind;
    match kind {
        Some(ChangeKind::Added) => ("file-plus", palette().added),
        Some(ChangeKind::Deleted) => ("file-minus", palette().removed),
        Some(ChangeKind::Renamed) => ("file-rename", palette().warning),
        Some(ChangeKind::Modified) => ("file-text", palette().remote_text),
        None => ("folder", palette().warning),
    }
}

fn diff_stats(added: u32, removed: u32) -> Div {
    row()
        .flex_shrink_0()
        .gap_1()
        .font_family("Cascadia Mono")
        .text_size(px(12.))
        .child(
            div()
                .text_color(rgb(palette().added))
                .child(format!("+{added}")),
        )
        .child(
            div()
                .text_color(rgb(palette().removed))
                .child(format!("−{removed}")),
        )
}

fn diff_line(
    line: Option<&diff::Line>,
    highlights: (&[diff::syntax::Span], &str),
    id: (u32, usize, bool, usize),
    span: Option<std::ops::Range<usize>>,
    selection: std::rc::Rc<std::cell::RefCell<crate::selectable::Selection>>,
    focus: FocusHandle,
    horizontal: std::rc::Rc<std::cell::Cell<Pixels>>,
) -> Div {
    let (syntax, search_query) = highlights;
    let added = id.2;
    let changed = line.is_some_and(|l| l.kind != diff::LineKind::Context);
    let offset = span.as_ref().map_or(0, |r| r.start);
    let text = line
        .map(|l| {
            span.as_ref()
                .map_or_else(|| l.text.clone(), |r| l.text[r.clone()].to_string())
        })
        .unwrap_or_default();
    let hl = line
        .map(|l| {
            if span.is_none() {
                return l.hl.clone();
            }
            let start = l.text[..offset].chars().count();
            let end = start + text.chars().count();
            l.hl.iter()
                .filter_map(|r| {
                    let a = r.start.max(start);
                    let b = r.end.min(end);
                    (a < b).then_some(a.saturating_sub(start)..b.saturating_sub(start))
                })
                .collect()
        })
        .unwrap_or_default();
    row()
        .flex_1()
        .min_w_0()
        .h_full()
        .gap_1()
        .overflow_hidden()
        .font_family("Cascadia Mono")
        .text_size(px(12.))
        .bg(rgb(if line.is_none() {
            palette().panel
        } else if changed {
            if added {
                palette().added_bg
            } else {
                palette().removed_bg
            }
        } else {
            palette().bg
        }))
        .child(
            div()
                .w(px(crate::desktop_scroll::GUTTER - 4.))
                .flex_shrink_0()
                .h_full()
                .flex()
                .items_center()
                .justify_end()
                .pr_1()
                .border_l_1()
                .border_color(rgb(palette().inspector_line))
                .text_color(rgb(if !changed {
                    palette().muted
                } else if added {
                    palette().added
                } else {
                    palette().removed
                }))
                .child(
                    line.filter(|_| offset == 0)
                        .map(|l| {
                            let marker = match (changed, added) {
                                (true, true) => '+',
                                (true, false) => '−',
                                _ => ' ',
                            };
                            format!("{} {marker}", l.no)
                        })
                        .unwrap_or_default(),
                ),
        )
        .when(line.is_some(), |s| {
            let decorations = crate::selectable::Decorations {
                changes: hl,
                matches: line.map_or_else(Vec::new, |line| {
                    diff::search::visible_highlight_ranges(
                        &line.text,
                        search_query,
                        offset..offset + text.len(),
                    )
                }),
                syntax: diff::syntax::clipped(syntax, offset..offset + text.len()),
            };
            s.child(crate::selectable::line(
                id,
                text,
                decorations,
                selection,
                focus,
                horizontal,
                offset,
            ))
        })
}

#[derive(Clone, Copy)]
struct GraphColumn {
    width: f32,
    pitch: f32,
    capacity: usize,
}

impl GraphColumn {
    fn new(lanes: usize, available: f32, manual: Option<f32>) -> Self {
        let preferred = (lanes.max(5) as f32 * 14.).min((available * 0.36).max(70.));
        let width = manual
            .unwrap_or(preferred)
            .clamp(28., (available - 250.).max(28.));
        // Leave room for the outer node outlines and keep adjacent tracks distinct.
        let pitch = ((width - 14.) / lanes.saturating_sub(1).max(1) as f32).clamp(10., 14.);
        let capacity = if 14. + 10. * lanes.saturating_sub(1) as f32 > width {
            // Reserve an edge indicator for a commit beyond the divider.
            1 + ((width - 24.) / pitch) as usize
        } else {
            lanes.max(1 + ((width - 14.) / 14.) as usize)
        };
        Self {
            width,
            pitch,
            capacity,
        }
    }
    fn x(self, lane: usize) -> f32 {
        lane as f32 * self.pitch + 7.
    }
    fn center(self, bounds: Bounds<Pixels>, lane: usize) -> Point<Pixels> {
        point(
            bounds.left() + px(self.x(lane)),
            bounds.top() + bounds.size.height / 2.,
        )
    }
}

fn paint_clipped_node(bounds: Bounds<Pixels>, color: Hsla, window: &mut Window) {
    let x = bounds.right() - px(2.);
    let y = bounds.top() + bounds.size.height / 2.;
    let mut arrow = PathBuilder::stroke(px(2.));
    arrow.move_to(point(x - px(4.), y - px(4.)));
    arrow.line_to(point(x, y));
    arrow.line_to(point(x - px(4.), y + px(4.)));
    if let Ok(path) = arrow.build() {
        window.paint_path(path, color);
    }
}

const GRAPH_NODE_RADIUS: f32 = 4.5;

fn paint_graph_node(center: Point<Pixels>, color: Hsla, hollow: bool, window: &mut Window) {
    let radius = px(GRAPH_NODE_RADIUS);
    window.paint_quad(quad(
        Bounds::new(
            center - point(radius, radius),
            size(radius * 2., radius * 2.),
        ),
        radius,
        if hollow { rgba(0) } else { rgb(palette().bg) },
        px(if hollow { 2. } else { 3. }),
        color,
        BorderStyle::Solid,
    ));
}

fn paint_graph_node_outline(center: Point<Pixels>, window: &mut Window) {
    let radius = px(GRAPH_NODE_RADIUS + 2.);
    window.paint_quad(quad(
        Bounds::new(
            center - point(radius, radius),
            size(radius * 2., radius * 2.),
        ),
        radius,
        rgba(0),
        px(2.),
        rgb(palette().pending_line),
        BorderStyle::Solid,
    ));
}

fn graph_connects_top(kind: CellKind) -> bool {
    matches!(
        kind,
        CellKind::Vertical
            | CellKind::Node
            | CellKind::MergeNode
            | CellKind::Cross
            | CellKind::EndFromRight
            | CellKind::EndFromLeft
            | CellKind::JoinFromLeft
            | CellKind::JoinFromRight
    )
}

fn graph_connects_bottom(kind: CellKind) -> bool {
    matches!(
        kind,
        CellKind::Vertical
            | CellKind::Node
            | CellKind::MergeNode
            | CellKind::Cross
            | CellKind::StartToRight
            | CellKind::StartToLeft
            | CellKind::JoinFromLeft
            | CellKind::JoinFromRight
    )
}

/// A node may start or end a lane. Check its neighbours in the actual
/// layout, including rows just outside the virtualized viewport.
struct NodeLinks {
    lane: usize,
    incoming: bool,
    outgoing: bool,
}

fn node_links(
    app: &crate::app::App,
    index: usize,
    row: usize,
    lane: usize,
    node: Option<GraphCell>,
) -> NodeLinks {
    // Search projects ancestry onto matching commits. In the full history
    // Pending is inserted above HEAD without changing the stored lane layout.
    let filtered = app.search.active();
    let position = if filtered { row } else { index };
    let adjacent = |pos: usize| {
        if filtered {
            let result = app.search.result.as_ref()?;
            let cell = *result.graph.get(pos)?.0.get(lane)?;
            let commit = app.history.commits.get(*result.rows.get(pos)?)?;
            Some((cell, commit.parents.len != 0))
        } else {
            let commit = app.history.commits.get(pos)?;
            Some((
                *app.history.row_cells(pos).get(lane)?,
                commit.parents.len != 0,
            ))
        }
    };
    let pending = !filtered && app.pending.exists() && app.pending.head_index == Some(index);
    let incoming = pending
        || position
            .checked_sub(1)
            .and_then(adjacent)
            .is_some_and(|(above, parents)| lane_connected(Some(above), parents, node));
    let outgoing = lane_connected(
        node,
        app.history.commits[index].parents.len != 0,
        adjacent(position + 1).map(|(below, _)| below),
    );
    NodeLinks {
        lane,
        incoming,
        outgoing,
    }
}

fn lane_connected(
    previous: Option<GraphCell>,
    previous_has_parents: bool,
    next: Option<GraphCell>,
) -> bool {
    match (previous, next) {
        (Some(previous), Some(next)) => {
            previous.color() == next.color()
                && graph_connects_top(next.kind())
                && graph_connects_bottom(previous.kind())
                && (previous_has_parents
                    || !matches!(previous.kind(), CellKind::Node | CellKind::MergeNode))
        }
        _ => false,
    }
}

fn graph_color(cell: GraphCell, flag: u8) -> Hsla {
    let color: Hsla = rgb(palette().colors[cell.color() as usize % palette().colors.len()]).into();
    if flag & 1 != 0 {
        color.opacity(0.42)
    } else {
        color
    }
}

/// The synthetic row sits immediately above HEAD: only its incoming lanes
/// cross this row. Merge-parent starts and horizontal connectors belong below it.
fn pending_graph_cells(head: &[GraphCell], lane: usize) -> Vec<GraphCell> {
    let mut cells: Vec<_> = head
        .iter()
        .enumerate()
        .map(|(i, cell)| {
            if i == lane {
                GraphCell::new(CellKind::Node, cell.color())
            } else if graph_connects_top(cell.kind()) {
                GraphCell::new(CellKind::Vertical, cell.color())
            } else {
                GraphCell::EMPTY
            }
        })
        .collect();
    // Unborn repositories and history still loading have no HEAD row yet.
    if cells.len() <= lane {
        cells.resize(lane + 1, GraphCell::EMPTY);
        cells[lane] = GraphCell::new(CellKind::Node, 0);
    }
    cells
}

fn paint_graph_connection(
    window: &mut Window,
    quad: PaintQuad,
    trace: Option<&graph_polish::PaintTrace>,
) {
    window.paint_quad(quad);
    if let Some(trace) = trace {
        trace.connection();
    }
}

fn pending_graph_canvas(
    tracks: GraphColumn,
    lane: usize,
    incoming: bool,
    cells: Vec<GraphCell>,
    flags: Vec<u8>,
    hovered: Vec<u8>,
    trace: Option<graph_polish::PaintTrace>,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            if let Some(trace) = &trace {
                trace.begin(bounds, true);
            }
            for outline in [true, false] {
                for (i, cell) in cells.iter().enumerate().take(tracks.capacity) {
                    let center = tracks.center(bounds, i);
                    let mark = hovered.get(i).copied().unwrap_or(0);
                    if outline
                        && mark & (crate::graph::selection::UP | crate::graph::selection::DOWN) == 0
                    {
                        continue;
                    }
                    let color = if outline {
                        rgb(palette().pending_line).into()
                    } else {
                        graph_color(*cell, flags.get(i).copied().unwrap_or(0))
                    };
                    let track_width = px(if outline { 6. } else { 2. });
                    if i == lane {
                        if incoming && (!outline || mark & crate::graph::selection::UP != 0) {
                            paint_graph_connection(
                                window,
                                fill(
                                    Bounds::new(
                                        point(center.x - track_width / 2., bounds.top()),
                                        size(
                                            track_width,
                                            center.y - px(GRAPH_NODE_RADIUS) - bounds.top(),
                                        ),
                                    ),
                                    color,
                                ),
                                trace.as_ref(),
                            );
                        }
                        if outline && mark & crate::graph::selection::DOWN == 0 {
                            continue;
                        }
                        // Stop at the rim so the pending marker stays hollow on every background.
                        let start = center.y + px(GRAPH_NODE_RADIUS);
                        paint_graph_connection(
                            window,
                            fill(
                                Bounds::new(
                                    point(center.x - track_width / 2., start),
                                    size(track_width, bounds.bottom() - start),
                                ),
                                color,
                            ),
                            trace.as_ref(),
                        );
                    } else if cell.kind() == CellKind::Vertical {
                        paint_graph_connection(
                            window,
                            fill(
                                Bounds::new(
                                    point(center.x - track_width / 2., bounds.top()),
                                    size(track_width, bounds.size.height),
                                ),
                                color,
                            ),
                            trace.as_ref(),
                        );
                    }
                }
            }
            // Foreground markers are painted only after every connection pass.
            if lane >= tracks.capacity {
                if let Some(cell) = cells.get(lane) {
                    paint_clipped_node(bounds, graph_color(*cell, 0), window);
                }
            } else {
                let center = tracks.center(bounds, lane);
                if hovered
                    .get(lane)
                    .is_some_and(|flag| flag & crate::graph::hover::GLYPH != 0)
                {
                    paint_graph_node_outline(center, window);
                    if let Some(trace) = &trace {
                        trace.node();
                    }
                }
                let color = cells
                    .get(lane)
                    .map(|cell| graph_color(*cell, flags.get(lane).copied().unwrap_or(0)))
                    .unwrap_or_else(|| rgb(palette().colors[0]).into());
                paint_graph_node(center, color, true, window);
                if let Some(trace) = &trace {
                    trace.node();
                }
            }
        },
    )
    .w(px(tracks.width))
    .h_full()
    .flex_shrink_0()
}

fn connects_left(kind: CellKind) -> bool {
    use CellKind::*;
    matches!(
        kind,
        Horizontal | Cross | EndFromRight | StartToRight | JoinFromLeft
    )
}

fn connects_right(kind: CellKind) -> bool {
    use CellKind::*;
    matches!(
        kind,
        Horizontal | Cross | EndFromLeft | StartToLeft | JoinFromRight
    )
}

/// A curve skips the cell centre. Keep the junction square if another
/// connector needs to meet it there.
fn single_lane_turn(cells: &[GraphCell], i: usize) -> Option<usize> {
    let node = match cells[i].kind() {
        CellKind::EndFromRight | CellKind::StartToRight => {
            if cells.get(i + 1).is_some_and(|c| connects_left(c.kind())) {
                return None;
            }
            i.checked_sub(1)?
        }
        CellKind::EndFromLeft | CellKind::StartToLeft => {
            if i > 0 && connects_right(cells[i - 1].kind()) {
                return None;
            }
            i + 1
        }
        _ => return None,
    };
    matches!(
        cells.get(node)?.kind(),
        CellKind::Node | CellKind::MergeNode
    )
    .then_some(node)
}

fn graph_canvas(
    cells: Vec<GraphCell>,
    flags: Vec<u8>,
    hovered: Vec<u8>,
    tracks: GraphColumn,
    links: NodeLinks,
    trace: Option<graph_polish::PaintTrace>,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            if let Some(trace) = &trace {
                trace.begin(bounds, false);
            }
            for outline in [true, false] {
                for (i, c) in cells.iter().enumerate().take(tracks.capacity) {
                    let hover = hovered.get(i).copied().unwrap_or(0);
                    if outline && hover == 0 {
                        continue;
                    }
                    let center = tracks.center(bounds, i);
                    let x = center.x;
                    let middle = center.y;
                    use crate::graph::selection::{DOWN, LEFT, RIGHT, UP};
                    let highlighted = hover & (UP | DOWN) != 0;
                    let base = graph_color(*c, flags.get(i).copied().unwrap_or(0));
                    let color = if outline && highlighted {
                        rgb(palette().pending_line).into()
                    } else {
                        base
                    };
                    let connector = hover & (LEFT | RIGHT) != 0;
                    let connector_color = if outline && connector {
                        rgb(palette().pending_line).into()
                    } else {
                        base
                    };
                    let vertical_width = px(if outline { 6. } else { 2. });
                    let horizontal_width = px(if outline { 6. } else { 2. });
                    let k = c.kind();
                    let node = matches!(k, CellKind::Node | CellKind::MergeNode);
                    let (top, bottom) = if node {
                        (links.incoming, links.outgoing)
                    } else {
                        (graph_connects_top(k), graph_connects_bottom(k))
                    };
                    let top = top && (!outline || hover & UP != 0);
                    let bottom = bottom && (!outline || hover & DOWN != 0);
                    // Bend single-lane turns into their node. Longer crossings
                    // keep the straight shared segment and both hit-test lanes.
                    if (!outline || (highlighted && connector))
                        && (top || bottom)
                        && let Some(j) = single_lane_turn(&cells, i)
                    {
                        let mut turn = PathBuilder::stroke(vertical_width);
                        turn.move_to(point(x, if top { bounds.top() } else { bounds.bottom() }));
                        turn.curve_to(tracks.center(bounds, j), center);
                        if let Ok(path) = turn.build() {
                            window.paint_path(path, color);
                            if let Some(trace) = &trace {
                                trace.connection();
                            }
                            continue;
                        }
                    }
                    if (top || bottom) && (!outline || highlighted) {
                        if node
                            && top
                            && let Some(trace) = &trace
                        {
                            trace.node_incoming();
                        }
                        let from = if top { bounds.top() } else { middle };
                        let to = if bottom { bounds.bottom() } else { middle };
                        paint_graph_connection(
                            window,
                            fill(
                                Bounds::new(
                                    point(x - vertical_width / 2., from),
                                    size(vertical_width, to - from),
                                ),
                                color,
                            ),
                            trace.as_ref(),
                        );
                    }
                    if (!outline || hover & LEFT != 0) && connects_left(k) {
                        paint_graph_connection(
                            window,
                            fill(
                                Bounds::new(
                                    point(x - px(tracks.pitch), middle - horizontal_width / 2.),
                                    size(px(tracks.pitch), horizontal_width),
                                ),
                                connector_color,
                            ),
                            trace.as_ref(),
                        );
                    }
                    if (!outline || hover & RIGHT != 0) && connects_right(k) {
                        paint_graph_connection(
                            window,
                            fill(
                                Bounds::new(
                                    point(x, middle - horizontal_width / 2.),
                                    size(px(tracks.pitch), horizontal_width),
                                ),
                                connector_color,
                            ),
                            trace.as_ref(),
                        );
                    }
                }
            }
            // Later lanes may draw horizontal connections across an earlier
            // node's center. Keep all node rims and fills above those lines.
            let lane = links.lane;
            if let Some(cell) = cells.get(lane) {
                let color = graph_color(*cell, flags.get(lane).copied().unwrap_or(0));
                if lane >= tracks.capacity {
                    paint_clipped_node(bounds, color, window);
                    return;
                }
                let center = tracks.center(bounds, lane);
                if hovered
                    .get(lane)
                    .is_some_and(|flag| flag & crate::graph::hover::GLYPH != 0)
                {
                    paint_graph_node_outline(center, window);
                }
                paint_graph_node(center, color, false, window);
                if let Some(trace) = &trace {
                    trace.node();
                }
            }
        },
    )
    .w(px(tracks.width))
    // Fill the commit row so adjacent canvases meet without a vertical gap.
    .h_full()
    .flex_shrink_0()
}

fn graph_menu_branch_item(action: &Action, icon_name: &str, label: &str) -> bool {
    icon_name == "branch"
        || (matches!(action, Action::OpenProviderUrl(_)) && label != "Open commit online")
        || matches!(action, Action::NewRequest(_))
        || matches!(
            action,
            Action::Ai(ai::Action::Rebase(..) | ai::Action::Merge(..))
        )
        || matches!(action, Action::Operation(operation) if matches!(operation.as_ref(), operations::Action::Open(operations::Dialog::Create | operations::Dialog::Rename | operations::Dialog::Delete | operations::Dialog::Merge | operations::Dialog::Rebase, ..)))
}

fn graph_request_branch(
    refs: &crate::git::RefSnapshot,
    branch: &crate::git::RefEntry,
    selected: gix::ObjectId,
) -> bool {
    branch.id == selected
        && (branch.kind == crate::git::RefKind::Branch
            || (branch.kind == crate::git::RefKind::Head
                && refs.head_branch.as_deref() == Some(branch.name.as_str())))
}

fn graph_menu_top_item(action: &Action, request_count: usize) -> bool {
    matches!(
        action,
        Action::Diff
            | Action::DiffBase
            | Action::DiffBaseChoose
            | Action::Checkout
            | Action::Stashes(_)
    ) || matches!(action, Action::Operation(operation) if matches!(operation.as_ref(), operations::Action::Open(operations::Dialog::Reset, ..)) || (request_count == 1 && matches!(operation.as_ref(), operations::Action::Open(operations::Dialog::Delete, ..))))
        || (request_count == 1 && matches!(action, Action::NewRequest(_)))
}

#[cfg(test)]
mod graph_tests {
    use super::{
        Action, CellKind, GraphCell, graph_menu_top_item, graph_request_branch, pending_graph_cells,
    };
    use crate::graph::layout::Layout;

    fn id(n: u8) -> gix::ObjectId {
        gix::ObjectId::from_bytes_or_panic(&[n; 20])
    }

    #[test]
    fn graph_request_menu_includes_current_and_other_local_branches_but_not_detached_head() {
        use crate::git::{RefEntry, RefKind, RefSnapshot};
        let mut refs = RefSnapshot {
            head_branch: Some("Feature".into()),
            ..Default::default()
        };
        for (name, kind, wanted) in [
            ("Feature", RefKind::Head, true),
            ("Dev", RefKind::Branch, true),
            ("HEAD", RefKind::Head, false),
            ("origin/Feature", RefKind::Remote, false),
            ("v1", RefKind::Tag, false),
        ] {
            let branch = RefEntry {
                name: name.into(),
                id: id(1),
                kind,
            };
            assert_eq!(
                graph_request_branch(&refs, &branch, id(1)),
                wanted,
                "{name}"
            );
            assert!(!graph_request_branch(&refs, &branch, id(2)));
        }
        refs.head_branch = None;
        assert!(!graph_request_branch(
            &refs,
            &RefEntry {
                name: "HEAD".into(),
                id: id(1),
                kind: RefKind::Head
            },
            id(1)
        ));
    }

    #[test]
    fn graph_request_menu_is_direct_for_one_branch_and_grouped_for_shared_tips() {
        let request = Action::NewRequest("Feature".into());
        assert!(graph_menu_top_item(&request, 1));
        assert!(!graph_menu_top_item(&request, 2));
        assert!(graph_menu_top_item(&Action::Diff, 2));
    }

    #[test]
    fn graph_fits_parallel_tips_and_bounds_overflow_at_the_divider() {
        let ordinary = super::GraphColumn::new(3, 810., None);
        assert_eq!(ordinary.width, 70.);
        assert_eq!(ordinary.pitch, 14.);
        let dense = super::GraphColumn::new(34, 810., None);
        assert!(dense.capacity >= 19);
        assert!(dense.x(dense.capacity - 1) + 7. <= dense.width - 10.);
        let manual = super::GraphColumn::new(34, 810., Some(476.));
        assert_eq!(manual.capacity, 34);
        assert_eq!(manual.pitch, 14.);
        for lanes in 1..80 {
            for width in [28., 70., 100., 124., 133., 180., 249., 420.] {
                let tracks = super::GraphColumn::new(lanes, 810., Some(width));
                assert!(tracks.x(tracks.capacity - 1) + 6.5 <= width);
            }
        }
    }

    #[test]
    fn curved_tracks_do_not_leave_gaps_at_shared_junctions() {
        use CellKind::*;
        let cells = |kinds: &[CellKind]| {
            kinds
                .iter()
                .map(|&k| GraphCell::new(k, 0))
                .collect::<Vec<_>>()
        };
        for (inner, outer) in [(EndFromRight, EndFromRight), (StartToRight, Cross)] {
            assert_eq!(
                super::single_lane_turn(&cells(&[Node, inner, Vertical]), 1),
                Some(0)
            );
            assert_eq!(
                super::single_lane_turn(&cells(&[Node, inner, outer]), 1),
                None
            );
        }
        assert_eq!(
            super::single_lane_turn(&cells(&[Vertical, StartToLeft, MergeNode]), 1),
            Some(2)
        );
        assert_eq!(
            super::single_lane_turn(&cells(&[JoinFromRight, StartToLeft, MergeNode]), 1),
            None
        );
    }

    #[test]
    fn sibling_merges_start_at_their_nodes_and_keep_shared_parent_lanes() {
        let mut layout = Layout::new();
        let first = layout.push(&id(5), &[id(3), id(2)]);
        let sibling = layout.push(&id(4), &[id(3), id(2)]);
        let parent = layout.push(&id(3), &[id(1)]);
        let connected =
            |a: &crate::graph::layout::GraphRow, b: &crate::graph::layout::GraphRow, lane| {
                super::lane_connected(a.cells.get(lane).copied(), true, b.cells.get(lane).copied())
            };
        let lane = sibling.node_lane as usize;
        assert_ne!(first.node_lane, sibling.node_lane);
        assert!(!connected(&first, &sibling, lane));
        assert!(connected(&first, &sibling, first.node_lane as usize));
        assert!(connected(&first, &sibling, 1));
        assert!(connected(&sibling, &parent, lane));
        assert!(!super::lane_connected(
            Some(parent.cells[lane]),
            true,
            Some(sibling.cells[lane])
        ));
    }

    #[test]
    fn pending_inherits_head_color_and_preserves_parallel_branch() {
        let mut layout = Layout::new();
        let other = layout.push(&id(3), &[id(1)]);
        let head = layout.push(&id(2), &[id(1)]);
        let lane = head.node_lane as usize;
        assert_ne!(lane, other.node_lane as usize);
        let pending = pending_graph_cells(&head.cells, lane);
        assert_eq!(pending[lane].color(), head.cells[lane].color());
        assert_ne!(pending[lane].color(), other.cells[0].color());
        assert_eq!(
            pending[0],
            GraphCell::new(CellKind::Vertical, other.cells[0].color())
        );
    }

    #[test]
    fn pending_preserves_incoming_merge_lanes_but_does_not_start_merge_parents() {
        let mut layout = Layout::new();
        layout.push(&id(4), &[id(2)]);
        layout.push(&id(3), &[id(2)]);
        let head = layout.push(&id(2), &[id(1)]);
        assert_eq!(head.cells[1].kind(), CellKind::EndFromRight);
        let pending = pending_graph_cells(&head.cells, head.node_lane as usize);
        assert_eq!(
            pending[1],
            GraphCell::new(CellKind::Vertical, head.cells[1].color())
        );

        let merge = Layout::new().push(&id(4), &[id(3), id(2)]);
        assert_eq!(merge.cells[1].kind(), CellKind::StartToRight);
        let pending = pending_graph_cells(&merge.cells, merge.node_lane as usize);
        assert_eq!(pending[1], GraphCell::EMPTY);
    }

    #[test]
    fn pending_without_head_has_a_fallback_node() {
        assert_eq!(
            pending_graph_cells(&[], 0),
            vec![GraphCell::new(CellKind::Node, 0)]
        );
    }

    #[test]
    fn pending_below_remote_descendant_preserves_incoming_head_lane() {
        let mut layout = Layout::new();
        let remote = layout.push(&id(3), &[id(2)]);
        let head = layout.push(&id(2), &[id(1)]);
        let lane = head.node_lane as usize;
        assert!(super::graph_connects_bottom(remote.cells[lane].kind()));
        let pending = pending_graph_cells(&head.cells, lane);
        assert_eq!(pending[lane].kind(), CellKind::Node);
        assert_eq!(pending[lane].color(), remote.cells[lane].color());
        assert!(super::graph_connects_top(head.cells[lane].kind()));
        assert!(super::lane_connected(
            Some(remote.cells[lane]),
            true,
            Some(head.cells[lane])
        ));
    }

    #[test]
    fn pending_does_not_connect_to_an_unrelated_root_reusing_the_lane() {
        let node = |color| Some(GraphCell::new(CellKind::Node, color));
        assert!(!super::lane_connected(node(0), false, node(1)));
        assert!(!super::lane_connected(node(0), false, node(0)));
        assert!(!super::lane_connected(node(0), true, node(1)));
        assert!(super::lane_connected(
            Some(GraphCell::new(CellKind::Vertical, 1)),
            false,
            node(1)
        ));
    }
}
