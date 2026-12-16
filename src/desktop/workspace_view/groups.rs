use super::*;
use crate::workspaces::Group;

pub(super) enum Dialog {
    Name(Option<u64>, Entity<InputState>),
    Move(PathBuf),
    Remove(u64),
}

impl Desktop {
    pub(in crate::desktop) fn workspace_group_open(&self) -> bool {
        self.workspaces.group_dialog.is_some()
    }

    pub(super) fn edit_group(
        &mut self,
        id: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.workspaces.saving || !self.workspaces.loaded {
            return;
        }
        let name = id
            .and_then(|id| self.group(id))
            .map(|group| group.name.clone());
        if id.is_some() && name.is_none() {
            return;
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Group name"));
        input.update(cx, |input, cx| {
            if let Some(name) = name {
                input.set_value(name, window, cx);
            }
            input.focus(window, cx);
        });
        self.notice.clear();
        self.workspaces.group_dialog = Some(Dialog::Name(id, input));
        cx.notify();
    }

    pub(super) fn save_group_name(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Name(id, input)) = &self.workspaces.group_dialog else {
            return;
        };
        let name = input.read(cx).value().to_string();
        self.change_workspace(
            match id {
                Some(id) => Change::RenameGroup(*id, name),
                None => Change::CreateGroup(name),
            },
            cx,
        );
    }

    pub(super) fn move_pin_to_group(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.workspaces.saving || !self.pinned(&path) {
            return;
        }
        self.notice.clear();
        self.select_focus.focus(window);
        self.workspaces.group_dialog = Some(Dialog::Move(path));
        cx.notify();
    }

    pub(super) fn choose_repository_group(&mut self, id: Option<u64>, cx: &mut Context<Self>) {
        if let Some(Dialog::Move(path)) = &self.workspaces.group_dialog {
            self.change_workspace(Change::Move(path.clone(), id), cx);
        }
    }

    pub(super) fn group(&self, id: u64) -> Option<&Group> {
        self.workspaces
            .store
            .groups
            .iter()
            .find(|group| group.id == id)
    }

    fn close_group_dialog(&mut self, cx: &mut Context<Self>) {
        if !self.workspaces.saving {
            self.workspaces.group_dialog = None;
            self.notice.clear();
            cx.notify();
        }
    }

