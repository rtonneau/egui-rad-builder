//! Model Context Protocol server for the RAD builder.
//!
//! [`RadBuilderMcp`] lets an AI agent design egui user interfaces without the
//! desktop GUI. It keeps a set of named, in-memory projects; each one is an
//! [`Editor`] with its own undo/redo history, so every edit behaves as it does
//! in the app. The binary `egui-rad-builder-mcp` serves it over stdio.
//!
//! The logic lives in [`Workspace`], a plain synchronous type that knows nothing
//! about MCP; the `#[tool]` methods on [`RadBuilderMcp`] only decode arguments
//! and call it. Every failure (unknown project, bad argument, I/O error) comes
//! back as an MCP tool error (`isError: true` with a message), never a panic or
//! a protocol error.
//!
//! This module is available with the `mcp` feature, which is the only user of
//! `rmcp` and `tokio`.

use crate::ops::Editor;
use crate::project::Project;
use crate::widget::{DockArea, Widget, WidgetId, WidgetKind, WidgetProps};
use egui::{Pos2, pos2};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{Implementation, ServerCapabilities, ServerConfig};
use rmcp::{ServerHandler, ServiceExt, schemars, tool, tool_handler, tool_router};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

const INSTRUCTIONS: &str = "Design egui user interfaces. Work on named in-memory projects: \
     create one with new_project (or load a file with open_project), call list_kinds to see the \
     widget kinds and their default properties, then add_widget, update_widget, \
     delete_widgets and duplicate_widgets. get_project returns the project as JSON; \
     save_project writes it to disk. Each project has its own undo history. Widget \
     coordinates are canvas pixels with the origin at the top-left corner. Errors are \
     reported as tool errors.";

/// Largest column count of the columns widget.
const MAX_COLUMNS: usize = 10;

/// Result of a [`Workspace`] operation: JSON for the caller, or an error message.
pub type ToolResult = Result<Value, String>;

/// One open project and where it was last loaded from or saved to.
struct Entry {
    editor: Editor,
    path: Option<PathBuf>,
}

/// Named projects, each with its own undo history.
///
/// Names are caller-chosen handles. All methods return JSON values ready to be
/// sent to the agent, or a human-readable error message.
#[derive(Default)]
pub struct Workspace {
    projects: BTreeMap<String, Entry>,
}

/// Geometry and property changes applied to a widget by [`Workspace::update_widget`].
///
/// Every field is optional; only the ones that are set change.
#[derive(Clone, Debug, Default)]
pub struct WidgetChanges {
    /// New left edge.
    pub x: Option<f32>,
    /// New top edge.
    pub y: Option<f32>,
    /// New width.
    pub width: Option<f32>,
    /// New height.
    pub height: Option<f32>,
    /// New draw order.
    pub z: Option<i32>,
    /// New dock area name (`Free`, `Top`, `Bottom`, `Left`, `Right`, `Center`).
    pub area: Option<String>,
    /// Properties to overwrite, by field name; the others are kept.
    pub props: Option<Map<String, Value>>,
}

fn clean_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        Err("project name must not be empty".to_owned())
    } else {
        Ok(name.to_owned())
    }
}

/// Reduces a name to lowercase letters and digits, for lenient matching.
fn fold(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn parse_kind(name: &str) -> Result<WidgetKind, String> {
    let wanted = fold(name);
    WidgetKind::all()
        .iter()
        .copied()
        .find(|k| fold(&format!("{k:?}")) == wanted || fold(k.display_name()) == wanted)
        .ok_or_else(|| {
            let valid: Vec<String> = WidgetKind::all().iter().map(|k| format!("{k:?}")).collect();
            format!(
                "unknown widget kind '{name}'; valid kinds: {}",
                valid.join(", ")
            )
        })
}

fn parse_area(name: &str) -> Result<DockArea, String> {
    match fold(name).as_str() {
        "free" => Ok(DockArea::Free),
        "top" => Ok(DockArea::Top),
        "bottom" => Ok(DockArea::Bottom),
        "left" => Ok(DockArea::Left),
        "right" => Ok(DockArea::Right),
        "center" | "centre" => Ok(DockArea::Center),
        _ => Err(format!(
            "unknown dock area '{name}'; valid areas: Free, Top, Bottom, Left, Right, Center"
        )),
    }
}

fn finite(label: &str, v: f32) -> Result<f32, String> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(format!("{label} must be a finite number"))
    }
}

