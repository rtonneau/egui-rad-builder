//! GUI-free operations on a [`crate::project::Project`].
//!
//! The free functions mutate a project given explicit lists of widget ids; they
//! know nothing about selection, the canvas or undo. [`crate::ops::Editor`] bundles a
//! project, its id counter and an undo/redo history so callers without a GUI
//! (such as an MCP server) get the same snapshot semantics as the desktop app.

use crate::history::{History, HistorySnapshot};
use crate::project::{Project, ProjectError};
use crate::widget::{DockArea, Widget, WidgetId, WidgetKind};
use egui::Pos2;
use std::path::Path;

/// Offset (in canvas units, on both axes) applied to duplicated and pasted widgets.
pub const DUPLICATE_OFFSET: f32 = 20.0;

/// Edge or axis a group of widgets is aligned to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// Align left edges to the leftmost edge.
    Left,
    /// Align right edges to the rightmost edge.
    Right,
    /// Center horizontally on the average horizontal center.
    CenterHorizontal,
    /// Align top edges to the topmost edge.
    Top,
    /// Align bottom edges to the bottommost edge.
    Bottom,
    /// Center vertically on the average vertical center.
    CenterVertical,
}

/// Axis along which widgets are spread out evenly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// Distribute left to right.
    Horizontal,
    /// Distribute top to bottom.
    Vertical,
}

/// Dimension copied from the first widget to the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchSize {
    /// Match the width of the first widget.
    Width,
    /// Match the height of the first widget.
    Height,
}

/// Returns indices into `project.widgets` for `ids`, in `ids` order, skipping
/// unknown and repeated ids.
fn resolve(project: &Project, ids: &[WidgetId]) -> Vec<usize> {
    let mut out = Vec::with_capacity(ids.len());
    let mut seen = Vec::with_capacity(ids.len());
    for id in ids {
        if seen.contains(id) {
            continue;
        }
        seen.push(*id);
        if let Some(i) = project.widgets.iter().position(|w| w.id == *id) {
            out.push(i);
        }
    }
    out
}

/// Reads one scalar (a position or length) from a widget.
type Metric = fn(&Widget) -> f32;

/// Removes the widgets with the given ids. Returns how many were removed.
pub fn delete_widgets(project: &mut Project, ids: &[WidgetId]) -> usize {
    let before = project.widgets.len();
    project.widgets.retain(|w| !ids.contains(&w.id));
    before - project.widgets.len()
}

/// Appends a copy of `widget` with a fresh id taken from `next_id`.
///
/// The copy is offset by [`DUPLICATE_OFFSET`] and gets its id as z-order. Used
/// for both duplicate and paste.
pub fn insert_copy(project: &mut Project, next_id: &mut u64, widget: &Widget) -> WidgetId {
    let new_id = WidgetId::new(*next_id);
    *next_id += 1;
    let mut copy = widget.clone();
    copy.id = new_id;
    copy.z = new_id.as_z();
    copy.pos.x += DUPLICATE_OFFSET;
    copy.pos.y += DUPLICATE_OFFSET;
    project.widgets.push(copy);
    new_id
}

/// Duplicates the widgets with the given ids (unknown ids are skipped).
///
/// Returns the ids of the new widgets, in the order of `ids`.
pub fn duplicate_widgets(
    project: &mut Project,
    next_id: &mut u64,
    ids: &[WidgetId],
) -> Vec<WidgetId> {
    let mut new_ids = Vec::new();
    for id in ids {
        if let Some(w) = project.widgets.iter().find(|w| w.id == *id).cloned() {
            new_ids.push(insert_copy(project, next_id, &w));
        }
    }
    new_ids
}

/// Appends a new widget of `kind` with its default size and properties.
///
/// `pos` is the top-left corner relative to `area`. Returns the new id.
pub fn spawn_widget(
    project: &mut Project,
    next_id: &mut u64,
    kind: WidgetKind,
    pos: Pos2,
    area: DockArea,
) -> WidgetId {
    let id = WidgetId::new(*next_id);
    *next_id += 1;
    project.widgets.push(Widget {
        id,
        kind,
        pos,
        size: kind.default_size(),
        z: id.as_z(),
        area,
        props: kind.default_props(),
        parent: None,
    });
    id
}