    pub(in crate::desktop) fn workspace_group_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(dialog) = &self.workspaces.group_dialog else {
            return false;
        };
        match event.keystroke.key.as_str() {
            "escape" => self.close_group_dialog(cx),
            "enter" if matches!(dialog, Dialog::Name(_, input) if input.read(cx).focus_handle(cx).is_focused(window)) =>
            {
                self.save_group_name(cx);
            }
            _ => return false,
        }
        cx.stop_propagation();
        window.prevent_default();
        true
    }

    pub(in crate::desktop) fn workspace_group_dialog(&self, cx: &Context<Self>) -> Option<Div> {
        let dialog = self.workspaces.group_dialog.as_ref()?;
        let saving = self.workspaces.saving;
        let cancel = Button::new("cancel-workspace-group")
            .label("Cancel")
            .disabled(saving)
            .on_click(cx.listener(|v, _, _, cx| v.close_group_dialog(cx)));
        let body = match dialog {
            Dialog::Name(id, input) => {
                let title = if id.is_some() {
                    "Edit group"
                } else {
                    "New group"
                };
                dialog_body(title)
                    .child(themed_input(input).disabled(saving))
                    .child(
                        dialog_actions()
                            .when_some(*id, |row, id| {
                                row.child(
                                    Button::new("remove-workspace-group")
                                        .label("Remove group…")
                                        .disabled(saving)
                                        .on_click(cx.listener(move |v, _, _, cx| {
                                            v.confirm_remove_group(id, cx)
                                        })),
                                )
                            })
                            .child(cancel)
                            .child(
                                Button::new("save-workspace-group")
                                    .primary()
                                    .label(if id.is_some() { "Save" } else { "Create group" })
                                    .disabled(saving)
                                    .on_click(cx.listener(|v, _, _, cx| v.save_group_name(cx))),
                            ),
                    )
            }
            Dialog::Move(path) => {
                let full_path = display_path(path);
                let label = match full_path.char_indices().rev().nth(60) {
                    Some((start, _)) => format!("…{}", &full_path[start..]),
                    None => full_path.clone(),
                };
                let current = self.workspaces.store.group_of(path);
                let options = std::iter::once((None, "Ungrouped".to_owned())).chain(
                    self.workspaces
                        .store
                        .groups
                        .iter()
                        .map(|group| (Some(group.id), group.name.clone())),
                );
                dialog_body("Move to group")
                    .child(
                        column()
                            .child(div().truncate().child(repo_name(path)))
                            .child(
                                caption(label)
                                    .truncate()
                                    .id("workspace-group-checkout")
                                    .tooltip(move |window, cx| {
                                        gpui_component::tooltip::Tooltip::new(full_path.clone())
                                            .build(window, cx)
                                    }),
                            ),
                    )
                    .child(
                        column()
                            .id("workspace-group-destinations")
                            .max_h(px(240.))
                            .overflow_y_scroll()
                            .children(options.enumerate().map(|(index, (id, label))| {
                                Button::new(("workspace-group-destination", index))
                                    .ghost()
                                    .justify_start()
                                    .child(div().truncate().max_w(px(400.)).child(label))
                                    .selected(id == current)
                                    .disabled(saving || id == current)
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        v.choose_repository_group(id, cx)
                                    }))
                            })),
                    )
                    .child(dialog_actions().child(cancel))
            }
            Dialog::Remove(id) => {
                let name = &self.group(*id)?.name;
                let id = *id;
                dialog_body("Remove group")
                    .child(format!("Pins in {name} will move to Ungrouped."))
                    .child(
                        dialog_actions().child(cancel).child(
                            Button::new("confirm-remove-workspace-group")
                                .primary()
                                .label("Remove group")
                                .disabled(saving)
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    v.remove_repository_group(id, cx)
                                })),
                        ),
                    )
            }
        };
        Some(dialog_overlay(
            body.relative()
                .children(self.workspace_probe(scenario::Part::GroupDialog, false))
                .when(!self.notice.is_empty(), |body| {
                    body.child(caption(self.notice.clone()).text_color(rgb(palette().danger)))
                }),
        ))
    }

    pub(super) fn confirm_remove_group(&mut self, id: u64, cx: &mut Context<Self>) {
        self.notice.clear();
        self.workspaces.group_dialog = Some(Dialog::Remove(id));
        cx.notify();
    }

    pub(super) fn remove_repository_group(&mut self, id: u64, cx: &mut Context<Self>) {
        self.change_workspace(Change::RemoveGroup(id), cx);
    }

    pub(super) fn group_heading(
        &self,
        group: Option<&Group>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        if !self.workspaces.expanded && !self.workspaces.docked {
            return div()
                .h(px(28.))
                .flex_shrink_0()
                .px_2()
                .flex()
                .items_center()
                .child(div().w_full().h(px(1.)).bg(rgb(palette().inspector_line)));
        }
        row()
            .relative()
            .h(px(28.))
            .flex_shrink_0()
            .px_2()
            .gap_1()
            .child(
                caption(
                    group
                        .map_or("Ungrouped", |group| group.name.as_str())
                        .to_owned(),
                )
                .flex_1()
                .font_weight(FontWeight::SEMIBOLD)
                .truncate(),
            )
            .when_some(group, |heading, group| {
                let id = group.id;
                heading
                    .children(self.workspace_probe(scenario::Part::Group(id), false))
                    .child(
                        self.sidebar_icon(
                            SidebarControl::Edit(id),
                            "more",
                            "Edit group",
                            !self.workspaces.saving,
                            window,
                            cx,
                        )
                        .on_click(
                            cx.listener(move |v, _, window, cx| v.edit_group(Some(id), window, cx)),
                        ),
                    )
            })
    }
}
