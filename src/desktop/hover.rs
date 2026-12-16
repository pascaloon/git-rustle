use super::*;
use crate::graph::hover::{FlatFlags, Row, trace};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Anchor {
    Commit(gix::ObjectId),
    Pending(Option<gix::ObjectId>),
}

#[derive(PartialEq, Eq)]
struct Key {
    anchor: usize,
    range: Range<usize>,
    history_len: usize,
    commits: usize,
    refs_fingerprint: Option<u64>,
    cells: (usize, usize),
    search_generation: u64,
    // Partial results can replace/relayout the graph without changing generation.
    search: Option<(usize, usize, usize, usize, usize, bool)>,
    pending: Option<(usize, Option<usize>, Option<gix::ObjectId>)>,
}

#[derive(Default)]
pub(super) struct State {
    pub anchor: Option<usize>,
    identity: Option<Anchor>,
    key: Option<Key>,
    first: usize,
    flags: Vec<Vec<u8>>,
    flat: Option<FlatFlags>,
    // Selection traces once per anchor/graph revision. Scrolling copies only
    // the requested viewport; hover retains its strictly viewport-only trace.
    selection: Option<Box<State>>,
    selected_ids: Vec<gix::ObjectId>,
}

impl State {
    fn clear(&mut self) {
        self.anchor = None;
        self.identity = None;
        self.key = None;
        self.flags.clear();
        self.flat = None;
    }

    fn identity_at(app: &crate::app::App, row: usize) -> Option<Anchor> {
        if !app.search.active() && app.pending.exists() && row == app.pending.row() {
            return Some(Anchor::Pending(app.pending.snapshot.head));
        }
        app.history_index(row)
            .and_then(|index| app.history.commits.get(index))
            .map(|record| Anchor::Commit(record.id))
    }

    fn hover(&mut self, app: &crate::app::App, row: usize, entered: bool) -> bool {
        if entered {
            let identity = Self::identity_at(app, row);
            if identity.is_none() {
                return false;
            }
            if self.anchor == Some(row) && self.identity == identity {
                return false;
            }
            self.anchor = Some(row);
            self.identity = identity;
            self.key = None;
            true
        } else if self.anchor == Some(row) {
            self.clear();
            true
        } else {
            false
        }
    }

    pub(super) fn diagnostics(&self) -> (usize, usize) {
        (
            self.flags.len(),
            self.flags
                .iter()
                .flatten()
                .filter(|&&flag| flag != 0)
                .count(),
        )
    }

    pub fn update(&mut self, app: &crate::app::App, range: Range<usize>) {
        self.update_inner(app, range, false);
    }