fn positive(label: &str, v: f32) -> Result<f32, String> {
    if v.is_finite() && v > 0.0 {
        Ok(v)
    } else {
        Err(format!("{label} must be a finite number greater than 0"))
    }
}

fn to_value<T: serde::Serialize>(v: &T) -> ToolResult {
    serde_json::to_value(v).map_err(|e| format!("cannot serialize result: {e}"))
}

/// Overwrites the fields of `props` named in `patch` and checks the outcome.
fn merge_props(props: &WidgetProps, patch: &Map<String, Value>) -> Result<WidgetProps, String> {
    let Value::Object(mut current) = to_value(props)? else {
        return Err("widget properties are not an object".to_owned());
    };
    for (key, value) in patch {
        match current.get_mut(key) {
            Some(slot) => *slot = value.clone(),
            None => {
                let valid: Vec<&str> = current.keys().map(String::as_str).collect();
                return Err(format!(
                    "unknown property '{key}'; valid properties: {}",
                    valid.join(", ")
                ));
            }
        }
    }
    let merged: WidgetProps = serde_json::from_value(Value::Object(current))
        .map_err(|e| format!("invalid property value: {e}"))?;
    check_props(&merged)?;
    Ok(merged)
}

fn check_props(p: &WidgetProps) -> Result<(), String> {
    finite("value", p.value)?;
    finite("min", p.min)?;
    finite("max", p.max)?;
    if !(1..=12).contains(&p.month) {
        return Err("month must be between 1 and 12".to_owned());
    }
    if !(1..=31).contains(&p.day) {
        return Err("day must be between 1 and 31".to_owned());
    }
    if !(1..=MAX_COLUMNS).contains(&p.columns) {
        return Err(format!("columns must be between 1 and {MAX_COLUMNS}"));
    }
    if !p.items.is_empty() && p.selected >= p.items.len() {
        return Err(format!(
            "selected ({}) is out of range for {} items",
            p.selected,
            p.items.len()
        ));
    }
    Ok(())
}

impl Workspace {
    /// Creates an empty workspace.
    pub fn new() -> Self {
        Self::default()
    }

    fn entry(&self, name: &str) -> Result<&Entry, String> {
        let name = name.trim();
        self.projects
            .get(name)
            .ok_or_else(|| format!("no project named '{name}'; open projects: {}", self.names()))
    }

    fn entry_mut(&mut self, name: &str) -> Result<&mut Entry, String> {
        let name = name.trim();
        if !self.projects.contains_key(name) {
            return Err(format!(
                "no project named '{name}'; open projects: {}",
                self.names()
            ));
        }
        self.projects
            .get_mut(name)
            .ok_or_else(|| format!("no project named '{name}'"))
    }

    fn names(&self) -> String {
        if self.projects.is_empty() {
            "none".to_owned()
        } else {
            self.projects
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        }
    }

    fn insert(&mut self, name: &str, entry: Entry) -> Result<String, String> {
        let name = clean_name(name)?;
        if self.projects.contains_key(&name) {
            return Err(format!(
                "a project named '{name}' is already open; close it first or pick another name"
            ));
        }
        self.projects.insert(name.clone(), entry);
        Ok(name)
    }

    fn summary(name: &str, entry: &Entry) -> Value {
        let p = entry.editor.project();
        json!({
            "name": name,
            "widgets": p.widgets.len(),
            "canvas_size": [p.canvas_size.x, p.canvas_size.y],
            "path": entry.path.as_ref().map(|p| p.display().to_string()),
            "can_undo": entry.editor.can_undo(),
            "can_redo": entry.editor.can_redo(),
        })
    }

