//! The serializable project model and its JSON load/save.
//!
//! A [`crate::project::Project`] is the complete design: the widgets on the canvas, the canvas
//! size and which dock panels are enabled. It is independent of any GUI state.

use crate::widget::{DockArea, Widget, WidgetId, WidgetKind};
use egui::{Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::Path;

/// The project format version this build writes and understands.
///
/// Version 1 is the unversioned v0.2.2 format; it is migrated on load. A file with a higher
/// version is refused.
pub const FORMAT_VERSION: u32 = 2;

fn current_format_version() -> u32 {
    FORMAT_VERSION
}

/// A complete UI design.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    /// Format version of the file; always [`FORMAT_VERSION`] once loaded. A missing value in a
    /// file means version 1.
    #[serde(default = "current_format_version")]
    pub format_version: u32,
    /// Widgets placed on the canvas, in list order. The list order is the order of the children
    /// of a container; `z` only orders the drawing of children placed absolutely.
    pub widgets: Vec<Widget>,
    /// Size of the design canvas.
    pub canvas_size: Vec2,
    /// Whether the top panel is enabled.
    pub panel_top_enabled: bool,
    /// Whether the bottom panel is enabled.
    pub panel_bottom_enabled: bool,
    /// Whether the left panel is enabled.
    pub panel_left_enabled: bool,
    /// Whether the right panel is enabled.
    pub panel_right_enabled: bool,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            format_version: FORMAT_VERSION,
            widgets: Vec::new(),
            canvas_size: vec2(700.0, 600.0),
            panel_top_enabled: false,
            panel_bottom_enabled: false,
            panel_left_enabled: false,
            panel_right_enabled: false,
        }
    }
}

/// Error returned when reading, writing or (de)serializing a [`Project`].
#[derive(Debug)]
pub enum ProjectError {
    /// The file could not be read or written.
    Io(std::io::Error),
    /// The JSON could not be produced or parsed.
    Json(serde_json::Error),
    /// The file declares a format version newer than this build understands.
    UnsupportedVersion {
        /// Version found in the file.
        found: u64,
        /// Newest version this build reads ([`FORMAT_VERSION`]).
        supported: u32,
    },
    /// The project parses as JSON but is not a valid project; one message per problem, each
    /// naming the offending `widgets[i]`.
    Invalid(Vec<String>),
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProjectError::Io(e) => e.fmt(f),
            ProjectError::Json(e) => e.fmt(f),
            ProjectError::UnsupportedVersion { found, supported } => write!(
                f,
                "project format version {found} is newer than the newest supported version \
                 {supported}; update egui-rad-builder to open it"
            ),
            ProjectError::Invalid(problems) => f.write_str(&problems.join("; ")),
        }
    }
}

impl std::error::Error for ProjectError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ProjectError::Io(e) => Some(e),
            ProjectError::Json(e) => Some(e),
            ProjectError::UnsupportedVersion { .. } | ProjectError::Invalid(_) => None,
        }
    }
}

impl From<std::io::Error> for ProjectError {
    fn from(e: std::io::Error) -> Self {
        ProjectError::Io(e)
    }
}

impl From<serde_json::Error> for ProjectError {
    fn from(e: serde_json::Error) -> Self {
        ProjectError::Json(e)
    }
}

/// Result of [`Project::normalize_widget_ids`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdNormalization {
    /// The next unused numeric widget id after normalization.
    pub next_id: u64,
    /// Whether any duplicate id had to be reassigned.
    pub had_duplicates: bool,
}

/// A problem with the `parent` link of a widget, see [`Project::parent_problems`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParentProblem {
    /// The parent id is not the id of any widget.
    UnknownParent {
        /// The widget with the link.
        widget: WidgetId,
        /// The missing parent.
        parent: WidgetId,
    },
    /// The parent exists but is not a container.
    NotContainer {
        /// The widget with the link.
        widget: WidgetId,
        /// The parent.
        parent: WidgetId,
        /// The kind of the parent.
        kind: WidgetKind,
    },
    /// The parent lies in another dock area. A child takes the area of its parent.
    AreaMismatch {
        /// The widget with the link.
        widget: WidgetId,
        /// The parent.
        parent: WidgetId,
        /// The area of the widget.
        area: DockArea,
        /// The area of the parent.
        parent_area: DockArea,
    },
    /// The widget is its own ancestor.
    Cycle {
        /// A widget on the cycle.
        widget: WidgetId,
    },
}

impl ParentProblem {
    /// The widget whose link has the problem.
    pub fn widget(&self) -> WidgetId {
        match self {
            ParentProblem::UnknownParent { widget, .. }
            | ParentProblem::NotContainer { widget, .. }
            | ParentProblem::AreaMismatch { widget, .. }
            | ParentProblem::Cycle { widget } => *widget,
        }
    }
}

impl fmt::Display for ParentProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParentProblem::UnknownParent { widget, parent } => {
                write!(f, "widget {widget}: parent {parent} does not exist")
            }
            ParentProblem::NotContainer {
                widget,
                parent,
                kind,
            } => write!(
                f,
                "widget {widget}: parent {parent} is a {}, not a container",
                kind.display_name()
            ),
            ParentProblem::AreaMismatch {
                widget,
                parent,
                area,
                parent_area,
            } => write!(
                f,
                "widget {widget}: area {} differs from the area {} of its parent {parent}",
                area.name(),
                parent_area.name()
            ),
            ParentProblem::Cycle { widget } => {
                write!(f, "widget {widget}: it is its own ancestor (parent cycle)")
            }
        }
    }
}

/// The nesting of a project: which widget is nested in which, as indices into the widget list.
struct Nesting {
    /// Index of the first widget with each id.
    index: HashMap<WidgetId, usize>,
    /// The container each widget is nested in; `None` for roots.
    parent: Vec<Option<usize>>,
    /// The children of each widget, in list order.
    kids: Vec<Vec<usize>>,
}

impl Nesting {
    /// Appends the descendants of `at` to `out`: each child followed by its own descendants.
    fn collect_descendants(&self, at: usize, out: &mut Vec<usize>) {
        for &child in &self.kids[at] {
            out.push(child);
            self.collect_descendants(child, out);
        }
    }
}

impl Project {
    /// Serializes the project as pretty-printed JSON (the format the GUI saves).
    pub fn to_json(&self) -> Result<String, ProjectError> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// Serializes the project as compact JSON text that loads back to the same project.
    ///
    /// Same as [`Project::to_json`] except that every widget field, and every prop, that the
    /// loader would fill in with the same value is left out: `size` equal to the kind's default,
    /// `z` equal to the id, `pos` at the origin, `area` Free (kept where the loader would
    /// inherit another one from the parent), `parent` null, and the props equal to the kind's
    /// default props (`props` itself when none is left). See [`Project::from_value`].
    pub fn to_compact_json(&self) -> Result<String, ProjectError> {
        Ok(serde_json::to_string_pretty(&self.to_compact_value()?)?)
    }

    fn to_compact_value(&self) -> Result<Value, ProjectError> {
        let mut value = serde_json::to_value(self)?;
        let Some(Value::Array(list)) = value.get_mut("widgets") else {
            return Ok(value);
        };
        for (raw, w) in list.iter_mut().zip(&self.widgets) {
            let Value::Object(fields) = raw else {
                continue;
            };
            let default_props = serde_json::to_value(w.kind.default_props())?;
            let default_size = serde_json::to_value(w.kind.default_size())?;
            if fields.get("size") == Some(&default_size) {
                fields.remove("size");
            }
            if w.z == w.id.as_z() {
                fields.remove("z");
            }
            if w.pos == egui::Pos2::ZERO {
                fields.remove("pos");
            }
            let parent_area = w.parent.and_then(|p| self.widget(p)).map(|p| p.area);
            if w.area == DockArea::Free && parent_area.is_none_or(|a| a == DockArea::Free) {
                fields.remove("area");
            }
            if w.parent.is_none() {
                fields.remove("parent");
            }
            if let (Some(Value::Object(props)), Value::Object(defaults)) =
                (fields.get_mut("props"), &default_props)
            {
                props.retain(|key, v| defaults.get(key) != Some(v));
                if props.is_empty() {
                    fields.remove("props");
                }
            }
        }
        Ok(value)
    }