    fn update_inner(&mut self, app: &crate::app::App, range: Range<usize>, flat: bool) {
        let Some(anchor) = self.anchor else {
            self.clear();
            return;
        };
        let identity = Self::identity_at(app, anchor);
        // A stationary pointer must not silently transfer its highlight to a
        // different commit when partial search rows or Pending insertion move.
        if identity.is_none() || self.identity.is_some_and(|old| Some(old) != identity) {
            self.clear();
            return;
        }
        self.identity = identity;
        // UniformList can request a one-row measurement before its actual
        // visible range. A chunk that omits the anchor is not a mouse leave.
        if !range.contains(&anchor) {
            self.key = None;
            self.flags.clear();
            return;
        }
        let pending = (!app.search.active() && app.pending.exists()).then_some((
            app.pending.row(),
            app.pending.head_index,
            app.pending.snapshot.head,
        ));
        let key = Key {
            anchor,
            range: range.clone(),
            history_len: app.history.len(),
            commits: app.history.commits.as_ptr() as usize,
            refs_fingerprint: app.refs.as_ref().map(|refs| refs.fingerprint),
            cells: (app.history.cells.as_ptr() as usize, app.history.cells.len()),
            search_generation: app.search.generation,
            search: app
                .search
                .result
                .as_ref()
                .filter(|_| app.search.active())
                .map(|r| {
                    (
                        r.rows.as_ptr() as usize,
                        r.graph.as_ptr() as usize,
                        r.rows.len(),
                        r.graph.len(),
                        r.examined,
                        r.done,
                    )
                }),
            pending,
        };
        if self.key.as_ref() == Some(&key) {
            return;
        }
        let pending_geometry = pending.filter(|(row, _, _)| range.contains(row)).map(|_| {
            let head = app
                .pending
                .head_index
                .and_then(|index| app.history.commits.get(index).map(|record| (index, record)));
            let lane = head.map_or(0, |(_, record)| record.node_lane as usize);
            let cells = pending_graph_cells(
                head.map_or(&[], |(index, _)| app.history.row_cells(index)),
                lane,
            );
            (lane, cells, head.is_some())
        });
        if flat {
            let flags = self.flat.get_or_insert_with(FlatFlags::default);
            let selected: std::collections::HashSet<_> =
                self.selected_ids.iter().copied().collect();
            let mut anchors: Vec<_> = if selected.is_empty() && app.pending.selected {
                vec![app.pending.row()]
            } else {
                range
                    .clone()
                    .filter(|&row| {
                        app.history_index(row)
                            .and_then(|index| app.history.commits.get(index))
                            .is_some_and(|record| selected.contains(&record.id))
                    })
                    .collect()
            };
            anchors.iter_mut().for_each(|row| *row -= range.start);
            flags.trace_many(range.len(), &anchors, |offset| {
                let row = range.start + offset;
                if pending.is_some_and(|p| p.0 == row) {
                    let (lane, cells, parent) = pending_geometry.as_ref()?;
                    return Some(Row {
                        cells,
                        node_lane: *lane,
                        has_parents: *parent,
                    });
                }
                let index = app.history_index(row)?;
                let record = app.history.commits.get(index)?;
                let (lane, cells) = if app.search.active() {
                    let graph = app.search.result.as_ref()?.graph.get(row)?;
                    (graph.1 as usize, graph.0.as_slice())
                } else {
                    (record.node_lane as usize, app.history.row_cells(index))
                };
                Some(Row {
                    cells,
                    node_lane: lane,
                    has_parents: record.parents.len != 0,
                })
            });
            self.first = range.start;
            self.key = Some(key);
            return;
        }
        let positions: Vec<_> = range
            .clone()
            .filter(|&row| {
                pending.is_some_and(|p| p.0 == row)
                    || app
                        .history_index(row)
                        .is_some_and(|index| index < app.history.len())
            })
            .collect();
        let rows: Vec<_> = positions
            .iter()
            .filter_map(|&row| {
                if pending.is_some_and(|p| p.0 == row) {
                    let (lane, cells, parent) = pending_geometry.as_ref()?;
                    return Some(Row {
                        cells,
                        node_lane: *lane,
                        has_parents: *parent,
                    });
                }
                let index = app.history_index(row)?;
                let record = &app.history.commits[index];
                let (lane, cells) = if app.search.active() {
                    let graph = app.search.result.as_ref()?.graph.get(row)?;
                    (graph.1 as usize, graph.0.as_slice())
                } else {
                    (record.node_lane as usize, app.history.row_cells(index))
                };
                Some(Row {
                    cells,
                    node_lane: lane,
                    has_parents: record.parents.len != 0,
                })
            })
            .collect();
        let hovered = positions
            .iter()
            .position(|&row| row == anchor)
            .unwrap_or(usize::MAX);
        self.flags = vec![Vec::new(); range.len()];
        for (row, flags) in positions.into_iter().zip(trace(&rows, hovered)) {
            self.flags[row - range.start] = flags;
        }
        self.first = range.start;
        self.key = Some(key);
    }

    #[cfg(test)]
    pub fn select(&mut self, app: &crate::app::App, range: Range<usize>) {
        self.select_many(
            app,
            range,
            &app.selected_id().into_iter().collect::<Vec<_>>(),
        );
    }