    /// Creates an empty project named `name`.
    pub fn new_project(&mut self, name: &str) -> ToolResult {
        let name = self.insert(
            name,
            Entry {
                editor: Editor::new(),
                path: None,
            },
        )?;
        Ok(Self::summary(&name, &self.projects[&name]))
    }

    /// Loads the project file at `path` under the handle `name`.
    pub fn open_project(&mut self, name: &str, path: &str) -> ToolResult {
        let name = clean_name(name)?;
        if self.projects.contains_key(&name) {
            return Err(format!(
                "a project named '{name}' is already open; close it first or pick another name"
            ));
        }
        let editor = Editor::open(path).map_err(|e| format!("cannot open '{path}': {e}"))?;
        let name = self.insert(
            &name,
            Entry {
                editor,
                path: Some(PathBuf::from(path)),
            },
        )?;
        Ok(Self::summary(&name, &self.projects[&name]))
    }

    /// Writes project `name` to `path`, or to the path it was last opened from
    /// or saved to when `path` is `None`.
    pub fn save_project(&mut self, name: &str, path: Option<&str>) -> ToolResult {
        let entry = self.entry_mut(name)?;
        let target = match path {
            Some(p) if !p.trim().is_empty() => PathBuf::from(p),
            _ => entry
                .path
                .clone()
                .ok_or("this project has no file yet; pass a path")?,
        };
        entry
            .editor
            .save(&target)
            .map_err(|e| format!("cannot save '{}': {e}", target.display()))?;
        entry.path = Some(target.clone());
        Ok(json!({ "saved": target.display().to_string() }))
    }

    /// Returns project `name` as the JSON text the GUI saves.
    pub fn get_project(&self, name: &str) -> Result<String, String> {
        self.entry(name)?
            .editor
            .to_json()
            .map_err(|e| format!("cannot serialize project: {e}"))
    }

    /// Lists the open projects.
    pub fn list_projects(&self) -> ToolResult {
        let list: Vec<Value> = self
            .projects
            .iter()
            .map(|(name, entry)| Self::summary(name, entry))
            .collect();
        Ok(json!({ "projects": list }))
    }

    /// Closes project `name`, discarding unsaved changes.
    pub fn close_project(&mut self, name: &str) -> ToolResult {
        let clean = name.trim();
        match self.projects.remove(clean) {
            Some(_) => Ok(json!({ "closed": clean })),
            None => Err(format!(
                "no project named '{clean}'; open projects: {}",
                self.names()
            )),
        }
    }

    /// Describes every widget kind with its default size and properties.
    pub fn list_kinds() -> ToolResult {
        let kinds: Result<Vec<Value>, String> = WidgetKind::all()
            .iter()
            .map(|k| {
                let size = k.default_size();
                Ok(json!({
                    "kind": format!("{k:?}"),
                    "display_name": k.display_name(),
                    "category": k.category().display_name(),
                    "default_size": [size.x, size.y],
                    "default_props": to_value(&k.default_props())?,
                }))
            })
            .collect();
        Ok(json!({ "kinds": kinds? }))
    }

    /// Adds a widget of `kind` with default size and properties at (`x`, `y`).
    pub fn add_widget(
        &mut self,
        project: &str,
        kind: &str,
        x: f32,
        y: f32,
        area: Option<&str>,
    ) -> ToolResult {
        let kind = parse_kind(kind)?;
        let area = area.map(parse_area).transpose()?.unwrap_or_default();
        let pos = pos2(finite("x", x)?, finite("y", y)?);
        let entry = self.entry_mut(project)?;
        let id = entry.editor.add_widget(kind, pos, area);
        let widget = entry
            .editor
            .project()
            .widget(id)
            .ok_or("internal error: new widget not found")?;
        to_value(widget)
    }

