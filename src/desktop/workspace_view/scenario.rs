use super::*;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub(super) enum Part {
    Recents,
    Resume,
    Changes,
    Content,
    Sidebar,
    Repositories,
    OpenFolder,
    Pin(usize),
    Subject,
    RepositoryTitle,
    HeaderPin,
    SidebarFocus(SidebarControl),
    Group(u64),
    GroupDialog,
}

type Paints = Rc<RefCell<HashMap<Part, (Bounds<Pixels>, bool)>>>;

#[derive(Default)]
pub(super) struct State {
    paints: Paints,
    phase: u8,
    requested: Option<Instant>,
    content: Option<Bounds<Pixels>>,
    title: Option<Bounds<Pixels>>,
    group_pin_top: Option<Pixels>,
    release_history_worker: Option<std::sync::mpsc::Sender<()>>,
}

impl Desktop {
    pub(in crate::desktop) fn workspace_scenario(&self) -> bool {
        matches!(
            self.scenario.as_deref(),
            Some(
                "workspace-landing"
                    | "workspace-resume"
                    | "workspace-switch"
                    | "workspace-switch-busy"
                    | "workspace-manage"
                    | "workspace-expanded"
                    | "workspace-header-pin"
                    | "workspace-header-unpinned"
                    | "workspace-focus"
                    | "workspace-groups"
                    | "workspace-grouped"
                    | "workspace-group-picker"
            )
        )
    }

    pub(super) fn workspace_probe(&self, part: Part, selected: bool) -> Option<AnyElement> {
        if !self.workspace_scenario() || self.scenario_presented {
            return None;
        }
        let paints = self.workspaces.scenario.paints.clone();
        Some(
            canvas(
                move |bounds, _, _| bounds,
                move |bounds, _, _, _| {
                    paints.borrow_mut().insert(part, (bounds, selected));
                },
            )
            .absolute()
            .inset_0()
            .into_any_element(),
        )
    }

    pub(in crate::desktop) fn workspace_scenario_schedule(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.workspace_scenario() || self.scenario_presented {
            return;
        }
        self.workspaces.scenario.paints.borrow_mut().clear();
        let weak = cx.entity().downgrade();
        window.on_next_frame(move |window, cx| {
            let _ = weak.update(cx, |v, cx| {
                v.workspace_scenario_tick(window, cx);
                if !v.scenario_presented {
                    cx.notify();
                }
            });
        });
    }

