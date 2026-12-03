//! The serializable project model and its JSON load/save.
//!
//! A [`crate::project::Project`] is the complete design: the widgets on the canvas, the canvas
//! size and which dock panels are enabled. It is independent of any GUI state.

use crate::widget::{DockArea, Widget, WidgetId, WidgetKind};
use egui::{Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashSet;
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
    /// Widgets placed on the canvas, in insertion order.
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

impl Project {
    /// Serializes the project as pretty-printed JSON (the format the GUI saves).
    pub fn to_json(&self) -> Result<String, ProjectError> {
        Ok(serde_json::to_string_pretty(self)?)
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
    /// props. Nothing is written back to any file.
    pub fn from_value(mut value: Value) -> Result<Self, ProjectError> {
        let Some(root) = value.as_object_mut() else {
            // Not an object: let serde report the type mismatch.
            return Ok(serde_json::from_value(value)?);
        };
        let version = read_format_version(root)?;
        root.insert("format_version".to_owned(), Value::from(FORMAT_VERSION));

        let mut widgets = Vec::new();
        let mut problems = Vec::new();
        if let Some(Value::Array(list)) = root.get_mut("widgets") {
            let mut next_id = next_free_raw_id(list);
            for (i, raw) in std::mem::take(list).into_iter().enumerate() {
                match build_widget(raw, version, &mut next_id) {
                    Ok(w) => widgets.push(w),
                    Err(e) => problems.push(format!("widgets[{i}]: {e}")),
                }
            }
        }
        if !problems.is_empty() {
            return Err(ProjectError::Invalid(problems));
        }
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
    fill_widget(kind, &mut w, next_id)?;
    serde_json::from_value(Value::Object(w)).map_err(|e| e.to_string())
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
}