    /// Changes geometry and/or properties of one widget as a single undo step.
    ///
    /// Nothing changes if any requested change is invalid.
    pub fn update_widget(&mut self, project: &str, id: u64, changes: &WidgetChanges) -> ToolResult {
        let entry = self.entry_mut(project)?;
        let id = WidgetId::new(id);
        let mut widget: Widget = entry
            .editor
            .project()
            .widget(id)
            .cloned()
            .ok_or_else(|| format!("no widget with id {id} in project '{}'", project.trim()))?;

        let mut pos: Pos2 = widget.pos;
        if let Some(x) = changes.x {
            pos.x = finite("x", x)?;
        }
        if let Some(y) = changes.y {
            pos.y = finite("y", y)?;
        }
        widget.pos = pos;
        if let Some(w) = changes.width {
            widget.size.x = positive("width", w)?;
        }
        if let Some(h) = changes.height {
            widget.size.y = positive("height", h)?;
        }
        if let Some(z) = changes.z {
            widget.z = z;
        }
        if let Some(area) = &changes.area {
            widget.area = parse_area(area)?;
        }
        if let Some(patch) = &changes.props {
            widget.props = merge_props(&widget.props, patch)?;
        }

        let result = to_value(&widget)?;
        entry.editor.edit(|p: &mut Project| {
            if let Some(slot) = p.widget_mut(id) {
                *slot = widget;
            }
        });
        Ok(result)
    }

    fn require_ids(&self, project: &str, ids: &[u64]) -> Result<Vec<WidgetId>, String> {
        if ids.is_empty() {
            return Err("ids must not be empty".to_owned());
        }
        let entry = self.entry(project)?;
        let missing: Vec<String> = ids
            .iter()
            .filter(|&&i| entry.editor.project().widget(WidgetId::new(i)).is_none())
            .map(u64::to_string)
            .collect();
        if !missing.is_empty() {
            return Err(format!(
                "no widget with id {} in project '{}'; nothing was changed",
                missing.join(", "),
                project.trim()
            ));
        }
        Ok(ids.iter().map(|&i| WidgetId::new(i)).collect())
    }

    /// Deletes widgets; all ids must exist or nothing is deleted.
    pub fn delete_widgets(&mut self, project: &str, ids: &[u64]) -> ToolResult {
        let ids = self.require_ids(project, ids)?;
        let removed = self.entry_mut(project)?.editor.delete(&ids);
        Ok(json!({ "removed": removed }))
    }

    /// Duplicates widgets; all ids must exist or nothing is duplicated.
    pub fn duplicate_widgets(&mut self, project: &str, ids: &[u64]) -> ToolResult {
        let ids = self.require_ids(project, ids)?;
        let editor = &mut self.entry_mut(project)?.editor;
        let new_ids = editor.duplicate(&ids);
        let widgets: Vec<&Widget> = new_ids
            .iter()
            .filter_map(|id| editor.project().widget(*id))
            .collect();
        Ok(json!({ "widgets": to_value(&widgets)? }))
    }
}

// ---------------------------------------------------------------------------
// MCP layer
// ---------------------------------------------------------------------------

/// Arguments of the tools that take only a project name.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct ProjectArgs {
    /// Name of the project (the handle chosen in new_project or open_project).
    project: String,
}

/// Arguments of `open_project`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct OpenArgs {
    /// Name to give the project; it is the handle used by every other tool.
    project: String,
    /// Path of a project JSON file saved by the GUI or by save_project.
    path: String,
}

/// Arguments of `save_project`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct SaveArgs {
    /// Name of the project.
    project: String,
    /// File to write. Optional when the project was opened or saved before:
    /// then that file is overwritten.
    path: Option<String>,
}

/// Arguments of `add_widget`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct AddWidgetArgs {
    /// Name of the project.
    project: String,
    /// Widget kind, as returned by list_kinds (for example "Button").
    kind: String,
    /// Left edge in canvas pixels. Defaults to 0.
    x: Option<f32>,
    /// Top edge in canvas pixels. Defaults to 0.
    y: Option<f32>,
    /// Dock area: Free (default), Top, Bottom, Left, Right or Center.
    area: Option<String>,
}