    fn workspace_scenario_tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.workspaces.loaded
            || self.workspaces.saving
            || self.workspaces.opening
            || self.repository_switch_busy()
        {
            return;
        }
        let mode = self.scenario.as_deref().unwrap();
        let phase = self.workspaces.scenario.phase;
        let paints = self.workspaces.scenario.paints.borrow();
        let (Some(&(rail, expanded)), Some(&(content, _)), Some(&(repos, home)), Some(&(open, _))) = (
            paints.get(&Part::Sidebar),
            paints.get(&Part::Content),
            paints.get(&Part::Repositories),
            paints.get(&Part::OpenFolder),
        ) else {
            return;
        };
        if expanded != self.workspaces.expanded {
            return;
        }
        assert!(
            repos.top() >= rail.bottom() - px(130.)
                && repos.bottom() <= open.top()
                && open.bottom() <= rail.bottom()
                && repos.size.height >= px(30.),
            "Repositories should be in the sidebar footer above Open repository"
        );
        assert!(
            (f32::from(rail.size.width)
                - if expanded && !self.workspaces.docked {
                    EXPANDED_WIDTH
                } else {
                    self.sidebar_width()
                })
            .abs()
                <= 1.
        );
        assert!((f32::from(content.left()) - self.sidebar_width()).abs() <= 1.);
        assert!(
            rail.left() == px(0.)
                && rail.bottom() <= window.viewport_size().height - px(status::HEIGHT) + px(1.)
        );
        assert!(if expanded && !self.workspaces.docked {
            rail.right() > content.left() + px(150.)
        } else {
            (f32::from(rail.right() - content.left())).abs() <= 1.
        });
        if let Some(previous) = self.workspaces.scenario.content {
            assert_eq!(previous, content, "hover must preserve content layout");
        }
        let pins: Vec<_> = self.workspaces.store.pins().cloned().collect();
        let recent_bounds = paints.get(&Part::Recents).map(|(bounds, _)| *bounds);
        let resume_bounds = paints.get(&Part::Resume).map(|(bounds, _)| *bounds);
        let changes = paints.get(&Part::Changes).copied();
        let settled = self.engine.has_presented()
            && !self.engine.app.history.is_empty()
            && !self.engine.app.is_walking()
            && self.engine.app.pending.known;
        let selected = |index: usize| {
            let Some(pin) = pins.get(index) else {
                return false;
            };
            let Some((bounds, true)) = paints.get(&Part::Pin(index)) else {
                return false;
            };
            assert!(
                bounds.left() >= rail.left()
                    && bounds.right() <= rail.right()
                    && bounds.bottom() < rail.bottom()
            );
            !home
                && settled
                && self
                    .engine
                    .repository_root()
                    .is_some_and(|root| same(root, pin))
                && paints
                    .get(&Part::Subject)
                    .is_some_and(|(bounds, _)| bounds.size.width >= px(95.))
        };
        let first_selected = selected(0);
        let second_selected = selected(1);
        let grouped_selected = mode == "workspace-groups" && selected(2);
        let group_bounds: Vec<_> = self
            .workspaces
            .store
            .groups
            .iter()
            .filter_map(|group| {
                paints
                    .get(&Part::Group(group.id))
                    .map(|(bounds, _)| *bounds)
            })
            .collect();
        let grouped_pin_bounds = paints.get(&Part::Pin(2)).map(|(bounds, _)| *bounds);
        let second_pin_top = paints.get(&Part::Pin(1)).map(|(bounds, _)| bounds.top());
        let group_dialog = paints.get(&Part::GroupDialog).map(|(bounds, _)| *bounds);
        let title = paints
            .get(&Part::RepositoryTitle)
            .map(|(bounds, _)| *bounds);
        let header_pin = paints.get(&Part::HeaderPin).copied();
        let focused = |control| {
            paints
                .get(&Part::SidebarFocus(control))
                .map(|(bounds, _)| *bounds)
        };
        let (home_focus, pin_focus, unpin_focus) = (
            focused(SidebarControl::Repositories),
            focused(SidebarControl::Open(1)),
            focused(SidebarControl::Unpin(1)),
        );
        drop(paints);
        match phase {
            0 if self.engine.autoquit_ready(Duration::ZERO) && home && !expanded => {
                let marker = workspaces::file().unwrap().with_extension("fixture");
                assert_eq!(
                    std::fs::read_to_string(marker).unwrap(),
                    "disposable workspace fixture"
                );
                let bounds = recent_bounds.expect("recent repositories paint");
                assert!(bounds.size.width >= px(300.) && bounds.size.height >= px(170.));
                assert!(bounds.left() > content.left() && bounds.right() <= content.right());
                assert_eq!(pins.len(), 3);
                if mode == "workspace-landing" {
                    self.workspace_scenario_finished();
                } else {
                    self.workspaces.scenario.requested = Some(Instant::now());
                    self.workspaces.scenario.phase = 1;
                    self.open_repository(pins[0].clone(), Open::Pinned, window, cx);
                }
            }
            1 if first_selected => {
                Self::workspace_elapsed(
                    self.workspaces.scenario.requested.take(),
                    "workspace landing open",
                );
                if mode == "workspace-switch-busy" {
                    self.workspaces.scenario.release_history_worker =
                        Some(self.engine.hold_finishing_walk_for_scenario());
                    self.workspaces.scenario.phase = 27;
                    self.show_welcome(cx);
                    return;
                }
                if matches!(mode, "workspace-manage" | "workspace-resume") {
                    self.description.update(cx, |input, cx| {
                        input.set_value("Draft for first checkout", window, cx)
                    });
                    self.new_branch
                        .update(cx, |input, cx| input.set_value("draft-branch", window, cx));
                }
                self.workspaces.scenario.requested = Some(Instant::now());
                self.workspaces.scenario.phase = 2;
                self.open_repository(pins[1].clone(), Open::Pinned, window, cx);
            }
            2 if second_selected && !expanded => {
                if mode == "workspace-switch-busy" {
                    Self::workspace_elapsed(
                        self.workspaces.scenario.requested.take(),
                        "workspace recent switch",
                    );
                    self.workspaces
                        .scenario
                        .release_history_worker
                        .take()
                        .unwrap()
                        .send(())
                        .expect(
                            "recent repository must paint while the previous worker is still held",
                        );
                    self.workspace_scenario_finished();
                    return;
                }
                Self::workspace_elapsed(
                    self.workspaces.scenario.requested.take(),
                    "workspace pin switch",
                );
                if mode == "workspace-switch" {
                    assert!(
                        title.is_some() && header_pin.is_none(),
                        "header pin must start hidden"
                    );
                    self.workspace_scenario_finished();
                    return;
                }
                if mode == "workspace-focus" {
                    self.workspaces.scenario.phase = 16;
                    self.set_workspace_hover(true, cx);
                    return;
                }
                if matches!(mode, "workspace-header-pin" | "workspace-header-unpinned") {
                    assert!(header_pin.is_none(), "header pin must start hidden");
                    self.workspaces.scenario.title = title;
                    self.workspaces.scenario.requested = Some(Instant::now());
                    self.workspaces.scenario.phase = 12;
                    self.set_header_hover(true, cx);
                    return;
                }
                assert!(self.engine.app.pending.description.value.is_empty());
                if matches!(mode, "workspace-grouped" | "workspace-group-picker") {
                    self.workspaces.scenario.group_pin_top = second_pin_top;
                }
                self.workspaces.scenario.content = Some(content);
                self.workspaces.scenario.requested = Some(Instant::now());
                self.workspaces.scenario.phase = 3;
                self.move_workspace_pointer(20., rail, cx);
            }
            3 if expanded && second_selected => {
                Self::workspace_elapsed(
                    self.workspaces.scenario.requested.take(),
                    "workspace hover expand",
                );
                // Keep the rail open when the pointer crosses over the main content.
                self.workspaces.scenario.phase = 4;
                self.move_workspace_pointer(180., rail, cx);
            }
            4 => {
                assert!(
                    expanded && second_selected,
                    "overlay lost hover in its expanded area"
                );
                if mode == "workspace-groups" {
                    self.workspaces.scenario.phase = 21;
                    self.workspace_scenario_name(None, "Client work", window, cx);
                    return;
                }
                if matches!(mode, "workspace-expanded" | "workspace-grouped") {
                    if mode == "workspace-grouped" {
                        assert_eq!(group_bounds.len(), 2);
                        assert_eq!(self.workspaces.scenario.group_pin_top, second_pin_top);
                    }
                    self.workspace_scenario_finished();
                    return;
                }
                if mode == "workspace-group-picker" {
                    assert_eq!(group_bounds.len(), 2);
                    assert_eq!(self.workspaces.scenario.group_pin_top, second_pin_top);
                    self.workspaces.scenario.phase = 26;
                    self.move_pin_to_group(pins[1].clone(), window, cx);
                    return;
                }
                self.workspaces.scenario.requested = Some(Instant::now());
                self.workspaces.scenario.phase = 5;
                self.move_workspace_pointer(280., rail, cx);
            }
            5 if !expanded && second_selected => {
                Self::workspace_elapsed(
                    self.workspaces.scenario.requested.take(),
                    "workspace hover collapse",
                );
                self.workspaces.scenario.phase = 6;
                self.open_repository(pins[2].clone(), Open::Pinned, window, cx);
            }
            6 if second_selected => {
                assert!(self.notice.starts_with("Unable to open "));
                self.workspaces.scenario.phase = 7;
                self.open_repository(pins[0].clone(), Open::Pinned, window, cx);
            }
            7 if first_selected => {
                assert_eq!(
                    self.engine.app.pending.description.value,
                    "Draft for first checkout"
                );
                assert_eq!(self.engine.app.pending.branch.value, "draft-branch");
                self.workspaces.scenario.phase = 8;
                self.toggle_pin(pins[0].clone(), cx);
            }
            8 if pins.len() == 2 => {
                assert!(
                    !home
                        && self
                            .engine
                            .repository_root()
                            .is_some_and(|root| !self.pinned(root))
                );
                self.workspaces.scenario.phase = 9;
                self.show_welcome(cx);
            }
            9 if home && let (Some(resume), Some(recent)) = (resume_bounds, recent_bounds) => {
                assert!(resume.left() >= content.left() && resume.right() <= content.right());
                assert!(resume.size.width >= px(70.) && resume.size.height >= px(24.));
                assert!(resume.top() >= content.top() && resume.bottom() <= recent.top());
                assert!(!self.pinned(self.engine.repository_root().unwrap()));
                if mode == "workspace-resume" {
                    self.workspace_scenario_finished();
                    return;
                }
                self.workspaces.scenario.phase = 28;
                self.resume_repository(cx);
            }
            28 if !home && let Some((bounds, _)) = changes => {
                assert!(bounds.left() >= rail.left() && bounds.right() <= rail.right());
                assert!(bounds.top() >= rail.top() && bounds.bottom() <= rail.bottom());
                assert_eq!(
                    self.engine.app.pending.description.value,
                    "Draft for first checkout"
                );
                assert!(!self.pinned(self.engine.repository_root().unwrap()));
                self.workspaces.scenario.phase = 29;
                self.show_changes(window, cx);
            }
            29 if !home && changes.is_some_and(|(_, selected)| selected) => {
                assert!(matches!(self.current_tab(), Tab::Graph));
                assert_eq!(
                    self.engine.app.pending.description.value,
                    "Draft for first checkout"
                );
                self.workspaces.scenario.phase = 30;
                self.show_welcome(cx);
            }
            30 if home && resume_bounds.is_some() => {
                let recent = self
                    .engine
                    .recents
                    .first()
                    .expect("opened repository in recents")
                    .clone();
                assert!(!self.pinned(&recent));
                self.workspaces.scenario.phase = 10;
                self.toggle_pin(recent, cx);
            }
            10 if home && pins.len() == 3 => {
                self.workspaces.scenario.phase = 11;
                self.open_repository(pins[2].clone(), Open::Pinned, window, cx);
            }
            11 if !home && settled => {
                assert!(
                    self.engine
                        .repository_root()
                        .is_some_and(|root| same(root, &pins[2]))
                );
                assert_eq!(
                    self.engine.app.pending.description.value,
                    "Draft for first checkout"
                );
                self.workspace_scenario_finished();
            }
            12 if let (Some(title), Some((pin, true))) = (title, header_pin) => {
                Self::workspace_elapsed(
                    self.workspaces.scenario.requested.take(),
                    "repository pin reveal",
                );
                let idle = self.workspaces.scenario.title.unwrap();
                assert_eq!(title.origin, idle.origin);
                assert_eq!(title.size.height, idle.size.height);
                assert!(pin.left() >= idle.right() && pin.right() <= title.right());
                self.workspaces.scenario.phase = 13;
                self.set_header_hover(false, cx);
            }
            13 if header_pin.is_none() && title == self.workspaces.scenario.title => {
                self.workspaces.scenario.phase = 14;
                self.set_header_hover(true, cx);
            }
            14 if let Some((_, true)) = header_pin => {
                if mode == "workspace-header-pin" {
                    self.workspace_scenario_finished();
                } else {
                    self.workspaces.scenario.phase = 15;
                    self.toggle_pin(pins[1].clone(), cx);
                }
            }
            15 if let Some((_, false)) = header_pin => {
                assert_eq!(pins.len(), 2);
                assert!(!self.pinned(self.engine.repository_root().unwrap()));
                self.workspace_scenario_finished();
            }
            16 if expanded => {
                self.workspaces.scenario.phase = 17;
                window.focus_next();
            }
            17 if let Some(bounds) = home_focus => {
                assert!(bounds.left() >= rail.left() && bounds.right() <= rail.right());
                self.workspaces.scenario.phase = 18;
                window.focus_next();
            }
            17 => window.focus_next(),
            18 if let Some(bounds) = pin_focus => {
                assert!(second_selected);
                assert!(bounds.left() >= rail.left() && bounds.right() <= rail.right());
                self.workspaces.scenario.phase = 19;
                window.focus_next();
            }
            18 => window.focus_next(),
            19 if let Some(bounds) = unpin_focus => {
                // The probe is inset by the control's 1px border on both sides.
                assert!(
                    (f32::from(bounds.size.width) - 22.).abs() <= 1.,
                    "{bounds:?}"
                );
                self.workspaces.scenario.phase = 20;
                window.focus_prev();
            }
            20 if pin_focus.is_some() => self.workspace_scenario_finished(),
            21 if self.workspaces.store.groups.len() == 1 => {
                let group = &self.workspaces.store.groups[0];
                let id = group.id;
                assert_eq!(group.name, "Client work");
                self.workspaces.scenario.phase = 22;
                self.move_pin_to_group(pins[0].clone(), window, cx);
                self.choose_repository_group(Some(id), cx);
            }
            22 if self.workspaces.store.groups[0].repositories.len() == 1 => {
                self.workspaces.scenario.phase = 23;
                self.workspace_scenario_name(None, "Review", window, cx);
            }
            23 if self.workspaces.store.groups.len() == 2 => {
                let id = self.workspaces.store.groups[1].id;
                let pin = self.engine.repository_root().unwrap().to_path_buf();
                self.workspaces.scenario.phase = 24;
                self.move_pin_to_group(pin, window, cx);
                self.choose_repository_group(Some(id), cx);
            }
            24 if grouped_selected => {
                let id = self.workspaces.store.groups[1].id;
                self.workspaces.scenario.phase = 25;
                self.workspace_scenario_name(Some(id), "Release review", window, cx);
            }
            25 if grouped_selected && group_bounds.len() == 2 => {
                assert_eq!(self.workspaces.store.groups[1].name, "Release review");
                assert_eq!(self.workspaces.store.repositories.len(), 1);
                assert!(group_bounds[0].bottom() < group_bounds[1].top());
                assert!(group_bounds[1].bottom() < grouped_pin_bounds.unwrap().top());
                self.workspace_scenario_finished();
            }
            26 if let Some(bounds) = group_dialog => {
                assert!(
                    bounds.size.width >= px(400.) && bounds.size.height >= px(180.),
                    "{bounds:?}"
                );
                assert!(bounds.bottom() < window.viewport_size().height);
                self.workspace_scenario_finished();
            }
            27 if home && recent_bounds.is_some() && !self.engine.recents_loading => {
                let recent = self
                    .engine
                    .recents
                    .iter()
                    .find(|path| same(path, &pins[1]))
                    .expect("second checkout in recents")
                    .clone();
                self.workspaces.scenario.phase = 2;
                self.workspaces.scenario.requested = Some(Instant::now());
                self.open_repository(recent, Open::Folder, window, cx);
            }
            _ => {}
        }
    }

    fn workspace_scenario_name(
        &mut self,
        id: Option<u64>,
        name: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit_group(id, window, cx);
        let Some(groups::Dialog::Name(_, input)) = &self.workspaces.group_dialog else {
            panic!("Expected group name dialog");
        };
        input.update(cx, |input, cx| input.set_value(name, window, cx));
        self.save_group_name(cx);
    }

    fn move_workspace_pointer(&mut self, x: f32, rail: Bounds<Pixels>, cx: &mut Context<Self>) {
        // Use the same handler as GPUI's hover callback with positions in the painted rail.
        self.set_workspace_hover(rail.contains(&point(px(x), rail.top() + px(24.))), cx);
    }

    fn workspace_elapsed(requested: Option<Instant>, label: &str) {
        let elapsed = requested.unwrap().elapsed().as_secs_f64() * 1000.;
        eprintln!("{label} {elapsed:.3} ms");
    }

    fn workspace_scenario_finished(&mut self) {
        self.scenario_presented = true;
        self.engine.mark("desktop scenario frame");
    }
}
