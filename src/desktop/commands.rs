//! The command list exists only while open. Search never walks the history or disk.
use super::*;
use crate::appearance::ThemeChoice;
use crate::recent::{display_path, path_key};
use std::path::PathBuf;

#[derive(Clone)]
enum Command {
    Run(Action),
    Home,
    Resume,
    Changes,
    Find,
    Open,
    Switch(PathBuf, workspace_view::Open),
    FocusDraft,
    Repositories,
}

struct Item {
    command: Command,
    label: String,
    detail: String,
    glyph: &'static str,
    shortcut: &'static str,
    keywords: String,
}

impl Item {
    fn new(
        command: Command,
        glyph: &'static str,
        label: impl Into<String>,
        detail: impl Into<String>,
        shortcut: &'static str,
    ) -> Self {
        let label = label.into();
        let detail = detail.into();
        let keywords = format!("{label} {detail} {shortcut}").to_lowercase();
        Self {
            command,
            glyph,
            label,
            detail,
            shortcut,
            keywords,
        }
    }
}

pub(super) struct Palette {
    input: Entity<InputState>,
    _subscription: Subscription,
    previous: Option<FocusHandle>,
    items: Vec<Item>,
    matches: Vec<usize>,
    selected: usize,
    scroll: UniformListScrollHandle,
}

fn matching(items: &[Item], query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    let mut matches: Vec<_> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| {
            query
                .split_whitespace()
                .all(|term| item.keywords.contains(term))
        })
        .map(|(i, _)| i)
        .collect();
    if !query.is_empty() {
        matches.sort_by_key(|&i| !items[i].keywords.starts_with(&query));
    }
    matches
}

impl Desktop {
    pub(super) fn commands_blocked(&self) -> bool {
        self.workspace_group_open()
            || self.operations.modal_open()
            || self.engine.app.checkout_confirmation.is_some()
            || self.ai.show_result
            || self.updates.open
            || self.ref_storage.confirming
            || !self.base_diff.choices.is_empty()
            || self.pending_discard.is_some()
            || self.discard_batch.is_some()
            || self.context_menu.is_some()
            || self.tools_picker_open()
            || self.workspaces.opening
            || self.picking_directory
    }