/// Arguments of `update_widget`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct UpdateWidgetArgs {
    /// Name of the project.
    project: String,
    /// Id of the widget, as returned by add_widget or found in get_project.
    id: u64,
    /// New left edge in canvas pixels.
    x: Option<f32>,
    /// New top edge in canvas pixels.
    y: Option<f32>,
    /// New width in canvas pixels (greater than 0).
    width: Option<f32>,
    /// New height in canvas pixels (greater than 0).
    height: Option<f32>,
    /// New draw order; higher values are drawn on top.
    z: Option<i32>,
    /// New dock area: Free, Top, Bottom, Left, Right or Center.
    area: Option<String>,
    /// Properties to change, by field name, for example {"text": "OK"}. Fields
    /// not listed keep their value. See list_kinds for the field names.
    props: Option<Map<String, Value>>,
}

/// Arguments of `delete_widgets` and `duplicate_widgets`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct WidgetIdsArgs {
    /// Name of the project.
    project: String,
    /// Ids of the widgets. All must exist.
    ids: Vec<u64>,
}

/// The MCP tools of the RAD builder: a [`Workspace`] behind a lock.
#[derive(Clone)]
pub struct RadBuilderMcp {
    workspace: Arc<Mutex<Workspace>>,
    #[allow(dead_code, reason = "read by the code generated by #[tool_handler]")]
    tool_router: ToolRouter<Self>,
}

impl Default for RadBuilderMcp {
    fn default() -> Self {
        Self::new()
    }
}

fn to_text(result: ToolResult) -> Result<String, String> {
    result.map(|v| v.to_string())
}

#[tool_router]
impl RadBuilderMcp {
    /// Creates a server with no open projects.
    pub fn new() -> Self {
        Self {
            workspace: Arc::new(Mutex::new(Workspace::new())),
            tool_router: Self::tool_router(),
        }
    }

    fn ws(&self) -> MutexGuard<'_, Workspace> {
        // A panic in another call must not make every later call fail.
        self.workspace
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    #[tool(
        description = "Create an empty project under a name of your choice. The name is the \
                       handle every other tool uses.",
        annotations(read_only_hint = false)
    )]
    fn new_project(&self, Parameters(a): Parameters<ProjectArgs>) -> Result<String, String> {
        to_text(self.ws().new_project(&a.project))
    }

    #[tool(
        description = "Load a project JSON file (as saved by the GUI or save_project) and \
                       keep it open under a name of your choice.",
        annotations(read_only_hint = false)
    )]
    fn open_project(&self, Parameters(a): Parameters<OpenArgs>) -> Result<String, String> {
        to_text(self.ws().open_project(&a.project, &a.path))
    }

    #[tool(
        description = "Write a project to a JSON file the GUI can open. Without a path, \
                       overwrite the file the project was opened from or last saved to.",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    fn save_project(&self, Parameters(a): Parameters<SaveArgs>) -> Result<String, String> {
        to_text(self.ws().save_project(&a.project, a.path.as_deref()))
    }

    #[tool(
        description = "Return the whole project as JSON: canvas size, panels and every \
                       widget with its id, kind, position, size, z-order, area and properties.",
        annotations(read_only_hint = true)
    )]
    fn get_project(&self, Parameters(a): Parameters<ProjectArgs>) -> Result<String, String> {
        self.ws().get_project(&a.project)
    }

    #[tool(
        description = "List the open projects with their widget count, file path and \
                       whether undo or redo is available.",
        annotations(read_only_hint = true)
    )]
    fn list_projects(&self) -> Result<String, String> {
        to_text(self.ws().list_projects())
    }

    #[tool(
        description = "Close a project and discard its unsaved changes and undo history.",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    fn close_project(&self, Parameters(a): Parameters<ProjectArgs>) -> Result<String, String> {
        to_text(self.ws().close_project(&a.project))
    }

    #[tool(
        description = "List the widget kinds with category, default size and default \
                       properties. The property names are the keys accepted by update_widget.",
        annotations(read_only_hint = true)
    )]
    fn list_kinds(&self) -> Result<String, String> {
        to_text(Workspace::list_kinds())
    }

    #[tool(
        description = "Add a widget of a kind with its default size and properties; use \
                       update_widget to change them. Returns the new widget with its id.",
        annotations(read_only_hint = false)
    )]
    fn add_widget(&self, Parameters(a): Parameters<AddWidgetArgs>) -> Result<String, String> {
        to_text(self.ws().add_widget(
            &a.project,
            &a.kind,
            a.x.unwrap_or(0.0),
            a.y.unwrap_or(0.0),
            a.area.as_deref(),
        ))
    }

    #[tool(
        description = "Change a widget's position, size, z-order, dock area and/or \
                       properties in one undoable step. Only the fields you pass change. \
                       Returns the updated widget. Nothing changes if a value is invalid.",
        annotations(read_only_hint = false, idempotent_hint = true)
    )]
    fn update_widget(&self, Parameters(a): Parameters<UpdateWidgetArgs>) -> Result<String, String> {
        let changes = WidgetChanges {
            x: a.x,
            y: a.y,
            width: a.width,
            height: a.height,
            z: a.z,
            area: a.area,
            props: a.props,
        };
        to_text(self.ws().update_widget(&a.project, a.id, &changes))
    }

    #[tool(
        description = "Delete widgets by id. All ids must exist, or nothing is deleted.",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    fn delete_widgets(&self, Parameters(a): Parameters<WidgetIdsArgs>) -> Result<String, String> {
        to_text(self.ws().delete_widgets(&a.project, &a.ids))
    }

    #[tool(
        description = "Duplicate widgets by id; each copy is offset by 20 pixels and gets a \
                       new id. All ids must exist. Returns the new widgets.",
        annotations(read_only_hint = false)
    )]
    fn duplicate_widgets(
        &self,
        Parameters(a): Parameters<WidgetIdsArgs>,
    ) -> Result<String, String> {
        to_text(self.ws().duplicate_widgets(&a.project, &a.ids))
    }
}

