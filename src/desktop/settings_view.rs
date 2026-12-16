//! Settings share one content grid, compact groups, and a persistent save bar.
use super::*;

fn card() -> Div {
    column()
        .w_full()
        .flex_shrink_0()
        .rounded(px(10.))
        .border_1()
        .border_color(rgb(palette().inspector_line))
        .bg(rgb(palette().surface))
        .overflow_hidden()
}

pub(super) fn group(symbol: &'static str, title: &'static str, body: Div) -> Div {
    card()
        .child(
            row()
                .w_full()
                .h(px(36.))
                .flex_shrink_0()
                .px_4()
                .child(icon(symbol).text_color(rgb(palette().accent)))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title)),
        )
        .child(divider())
        .child(body)
}

fn preference(symbol: &'static str, body: Div) -> Div {
    row()
        .items_start()
        .w_full()
        .gap_3()
        .px_4()
        .py_2()
        .child(
            div()
                .pt_2()
                .flex_shrink_0()
                .child(icon(symbol).size(px(18.)).text_color(rgb(palette().muted))),
        )
        .child(body.flex_1())
}

/// One visual language for mutually exclusive Settings choices.
pub(super) fn segments() -> Div {
    row()
        .w(px(324.))
        .max_w_full()
        .gap(px(3.))
        .p(px(3.))
        .rounded(px(8.))
        .border_1()
        .border_color(rgb(palette().line))
        .bg(rgb(palette().panel))
}

pub(super) fn segment(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    disabled: bool,
) -> Button {
    Button::new(id)
        .label(label)
        .ghost()
        .selected(selected)
        .flex_1()
        .min_w_0()
        .h(px(30.))
        .disabled(disabled)
}

pub(super) fn field(
    id: &'static str,
    label: &'static str,
    help: &'static str,
    control: impl IntoElement,
) -> Div {
    row()
        .w_full()
        .items_start()
        .gap_4()
        .py_2()
        .child(
            div()
                .id(id)
                .w(px(132.))
                .flex_shrink_0()
                .pt_1()
                .child(
                    row()
                        .gap_1()
                        .child(label)
                        .child(icon("info").size(px(13.)).text_color(rgb(palette().muted))),
                )
                .tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(help).build(w, cx)),
        )
        .child(div().flex_1().min_w_0().child(control))
}

pub(super) fn divider() -> Div {
    div()
        .w_full()
        .h(px(1.))
        .flex_shrink_0()
        .bg(rgb(palette().inspector_line))
}

fn content_width() -> Div {
    column().w_full().max_w(px(880.)).flex_shrink_0()
}