    fn command_items(&self) -> Vec<Item> {
        use Command::*;
        let app = &self.engine.app;
        let mut items = Vec::new();
        let home = self.engine.landing() || self.workspaces.welcome;
        if self.workspaces.welcome && !self.engine.landing() {
            items.push(Item::new(
                Resume,
                "graph",
                "Resume repository",
                self.engine.repository_path(),
                "Esc",
            ));
        }
        if !home {
            if app.pending.exists() {
                items.push(Item::new(
                    Changes,
                    "file-text",
                    "Pending changes",
                    match app.pending.snapshot.files.len() {
                        1 => "Review 1 changed file".to_owned(),
                        n => format!("Review {n} changed files"),
                    },
                    "Ctrl+4",
                ));
                items.push(Item::new(
                    FocusDraft,
                    "commit",
                    "Write commit message",
                    "Edit your draft for the selected files",
                    "",
                ));
                if self.engine.operations.conflict.is_none() {
                    items.push(Item::new(
                        Run(Action::Stashes(Box::new(stashes::Action::Create))),
                        "stash",
                        "Stash changes…",
                        "Review and name a new stash",
                        "",
                    ));
                }
            }
            if matches!(self.current_tab(), Tab::Graph | Tab::Branches | Tab::Diff) {
                let label = match self.current_tab() {
                    Tab::Branches => "Filter branches",
                    Tab::Diff => "Find in diff",
                    _ => "Search commits",
                };
                items.push(Item::new(
                    Find,
                    "search",
                    label,
                    "Find in the current view",
                    "Ctrl+F",
                ));
            }
            if self.current_tab() == Tab::Graph && app.graph_len() > 0 {
                let count = self.selected_commits.ids(app.selected_id()).len();
                if app.pending.selected || matches!(count, 1 | 2) {
                    items.push(Item::new(
                        Run(Action::Diff),
                        "diff",
                        if count == 2 {
                            "Compare selected commits"
                        } else {
                            "View diff"
                        },
                        "Inspect the selected changes",
                        "Enter",
                    ));
                }
                if !app.pending.selected && count == 1 {
                    items.push(Item::new(
                        Run(Action::CopySha1),
                        "copy",
                        "Copy commit SHA",
                        "Full hash of the selected commit",
                        "",
                    ));
                    items.push(Item::new(
                        Run(Action::DiffBaseChoose),
                        "branch",
                        "Compare with branch base…",
                        "Choose a branch to compare against",
                        "",
                    ));
                }
            }
            if self.current_tab() == Tab::Diff {
                items.push(Item::new(
                    Run(Action::Wrap),
                    "wrap",
                    "Toggle word wrap",
                    "Wrap long diff lines",
                    "",
                ));
            }
            for (tab, icon, name, detail, key) in [
                (
                    Tab::Graph,
                    "graph",
                    "Git Graph",
                    "Browse commit history",
                    "Ctrl+1",
                ),
                (
                    Tab::Branches,
                    "branch",
                    "Branches",
                    "Find, compare or switch branches",
                    "Ctrl+2",
                ),
                (
                    Tab::Stashes,
                    "stash",
                    "Stashes",
                    "Set changes aside or restore work",
                    "Ctrl+3",
                ),
                (
                    Tab::Cleanup,
                    "broom",
                    "Branch cleanup",
                    "Review local cleanup candidates",
                    "",
                ),
                (
                    Tab::Settings,
                    "settings",
                    "Settings",
                    "Project, providers and preferences",
                    "Ctrl+,",
                ),
            ] {
                items.push(Item::new(Run(Action::Tab(tab)), icon, name, detail, key));
            }
            if app.parked_diff.is_some() {
                items.push(Item::new(
                    Run(Action::Tab(Tab::Diff)),
                    "diff",
                    "Resume diff",
                    "Return to the open comparison",
                    "",
                ));
            }
            items.push(Item::new(
                Run(Action::Head),
                "head",
                "Jump to current work",
                "Clear filters and return to pending changes or HEAD",
                "",
            ));
            if !self.engine.operation_busy
                && !app.pending.busy
                && !app.branches.busy
                && !app.settings.saving
            {
                items.push(Item::new(
                    Run(self.new_branch_action()),
                    "branch-add",
                    "Create branch…",
                    "Review the starting commit and branch name",
                    "",
                ));
                items.push(Item::new(
                    Run(Action::Operation(Box::new(operations::Action::Open(
                        operations::Dialog::Push,
                        String::new(),
                        String::new(),
                    )))),
                    "push",
                    "Review push…",
                    "Inspect outgoing changes before pushing",
                    "",
                ));
            }
            items.push(Item::new(
                Run(Action::Operation(Box::new(operations::Action::History))),
                "history",
                "Undo history",
                "Review recoverable operations and redo",
                "",
            ));
            items.push(Item::new(
                Run(Action::Refresh),
                "refresh",
                "Refresh repository",
                "Check local changes and server tips",
                "F5",
            ));
            items.push(Item::new(
                Run(Action::ForceRefresh),
                "refresh",
                "Refresh all views",
                "Reload branches, tags and stashes",
                "Ctrl+F5",
            ));
            items.push(Item::new(
                Run(Action::Explorer),
                "folder",
                "Open in Explorer",
                "Show the working directory",
                "",
            ));
            items.push(Item::new(
                Run(Action::Terminal),
                "terminal",
                "Open in Terminal",
                "Launch Windows Terminal here",
                "",
            ));
            let mut repositories = Item::new(
                Home,
                "repositories",
                "Repositories",
                "Browse recent and pinned repositories",
                "",
            );
            repositories.keywords.push_str(" home");
            items.push(repositories);
        }
        if !self.repository_switch_busy() {
            items.push(Item::new(
                Repositories,
                "project-folder",
                "Switch repository…",
                "Search recent and pinned checkouts",
                "Ctrl+P",
            ));
            items.push(Item::new(
                Open,
                "folder",
                "Open repository…",
                "Choose a folder on disk",
                "Ctrl+O",
            ));
            let mut seen = std::collections::HashSet::new();
            if let Some(root) = self.engine.repository_root() {
                seen.insert(path_key(root));
            }
            for (paths, kind, glyph) in [
                (
                    self.workspaces.store.pins().collect::<Vec<_>>(),
                    workspace_view::Open::Pinned,
                    "pinned",
                ),
                (
                    self.engine.recents.iter().collect(),
                    workspace_view::Open::Folder,
                    "project-folder",
                ),
            ] {
                for path in paths {
                    if seen.insert(path_key(path)) {
                        let mut item = Item::new(
                            Switch(path.clone(), kind),
                            glyph,
                            workspace_view::repo_name(path),
                            display_path(path),
                            "",
                        );
                        item.keywords.push_str(" switch repository");
                        items.push(item);
                    }
                }
            }
        }
        if !self.appearance.busy {
            let (theme, symbol, label) = match current_theme() {
                ThemeChoice::Dark => (ThemeChoice::Light, "sun", "Switch to light theme"),
                ThemeChoice::Light => (ThemeChoice::Dark, "moon", "Switch to dark theme"),
            };
            items.push(Item::new(
                Run(Action::AppearanceTheme(theme)),
                symbol,
                label,
                "Appearance",
                "",
            ));
        }
        items
    }

