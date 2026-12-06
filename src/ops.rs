//! GUI-free operations on a [`crate::project::Project`].
//!
//! The free functions mutate a project given explicit lists of widget ids; they
//! know nothing about selection, the canvas or undo. [`crate::ops::Editor`] bundles a
//! project, its id counter and an undo/redo history so callers without a GUI
//! (such as an MCP server) get the same snapshot semantics as the desktop app.
//!
//! Containers carry their children: deleting or duplicating a container takes its whole subtree,
//! and moving a container (translate, align, distribute) moves everything nested in it by the
//! same delta, because children keep canvas coordinates.

use crate::history::{History, HistorySnapshot};
use crate::project::{Project, ProjectError};
use crate::widget::{DockArea, Widget, WidgetId, WidgetKind, name_problem, next_free_name};
use egui::{Pos2, Vec2};
use std::collections::{HashMap, HashSet};
use std::fmt;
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

/// The positions of the widgets at the indices `idx`.
fn positions(project: &Project, idx: &[usize]) -> Vec<Pos2> {
    idx.iter().map(|&i| project.widgets[i].pos).collect()
}

/// How far each widget at the indices `idx` has moved from the positions `before`.
fn moves_since(project: &Project, idx: &[usize], before: &[Pos2]) -> Vec<(WidgetId, Vec2)> {
    idx.iter()
        .zip(before)
        .map(|(&i, from)| (project.widgets[i].id, project.widgets[i].pos - *from))
        .collect()
}

/// Moves the widgets nested in the widgets of `moved` along with them, each by the delta of its
/// nearest ancestor in `moved`. A widget in `moved` itself is not touched: its position was set
/// by whoever moved it.
fn shift_followers(project: &mut Project, moved: &[(WidgetId, Vec2)]) {
    let parent = project.parent_indices();
    let mut delta_at: Vec<Option<Vec2>> = vec![None; project.widgets.len()];
    for (id, delta) in moved {
        if let Some(i) = project.widgets.iter().position(|w| w.id == *id) {
            delta_at[i] = Some(*delta);
        }
    }
    let shifts: Vec<Option<Vec2>> = (0..project.widgets.len())
        .map(|i| {
            if delta_at[i].is_some() {
                return None;
            }
            let mut current = i;
            while let Some(up) = parent[current] {
                if delta_at[up].is_some() {
                    return delta_at[up];
                }
                current = up;
            }
            None
        })
        .collect();
    for (w, shift) in project.widgets.iter_mut().zip(shifts) {
        if let Some(delta) = shift {
            w.pos += delta;
        }
    }
}

/// Moves the widgets with the given ids by `delta`, and everything nested in them with them
/// (children keep their canvas coordinates relative to the container). A listed widget nested in
/// another listed widget moves once. Returns `false` and changes nothing when `delta` is zero or
/// no widget exists.
pub fn translate_widgets(project: &mut Project, ids: &[WidgetId], delta: Vec2) -> bool {
    if delta == Vec2::ZERO {
        return false;
    }
    let idx = resolve(project, ids);
    if idx.is_empty() {
        return false;
    }
    let moved: Vec<(WidgetId, Vec2)> = idx
        .iter()
        .map(|&i| {
            project.widgets[i].pos += delta;
            (project.widgets[i].id, delta)
        })
        .collect();
    shift_followers(project, &moved);
    true
}

/// Moves the widgets nested in the container `id` by `delta`, leaving the container where it is:
/// for a caller that has moved the container itself. Returns `false` when `delta` is zero or
/// nothing is nested in it.
pub fn translate_descendants(project: &mut Project, id: WidgetId, delta: Vec2) -> bool {
    if delta == Vec2::ZERO {
        return false;
    }
    let nested = project.descendants(id);
    if nested.is_empty() {
        return false;
    }
    translate_widgets(project, &nested, delta)
}

/// Moves the widget `id` to `pos` (canvas coordinates), taking everything nested in it along.
/// Returns `false` and changes nothing when the widget does not exist or is already there.
pub fn move_widget_to(project: &mut Project, id: WidgetId, pos: Pos2) -> bool {
    match project.widget(id) {
        Some(w) => translate_widgets(project, &[id], pos - w.pos),
        None => false,
    }
}

/// Why a widget could not be nested in a container, see [`set_parent`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParentError {
    /// The widget to nest does not exist.
    UnknownWidget(WidgetId),
    /// The container does not exist.
    UnknownParent(WidgetId),
    /// The would-be parent exists but is not a container.
    NotContainer {
        /// The would-be parent.
        parent: WidgetId,
        /// Its kind.
        kind: WidgetKind,
    },
    /// The would-be parent is the widget itself or nested in it.
    Cycle {
        /// The widget to nest.
        widget: WidgetId,
        /// The would-be parent.
        parent: WidgetId,
    },
}

impl fmt::Display for ParentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParentError::UnknownWidget(id) => write!(f, "widget {id} does not exist"),
            ParentError::UnknownParent(id) => write!(f, "parent {id} does not exist"),
            ParentError::NotContainer { parent, kind } => write!(
                f,
                "widget {parent} is a {}, not a container, so it cannot hold children",
                kind.display_name()
            ),
            ParentError::Cycle { widget, parent } => write!(
                f,
                "widget {widget} cannot be nested in {parent}: {parent} is the widget itself or nested in it"
            ),
        }
    }
}

impl std::error::Error for ParentError {}

/// Whether `ancestor` is reached by following the parent links up from `of` (`of` itself does
/// not count). Follows the links as stored, valid or not.
fn is_ancestor(project: &Project, ancestor: WidgetId, of: WidgetId) -> bool {
    let mut current = of;
    for _ in 0..=project.widgets.len() {
        let Some(parent) = project.widget(current).and_then(|w| w.parent) else {
            return false;
        };
        if parent == ancestor {
            return true;
        }
        current = parent;
    }
    false
}

/// The ids of the siblings of `id`, itself included, in list order: the children of its
/// container, or the roots of its dock area.
fn sibling_ids(project: &Project, id: WidgetId) -> Vec<WidgetId> {
    match project.parent_of(id) {
        Some(parent) => project.children(parent.id),
        None => match project.widget(id) {
            Some(w) => project.roots(w.area),
            None => Vec::new(),
        },
    }
    .into_iter()
    .map(|w| w.id)
    .collect()
}

/// Moves the widget `id` in the widgets list so that it is the sibling number `index` (counted
/// without itself; `None` or past the end is the last sibling). The list is left alone when the
/// order of the siblings is already that. Returns whether the list changed.
fn place_among_siblings(project: &mut Project, id: WidgetId, index: Option<usize>) -> bool {
    let siblings = sibling_ids(project, id);
    let others: Vec<WidgetId> = siblings.iter().copied().filter(|s| *s != id).collect();
    let target = index.map_or(others.len(), |i| i.min(others.len()));
    if siblings.iter().position(|s| *s == id) == Some(target) {
        return false;
    }
    let Some(from) = project.widgets.iter().position(|w| w.id == id) else {
        return false;
    };
    let widget = project.widgets.remove(from);
    let position_of =
        |project: &Project, id: WidgetId| project.widgets.iter().position(|w| w.id == id);
    let at = if let Some(next) = others.get(target) {
        position_of(project, *next)
    } else if let Some(last) = others.last() {
        position_of(project, *last).map(|p| p + 1)
    } else {
        // No sibling to go by: right after the container, else at the end.
        widget
            .parent
            .and_then(|parent| position_of(project, parent))
            .map(|p| p + 1)
    }
    .unwrap_or(project.widgets.len());
    project.widgets.insert(at, widget);
    true
}

/// Nests the widget `id` in the container `parent`, or makes it a root with `None`.
///
/// `index` is the position among the new siblings (the children of `parent`, or the roots of the
/// widget's dock area), counted without the widget itself and in list order, which is the order
/// of flow children; `None` or an index past the end makes it the last one. The widget and
/// everything nested in it take the dock area of the new parent; positions are not changed. When
/// the parent and the order of the siblings are already as asked, nothing changes.
///
/// Fails, changing nothing, when the widget or the parent does not exist, the parent is not a
/// container, or the parent is the widget itself or nested in it.
pub fn set_parent(
    project: &mut Project,
    id: WidgetId,
    parent: Option<WidgetId>,
    index: Option<usize>,
) -> Result<(), ParentError> {
    let widget = project.widget(id).ok_or(ParentError::UnknownWidget(id))?;
    let area = match parent {
        None => widget.area,
        Some(parent_id) => {
            let p = project
                .widget(parent_id)
                .ok_or(ParentError::UnknownParent(parent_id))?;
            if !p.kind.is_container() {
                return Err(ParentError::NotContainer {
                    parent: parent_id,
                    kind: p.kind,
                });
            }
            if parent_id == id || is_ancestor(project, id, parent_id) {
                return Err(ParentError::Cycle {
                    widget: id,
                    parent: parent_id,
                });
            }
            p.area
        }
    };
    let subtree = with_descendants(project, &[id]);
    for w in &mut project.widgets {
        if w.id == id {
            w.parent = parent;
        }
        if subtree.contains(&w.id) {
            w.area = area;
        }
    }
    place_among_siblings(project, id, index);
    Ok(())
}

/// The containers the widget `id` can be nested in: every container except the widget itself and
/// the containers nested in it, in list order (the choices of the parent picker of the GUI; the
/// widget can also be made a root). Empty when the widget does not exist.
pub fn parent_candidates(project: &Project, id: WidgetId) -> Vec<WidgetId> {
    if project.widget(id).is_none() {
        return Vec::new();
    }
    project
        .widgets
        .iter()
        .filter(|w| w.kind.is_container() && w.id != id && !is_ancestor(project, id, w.id))
        .map(|w| w.id)
        .collect()
}

/// The place of the widget `id` among its siblings (the children of its container, or the roots
/// of its dock area, in list order): its index and how many siblings there are, itself included.
/// `None` when the widget does not exist.
pub fn sibling_position(project: &Project, id: WidgetId) -> Option<(usize, usize)> {
    let siblings = sibling_ids(project, id);
    let at = siblings.iter().position(|s| *s == id)?;
    Some((at, siblings.len()))
}

/// Moves the widget `id` by `delta` places among its siblings (the children of its container,
/// or the roots of its dock area): negative towards the first, positive towards the last, stopping
/// at the ends. The order of the children of a flow container is the order of the list, so this
/// moves a flow child. Returns `false` and changes nothing when the widget does not exist or is
/// already at that end.
pub fn move_among_siblings(project: &mut Project, id: WidgetId, delta: isize) -> bool {
    let siblings = sibling_ids(project, id);
    let Some(current) = siblings.iter().position(|s| *s == id) else {
        return false;
    };
    let last = siblings.len() as isize - 1;
    let target = (current as isize).saturating_add(delta).clamp(0, last) as usize;
    target != current && place_among_siblings(project, id, Some(target))
}

/// Moves the widget `id` to the dock area `area`, with everything nested in it. A widget nested
/// in a container of another area leaves the container (a child lies in the area of its parent).
/// Returns whether anything changed.
pub fn set_area(project: &mut Project, id: WidgetId, area: DockArea) -> bool {
    if project.widget(id).is_none() {
        return false;
    }
    let leaves_parent = project.parent_of(id).is_some_and(|p| p.area != area);
    let subtree = with_descendants(project, &[id]);
    let mut changed = false;
    for w in &mut project.widgets {
        if subtree.contains(&w.id) && w.area != area {
            w.area = area;
            changed = true;
        }
        if leaves_parent && w.id == id {
            w.parent = None;
            changed = true;
        }
    }
    changed
}