    /// Parses a project from JSON. Widget ids are not normalized; see
    /// [`Project::normalize_widget_ids`].
    ///
    /// This is the one loader: see [`Project::from_value`].
    pub fn from_json(json: &str) -> Result<Self, ProjectError> {
        Self::from_value(serde_json::from_str(json)?)
    }

    /// Builds a project from parsed JSON.
    ///
    /// A missing `format_version` means version 1 (v0.2.2), which is migrated to the current
    /// version; a newer version is refused with [`ProjectError::UnsupportedVersion`]. Every
    /// widget field except `kind` may be omitted: id, pos, size, z, area and props are filled
    /// from the kind's defaults, and a partial `props` object is merged over the kind's default
    /// props. A widget with a `parent` and no `area` takes the area of its parent (or of the
    /// nearest ancestor that gives one). The props added after version 1 (`flow`, `striped`, ...)
    /// are filled from the kind defaults like any other missing prop, so a version 1 container,
    /// which has no children, gets `flow` true and generates the code it always did. A widget
    /// with `name_auto: true` (what the MCP get_project writes next to an Auto name) keeps an
    /// Auto name: its `name` is dropped. Nothing is written back to any file.
    pub fn from_value(mut value: Value) -> Result<Self, ProjectError> {
        let Some(root) = value.as_object_mut() else {
            // Not an object: let serde report the type mismatch.
            return Ok(serde_json::from_value(value)?);
        };
        let version = read_format_version(root)?;
        root.insert("format_version".to_owned(), Value::from(FORMAT_VERSION));

        let mut widgets = Vec::new();
        let mut area_given = Vec::new();
        let mut problems = Vec::new();
        if let Some(Value::Array(list)) = root.get_mut("widgets") {
            let mut next_id = next_free_raw_id(list);
            for (i, raw) in std::mem::take(list).into_iter().enumerate() {
                let has_area = raw.get("area").is_some();
                match build_widget(raw, version, &mut next_id) {
                    Ok(w) => {
                        widgets.push(w);
                        area_given.push(has_area);
                    }
                    Err(e) => problems.push(format!("widgets[{i}]: {e}")),
                }
            }
        }
        if !problems.is_empty() {
            return Err(ProjectError::Invalid(problems));
        }
        inherit_missing_areas(&mut widgets, &area_given);
        let mut project: Project = serde_json::from_value(value)?;
        project.widgets = widgets;
        Ok(project)
    }