    pub(super) fn open_commands(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_palette(false, window, cx)
    }

    pub(super) fn open_repository_commands(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.repository_switch_busy() {
            self.feedback(
                "Wait for the current operation before switching repositories.",
                cx,
            );
            return;
        }
        self.open_palette(true, window, cx)
    }

    fn open_palette(&mut self, repositories: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.commands.is_some() || self.commands_blocked() {
            return;
        }
        self.status_panel = None;
        let previous = window.focused(cx);
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(if repositories {
                "Find a repository by name or path…"
            } else {
                "Search commands and repositories…"
            })
        });
        let subscription = cx.subscribe(&input, |v, state, event, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(p) = &mut v.commands
            {
                p.matches = matching(&p.items, &state.read(cx).value());
                p.selected = 0;
                p.scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            }
        });
        let mut items = self.command_items();
        if repositories {
            items.retain(|i| {
                matches!(
                    i.command,
                    Command::Switch(..) | Command::Resume | Command::Open
                )
            });
            items.sort_by_key(|item| matches!(item.command, Command::Open));
        }
        input.update(cx, |s, cx| s.focus(window, cx));
        self.commands = Some(Palette {
            input,
            _subscription: subscription,
            previous,
            matches: (0..items.len()).collect(),
            items,
            selected: 0,
            scroll: UniformListScrollHandle::new(),
        });
        cx.notify();
    }

    fn close_commands(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = self.commands.take() {
            p.previous
                .as_ref()
                .unwrap_or(&self.select_focus)
                .focus(window);
            cx.notify();
        }
    }

    fn run_command(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(cmd) = self
            .commands
            .as_ref()
            .and_then(|p| p.items.get(index))
            .map(|i| i.command.clone())
        else {
            return;
        };
        self.close_commands(window, cx);
        if self.commands_blocked() {
            return;
        }
        self.select_focus.focus(window);
        match cmd {
            Command::Run(action) => self.action(action, window, cx),
            Command::Find => {
                self.focus_search(window, cx);
            }
            Command::Open => self.pick_directory(window, cx),
            Command::Repositories => self.open_repository_commands(window, cx),
            Command::Switch(path, kind) => self.open_repository(path, kind, window, cx),
            Command::Home => self.show_welcome(cx),
            Command::Resume => self.resume_repository(cx),
            Command::Changes => self.show_changes(window, cx),
            Command::FocusDraft => {
                self.show_changes(window, cx);
                if self.engine.app.pending.selected {
                    self.description.update(cx, |s, cx| s.focus(window, cx));
                }
            }
        }
    }

    pub(super) fn show_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.engine.landing() {
            return;
        }
        self.workspaces.welcome = false;
        self.select_focus.focus(window);
        self.action(Action::Head, window, cx);
        let pending = &self.engine.app.pending;
        if pending.known && !pending.error && !pending.exists() {
            self.feedback("Working tree clean. No pending changes.", cx);
        }
    }
}
impl Desktop {
    pub(super) fn command_key(
        &mut self,
        key: &str,
        ctrl: bool,
        held: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(p) = self.commands.as_mut() else {
            return false;
        };
        let n = p.matches.len();
        match key {
            "escape" => self.close_commands(window, cx),
            "p" if ctrl => {
                if !held {
                    self.close_commands(window, cx);
                    self.open_repository_commands(window, cx);
                }
            }
            "k" if ctrl => {
                if !held {
                    self.close_commands(window, cx);
                }
            }
            "enter" => {
                if !held && let Some(&index) = p.matches.get(p.selected) {
                    self.run_command(index, window, cx);
                }
            }
            "down" | "up" | "pageup" | "pagedown" if n > 0 => {
                p.selected = match key {
                    "down" => (p.selected + 1) % n,
                    "up" => (p.selected + n - 1) % n,
                    "pageup" => p.selected.saturating_sub(6),
                    _ => (p.selected + 6).min(n - 1),
                };
                p.scroll.scroll_to_item(p.selected, ScrollStrategy::Center);
                cx.notify();
            }
            _ => return false,
        }
        true
    }