/// Aligns the widgets with the given ids.
///
/// Needs at least two existing widgets; returns `false` and changes nothing otherwise.
pub fn align_widgets(project: &mut Project, ids: &[WidgetId], how: Align) -> bool {
    let idx = resolve(project, ids);
    if idx.len() < 2 {
        return false;
    }
    let ws = &mut project.widgets;
    match how {
        Align::Left => {
            let min_x = idx
                .iter()
                .map(|&i| ws[i].pos.x)
                .fold(f32::INFINITY, f32::min);
            for &i in &idx {
                ws[i].pos.x = min_x;
            }
        }
        Align::Right => {
            let max_right = idx
                .iter()
                .map(|&i| ws[i].pos.x + ws[i].size.x)
                .fold(f32::NEG_INFINITY, f32::max);
            for &i in &idx {
                ws[i].pos.x = max_right - ws[i].size.x;
            }
        }
        Align::CenterHorizontal => {
            let centers: Vec<f32> = idx
                .iter()
                .map(|&i| ws[i].pos.x + ws[i].size.x / 2.0)
                .collect();
            let avg_center = centers.iter().sum::<f32>() / centers.len() as f32;
            for &i in &idx {
                ws[i].pos.x = avg_center - ws[i].size.x / 2.0;
            }
        }
        Align::Top => {
            let min_y = idx
                .iter()
                .map(|&i| ws[i].pos.y)
                .fold(f32::INFINITY, f32::min);
            for &i in &idx {
                ws[i].pos.y = min_y;
            }
        }
        Align::Bottom => {
            let max_bottom = idx
                .iter()
                .map(|&i| ws[i].pos.y + ws[i].size.y)
                .fold(f32::NEG_INFINITY, f32::max);
            for &i in &idx {
                ws[i].pos.y = max_bottom - ws[i].size.y;
            }
        }
        Align::CenterVertical => {
            let centers: Vec<f32> = idx
                .iter()
                .map(|&i| ws[i].pos.y + ws[i].size.y / 2.0)
                .collect();
            let avg_center = centers.iter().sum::<f32>() / centers.len() as f32;
            for &i in &idx {
                ws[i].pos.y = avg_center - ws[i].size.y / 2.0;
            }
        }
    }
    true
}

/// Spreads the widgets with the given ids evenly between the outermost two.
///
/// Needs at least three existing widgets; returns `false` and changes nothing otherwise.
pub fn distribute_widgets(project: &mut Project, ids: &[WidgetId], axis: Axis) -> bool {
    let idx = resolve(project, ids);
    if idx.len() < 3 {
        return false;
    }
    let ws = &mut project.widgets;
    let (start, length): (Metric, Metric) = match axis {
        Axis::Horizontal => (|w| w.pos.x, |w| w.size.x),
        Axis::Vertical => (|w| w.pos.y, |w| w.size.y),
    };
    let mut items: Vec<(usize, f32, f32)> = idx
        .iter()
        .map(|&i| (i, start(&ws[i]), length(&ws[i])))
        .collect();
    items.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));

    let first = items.first().map(|w| w.1).unwrap_or(0.0);
    let last_end = items.last().map(|w| w.1 + w.2).unwrap_or(0.0);
    let total: f32 = items.iter().map(|w| w.2).sum();
    let spacing = (last_end - first - total) / (items.len() - 1) as f32;

    let mut cursor = first;
    for (i, _, len) in &items {
        match axis {
            Axis::Horizontal => ws[*i].pos.x = cursor,
            Axis::Vertical => ws[*i].pos.y = cursor,
        }
        cursor += len + spacing;
    }
    true
}

/// Gives all widgets with the given ids the width or height of the first one.
///
/// Needs at least two existing widgets; returns `false` and changes nothing otherwise.
pub fn match_widget_size(project: &mut Project, ids: &[WidgetId], what: MatchSize) -> bool {
    let idx = resolve(project, ids);
    if idx.len() < 2 {
        return false;
    }
    let ws = &mut project.widgets;
    match what {
        MatchSize::Width => {
            let target = ws[idx[0]].size.x;
            for &i in &idx {
                ws[i].size.x = target;
            }
        }
        MatchSize::Height => {
            let target = ws[idx[0]].size.y;
            for &i in &idx {
                ws[i].size.y = target;
            }
        }
    }
    true
}

