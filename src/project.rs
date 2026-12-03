//! The serializable project model and its JSON load/save.
//!
//! A [`crate::project::Project`] is the complete design: the widgets on the canvas, the canvas
//! size and which dock panels are enabled. It is independent of any GUI state.

use crate::widget::{Widget, WidgetId};
use egui::{Vec2, vec2};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt;
use std::path::Path;

/// A complete UI design.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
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
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProjectError::Io(e) => e.fmt(f),
            ProjectError::Json(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for ProjectError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ProjectError::Io(e) => Some(e),
            ProjectError::Json(e) => Some(e),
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
    pub fn from_json(json: &str) -> Result<Self, ProjectError> {
        Ok(serde_json::from_str(json)?)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::WidgetKind;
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