    /// Reads and parses a project file.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, ProjectError> {
        let json = std::fs::read_to_string(path)?;
        Self::from_json(&json)
    }

    /// Writes the project to `path` as pretty-printed JSON.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), ProjectError> {
        let json = self.to_json()?;
        std::fs::write(path, json)?;
        Ok(())
    }

    /// Returns the next widget id that is greater than every existing id.
    pub fn next_free_id(&self) -> u64 {
        self.widgets
            .iter()
            .map(|w| w.id.as_z() as u64 + 1)
            .max()
            .unwrap_or(1)
    }

    /// Gives every widget a unique id, reassigning duplicates.
    ///
    /// Returns the next unused id and whether any duplicate was found.
    pub fn normalize_widget_ids(&mut self) -> IdNormalization {
        let mut seen = HashSet::new();
        let mut next_id = self.next_free_id();
        let mut had_duplicates = false;

        for w in &mut self.widgets {
            if seen.insert(w.id) {
                continue;
            }

            had_duplicates = true;
            while seen.contains(&WidgetId::new(next_id)) {
                next_id += 1;
            }

            w.id = WidgetId::new(next_id);
            w.z = w.id.as_z();
            seen.insert(w.id);
            next_id += 1;
        }

        IdNormalization {
            next_id,
            had_duplicates,
        }
    }

    /// The widgets nested directly in the container `id`, in list order.
    ///
    /// Only valid parent links count (see [`Widget::parent`]); a widget whose link is not valid is
    /// a root, so every widget is a root or the child of exactly one container, and the nesting is
    /// a forest even when the project holds parent errors ([`Project::parent_problems`]).
    pub fn children(&self, id: WidgetId) -> Vec<&Widget> {
        let nesting = self.nesting();
        let Some(&at) = nesting.index.get(&id) else {
            return Vec::new();
        };
        nesting.kids[at].iter().map(|&i| &self.widgets[i]).collect()
    }

    /// Every widget nested in the container `id`, at any depth, as ids: the children in list
    /// order, each followed by its own descendants.
    pub fn descendants(&self, id: WidgetId) -> Vec<WidgetId> {
        let nesting = self.nesting();
        let mut out = Vec::new();
        if let Some(&at) = nesting.index.get(&id) {
            nesting.collect_descendants(at, &mut out);
        }
        out.into_iter().map(|i| self.widgets[i].id).collect()
    }

    /// The widgets of dock area `area` that are not nested in a container, in list order.
    pub fn roots(&self, area: DockArea) -> Vec<&Widget> {
        let nesting = self.nesting();
        self.widgets
            .iter()
            .enumerate()
            .filter(|(i, w)| w.area == area && nesting.parent[*i].is_none())
            .map(|(_, w)| w)
            .collect()
    }

    /// The container widget `id` is nested in, if it is nested.
    pub fn parent_of(&self, id: WidgetId) -> Option<&Widget> {
        let nesting = self.nesting();
        let at = *nesting.index.get(&id)?;
        nesting.parent[at].map(|p| &self.widgets[p])
    }

    /// For each widget of the list, the index of the container it is nested in; the nesting of
    /// [`Project::children`].
    pub(crate) fn parent_indices(&self) -> Vec<Option<usize>> {
        self.nesting().parent
    }

    /// The Name of every widget, by index into [`Project::widgets`].
    ///
    /// A widget with a (non-empty) Typed name ([`Widget::name`]) has it as is. Any other widget has
    /// an Auto name: [`WidgetKind::field_base`] and `_<id>` (`text_7`), preceded by its parent
    /// chain joined with `_` (`w2_g5_text_7`). Walking up the valid parent links (see
    /// [`Project::children`]), each visible container adds its [`WidgetKind::name_code`] and id
    /// (`w2`, `g5`, `ch3`, `sb4`), a Layout kind adds nothing, and the walk stops at the nearest
    /// ancestor with a Typed name, which adds that name (`settings_g5_text_7`).
    ///
    /// An Auto name already taken by a Typed name, or by the Auto name of a widget earlier in the
    /// list, takes the first free `_2`, `_3`… suffix (one that is no other widget's Name). Typed
    /// names are never changed here, so two widgets with the same Typed name (which only a hand
    /// edited file can hold) keep it; [`crate::ops::rename_widget`] refuses to make one. The
    /// result depends only on the project, in list order.
    pub fn names(&self) -> Vec<String> {
        let parents = self.parent_indices();
        let typed = |i: usize| {
            self.widgets[i]
                .name
                .as_deref()
                .filter(|name| !name.is_empty())
        };
        let raw: Vec<Option<String>> = (0..self.widgets.len())
            .map(|i| {
                typed(i)
                    .is_none()
                    .then(|| self.raw_auto_name(i, &parents, typed))
            })
            .collect();

        // Taken: every Typed name, and each raw Auto name for the first widget that has it.
        let mut taken: HashSet<String> = (0..self.widgets.len())
            .filter_map(|i| typed(i).map(str::to_owned))
            .collect();
        let mut keeps_raw = vec![false; self.widgets.len()];
        for (i, auto) in raw.iter().enumerate() {
            if let Some(auto) = auto
                && !taken.contains(auto)
            {
                taken.insert(auto.clone());
                keeps_raw[i] = true;
            }
        }
        raw.into_iter()
            .enumerate()
            .map(|(i, auto)| match auto {
                None => typed(i).unwrap_or_default().to_owned(),
                Some(auto) if keeps_raw[i] => auto,
                Some(auto) => {
                    let free = (2u64..)
                        .map(|n| format!("{auto}_{n}"))
                        .find(|candidate| !taken.contains(candidate))
                        .unwrap_or(auto);
                    taken.insert(free.clone());
                    free
                }
            })
            .collect()
    }

    /// The Name of the widget `id` (see [`Project::names`]), if it exists.
    pub fn name_of(&self, id: WidgetId) -> Option<String> {
        let at = self.widgets.iter().position(|w| w.id == id)?;
        self.names().into_iter().nth(at)
    }

    /// The Auto name of the widget at index `i` before any collision suffix: its field base and
    /// id, preceded by the codes of its visible containers up to the nearest one with a Typed
    /// name (`typed`), whose name ends the walk.
    fn raw_auto_name<'a>(
        &'a self,
        i: usize,
        parents: &[Option<usize>],
        typed: impl Fn(usize) -> Option<&'a str>,
    ) -> String {
        let w = &self.widgets[i];
        let mut parts = vec![format!("{}_{}", w.kind.field_base(), w.id)];
        let mut at = i;
        // The nesting is a forest, so the walk ends at a root.
        while let Some(p) = parents[at] {
            if let Some(name) = typed(p) {
                parts.push(name.to_owned());
                break;
            }
            let container = &self.widgets[p];
            if let Some(code) = container.kind.name_code() {
                parts.push(format!("{code}{}", container.id));
            }
            at = p;
        }
        parts.reverse();
        parts.join("_")
    }

    /// Whether the widget `id` exists and is a container (see [`WidgetKind::is_container`]).
    pub fn is_container(&self, id: WidgetId) -> bool {
        self.widget(id).is_some_and(|w| w.kind.is_container())
    }

    /// Indices into [`Project::widgets`] in the order the canvas draws them: a container comes
    /// before its children, and siblings (and roots) are ordered by `z`, equal `z` keeping list
    /// order. The list itself is never reordered.
    pub fn draw_order(&self) -> Vec<usize> {
        let nesting = self.nesting();
        let by_z = |ids: &mut Vec<usize>| ids.sort_by_key(|&i| self.widgets[i].z);
        let mut roots: Vec<usize> = (0..self.widgets.len())
            .filter(|&i| nesting.parent[i].is_none())
            .collect();
        by_z(&mut roots);
        let mut order = Vec::with_capacity(self.widgets.len());
        let mut stack: Vec<usize> = roots.into_iter().rev().collect();
        while let Some(i) = stack.pop() {
            order.push(i);
            let mut kids = nesting.kids[i].clone();
            by_z(&mut kids);
            stack.extend(kids.into_iter().rev());
        }
        order
    }

    /// The rect each widget is drawn in, by index into [`Project::widgets`], in canvas
    /// coordinates: its own rect, with a filled axis stretched to the far edge of its parent's
    /// content ([`Widget::filled_size`], [`Widget::content_rect_in`] of the parent's own drawn
    /// rect, so a filled child of a filled container follows it). `room` gives the content size
    /// of a dock area, the room of its roots: [`Project::canvas_room`] for the Canvas. The roots of
    /// an area without one, and the children of a container that places them in a flow (egui
    /// places them), keep their own rect.
    pub fn effective_rects(&self, room: impl Fn(DockArea) -> Option<Vec2>) -> Vec<egui::Rect> {
        let parents = self.parent_indices();
        let mut rects: Vec<egui::Rect> = self
            .widgets
            .iter()
            .map(|w| egui::Rect::from_min_size(w.pos, w.size))
            .collect();
        // A container comes before its children, so its rect is known when theirs is computed.
        for i in self.draw_order() {
            let w = &self.widgets[i];
            let far = match parents[i] {
                None => room(w.area).map(|room| room.to_pos2()),
                Some(p) if self.widgets[p].places_children_in_flow() => None,
                Some(p) => Some(self.widgets[p].content_rect_in(rects[p]).max),
            };
            if let Some(far) = far {
                rects[i] = egui::Rect::from_min_size(w.pos, w.filled_size(far - w.pos));
            }
        }
        rects
    }

    /// The room of the roots of `area` known from the project alone: the Canvas
    /// (`canvas_size`) for the Center and Free areas, nothing for a dock panel, whose size egui
    /// decides.
    pub fn canvas_room(&self, area: DockArea) -> Option<Vec2> {
        matches!(area, DockArea::Center | DockArea::Free).then_some(self.canvas_size)
    }

    /// Every problem with the `parent` links of the widgets, in list order: a parent that does not
    /// exist, a parent that is not a container, a parent in another dock area, and widgets that
    /// are their own ancestor (each widget on a cycle is reported). The widgets with a problem are
    /// drawn and generated as roots.
    pub fn parent_problems(&self) -> Vec<ParentProblem> {
        let mut problems = Vec::new();
        for w in &self.widgets {
            let Some(parent_id) = w.parent else {
                continue;
            };
            match self.widget(parent_id) {
                None => problems.push(ParentProblem::UnknownParent {
                    widget: w.id,
                    parent: parent_id,
                }),
                Some(parent) if !parent.kind.is_container() => {
                    problems.push(ParentProblem::NotContainer {
                        widget: w.id,
                        parent: parent_id,
                        kind: parent.kind,
                    })
                }
                Some(parent) if parent.area != w.area => {
                    problems.push(ParentProblem::AreaMismatch {
                        widget: w.id,
                        parent: parent_id,
                        area: w.area,
                        parent_area: parent.area,
                    })
                }
                Some(_) => {}
            }
            if self.is_own_ancestor(w) {
                problems.push(ParentProblem::Cycle { widget: w.id });
            }
        }
        problems
    }

    /// Layout warnings about widgets placed by x/y, one message per finding: two siblings whose
    /// rects overlap, a widget that lies inside a container's rect without being its child (it is
    /// drawn over the container's frame), a `Free` or `Center` widget that sticks out of the
    /// canvas and a child that sticks out of its parent. Children of a container that places them
    /// in flow ([`Widget::places_children_in_flow`]) are skipped, since their x/y mean nothing. A
    /// filled widget is checked in the rect it is drawn in ([`Project::effective_rects`]).
    pub fn layout_warnings(&self) -> Vec<String> {
        // Rects closer than this to touching do not overlap, and a widget this far out still fits.
        const TOLERANCE: f32 = 2.0;
        let parents = self.parent_indices();
        let widgets = &self.widgets;
        let at = |i: usize| format!("widgets[{i}] (id {}, {:?})", widgets[i].id, widgets[i].kind);
        // A filled widget is checked where it is drawn: stretched to its parent's content.
        let rects = self.effective_rects(|area| self.canvas_room(area));
        let rect = |i: usize| rects[i];
        let finite = |i: usize| rect(i).min.is_finite() && rect(i).max.is_finite();
        let in_flow = |i: usize| parents[i].is_some_and(|p| widgets[p].places_children_in_flow());
        let placed: Vec<usize> = (0..widgets.len())
            .filter(|&i| finite(i) && !in_flow(i))
            .collect();
        let is_ancestor = |anc: usize, mut i: usize| {
            for _ in 0..widgets.len() {
                match parents[i] {
                    Some(p) if p == anc => return true,
                    Some(p) => i = p,
                    None => return false,
                }
            }
            false
        };
        let contains = |outer: egui::Rect, inner: egui::Rect| {
            inner.min.x >= outer.min.x - TOLERANCE
                && inner.min.y >= outer.min.y - TOLERANCE
                && inner.max.x <= outer.max.x + TOLERANCE
                && inner.max.y <= outer.max.y + TOLERANCE
        };
        let mut warnings = Vec::new();
        let mut covered: HashSet<(usize, usize)> = HashSet::new();
        for &i in &placed {
            let r = rect(i);
            // The smallest container whose rect holds the widget, that it is not nested in.
            let host = placed
                .iter()
                .copied()
                .filter(|&c| {
                    c != i
                        && widgets[c].kind.is_container()
                        && widgets[c].area == widgets[i].area
                        && parents[i] != Some(c)
                        && !is_ancestor(c, i)
                        && !is_ancestor(i, c)
                        && contains(rect(c), r)
                })
                .min_by(|&a, &b| {
                    let (a, b) = (rect(a).area(), rect(b).area());
                    a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal)
                });
            if let Some(c) = host {
                covered.insert((i.min(c), i.max(c)));
                warnings.push(format!(
                    "{}: lies inside container {} ({}) but is not its child",
                    at(i),
                    widgets[c].id,
                    widgets[c].kind.display_name()
                ));
            }
            if matches!(widgets[i].area, DockArea::Free | DockArea::Center) {
                let canvas = egui::Rect::from_min_size(egui::Pos2::ZERO, self.canvas_size);
                if canvas.is_positive() && !contains(canvas, r) {
                    warnings.push(format!(
                        "{}: extends outside the canvas ({} x {})",
                        at(i),
                        self.canvas_size.x,
                        self.canvas_size.y
                    ));
                }
            }
            if let Some(p) = parents[i]
                && finite(p)
                && !contains(rect(p), r)
            {
                warnings.push(format!(
                    "{}: lies outside the rect of its parent {} ({})",
                    at(i),
                    widgets[p].id,
                    widgets[p].kind.display_name()
                ));
            }
        }
        for (n, &i) in placed.iter().enumerate() {
            for &j in &placed[n + 1..] {
                if parents[i] != parents[j]
                    || widgets[i].area != widgets[j].area
                    || covered.contains(&(i, j))
                {
                    continue;
                }
                let o = rect(i).intersect(rect(j));
                if o.width() > TOLERANCE && o.height() > TOLERANCE {
                    warnings.push(format!(
                        "{} overlaps {} ({} x {} px)",
                        at(i),
                        at(j),
                        o.width().round(),
                        o.height().round()
                    ));
                }
            }
        }
        warnings
    }

    /// Whether following the parent links up from `w` leads back to `w`.
    fn is_own_ancestor(&self, w: &Widget) -> bool {
        let mut current = w;
        for _ in 0..self.widgets.len() {
            let Some(parent) = current.parent.and_then(|id| self.widget(id)) else {
                return false;
            };
            if parent.id == w.id {
                return true;
            }
            current = parent;
        }
        false
    }

    /// The nesting forest: the parent link of every widget that counts, and the children of every
    /// widget. A link counts when the parent exists, is another container of the same dock area
    /// and the link does not close a cycle.
    fn nesting(&self) -> Nesting {
        let mut index = HashMap::new();
        for (i, w) in self.widgets.iter().enumerate() {
            index.entry(w.id).or_insert(i);
        }
        let link = |i: usize| -> Option<usize> {
            let w = &self.widgets[i];
            let parent = *index.get(&w.parent?)?;
            let p = &self.widgets[parent];
            (p.id != w.id && p.kind.is_container() && p.area == w.area).then_some(parent)
        };
        let parent: Vec<Option<usize>> = (0..self.widgets.len())
            .map(|i| {
                let first = link(i)?;
                // Walking up from the parent must not come back to this widget; if it does, the
                // link closes a cycle and does not count. A walk longer than the list loops
                // above this widget without including it.
                let mut current = first;
                for _ in 0..self.widgets.len() {
                    match link(current) {
                        Some(next) if next == i => return None,
                        Some(next) => current = next,
                        None => break,
                    }
                }
                Some(first)
            })
            .collect();
        let mut kids = vec![Vec::new(); self.widgets.len()];
        for (child, parent) in parent.iter().enumerate() {
            if let Some(parent) = parent {
                kids[*parent].push(child);
            }
        }
        Nesting {
            index,
            parent,
            kids,
        }
    }

    /// Returns the widget with the given id, if any.
    pub fn widget(&self, id: WidgetId) -> Option<&Widget> {
        self.widgets.iter().find(|w| w.id == id)
    }

    /// Returns the widget with the given id mutably, if any.
    pub fn widget_mut(&mut self, id: WidgetId) -> Option<&mut Widget> {
        self.widgets.iter_mut().find(|w| w.id == id)
    }
}