    pub(super) fn command_overlay(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let p = self.commands.as_ref()?;
        let colors = palette();
        let n = p.matches.len();
        let height = ((f32::from(window.viewport_size().height) - 216.) / 50.)
            .floor()
            .clamp(4., 9.)
            * 50.;
        let list =
            uniform_list(
                "command-results",
                n,
                cx.processor(|v, range: std::ops::Range<usize>, _, cx| {
                    let Some(p) = &v.commands else {
                        return Vec::new();
                    };
                    range
                        .filter_map(|i| {
                            let index = *p.matches.get(i)?;
                            let item = &p.items[index];
                            let active = p.selected == i;
                            let colors = palette();
                            Some(
                                row()
                                    .id(("command", index))
                                    .h(px(50.))
                                    .w_full()
                                    .rounded_md()
                                    .gap_3()
                                    .px_3()
                                    .when(active, |r| r.bg(rgb(colors.selected)))
                                    .hover(|s| {
                                        s.bg(rgb(if active {
                                            palette().selected_hover
                                        } else {
                                            palette().hover
                                        }))
                                    })
                                    .cursor_pointer()
                                    .child(icon(item.glyph).size(px(18.)).text_color(rgb(
                                        if active { colors.accent } else { colors.muted },
                                    )))
                                    .child(
                                        column()
                                            .flex_1()
                                            .child(
                                                div()
                                                    .truncate()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .child(item.label.clone()),
                                            )
                                            .child(caption(item.detail.clone()).truncate()),
                                    )
                                    .when(!item.shortcut.is_empty(), |r| {
                                        r.child(keycap(item.shortcut))
                                    })
                                    .on_click(
                                        cx.listener(move |v, _, w, cx| v.run_command(index, w, cx)),
                                    ),
                            )
                        })
                        .collect()
                }),
            )
            .track_scroll(p.scroll.clone())
            .size_full();
        let panel = column()
            .id("commands")
            .w(px(594.))
            .max_w_full()
            .bg(rgb(colors.surface))
            .border_1()
            .border_color(rgb(colors.line))
            .rounded_xl()
            .shadow_lg()
            .occlude()
            .on_mouse_down_out(cx.listener(|v, _, w, cx| v.close_commands(w, cx)))
            .child(
                row()
                    .h(px(56.))
                    .px_4()
                    .border_b_1()
                    .border_color(rgb(colors.line))
                    .child(icon("search").size(px(20.)).text_color(rgb(colors.accent)))
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new(&p.input).appearance(false).cleanable(true)),
                    )
                    .child(
                        Button::new("dismiss-commands")
                            .xsmall()
                            .ghost()
                            .child(icon("close"))
                            .tooltip("Close  ·  Esc")
                            .on_click(cx.listener(|v, _, w, cx| v.close_commands(w, cx))),
                    ),
            )
            .child(
                div()
                    .relative()
                    .m_2()
                    .h(px((n.max(2) as f32 * 50.).min(height)))
                    .when(n > 0, |s| {
                        s.child(list).child(Scrollbar::vertical(&p.scroll))
                    })
                    .when(n == 0, |s| {
                        s.child(
                            column()
                                .size_full()
                                .items_center()
                                .justify_center()
                                .gap_1()
                                .child("No matching commands or repositories")
                                .child(caption("Try a different word or part of a folder name.")),
                        )
                    }),
            )
            .child(
                row()
                    .h(px(42.))
                    .px_4()
                    .border_t_1()
                    .border_color(rgb(colors.line))
                    .child(keycap("↑ ↓"))
                    .child(caption("Navigate"))
                    .child(keycap("Enter"))
                    .child(caption("Open"))
                    .child(keycap("Esc"))
                    .child(caption("Dismiss"))
                    .child(div().flex_1())
                    .child(caption(format!(
                        "{} / {n}",
                        if n > 0 { p.selected + 1 } else { 0 }
                    ))),
            );
        Some(
            column()
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x090a1077))
                .items_center()
                .pt(px(
                    (f32::from(window.viewport_size().height) * 0.13).min(130.)
                ))
                .child(panel)
                .into_any_element(),
        )
    }
}
fn keycap(text: &'static str) -> Div {
    caption(text)
        .px(px(6.))
        .py(px(1.))
        .bg(rgb(palette().panel))
        .border_1()
        .border_color(rgb(palette().line))
        .rounded(px(5.))
        .whitespace_nowrap()
}

