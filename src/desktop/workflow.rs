//! Route accelerators only while the corresponding surface owns focus.
use super::*;

impl Desktop {
    pub(super) fn workflow_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = event.keystroke.key.as_str();
        let m = event.keystroke.modifiers;
        let ctrl = m.control && !m.alt && !m.shift && !m.platform;
        let plain = !m.control && !m.alt && !m.shift && !m.platform;
        let home = self.engine.landing() || self.workspaces.welcome;
        if self.commands.is_some() {
            if self.command_key(key, ctrl, event.is_held, window, cx) {
                window.prevent_default();
                cx.stop_propagation();
            }
            return true;
        }
        if self.workspace_group_open() {
            return true;
        }
        if key == "escape" && !self.base_diff.choices.is_empty() {
            self.base_diff.choices.clear();
            self.select_focus.focus(window);
            cx.notify();
        } else if key == "escape" && !home && self.stash_cancel_prompt(window, cx) {
            // The stash prompt consumes Escape before page navigation.
        } else if self.commands_blocked() {
            return false;
        } else if ctrl && key == "k" {
            if !event.is_held {
                self.open_commands(window, cx);
            }
        } else if ctrl && key == "p" {
            if !event.is_held {
                self.open_repository_commands(window, cx);
            }
        } else if ctrl && key == "o" {
            if !event.is_held {
                self.pick_directory(window, cx);
            }
        } else if home {
            if plain
                && key == "escape"
                && self.workspaces.welcome
                && !self.engine.landing()
                && !event.is_held
            {
                self.resume_repository(cx);
                self.select_focus.focus(window);
            } else {
                return false;
            }
        } else if ctrl
            && matches!(key, "1" | "2" | "3" | "4" | ",")
            && !self.engine.app.settings.saving
        {
            self.status_panel = None;
            self.select_focus.focus(window);
            if key == "4" {
                self.show_changes(window, cx);
            } else {
                let tab = match key {
                    "1" => Tab::Graph,
                    "2" => Tab::Branches,
                    "3" => Tab::Stashes,
                    _ => Tab::Settings,
                };
                self.action(Action::Tab(tab), window, cx);
            }
        } else if self.status_panel.is_some() {
            return false;
        } else if self.list_workflow_key(event, window, cx) {
            // Keep navigation in the active branch or stash list.
        } else if self.current_tab() == Tab::Diff
            && key == "f7"
            && !m.control
            && !m.alt
            && !self.diff_search_active()
        {
            self.review_file(!m.shift, cx);
        } else if self.current_tab() == Tab::Diff
            && key == "f3"
            && !m.control
            && !m.alt
            && self.diff_search_active()
        {
            self.navigate_diff_search(!m.shift, cx);
        } else if self.current_tab() == Tab::Graph {
            let search = self.search.read(cx).focus_handle(cx).is_focused(window);
            let graph = self.select_focus.is_focused(window);
            if ctrl
                && key == "enter"
                && self.engine.app.pending.selected
                && (self
                    .description
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(window)
                    || self.new_branch.read(cx).focus_handle(cx).is_focused(window))
            {
                if !event.is_held {
                    self.commit_checked(window, cx);
                }
            } else if plain
                && search
                && key == "escape"
                && !search_has_terms(&self.search.read(cx).value())
            {
                self.select_focus.focus(window);
            } else if plain && (graph || search) && self.engine.app.graph_len() > 0 {
                let app = &self.engine.app;
                if key == "enter" {
                    if !event.is_held {
                        self.select_focus.focus(window);
                        if app.pending.selected
                            || matches!(self.selected_commits.ids(app.selected_id()).len(), 1 | 2)
                        {
                            self.action(Action::Diff, window, cx);
                        } else {
                            self.notice = "Select one commit to inspect or two to compare.".into();
                            cx.notify();
                        }
                    }
                } else {
                    let selected = app.graph_selected();
                    let page = (f32::from(
                        self.graph_scroll
                            .0
                            .borrow()
                            .base_handle
                            .bounds()
                            .size
                            .height,
                    ) / commit_row::HEIGHT) as usize;
                    let next = match key {
                        "up" => selected.saturating_sub(1),
                        "down" => selected + 1,
                        "pageup" => selected.saturating_sub(page.max(1)),
                        "pagedown" => selected + page.max(1),
                        "home" if graph => 0,
                        "end" if graph => app.graph_len() - 1,
                        _ => return false,
                    }
                    .min(app.graph_len() - 1);
                    if next != selected {
                        self.action(Action::Select(next, false), window, cx);
                    }
                    self.graph_scroll.scroll_to_item(
                        next,
                        if next < selected {
                            ScrollStrategy::Top
                        } else {
                            ScrollStrategy::Bottom
                        },
                    );
                    cx.notify();
                }
            } else {
                return false;
            }
        } else {
            return false;
        }
        window.prevent_default();
        cx.stop_propagation();
        true
    }
}