    pub fn select_many(
        &mut self,
        app: &crate::app::App,
        range: Range<usize>,
        ids: &[gix::ObjectId],
    ) {
        let row = app.graph_selected();
        let identity = Self::identity_at(app, row);
        let cached = self.selection.get_or_insert_with(Box::default);
        if cached.selected_ids != ids {
            cached.selected_ids = ids.to_vec();
            cached.key = None;
        }
        if cached.anchor != Some(row) || cached.identity != identity {
            cached.anchor = Some(row);
            cached.identity = identity;
            cached.key = None;
        }
        cached.update_inner(app, 0..app.graph_len(), true);
        self.anchor = cached.anchor;
        self.identity = cached.identity;
        self.first = range.start;
        self.flags.clear();
        self.flags.extend(range.map(|index| cached.row(index)));
    }

    pub fn combined_row(&self, other: &Self, index: usize) -> Vec<u8> {
        let mut flags = self.row(index);
        let selected = other.row(index);
        flags.resize(flags.len().max(selected.len()), 0);
        for (flag, selected) in flags.iter_mut().zip(selected) {
            *flag |= selected;
        }
        flags
    }

    pub fn node_on_path(&self, row: usize, lane: usize) -> bool {
        row.checked_sub(self.first)
            .and_then(|index| self.flags.get(index))
            .and_then(|flags| flags.get(lane))
            .is_some_and(|flag| flag & crate::graph::hover::GLYPH != 0)
    }

    pub fn row(&self, index: usize) -> Vec<u8> {
        if let Some(flat) = &self.flat {
            return index
                .checked_sub(self.first)
                .map_or_else(Vec::new, |index| flat.row(index).to_vec());
        }
        index
            .checked_sub(self.first)
            .and_then(|i| self.flags.get(i))
            .cloned()
            .unwrap_or_default()
    }
}