/// Where [`drop_widget`] puts a dropped widget when the drop has to place it: the dock area and
/// the position of its top-left corner, relative to the content origin of that area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropPlacement {
    /// The dock area of the drop location; a drop into a container uses the area of the container.
    pub area: DockArea,
    /// Where the corner of the widget goes when the drop places it from the pointer, in the
    /// coordinates its new parent (or the area) gives to `pos`.
    pub pos: Pos2,
    /// What is added to the position of a widget placed by x/y that keeps its place on the screen
    /// but changes the coordinates of its `pos`: the frame of its new parent less that of its old
    /// one (a container that a flow places draws its children at its own place, not at its `pos`).
    /// Zero for a widget that stays in its container.
    pub shift: Vec2,
    /// The room of the dock area (its size from the content origin): a placed widget stays inside.
    pub bounds: Vec2,
}

/// `pos` moved to keep a widget of `size` inside `bounds`, none left of or above the origin.
pub fn clamp_pos(pos: Pos2, size: Vec2, bounds: Vec2) -> Pos2 {
    Pos2::new(
        pos.x.clamp(0.0, (bounds.x - size.x).max(0.0)),
        pos.y.clamp(0.0, (bounds.y - size.y).max(0.0)),
    )
}

/// Whether two dock areas are the same surface: a panel is its own, and the central canvas holds
/// both Center and Free.
fn same_surface(a: DockArea, b: DockArea) -> bool {
    let canvas = |area: DockArea| matches!(area, DockArea::Center | DockArea::Free);
    a == b || (canvas(a) && canvas(b))
}

/// Drops the widget `id` (a GUI drag): nests it in `container` at the position `slot` among its
/// children (see [`set_parent`]; `None` is the last one), or, with `container` `None`, takes it
/// out of its container and into the dock area of `placement`.
///
/// A widget keeps its position (a widget placed by x/y has the one the drag gave it, moved by
/// `placement.shift` when the coordinates of its new parent differ), except that the position of
/// `placement` is used (the widget and everything nested in it move there) when the old place
/// meant nothing, because the widget was a child in a flow, or when the drop moves it to another
/// dock panel. A widget that is moved stays inside `placement.bounds`. A drop into a flow
/// container places nothing by x/y, so it never moves the widget. Dropping onto the container that
/// already holds the widget, placed by x/y, or a root onto the canvas, changes neither the parent nor the
/// order of the list; in a flow container the widget goes to `slot`.
///
/// Returns whether the project changed (an unchanged drop is no undo step). Fails, changing
/// nothing, as [`set_parent`] does.
pub fn drop_widget(
    project: &mut Project,
    id: WidgetId,
    container: Option<WidgetId>,
    slot: Option<usize>,
    placement: DropPlacement,
) -> Result<bool, ParentError> {
    let widget = project.widget(id).ok_or(ParentError::UnknownWidget(id))?;
    let old_area = widget.area;
    let parent = project.parent_of(id);
    let was_in_flow = parent.is_some_and(Widget::places_children_in_flow);
    let current = parent.map(|p| p.id);
    let stays_in_container = match container {
        Some(c) => {
            current == Some(c)
                && project
                    .widget(c)
                    .is_some_and(|p| !p.places_children_in_flow())
        }
        None => current.is_none(),
    };
    let before = project.clone();
    if !stays_in_container {
        set_parent(project, id, container, slot)?;
    }
    if container.is_none() && !same_surface(old_area, placement.area) {
        set_area(project, id, placement.area);
    }
    let new_area = project.widget(id).map_or(old_area, |w| w.area);
    let into_flow = container
        .and_then(|c| project.widget(c))
        .is_some_and(Widget::places_children_in_flow);
    if !into_flow && let Some(w) = project.widget(id) {
        let target = if was_in_flow || !same_surface(old_area, new_area) {
            Some(placement.pos)
        } else if placement.shift != Vec2::ZERO {
            Some(w.pos + placement.shift)
        } else {
            None
        };
        if let Some(target) = target {
            // A filled axis ends at the far edge wherever the widget lies: only its minimum
            // size has to stay inside.
            let at = clamp_pos(
                target,
                w.filled_size(crate::canvas::MIN_WIDGET_SIZE),
                placement.bounds,
            );
            move_widget_to(project, id, at);
        }
    }
    Ok(*project != before)
}

/// `ids` (unknown ones skipped) and every widget nested in them.
fn with_descendants(project: &Project, ids: &[WidgetId]) -> HashSet<WidgetId> {
    let mut set = HashSet::new();
    for id in ids {
        if project.widget(*id).is_some() {
            set.insert(*id);
            set.extend(project.descendants(*id));
        }
    }
    set
}

/// The widgets of `ids` that exist and are not nested in another widget of `ids`, in `ids` order
/// without repeats: what an operation that carries subtrees acts on.
pub fn outermost(project: &Project, ids: &[WidgetId]) -> Vec<WidgetId> {
    let mut covered = HashSet::new();
    for id in ids {
        covered.extend(project.descendants(*id));
    }
    let mut out = Vec::new();
    for id in ids {
        if project.widget(*id).is_some() && !covered.contains(id) && !out.contains(id) {
            out.push(*id);
        }
    }
    out
}

/// Removes the widgets with the given ids and everything nested in them. Returns how many
/// widgets were removed, descendants included.
pub fn delete_widgets(project: &mut Project, ids: &[WidgetId]) -> usize {
    let doomed = with_descendants(project, ids);
    let before = project.widgets.len();
    project.widgets.retain(|w| !doomed.contains(&w.id));
    // A link to a removed widget that never counted as nesting (another area, say) must not
    // dangle.
    for w in &mut project.widgets {
        if w.parent.is_some_and(|p| doomed.contains(&p)) {
            w.parent = None;
        }
    }
    before - project.widgets.len()
}

/// Appends a copy of `widget` with a fresh id taken from `next_id`.
///
/// The copy is offset by [`DUPLICATE_OFFSET`] and gets its id as z-order. Used
/// for both duplicate and paste. The copy stays in the container of the original; a parent that
/// no longer exists, or is no longer a container of the same dock area, is dropped.
pub fn insert_copy(project: &mut Project, next_id: &mut u64, widget: &Widget) -> WidgetId {
    let new_id = WidgetId::new(*next_id);
    *next_id += 1;
    let mut copy = widget.clone();
    copy.id = new_id;
    copy.z = new_id.as_z();
    copy.pos.x += DUPLICATE_OFFSET;
    copy.pos.y += DUPLICATE_OFFSET;
    // The copy stays in its container while that is a container of the same area.
    copy.parent = copy.parent.filter(|p| {
        project
            .widget(*p)
            .is_some_and(|parent| parent.kind.is_container() && parent.area == copy.area)
    });
    project.widgets.push(copy);
    free_copied_names(project, &[new_id]);
    new_id
}

/// Duplicates the widgets with the given ids and everything nested in them (unknown ids are
/// skipped, and a widget listed together with one of its ancestors is copied with the ancestor).
///
/// Every copy gets a fresh id and is offset by [`DUPLICATE_OFFSET`], so the children stay where
/// they were in their copied container. The copy of a listed widget stays in the container of the
/// original; the copies of its descendants are nested in the copies. Returns the ids of the
/// copies of the listed widgets, in the order of `ids`.
pub fn duplicate_widgets(
    project: &mut Project,
    next_id: &mut u64,
    ids: &[WidgetId],
) -> Vec<WidgetId> {
    outermost(project, ids)
        .into_iter()
        .map(|id| copy_subtree(project, next_id, id))
        .collect()
}

/// Appends a copy of the widget `root` and of its descendants; returns the id of the copy of
/// `root`.
fn copy_subtree(project: &mut Project, next_id: &mut u64, root: WidgetId) -> WidgetId {
    let copies = insert_subtree(project, next_id, &subtree_widgets(project, root));
    free_copied_names(project, &copies);
    copies[0]
}

/// Clones of the widget `id` and of every widget nested in it: the widget first, then its
/// descendants with the children of each container in list order. Empty when the widget does not
/// exist. This is what a clipboard keeps of a copied container, see [`paste_widgets`].
pub fn subtree_widgets(project: &Project, id: WidgetId) -> Vec<Widget> {
    let Some(root) = project.widget(id) else {
        return Vec::new();
    };
    let mut members = vec![root.clone()];
    members.extend(
        project
            .descendants(id)
            .into_iter()
            .filter_map(|descendant| project.widget(descendant).cloned()),
    );
    members
}

/// Appends copies of `members`, a widget followed by its descendants (see [`subtree_widgets`]),
/// with fresh ids; returns the ids of the copies in the order of `members` (the copy of the first
/// one first). The copies of the descendants are nested in the copies; the first one keeps its
/// `parent` as it is. The copies keep the Typed names of the originals: see [`free_copied_names`].
fn insert_subtree(project: &mut Project, next_id: &mut u64, members: &[Widget]) -> Vec<WidgetId> {
    let root = members[0].id;
    // Ids are given out in paint order, so the copies keep the z order of the originals (a copy's
    // z is its id).
    let mut by_z: Vec<&Widget> = members[1..].iter().collect();
    by_z.sort_by_key(|w| w.z);
    let mut new_ids = HashMap::new();
    for old in std::iter::once(root).chain(by_z.into_iter().map(|w| w.id)) {
        new_ids.insert(old, WidgetId::new(*next_id));
        *next_id += 1;
    }
    let mut copies = Vec::with_capacity(members.len());
    for original in members {
        let mut copy = original.clone();
        copy.id = new_ids[&original.id];
        copy.z = copy.id.as_z();
        copy.pos.x += DUPLICATE_OFFSET;
        copy.pos.y += DUPLICATE_OFFSET;
        if original.id != root {
            copy.parent = copy.parent.map(|p| new_ids.get(&p).copied().unwrap_or(p));
        }
        copies.push(copy.id);
        project.widgets.push(copy);
    }
    copies
}

/// Gives each of the widgets `copies` that carries a Typed name (copied from its original) a
/// free one: the name itself when no other widget has it as its Name, otherwise the next free
/// suffix ([`next_free_name`]: `ok` gives `ok_2`, `ok_2` gives `ok_3`). Copies of widgets with an
/// Auto name stay Auto. The copies are handled in list order, each seeing the names given before.
fn free_copied_names(project: &mut Project, copies: &[WidgetId]) {
    let copy_set: HashSet<WidgetId> = copies.iter().copied().collect();
    // The Typed names of the copies, taken off while the Names of the other widgets are gathered.
    let mut typed = Vec::new();
    for w in &mut project.widgets {
        if copy_set.contains(&w.id)
            && let Some(name) = w.name.take()
        {
            typed.push((w.id, name));
        }
    }
    if typed.is_empty() {
        return;
    }
    let mut taken: HashSet<String> = project
        .widgets
        .iter()
        .zip(project.names())
        .filter(|(w, _)| !copy_set.contains(&w.id))
        .map(|(_, name)| name)
        .collect();
    for (id, name) in typed {
        let free = next_free_name(&name, |candidate| taken.contains(candidate));
        taken.insert(free.clone());
        if let Some(w) = project.widget_mut(id) {
            w.name = Some(free);
        }
    }
}