impl Desktop {
    fn settings_header(&self, cx: &Context<Self>) -> Div {
        let settings = &self.engine.app.settings;
        let page = settings.page;
        let tabs = row()
            .id("settings-tabs")
            .overflow_x_scroll()
            .gap_1()
            .children(
                [
                    (
                        crate::settings::GENERAL_PAGE,
                        "settings",
                        "General",
                        "Preferences for all repositories",
                    ),
                    (
                        0,
                        "folder",
                        "Project",
                        "Settings for the current repository",
                    ),
                    (
                        1,
                        "gitlab",
                        "GitLab",
                        "GitLab credentials shared by all repositories",
                    ),
                    (
                        2,
                        "github",
                        "GitHub",
                        "GitHub credentials shared by all repositories",
                    ),
                    (
                        ai::SETTINGS_PAGE,
                        "sparkles",
                        "AI",
                        "AI preferences shared by all repositories",
                    ),
                ]
                .into_iter()
                .map(|(target, symbol, label, help)| {
                    let active = page == target;
                    row()
                        .id(("settings-tab", target))
                        .flex_shrink_0()
                        .h(px(34.))
                        .px_3()
                        .gap_2()
                        .rounded(px(7.))
                        .text_size(px(13.))
                        .text_color(rgb(if active {
                            palette().accent
                        } else {
                            palette().text
                        }))
                        .when(active, |s| {
                            s.bg(rgb(palette().selected))
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .child(icon(symbol).text_color(rgb(if active {
                            palette().accent
                        } else {
                            palette().muted
                        })))
                        .child(label)
                        .tooltip(move |w, cx| {
                            gpui_component::tooltip::Tooltip::new(help).build(w, cx)
                        })
                        .when(!active && !settings.busy, |s| {
                            s.cursor_pointer()
                                .hover(|s| s.bg(rgb(palette().hover)))
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    v.action(Action::SettingsTab(target), w, cx)
                                }))
                        })
                }),
            );
        content_width()
            .relative()
            .children(self.general_settings_probe(2))
            .child(
                row()
                    .w_full()
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(22.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Settings"),
                    )
                    .child(tabs),
            )
    }

    pub(super) fn settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let settings = &self.engine.app.settings;
        let page = settings.page;
        let mut form = content_width().gap_4();
        if page == ai::SETTINGS_PAGE {
            form = form.child(self.ai_settings(cx));
        } else if page == crate::settings::GENERAL_PAGE {
            form = form
                .gap_3()
                .child(
                    card().child(
                        row()
                            .relative()
                            .w_full()
                            .px_4()
                            .py_2()
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .w(px(3.))
                                    .h(px(44.))
                                    .rounded_full()
                                    .bg(rgb(palette().accent)),
                            )
                            .child(self.appearance_controls(cx)),
                    ),
                )
                .child(
                    card()
                        .child(preference(
                            "image",
                            self.image_cache_controls(cx)
                                .relative()
                                .children(self.general_settings_probe(1)),
                        ))
                        .child(divider())
                        .child(preference(
                            "tool",
                            self.tools_controls(cx)
                                .relative()
                                .children(self.todo_probe(3)),
                        )),
                )
                .child(group(
                    "info",
                    "About Git Rustle",
                    settings_body()
                        .px_4()
                        .py_2()
                        .child(
                            self.update_controls(cx)
                                .relative()
                                .children(self.general_settings_probe(0)),
                        )
                        .child(divider())
                        .child(
                            row()
                                .relative()
                                .justify_end()
                                .gap_3()
                                .children(self.ui_feature_probe(3))
                                .child(
                                    Button::new("project-website")
                                        .small()
                                        .ghost()
                                        .icon(
                                            gpui_component::Icon::default()
                                                .path("rustle/external-link"),
                                        )
                                        .tooltip("Open the Git Rustle website")
                                        .label("Website")
                                        .on_click(|_, _, cx| {
                                            cx.open_url("https://pascaloon.github.io/git-rustle/")
                                        }),
                                )
                                .child(
                                    Button::new("project-releases")
                                        .small()
                                        .ghost()
                                        .icon(
                                            gpui_component::Icon::default().path("rustle/history"),
                                        )
                                        .tooltip("Open release notes in your browser")
                                        .label("Release notes")
                                        .on_click(|_, _, cx| {
                                            cx.open_url(
                                                "https://github.com/pascaloon/git-rustle/releases",
                                            )
                                        }),
                                ),
                        ),
                ));
        } else if page == 0 {
            let repository = self.engine.repository_path();
            let no_remote = if settings.busy {
                "Loading…"
            } else {
                "No remotes yet. Add one with git remote add, then reopen Settings."
            };
            let mut connection = settings_body()
                .px_4()
                .py_2()
                .gap_0()
                .child(
                    field(
                        "repository-path-help",
                        "Location",
                        "This repository's working directory.",
                        div()
                            .id("settings-repository-path")
                            .pt_1()
                            .text_ellipsis()
                            .child(
                                row()
                                    .gap_2()
                                    .child(icon("folder").text_color(rgb(palette().warning)))
                                    .child(div().text_ellipsis().child(repository.clone())),
                            )
                            .tooltip(move |w, cx| {
                                gpui_component::tooltip::Tooltip::new(repository.clone())
                                    .build(w, cx)
                            }),
                    )
                    .py_1(),
                )
                .child(divider())
                .child(
                    field(
                        "remote-help",
                        "Remote",
                        "Choose the remote whose provider settings you want to edit.",
                        row()
                            .flex_wrap()
                            .pt(px(2.))
                            .when(settings.projects.is_empty(), |r| {
                                r.child(caption(no_remote))
                            })
                            .children(settings.projects.iter().enumerate().map(|(i, d)| {
                                Button::new(("remote", i))
                                    .small()
                                    .child(
                                        div().max_w(px(220.)).text_ellipsis().child(d.name.clone()),
                                    )
                                    .selected(settings.project_selected == i)
                                    .disabled(settings.busy)
                                    .tooltip(d.url.clone())
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        v.action(Action::SettingsRemote(i), w, cx)
                                    }))
                            })),
                    )
                    .py_1(),
                );
            if let Some(d) = settings.projects.get(settings.project_selected) {
                let url = d.url.clone();
                connection = connection
                    .child(
                        field(
                            "remote-url-help",
                            "URL",
                            "Git transport URL configured for this remote.",
                            div()
                                .id("settings-remote-url")
                                .pt_1()
                                .text_ellipsis()
                                .child(
                                    row()
                                        .gap_2()
                                        .child(icon("cloud").text_color(rgb(palette().remote_text)))
                                        .child(div().text_ellipsis().child(url.clone())),
                                )
                                .tooltip(move |w, cx| {
                                    gpui_component::tooltip::Tooltip::new(url.clone()).build(w, cx)
                                }),
                        )
                        .py_1(),
                    )
                    .child(
                        field(
                            "project-provider-help",
                            "Provider",
                            "Auto detects the hosting service from this remote.",
                            segments().children(
                                [
                                    ("Auto", None),
                                    ("GitLab", Some("gitlab")),
                                    ("GitHub", Some("github")),
                                ]
                                .into_iter()
                                .enumerate()
                                .map(|(i, (label, provider))| {
                                    segment(
                                        ("project-provider", i),
                                        label,
                                        d.provider.as_deref() == provider,
                                        settings.busy,
                                    )
                                    .on_click(cx.listener(
                                        move |v, _, w, cx| {
                                            v.action(Action::SettingsProvider(provider), w, cx)
                                        },
                                    ))
                                }),
                            ),
                        )
                        .py_1(),
                    )
                    .child(
                        field(
                            "project-path-help",
                            "Project path",
                            "Use group/project for GitLab or owner/repository for GitHub.",
                            themed_input(&self.project).disabled(settings.busy),
                        )
                        .py_1(),
                    );
            }
            form = form
                .gap_3()
                .child(group("folder", "Repository", connection))
                .child(group(
                    "branch",
                    "Reference storage",
                    settings_body().px_4().py_2().child(
                        div()
                            .relative()
                            .child(self.ref_storage_controls(cx))
                            .children(self.todo_probe(4)),
                    ),
                ));
        } else if let Some(index) = settings.provider_index() {
            let draft = &settings.providers[index];
            let (symbol, service) = if page == 1 {
                ("gitlab", "GitLab connection")
            } else {
                ("github", "GitHub connection")
            };
            let token_status = if draft.forget {
                "Token will be removed when you save."
            } else if draft.has_token {
                "Token saved in Windows Credential Manager."
            } else {
                "No saved token. Git credentials and environment tokens are also supported."
            };
            let token = column()
                .gap_2()
                .child(themed_input(&self.token).disabled(settings.busy))
                .child(
                    row()
                        .flex_wrap()
                        .child(caption(token_status).flex_1())
                        .when(draft.has_token, |r| {
                            r.child(self.button(
                                "forget",
                                if draft.forget {
                                    "Keep saved token"
                                } else {
                                    "Remove saved token"
                                },
                                Action::ForgetToken,
                                cx,
                            ))
                        }),
                );
            form = form
                .child(group(symbol, service, settings_body().px_4()
                    .child(field(
                        "provider-api-help", "API URL",
                        "Use your organization's endpoint for a self-hosted service.",
                        themed_input(&self.api).disabled(settings.busy),
                    ))))
                .child(group("shield-check", "Authentication", settings_body().px_4()
                    .child(field(
                        "token-help", "Access token",
                        "Tokens are stored in Windows Credential Manager. Leave a saved token masked to keep it.",
                        token,
                    ))));
        }

        let footer = if page == ai::SETTINGS_PAGE {
            self.ai_settings_footer(cx)
        } else {
            row()
                .w_full()
                .gap_4()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .text_color(rgb(if settings.error {
                            palette().removed
                        } else {
                            palette().muted
                        }))
                        .child(if settings.status.is_empty() {
                            if page == 0 {
                                "Applies to this repository"
                            } else {
                                "Applies to all repositories"
                            }
                            .to_owned()
                        } else {
                            settings.status.clone()
                        }),
                )
                .child(self.button(
                    "save",
                    if settings.saving {
                        "Saving…"
                    } else {
                        "Save changes"
                    },
                    Action::SaveSettings,
                    cx,
                ))
        };
        column()
            .w_full()
            .flex_1()
            .min_h_0()
            .child(
                column()
                    .w_full()
                    .items_center()
                    .px_4()
                    .py_4()
                    .flex_shrink_0()
                    .child(self.settings_header(cx)),
            )
            .child(
                column()
                    .id(("settings-page", page))
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .items_center()
                    .px_4()
                    .pb_4()
                    .when_some(self.todo_settings_scroll(), |s, scroll| {
                        s.track_scroll(&scroll)
                    })
                    .child(form.relative().children(self.general_settings_probe(3))),
            )
            .when(page != crate::settings::GENERAL_PAGE, |s| {
                s.child(
                    column()
                        .w_full()
                        .items_center()
                        .px_4()
                        .py_3()
                        .flex_shrink_0()
                        .border_t_1()
                        .border_color(rgb(palette().inspector_line))
                        .child(content_width().child(footer)),
                )
            })
            .into_any_element()
    }
}