// Opt-in native checks exercise GPUI's dispatch tree and wait for real frames.
// The fixture owns the working tree. No command here executes a Git write.
impl Desktop {
    pub(super) fn command_scenario(&self, window: &mut Window, cx: &Context<Self>) {
        if !matches!(
            self.scenario.as_deref(),
            Some("commands" | "switcher" | "pull-help")
        ) || !(1..100).contains(&self.command_phase)
        {
            return;
        }
        let phase = self.command_phase;
        let weak = cx.entity().downgrade();
        window.on_next_frame(move |window, cx| {
            let _ = weak.update(cx, |v, cx| {
                if v.command_phase != phase {
                    return;
                }
                cx.notify();
                let key = match phase {
                    1 => {
                        if !v.engine.app.pending.known || !v.engine.app.history.complete {
                            return;
                        }
                        v.select_focus.focus(window);
                        "ctrl-4"
                    }
                    2 => {
                        assert!(v.engine.app.pending.selected);
                        assert!(v.engine.app.active_changes().unwrap().files.len() >= 2);
                        "enter"
                    }
                    3 => {
                        let Mode::Diff(d) = &v.engine.app.mode else {
                            panic!("Enter did not open diff")
                        };
                        if d.diff.is_none() {
                            return;
                        }
                        v.action(Action::CheckAll(false), window, cx);
                        "f7"
                    }
                    4 => {
                        let Mode::Diff(d) = &v.engine.app.mode else {
                            panic!("Missing working tree diff")
                        };
                        if d.diff.is_none() {
                            return;
                        }
                        assert_eq!(d.current, Some(1));
                        let content = v.diff_horizontal.bounds.get();
                        assert!((content.left() - px(v.sidebar_width())).abs() <= px(1.));
                        assert!(
                            (content.size.width
                                - px(v.diff_available_width(window) - v.diff_sidebar))
                            .abs()
                                <= px(1.)
                        );
                        "escape"
                    }
                    5 => {
                        assert!(v.current_tab() == Tab::Graph);
                        assert_eq!(v.engine.app.active_changes().unwrap().checked_count(), 0);
                        "down"
                    }
                    6 => {
                        assert!(!v.engine.app.pending.selected);
                        "ctrl-k"
                    }
                    7 => {
                        let p = v.commands.as_ref().unwrap();
                        assert!(p.input.read(cx).focus_handle(cx).is_focused(window));
                        assert!(p.scroll.0.borrow().base_handle.bounds().size.width > px(300.));
                        p.input
                            .update(cx, |s, cx| s.set_value("branches", window, cx));
                        v.command_phase += 1;
                        return;
                    }
                    8 => {
                        let p = v.commands.as_ref().unwrap();
                        assert_eq!(p.items[p.matches[p.selected]].label, "Branches");
                        "enter"
                    }
                    9 => {
                        assert!(v.current_tab() == Tab::Branches && v.commands.is_none());
                        // Installing activity reorders the list while preserving the
                        // selected branch. Check row numbers only after that sort.
                        let browser = &v.engine.app.branches;
                        if browser.loading
                            || browser.activity_cache.is_empty()
                            || browser.visible.len() < 2
                        {
                            return;
                        }
                        "home"
                    }
                    10 => {
                        assert_eq!(v.engine.app.branches.selected, 0);
                        "down"
                    }
                    11 => {
                        assert_eq!(v.engine.app.branches.selected, 1);
                        "ctrl-1"
                    }
                    12 => {
                        assert!(v.current_tab() == Tab::Graph);
                        "ctrl-p"
                    }
                    13 => {
                        let p = v.commands.as_ref().unwrap();
                        assert!(
                            p.items
                                .iter()
                                .all(|i| matches!(i.command, Command::Open | Command::Switch(..)))
                        );
                        if v.scenario.as_deref() == Some("switcher") {
                            assert!(p.items.iter().any(|i| i.label == "waypoint"));
                            v.command_phase = 100;
                            return;
                        }
                        "escape"
                    }
                    14 => {
                        assert!(v.commands.is_none() && v.select_focus.is_focused(window));
                        "ctrl-k"
                    }
                    15 => "down",
                    16 => {
                        let p = v.commands.as_ref().unwrap();
                        assert_eq!(p.selected, 1);
                        assert!(p.input.read(cx).focus_handle(cx).is_focused(window));
                        assert!(p.scroll.0.borrow().base_handle.bounds().size.height > px(200.));
                        if v.scenario.as_deref() != Some("pull-help") {
                            v.command_phase = 100;
                            return;
                        }
                        "escape"
                    }
                    17 => {
                        assert!(v.engine.app.pending.exists());
                        v.operation_action(operations::Action::Pull, window, cx);
                        assert!(v.operations.pull_blocked);
                        v.command_phase += 1;
                        return;
                    }
                    18 => {
                        assert!(v.operations.modal_open() && !v.engine.operation_busy);
                        v.command_phase = 100;
                        return;
                    }
                    _ => unreachable!(),
                };
                v.command_phase += 1;
                window.defer(cx, move |window, cx| {
                    assert!(
                        window.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx),
                        "Unhandled shortcut {key}"
                    );
                });
            });
        });
    }
}