/// Gives the widget `id` the Typed name `name`, or, with `None` or an empty name, takes its Typed
/// name away so it has an Auto name again (see [`Project::names`]).
///
/// Refuses, changing nothing, an unknown id, a name that is not valid ([`name_problem`]) and a
/// name that is already the Name of another widget, Typed or Auto. Giving a widget the Name it
/// already has (even its own Auto name, which makes it Typed) is fine.
pub fn rename_widget(
    project: &mut Project,
    id: WidgetId,
    name: Option<String>,
) -> Result<(), String> {
    let Some(at) = project.widgets.iter().position(|w| w.id == id) else {
        return Err(format!("no widget has id {id}"));
    };
    let name = name.filter(|name| !name.is_empty());
    if let Some(name) = &name {
        if let Some(problem) = name_problem(name) {
            return Err(format!("invalid name: {problem}"));
        }
        let names = project.names();
        if let Some(other) = (0..names.len()).find(|&i| i != at && names[i] == *name) {
            let w = &project.widgets[other];
            return Err(format!(
                "the name `{name}` is already used by widget {} ({})",
                w.id,
                w.kind.display_name()
            ));
        }
    }
    project.widgets[at].name = name;
    Ok(())
}

/// Pastes what a clipboard kept of a widget and of everything nested in it (see
/// [`subtree_widgets`]; the first widget is the one copied): fresh ids, all offset by
/// [`DUPLICATE_OFFSET`], the copies of the descendants nested in the copy of the first. The copy of
/// the first one stays in the container of the original while that exists, is a container and lies
/// in the same dock area; otherwise it is a root. Returns the id of the copy, `None` for an empty
/// list.
pub fn paste_widgets(
    project: &mut Project,
    next_id: &mut u64,
    widgets: &[Widget],
) -> Option<WidgetId> {
    let first = widgets.first()?;
    let copies = insert_subtree(project, next_id, widgets);
    let new_id = copies[0];
    let parent = first.parent.filter(|p| {
        project
            .widget(*p)
            .is_some_and(|parent| parent.kind.is_container() && parent.area == first.area)
    });
    if let Some(copy) = project.widget_mut(new_id) {
        copy.parent = parent;
    }
    free_copied_names(project, &copies);
    Some(new_id)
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
        name: None,
    });
    id
}

/// A widget placed by the flow of its container, which the layout operations cannot move or size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlowChild {
    /// The widget.
    pub widget: WidgetId,
    /// The container whose flow places it.
    pub container: WidgetId,
    /// The kind of the container.
    pub container_kind: WidgetKind,
}

impl fmt::Display for FlowChild {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "widget {} is a child of {} {}, which places its children in a flow, in list order, \
             so its position and size come from the layout and not from x/y or size",
            self.widget,
            self.container_kind.display_name(),
            self.container
        )?;
        if self.container_kind.is_layout() {
            Ok(())
        } else {
            write!(
                f,
                " (set its `flow` prop to false to place children by x/y)"
            )
        }
    }
}

/// The widgets of `ids` (each once, in `ids` order; unknown ids skipped) that are children of a
/// container that places its children in a flow (see
/// [`Widget::places_children_in_flow`]). Align, distribute and match size refuse them: their x/y
/// and size do not decide where they are drawn.
pub fn flow_children(project: &Project, ids: &[WidgetId]) -> Vec<FlowChild> {
    let parents = project.parent_indices();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for id in ids {
        let Some(i) = project.widgets.iter().position(|w| w.id == *id) else {
            continue;
        };
        if !seen.insert(*id) {
            continue;
        }
        let Some(parent) = parents[i].map(|p| &project.widgets[p]) else {
            continue;
        };
        if parent.places_children_in_flow() {
            out.push(FlowChild {
                widget: *id,
                container: parent.id,
                container_kind: parent.kind,
            });
        }
    }
    out
}

/// The refusal of a layout operation (`operation` is what it does, for example "align") when some
/// of `ids` are children of a flow container: a message that names the first one, or `None` when
/// the operation may go ahead.
pub fn flow_child_refusal(project: &Project, ids: &[WidgetId], operation: &str) -> Option<String> {
    let found = flow_children(project, ids);
    let first = found.first()?;
    let more = match found.len() {
        1 => String::new(),
        n => format!(" ({} more in the selection)", n - 1),
    };
    Some(format!(
        "cannot {operation}: {first}{more}; nothing was changed"
    ))
}

/// Aligns the widgets with the given ids. A container takes everything nested in it along (a
/// widget nested in an aligned container but not listed itself moves with its nearest listed
/// ancestor).
///
/// Needs at least two existing widgets, none of them a child of a flow container (see
/// [`flow_children`]); returns `false` and changes nothing otherwise.
pub fn align_widgets(project: &mut Project, ids: &[WidgetId], how: Align) -> bool {
    let idx = resolve(project, ids);
    if idx.len() < 2 || !flow_children(project, ids).is_empty() {
        return false;
    }
    let before = positions(project, &idx);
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
    shift_followers(project, &moves_since(project, &idx, &before));
    true
}

/// Spreads the widgets with the given ids evenly between the outermost two. A container takes
/// everything nested in it along, as in [`align_widgets`].
///
/// Needs at least three existing widgets, none of them a child of a flow container (see
/// [`flow_children`]); returns `false` and changes nothing otherwise.
pub fn distribute_widgets(project: &mut Project, ids: &[WidgetId], axis: Axis) -> bool {
    let idx = resolve(project, ids);
    if idx.len() < 3 || !flow_children(project, ids).is_empty() {
        return false;
    }
    let before = positions(project, &idx);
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
    shift_followers(project, &moves_since(project, &idx, &before));
    true
}