/// Reads `format_version` (missing means 1) and refuses versions this build cannot read.
fn read_format_version(root: &Map<String, Value>) -> Result<u64, ProjectError> {
    let Some(v) = root.get("format_version") else {
        return Ok(1);
    };
    let Some(found) = v.as_u64().filter(|n| *n >= 1) else {
        return Err(ProjectError::Invalid(vec![format!(
            "format_version must be a whole number of at least 1, got {v}"
        )]));
    };
    if found > u64::from(FORMAT_VERSION) {
        return Err(ProjectError::UnsupportedVersion {
            found,
            supported: FORMAT_VERSION,
        });
    }
    Ok(found)
}

/// The id to give the first widget that has none: one above the largest id in the list.
fn next_free_raw_id(list: &[Value]) -> u64 {
    list.iter()
        .filter_map(|w| w.get("id").and_then(Value::as_u64))
        .max()
        .map_or(1, |m| m.saturating_add(1))
}

/// Migrates, fills and parses one widget. The error text does not name the widget index.
fn build_widget(raw: Value, version: u64, next_id: &mut u64) -> Result<Widget, String> {
    let Value::Object(mut w) = raw else {
        return Err("expected an object".to_owned());
    };
    let kind_value = w
        .get("kind")
        .ok_or_else(|| "missing field `kind`".to_owned())?;
    let kind: WidgetKind =
        serde_json::from_value(kind_value.clone()).map_err(|e| format!("kind: {e}"))?;

    if version < 2 {
        migrate_v1_props(kind, &mut w);
    }
    drop_auto_name(&mut w)?;
    fill_widget(kind, &mut w, next_id)?;
    serde_json::from_value(Value::Object(w)).map_err(|e| e.to_string())
}

/// Reads `name_auto`, the marker the MCP get_project writes next to the `name` of a widget with
/// an Auto name. `true` drops both, so the widget keeps an Auto name (Auto names are never
/// stored); `false`, `null` or no marker keep `name` as the Typed name.
fn drop_auto_name(widget: &mut Map<String, Value>) -> Result<(), String> {
    match widget.remove("name_auto") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => Ok(()),
        Some(Value::Bool(true)) => {
            widget.remove("name");
            Ok(())
        }
        Some(other) => Err(format!("name_auto: expected a boolean, got {other}")),
    }
}

/// v1 to v2: give the props introduced in v2 the values that reproduce v0.2.2 output.
fn migrate_v1_props(kind: WidgetKind, widget: &mut Map<String, Value>) {
    let Some(Value::Object(props)) = widget.get_mut("props") else {
        return;
    };
    match kind {
        WidgetKind::TextEdit | WidgetKind::TextArea => {
            props
                .entry("hint")
                .or_insert_with(|| Value::String(String::new()));
        }
        WidgetKind::Password => {
            props
                .entry("hint")
                .or_insert_with(|| Value::String("password".to_owned()));
        }
        WidgetKind::Spinner => {
            props.insert("text".to_owned(), Value::String(String::new()));
        }
        _ => {}
    }
}

/// A widget that has a `parent` and no `area` in the file takes the area of its parent, or of the
/// nearest ancestor that has one; an ancestor chain without any stays in the default area.
fn inherit_missing_areas(widgets: &mut [Widget], area_given: &[bool]) {
    let mut index = HashMap::new();
    for (i, w) in widgets.iter().enumerate() {
        index.entry(w.id).or_insert(i);
    }
    let inherited: Vec<Option<DockArea>> = (0..widgets.len())
        .map(|i| {
            if area_given[i] {
                return None;
            }
            let mut current = i;
            // A chain longer than the list is a cycle without an ancestor that gives an area.
            for _ in 0..widgets.len() {
                let parent = *index.get(&widgets[current].parent?)?;
                if area_given[parent] {
                    return Some(widgets[parent].area);
                }
                current = parent;
            }
            None
        })
        .collect();
    for (w, area) in widgets.iter_mut().zip(inherited) {
        if let Some(area) = area {
            w.area = area;
        }
    }
}

/// Serializes a built-in default; these types always serialize.
fn default_value<T: Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