#[tool_handler]
impl ServerHandler for RadBuilderMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                "egui-rad-builder-mcp",
                env!("CARGO_PKG_VERSION"),
            ))
            .with_instructions(INSTRUCTIONS)
    }
}

/// Serves a fresh [`RadBuilderMcp`] on stdin and stdout until the client disconnects.
///
/// Stdout carries the protocol, so nothing else may write to it.
pub async fn serve_stdio() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let running = RadBuilderMcp::new().serve(rmcp::transport::stdio()).await?;
    running.waiting().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ws_with(name: &str) -> Workspace {
        let mut ws = Workspace::new();
        ws.new_project(name).unwrap();
        ws
    }

    fn props(v: Value) -> Option<Map<String, Value>> {
        v.as_object().cloned()
    }

    #[test]
    fn lists_expected_tools() {
        let server = RadBuilderMcp::new();
        let mut names: Vec<String> = server
            .tool_router
            .list_all()
            .into_iter()
            .map(|t| t.name.to_string())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "add_widget",
                "close_project",
                "delete_widgets",
                "duplicate_widgets",
                "get_project",
                "list_kinds",
                "list_projects",
                "new_project",
                "open_project",
                "save_project",
                "update_widget",
            ]
        );
    }

    #[test]
    fn projects_have_independent_state_and_unique_names() {
        let mut ws = ws_with("a");
        ws.new_project("b").unwrap();
        assert!(ws.new_project("a").unwrap_err().contains("already open"));
        assert!(ws.new_project("  ").unwrap_err().contains("empty"));
        ws.add_widget("a", "Button", 1.0, 2.0, None).unwrap();
        let listed = ws.list_projects().unwrap();
        let counts: Vec<u64> = listed["projects"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["widgets"].as_u64().unwrap())
            .collect();
        assert_eq!(counts, [1, 0]);
        ws.close_project("a").unwrap();
        assert!(
            ws.get_project("a")
                .unwrap_err()
                .contains("no project named")
        );
        assert!(ws.close_project("a").is_err());
        assert!(ws.get_project("b").is_ok());
    }

    #[test]
    fn add_widget_uses_kind_defaults_and_lenient_names() {
        let mut ws = ws_with("p");
        let w = ws
            .add_widget("p", "image + text button", 5.0, 6.0, Some("top"))
            .unwrap();
        assert_eq!(w["id"], 1);
        assert_eq!(w["kind"], json!({"t": "ImageTextButton"}));
        assert_eq!(w["pos"], json!({"x": 5.0, "y": 6.0}));
        assert_eq!(w["area"], "Top");
        let err = ws.add_widget("p", "Nope", 0.0, 0.0, None).unwrap_err();
        assert!(err.contains("unknown widget kind") && err.contains("Button"));
        assert!(
            ws.add_widget("p", "Button", 0.0, 0.0, Some("middle"))
                .is_err()
        );
        assert!(ws.add_widget("p", "Button", f32::NAN, 0.0, None).is_err());
        assert!(ws.add_widget("missing", "Button", 0.0, 0.0, None).is_err());
    }

    #[test]
    fn update_changes_geometry_and_props_in_one_undo_step() {
        let mut ws = ws_with("p");
        ws.add_widget("p", "Button", 0.0, 0.0, None).unwrap();
        let changes = WidgetChanges {
            x: Some(40.0),
            width: Some(99.0),
            z: Some(7),
            area: Some("Left".into()),
            props: props(json!({"text": "OK", "enabled": false})),
            ..Default::default()
        };
        let w = ws.update_widget("p", 1, &changes).unwrap();
        assert_eq!(w["pos"], json!({"x": 40.0, "y": 0.0}));
        assert_eq!(w["size"], json!({"x": 99.0, "y": 32.0}));
        assert_eq!(w["z"], 7);
        assert_eq!(w["props"]["text"], "OK");
        assert_eq!(w["props"]["enabled"], false);
        // Untouched props survive.
        assert_eq!(w["props"]["columns"], 2);

        let editor = &mut ws.entry_mut("p").unwrap().editor;
        assert!(editor.undo()); // the update
        assert_eq!(editor.project().widgets[0].props.text, "Button");
        assert_eq!(editor.project().widgets[0].pos.x, 0.0);
        assert!(editor.undo()); // the add
        assert!(editor.project().widgets.is_empty());
        assert!(!editor.undo());
    }

    #[test]
    fn update_rejects_invalid_input_without_changing_anything() {
        let mut ws = ws_with("p");
        ws.add_widget("p", "ComboBox", 0.0, 0.0, None).unwrap();
        let before = ws.get_project("p").unwrap();
        let bad = [
            WidgetChanges {
                width: Some(0.0),
                ..Default::default()
            },
            WidgetChanges {
                height: Some(-1.0),
                ..Default::default()
            },
            WidgetChanges {
                x: Some(f32::INFINITY),
                ..Default::default()
            },
            WidgetChanges {
                area: Some("Nowhere".into()),
                ..Default::default()
            },
            // Valid geometry must not be applied when a later field is invalid.
            WidgetChanges {
                x: Some(500.0),
                props: props(json!({"color": [1, 2, 3]})),
                ..Default::default()
            },
            WidgetChanges {
                props: props(json!({"bogus": 1})),
                ..Default::default()
            },
            WidgetChanges {
                props: props(json!({"text": 5})),
                ..Default::default()
            },
            WidgetChanges {
                props: props(json!({"month": 13})),
                ..Default::default()
            },
            WidgetChanges {
                props: props(json!({"columns": 0})),
                ..Default::default()
            },
            WidgetChanges {
                props: props(json!({"selected": 3})),
                ..Default::default()
            },
        ];
        for changes in &bad {
            assert!(ws.update_widget("p", 1, changes).is_err(), "{changes:?}");
        }
        assert!(
            ws.update_widget("p", 99, &WidgetChanges::default())
                .is_err()
        );
        assert_eq!(ws.get_project("p").unwrap(), before);
        assert!(!ws.entry("p").unwrap().editor.can_redo());
    }

    #[test]
    fn update_with_no_effective_change_adds_no_undo_step() {
        let mut ws = ws_with("p");
        ws.add_widget("p", "Label", 0.0, 0.0, None).unwrap();
        ws.update_widget("p", 1, &WidgetChanges::default()).unwrap();
        let editor = &mut ws.entry_mut("p").unwrap().editor;
        assert!(editor.undo());
        assert!(!editor.undo());
    }

    #[test]
    fn delete_and_duplicate_are_all_or_nothing() {
        let mut ws = ws_with("p");
        ws.add_widget("p", "Label", 10.0, 10.0, None).unwrap();
        ws.add_widget("p", "Button", 0.0, 0.0, None).unwrap();

        let dup = ws.duplicate_widgets("p", &[1]).unwrap();
        assert_eq!(dup["widgets"][0]["id"], 3);
        assert_eq!(dup["widgets"][0]["pos"], json!({"x": 30.0, "y": 30.0}));

        let err = ws.duplicate_widgets("p", &[1, 77]).unwrap_err();
        assert!(err.contains("77") && err.contains("nothing was changed"));
        assert!(ws.delete_widgets("p", &[2, 77]).is_err());
        assert!(ws.delete_widgets("p", &[]).is_err());
        assert_eq!(ws.list_projects().unwrap()["projects"][0]["widgets"], 3);

        assert_eq!(ws.delete_widgets("p", &[1, 3]).unwrap()["removed"], 2);
        assert_eq!(ws.list_projects().unwrap()["projects"][0]["widgets"], 1);
    }

    #[test]
    fn list_kinds_covers_every_kind() {
        let kinds = Workspace::list_kinds().unwrap();
        let kinds = kinds["kinds"].as_array().unwrap();
        assert_eq!(kinds.len(), WidgetKind::all().len());
        let button = kinds.iter().find(|k| k["kind"] == "Button").unwrap();
        assert_eq!(button["default_props"]["text"], "Button");
        assert_eq!(button["category"], "Basic");
        // Every listed name is accepted by add_widget.
        let mut ws = ws_with("p");
        for k in kinds {
            ws.add_widget("p", k["kind"].as_str().unwrap(), 0.0, 0.0, None)
                .unwrap();
        }
    }

    #[test]
    fn save_and_open_round_trip_through_a_file() {
        let dir = std::env::temp_dir().join(format!("rad-mcp-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("p.json");
        let file_str = file.to_str().unwrap();

        let mut ws = ws_with("p");
        ws.add_widget("p", "Slider", 3.0, 4.0, None).unwrap();
        assert!(
            ws.save_project("p", None)
                .unwrap_err()
                .contains("pass a path")
        );
        ws.save_project("p", Some(file_str)).unwrap();
        // The remembered path is reused.
        ws.add_widget("p", "Label", 0.0, 0.0, None).unwrap();
        ws.save_project("p", None).unwrap();

        ws.open_project("q", file_str).unwrap();
        assert_eq!(ws.get_project("q").unwrap(), ws.get_project("p").unwrap());
        // Ids continue after the loaded ones, and q has its own history.
        let w = ws.add_widget("q", "Button", 0.0, 0.0, None).unwrap();
        assert_eq!(w["id"], 3);
        assert_eq!(ws.list_projects().unwrap()["projects"][0]["widgets"], 2);
        assert!(!ws.entry("q").unwrap().editor.can_redo());

        let err = ws
            .open_project("r", dir.join("missing.json").to_str().unwrap())
            .unwrap_err();
        assert!(err.contains("cannot open"));
        std::fs::write(&file, "not json").unwrap();
        assert!(
            ws.open_project("r", file_str)
                .unwrap_err()
                .contains("cannot open")
        );
        assert!(
            ws.open_project("p", file_str)
                .unwrap_err()
                .contains("already open")
        );
        assert!(!ws.projects.contains_key("r"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