impl Desktop {
    pub(super) fn hover_commit(&mut self, row: usize, entered: bool, cx: &mut Context<Self>) {
        if self.graph_hover.hover(&self.engine.app, row, entered) {
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::State;
    use crate::app::App;
    use crate::diff::{ChangeKind, FileChange};
    use crate::git::RefSnapshot;
    use crate::graph::hover::GLYPH;
    use crate::graph::layout::{CellKind, GraphCell, Layout};
    use crate::model::CommitRec;
    use crate::pending::Snapshot;
    use crate::search::Matches;

    fn id(n: u8) -> gix::ObjectId {
        gix::ObjectId::from_bytes_or_panic(&[n; 20])
    }

    #[test]
    fn selected_and_hovered_paths_coexist_and_selection_follows_pending_moves() {
        let mut app = fixture();
        app.pending.selected = false;
        app.selected = 0;
        let mut selected = State::default();
        let mut hovered = State::default();
        let range = 0..app.graph_len();
        selected.select(&app, range.clone());
        hovered.hover(&app, app.pending.row() + 1, true);
        hovered.update(&app, range.clone());
        for row in range.clone() {
            let union = hovered.combined_row(&selected, row);
            for (index, flag) in union.iter().enumerate() {
                assert_eq!(
                    *flag,
                    hovered.row(row).get(index).copied().unwrap_or(0)
                        | selected.row(row).get(index).copied().unwrap_or(0)
                );
            }
        }
        hovered.clear();
        assert!(selected.diagnostics().1 > 0);
        app.selected = app.pending.head_index.unwrap();
        selected.select(&app, range);
        assert_eq!(selected.anchor, Some(app.graph_selected()));
        assert_eq!(selected.identity, Some(super::Anchor::Commit(id(5))));
        app.pending.selected = true;
        selected.select(&app, 0..app.graph_len());
        assert_eq!(selected.anchor, Some(app.pending.row()));
        assert_eq!(selected.identity, Some(super::Anchor::Pending(Some(id(5)))));
    }

    #[test]
    fn selected_track_survives_offscreen_scroll_and_invalidates_on_graph_growth() {
        let mut app = fixture();
        app.pending.selected = false;
        app.selected = 0;
        let mut state = State::default();
        state.select(&app, 0..2);
        let cached = state
            .selection
            .as_ref()
            .unwrap()
            .flat
            .as_ref()
            .unwrap()
            .as_ptr();
        let expected = state.selection.as_ref().unwrap().row(4);
        state.select(&app, 4..6);
        assert_eq!(state.anchor, Some(0));
        assert_eq!(state.row(4), expected);
        assert!(state.row(4).iter().any(|flag| *flag != 0));
        assert_eq!(
            state
                .selection
                .as_ref()
                .unwrap()
                .flat
                .as_ref()
                .unwrap()
                .as_ptr(),
            cached
        );
        let record = app.history.commits[0];
        app.history.commits.push(record);
        state.select(&app, 4..6);
        assert_eq!(
            state
                .selection
                .as_ref()
                .unwrap()
                .flat
                .as_ref()
                .unwrap()
                .len(),
            app.graph_len()
        );
        assert_eq!(state.diagnostics().0, 2);
    }

    #[test]
    fn multiple_selected_tracks_union_without_highlighting_unselected_parallel_nodes() {
        let mut app = fixture();
        app.pending.selected = false;
        let mut state = State::default();
        state.select_many(&app, 0..app.graph_len(), &[id(6), id(5)]);
        for index in [0, 1] {
            let row = index + usize::from(index >= app.pending.row());
            assert!(state.node_on_path(row, app.history.commits[index].node_lane as usize));
        }
        state.select_many(&app, 0..app.graph_len(), &[id(6)]);
        let other = 1 + usize::from(1 >= app.pending.row());
        assert!(!state.node_on_path(other, app.history.commits[1].node_lane as usize));
        state.select_many(&app, 0..app.graph_len(), &[]);
        assert_eq!(state.diagnostics().1, 0);
    }

    #[test]
    #[ignore = "one warmup and fifteen multi-path selection/scroll samples at 100k rows"]
    fn benchmark_multi_selected_paths() {
        let mut app = fixture();
        let record = app.history.commits[0];
        app.history.commits.resize(100_000, record);
        for (index, record) in app.history.commits.iter_mut().enumerate() {
            let mut bytes = [0_u8; 20];
            bytes[..8].copy_from_slice(&(index as u64).to_le_bytes());
            record.id = gix::ObjectId::from_bytes_or_panic(&bytes);
        }
        app.pending.snapshot.files.clear();
        app.pending.selected = false;
        for count in [1, 4, 16] {
            for sample in -1..15 {
                let ids: Vec<_> = (0..count)
                    .map(|index| app.history.commits[index * 6193].id)
                    .collect();
                let mut state = State::default();
                let start = std::time::Instant::now();
                state.select_many(&app, 0..80, &ids);
                let selection_ms = start.elapsed().as_secs_f64() * 1000.;
                let start = std::time::Instant::now();
                for step in 0..1000 {
                    let first = step * 37;
                    state.select_many(&app, first..first + 80, &ids);
                    std::hint::black_box(state.row(first));
                }
                println!(
                    "{}",
                    serde_json::json!({"sample":sample,"selected":count,"historyRows":100000,"selectionMs":selection_ms,"scrollMs":start.elapsed().as_secs_f64()})
                );
            }
        }
    }

    fn fixture() -> App {
        let mut app = App::new();
        let mut layout = Layout::new();
        let definitions: &[(u8, &[u8])] = &[
            (6, &[4]),
            (5, &[3]),
            (4, &[2]),
            (3, &[1]),
            (2, &[1]),
            (1, &[]),
        ];
        for &(n, parents) in definitions {
            let parents: Vec<_> = parents.iter().copied().map(id).collect();
            let row = layout.push(&id(n), &parents);
            let parents = app.history.push_parents(&parents);
            let cells = app.history.push_cells(&row.cells);
            app.history.commits.push(CommitRec {
                id: id(n),
                parents,
                author_time: n.into(),
                author_offset: 0,
                commit_time: n.into(),
                author: Default::default(),
                subject: Default::default(),
                row: cells,
                node_lane: row.node_lane,
            });
        }
        app.history.complete = true;
        app.set_refs(RefSnapshot {
            head_id: Some(id(5)),
            head_branch: Some("main".into()),
            ..Default::default()
        });
        app.install_pending(Ok(Snapshot {
            head: Some(id(5)),
            branch: Some("main".into()),
            files: vec![FileChange {
                worktree: true,
                remote: None,
                path: "edited.txt".into(),
                old_path: None,
                kind: ChangeKind::Modified,
                old: None,
                new: None,
            }],
            ..Default::default()
        }));
        app
    }

    #[test]
    #[ignore = "one warm-up and 15 selected-plus-hover viewport/cache samples"]
    fn benchmark_selected_path() {
        let mut app = fixture();
        let record = app.history.commits[0];
        app.history.commits.resize(100_000, record);
        for (index, record) in app.history.commits.iter_mut().enumerate() {
            let mut bytes = [0_u8; 20];
            bytes[..8].copy_from_slice(&(index as u64).to_le_bytes());
            record.id = gix::ObjectId::from_bytes_or_panic(&bytes);
        }
        app.pending.snapshot.files.clear();
        app.pending.selected = false;
        let mut selected = State::default();
        let mut hovered = State::default();
        for sample in -1..15 {
            app.selected = sample.max(0) as usize + 20;
            selected.selection = None;
            let selection_start = std::time::Instant::now();
            selected.select(&app, 0..80);
            let selection_ms = selection_start.elapsed().as_secs_f64() * 1000.;
            let start = std::time::Instant::now();
            for step in 0..1000 {
                let first = step * 37 % (app.history.len() - 80);
                let range = first..first + 80;
                selected.select(&app, range.clone());
                hovered.hover(&app, first + step % 80, true);
                hovered.update(&app, range.clone());
                // A repeat frame exercises both cache hits and the row union.
                selected.select(&app, range.clone());
                hovered.update(&app, range.clone());
                for row in range {
                    std::hint::black_box(hovered.combined_row(&selected, row));
                }
                assert_eq!(selected.diagnostics().0, 80);
            }
            println!(
                "{}",
                serde_json::json!({"sample":sample,"historyRows":app.history.len(),
                "visibleRows":80,"selectionMs":selection_ms,"selectedHoverMs":start.elapsed().as_secs_f64()})
            );
        }
    }

    #[test]
    fn hover_track_crosses_pending_without_highlighting_parallel_pending_node() {
        let app = fixture();
        let pending = app.pending.row();
        assert_eq!(pending, 1);
        let pending_lane = app.history.commits[app.pending.head_index.unwrap()].node_lane as usize;
        let other_lane = app.history.commits[0].node_lane as usize;
        assert_ne!(pending_lane, other_lane);
        let mut state = State::default();
        assert!(state.hover(&app, 0, true));
        state.update(&app, 0..app.graph_len());
        assert_ne!(state.row(pending)[other_lane] & GLYPH, 0);
        assert_eq!(state.row(pending)[pending_lane] & GLYPH, 0);
        assert!(state.hover(&app, pending + 1, true));
        state.update(&app, 0..app.graph_len());
        assert_ne!(state.row(pending)[pending_lane] & GLYPH, 0);
        assert_eq!(state.row(pending)[other_lane] & GLYPH, 0);
        assert!(state.hover(&app, pending + 1, false));
        state.update(&app, 0..app.graph_len());
        assert_eq!(state.diagnostics(), (0, 0));
    }

    #[test]
    fn node_edges_follow_the_projected_search_instead_of_hidden_parents_and_pending() {
        let mut app = fixture();
        let index = app.pending.head_index.unwrap();
        let lane = app.history.commits[index].node_lane as usize;
        let node = app.history.row_cells(index)[lane];
        let full = crate::desktop::node_links(&app, index, index + 1, lane, Some(node));
        assert!(full.incoming && full.outgoing);

        // The only match is HEAD. Its real parent and the synthetic pending
        // row are both absent from the filtered layout.
        app.search.text.value = "m: match".into();
        let projected = Layout::new().push(&app.history.commits[index].id, &[]);
        let cell = projected.cells[0];
        app.search.result = Some(Matches {
            generation: 0,
            rows: vec![index],
            positions: vec![],
            graph: vec![(projected.cells, 0, vec![])],
            examined: 6,
            total: 6,
            done: true,
            unavailable: 0,
            error: None,
        });
        let filtered = crate::desktop::node_links(&app, index, 0, 0, Some(cell));
        assert!(!filtered.incoming && !filtered.outgoing);
    }

    #[test]
    fn same_generation_partial_search_relayouts_and_rebinds_only_on_real_hover() {
        let mut app = fixture();
        app.search.text.value = "m: match".into();
        app.search.generation = 9;
        app.search.result = Some(Matches {
            generation: 9,
            rows: vec![0, 1],
            positions: vec![0, 1],
            graph: vec![
                (vec![GraphCell::new(CellKind::Node, 0)], 0, Vec::new()),
                (vec![GraphCell::new(CellKind::Vertical, 0)], 0, Vec::new()),
            ],
            examined: 2,
            total: 6,
            done: false,
            unavailable: 0,
            error: None,
        });
        let mut state = State::default();
        state.hover(&app, 0, true);
        state.update(&app, 0..2);
        assert_ne!(state.row(0)[0] & GLYPH, 0);
        let result = app.search.result.as_mut().unwrap();
        result.graph = vec![
            (
                vec![GraphCell::EMPTY, GraphCell::new(CellKind::Node, 1)],
                1,
                Vec::new(),
            ),
            (
                vec![GraphCell::EMPTY, GraphCell::new(CellKind::Vertical, 1)],
                1,
                Vec::new(),
            ),
        ];
        state.update(&app, 0..2);
        assert_eq!(state.row(0)[0], 0);
        assert_ne!(state.row(0)[1] & GLYPH, 0);
        // Progress can replace the commit under a stationary pointer without
        // changing the query generation or result count.
        app.search.result.as_mut().unwrap().rows.swap(0, 1);
        state.update(&app, 0..2);
        assert!(state.anchor.is_none());
        assert_eq!(state.diagnostics(), (0, 0));
        assert!(state.hover(&app, 0, true));
        state.update(&app, 0..2);
        assert_ne!(state.row(0)[1] & GLYPH, 0);
    }

    #[test]
    fn removing_pending_cannot_transfer_hover_to_a_different_commit_in_same_row() {
        let mut app = fixture();
        let row = app.pending.row() + 1;
        let mut state = State::default();
        state.hover(&app, row, true);
        state.update(&app, 0..app.graph_len());
        app.install_pending(Ok(Snapshot {
            head: Some(id(5)),
            branch: Some("main".into()),
            ..Default::default()
        }));
        state.update(&app, 0..app.graph_len());
        assert!(state.anchor.is_none());
        assert_eq!(state.diagnostics(), (0, 0));
        assert!(state.hover(&app, row - 1, true));
        state.update(&app, 0..app.graph_len());
        assert!(state.diagnostics().1 > 0);
    }

    #[test]
    fn virtual_list_measurement_chunk_does_not_cancel_hover_before_visible_rows() {
        let app = fixture();
        let row = app.pending.row() + 1;
        let lane = app.history.commits[app.pending.head_index.unwrap()].node_lane as usize;
        let mut state = State::default();
        state.hover(&app, row, true);
        state.update(&app, 0..1); // The list's initial row-height measurement.
        assert_eq!(state.anchor, Some(row));
        assert_eq!(state.diagnostics(), (0, 0));
        state.update(&app, 0..app.graph_len());
        assert_eq!(state.anchor, Some(row));
        assert_ne!(state.row(app.pending.row())[lane] & GLYPH, 0);
    }
}