/// Fills every missing widget field, and every missing prop, from the kind's defaults.
fn fill_widget(
    kind: WidgetKind,
    w: &mut Map<String, Value>,
    next_id: &mut u64,
) -> Result<(), String> {
    if !w.contains_key("id") {
        w.insert("id".to_owned(), Value::from(*next_id));
        *next_id += 1;
    }
    if !w.contains_key("z") {
        let z = w.get("id").cloned().unwrap_or(Value::Null);
        w.insert("z".to_owned(), z);
    }
    w.entry("pos")
        .or_insert_with(|| default_value(&pos2(0.0, 0.0)));
    w.entry("size")
        .or_insert_with(|| default_value(&kind.default_size()));
    w.entry("area")
        .or_insert_with(|| default_value(&DockArea::Free));

    let Value::Object(mut props) = default_value(&kind.default_props()) else {
        return Err("internal error: default props are not an object".to_owned());
    };
    match w.remove("props") {
        None | Some(Value::Null) => {}
        Some(Value::Object(given)) => props.extend(given),
        Some(other) => {
            return Err(format!("props: expected an object, got {other}"));
        }
    }
    w.insert("props".to_owned(), Value::Object(props));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    fn widget(id: u64) -> Widget {
        Widget {
            id: WidgetId::new(id),
            kind: WidgetKind::Button,
            pos: pos2(1.0, 2.0),
            size: vec2(10.0, 20.0),
            z: id as i32,
            area: Default::default(),
            props: WidgetKind::Button.default_props(),
            parent: None,
            name: None,
        }
    }

    #[test]
    fn json_round_trip() {
        let mut p = Project::default();
        p.widgets.push(widget(1));
        p.widgets.push(widget(2));
        let json = p.to_json().unwrap();
        assert_eq!(Project::from_json(&json).unwrap(), p);
    }

    #[test]
    fn from_json_reports_parse_error() {
        assert!(matches!(
            Project::from_json("not json"),
            Err(ProjectError::Json(_))
        ));
    }

    #[test]
    fn save_and_load_file() {
        let mut p = Project::default();
        p.widgets.push(widget(7));
        let path = std::env::temp_dir().join(format!("rad_project_{}.json", std::process::id()));
        p.save(&path).unwrap();
        let loaded = Project::load(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert_eq!(loaded, p);
    }

    #[test]
    fn load_missing_file_is_io_error() {
        let path = std::env::temp_dir().join("rad_project_does_not_exist.json");
        assert!(matches!(Project::load(&path), Err(ProjectError::Io(_))));
    }

    #[test]
    fn next_free_id_is_above_max() {
        let mut p = Project::default();
        assert_eq!(p.next_free_id(), 1);
        p.widgets.push(widget(4));
        p.widgets.push(widget(2));
        assert_eq!(p.next_free_id(), 5);
    }

    #[test]
    fn normalize_reassigns_duplicates() {
        let mut p = Project::default();
        p.widgets.push(widget(1));
        p.widgets.push(widget(1));
        p.widgets.push(widget(2));
        let n = p.normalize_widget_ids();
        assert!(n.had_duplicates);
        assert_eq!(n.next_id, 4);
        let ids: Vec<u64> = p.widgets.iter().map(|w| w.id.get()).collect();
        assert_eq!(ids, vec![1, 3, 2]);
        assert_eq!(p.widgets[1].z, 3);
    }

    #[test]
    fn normalize_leaves_unique_ids() {
        let mut p = Project::default();
        p.widgets.push(widget(1));
        p.widgets.push(widget(2));
        let before = p.clone();
        let n = p.normalize_widget_ids();
        assert!(!n.had_duplicates);
        assert_eq!(n.next_id, 3);
        assert_eq!(p, before);
    }

    #[test]
    fn widget_lookup() {
        let mut p = Project::default();
        p.widgets.push(widget(1));
        assert!(p.widget(WidgetId::new(1)).is_some());
        assert!(p.widget(WidgetId::new(2)).is_none());
        p.widget_mut(WidgetId::new(1)).unwrap().pos.x = 5.0;
        assert_eq!(p.widgets[0].pos.x, 5.0);
    }

    /// A widget of `kind` in `area`, nested in `parent`.
    fn node(id: u64, kind: WidgetKind, area: DockArea, parent: Option<u64>) -> Widget {
        Widget {
            id: WidgetId::new(id),
            kind,
            pos: pos2(0.0, 0.0),
            size: kind.default_size(),
            z: id as i32,
            area,
            props: kind.default_props(),
            parent: parent.map(WidgetId::new),
            name: None,
        }
    }

    fn project_of(widgets: Vec<Widget>) -> Project {
        Project {
            widgets,
            ..Project::default()
        }
    }

    fn ids(widgets: &[&Widget]) -> Vec<u64> {
        widgets.iter().map(|w| w.id.get()).collect()
    }

    fn raw_ids(ids: Vec<WidgetId>) -> Vec<u64> {
        ids.into_iter().map(|id| id.get()).collect()
    }

    /// 1 Group (Free) > [2 Button, 3 CollapsingHeader > [4 Label, 5 Group > 6 Label], 7 Label];
    /// 8 Label (Free root); 9 Window (Top) > 10 Label (Top); 11 Label (Top root).
    fn tree() -> Project {
        use DockArea::{Free, Top};
        project_of(vec![
            node(1, WidgetKind::Group, Free, None),
            node(2, WidgetKind::Button, Free, Some(1)),
            node(3, WidgetKind::CollapsingHeader, Free, Some(1)),
            node(4, WidgetKind::Label, Free, Some(3)),
            node(5, WidgetKind::Group, Free, Some(3)),
            node(6, WidgetKind::Label, Free, Some(5)),
            node(7, WidgetKind::Label, Free, Some(1)),
            node(8, WidgetKind::Label, Free, None),
            node(9, WidgetKind::Window, Top, None),
            node(10, WidgetKind::Label, Top, Some(9)),
            node(11, WidgetKind::Label, Top, None),
        ])
    }

    #[test]
    fn children_descendants_and_roots_follow_the_list() {
        let p = tree();
        assert_eq!(ids(&p.children(WidgetId::new(1))), vec![2, 3, 7]);
        assert_eq!(ids(&p.children(WidgetId::new(3))), vec![4, 5]);
        assert!(p.children(WidgetId::new(2)).is_empty());
        assert!(p.children(WidgetId::new(99)).is_empty());
        // Each child is followed by its own descendants.
        assert_eq!(
            raw_ids(p.descendants(WidgetId::new(1))),
            vec![2, 3, 4, 5, 6, 7]
        );
        assert_eq!(raw_ids(p.descendants(WidgetId::new(5))), vec![6]);
        assert!(p.descendants(WidgetId::new(6)).is_empty());
        assert!(p.descendants(WidgetId::new(99)).is_empty());
        assert_eq!(ids(&p.roots(DockArea::Free)), vec![1, 8]);
        assert_eq!(ids(&p.roots(DockArea::Top)), vec![9, 11]);
        assert!(p.roots(DockArea::Left).is_empty());
        assert_eq!(p.parent_of(WidgetId::new(6)).map(|w| w.id.get()), Some(5));
        assert!(p.parent_of(WidgetId::new(1)).is_none());
        assert!(p.parent_of(WidgetId::new(99)).is_none());
        assert!(p.parent_problems().is_empty());
    }

    #[test]
    fn children_keep_list_order_not_id_or_z_order() {
        let mut p = tree();
        // Reorder the list and the z values: the children of the Group in list order.
        p.widgets.swap(1, 6);
        p.widgets[1].z = 50;
        assert_eq!(ids(&p.children(WidgetId::new(1))), vec![7, 3, 2]);
        assert_eq!(p.widgets[1].id.get(), 7);
    }

    #[test]
    fn is_container_by_id() {
        let p = tree();
        assert!(p.is_container(WidgetId::new(1)));
        assert!(p.is_container(WidgetId::new(3)));
        assert!(p.is_container(WidgetId::new(9)));
        assert!(!p.is_container(WidgetId::new(2)));
        assert!(!p.is_container(WidgetId::new(99)));
    }

    #[test]
    fn parent_problems_report_every_kind_of_bad_link() {
        use DockArea::{Free, Left};
        let mut p = tree();
        assert!(p.parent_problems().is_empty());
        // 12: parent does not exist. 13: parent is a Label. 14: parent in another area.
        p.widgets.push(node(12, WidgetKind::Label, Free, Some(99)));
        p.widgets.push(node(13, WidgetKind::Label, Free, Some(8)));
        p.widgets.push(node(14, WidgetKind::Label, Left, Some(1)));
        // 15 and 16 are each other's parents; 17 is its own parent.
        p.widgets.push(node(15, WidgetKind::Group, Free, Some(16)));
        p.widgets.push(node(16, WidgetKind::Group, Free, Some(15)));
        p.widgets.push(node(17, WidgetKind::Group, Free, Some(17)));
        // 18 hangs off the cycle without being part of it.
        p.widgets.push(node(18, WidgetKind::Label, Free, Some(15)));
        assert_eq!(
            p.parent_problems(),
            vec![
                ParentProblem::UnknownParent {
                    widget: WidgetId::new(12),
                    parent: WidgetId::new(99)
                },
                ParentProblem::NotContainer {
                    widget: WidgetId::new(13),
                    parent: WidgetId::new(8),
                    kind: WidgetKind::Label
                },
                ParentProblem::AreaMismatch {
                    widget: WidgetId::new(14),
                    parent: WidgetId::new(1),
                    area: Left,
                    parent_area: Free
                },
                ParentProblem::Cycle {
                    widget: WidgetId::new(15)
                },
                ParentProblem::Cycle {
                    widget: WidgetId::new(16)
                },
                ParentProblem::Cycle {
                    widget: WidgetId::new(17)
                },
            ]
        );
        let messages: Vec<String> = p.parent_problems().iter().map(|e| e.to_string()).collect();
        assert_eq!(messages[0], "widget 12: parent 99 does not exist");
        assert_eq!(
            messages[1],
            "widget 13: parent 8 is a Label, not a container"
        );
        assert_eq!(
            messages[2],
            "widget 14: area Left differs from the area Free of its parent 1"
        );
        assert!(messages[3].starts_with("widget 15: "));
        assert_eq!(p.parent_problems()[3].widget(), WidgetId::new(15));
    }

    #[test]
    fn a_widget_with_a_bad_link_is_a_root_so_nothing_is_lost() {
        use DockArea::{Free, Left};
        let mut p = tree();
        p.widgets.push(node(12, WidgetKind::Label, Free, Some(99)));
        p.widgets.push(node(13, WidgetKind::Label, Free, Some(8)));
        p.widgets.push(node(14, WidgetKind::Label, Left, Some(1)));
        p.widgets.push(node(15, WidgetKind::Group, Free, Some(16)));
        p.widgets.push(node(16, WidgetKind::Group, Free, Some(15)));
        p.widgets.push(node(17, WidgetKind::Group, Free, Some(17)));
        p.widgets.push(node(18, WidgetKind::Label, Free, Some(15)));
        assert_eq!(ids(&p.roots(Free)), vec![1, 8, 12, 13, 15, 16, 17]);
        assert_eq!(ids(&p.roots(Left)), vec![14]);
        // The cycle is cut: both members are roots and the widget below one is its child.
        assert_eq!(ids(&p.children(WidgetId::new(15))), vec![18]);
        assert!(p.children(WidgetId::new(16)).is_empty());
        assert!(p.children(WidgetId::new(17)).is_empty());
        // Every widget is in the draw order once.
        let mut order = p.draw_order();
        order.sort_unstable();
        assert_eq!(order, (0..p.widgets.len()).collect::<Vec<_>>());
    }

    #[test]
    fn draw_order_puts_parents_first_and_sorts_siblings_by_z() {
        let mut p = tree();
        // Raise the Group above the other roots, push its first child above its later ones, and
        // lower the root 8 below everything: the list does not change.
        p.widgets[0].z = 30; // 1
        p.widgets[1].z = 9; // 2
        p.widgets[2].z = 5; // 3
        p.widgets[6].z = 7; // 7
        p.widgets[7].z = -4; // 8
        let list_before: Vec<u64> = p.widgets.iter().map(|w| w.id.get()).collect();
        let order: Vec<u64> = p
            .draw_order()
            .into_iter()
            .map(|i| p.widgets[i].id.get())
            .collect();
        // Roots by z: 8 (-4), 9 (9), 11 (11), 1 (30); each followed by its subtree, siblings by
        // z: 3 (5), 7 (7), 2 (9); 3's children 4, 5 (z 4 and 5).
        assert_eq!(order, vec![8, 9, 10, 11, 1, 3, 4, 5, 6, 7, 2]);
        let list_after: Vec<u64> = p.widgets.iter().map(|w| w.id.get()).collect();
        assert_eq!(list_before, list_after);
        // A parent always precedes its children.
        for (at, id) in order.iter().enumerate() {
            if let Some(parent) = p.parent_of(WidgetId::new(*id)) {
                let parent_at = order.iter().position(|o| *o == parent.id.get()).unwrap();
                assert!(parent_at < at, "{id}");
            }
        }
    }

    #[test]
    fn equal_z_keeps_list_order() {
        let mut p = tree();
        for w in &mut p.widgets {
            w.z = 0;
        }
        let order: Vec<u64> = p
            .draw_order()
            .into_iter()
            .map(|i| p.widgets[i].id.get())
            .collect();
        assert_eq!(order, vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
    }

    fn load(json: &str) -> Project {
        Project::from_json(json).unwrap()
    }

    #[test]
    fn a_child_without_area_inherits_the_area_of_its_parent() {
        let p = load(
            r#"{"widgets": [
                {"id": 3, "kind": {"t": "Label"}, "parent": 2},
                {"id": 2, "kind": {"t": "Group"}, "parent": 1},
                {"id": 1, "kind": {"t": "Window"}, "area": "Left"},
                {"id": 4, "kind": {"t": "Label"}, "parent": 1, "area": "Top"},
                {"id": 5, "kind": {"t": "Label"}, "parent": 9},
                {"id": 6, "kind": {"t": "Label"}}
            ], "canvas_size": [700.0, 600.0], "panel_top_enabled": false,
            "panel_bottom_enabled": false, "panel_left_enabled": false,
            "panel_right_enabled": false}"#,
        );
        let area = |id: u64| p.widget(WidgetId::new(id)).unwrap().area;
        // Through the parent that omits its own area as well, whatever the list order.
        assert_eq!(area(3), DockArea::Left);
        assert_eq!(area(2), DockArea::Left);
        assert_eq!(area(1), DockArea::Left);
        // An area that is given is kept, even when it differs from the parent's.
        assert_eq!(area(4), DockArea::Top);
        // No parent to inherit from: the default area.
        assert_eq!(area(5), DockArea::Free);
        assert_eq!(area(6), DockArea::Free);
        // The inherited areas make the links valid; the explicit mismatch is reported.
        assert_eq!(
            p.parent_problems(),
            vec![
                ParentProblem::AreaMismatch {
                    widget: WidgetId::new(4),
                    parent: WidgetId::new(1),
                    area: DockArea::Top,
                    parent_area: DockArea::Left
                },
                ParentProblem::UnknownParent {
                    widget: WidgetId::new(5),
                    parent: WidgetId::new(9)
                },
            ]
        );
    }

    #[test]
    fn area_inheritance_survives_parent_cycles() {
        let p = load(
            r#"{"widgets": [
                {"id": 1, "kind": {"t": "Group"}, "parent": 2},
                {"id": 2, "kind": {"t": "Group"}, "parent": 1}
            ], "canvas_size": [10.0, 10.0], "panel_top_enabled": false,
            "panel_bottom_enabled": false, "panel_left_enabled": false,
            "panel_right_enabled": false}"#,
        );
        assert!(p.widgets.iter().all(|w| w.area == DockArea::Free));
        assert_eq!(p.parent_problems().len(), 2);
    }

    #[test]
    fn parent_links_round_trip_through_json() {
        let p = tree();
        let again = Project::from_json(&p.to_json().unwrap()).unwrap();
        assert_eq!(again, p);
    }

    /// A `kind` widget at (`x`, `y`) of size (`w`, `h`) in the Free area, nested in `parent`.
    fn placed(
        id: u64,
        kind: WidgetKind,
        rect: (f32, f32, f32, f32),
        parent: Option<u64>,
    ) -> Widget {
        let mut widget = node(id, kind, DockArea::Free, parent);
        widget.pos = pos2(rect.0, rect.1);
        widget.size = vec2(rect.2, rect.3);
        widget
    }

    fn warned(widgets: Vec<Widget>) -> Vec<String> {
        project_of(widgets).layout_warnings()
    }

    #[test]
    fn overlapping_siblings_warn_but_touching_ones_do_not() {
        let w = warned(vec![
            placed(1, WidgetKind::Button, (0.0, 0.0, 100.0, 30.0), None),
            placed(2, WidgetKind::Button, (50.0, 10.0, 100.0, 30.0), None),
            placed(3, WidgetKind::Button, (100.0, 100.0, 50.0, 30.0), None),
            placed(4, WidgetKind::Button, (150.0, 100.0, 50.0, 30.0), None),
            placed(5, WidgetKind::Button, (198.5, 100.0, 50.0, 30.0), None),
        ]);
        assert!(
            w.iter()
                .any(|m| m.contains("id 1,") && m.contains("overlaps") && m.contains("id 2,")),
            "{w:?}"
        );
        // Touching (3 and 4) or within the tolerance (4 and 5 overlap 1.5 px) do not warn.
        assert_eq!(
            w.iter().filter(|m| m.contains("overlaps")).count(),
            1,
            "{w:?}"
        );
    }

    #[test]
    fn a_widget_over_a_container_frame_names_the_container() {
        let w = warned(vec![
            placed(1, WidgetKind::Group, (10.0, 10.0, 200.0, 150.0), None),
            placed(2, WidgetKind::Button, (20.0, 40.0, 80.0, 30.0), None),
        ]);
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(
            w[0].contains("id 2, Button")
                && w[0].contains("lies inside container 1 (Group) but is not its child"),
            "{w:?}"
        );
        // Once it is the child, the warning goes away.
        let w = warned(vec![
            placed(1, WidgetKind::Group, (10.0, 10.0, 200.0, 150.0), None).with_flow(false),
            placed(2, WidgetKind::Button, (20.0, 40.0, 80.0, 30.0), Some(1)),
        ]);
        assert!(w.is_empty(), "{w:?}");
    }

    #[test]
    fn widgets_outside_the_canvas_warn_in_free_and_center_only() {
        let mut top = placed(2, WidgetKind::Label, (-20.0, 0.0, 50.0, 20.0), None);
        top.area = DockArea::Top;
        let mut center = placed(3, WidgetKind::Label, (0.0, 590.0, 50.0, 20.0), None);
        center.area = DockArea::Center;
        let w = warned(vec![
            placed(1, WidgetKind::Label, (680.0, 0.0, 50.0, 20.0), None),
            top,
            center,
            placed(4, WidgetKind::Label, (0.0, 0.0, 50.0, 20.0), None),
        ]);
        assert_eq!(w.len(), 2, "{w:?}");
        assert!(w.iter().all(|m| m.contains("outside the canvas")));
        assert!(w[0].contains("id 1,") && w[1].contains("id 3,"), "{w:?}");
    }

    #[test]
    fn an_absolute_child_outside_its_parent_warns() {
        let w = warned(vec![
            placed(1, WidgetKind::Group, (100.0, 100.0, 100.0, 100.0), None).with_flow(false),
            placed(2, WidgetKind::Label, (150.0, 150.0, 80.0, 20.0), Some(1)),
            placed(3, WidgetKind::Label, (110.0, 110.0, 50.0, 20.0), Some(1)),
        ]);
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(
            w[0].contains("id 2,") && w[0].contains("outside the rect of its parent 1 (Group)"),
            "{w:?}"
        );
    }

    #[test]
    fn flow_children_are_skipped() {
        // A Group flows by default, and so does a Horizontal: x/y of the children mean nothing.
        let w = warned(vec![
            placed(1, WidgetKind::Group, (0.0, 0.0, 100.0, 100.0), None),
            placed(2, WidgetKind::Label, (0.0, 0.0, 50.0, 20.0), Some(1)),
            placed(3, WidgetKind::Label, (0.0, 0.0, 50.0, 20.0), Some(1)),
            placed(4, WidgetKind::Label, (900.0, 900.0, 50.0, 20.0), Some(1)),
            placed(5, WidgetKind::Horizontal, (300.0, 0.0, 100.0, 40.0), None),
            placed(6, WidgetKind::Label, (0.0, 0.0, 50.0, 20.0), Some(5)),
            placed(7, WidgetKind::Label, (0.0, 0.0, 50.0, 20.0), Some(5)),
        ]);
        assert!(w.is_empty(), "{w:?}");
    }

    #[test]
    fn layout_warnings_survive_bad_links() {
        // A cycle and an unknown parent: the widgets are roots, nothing panics.
        let w = warned(vec![
            placed(1, WidgetKind::Group, (0.0, 0.0, 100.0, 100.0), Some(2)),
            placed(2, WidgetKind::Group, (300.0, 0.0, 100.0, 100.0), Some(1)),
            placed(3, WidgetKind::Label, (500.0, 0.0, 50.0, 20.0), Some(99)),
        ]);
        assert!(w.is_empty(), "{w:?}");
    }

    impl Widget {
        fn with_flow(mut self, flow: bool) -> Self {
            self.props.flow = flow;
            self
        }

        fn named(mut self, name: &str) -> Self {
            self.name = Some(name.to_owned());
            self
        }
    }

    /// The Name of every widget, as (id, name) pairs in list order.
    fn names_of(p: &Project) -> Vec<(u64, String)> {
        p.widgets
            .iter()
            .map(|w| w.id.get())
            .zip(p.names())
            .collect()
    }

    fn name(p: &Project, id: u64) -> String {
        p.name_of(WidgetId::new(id)).unwrap()
    }

    #[test]
    fn root_auto_names_are_the_field_base_and_id() {
        use DockArea::Free;
        let p = project_of(vec![
            node(7, WidgetKind::TextEdit, Free, None),
            node(5, WidgetKind::Checkbox, Free, None),
            node(3, WidgetKind::ComboBox, Free, None),
            node(2, WidgetKind::Window, Free, None),
            node(4, WidgetKind::ImageTextButton, Free, None),
            node(6, WidgetKind::Horizontal, Free, None),
        ]);
        let expected = [
            (7, "text_7"),
            (5, "checked_5"),
            (3, "sel_3"),
            (2, "window_2"),
            (4, "image_text_button_4"),
            (6, "horizontal_6"),
        ];
        let expected: Vec<(u64, String)> =
            expected.iter().map(|(i, n)| (*i, n.to_string())).collect();
        assert_eq!(names_of(&p), expected);
        assert_eq!(p.name_of(WidgetId::new(99)), None);
    }

    #[test]
    fn nested_auto_names_carry_the_parent_chain() {
        use DockArea::Free;
        // Window 2 > Group 5 > TextEdit 7; CollapsingHeader 3 > ScrollBox 4 > Label 8.
        let mut p = project_of(vec![
            node(2, WidgetKind::Window, Free, None),
            node(5, WidgetKind::Group, Free, Some(2)),
            node(7, WidgetKind::TextEdit, Free, Some(5)),
            node(3, WidgetKind::CollapsingHeader, Free, None),
            node(4, WidgetKind::ScrollBox, Free, Some(3)),
            node(8, WidgetKind::Label, Free, Some(4)),
        ]);
        assert_eq!(name(&p, 5), "w2_group_5");
        assert_eq!(name(&p, 7), "w2_g5_text_7");
        assert_eq!(name(&p, 3), "open_3");
        assert_eq!(name(&p, 4), "ch3_scroll_box_4");
        assert_eq!(name(&p, 8), "ch3_sb4_label_8");

        // A Typed name on the Window ends the chain there.
        p.widgets[0].name = Some("settings".to_owned());
        assert_eq!(name(&p, 2), "settings");
        assert_eq!(name(&p, 5), "settings_group_5");
        assert_eq!(name(&p, 7), "settings_g5_text_7");

        // The nearest Typed ancestor wins: the Window above it is not named.
        p.widgets[1].name = Some("form".to_owned());
        assert_eq!(name(&p, 7), "form_text_7");

        // Moving the TextEdit out of the Group recomputes its Auto name.
        p.widgets[2].parent = None;
        assert_eq!(name(&p, 7), "text_7");
    }

    #[test]
    fn layout_kinds_are_skipped_in_the_chain() {
        use DockArea::Free;
        // Group 5 > Horizontal 6 > Grid 9 > TextEdit 7.
        let p = project_of(vec![
            node(5, WidgetKind::Group, Free, None),
            node(6, WidgetKind::Horizontal, Free, Some(5)),
            node(9, WidgetKind::Grid, Free, Some(6)),
            node(7, WidgetKind::TextEdit, Free, Some(9)),
        ]);
        assert_eq!(name(&p, 6), "g5_horizontal_6");
        assert_eq!(name(&p, 9), "g5_grid_9");
        assert_eq!(name(&p, 7), "g5_text_7");

        // A Layout kind with a Typed name ends the chain like any other.
        let mut p = p;
        p.widgets[1].name = Some("row".to_owned());
        assert_eq!(name(&p, 7), "row_text_7");
    }

    #[test]
    fn only_valid_parent_links_make_the_chain() {
        use DockArea::{Free, Top};
        let p = project_of(vec![
            node(1, WidgetKind::Label, Free, None),
            // Not a container, unknown, another area, a cycle: all roots.
            node(2, WidgetKind::TextEdit, Free, Some(1)),
            node(3, WidgetKind::TextEdit, Free, Some(99)),
            node(4, WidgetKind::Group, Top, None),
            node(5, WidgetKind::TextEdit, Free, Some(4)),
            node(6, WidgetKind::Group, Free, Some(7)),
            node(7, WidgetKind::Group, Free, Some(6)),
        ]);
        assert_eq!(name(&p, 2), "text_2");
        assert_eq!(name(&p, 3), "text_3");
        assert_eq!(name(&p, 5), "text_5");
        assert_eq!(name(&p, 6), "group_6");
        assert_eq!(name(&p, 7), "group_7");
    }

    #[test]
    fn an_auto_name_that_is_taken_gets_the_next_free_suffix() {
        use DockArea::Free;
        let p = project_of(vec![
            // TextEdit 7's Auto name is taken by a Typed name, and `text_7_2` too.
            node(7, WidgetKind::TextEdit, Free, None),
            node(1, WidgetKind::Label, Free, None).named("text_7"),
            node(2, WidgetKind::Label, Free, None).named("text_7_2"),
            // Two widgets with the same id (before normalization): the second takes `_2`.
            node(4, WidgetKind::Label, Free, None),
            node(4, WidgetKind::Label, Free, None),
        ]);
        assert_eq!(
            p.names(),
            vec!["text_7_3", "text_7", "text_7_2", "label_4", "label_4_2"]
        );
        // Every Name is unique.
        let unique: HashSet<String> = p.names().into_iter().collect();
        assert_eq!(unique.len(), p.widgets.len());
    }

    #[test]
    fn an_auto_name_under_a_typed_ancestor_can_collide_too() {
        use DockArea::Free;
        // Group 1 named `a` holds Label 3 (`a_label_3`); another widget is typed `a_label_3`, so
        // Label 3 takes the suffix, wherever the Typed name lies in the list.
        let p = project_of(vec![
            node(9, WidgetKind::Button, Free, None).named("a_label_3"),
            node(1, WidgetKind::Group, Free, None).named("a"),
            node(3, WidgetKind::Label, Free, Some(1)),
        ]);
        assert_eq!(p.names(), vec!["a_label_3", "a", "a_label_3_2"]);
    }

    #[test]
    fn typed_names_are_kept_as_they_are() {
        use DockArea::Free;
        // A hand edited file may repeat a Typed name; the resolver does not change it. An empty
        // Typed name counts as none.
        let p = project_of(vec![
            node(1, WidgetKind::Button, Free, None).named("ok"),
            node(2, WidgetKind::Button, Free, None).named("ok"),
            node(3, WidgetKind::Button, Free, None).named(""),
        ]);
        assert_eq!(p.names(), vec!["ok", "ok", "button_3"]);
    }

    #[test]
    fn the_resolver_is_deterministic() {
        let p = tree();
        assert_eq!(p.names(), p.clone().names());
        assert_eq!(p.names(), p.names());
    }

    #[test]
    fn files_without_names_round_trip_without_a_name_key() {
        let p = tree();
        let json = p.to_json().unwrap();
        let value: Value = serde_json::from_str(&json).unwrap();
        for w in value["widgets"].as_array().unwrap() {
            assert!(w.get("name").is_none(), "{w}");
        }
        assert_eq!(value["format_version"], FORMAT_VERSION);
        assert_eq!(Project::from_json(&json).unwrap(), p);
        let compact: Value = serde_json::from_str(&p.to_compact_json().unwrap()).unwrap();
        assert!(
            compact["widgets"]
                .as_array()
                .unwrap()
                .iter()
                .all(|w| w.get("name").is_none())
        );
    }

    #[test]
    fn typed_names_round_trip_and_old_files_load_without_names() {
        let mut p = tree();
        p.widgets[0].name = Some("settings".to_owned());
        let json = p.to_json().unwrap();
        let value: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["widgets"][0]["name"], "settings");
        assert!(value["widgets"][1].get("name").is_none());
        assert_eq!(Project::from_json(&json).unwrap(), p);
        let compact = Project::from_json(&p.to_compact_json().unwrap()).unwrap();
        assert_eq!(compact.widgets[0].name.as_deref(), Some("settings"));

        // A version 1 file and a version 2 file without names load with no Typed names.
        let v1 = load(
            r#"{"widgets": [{"id": 1, "kind": {"t": "Button"}, "pos": [0.0, 0.0],
                "size": [10.0, 10.0], "z": 1, "area": "Free",
                "props": {"text": "Go"}}],
            "canvas_size": [700.0, 600.0], "panel_top_enabled": false,
            "panel_bottom_enabled": false, "panel_left_enabled": false,
            "panel_right_enabled": false}"#,
        );
        assert_eq!(v1.format_version, FORMAT_VERSION);
        assert_eq!(v1.widgets[0].name, None);
        assert_eq!(v1.names(), vec!["button_1"]);
        let v2 = load(
            r#"{"format_version": 2, "widgets": [{"kind": {"t": "Checkbox"}, "name": null}],
            "canvas_size": [700.0, 600.0], "panel_top_enabled": false,
            "panel_bottom_enabled": false, "panel_left_enabled": false,
            "panel_right_enabled": false}"#,
        );
        assert_eq!(v2.widgets[0].name, None);
        assert_eq!(v2.names(), vec!["checked_1"]);
    }

    #[test]
    fn name_auto_true_keeps_an_auto_name() {
        let with = |marker: &str| {
            format!(
                r#"{{"widgets": [{{"kind": {{"t": "Checkbox"}}, "name": "agreed"{marker}}}],
                "canvas_size": [700.0, 600.0], "panel_top_enabled": false,
                "panel_bottom_enabled": false, "panel_left_enabled": false,
                "panel_right_enabled": false}}"#
            )
        };
        let auto = load(&with(r#", "name_auto": true"#));
        assert_eq!(auto.widgets[0].name, None);
        assert_eq!(auto.names(), vec!["checked_1"]);
        for typed in ["", r#", "name_auto": false"#, r#", "name_auto": null"#] {
            let p = load(&with(typed));
            assert_eq!(p.widgets[0].name.as_deref(), Some("agreed"), "{typed}");
        }
        let err = Project::from_json(&with(r#", "name_auto": "yes""#)).unwrap_err();
        assert!(
            err.to_string()
                .contains("widgets[0]: name_auto: expected a boolean"),
            "{err}"
        );
    }
}