/// Gives all widgets with the given ids the width or height of the first one.
///
/// Needs at least two existing widgets, none of them a child of a flow container (see
/// [`flow_children`]); returns `false` and changes nothing otherwise.
pub fn match_widget_size(project: &mut Project, ids: &[WidgetId], what: MatchSize) -> bool {
    let idx = resolve(project, ids);
    if idx.len() < 2 || !flow_children(project, ids).is_empty() {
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

/// Fit to parent: places each widget of `ids` at the content origin of its parent and gives it
/// the content size, once (unlike Fill, which keeps following the parent). The parent's content is
/// [`Widget::content_rect_in`] its rect as drawn ([`Project::effective_rects`], so a filled parent
/// counts at its drawn size); a root fills its dock area, from `(0, 0)` to `room(area)` (the Canvas
/// for Center and Free, see [`Project::canvas_room`]). Everything nested in a fitted container
/// moves with it (children keep canvas coordinates). Outer widgets are fitted before the widgets
/// nested in them. Unknown ids are skipped.
///
/// Refused, with a message and nothing changed, when one of the widgets is a child of a flow
/// container (its place is its order, see [`flow_children`]), or a root of an area whose room is
/// not known. Returns how many widgets were fitted.
pub fn fit_to_parent(
    project: &mut Project,
    ids: &[WidgetId],
    room: impl Fn(DockArea) -> Option<Vec2>,
) -> Result<usize, String> {
    if let Some(refusal) = flow_child_refusal(project, ids, "fit to parent") {
        return Err(refusal);
    }
    let wanted: HashSet<WidgetId> = ids.iter().copied().collect();
    let parents = project.parent_indices();
    // Outer widgets first: a container comes before its children in the draw order.
    let order: Vec<usize> = project
        .draw_order()
        .into_iter()
        .filter(|&i| wanted.contains(&project.widgets[i].id))
        .collect();
    for &i in &order {
        let w = &project.widgets[i];
        if parents[i].is_none() && room(w.area).is_none() {
            return Err(format!(
                "cannot fit to parent: the size of the {:?} dock panel of widget {} is not known (is the panel shown?); nothing was changed",
                w.area, w.id
            ));
        }
    }
    for &i in &order {
        let content = match parents[i] {
            Some(p) => {
                let rects = project.effective_rects(&room);
                project.widgets[p].content_rect_in(rects[p])
            }
            None => {
                let size = room(project.widgets[i].area).unwrap_or_default();
                egui::Rect::from_min_size(Pos2::ZERO, size)
            }
        };
        let w = &mut project.widgets[i];
        let moved = content.min - w.pos;
        w.pos = content.min;
        w.size = content.size().max(Vec2::splat(1.0));
        let id = w.id;
        translate_descendants(project, id, moved);
    }
    Ok(order.len())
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

    /// Runs an edit that allocates widget ids (from the id counter it is given) and may fail.
    ///
    /// All or nothing: on `Err` the project and the id counter are put back and nothing is
    /// recorded; on `Ok` the whole edit is one undo step, if it changed anything.
    pub fn try_edit<R, E>(
        &mut self,
        f: impl FnOnce(&mut Project, &mut u64) -> Result<R, E>,
    ) -> Result<R, E> {
        let before = self.snapshot();
        match f(&mut self.project, &mut self.next_id) {
            Ok(out) => {
                if self.project != before.project {
                    self.history.push(before);
                }
                Ok(out)
            }
            Err(e) => {
                self.restore(before);
                Err(e)
            }
        }
    }

    /// Adds a widget of `kind` with default size and properties at `pos`.
    pub fn add_widget(&mut self, kind: WidgetKind, pos: Pos2, area: DockArea) -> WidgetId {
        let before = self.snapshot();
        let id = spawn_widget(&mut self.project, &mut self.next_id, kind, pos, area);
        self.history.push(before);
        id
    }

    /// Deletes widgets and everything nested in them; returns how many were removed.
    pub fn delete(&mut self, ids: &[WidgetId]) -> usize {
        let before = self.snapshot();
        let removed = delete_widgets(&mut self.project, ids);
        if removed > 0 {
            self.history.push(before);
        }
        removed
    }

    /// Duplicates widgets with everything nested in them; returns the ids of the copies of the
    /// given widgets.
    pub fn duplicate(&mut self, ids: &[WidgetId]) -> Vec<WidgetId> {
        let before = self.snapshot();
        let new_ids = duplicate_widgets(&mut self.project, &mut self.next_id, ids);
        if !new_ids.is_empty() {
            self.history.push(before);
        }
        new_ids
    }

    /// Moves widgets (and everything nested in them) by `delta`; returns whether anything moved.
    pub fn translate(&mut self, ids: &[WidgetId], delta: Vec2) -> bool {
        let before = self.snapshot();
        let applied = translate_widgets(&mut self.project, ids, delta);
        if applied {
            self.history.push(before);
        }
        applied
    }

    /// Moves a widget (and everything nested in it) to `pos`; returns whether anything moved.
    pub fn move_to(&mut self, id: WidgetId, pos: Pos2) -> bool {
        let before = self.snapshot();
        let applied = move_widget_to(&mut self.project, id, pos);
        if applied {
            self.history.push(before);
        }
        applied
    }

    /// Nests a widget in a container, or makes it a root with `None`; see [`set_parent`]. Nothing
    /// is recorded when it fails or changes nothing.
    pub fn set_parent(
        &mut self,
        id: WidgetId,
        parent: Option<WidgetId>,
        index: Option<usize>,
    ) -> Result<(), ParentError> {
        let before = self.snapshot();
        set_parent(&mut self.project, id, parent, index)?;
        if self.project != before.project {
            self.history.push(before);
        }
        Ok(())
    }

    /// Gives a widget a Typed name, or with `None` (or an empty name) an Auto name again; see
    /// [`rename_widget`]. One undo step when it changes anything; nothing is recorded when it is
    /// refused.
    pub fn rename(&mut self, id: WidgetId, name: Option<String>) -> Result<(), String> {
        let before = self.snapshot();
        rename_widget(&mut self.project, id, name)?;
        if self.project != before.project {
            self.history.push(before);
        }
        Ok(())
    }

    /// Moves a widget among its siblings; see [`move_among_siblings`]. Returns whether it moved.
    pub fn move_among_siblings(&mut self, id: WidgetId, delta: isize) -> bool {
        let before = self.snapshot();
        let applied = move_among_siblings(&mut self.project, id, delta);
        if applied {
            self.history.push(before);
        }
        applied
    }

    /// Moves a widget, with everything nested in it, to a dock area; see [`set_area`]. Returns
    /// whether anything changed.
    pub fn set_area(&mut self, id: WidgetId, area: DockArea) -> bool {
        let before = self.snapshot();
        let applied = set_area(&mut self.project, id, area);
        if applied {
            self.history.push(before);
        }
        applied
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
            name: None,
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

    /// A widget of `kind` at `pos`, 40 by 20, nested in `parent`, in the Free area. A container
    /// places its children absolutely (`flow` off).
    fn node(id: u64, kind: WidgetKind, pos: (f32, f32), parent: Option<u64>) -> Widget {
        let mut props = kind.default_props();
        props.flow = false;
        Widget {
            id: WidgetId::new(id),
            kind,
            pos: pos2(pos.0, pos.1),
            size: vec2(40.0, 20.0),
            z: id as i32,
            area: DockArea::Free,
            props,
            parent: parent.map(WidgetId::new),
            name: None,
        }
    }

    /// 1 Group at (100, 100) > [2 Button (110, 110), 3 Window (150, 150) > 4 Label (160, 160),
    /// 5 Label (120, 130)]; 6 Group at (300, 100) > 7 Label (310, 110); 8 Label (500, 50).
    fn nested() -> Project {
        Project {
            widgets: vec![
                node(1, WidgetKind::Group, (100.0, 100.0), None),
                node(2, WidgetKind::Button, (110.0, 110.0), Some(1)),
                node(3, WidgetKind::Window, (150.0, 150.0), Some(1)),
                node(4, WidgetKind::Label, (160.0, 160.0), Some(3)),
                node(5, WidgetKind::Label, (120.0, 130.0), Some(1)),
                node(6, WidgetKind::Group, (300.0, 100.0), None),
                node(7, WidgetKind::Label, (310.0, 110.0), Some(6)),
                node(8, WidgetKind::Label, (500.0, 50.0), None),
            ],
            ..Project::default()
        }
    }

    fn id_list(p: &Project) -> Vec<u64> {
        p.widgets.iter().map(|w| w.id.get()).collect()
    }

    fn parent_of(p: &Project, id: u64) -> Option<u64> {
        p.widget(WidgetId::new(id))
            .unwrap()
            .parent
            .map(|parent| parent.get())
    }

    #[test]
    fn delete_removes_the_whole_subtree() {
        let mut p = nested();
        // The Group, its Window and everything nested: 1, 2, 3, 4, 5.
        assert_eq!(delete_widgets(&mut p, &ids(&[1])), 5);
        assert_eq!(id_list(&p), vec![6, 7, 8]);
        assert!(p.parent_problems().is_empty());

        // A nested widget alone leaves its container and its siblings.
        let mut p = nested();
        assert_eq!(delete_widgets(&mut p, &ids(&[3])), 2);
        assert_eq!(id_list(&p), vec![1, 2, 5, 6, 7, 8]);

        // A widget listed with an ancestor is counted once.
        let mut p = nested();
        assert_eq!(delete_widgets(&mut p, &ids(&[4, 1, 99, 1])), 5);
        assert_eq!(id_list(&p), vec![6, 7, 8]);

        // A link to a deleted widget that never counted as nesting does not dangle.
        let mut p = nested();
        p.widgets[7].parent = Some(WidgetId::new(1)); // widget 8, a Label in the same area
        p.widgets[7].area = DockArea::Top; // another area: not nested in 1
        assert_eq!(delete_widgets(&mut p, &ids(&[1])), 5);
        assert_eq!(p.widget(WidgetId::new(8)).unwrap().parent, None);
        assert!(p.parent_problems().is_empty());
    }

    #[test]
    fn duplicate_copies_the_subtree_with_new_ids_and_parent_links() {
        let mut p = nested();
        let mut next = 9;
        let new = duplicate_widgets(&mut p, &mut next, &ids(&[1]));
        assert_eq!(new, ids(&[9]));
        assert_eq!(next, 14);
        assert_eq!(p.widgets.len(), 8 + 5);
        // The copy of the container comes first, then its descendants, children in list order.
        assert_eq!(id_list(&p)[8..], [9, 10, 11, 12, 13]);
        // Ids follow the paint order (z is the id); the list follows the list order of the
        // originals: 2, 3, 4, 5 -> children of 1 in list order 2, 3, 5.
        let copy = |id: u64| p.widget(WidgetId::new(id)).unwrap();
        assert_eq!(copy(9).kind, WidgetKind::Group);
        assert_eq!(copy(10).kind, WidgetKind::Button);
        assert_eq!(copy(11).kind, WidgetKind::Window);
        assert_eq!(copy(12).kind, WidgetKind::Label); // 4, the Window's child
        assert_eq!(copy(13).kind, WidgetKind::Label); // 5
        // Parent links point into the copy, never at the originals.
        assert_eq!(parent_of(&p, 9), None);
        assert_eq!(parent_of(&p, 10), Some(9));
        assert_eq!(parent_of(&p, 11), Some(9));
        assert_eq!(parent_of(&p, 12), Some(11));
        assert_eq!(parent_of(&p, 13), Some(9));
        // The originals are untouched.
        assert_eq!(parent_of(&p, 2), Some(1));
        assert_eq!(parent_of(&p, 4), Some(3));
        // Every widget of the copy moved by the duplicate offset, so the children are still
        // where they were in their container; z is the new id.
        for (old, new) in [(1, 9), (2, 10), (3, 11), (4, 12), (5, 13)] {
            let (old, new) = (copy(old), copy(new));
            assert_eq!(new.pos, old.pos + vec2(DUPLICATE_OFFSET, DUPLICATE_OFFSET));
            assert_eq!(new.size, old.size);
            assert_eq!(new.z, new.id.as_z());
        }
        assert!(p.parent_problems().is_empty());
    }

    #[test]
    fn duplicate_keeps_the_z_order_of_the_children() {
        let mut p = nested();
        // The Button is painted above the Label in the original: z 40 against 5.
        p.widgets[1].z = 40;
        let mut next = 9;
        duplicate_widgets(&mut p, &mut next, &ids(&[1]));
        let z_of = |kind: WidgetKind| {
            p.widgets
                .iter()
                .filter(|w| w.id.get() > 8 && w.kind == kind && w.parent.is_some())
                .map(|w| w.z)
                .next()
                .unwrap()
        };
        assert!(z_of(WidgetKind::Button) > z_of(WidgetKind::Label));
    }

    #[test]
    fn duplicate_of_a_child_stays_in_its_container() {
        let mut p = nested();
        let mut next = 9;
        let new = duplicate_widgets(&mut p, &mut next, &ids(&[5]));
        assert_eq!(new, ids(&[9]));
        assert_eq!(parent_of(&p, 9), Some(1));
        assert_eq!(p.widget(WidgetId::new(9)).unwrap().area, DockArea::Free);
        assert_eq!(p.children(WidgetId::new(1)).len(), 4);
    }

    #[test]
    fn duplicate_copies_a_widget_once_when_its_container_is_listed() {
        let mut p = nested();
        let mut next = 9;
        // The Label (4) and the Group (1) that holds it: the Label comes with the Group only.
        let new = duplicate_widgets(&mut p, &mut next, &ids(&[4, 1, 8]));
        assert_eq!(new, ids(&[9, 14]));
        assert_eq!(p.widgets.len(), 8 + 5 + 1);
        assert_eq!(parent_of(&p, 14), None);
    }

    #[test]
    fn paste_drops_a_parent_that_is_gone_or_in_another_area() {
        let mut p = nested();
        let clipboard = p.widgets[3].clone(); // 4, in the Window 3
        delete_widgets(&mut p, &ids(&[1]));
        let mut next = 9;
        let id = insert_copy(&mut p, &mut next, &clipboard);
        assert_eq!(p.widget(id).unwrap().parent, None);
        // A parent that still exists is kept.
        let mut p = nested();
        let id = insert_copy(&mut p, &mut next, &clipboard);
        assert_eq!(p.widget(id).unwrap().parent, Some(WidgetId::new(3)));
        // The container moved to another area since the copy: the paste is a root there.
        let mut p = nested();
        set_area(&mut p, WidgetId::new(3), DockArea::Left);
        let mut stale = clipboard.clone();
        stale.area = DockArea::Free;
        let id = insert_copy(&mut p, &mut next, &stale);
        assert_eq!(p.widget(id).unwrap().parent, None);
        assert!(p.parent_problems().is_empty());
    }

    fn pos_at(p: &Project, id: u64) -> Pos2 {
        p.widget(WidgetId::new(id)).unwrap().pos
    }

    #[test]
    fn translate_moves_a_container_with_its_descendants() {
        let mut p = nested();
        assert!(translate_widgets(&mut p, &ids(&[1]), vec2(10.0, -5.0)));
        for (id, (x, y)) in [
            (1, (110.0, 95.0)),
            (2, (120.0, 105.0)),
            (3, (160.0, 145.0)),
            (4, (170.0, 155.0)),
            (5, (130.0, 125.0)),
            // Everything else stays.
            (6, (300.0, 100.0)),
            (7, (310.0, 110.0)),
            (8, (500.0, 50.0)),
        ] {
            assert_eq!(pos_at(&p, id), pos2(x, y), "widget {id}");
        }
        // A widget listed together with its container moves once.
        let mut p = nested();
        assert!(translate_widgets(&mut p, &ids(&[4, 1, 3]), vec2(1.0, 2.0)));
        assert_eq!(pos_at(&p, 4), pos2(161.0, 162.0));
        assert_eq!(pos_at(&p, 3), pos2(151.0, 152.0));
        assert_eq!(pos_at(&p, 2), pos2(111.0, 112.0));
        // Nothing to do: no change, no success.
        let before = p.clone();
        assert!(!translate_widgets(&mut p, &ids(&[1]), Vec2::ZERO));
        assert!(!translate_widgets(&mut p, &ids(&[98, 99]), vec2(1.0, 1.0)));
        assert_eq!(p, before);
    }

    #[test]
    fn move_to_and_translate_descendants() {
        let mut p = nested();
        assert!(move_widget_to(&mut p, WidgetId::new(3), pos2(0.0, 0.0)));
        assert_eq!(pos_at(&p, 3), pos2(0.0, 0.0));
        assert_eq!(pos_at(&p, 4), pos2(10.0, 10.0));
        assert_eq!(pos_at(&p, 1), pos2(100.0, 100.0));
        // Already there, or no such widget.
        assert!(!move_widget_to(&mut p, WidgetId::new(3), pos2(0.0, 0.0)));
        assert!(!move_widget_to(&mut p, WidgetId::new(99), pos2(0.0, 0.0)));

        // Only what is nested follows when the container was moved by hand.
        let mut p = nested();
        assert!(translate_descendants(
            &mut p,
            WidgetId::new(1),
            vec2(5.0, 5.0)
        ));
        assert_eq!(pos_at(&p, 1), pos2(100.0, 100.0));
        assert_eq!(pos_at(&p, 4), pos2(165.0, 165.0));
        assert!(!translate_descendants(
            &mut p,
            WidgetId::new(8),
            vec2(5.0, 5.0)
        ));
    }

    #[test]
    fn align_and_distribute_take_the_descendants_along() {
        // Align the two Groups and the loose Label to the left edge: 100.
        let mut p = nested();
        assert!(align_widgets(&mut p, &ids(&[1, 6, 8]), Align::Left));
        assert_eq!(pos_at(&p, 6), pos2(100.0, 100.0));
        assert_eq!(pos_at(&p, 7), pos2(110.0, 110.0)); // moved by -200 with its Group
        assert_eq!(pos_at(&p, 8), pos2(100.0, 50.0));
        // The first Group did not move, nor did its children.
        assert_eq!(pos_at(&p, 2), pos2(110.0, 110.0));
        assert_eq!(pos_at(&p, 4), pos2(160.0, 160.0));

        // A widget nested in a listed container and listed itself is aligned by the rule, not
        // carried: the Label 4 (in the Window 3 in the Group 1) and the Group 6 align left.
        let mut p = nested();
        assert!(align_widgets(&mut p, &ids(&[1, 4, 6]), Align::Left));
        // min x is 100 (Group 1): Group 1 stays, Label 4 goes to 100, Group 6 to 100.
        assert_eq!(pos_at(&p, 1), pos2(100.0, 100.0));
        assert_eq!(pos_at(&p, 4), pos2(100.0, 160.0));
        assert_eq!(pos_at(&p, 7), pos2(110.0, 110.0));
        // Label 4 was the only thing below the Window, which is not listed and stays.
        assert_eq!(pos_at(&p, 3), pos2(150.0, 150.0));

        // Distribute the Group 1 (y 100), the Group 6 (y 150) and the Label 8 (y 400) vertically.
        let mut p = nested();
        p.widgets[7].pos = pos2(500.0, 400.0);
        p.widgets[5].pos = pos2(300.0, 150.0);
        let before_label = pos_at(&p, 7);
        assert!(distribute_widgets(&mut p, &ids(&[1, 6, 8]), Axis::Vertical));
        // The three span y 100 .. 420 with heights of 20: a gap of 130 puts the Group 6 at 250,
        // 100 further down, and its Label with it. The Group 1 stays, and so do its children.
        assert_eq!(pos_at(&p, 6).y, 250.0);
        assert_eq!(pos_at(&p, 7).y, before_label.y + 100.0);
        assert_eq!(pos_at(&p, 2).y, 110.0);
    }

    /// A Horizontal 1 > [2 Button, 3 Button, 4 Button]; a Group 5 with `flow` on > [6 Button,
    /// 7 Button]; a Group 8 with `flow` off > [9 Button, 10 Button]; 11 Button.
    fn flow_project() -> Project {
        let mut flow_group = node(5, WidgetKind::Group, (300.0, 100.0), None);
        flow_group.props.flow = true;
        Project {
            widgets: vec![
                node(1, WidgetKind::Horizontal, (10.0, 10.0), None),
                node(2, WidgetKind::Button, (12.0, 12.0), Some(1)),
                node(3, WidgetKind::Button, (80.0, 40.0), Some(1)),
                node(4, WidgetKind::Button, (150.0, 70.0), Some(1)),
                flow_group,
                node(6, WidgetKind::Button, (310.0, 110.0), Some(5)),
                node(7, WidgetKind::Button, (380.0, 140.0), Some(5)),
                node(8, WidgetKind::Group, (500.0, 100.0), None),
                node(9, WidgetKind::Button, (510.0, 110.0), Some(8)),
                node(10, WidgetKind::Button, (580.0, 150.0), Some(8)),
                node(11, WidgetKind::Button, (50.0, 300.0), None),
            ],
            ..Project::default()
        }
    }

    #[test]
    fn layout_operations_refuse_children_of_a_flow_container() {
        let p = flow_project();
        // The children of a Layout kind and of a Group with `flow` on are flow children; the
        // children of a Group with `flow` off, the containers and the loose Button are not.
        let flow = |list: &[u64]| -> Vec<u64> {
            flow_children(&p, &ids(list))
                .iter()
                .map(|c| c.widget.get())
                .collect()
        };
        assert_eq!(
            flow(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]),
            vec![2, 3, 4, 6, 7]
        );
        assert_eq!(flow(&[9, 10, 11, 99]), Vec::<u64>::new());
        // Each once, in the order of the ids.
        assert_eq!(flow(&[7, 2, 7]), vec![7, 2]);
        let first = flow_children(&p, &ids(&[2]))[0];
        assert_eq!(first.container, WidgetId::new(1));
        assert_eq!(first.container_kind, WidgetKind::Horizontal);

        let before = p.clone();
        let mut q = p.clone();
        assert!(!align_widgets(&mut q, &ids(&[2, 3]), Align::Left));
        assert!(!align_widgets(&mut q, &ids(&[2, 11]), Align::Top));
        assert!(!distribute_widgets(
            &mut q,
            &ids(&[2, 3, 4]),
            Axis::Horizontal
        ));
        assert!(!match_widget_size(&mut q, &ids(&[6, 7]), MatchSize::Width));
        assert_eq!(q, before);
        // Children with absolute placement, containers and loose widgets still work.
        assert!(align_widgets(&mut q, &ids(&[9, 10]), Align::Left));
        assert_eq!(pos_at(&q, 10).x, 510.0);
        assert!(align_widgets(&mut q, &ids(&[1, 5, 11]), Align::Left));
        assert!(match_widget_size(&mut q, &ids(&[5, 8]), MatchSize::Width));

        // Turning `flow` off makes the children of the Group movable again.
        let mut q = p.clone();
        q.widget_mut(WidgetId::new(5)).unwrap().props.flow = false;
        assert!(align_widgets(&mut q, &ids(&[6, 7]), Align::Left));
    }

    #[test]
    fn the_refusal_names_the_widget_the_container_and_how_to_go_on() {
        let p = flow_project();
        let say = |list: &[u64], operation: &str| flow_child_refusal(&p, &ids(list), operation);
        let message = say(&[2, 3, 11], "align").expect("refused");
        assert!(
            message.starts_with("cannot align: widget 2 is a child of Horizontal 1"),
            "{message}"
        );
        assert!(message.contains("flow"), "{message}");
        assert!(message.contains("(1 more in the selection)"), "{message}");
        assert!(message.ends_with("nothing was changed"), "{message}");
        // A visible container can be switched to absolute placement; a Layout kind cannot.
        assert!(!message.contains("`flow` prop"), "{message}");
        let message = say(&[6], "distribute").expect("refused");
        assert!(message.contains("child of Group 5"), "{message}");
        assert!(message.contains("`flow` prop to false"), "{message}");
        assert!(!message.contains("more in the selection"), "{message}");
        assert_eq!(say(&[9, 10, 11], "align"), None);
    }

    #[test]
    fn match_size_leaves_positions_alone() {
        let mut p = nested();
        p.widgets[0].size = vec2(300.0, 200.0);
        assert!(match_widget_size(&mut p, &ids(&[1, 6]), MatchSize::Width));
        assert_eq!(p.widget(WidgetId::new(6)).unwrap().size.x, 300.0);
        assert_eq!(pos_at(&p, 7), pos2(310.0, 110.0));
    }

    #[test]
    fn set_parent_nests_and_inherits_the_area() {
        let mut p = nested();
        p.widgets[5].area = DockArea::Left; // Group 6 and its Label 7 are in the Left panel
        p.widgets[6].area = DockArea::Left;
        // Nest the Label 8 (Free) in the Left Group 6: it takes the area; the position stays.
        assert_eq!(
            set_parent(&mut p, WidgetId::new(8), Some(WidgetId::new(6)), None),
            Ok(())
        );
        let label = p.widget(WidgetId::new(8)).unwrap();
        assert_eq!(label.parent, Some(WidgetId::new(6)));
        assert_eq!(label.area, DockArea::Left);
        assert_eq!(label.pos, pos2(500.0, 50.0));
        assert!(p.parent_problems().is_empty());
        // Last child, after Label 7.
        assert_eq!(
            p.children(WidgetId::new(6))
                .iter()
                .map(|w| w.id.get())
                .collect::<Vec<_>>(),
            vec![7, 8]
        );

        // A container takes its whole subtree to the new area.
        let mut p = nested();
        p.widgets[5].area = DockArea::Left;
        p.widgets[6].area = DockArea::Left;
        assert_eq!(
            set_parent(&mut p, WidgetId::new(3), Some(WidgetId::new(6)), Some(0)),
            Ok(())
        );
        for id in [3, 4] {
            assert_eq!(
                p.widget(WidgetId::new(id)).unwrap().area,
                DockArea::Left,
                "{id}"
            );
        }
        // Other children of the old container did not move.
        assert_eq!(p.widget(WidgetId::new(2)).unwrap().area, DockArea::Free);
        assert!(p.parent_problems().is_empty());
        // Index 0: before Label 7.
        assert_eq!(
            p.children(WidgetId::new(6))
                .iter()
                .map(|w| w.id.get())
                .collect::<Vec<_>>(),
            vec![3, 7]
        );
    }

    #[test]
    fn set_parent_refuses_cycles_non_containers_and_unknown_ids() {
        let mut p = nested();
        let before = p.clone();
        let nest = |p: &mut Project, id: u64, parent: u64| {
            set_parent(p, WidgetId::new(id), Some(WidgetId::new(parent)), None)
        };
        // A container in its own descendant, in itself, in a grandchild.
        assert_eq!(
            nest(&mut p, 1, 3),
            Err(ParentError::Cycle {
                widget: WidgetId::new(1),
                parent: WidgetId::new(3)
            })
        );
        assert_eq!(
            nest(&mut p, 1, 4),
            Err(ParentError::NotContainer {
                parent: WidgetId::new(4),
                kind: WidgetKind::Label
            })
        );
        assert_eq!(
            nest(&mut p, 3, 3),
            Err(ParentError::Cycle {
                widget: WidgetId::new(3),
                parent: WidgetId::new(3)
            })
        );
        // The cycle check is by the stored links: the Window 3 under the Group 1 under... itself.
        p.widgets[0].parent = Some(WidgetId::new(6));
        assert_eq!(
            nest(&mut p, 6, 3),
            Err(ParentError::Cycle {
                widget: WidgetId::new(6),
                parent: WidgetId::new(3)
            })
        );
        p.widgets[0].parent = None;
        // A Button cannot hold children.
        assert_eq!(
            nest(&mut p, 8, 2),
            Err(ParentError::NotContainer {
                parent: WidgetId::new(2),
                kind: WidgetKind::Button
            })
        );
        assert_eq!(
            nest(&mut p, 99, 1),
            Err(ParentError::UnknownWidget(WidgetId::new(99)))
        );
        assert_eq!(
            nest(&mut p, 8, 99),
            Err(ParentError::UnknownParent(WidgetId::new(99)))
        );
        assert_eq!(p, before);
        // The messages say what is wrong.
        assert_eq!(
            ParentError::NotContainer {
                parent: WidgetId::new(2),
                kind: WidgetKind::Button
            }
            .to_string(),
            "widget 2 is a Button, not a container, so it cannot hold children"
        );
        assert!(
            ParentError::Cycle {
                widget: WidgetId::new(1),
                parent: WidgetId::new(3)
            }
            .to_string()
            .contains("itself or nested in it")
        );
    }

    #[test]
    fn set_parent_with_none_unnests_and_keeps_the_area() {
        let mut p = nested();
        assert_eq!(set_parent(&mut p, WidgetId::new(3), None, None), Ok(()));
        assert_eq!(parent_of(&p, 3), None);
        // Still the child of nothing, with its own children.
        assert_eq!(parent_of(&p, 4), Some(3));
        assert_eq!(p.widget(WidgetId::new(3)).unwrap().pos, pos2(150.0, 150.0));
        // The last root of its area.
        let roots: Vec<u64> = p.roots(DockArea::Free).iter().map(|w| w.id.get()).collect();
        assert_eq!(roots, vec![1, 6, 8, 3]);
        assert!(p.parent_problems().is_empty());
    }

    #[test]
    fn set_parent_places_the_widget_among_the_siblings() {
        let children = |p: &Project| -> Vec<u64> {
            p.children(WidgetId::new(1))
                .iter()
                .map(|w| w.id.get())
                .collect()
        };
        // Children of the Group 1 are 2, 3, 5.
        let mut p = nested();
        assert_eq!(children(&p), vec![2, 3, 5]);
        // The Label 8 into the Group 1 at every index; past the end is the last.
        for (index, expected) in [
            (Some(0), vec![8, 2, 3, 5]),
            (Some(1), vec![2, 8, 3, 5]),
            (Some(2), vec![2, 3, 8, 5]),
            (Some(3), vec![2, 3, 5, 8]),
            (Some(40), vec![2, 3, 5, 8]),
            (None, vec![2, 3, 5, 8]),
        ] {
            let mut p = nested();
            assert_eq!(
                set_parent(&mut p, WidgetId::new(8), Some(WidgetId::new(1)), index),
                Ok(())
            );
            assert_eq!(children(&p), expected, "index {index:?}");
        }
        // Within the same container: the index counts the siblings without the widget itself.
        assert_eq!(
            set_parent(&mut p, WidgetId::new(5), Some(WidgetId::new(1)), Some(0)),
            Ok(())
        );
        assert_eq!(children(&p), vec![5, 2, 3]);
        assert_eq!(
            set_parent(&mut p, WidgetId::new(5), Some(WidgetId::new(1)), Some(2)),
            Ok(())
        );
        assert_eq!(children(&p), vec![2, 3, 5]);
        // Into an empty container: the child follows the container in the list.
        let mut p = nested();
        assert_eq!(
            set_parent(&mut p, WidgetId::new(8), Some(WidgetId::new(3)), Some(7)),
            Ok(())
        );
        assert_eq!(p.children(WidgetId::new(3)).len(), 2);
        let mut p = nested();
        delete_widgets(&mut p, &ids(&[7]));
        assert_eq!(
            set_parent(&mut p, WidgetId::new(8), Some(WidgetId::new(6)), None),
            Ok(())
        );
        let at = |p: &Project, id: u64| p.widgets.iter().position(|w| w.id.get() == id).unwrap();
        assert_eq!(at(&p, 8), at(&p, 6) + 1);
    }

    #[test]
    fn set_parent_that_changes_nothing_leaves_the_list_alone() {
        let mut p = nested();
        let before = p.clone();
        // Already the last child of the Group 1, already a root.
        assert_eq!(
            set_parent(&mut p, WidgetId::new(5), Some(WidgetId::new(1)), None),
            Ok(())
        );
        assert_eq!(
            set_parent(&mut p, WidgetId::new(2), Some(WidgetId::new(1)), Some(0)),
            Ok(())
        );
        assert_eq!(set_parent(&mut p, WidgetId::new(8), None, None), Ok(()));
        assert_eq!(p, before);
    }

    #[test]
    fn move_among_siblings_moves_one_place_and_stops_at_the_ends() {
        let children = |p: &Project| -> Vec<u64> {
            p.children(WidgetId::new(1))
                .iter()
                .map(|w| w.id.get())
                .collect()
        };
        let mut p = nested();
        assert!(move_among_siblings(&mut p, WidgetId::new(2), 1));
        assert_eq!(children(&p), vec![3, 2, 5]);
        assert!(move_among_siblings(&mut p, WidgetId::new(2), 1));
        assert_eq!(children(&p), vec![3, 5, 2]);
        // At the end: nothing to do.
        let before = p.clone();
        assert!(!move_among_siblings(&mut p, WidgetId::new(2), 1));
        assert!(!move_among_siblings(&mut p, WidgetId::new(3), -1));
        assert_eq!(p, before);
        // By more than one place, and past the end clamps.
        assert!(move_among_siblings(&mut p, WidgetId::new(2), -2));
        assert_eq!(children(&p), vec![2, 3, 5]);
        assert!(move_among_siblings(&mut p, WidgetId::new(2), 100));
        assert_eq!(children(&p), vec![3, 5, 2]);
        assert!(move_among_siblings(&mut p, WidgetId::new(2), -100));
        assert_eq!(children(&p), vec![2, 3, 5]);
        // Zero is not a move; an unknown widget is not either.
        assert!(!move_among_siblings(&mut p, WidgetId::new(2), 0));
        assert!(!move_among_siblings(&mut p, WidgetId::new(99), 1));
        // The parent link and the positions are untouched.
        assert_eq!(parent_of(&p, 2), Some(1));
        assert_eq!(pos_at(&p, 2), pos2(110.0, 110.0));
    }

    #[test]
    fn move_among_siblings_orders_the_roots_of_an_area() {
        let roots = |p: &Project| -> Vec<u64> {
            p.roots(DockArea::Free).iter().map(|w| w.id.get()).collect()
        };
        let mut p = nested();
        assert_eq!(roots(&p), vec![1, 6, 8]);
        assert!(move_among_siblings(&mut p, WidgetId::new(8), -2));
        assert_eq!(roots(&p), vec![8, 1, 6]);
        // The subtrees stay where they belong.
        assert_eq!(p.children(WidgetId::new(6)).len(), 1);
    }

    #[test]
    fn set_area_takes_the_subtree_and_leaves_the_parent() {
        // A root container takes its children along.
        let mut p = nested();
        assert!(set_area(&mut p, WidgetId::new(1), DockArea::Top));
        for id in [1, 2, 3, 4, 5] {
            assert_eq!(
                p.widget(WidgetId::new(id)).unwrap().area,
                DockArea::Top,
                "{id}"
            );
        }
        assert_eq!(p.widget(WidgetId::new(6)).unwrap().area, DockArea::Free);
        assert!(p.parent_problems().is_empty());
        assert!(!set_area(&mut p, WidgetId::new(1), DockArea::Top));
        // A child that goes to another area leaves its container, with its own children.
        let mut p = nested();
        assert!(set_area(&mut p, WidgetId::new(3), DockArea::Bottom));
        assert_eq!(parent_of(&p, 3), None);
        assert_eq!(p.widget(WidgetId::new(4)).unwrap().area, DockArea::Bottom);
        assert_eq!(parent_of(&p, 4), Some(3));
        assert_eq!(p.widget(WidgetId::new(1)).unwrap().area, DockArea::Free);
        assert!(p.parent_problems().is_empty());
        assert!(!set_area(&mut p, WidgetId::new(99), DockArea::Top));
    }

    #[test]
    fn outermost_drops_the_widgets_nested_in_another_listed_one() {
        let p = nested();
        assert_eq!(outermost(&p, &ids(&[4, 8, 1, 99, 8, 3])), ids(&[8, 1]));
        assert_eq!(outermost(&p, &ids(&[4, 3])), ids(&[3]));
        assert!(outermost(&p, &[]).is_empty());
    }

    #[test]
    fn editor_nesting_operations_are_single_undo_steps() {
        let mut e = Editor::from_project(nested());
        let original = nested();
        let snapshot_after_each = |e: &Editor| e.project().clone();

        // delete: one step for the subtree
        assert_eq!(e.delete(&ids(&[1])), 5);
        assert!(e.undo());
        assert_eq!(*e.project(), original);
        assert!(!e.can_undo());

        // duplicate: one step for the subtree, and the id counter comes back
        let new = e.duplicate(&ids(&[1]));
        assert_eq!(new, ids(&[9]));
        assert_eq!(e.project().widgets.len(), 13);
        assert!(e.undo());
        assert_eq!(*e.project(), original);
        assert_eq!(e.next_id(), 9);
        assert!(e.redo());
        assert_eq!(e.project().widgets.len(), 13);
        assert!(e.undo());

        // translate and move_to: one step for the container and its descendants
        assert!(e.translate(&ids(&[1]), vec2(7.0, 0.0)));
        assert_eq!(pos_at(e.project(), 4), pos2(167.0, 160.0));
        assert!(e.undo());
        assert!(e.move_to(WidgetId::new(1), pos2(0.0, 0.0)));
        assert_eq!(pos_at(e.project(), 4), pos2(60.0, 60.0));
        assert!(e.undo());
        assert!(!e.translate(&ids(&[1]), Vec2::ZERO));
        assert!(!e.move_to(WidgetId::new(1), pos2(100.0, 100.0)));
        assert!(!e.can_undo());

        // align and distribute with containers: one step each
        assert!(e.align(&ids(&[1, 6]), Align::Top));
        assert!(e.undo());
        assert!(e.distribute(&ids(&[1, 6, 8]), Axis::Horizontal));
        assert!(e.undo());
        assert_eq!(*e.project(), original);
        assert!(!e.can_undo());

        // set_parent, move_among_siblings, set_area: one step each, none when nothing changes
        assert_eq!(
            e.set_parent(WidgetId::new(8), Some(WidgetId::new(6)), Some(0)),
            Ok(())
        );
        let nested_once = snapshot_after_each(&e);
        assert_eq!(parent_of(e.project(), 8), Some(6));
        assert_eq!(
            e.set_parent(WidgetId::new(8), Some(WidgetId::new(6)), Some(0)),
            Ok(())
        );
        assert_eq!(*e.project(), nested_once);
        assert!(e.undo());
        assert_eq!(*e.project(), original);
        assert!(
            !e.can_undo(),
            "the second, unchanged set_parent recorded a step"
        );

        assert!(
            e.set_parent(WidgetId::new(1), Some(WidgetId::new(4)), None)
                .is_err()
        );
        assert!(!e.can_undo(), "a refused set_parent recorded a step");

        assert!(e.move_among_siblings(WidgetId::new(2), 1));
        assert!(!e.move_among_siblings(WidgetId::new(5), 1));
        assert!(e.undo());
        assert!(!e.can_undo());

        assert!(e.set_area(WidgetId::new(1), DockArea::Right));
        assert!(!e.set_area(WidgetId::new(1), DockArea::Right));
        assert_eq!(
            e.project().widget(WidgetId::new(4)).unwrap().area,
            DockArea::Right
        );
        assert!(e.undo());
        assert_eq!(*e.project(), original);
        assert!(!e.can_undo());
    }

    fn free_at(x: f32, y: f32) -> DropPlacement {
        DropPlacement {
            area: DockArea::Free,
            pos: pos2(x, y),
            shift: vec2(0.0, 0.0),
            bounds: vec2(10_000.0, 10_000.0),
        }
    }

    fn children_of(p: &Project, id: u64) -> Vec<u64> {
        p.children(WidgetId::new(id))
            .iter()
            .map(|w| w.id.get())
            .collect()
    }

    #[test]
    fn a_drop_onto_a_container_placed_by_xy_nests_the_widget_where_it_lies() {
        let mut p = nested();
        let label = pos_at(&p, 8);
        // The Label 8 is a root; the Group 6 places its children by x/y.
        let changed = drop_widget(
            &mut p,
            WidgetId::new(8),
            Some(WidgetId::new(6)),
            None,
            free_at(0.0, 0.0),
        );
        assert_eq!(changed, Ok(true));
        assert_eq!(parent_of(&p, 8), Some(6));
        assert_eq!(pos_at(&p, 8), label, "the dropped position is kept");
        assert_eq!(children_of(&p, 6), vec![7, 8]);
        assert!(p.parent_problems().is_empty());

        // Dropped again on the container that holds it: nothing changes, not even the list.
        let before = p.clone();
        assert_eq!(
            drop_widget(
                &mut p,
                WidgetId::new(7),
                Some(WidgetId::new(6)),
                None,
                free_at(0.0, 0.0)
            ),
            Ok(false)
        );
        assert_eq!(p, before);
    }

    #[test]
    fn a_drop_outside_every_container_un_nests_and_takes_the_area_of_the_drop() {
        let mut p = nested();
        let label = pos_at(&p, 7);
        // Same area: the parent is cleared, the position is the one the drag gave.
        assert_eq!(
            drop_widget(&mut p, WidgetId::new(7), None, None, free_at(1.0, 2.0)),
            Ok(true)
        );
        assert_eq!(parent_of(&p, 7), None);
        assert_eq!(pos_at(&p, 7), label);

        // A root dropped on the canvas where it already is: nothing.
        let before = p.clone();
        assert_eq!(
            drop_widget(&mut p, WidgetId::new(8), None, None, free_at(1.0, 2.0)),
            Ok(false)
        );
        assert_eq!(p, before);

        // Center and Free are one surface, the central canvas: no move between them.
        let mut p = nested();
        p.widgets[7].area = DockArea::Center;
        let before = p.clone();
        assert_eq!(
            drop_widget(&mut p, WidgetId::new(8), None, None, free_at(9.0, 9.0)),
            Ok(false)
        );
        assert_eq!(p, before);

        // Another area: the widget and its descendants move there, the corner at the drop.
        let mut p = nested();
        let placement = DropPlacement {
            area: DockArea::Top,
            ..free_at(10.0, 20.0)
        };
        assert_eq!(
            drop_widget(&mut p, WidgetId::new(1), None, None, placement),
            Ok(true)
        );
        for id in [1, 2, 3, 4, 5] {
            assert_eq!(
                p.widget(WidgetId::new(id)).unwrap().area,
                DockArea::Top,
                "{id}"
            );
        }
        assert_eq!(p.widget(WidgetId::new(8)).unwrap().area, DockArea::Free);
        assert_eq!(pos_at(&p, 1), pos2(10.0, 20.0));
        assert_eq!(pos_at(&p, 2), pos2(20.0, 30.0), "children follow");
        assert!(p.parent_problems().is_empty());
    }

    #[test]
    fn a_flow_child_dropped_leaves_the_flow_and_is_placed_from_the_drop() {
        let mut p = flow_project();
        // Out of the Horizontal onto the canvas.
        assert_eq!(
            drop_widget(&mut p, WidgetId::new(2), None, None, free_at(40.0, 200.0)),
            Ok(true)
        );
        assert_eq!(parent_of(&p, 2), None);
        assert_eq!(pos_at(&p, 2), pos2(40.0, 200.0));

        // Out of a flow into a container placed by x/y.
        let mut p = flow_project();
        assert_eq!(
            drop_widget(
                &mut p,
                WidgetId::new(3),
                Some(WidgetId::new(8)),
                None,
                free_at(540.0, 130.0)
            ),
            Ok(true)
        );
        assert_eq!(parent_of(&p, 3), Some(8));
        assert_eq!(pos_at(&p, 3), pos2(540.0, 130.0));
    }

    #[test]
    fn a_drop_into_a_flow_container_goes_to_the_slot_and_a_reorder_in_place_changes_nothing() {
        let mut p = flow_project();
        // Reorder inside the Horizontal: the Button 4 first.
        assert_eq!(
            drop_widget(
                &mut p,
                WidgetId::new(4),
                Some(WidgetId::new(1)),
                Some(0),
                free_at(0.0, 0.0)
            ),
            Ok(true)
        );
        assert_eq!(children_of(&p, 1), vec![4, 2, 3]);
        assert_eq!(
            pos_at(&p, 4),
            pos2(150.0, 70.0),
            "a flow child is not moved"
        );
        // The slot it already has: no change.
        let before = p.clone();
        assert_eq!(
            drop_widget(
                &mut p,
                WidgetId::new(4),
                Some(WidgetId::new(1)),
                Some(0),
                free_at(0.0, 0.0)
            ),
            Ok(false)
        );
        assert_eq!(p, before);

        // From another container: the root Button 11 between 2 and 3, a child of 5 at the end.
        let mut p = flow_project();
        drop_widget(
            &mut p,
            WidgetId::new(11),
            Some(WidgetId::new(1)),
            Some(1),
            free_at(0.0, 0.0),
        )
        .unwrap();
        assert_eq!(children_of(&p, 1), vec![2, 11, 3, 4]);
        drop_widget(
            &mut p,
            WidgetId::new(6),
            Some(WidgetId::new(1)),
            None,
            free_at(0.0, 0.0),
        )
        .unwrap();
        assert_eq!(children_of(&p, 1), vec![2, 11, 3, 4, 6]);
        assert_eq!(children_of(&p, 5), vec![7]);
    }

    #[test]
    fn a_refused_drop_changes_nothing() {
        let mut p = nested();
        let before = p.clone();
        // The Group 1 into its own Window 3, a Label as a container, a widget that is not there.
        for (id, container) in [(1, 3), (8, 7), (99, 6), (8, 99)] {
            let result = drop_widget(
                &mut p,
                WidgetId::new(id),
                Some(WidgetId::new(container)),
                None,
                free_at(0.0, 0.0),
            );
            assert!(result.is_err(), "{id} into {container}");
            assert_eq!(p, before);
        }
    }

    #[test]
    fn a_subtree_is_pasted_whole_with_fresh_ids() {
        let mut p = nested();
        let group = subtree_widgets(&p, WidgetId::new(1));
        let listed: Vec<u64> = group.iter().map(|w| w.id.get()).collect();
        assert_eq!(listed, vec![1, 2, 3, 4, 5]);
        assert!(subtree_widgets(&p, WidgetId::new(99)).is_empty());

        // The original is gone by then (cut and paste): the copy is a root with its children.
        delete_widgets(&mut p, &ids(&[1]));
        let mut next = 20;
        let copy = paste_widgets(&mut p, &mut next, &group).unwrap();
        assert_eq!(copy, WidgetId::new(20));
        assert_eq!(p.widgets.len(), 3 + 5);
        assert_eq!(p.descendants(copy).len(), 4);
        assert_eq!(pos_at(&p, 20), pos2(120.0, 120.0));
        assert_eq!(pos_at(&p, 21), pos2(130.0, 130.0));
        assert!(p.parent_problems().is_empty());
        assert_eq!(next, 25);
        assert!(paste_widgets(&mut p, &mut next, &[]).is_none());

        // A copied child whose container still exists goes back into it.
        let mut p = nested();
        let child = subtree_widgets(&p, WidgetId::new(3));
        let mut next = 20;
        let copy = paste_widgets(&mut p, &mut next, &child).unwrap();
        assert_eq!(p.widget(copy).unwrap().parent, Some(WidgetId::new(1)));
        assert_eq!(p.descendants(copy).len(), 1);
        assert!(p.parent_problems().is_empty());
    }

    #[test]
    fn a_widget_that_changes_frame_keeps_its_place_on_the_screen_and_a_placed_one_stays_inside() {
        // The Label 8 is dragged into the Group 6, whose children are drawn 100 points further
        // left than their positions say: its position gains the shift, once, with a child.
        let mut p = nested();
        let placement = DropPlacement {
            shift: vec2(-100.0, 30.0),
            ..free_at(0.0, 0.0)
        };
        assert_eq!(
            drop_widget(
                &mut p,
                WidgetId::new(8),
                Some(WidgetId::new(6)),
                None,
                placement
            ),
            Ok(true)
        );
        assert_eq!(pos_at(&p, 8), pos2(400.0, 80.0));
        // A widget that stays in its container has no shift to apply, and one that goes into a
        // flow is not moved at all.
        let before = p.clone();
        assert_eq!(
            drop_widget(
                &mut p,
                WidgetId::new(8),
                Some(WidgetId::new(6)),
                None,
                free_at(0.0, 0.0)
            ),
            Ok(false)
        );
        assert_eq!(p, before);
        let mut q = flow_project();
        let label = pos_at(&q, 11);
        drop_widget(
            &mut q,
            WidgetId::new(11),
            Some(WidgetId::new(1)),
            None,
            placement,
        )
        .unwrap();
        assert_eq!(pos_at(&q, 11), label);

        // A placed widget (and what it holds) is kept in the room of the area, in both ways.
        let mut p = flow_project();
        let small = DropPlacement {
            bounds: vec2(200.0, 100.0),
            ..free_at(500.0, -20.0)
        };
        drop_widget(&mut p, WidgetId::new(2), None, None, small).unwrap();
        assert_eq!(pos_at(&p, 2), pos2(160.0, 0.0), "the Button is 40 x 20");
        let mut p = nested();
        let shifted = DropPlacement {
            shift: vec2(1000.0, 1000.0),
            bounds: vec2(700.0, 600.0),
            ..free_at(0.0, 0.0)
        };
        drop_widget(
            &mut p,
            WidgetId::new(8),
            Some(WidgetId::new(6)),
            None,
            shifted,
        )
        .unwrap();
        assert_eq!(pos_at(&p, 8), pos2(660.0, 580.0));
        assert_eq!(
            clamp_pos(pos2(-5.0, 9.0), vec2(30.0, 30.0), vec2(20.0, 100.0)),
            pos2(0.0, 9.0)
        );
    }

    /// A Group (with flow off) at 100, 50 holding a Button and, inside it, a Group holding a
    /// Label; a Horizontal holding a Button; a root Button in the left panel.
    fn fit_project() -> Project {
        let mut p = Project::default();
        let container = |id: u64, kind: WidgetKind, x: f32, y: f32, parent: Option<u64>| {
            let mut c = w(id, x, y, 300.0, 200.0);
            c.kind = kind;
            c.props = kind.default_props();
            c.props.flow = false;
            c.parent = parent.map(WidgetId::new);
            c
        };
        p.widgets
            .push(container(1, WidgetKind::Group, 100.0, 50.0, None));
        let mut button = w(2, 150.0, 90.0, 40.0, 20.0);
        button.parent = Some(WidgetId::new(1));
        p.widgets.push(button);
        p.widgets
            .push(container(3, WidgetKind::Group, 120.0, 120.0, Some(1)));
        p.widgets.get_mut(2).unwrap().size = vec2(100.0, 60.0);
        let mut label = w(4, 130.0, 130.0, 40.0, 20.0);
        label.parent = Some(WidgetId::new(3));
        p.widgets.push(label);
        p.widgets
            .push(container(5, WidgetKind::Horizontal, 10.0, 400.0, None));
        let mut cell = w(6, 0.0, 0.0, 40.0, 20.0);
        cell.parent = Some(WidgetId::new(5));
        p.widgets.push(cell);
        let mut docked = w(7, 5.0, 5.0, 40.0, 20.0);
        docked.area = DockArea::Left;
        p.widgets.push(docked);
        assert_eq!(p.parent_problems(), vec![]);
        p
    }

    #[test]
    fn fit_to_parent_takes_the_content_of_the_parent_and_moves_the_children_along() {
        let mut p = fit_project();
        fn canvas(p: &Project) -> impl Fn(DockArea) -> Option<egui::Vec2> + '_ {
            |area| p.canvas_room(area)
        }
        // A root takes the Canvas.
        let mut q = p.clone();
        assert_eq!(fit_to_parent(&mut q, &ids(&[1]), canvas(&p)), Ok(1));
        assert_eq!(pos_of(&q, 1), pos2(0.0, 0.0));
        assert_eq!(size_of(&q, 1), p.canvas_size);
        // Its children keep their place in it: they moved by the same offset.
        assert_eq!(pos_of(&q, 2), pos2(50.0, 40.0));
        assert_eq!(pos_of(&q, 4), pos2(30.0, 80.0));

        // A child takes the content of its Group: inside the margin of the frame.
        let room = p.clone();
        assert_eq!(fit_to_parent(&mut p, &ids(&[3]), canvas(&room)), Ok(1));
        assert_eq!(pos_of(&p, 3), pos2(107.0, 57.0));
        assert_eq!(size_of(&p, 3), vec2(286.0, 186.0));
        assert_eq!(pos_of(&p, 4), pos2(117.0, 67.0), "the Label moved with it");

        // The parent counts at its drawn size: a Group filling the Canvas width.
        let mut p = fit_project();
        p.widgets[0].props.fill_width = true;
        let room = p.clone();
        fit_to_parent(&mut p, &ids(&[2]), canvas(&room)).unwrap();
        assert_eq!(pos_of(&p, 2), pos2(107.0, 57.0));
        assert_eq!(size_of(&p, 2), vec2(700.0 - 100.0 - 14.0, 186.0));

        // Container and child together: the container first, then the child in it.
        let mut p = fit_project();
        let room = p.clone();
        assert_eq!(fit_to_parent(&mut p, &ids(&[3, 1]), canvas(&room)), Ok(2));
        assert_eq!(pos_of(&p, 1), pos2(0.0, 0.0));
        assert_eq!(pos_of(&p, 3), pos2(7.0, 7.0));
        assert_eq!(size_of(&p, 3), p.canvas_size - vec2(14.0, 14.0));
    }

    #[test]
    fn fit_to_parent_is_refused_for_flow_children_and_unknown_panels() {
        let mut p = fit_project();
        let before = p.clone();
        let err =
            fit_to_parent(&mut p, &ids(&[2, 6]), |area| before.canvas_room(area)).unwrap_err();
        assert!(
            err.contains("cannot fit to parent") && err.contains("flow"),
            "{err}"
        );
        assert_eq!(p, before, "nothing was changed");
        // The left panel has no size in the project: the caller gives it, or the fit is refused.
        let err = fit_to_parent(&mut p, &ids(&[7]), |area| before.canvas_room(area)).unwrap_err();
        assert!(err.contains("Left"), "{err}");
        assert_eq!(p, before);
        let fitted = fit_to_parent(&mut p, &ids(&[7]), |area| match area {
            DockArea::Left => Some(vec2(180.0, 500.0)),
            _ => None,
        });
        assert_eq!(fitted, Ok(1));
        assert_eq!(pos_of(&p, 7), pos2(0.0, 0.0));
        assert_eq!(size_of(&p, 7), vec2(180.0, 500.0));
        // Unknown ids are skipped.
        assert_eq!(fit_to_parent(&mut p, &ids(&[99]), |_| None), Ok(0));
    }

    #[test]
    fn a_drop_keeps_a_filled_axis_inside_by_its_minimum_size_not_its_stored_one() {
        // At x = 650 on a 700 wide canvas, a widget filling the width is 50 wide wherever its
        // stored width (120) would have it: a drop that moves it down leaves its x alone.
        let mut filled = w(1, 650.0, 100.0, 120.0, 30.0);
        filled.props.fill_width = true;
        let mut p = Project {
            widgets: vec![filled],
            ..Project::default()
        };
        let down = DropPlacement {
            shift: vec2(0.0, 10.0),
            bounds: vec2(700.0, 600.0),
            ..free_at(0.0, 0.0)
        };
        assert_eq!(
            drop_widget(&mut p, WidgetId::new(1), None, None, down),
            Ok(true)
        );
        assert_eq!(pos_at(&p, 1), pos2(650.0, 110.0));
        // Its minimum size still has to fit; an axis that does not fill keeps its own size.
        let far = DropPlacement {
            shift: vec2(1000.0, 1000.0),
            ..down
        };
        drop_widget(&mut p, WidgetId::new(1), None, None, far).unwrap();
        assert_eq!(pos_at(&p, 1), pos2(700.0 - 20.0, 600.0 - 30.0));
    }

    fn typed_name(p: &Project, id: u64) -> Option<&str> {
        p.widget(WidgetId::new(id)).unwrap().name.as_deref()
    }

    fn name_of(p: &Project, id: u64) -> String {
        p.name_of(WidgetId::new(id)).unwrap()
    }

    #[test]
    fn rename_sets_and_clears_a_typed_name() {
        let mut p = nested();
        let id = WidgetId::new(3);
        assert_eq!(name_of(&p, 4), "g1_w3_label_4");
        rename_widget(&mut p, id, Some("settings".to_owned())).unwrap();
        assert_eq!(typed_name(&p, 3), Some("settings"));
        assert_eq!(name_of(&p, 3), "settings");
        // The Auto names below follow.
        assert_eq!(name_of(&p, 4), "settings_label_4");
        // Renaming to the same name changes nothing; `None` and "" go back to Auto.
        rename_widget(&mut p, id, Some("settings".to_owned())).unwrap();
        rename_widget(&mut p, id, None).unwrap();
        assert_eq!(typed_name(&p, 3), None);
        assert_eq!(name_of(&p, 3), "g1_window_3");
        rename_widget(&mut p, id, Some("x".to_owned())).unwrap();
        rename_widget(&mut p, id, Some(String::new())).unwrap();
        assert_eq!(typed_name(&p, 3), None);
        // A widget may take its own Auto name as its Typed name.
        rename_widget(&mut p, id, Some("g1_window_3".to_owned())).unwrap();
        assert_eq!(typed_name(&p, 3), Some("g1_window_3"));
    }

    #[test]
    fn rename_refuses_invalid_and_used_names() {
        let mut p = nested();
        rename_widget(&mut p, WidgetId::new(8), Some("ok".to_owned())).unwrap();
        let before = p.clone();
        let refused = |p: &mut Project, id: u64, name: &str| {
            rename_widget(p, WidgetId::new(id), Some(name.to_owned())).unwrap_err()
        };
        for bad in ["Ok", "1st", "fn", "yield", "a b", "_"] {
            let e = refused(&mut p, 2, bad);
            assert!(e.starts_with("invalid name"), "{bad}: {e}");
        }
        // Taken by a Typed name, and by Auto names (a root and a nested one).
        let e = refused(&mut p, 2, "ok");
        assert!(e.contains("widget 8"), "{e}");
        assert!(refused(&mut p, 2, "group_6").contains("widget 6"));
        assert!(refused(&mut p, 2, "g6_label_7").contains("widget 7"));
        // A container may not take the Auto name one of its children has now.
        assert!(refused(&mut p, 1, "g1_button_2").contains("widget 2"));
        assert!(rename_widget(&mut p, WidgetId::new(99), Some("z".to_owned())).is_err());
        assert_eq!(p, before);
    }

    #[test]
    fn copies_of_typed_names_get_the_next_free_suffix_and_auto_copies_stay_auto() {
        let mut p = nested();
        rename_widget(&mut p, WidgetId::new(1), Some("form".to_owned())).unwrap();
        rename_widget(&mut p, WidgetId::new(4), Some("title".to_owned())).unwrap();
        let mut next = 20;
        // Duplicating Group 1 copies 2, 3, 4 and 5 along.
        let copy = duplicate_widgets(&mut p, &mut next, &ids(&[1]))[0];
        let copy_of = |p: &Project, original: u64| -> u64 {
            // The copy of a descendant of 1 has the same kind and lies 20 lower right.
            let o = p.widget(WidgetId::new(original)).unwrap();
            p.widgets
                .iter()
                .find(|w| w.id.get() >= 20 && w.kind == o.kind && w.pos == o.pos + vec2(20.0, 20.0))
                .unwrap()
                .id
                .get()
        };
        assert_eq!(p.widget(copy).unwrap().name.as_deref(), Some("form_2"));
        assert_eq!(typed_name(&p, copy_of(&p, 4)), Some("title_2"));
        // Auto copies stay Auto and follow the Typed name of their copied container.
        let button = copy_of(&p, 2);
        assert_eq!(typed_name(&p, button), None);
        assert_eq!(name_of(&p, button), format!("form_2_button_{button}"));
        // A copy of a copy counts up.
        let again = duplicate_widgets(&mut p, &mut next, &[copy])[0];
        assert_eq!(p.widget(again).unwrap().name.as_deref(), Some("form_3"));
        // Every Name is still unique.
        let names = p.names();
        let unique: HashSet<&String> = names.iter().collect();
        assert_eq!(unique.len(), names.len());

        // insert_copy (paste of one widget) does the same.
        let original = p.widget(WidgetId::new(4)).unwrap().clone();
        let pasted = insert_copy(&mut p, &mut next, &original);
        // `title`, `title_2` and `title_3` (the copy of the copy) are taken.
        assert_eq!(p.widget(pasted).unwrap().name.as_deref(), Some("title_4"));
    }

    #[test]
    fn a_pasted_typed_name_that_is_free_is_kept() {
        let mut p = nested();
        rename_widget(&mut p, WidgetId::new(3), Some("settings".to_owned())).unwrap();
        let clipboard = subtree_widgets(&p, WidgetId::new(3));
        // Cut and paste: the name is free again, so the copy keeps it.
        delete_widgets(&mut p, &ids(&[3]));
        let mut next = 20;
        let copy = paste_widgets(&mut p, &mut next, &clipboard).unwrap();
        assert_eq!(p.widget(copy).unwrap().name.as_deref(), Some("settings"));
        // Pasted again while the first copy is there: a suffix.
        let second = paste_widgets(&mut p, &mut next, &clipboard).unwrap();
        assert_eq!(
            p.widget(second).unwrap().name.as_deref(),
            Some("settings_2")
        );
    }

    #[test]
    fn a_copy_avoids_an_auto_name_too() {
        let mut p = nested();
        // Label 8 typed `label_10`; Label 11 has the Auto name `label_11`. A copy of 8 counts up
        // from 10 and skips the Auto name as well.
        rename_widget(&mut p, WidgetId::new(8), Some("label_10".to_owned())).unwrap();
        p.widgets
            .push(node(11, WidgetKind::Label, (0.0, 0.0), None));
        let mut next = 20;
        // `label_10` is taken by 8, `label_11` by the Auto name of 11.
        let copy = duplicate_widgets(&mut p, &mut next, &ids(&[8]))[0];
        assert_eq!(p.widget(copy).unwrap().name.as_deref(), Some("label_12"));
    }

    #[test]
    fn editor_rename_is_one_undo_step() {
        let mut e = Editor::from_project(nested());
        e.rename(WidgetId::new(1), Some("form".to_owned())).unwrap();
        assert_eq!(
            e.project().name_of(WidgetId::new(2)).unwrap(),
            "form_button_2"
        );
        // Refused and no-op renames record nothing.
        assert!(e.rename(WidgetId::new(2), Some("form".to_owned())).is_err());
        e.rename(WidgetId::new(1), Some("form".to_owned())).unwrap();
        e.rename(WidgetId::new(1), None).unwrap();
        assert!(e.undo());
        assert_eq!(typed_name(e.project(), 1), Some("form"));
        assert!(e.undo());
        assert_eq!(typed_name(e.project(), 1), None);
        assert!(!e.can_undo());
        assert!(e.redo());
        assert_eq!(typed_name(e.project(), 1), Some("form"));
    }
}