/// A project with an id counter and undo/redo history, usable without a GUI.
///
/// Every mutating method records the state before the change on the undo stack
/// when the change did something, using the same snapshot history as the
/// desktop app (selection is not tracked here, so snapshots carry none).
#[derive(Clone, Debug)]
pub struct Editor {
    project: Project,
    next_id: u64,
    history: History,
}

impl Default for Editor {
    fn default() -> Self {
        Self::new()
    }
}

impl Editor {
    /// Creates an editor holding an empty default project.
    pub fn new() -> Self {
        Self {
            project: Project::default(),
            next_id: 1,
            history: History::default(),
        }
    }

    /// Creates an editor for `project`, normalizing duplicate widget ids.
    pub fn from_project(mut project: Project) -> Self {
        let next_id = project.normalize_widget_ids().next_id;
        Self {
            project,
            next_id,
            history: History::default(),
        }
    }

    /// Creates an editor from project JSON.
    pub fn from_json(json: &str) -> Result<Self, ProjectError> {
        Ok(Self::from_project(Project::from_json(json)?))
    }

    /// Creates an editor from a project file.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, ProjectError> {
        Ok(Self::from_project(Project::load(path)?))
    }

    /// Writes the current project to `path`.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), ProjectError> {
        self.project.save(path)
    }

    /// Serializes the current project as JSON.
    pub fn to_json(&self) -> Result<String, ProjectError> {
        self.project.to_json()
    }

    /// Returns the current project.
    pub fn project(&self) -> &Project {
        &self.project
    }

    /// Returns the id the next created widget will get.
    pub fn next_id(&self) -> u64 {
        self.next_id
    }

    fn snapshot(&self) -> HistorySnapshot {
        HistorySnapshot::new(self.project.clone(), Vec::new(), self.next_id)
    }

    fn restore(&mut self, snapshot: HistorySnapshot) {
        self.project = snapshot.project;
        self.next_id = snapshot.next_id;
    }

    /// Runs an arbitrary edit on the project, recording undo if it changed anything.
    pub fn edit<R>(&mut self, f: impl FnOnce(&mut Project) -> R) -> R {
        let before = self.snapshot();
        let out = f(&mut self.project);
        if self.project != before.project {
            self.history.push(before);
        }
        out
    }

    /// Adds a widget of `kind` with default size and properties at `pos`.
    pub fn add_widget(&mut self, kind: WidgetKind, pos: Pos2, area: DockArea) -> WidgetId {
        let before = self.snapshot();
        let id = spawn_widget(&mut self.project, &mut self.next_id, kind, pos, area);
        self.history.push(before);
        id
    }

    /// Deletes widgets; returns how many were removed.
    pub fn delete(&mut self, ids: &[WidgetId]) -> usize {
        let before = self.snapshot();
        let removed = delete_widgets(&mut self.project, ids);
        if removed > 0 {
            self.history.push(before);
        }
        removed
    }

    /// Duplicates widgets; returns the new ids.
    pub fn duplicate(&mut self, ids: &[WidgetId]) -> Vec<WidgetId> {
        let before = self.snapshot();
        let new_ids = duplicate_widgets(&mut self.project, &mut self.next_id, ids);
        if !new_ids.is_empty() {
            self.history.push(before);
        }
        new_ids
    }

    /// Aligns widgets; returns whether the operation applied.
    pub fn align(&mut self, ids: &[WidgetId], how: Align) -> bool {
        let before = self.snapshot();
        let applied = align_widgets(&mut self.project, ids, how);
        if applied {
            self.history.push(before);
        }
        applied
    }

    /// Distributes widgets; returns whether the operation applied.
    pub fn distribute(&mut self, ids: &[WidgetId], axis: Axis) -> bool {
        let before = self.snapshot();
        let applied = distribute_widgets(&mut self.project, ids, axis);
        if applied {
            self.history.push(before);
        }
        applied
    }

    /// Matches widget sizes; returns whether the operation applied.
    pub fn match_size(&mut self, ids: &[WidgetId], what: MatchSize) -> bool {
        let before = self.snapshot();
        let applied = match_widget_size(&mut self.project, ids, what);
        if applied {
            self.history.push(before);
        }
        applied
    }

    /// Returns whether there is something to undo.
    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    /// Returns whether there is something to redo.
    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// Undoes the last change; returns whether anything was undone.
    pub fn undo(&mut self) -> bool {
        let current = self.snapshot();
        match self.history.undo(current) {
            Some(prev) => {
                self.restore(prev);
                true
            }
            None => false,
        }
    }

    /// Redoes the last undone change; returns whether anything was redone.
    pub fn redo(&mut self) -> bool {
        let current = self.snapshot();
        match self.history.redo(current) {
            Some(next) => {
                self.restore(next);
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    fn w(id: u64, x: f32, y: f32, width: f32, height: f32) -> Widget {
        Widget {
            id: WidgetId::new(id),
            kind: WidgetKind::Button,
            pos: pos2(x, y),
            size: vec2(width, height),
            z: id as i32,
            area: DockArea::Free,
            props: WidgetKind::Button.default_props(),
            parent: None,
        }
    }

    fn ids(v: &[u64]) -> Vec<WidgetId> {
        v.iter().map(|&i| WidgetId::new(i)).collect()
    }

    fn project3() -> Project {
        let mut p = Project::default();
        p.widgets.push(w(1, 10.0, 10.0, 40.0, 20.0));
        p.widgets.push(w(2, 100.0, 50.0, 60.0, 30.0));
        p.widgets.push(w(3, 300.0, 200.0, 20.0, 10.0));
        p
    }

    fn pos_of(p: &Project, id: u64) -> Pos2 {
        p.widget(WidgetId::new(id)).unwrap().pos
    }

    fn size_of(p: &Project, id: u64) -> egui::Vec2 {
        p.widget(WidgetId::new(id)).unwrap().size
    }

    #[test]
    fn delete_removes_only_listed() {
        let mut p = project3();
        assert_eq!(delete_widgets(&mut p, &ids(&[1, 3, 99])), 2);
        assert_eq!(p.widgets.len(), 1);
        assert_eq!(p.widgets[0].id, WidgetId::new(2));
        assert_eq!(delete_widgets(&mut p, &ids(&[99])), 0);
    }

    #[test]
    fn duplicate_offsets_and_assigns_ids() {
        let mut p = project3();
        let mut next = 4;
        let new = duplicate_widgets(&mut p, &mut next, &ids(&[2, 1, 99]));
        assert_eq!(new, ids(&[4, 5]));
        assert_eq!(next, 6);
        assert_eq!(p.widgets.len(), 5);
        assert_eq!(pos_of(&p, 4), pos2(120.0, 70.0));
        assert_eq!(pos_of(&p, 5), pos2(30.0, 30.0));
        assert_eq!(p.widget(WidgetId::new(4)).unwrap().z, 4);
        assert_eq!(size_of(&p, 4), vec2(60.0, 30.0));
    }

    #[test]
    fn insert_copy_is_paste() {
        let mut p = project3();
        let mut next = 4;
        let src = p.widgets[0].clone();
        let id = insert_copy(&mut p, &mut next, &src);
        assert_eq!(id, WidgetId::new(4));
        assert_eq!(pos_of(&p, 4), pos2(30.0, 30.0));
    }

    #[test]
    fn spawn_uses_kind_defaults() {
        let mut p = Project::default();
        let mut next = 1;
        let id = spawn_widget(
            &mut p,
            &mut next,
            WidgetKind::Slider,
            pos2(5.0, 6.0),
            DockArea::Top,
        );
        assert_eq!(id, WidgetId::new(1));
        assert_eq!(next, 2);
        let widget = &p.widgets[0];
        assert_eq!(widget.kind, WidgetKind::Slider);
        assert_eq!(widget.pos, pos2(5.0, 6.0));
        assert_eq!(widget.size, WidgetKind::Slider.default_size());
        assert_eq!(widget.props, WidgetKind::Slider.default_props());
        assert_eq!(widget.area, DockArea::Top);
        assert_eq!(widget.z, 1);
    }

    #[test]
    fn align_left_right_top_bottom() {
        let all = ids(&[1, 2, 3]);
        let mut p = project3();
        assert!(align_widgets(&mut p, &all, Align::Left));
        assert!(p.widgets.iter().all(|w| w.pos.x == 10.0));

        let mut p = project3();
        assert!(align_widgets(&mut p, &all, Align::Right));
        // rightmost edge is 320 (widget 3)
        assert_eq!(pos_of(&p, 1).x, 280.0);
        assert_eq!(pos_of(&p, 2).x, 260.0);
        assert_eq!(pos_of(&p, 3).x, 300.0);

        let mut p = project3();
        assert!(align_widgets(&mut p, &all, Align::Top));
        assert!(p.widgets.iter().all(|w| w.pos.y == 10.0));

        let mut p = project3();
        assert!(align_widgets(&mut p, &all, Align::Bottom));
        // bottommost edge is 210 (widget 3)
        assert_eq!(pos_of(&p, 1).y, 190.0);
        assert_eq!(pos_of(&p, 2).y, 180.0);
        assert_eq!(pos_of(&p, 3).y, 200.0);
    }

    #[test]
    fn align_centers() {
        let mut p = project3();
        assert!(align_widgets(
            &mut p,
            &ids(&[1, 2]),
            Align::CenterHorizontal
        ));
        // centers 30 and 130 -> average 80
        assert_eq!(pos_of(&p, 1).x, 60.0);
        assert_eq!(pos_of(&p, 2).x, 50.0);
        assert_eq!(pos_of(&p, 3).x, 300.0);

        let mut p = project3();
        assert!(align_widgets(&mut p, &ids(&[1, 2]), Align::CenterVertical));
        // centers 20 and 65 -> average 42.5
        assert_eq!(pos_of(&p, 1).y, 32.5);
        assert_eq!(pos_of(&p, 2).y, 27.5);
    }

    #[test]
    fn align_needs_two_widgets() {
        let mut p = project3();
        let before = p.clone();
        assert!(!align_widgets(&mut p, &ids(&[1]), Align::Left));
        assert!(!align_widgets(&mut p, &ids(&[1, 99]), Align::Left));
        assert!(!align_widgets(&mut p, &ids(&[1, 1]), Align::Left));
        assert_eq!(p, before);
    }

    #[test]
    fn distribute_horizontal_spreads_evenly() {
        let mut p = project3();
        // x: 10 (w40), 100 (w60), 300 (w20); span 10..320, widths 120, gap 95
        assert!(distribute_widgets(
            &mut p,
            &ids(&[3, 1, 2]),
            Axis::Horizontal
        ));
        assert_eq!(pos_of(&p, 1).x, 10.0);
        assert_eq!(pos_of(&p, 2).x, 145.0);
        assert_eq!(pos_of(&p, 3).x, 300.0);
        // y untouched
        assert_eq!(pos_of(&p, 2).y, 50.0);
    }

    #[test]
    fn distribute_vertical_spreads_evenly() {
        let mut p = project3();
        // y: 10 (h20), 50 (h30), 200 (h10); span 10..210, heights 60, gap 70
        assert!(distribute_widgets(&mut p, &ids(&[1, 2, 3]), Axis::Vertical));
        assert_eq!(pos_of(&p, 1).y, 10.0);
        assert_eq!(pos_of(&p, 2).y, 100.0);
        assert_eq!(pos_of(&p, 3).y, 200.0);
        assert_eq!(pos_of(&p, 2).x, 100.0);
    }

    #[test]
    fn distribute_needs_three_widgets() {
        let mut p = project3();
        let before = p.clone();
        assert!(!distribute_widgets(&mut p, &ids(&[1, 2]), Axis::Horizontal));
        assert!(!distribute_widgets(
            &mut p,
            &ids(&[1, 2, 99]),
            Axis::Vertical
        ));
        assert!(!distribute_widgets(
            &mut p,
            &ids(&[98, 99, 100]),
            Axis::Vertical
        ));
        assert_eq!(p, before);
    }

    #[test]
    fn match_width_and_height_use_first() {
        let mut p = project3();
        assert!(match_widget_size(
            &mut p,
            &ids(&[2, 1, 3]),
            MatchSize::Width
        ));
        assert!(p.widgets.iter().all(|w| w.size.x == 60.0));
        assert_eq!(size_of(&p, 1).y, 20.0);

        let mut p = project3();
        assert!(match_widget_size(&mut p, &ids(&[3, 1]), MatchSize::Height));
        assert_eq!(size_of(&p, 1).y, 10.0);
        assert_eq!(size_of(&p, 3).y, 10.0);
        assert_eq!(size_of(&p, 2).y, 30.0);
        assert_eq!(size_of(&p, 1).x, 40.0);
    }

    #[test]
    fn match_needs_two_widgets() {
        let mut p = project3();
        let before = p.clone();
        assert!(!match_widget_size(&mut p, &ids(&[1]), MatchSize::Width));
        assert_eq!(p, before);
    }

    #[test]
    fn editor_add_undo_redo() {
        let mut e = Editor::new();
        assert!(!e.can_undo());
        let id = e.add_widget(WidgetKind::Label, pos2(1.0, 2.0), DockArea::Free);
        assert_eq!(id, WidgetId::new(1));
        assert_eq!(e.next_id(), 2);
        assert_eq!(e.project().widgets.len(), 1);
        assert!(e.can_undo());

        assert!(e.undo());
        assert!(e.project().widgets.is_empty());
        assert_eq!(e.next_id(), 1);
        assert!(e.can_redo());

        assert!(e.redo());
        assert_eq!(e.project().widgets.len(), 1);
        assert!(!e.redo());
        assert!(e.undo());
        assert!(!e.undo());
    }

    #[test]
    fn editor_delete_and_duplicate_undo() {
        let mut e = Editor::from_project(project3());
        assert_eq!(e.next_id(), 4);
        let new = e.duplicate(&ids(&[1, 2]));
        assert_eq!(new, ids(&[4, 5]));
        assert_eq!(e.project().widgets.len(), 5);

        assert_eq!(e.delete(&ids(&[1])), 1);
        assert_eq!(e.project().widgets.len(), 4);
        assert_eq!(e.delete(&ids(&[99])), 0);

        assert!(e.undo()); // delete
        assert_eq!(e.project().widgets.len(), 5);
        assert!(e.undo()); // duplicate
        assert_eq!(e.project().widgets.len(), 3);
        assert_eq!(e.next_id(), 4);
        assert!(!e.can_undo());
    }

    #[test]
    fn editor_layout_ops_record_history() {
        let mut e = Editor::from_project(project3());
        let all = ids(&[1, 2, 3]);
        assert!(e.align(&all, Align::Left));
        assert!(e.distribute(&all, Axis::Vertical));
        assert!(e.match_size(&all, MatchSize::Width));
        assert!(!e.align(&ids(&[1]), Align::Left));

        assert!(e.undo());
        assert!(e.undo());
        assert!(e.undo());
        assert!(!e.can_undo());
        assert_eq!(*e.project(), project3());
    }

    #[test]
    fn editor_edit_records_only_changes() {
        let mut e = Editor::from_project(project3());
        e.edit(|p| p.widgets[0].props.text = "changed".into());
        assert!(e.can_undo());
        e.edit(|_| {});
        assert!(e.undo());
        assert!(!e.can_undo());
        assert_ne!(e.project().widgets[0].props.text, "changed");
    }

    #[test]
    fn editor_new_action_clears_redo() {
        let mut e = Editor::new();
        e.add_widget(WidgetKind::Label, pos2(0.0, 0.0), DockArea::Free);
        assert!(e.undo());
        assert!(e.can_redo());
        e.add_widget(WidgetKind::Button, pos2(0.0, 0.0), DockArea::Free);
        assert!(!e.can_redo());
    }

    #[test]
    fn editor_json_round_trip_normalizes_ids() {
        let mut p = project3();
        p.widgets[2].id = WidgetId::new(1); // duplicate id
        let json = p.to_json().unwrap();
        let e = Editor::from_json(&json).unwrap();
        let ids: Vec<u64> = e.project().widgets.iter().map(|w| w.id.get()).collect();
        assert_eq!(ids, vec![1, 2, 3]);
        assert_eq!(e.next_id(), 4);
        let again = Editor::from_json(&e.to_json().unwrap()).unwrap();
        assert_eq!(again.project(), e.project());
    }

    #[test]
    fn editor_open_and_save_file() {
        let path = std::env::temp_dir().join(format!("rad_editor_{}.json", std::process::id()));
        let e = Editor::from_project(project3());
        e.save(&path).unwrap();
        let opened = Editor::open(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert_eq!(opened.project(), e.project());
        assert!(Editor::from_json("{").is_err());
    }
}
