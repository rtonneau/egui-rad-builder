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

use crate::app::CodeGenFormat;
use crate::codegen::{CodegenOptions, generate};
use crate::ops::{
    Align, Axis, Editor, MatchSize, ParentError, flow_child_refusal, rename_widget, set_area,
    set_parent, spawn_widget, translate_descendants,
};
use crate::project::{FORMAT_VERSION, Project, ProjectError};
use crate::widget::{
    DockArea, Widget, WidgetCategory, WidgetId, WidgetKind, WidgetProps, name_problem,
};
use egui::{Pos2, pos2};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    GetPromptRequestParams, GetPromptResponse, GetPromptResult, GetSkillRequestParams,
    GetSkillResult, Implementation, ListPromptsResult, ListResourcesResult, ListSkillsResult,
    PaginatedRequestParams, Prompt, PromptArgument, PromptMessage, ReadResourceRequestParams,
    ReadResourceResponse, ReadResourceResult, ResourceContents, Role, ServerCapabilities,
    ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer};
use rmcp::{ServerHandler, ServiceExt, schemars, tool, tool_handler, tool_router};
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

const INSTRUCTIONS: &str = "Design egui user interfaces. Work on named in-memory projects: \
     create one with new_project (load a file with open_project, or pass project JSON text to \
     import_project), call list_kinds to see the widget kinds and their default properties, then \
     add_widget, add_widgets, update_widget, delete_widgets and duplicate_widgets. \
     add_widgets adds a whole tree of widgets in one undoable step, all or nothing: each entry \
     may carry `props` and, for a container, `children`. get_project returns the project as \
     JSON (compact: true leaves out every value equal to the default); save_project writes it \
     to disk. Each project has its own undo history. Widget coordinates are canvas pixels with \
     the origin at the top-left corner. Widgets nest: a container (Group, CollapsingHeader, \
     Window, ScrollBox, Columns, TabBar and the five Layout kinds Horizontal, Vertical, \
     HorizontalWrapped, RightToLeft and Grid) holds children, linked by the child's `parent` \
     (an id, or null for a root); update_widget with `parent` and `index` nests, un-nests or \
     reorders a widget, and moving a container moves everything in it. The children of a \
     container with the `flow` prop true, and of every Layout kind, are placed one after \
     another in list order and their x/y mean nothing; Grid ends a row after `columns` \
     children and `striped` shades every other row. Every widget has a unique Name, a \
     snake_case identifier that also names its generated state field: get_project shows it as \
     `name`, with `name_auto: true` when it is an Auto name derived from the kind, id and parent \
     chain. Give a widget a Typed name with `name` in add_widget, add_widgets or update_widget \
     (null or \"\" in update_widget goes back to an Auto name). Every argument that takes a \
     widget id (`id`, `ids`, `parent`, render_png `widget`) also takes its Name as a string. \
     Errors are reported as tool errors. To design a whole screen, use the design_ui prompt \
     (arguments `brief` and `project`, both optional) or the egui-ui-designer skill this \
     server also serves: a designer's workflow (Brief, build, render_png, critique, fix, \
     validate_project), egui layout idioms, a critique checklist and ready Recipes.";

/// The Designer skill, the one SKILL.md shipped by the Claude Code plugin (ADR 0006). The
/// server serves it as the `design_ui` prompt and as an SEP-2640 skill.
const DESIGNER_SKILL: &str = include_str!("../../plugin/skills/egui-ui-designer/SKILL.md");

/// Name of the Designer skill, as in its frontmatter and its URI.
const DESIGNER_SKILL_NAME: &str = "egui-ui-designer";

/// URI of the Designer skill's SKILL.md (SEP-2640: `skill://<name>/SKILL.md`).
const DESIGNER_SKILL_URI: &str = "skill://egui-ui-designer/SKILL.md";

/// Name of the prompt that starts a design session.
const DESIGN_PROMPT: &str = "design_ui";

/// The Designer skill, served as the `design_ui` prompt and through the skills extension.
mod designer {
    use super::{DESIGNER_SKILL, DESIGNER_SKILL_NAME, DESIGNER_SKILL_URI};
    use rmcp::model::{Resource, Skill, SkillFrontmatter, SkillResource, SkillResources};

    /// The SKILL.md split into its frontmatter block and its body.
    fn split() -> (&'static str, &'static str) {
        let rest = DESIGNER_SKILL
            .strip_prefix("---")
            .expect("SKILL.md starts with a --- frontmatter block");
        let end = rest
            .find("\n---")
            .expect("SKILL.md frontmatter block is closed");
        let body = rest[end + 4..].trim_start_matches(['\r', '\n']);
        (&rest[..end], body)
    }

    /// The value of a single-line `key: value` field of the frontmatter.
    pub fn field(key: &str) -> &'static str {
        split()
            .0
            .lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix(':'))
            .map(str::trim)
            .unwrap_or_else(|| panic!("SKILL.md frontmatter has no `{key}`"))
    }

    /// The SKILL.md body, without its frontmatter.
    pub fn body() -> &'static str {
        split().1
    }

    /// The skill's `description` from its frontmatter.
    pub fn description() -> &'static str {
        field("description")
    }

    /// The skills/list and skills/get entry: the frontmatter and a one-file manifest.
    pub fn skill() -> Skill {
        Skill::new(
            DESIGNER_SKILL_URI,
            SkillFrontmatter::new(DESIGNER_SKILL_NAME, description()),
            SkillResources::Files(vec![SkillResource::from_bytes(
                DESIGNER_SKILL_URI,
                DESIGNER_SKILL.as_bytes(),
            )]),
        )
    }

    /// The resources/list entry of the SKILL.md.
    pub fn resource() -> Resource {
        Resource::new(DESIGNER_SKILL_URI, DESIGNER_SKILL_NAME)
            .with_description(description())
            .with_mime_type("text/markdown")
            .with_size(DESIGNER_SKILL.len() as u64)
    }

    /// The text of the `design_ui` prompt: the skill body, then the session's arguments.
    pub fn prompt_text(brief: Option<&str>, project: Option<&str>) -> String {
        let mut text = body().trim_end().to_owned();
        text.push_str("\n\n## This session\n\n");
        if let Some(project) = project {
            text.push_str(&format!(
                "Continue the design in the project `{project}`: it is open if list_projects \
                 shows it; otherwise it may be a file to load with open_project.\n\n"
            ));
        }
        match brief {
            Some(brief) => text.push_str(&format!(
                "The Brief:\n\n{brief}\n\nBuild from this Brief. Ask the user only about the \
                 points of section 1 it leaves open.\n"
            )),
            None => text.push_str(
                "No Brief was given. Start by asking the user the Brief questions of section 1, \
                 then build.\n",
            ),
        }
        text
    }
}

/// What describe_format says about widget Names (its `names` entry).
const NAME_NOTES: &str = "Every widget has a Name, unique in the project, which is also the \
    name of its generated state field (a Window's field is `<name>_open`). A Name is snake_case: \
    lowercase ASCII letters, digits and `_`, not starting with a digit, not `_` alone and not a \
    Rust keyword. A Typed name is one given in the widget's `name` (in a file, add_widget, \
    add_widgets or update_widget); a widget without one has an Auto name, never stored: the \
    kind's field base and the id (`text_7`, `checked_5`, `window_2`, `button_3`), preceded by \
    the codes of its visible containers (`w` Window, `g` Group, `ch` CollapsingHeader, `sb` \
    ScrollBox, with their id; Layout kinds add nothing) up to the nearest container with a \
    Typed name, which adds that name (`settings_g5_text_7`). An Auto name that is already taken \
    gets a `_2`, `_3`... suffix. Auto names follow moves and renames of containers; Typed names \
    never change on their own. A Typed name that breaks the rules or that is already another \
    widget's Name (Typed or Auto) is refused; duplicate Typed names in imported JSON are an \
    error (they are not suffixed), and validate_project reports them. get_project writes each \
    widget's Name in `name` and adds `name_auto: true` to an Auto name; the loader \
    (import_project, open_project, the GUI) ignores a `name` marked `name_auto: true`, so a \
    get_project text loads back with the same Typed and Auto names. Every tool argument that \
    takes a widget id (`id`, `ids`, `parent`, render_png `widget`) also takes a Name string; a \
    string of digits is read as an id.";

/// What the catalog says about nesting, shared by list_kinds and describe_format.
const NESTING_NOTES: &str = "Layout kinds (category Layout: Horizontal, Vertical, \
    HorizontalWrapped, RightToLeft, Grid) are invisible containers that only place their \
    children. A container holds children; a child names its container in `parent` (an id; null \
    or absent for a root) and lies in the same dock area. Children are generated in the order of \
    the widgets list. The `flow` prop (Group, CollapsingHeader, Window, ScrollBox; true by \
    default) places the children one after another by the container's layout and ignores their \
    x/y; a Layout kind always does. `horizontal` picks the direction of a flowing Group. Grid \
    ends a row after `columns` children, and `striped` shades every other row. add_widgets adds \
    a tree of widgets in one undoable step (`children` under a container), import_project \
    creates a project from JSON text, update_widget `parent`/`index` moves a widget and its \
    subtree, and get_project `compact` leaves out every value equal to the default.";

/// Largest column count of the columns widget and the grid.
const MAX_COLUMNS: usize = 32;

/// Largest number of fixed decimals of a drag value or slider.
const MAX_DECIMALS: usize = 15;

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
    /// New container: `Some(Some(widget))` nests the widget in it, `Some(None)` makes it a root,
    /// `None` leaves it where it is.
    pub parent: Option<Option<WidgetRef>>,
    /// Position among the new siblings (the children of the container, or the roots of the
    /// area), counted without the widget itself. Without `parent` it reorders the widget in its
    /// current container.
    pub index: Option<usize>,
    /// New Typed name: `Some(Some(name))` gives the widget that Typed name, `Some(None)` (or an
    /// empty name) gives it an Auto name again, `None` leaves its name alone. See
    /// [`rename_widget`].
    pub name: Option<Option<String>>,
}

/// A widget, named by its id or by its Name (Typed or Auto, as get_project shows it).
///
/// A tool argument reads a JSON number as an id and a string as a Name. A Name never starts
/// with a digit, so a string of digits is read as an id.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum WidgetRef {
    /// The id of the widget.
    Id(u64),
    /// The Name of the widget, Typed or Auto, as get_project shows it in `name`.
    Name(String),
}

impl From<u64> for WidgetRef {
    fn from(id: u64) -> Self {
        WidgetRef::Id(id)
    }
}

impl From<&str> for WidgetRef {
    fn from(name: &str) -> Self {
        WidgetRef::Name(name.to_owned())
    }
}

impl From<String> for WidgetRef {
    fn from(name: String) -> Self {
        WidgetRef::Name(name)
    }
}

/// The ids of the widgets `refs` name in `project` (the project handle `handle`, for the
/// messages), in order: the one function every tool argument that takes a widget goes through.
///
/// An id is taken as it is, so that the caller reports an unknown one as it always did. A Name
/// (a string of digits is an id) must be the Name of exactly one widget; every unknown or
/// shared Name is reported at once.
fn resolve_refs(
    project: &Project,
    handle: &str,
    refs: &[WidgetRef],
) -> Result<Vec<WidgetId>, String> {
    let mut names: Option<Vec<String>> = None;
    let mut unknown: Vec<String> = Vec::new();
    let mut shared: Vec<String> = Vec::new();
    let mut ids = Vec::with_capacity(refs.len());
    for r in refs {
        let name = match r {
            WidgetRef::Id(id) => {
                ids.push(WidgetId::new(*id));
                continue;
            }
            WidgetRef::Name(name) => name.trim(),
        };
        if let Ok(id) = name.parse::<u64>() {
            ids.push(WidgetId::new(id));
            continue;
        }
        let names = names.get_or_insert_with(|| project.names());
        let owners: Vec<WidgetId> = names
            .iter()
            .zip(&project.widgets)
            .filter(|(n, _)| n.as_str() == name)
            .map(|(_, w)| w.id)
            .collect();
        match owners.as_slice() {
            [id] => ids.push(*id),
            [] => unknown.push(format!("`{name}`")),
            many => shared.push(format!(
                "the name `{name}` is shared by widgets {}; use an id",
                many.iter()
                    .map(WidgetId::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }
    let mut problems = Vec::new();
    if !unknown.is_empty() {
        problems.push(format!(
            "no widget named {} in project '{}' (get_project shows each widget's name)",
            unknown.join(", "),
            handle.trim()
        ));
    }
    problems.extend(shared);
    if problems.is_empty() {
        Ok(ids)
    } else {
        Err(problems.join("; "))
    }
}

/// Problems with the Typed names of `project`: a name that breaks the rules ([`name_problem`])
/// and a name two widgets share, which names both. Auto names cannot clash: they take a suffix.
fn name_problems(project: &Project) -> Vec<String> {
    let mut problems = Vec::new();
    let mut first: HashMap<&str, usize> = HashMap::new();
    for (i, w) in project.widgets.iter().enumerate() {
        let Some(name) = w.name.as_deref().filter(|n| !n.is_empty()) else {
            continue;
        };
        let at = format!("widgets[{i}] (id {}, {:?})", w.id, w.kind);
        if let Some(problem) = name_problem(name) {
            problems.push(format!("{at}: invalid name: {problem}"));
        }
        match first.get(name) {
            Some(&j) => {
                let other = &project.widgets[j];
                problems.push(format!(
                    "{at}: the name `{name}` is already used by widgets[{j}] (id {}, {:?}); \
                     names must be unique",
                    other.id, other.kind
                ));
            }
            None => {
                first.insert(name, i);
            }
        }
    }
    problems
}

/// Adds the Name of `widget` to its JSON `value`, as get_project shows it: `name` is the
/// resolved Name `name`, and an Auto name also gets `name_auto: true` (which the loader reads
/// to drop it again).
fn mark_name(value: &mut Value, widget: &Widget, name: &str) {
    if let Value::Object(fields) = value {
        fields.insert("name".to_owned(), Value::from(name));
        if widget.name.as_deref().is_none_or(str::is_empty) {
            fields.insert("name_auto".to_owned(), Value::Bool(true));
        }
    }
}

/// The JSON of the widgets `ids` of `project` (each id once, unknown ids skipped), each with its
/// Name as get_project shows it (see [`mark_name`]).
fn widgets_json(project: &Project, ids: &[WidgetId]) -> Result<Vec<Value>, String> {
    let names = project.names();
    let mut seen: Vec<WidgetId> = Vec::new();
    let mut out = Vec::new();
    for id in ids {
        if seen.contains(id) {
            continue;
        }
        seen.push(*id);
        if let Some(at) = project.widgets.iter().position(|w| w.id == *id) {
            let widget = &project.widgets[at];
            let mut value = to_value(widget)?;
            mark_name(&mut value, widget, &names[at]);
            out.push(value);
        }
    }
    Ok(out)
}

/// The JSON of the widget `id` with its Name (see [`widgets_json`]).
fn widget_json(project: &Project, id: WidgetId) -> ToolResult {
    widgets_json(project, &[id])?
        .pop()
        .ok_or_else(|| format!("internal error: widget {id} not found"))
}

/// One widget of [`Workspace::add_widgets`], with the widgets nested in it.
#[derive(Clone, Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct WidgetSpec {
    /// Widget kind, as returned by list_kinds (for example "Button").
    pub kind: String,
    /// Left edge in canvas pixels. Defaults to 0.
    pub x: Option<f32>,
    /// Top edge in canvas pixels. Defaults to 0.
    pub y: Option<f32>,
    /// Width in canvas pixels (greater than 0). Defaults to the kind's default width.
    pub width: Option<f32>,
    /// Height in canvas pixels (greater than 0). Defaults to the kind's default height.
    pub height: Option<f32>,
    /// Dock area: Free (default), Top, Bottom, Left, Right or Center. A child lies in the area of
    /// its container, so a nested entry must not name another one.
    pub area: Option<String>,
    /// Properties to set, by field name; the others keep the kind's default. See list_kinds.
    pub props: Option<Map<String, Value>>,
    /// Typed name: a snake_case identifier (lowercase ASCII letters, digits and `_`, not
    /// starting with a digit, not a Rust keyword), unique in the project, that also names the
    /// widget's generated state field. Absent or empty for an Auto name. See describe_format.
    pub name: Option<String>,
    /// Widgets nested in this one, in order; only a container can have them.
    #[serde(default)]
    pub children: Vec<WidgetSpec>,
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

fn parse_align(name: &str) -> Result<Align, String> {
    match fold(name).as_str() {
        "left" => Ok(Align::Left),
        "right" => Ok(Align::Right),
        "top" => Ok(Align::Top),
        "bottom" => Ok(Align::Bottom),
        "centerhorizontal" | "horizontalcenter" | "hcenter" => Ok(Align::CenterHorizontal),
        "centervertical" | "verticalcenter" | "vcenter" => Ok(Align::CenterVertical),
        _ => Err(format!(
            "unknown alignment '{name}'; valid values: left, right, top, bottom, \
             center_horizontal, center_vertical"
        )),
    }
}

fn parse_axis(name: &str) -> Result<Axis, String> {
    match fold(name).as_str() {
        "horizontal" | "h" | "x" => Ok(Axis::Horizontal),
        "vertical" | "v" | "y" => Ok(Axis::Vertical),
        _ => Err(format!(
            "unknown axis '{name}'; valid values: horizontal, vertical"
        )),
    }
}

fn parse_match(name: &str) -> Result<MatchSize, String> {
    match fold(name).as_str() {
        "width" => Ok(MatchSize::Width),
        "height" => Ok(MatchSize::Height),
        _ => Err(format!(
            "unknown dimension '{name}'; valid values: width, height"
        )),
    }
}

fn parse_format(name: &str) -> Result<CodeGenFormat, String> {
    match fold(name).as_str() {
        "singlefile" | "single" => Ok(CodeGenFormat::SingleFile),
        "separatefiles" | "separate" => Ok(CodeGenFormat::SeparateFiles),
        "uionly" | "ui" | "uifunctiononly" => Ok(CodeGenFormat::UiOnly),
        _ => Err(format!(
            "unknown code format '{name}'; valid values: single_file, separate_files, ui_only"
        )),
    }
}

/// Number of different ids in `ids`.
fn distinct(ids: &[WidgetId]) -> usize {
    let mut seen: Vec<WidgetId> = Vec::with_capacity(ids.len());
    for id in ids {
        if !seen.contains(id) {
            seen.push(*id);
        }
    }
    seen.len()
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

fn positive_f64(label: &str, v: f64) -> Result<f64, String> {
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
    if !p.speed.is_finite() {
        return Err("speed must be a finite number".to_owned());
    }
    if let Some(step) = p.step {
        positive_f64("step", step)?;
    }
    if let Some(decimals) = p.decimals
        && decimals > MAX_DECIMALS
    {
        return Err(format!("decimals must be at most {MAX_DECIMALS}"));
    }
    if let Some(size) = p.text_size {
        positive("text_size", size)?;
    }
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

/// One catalog entry per widget kind.
fn kind_entries() -> Result<Vec<Value>, String> {
    WidgetKind::all()
        .iter()
        .map(|k| {
            let size = k.default_size();
            Ok(json!({
                "kind": format!("{k:?}"),
                "display_name": k.display_name(),
                "description": k.description(),
                "category": k.category().display_name(),
                "default_size": [size.x, size.y],
                "default_props": to_value(&k.default_props())?,
            }))
        })
        .collect()
}

/// JSON Schema of the `WidgetProps` definition (its own function: `json!` recursion limit).
fn props_schema() -> Value {
    json!({
        "description": "Kind-specific properties; a kind ignores the fields it does not use. Every property is optional: a missing one takes the kind's default.",
        "type": "object",
        "required": [],
        "properties": {
            "text": { "type": "string", "description": "Label, button or text-input text. For a text edit, text area or password it is the initial value (the placeholder is `hint`); for a spinner it is an optional label shown beside it; for a drag value it is the label on its left." },
            "checked": { "type": "boolean", "description": "Checked state (checkbox, selectable label, collapsing header open)." },
            "value": { "type": "number", "description": "Current value (slider, progress bar, drag value, angle)." },
            "min": { "type": "number", "description": "Minimum value (slider, drag value, angle)." },
            "max": { "type": "number", "description": "Maximum value (slider, drag value, angle)." },
            "items": { "type": "array", "items": { "type": "string" }, "description": "Entries of list-based widgets (radio group, combo box, menu button, tree, tab bar). A tree entry is indented by two spaces per level." },
            "selected": { "type": "integer", "minimum": 0, "description": "Index of the selected entry; must be below the number of items when there are items." },
            "url": { "type": "string", "description": "Target URL (hyperlink, image)." },
            "year": { "type": "integer", "description": "Year of the stored date (date picker)." },
            "month": { "type": "integer", "minimum": 1, "maximum": 12, "description": "Month of the stored date." },
            "day": { "type": "integer", "minimum": 1, "maximum": 31, "description": "Day of the stored date." },
            "icon": { "type": "string", "description": "Icon text (image + text button)." },
            "color": {
                "type": "array", "items": { "type": "integer", "minimum": 0, "maximum": 255 },
                "minItems": 4, "maxItems": 4,
                "description": "RGBA color, 0-255 per channel (color picker, placeholder)."
            },
            "tooltip": { "type": "string", "description": "Tooltip text; empty for none." },
            "horizontal": { "type": "boolean", "description": "Lay out the title and, in a flow, the children of a group horizontally." },
            "enabled": { "type": "boolean", "description": "Whether the widget is enabled." },
            "columns": { "type": "integer", "minimum": 1, "maximum": MAX_COLUMNS, "description": "Column count (columns widget, grid). A grid ends a row after this many children." },
            "hint": { "type": "string", "description": "Placeholder shown while a text input is empty (text edit, text area, password). Kept apart from `text`, the initial value." },
            "prefix": { "type": "string", "description": "Text shown before the number (drag value, slider; not the angle selector)." },
            "suffix": { "type": "string", "description": "Text shown after the number, for example a unit (drag value, slider; the angle selector always shows its degree sign)." },
            "decimals": { "type": ["integer", "null"], "minimum": 0, "maximum": MAX_DECIMALS, "description": "Fixed number of decimals shown (drag value, slider); null for automatic." },
            "step": { "type": ["number", "null"], "exclusiveMinimum": 0, "description": "Step the value snaps to (slider only); null for continuous." },
            "speed": { "type": "number", "description": "Drag speed in value units per pixel (drag value only; 1.0 is egui's default)." },
            "logarithmic": { "type": "boolean", "description": "Logarithmic scale (slider only)." },
            "disabled_tooltip": { "type": "string", "description": "Tooltip shown while the widget is disabled (enabled is false); empty for none. egui shows `tooltip` only while the widget is enabled. Generated as on_disabled_hover_text." },
            "text_color": {
                "type": ["array", "null"], "items": { "type": "integer", "minimum": 0, "maximum": 255 },
                "minItems": 4, "maxItems": 4,
                "description": "RGBA text color, 0-255 per channel; null keeps the theme color. Used by label, heading, small, monospace, button, image + text button, checkbox, selectable label, link, collapsing header and group (its title)."
            },
            "weak": { "type": "boolean", "description": "Weak (dimmed) text. Used by the same kinds as text_color." },
            "strong": { "type": "boolean", "description": "Strong (emphasized) text. Used by the same kinds as text_color." },
            "italics": { "type": "boolean", "description": "Italic text. Used by the same kinds as text_color." },
            "text_size": { "type": ["number", "null"], "exclusiveMinimum": 0, "description": "Text size in points; null keeps the style's size. Used by the same kinds as text_color." },
            "flow": { "type": "boolean", "description": "Container placement of the children (group, collapsing header, window, scroll box; new ones default to true): true places them one after another, in the order of the widgets list, by the container's layout and ignores their x/y; false places each at its own x/y. A layout kind (horizontal, vertical, horizontal wrapped, right to left, grid) always places its children in a flow and ignores this." },
            "striped": { "type": "boolean", "description": "Shade every other row (grid only)." },
            "fill_width": { "type": "boolean", "description": "Fill the width of the parent (any widget). Placed by x/y: the widget reaches from its x to the right edge of the parent's content (the Canvas or the dock panel for a root). In a flow it takes the width left only for a kind egui can size there (Button, ImageTextButton, TextEdit, Password, TextArea, Code, Slider, AngleSelector, ProgressBar, ComboBox, Image, Tree, Placeholder, Group, ScrollBox, Window); the others, Layout kinds and CollapsingHeader included, keep their natural size. The stored width is kept for when the flag is cleared. The canvas and render_png draw the filled size, and validate_project checks it, except for a root of a dock panel, whose room only the GUI knows: it is checked at its stored size. The generated code reads the space the window gives (ui.available_size / available_width), so it follows the window." },
            "fill_height": { "type": "boolean", "description": "Fill the height of the parent (any widget). Placed by x/y: the widget reaches from its y to the bottom of the parent's content (the Canvas or the dock panel for a root). In a flow it takes the height left only for a kind egui can size there (Button, ImageTextButton, TextEdit, Password, TextArea, Code, Slider, AngleSelector, ProgressBar, ComboBox, Image, Tree, Placeholder, Group, ScrollBox, Window); the others, Layout kinds and CollapsingHeader included, keep their natural size. The stored height is kept for when the flag is cleared. The canvas and render_png draw the filled size, and validate_project checks it, except for a root of a dock panel, whose room only the GUI knows: it is checked at its stored size. The generated code reads the space the window gives (ui.available_size / available_height), so it follows the window." },
            "lock_size": { "type": "boolean", "description": "Lock the size against resizing (any widget): the GUI canvas shows no resize handles on it. GUI only: MCP and inspector edits still change the size, and the generated code ignores it." },
            "lock_position": { "type": "boolean", "description": "Lock the position against moving (any widget): on the GUI canvas a drag of its strips only selects it, a group drag leaves it in place, and a resize keeps its top-left corner (only the right, bottom and bottom-right handles, no Shift centring). A child in a flow can still be re-dropped. GUI only: MCP and inspector edits still change the position, and the generated code ignores it." },
            "keep_aspect": { "type": "boolean", "description": "Keep the aspect ratio while resizing (any widget): a resize handle on the GUI canvas keeps the width to height ratio (an edge handle adjusts the other side too). GUI only: MCP and inspector edits ignore it, and so does the generated code." }
        }
    })
}

/// JSON Schema (draft 2020-12) of the project file the GUI saves.
///
/// Written by hand because egui's geometry types do not implement
/// `JsonSchema`; the tests check it against what serde produces.
fn project_schema() -> Value {
    let kinds: Vec<String> = WidgetKind::all().iter().map(|k| format!("{k:?}")).collect();
    let areas: Vec<&str> = DockArea::all().iter().map(DockArea::name).collect();
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "egui-rad-builder project",
        "description": "A complete UI design: the widgets on the canvas, the canvas size and \\
                        which dock panels are enabled. Write format_version 2. In a widget only \
                        `kind` is required: every other field that is left out is filled from the \
                        kind's defaults when the project is opened (see kinds[].default_size and \
                        kinds[].default_props), and a partial `props` object is merged over the \
                        kind's default props. A file without format_version is version 1 \
                        (egui-rad-builder 0.2.2) and is migrated on open; a version above 2 is \
                        refused.",
        "type": "object",
        "required": [
            "widgets", "canvas_size", "panel_top_enabled", "panel_bottom_enabled",
            "panel_left_enabled", "panel_right_enabled"
        ],
        "properties": {
            "format_version": {
                "description": "Format version of the file; write 2. Missing means 1.",
                "type": "integer", "minimum": 1, "maximum": FORMAT_VERSION
            },
            "widgets": {
                "description": "Widgets in insertion order. Ids must be unique.",
                "type": "array",
                "items": { "$ref": "#/$defs/Widget" }
            },
            "canvas_size": {
                "description": "Size of the design canvas in pixels (greater than 0).",
                "$ref": "#/$defs/Vec2"
            },
            "panel_top_enabled": { "type": "boolean", "description": "Whether the top panel is enabled." },
            "panel_bottom_enabled": { "type": "boolean", "description": "Whether the bottom panel is enabled." },
            "panel_left_enabled": { "type": "boolean", "description": "Whether the left panel is enabled." },
            "panel_right_enabled": { "type": "boolean", "description": "Whether the right panel is enabled." }
        },
        "$defs": {
            "Vec2": {
                "type": "object",
                "required": ["x", "y"],
                "properties": { "x": { "type": "number" }, "y": { "type": "number" } }
            },
            "Widget": {
                "type": "object",
                "required": ["kind"],
                "properties": {
                    "id": {
                        "description": "Unique identifier within the project; a missing id is the next free one.",
                        "type": "integer", "minimum": 0
                    },
                    "kind": { "$ref": "#/$defs/WidgetKind" },
                    "pos": {
                        "description": "Top-left corner relative to the canvas (or dock area). Defaults to (0, 0).",
                        "$ref": "#/$defs/Vec2"
                    },
                    "size": {
                        "description": "Size in pixels; both values must be greater than 0. Defaults to the kind's default size.",
                        "$ref": "#/$defs/Vec2"
                    },
                    "z": {
                        "description": "Draw order; higher values are drawn on top. Defaults to the id.",
                        "type": "integer"
                    },
                    "area": { "type": "string", "enum": areas, "description": "Dock area the widget belongs to. Defaults to Free." },
                    "props": { "$ref": "#/$defs/WidgetProps" },
                    "parent": {
                        "description": "Id of the container this widget is nested in, or null. The children of a container are generated inside it, in the order of the widgets list. A child keeps canvas coordinates; its x/y are not used when its container places its children in a flow (a layout kind, or a container with `flow` true).",
                        "type": ["integer", "null"], "minimum": 0
                    },
                    "name": {
                        "description": "Typed name of the widget: a unique snake_case identifier (lowercase ASCII letters, digits and `_`, not starting with a digit, not `_` alone, not a Rust keyword) that also names its generated state field. Absent, null or empty for an Auto name, derived from the kind, id and parent chain and never stored. get_project writes every widget's Name here and marks an Auto name with name_auto. See `names`.",
                        "type": ["string", "null"]
                    },
                    "name_auto": {
                        "description": "Written by get_project next to an Auto name. When true, `name` is ignored on load and the widget keeps an Auto name, so get_project output loads back without turning Auto names into Typed ones. The GUI never writes it.",
                        "type": "boolean"
                    }
                }
            },
            "WidgetKind": {
                "description": "The egui control a widget represents; see the kinds catalog.",
                "type": "object",
                "required": ["t"],
                "properties": { "t": { "type": "string", "enum": kinds } }
            },
            "WidgetProps": props_schema()
        }
    })
}

/// Names under `properties` of a schema node.
fn schema_keys(node: &Value) -> Vec<String> {
    node.get("properties")
        .and_then(Value::as_object)
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default()
}

/// Warnings about keys that the format does not know; serde silently drops them.
fn unknown_fields(value: &Value) -> Vec<String> {
    let schema = project_schema();
    let project_keys = schema_keys(&schema);
    let widget_keys = schema_keys(&schema["$defs"]["Widget"]);
    let props_keys = schema_keys(&schema["$defs"]["WidgetProps"]);
    let mut out = Vec::new();
    let mut check = |at: &str, v: &Value, known: &[String]| {
        if let Some(map) = v.as_object() {
            for key in map.keys().filter(|k| !known.contains(k)) {
                out.push(format!("{at}: unknown field '{key}' is ignored"));
            }
        }
    };
    check("project", value, &project_keys);
    if let Some(list) = value.get("widgets").and_then(Value::as_array) {
        for (i, w) in list.iter().enumerate() {
            check(&format!("widgets[{i}]"), w, &widget_keys);
            if let Some(props) = w.get("props") {
                check(&format!("widgets[{i}].props"), props, &props_keys);
            }
        }
    }
    out
}

/// Outcome of [`check_project`].
struct ProjectReport {
    problems: Vec<String>,
    warnings: Vec<String>,
}

/// Structural and range checks of a parsed project.
fn check_project(project: &Project) -> ProjectReport {
    let mut problems = Vec::new();
    let mut warnings = Vec::new();
    let c = project.canvas_size;
    if !(c.x.is_finite() && c.y.is_finite() && c.x > 0.0 && c.y > 0.0) {
        problems.push(format!(
            "canvas_size must be finite and greater than 0 in both dimensions, got {} x {}",
            c.x, c.y
        ));
    }
    problems.extend(project.parent_problems().iter().map(|p| p.to_string()));
    problems.extend(name_problems(project));
    let mut first_use: HashMap<WidgetId, usize> = HashMap::new();
    for (i, w) in project.widgets.iter().enumerate() {
        let at = format!("widgets[{i}] (id {}, {:?})", w.id, w.kind);
        if let Some(&j) = first_use.get(&w.id) {
            problems.push(format!(
                "{at}: id {} is already used by widgets[{j}]; ids must be unique",
                w.id
            ));
        } else {
            first_use.insert(w.id, i);
        }
        if !(w.pos.x.is_finite() && w.pos.y.is_finite()) {
            problems.push(format!(
                "{at}: pos must be finite, got ({}, {})",
                w.pos.x, w.pos.y
            ));
        }
        if !(w.size.x.is_finite() && w.size.y.is_finite() && w.size.x > 0.0 && w.size.y > 0.0) {
            problems.push(format!(
                "{at}: size must be finite and greater than 0 in both dimensions, got {} x {}",
                w.size.x, w.size.y
            ));
        }
        if let Err(e) = check_props(&w.props) {
            problems.push(format!("{at}: {e}"));
        }
        if w.kind.is_layout()
            && (!w.props.tooltip.is_empty() || !w.props.disabled_tooltip.is_empty())
        {
            warnings.push(format!(
                "{at}: a layout kind has no tooltip of its own; tooltip and disabled_tooltip are \
                 ignored (put them on its children)"
            ));
        }
        let ranged = matches!(
            w.kind,
            WidgetKind::Slider
                | WidgetKind::DragValue
                | WidgetKind::AngleSelector
                | WidgetKind::ProgressBar
        );
        let p = &w.props;
        if ranged && p.min.is_finite() && p.max.is_finite() && p.value.is_finite() {
            if p.min > p.max {
                warnings.push(format!(
                    "{at}: min ({}) is greater than max ({})",
                    p.min, p.max
                ));
            } else if p.value < p.min || p.value > p.max {
                warnings.push(format!(
                    "{at}: value ({}) is outside min..max ({}..{})",
                    p.value, p.min, p.max
                ));
            }
        }
    }
    warnings.extend(project.layout_warnings());
    ProjectReport { problems, warnings }
}

/// Appends the widgets of `specs`, each followed by what is nested in it, and returns their ids
/// as a tree (`{"id", "kind", "children"}`; [`add_tree_names`] adds the Names once the whole
/// tree is in place). Each entry with a `name` gets it as its Typed name, in tree order; an
/// invalid or taken one fails the call. `link` is the container the entries are nested in
/// and its dock area. Errors name the entry, for example `widgets[2].children[0]`.
fn build_specs(
    project: &mut Project,
    next_id: &mut u64,
    specs: &[WidgetSpec],
    link: Option<(WidgetId, DockArea)>,
    path: &str,
) -> Result<Vec<Value>, String> {
    let mut nodes = Vec::with_capacity(specs.len());
    for (i, spec) in specs.iter().enumerate() {
        let at = format!("{path}[{i}]");
        let fail = |e: String| format!("{at}: {e}");
        let kind = parse_kind(&spec.kind).map_err(fail)?;
        let area = match (link, spec.area.as_deref()) {
            (Some((_, parent_area)), Some(name)) => {
                let wanted = parse_area(name).map_err(fail)?;
                if wanted != parent_area {
                    return Err(fail(format!(
                        "area {} differs from the area {} of its container",
                        wanted.name(),
                        parent_area.name()
                    )));
                }
                parent_area
            }
            (Some((_, parent_area)), None) => parent_area,
            (None, Some(name)) => parse_area(name).map_err(fail)?,
            (None, None) => DockArea::default(),
        };
        if !spec.children.is_empty() && !kind.is_container() {
            return Err(fail(format!(
                "a {} is not a container, so it cannot have children",
                kind.display_name()
            )));
        }
        let pos = pos2(
            finite("x", spec.x.unwrap_or(0.0)).map_err(fail)?,
            finite("y", spec.y.unwrap_or(0.0)).map_err(fail)?,
        );
        let mut size = kind.default_size();
        if let Some(w) = spec.width {
            size.x = positive("width", w).map_err(fail)?;
        }
        if let Some(h) = spec.height {
            size.y = positive("height", h).map_err(fail)?;
        }
        let props = match &spec.props {
            Some(patch) => merge_props(&kind.default_props(), patch).map_err(fail)?,
            None => kind.default_props(),
        };
        let id = WidgetId::new(*next_id);
        *next_id += 1;
        project.widgets.push(Widget {
            id,
            kind,
            pos,
            size,
            z: id.as_z(),
            area,
            props,
            parent: link.map(|(p, _)| p),
            name: None,
        });
        // Named before its children exist, so their Auto names start from it; refused like a
        // rename in the GUI (invalid, or already the Name of another widget).
        if spec.name.is_some() {
            rename_widget(project, id, spec.name.clone()).map_err(fail)?;
        }
        let children = build_specs(
            project,
            next_id,
            &spec.children,
            Some((id, area)),
            &format!("{at}.children"),
        )?;
        nodes.push(json!({ "id": id.get(), "kind": format!("{kind:?}"), "children": children }));
    }
    Ok(nodes)
}

/// Adds to each node of a [`build_specs`] tree its widget's Name in `project` (`name`, with
/// `name_auto: true` for an Auto name), down through `children`.
fn add_tree_names(project: &Project, nodes: &mut [Value]) {
    let names = project.names();
    let index: HashMap<WidgetId, usize> = project
        .widgets
        .iter()
        .enumerate()
        .rev()
        .map(|(i, w)| (w.id, i))
        .collect();
    let mut stack: Vec<&mut Value> = nodes.iter_mut().collect();
    while let Some(node) = stack.pop() {
        let id = WidgetId::new(node["id"].as_u64().unwrap_or_default());
        if let Some(&at) = index.get(&id) {
            mark_name(node, &project.widgets[at], &names[at]);
        }
        if let Some(Value::Array(children)) = node.get_mut("children") {
            stack.extend(children.iter_mut());
        }
    }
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

    /// Creates project `name` from project JSON text, through the loader every project file
    /// goes through (migration, defaults for left-out fields, id normalization, a `name` marked
    /// `name_auto` dropped). Typed names are checked as given: an invalid one, or one that two
    /// widgets share, refuses the import (a duplicate is not suffixed as a copy would be).
    pub fn import_project(&mut self, name: &str, json_text: &str) -> ToolResult {
        let name = clean_name(name)?;
        if self.projects.contains_key(&name) {
            return Err(format!(
                "a project named '{name}' is already open; close it first or pick another name"
            ));
        }
        let project =
            Project::from_json(json_text).map_err(|e| format!("cannot import '{name}': {e}"))?;
        let problems = name_problems(&project);
        if !problems.is_empty() {
            return Err(format!("cannot import '{name}': {}", problems.join("; ")));
        }
        let name = self.insert(
            &name,
            Entry {
                editor: Editor::from_project(project),
                path: None,
            },
        )?;
        Ok(Self::summary(&name, &self.projects[&name]))
    }

    /// Returns project `name` as the JSON text the GUI saves, with each widget's Name added:
    /// `name` holds the resolved Name and an Auto name also gets `name_auto: true`, which the
    /// loader reads to drop it again, so the text loads back to the same project. With
    /// `compact`, without the fields and props that equal the defaults the loader fills in.
    pub fn get_project(&self, name: &str, compact: bool) -> Result<String, String> {
        let project = self.entry(name)?.editor.project();
        let fail = |e: String| format!("cannot serialize project: {e}");
        let mut value: Value = if compact {
            let text = project.to_compact_json().map_err(|e| fail(e.to_string()))?;
            serde_json::from_str(&text).map_err(|e| fail(e.to_string()))?
        } else {
            to_value(project)?
        };
        if let Some(Value::Array(list)) = value.get_mut("widgets") {
            for ((raw, widget), name) in list.iter_mut().zip(&project.widgets).zip(project.names())
            {
                mark_name(raw, widget, &name);
            }
        }
        serde_json::to_string_pretty(&value).map_err(|e| fail(e.to_string()))
    }

    /// Renders project `name` to a PNG, writing it to `path` when given. Returns the PNG bytes
    /// and a short description (size and path).
    pub fn render_png(
        &self,
        name: &str,
        options: &crate::render::RenderOptions,
        path: Option<&str>,
    ) -> Result<(Vec<u8>, String), String> {
        let project = self.entry(name)?.editor.project();
        let image = crate::render::render(project, options)?;
        let png = image.to_png()?;
        let mut text = format!("{} x {} pixels", image.width, image.height);
        if let Some(p) = path.filter(|p| !p.trim().is_empty()) {
            std::fs::write(p, &png).map_err(|e| format!("cannot write '{p}': {e}"))?;
            text.push_str(&format!(", written to {p}"));
        }
        Ok((png, text))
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
        Ok(json!({ "kinds": kind_entries()?, "notes": NESTING_NOTES }))
    }

    /// Describes the project format: widget catalog, dock areas, a JSON schema
    /// of the project file and a small example project.
    pub fn describe_format() -> ToolResult {
        let categories: Vec<Value> = WidgetCategory::all()
            .iter()
            .map(|c| {
                let kinds: Vec<String> = WidgetKind::widgets_in_category(*c)
                    .iter()
                    .map(|k| format!("{k:?}"))
                    .collect();
                json!({ "name": c.display_name(), "kinds": kinds })
            })
            .collect();
        let areas: Vec<Value> = DockArea::all()
            .iter()
            .map(|a| json!({ "name": a.name(), "description": a.description() }))
            .collect();
        let mut sample = Editor::new();
        let button = sample.add_widget(WidgetKind::Button, pos2(20.0, 20.0), DockArea::Free);
        sample.rename(button, Some("ok_button".to_owned()))?;
        Ok(json!({
            "coordinates": "Canvas pixels; the origin is the top-left corner, x grows to the \\
                            right and y downwards.",
            "kinds": kind_entries()?,
            "nesting": NESTING_NOTES,
            "names": NAME_NOTES,
            "categories": categories,
            "dock_areas": areas,
            "project_schema": project_schema(),
            "example_project": to_value(sample.project())?,
        }))
    }

    /// Checks project JSON text and lists everything wrong with it.
    ///
    /// `problems` makes the project unusable (or lossy to open); `warnings`
    /// are suspicious but harmless. Nothing is opened or changed.
    pub fn validate_project(json_text: &str) -> ToolResult {
        let mut problems: Vec<String> = Vec::new();
        let mut warnings: Vec<String> = Vec::new();
        let mut widgets: Option<usize> = None;
        let mut hint: Option<&str> = None;
        match serde_json::from_str::<Value>(json_text) {
            Err(e) => problems.push(format!("not valid JSON: {e}")),
            Ok(value) => {
                warnings = unknown_fields(&value);
                match Project::from_value(value) {
                    Ok(project) => {
                        widgets = Some(project.widgets.len());
                        let report = check_project(&project);
                        problems = report.problems;
                        warnings.extend(report.warnings);
                    }
                    Err(ProjectError::Invalid(list)) => {
                        problems = list;
                        hint = Some("call describe_format for the expected schema");
                    }
                    Err(e @ ProjectError::UnsupportedVersion { .. }) => {
                        problems.push(e.to_string())
                    }
                    Err(e) => {
                        problems.push(format!("does not match the project format: {e}"));
                        hint = Some("call describe_format for the expected schema");
                    }
                }
            }
        }
        Ok(json!({
            "valid": problems.is_empty(),
            "widgets": widgets,
            "problems": problems,
            "warnings": warnings,
            "hint": hint,
        }))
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
        self.add_named_widget(project, kind, x, y, area, None)
    }

    /// Adds a widget of `kind` with default size and properties at (`x`, `y`), with the Typed
    /// name `name` (`None` or empty for an Auto name), as one undo step. An invalid or taken
    /// name adds nothing. Returns the widget with its Name (see [`Workspace::get_project`]).
    pub fn add_named_widget(
        &mut self,
        project: &str,
        kind: &str,
        x: f32,
        y: f32,
        area: Option<&str>,
        name: Option<&str>,
    ) -> ToolResult {
        let kind = parse_kind(kind)?;
        let area = area.map(parse_area).transpose()?.unwrap_or_default();
        let pos = pos2(finite("x", x)?, finite("y", y)?);
        let entry = self.entry_mut(project)?;
        let id = entry
            .editor
            .try_edit(|p, next_id| -> Result<WidgetId, String> {
                let id = spawn_widget(p, next_id, kind, pos, area);
                if let Some(name) = name {
                    rename_widget(p, id, Some(name.to_owned()))?;
                }
                Ok(id)
            })?;
        widget_json(entry.editor.project(), id)
    }

    /// Adds a tree of widgets in one undo step, all or nothing.
    ///
    /// The entries of `specs` are nested in the container `parent` (or are roots) at position
    /// `index` among its children (the roots of their dock area), in order; `None` appends. Each
    /// entry takes the kind's defaults for what it leaves out, its `props` are checked like
    /// those of [`Workspace::update_widget`], and its `name` like a rename. Returns the new ids,
    /// with their Names, in the shape of `specs`.
    pub fn add_widgets(
        &mut self,
        project: &str,
        parent: Option<WidgetRef>,
        index: Option<usize>,
        specs: &[WidgetSpec],
    ) -> ToolResult {
        if specs.is_empty() {
            return Err("widgets must not be empty".to_owned());
        }
        let parent = match parent {
            Some(r) => Some(self.resolve(project, r)?),
            None => None,
        };
        let entry = self.entry_mut(project)?;
        let tree = entry
            .editor
            .try_edit(|p, next_id| -> Result<Vec<Value>, String> {
                let parent_area = match parent {
                    None => None,
                    Some(id) => {
                        let w = p
                            .widget(id)
                            .ok_or(ParentError::UnknownParent(id).to_string())?;
                        if !w.kind.is_container() {
                            return Err(ParentError::NotContainer {
                                parent: id,
                                kind: w.kind,
                            }
                            .to_string());
                        }
                        Some(w.area)
                    }
                };
                let link = parent.zip(parent_area);
                let mut tree = build_specs(p, next_id, specs, link, "widgets")?;
                if index.is_some() {
                    let mut placed: Vec<DockArea> = Vec::new();
                    for node in &tree {
                        let id = WidgetId::new(node["id"].as_u64().unwrap_or_default());
                        let area = p.widget(id).map(|w| w.area).unwrap_or_default();
                        let offset = placed.iter().filter(|a| **a == area).count();
                        placed.push(area);
                        set_parent(p, id, parent, index.map(|i| i.saturating_add(offset)))
                            .map_err(|e| e.to_string())?;
                    }
                }
                add_tree_names(p, &mut tree);
                Ok(tree)
            })
            .map_err(|e| format!("{e}; nothing was added"))?;
        Ok(json!({ "widgets": tree }))
    }

    /// Changes geometry, properties, container and/or Name of one widget (named by id or Name)
    /// as a single undo step.
    ///
    /// Nothing changes if any requested change is invalid. The `parent` is looked up, by id or
    /// Name, before anything changes; the new name is given last and checked against the Names
    /// of the result.
    pub fn update_widget(
        &mut self,
        project: &str,
        id: impl Into<WidgetRef>,
        changes: &WidgetChanges,
    ) -> ToolResult {
        let id = self.resolve(project, id.into())?;
        let new_parent = match &changes.parent {
            Some(Some(r)) => Some(Some(self.resolve(project, r.clone())?)),
            Some(None) => Some(None),
            None => None,
        };
        let entry = self.entry_mut(project)?;
        // Everything is done on a copy, which replaces the project only when all of it worked.
        let mut trial = entry.editor.project().clone();
        let mut widget: Widget = trial
            .widget(id)
            .cloned()
            .ok_or_else(|| format!("no widget with id {id} in project '{}'", project.trim()))?;

        let old_pos = widget.pos;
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
        let area = changes.area.as_deref().map(parse_area).transpose()?;
        if let Some(patch) = &changes.props {
            widget.props = merge_props(&widget.props, patch)?;
        }

        if let Some(slot) = trial.widget_mut(id) {
            *slot = widget;
        }
        // Moving a container moves what is nested in it.
        translate_descendants(&mut trial, id, pos - old_pos);
        if let Some(area) = area {
            set_area(&mut trial, id, area);
        }
        match (new_parent, changes.index) {
            (Some(new_parent), index) => {
                set_parent(&mut trial, id, new_parent, index).map_err(|e| e.to_string())?;
            }
            (None, Some(index)) => {
                let current = trial.parent_of(id).map(|w| w.id);
                set_parent(&mut trial, id, current, Some(index)).map_err(|e| e.to_string())?;
            }
            (None, None) => {}
        }
        if let Some(name) = &changes.name {
            rename_widget(&mut trial, id, name.clone())?;
        }

        let result = widget_json(&trial, id)?;
        entry.editor.edit(|p: &mut Project| *p = trial);
        Ok(result)
    }

    /// The id of the widget `r` names in project `project` (see [`resolve_refs`]): a Name must
    /// exist, an id is returned as it is.
    fn resolve(&self, project: &str, r: WidgetRef) -> Result<WidgetId, String> {
        let ids = resolve_refs(self.entry(project)?.editor.project(), project, &[r])?;
        ids.first()
            .copied()
            .ok_or_else(|| "internal error: no widget resolved".to_owned())
    }

    /// The ids of the widgets `refs` (ids or Names) names in project `project`; every one must
    /// exist.
    fn require_ids<R: Clone + Into<WidgetRef>>(
        &self,
        project: &str,
        refs: &[R],
    ) -> Result<Vec<WidgetId>, String> {
        if refs.is_empty() {
            return Err("ids must not be empty".to_owned());
        }
        let refs: Vec<WidgetRef> = refs.iter().cloned().map(Into::into).collect();
        let entry = self.entry(project)?;
        let ids = resolve_refs(entry.editor.project(), project, &refs)
            .map_err(|e| format!("{e}; nothing was changed"))?;
        let missing: Vec<String> = ids
            .iter()
            .filter(|&&id| entry.editor.project().widget(id).is_none())
            .map(WidgetId::to_string)
            .collect();
        if !missing.is_empty() {
            return Err(format!(
                "no widget with id {} in project '{}'; nothing was changed",
                missing.join(", "),
                project.trim()
            ));
        }
        Ok(ids)
    }

    /// The id of the widget `r` (an id or a Name) in project `project`, for an argument such as
    /// render_png's `widget`: a Name must exist, an id is returned as it is.
    pub fn widget_id(&self, project: &str, r: impl Into<WidgetRef>) -> Result<WidgetId, String> {
        self.resolve(project, r.into())
    }

    /// Deletes widgets (ids or Names); all must exist or nothing is deleted.
    pub fn delete_widgets<R: Clone + Into<WidgetRef>>(
        &mut self,
        project: &str,
        ids: &[R],
    ) -> ToolResult {
        let ids = self.require_ids(project, ids)?;
        let removed = self.entry_mut(project)?.editor.delete(&ids);
        Ok(json!({ "removed": removed }))
    }

    /// Duplicates widgets (ids or Names); all must exist or nothing is duplicated. Returns the
    /// copies with their Names (a copy of a Typed name gets a free `_2`, `_3`... suffix).
    pub fn duplicate_widgets<R: Clone + Into<WidgetRef>>(
        &mut self,
        project: &str,
        ids: &[R],
    ) -> ToolResult {
        let ids = self.require_ids(project, ids)?;
        let editor = &mut self.entry_mut(project)?.editor;
        let new_ids = editor.duplicate(&ids);
        Ok(json!({ "widgets": widgets_json(editor.project(), &new_ids)? }))
    }

    /// Validates `ids` for a layout operation needing `min` different widgets.
    fn layout_ids<R: Clone + Into<WidgetRef>>(
        &self,
        project: &str,
        ids: &[R],
        min: usize,
        tool: &str,
    ) -> Result<Vec<WidgetId>, String> {
        let ids = self.require_ids(project, ids)?;
        let n = distinct(&ids);
        if n < min {
            return Err(format!(
                "{tool} needs at least {min} different widget ids, got {n}; nothing was changed"
            ));
        }
        // The x/y and size of a child in a flow decide nothing: refuse, say why.
        if let Some(refusal) = flow_child_refusal(self.entry(project)?.editor.project(), &ids, tool)
        {
            return Err(refusal);
        }
        Ok(ids)
    }

    /// Returns the widgets with `ids` (each once, in `ids` order) after a layout change.
    fn layout_result(&self, project: &str, ids: &[WidgetId]) -> ToolResult {
        let project = self.entry(project)?.editor.project();
        Ok(json!({ "widgets": widgets_json(project, ids)? }))
    }

    /// Aligns widgets to an edge or center line as one undo step.
    ///
    /// `how` is one of `left`, `right`, `top`, `bottom`, `center_horizontal`,
    /// `center_vertical`. Needs at least two different widgets.
    pub fn align_widgets<R: Clone + Into<WidgetRef>>(
        &mut self,
        project: &str,
        ids: &[R],
        how: &str,
    ) -> ToolResult {
        let how = parse_align(how)?;
        let ids = self.layout_ids(project, ids, 2, "align_widgets")?;
        self.entry_mut(project)?.editor.align(&ids, how);
        self.layout_result(project, &ids)
    }

    /// Spreads widgets evenly between the outermost two along an axis, as one
    /// undo step. Needs at least three different widgets.
    pub fn distribute_widgets<R: Clone + Into<WidgetRef>>(
        &mut self,
        project: &str,
        ids: &[R],
        axis: &str,
    ) -> ToolResult {
        let axis = parse_axis(axis)?;
        let ids = self.layout_ids(project, ids, 3, "distribute_widgets")?;
        self.entry_mut(project)?.editor.distribute(&ids, axis);
        self.layout_result(project, &ids)
    }

    /// Gives all widgets the width or height of the first id, as one undo
    /// step. Needs at least two different widgets.
    pub fn match_widget_size<R: Clone + Into<WidgetRef>>(
        &mut self,
        project: &str,
        ids: &[R],
        what: &str,
    ) -> ToolResult {
        let what = parse_match(what)?;
        let ids = self.layout_ids(project, ids, 2, "match_widget_size")?;
        self.entry_mut(project)?.editor.match_size(&ids, what);
        self.layout_result(project, &ids)
    }

    /// Generates Rust source for project `name`.
    ///
    /// `format` is `single_file` (default), `separate_files` or `ui_only`;
    /// `comments` defaults to `true`. Does not change the project.
    pub fn generate_code(
        &self,
        name: &str,
        format: Option<&str>,
        comments: Option<bool>,
    ) -> Result<String, String> {
        let format = format.map(parse_format).transpose()?.unwrap_or_default();
        let entry = self.entry(name)?;
        let options = CodegenOptions {
            format,
            comments: comments.unwrap_or(true),
        };
        Ok(generate(entry.editor.project(), &options))
    }

    /// Undoes the last change of project `name`.
    pub fn undo(&mut self, name: &str) -> ToolResult {
        let entry = self.entry_mut(name)?;
        if !entry.editor.undo() {
            return Err(format!("nothing to undo in project '{}'", name.trim()));
        }
        Ok(Self::summary(name.trim(), entry))
    }

    /// Redoes the last undone change of project `name`.
    pub fn redo(&mut self, name: &str) -> ToolResult {
        let entry = self.entry_mut(name)?;
        if !entry.editor.redo() {
            return Err(format!("nothing to redo in project '{}'", name.trim()));
        }
        Ok(Self::summary(name.trim(), entry))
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
    /// Typed name: a snake_case identifier (lowercase ASCII letters, digits and `_`, not
    /// starting with a digit, not a Rust keyword), unique in the project, that also names the
    /// widget's generated state field. Absent or empty for an Auto name. See describe_format.
    name: Option<String>,
}

/// Arguments of `import_project`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct ImportArgs {
    /// Name to give the project; it is the handle used by every other tool.
    project: String,
    /// The project JSON text, as returned by get_project (compact or not) or written by hand
    /// following describe_format.
    json: String,
}

/// Arguments of `get_project`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct GetProjectArgs {
    /// Name of the project.
    project: String,
    /// Leave out every widget field and property equal to the default the loader fills in
    /// (size, z, area, parent, props of the kind's defaults). Defaults to false.
    compact: Option<bool>,
}

/// Arguments of `render_png`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct RenderPngArgs {
    /// Name of the project.
    project: String,
    /// File to write the PNG to as well. Optional.
    path: Option<String>,
    /// Pixels per canvas point, 0.1 to 8. Defaults to 1.
    scale: Option<f32>,
    /// Outline every widget and label it with its id. Defaults to false.
    show_ids: Option<bool>,
    /// Crop the image to this widget: its id, or its Name as a string.
    widget: Option<WidgetRef>,
}

/// Arguments of `add_widgets`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct AddWidgetsArgs {
    /// Name of the project.
    project: String,
    /// The container to nest the widgets in: its id, or its Name as a string. Without it they
    /// are roots.
    parent: Option<WidgetRef>,
    /// Position of the first widget among the siblings (the children of `parent`, or the roots of
    /// the area), counted from 0. Without it the widgets come last.
    index: Option<usize>,
    /// The widgets to add, in order; a container may carry `children`. All or nothing.
    widgets: Vec<WidgetSpec>,
}

/// Reads `null` as `Some(None)`, so that an absent field (`None`) differs from an explicit null.
fn explicit_null<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

/// Arguments of `update_widget`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct UpdateWidgetArgs {
    /// Name of the project.
    project: String,
    /// The widget: its id (as returned by add_widget or found in get_project), or its Name as
    /// a string.
    id: WidgetRef,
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
    /// Container to nest the widget in (an id, or its Name as a string), or null to make it a
    /// root. The widget and everything in it take the container's dock area. Fails for a cycle
    /// or a widget that is not a container.
    #[serde(default, deserialize_with = "explicit_null")]
    #[schemars(with = "Option<WidgetRef>")]
    parent: Option<Option<WidgetRef>>,
    /// Position among the new siblings (the children of the container, or the roots of the
    /// area), counted from 0 without the widget itself. Alone it reorders the widget in its
    /// current container; this is the order of flow children.
    index: Option<usize>,
    /// New Typed name: a unique snake_case identifier (lowercase ASCII letters, digits and `_`,
    /// not starting with a digit, not a Rust keyword) that also names the generated state
    /// field. null or "" gives the widget an Auto name again. Refused when invalid or already
    /// another widget's Name.
    #[serde(default, deserialize_with = "explicit_null")]
    #[schemars(with = "Option<String>")]
    name: Option<Option<String>>,
}

/// Arguments of `delete_widgets` and `duplicate_widgets`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct WidgetIdsArgs {
    /// Name of the project.
    project: String,
    /// The widgets: ids, or Names as strings. All must exist.
    ids: Vec<WidgetRef>,
}

/// Arguments of `align_widgets`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct AlignArgs {
    /// Name of the project.
    project: String,
    /// The widgets to align, by id or Name (at least 2 different ones, all must exist).
    ids: Vec<WidgetRef>,
    /// left, right, top, bottom (align to that edge of the group), center_horizontal or
    /// center_vertical (center on the average center line).
    how: String,
}

/// Arguments of `distribute_widgets`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct DistributeArgs {
    /// Name of the project.
    project: String,
    /// The widgets to spread, by id or Name (at least 3 different ones, all must exist).
    ids: Vec<WidgetRef>,
    /// horizontal (left to right) or vertical (top to bottom).
    axis: String,
}

/// Arguments of `match_widget_size`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct MatchSizeArgs {
    /// Name of the project.
    project: String,
    /// The widgets, by id or Name; the first one is the reference (at least 2 different ones,
    /// all must exist).
    ids: Vec<WidgetRef>,
    /// width or height: the dimension copied from the first widget to the others.
    dimension: String,
}

/// Arguments of `generate_code`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct GenerateCodeArgs {
    /// Name of the project.
    project: String,
    /// single_file (default): one complete main.rs; separate_files: a Cargo.toml and a
    /// src/main.rs, each under a `// FILE:` header in one text; ui_only: the state struct with
    /// its Default impl and the UI function, to embed in an existing app where `egui` is in
    /// scope.
    format: Option<String>,
    /// Add explanatory comments to the code. Defaults to true.
    comments: Option<bool>,
}

/// Arguments of `validate_project`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct ValidateArgs {
    /// The project JSON text to check, as returned by get_project or saved to a file.
    json: String,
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
                       widget with its id, kind, position, size, z-order, area, parent, \
                       properties and Name (`name`; an Auto name also has `name_auto: true`, \
                       so the text loads back without turning it into a Typed name). With \
                       compact true, leave out the fields and properties equal to the \
                       defaults (the result loads back to the same project).",
        annotations(read_only_hint = true)
    )]
    fn get_project(&self, Parameters(a): Parameters<GetProjectArgs>) -> Result<String, String> {
        self.ws()
            .get_project(&a.project, a.compact.unwrap_or(false))
    }

    #[tool(
        description = "Create a project from project JSON text (as returned by get_project or \
                       written by hand, see describe_format), through the same loader as \
                       open_project: older formats are migrated, left-out fields take the \
                       kind's defaults and duplicate ids are renumbered. A `name` is the \
                       widget's Typed name (ignored with `name_auto: true`); an invalid one, or \
                       one two widgets share, refuses the import. Returns the project \
                       summary.",
        annotations(read_only_hint = false)
    )]
    fn import_project(&self, Parameters(a): Parameters<ImportArgs>) -> Result<String, String> {
        to_text(self.ws().import_project(&a.project, &a.json))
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
        description = "Add a widget of a kind with its default size and properties, and \
                       optionally a Typed name (`name`); use update_widget to change them. \
                       Returns the new widget with its id and Name.",
        annotations(read_only_hint = false)
    )]
    fn add_widget(&self, Parameters(a): Parameters<AddWidgetArgs>) -> Result<String, String> {
        to_text(self.ws().add_named_widget(
            &a.project,
            &a.kind,
            a.x.unwrap_or(0.0),
            a.y.unwrap_or(0.0),
            a.area.as_deref(),
            a.name.as_deref(),
        ))
    }

    #[tool(
        description = "Add a tree of widgets in one undoable step, all or nothing. Each entry \
                       has a kind and optionally x, y, width, height, area, props, a Typed \
                       name and, for a container, children. Optionally nest them in a \
                       container (parent: an id or a Name) at a position (index). Returns the \
                       new ids and Names in the same tree shape.",
        annotations(read_only_hint = false)
    )]
    fn add_widgets(&self, Parameters(a): Parameters<AddWidgetsArgs>) -> Result<String, String> {
        to_text(
            self.ws()
                .add_widgets(&a.project, a.parent, a.index, &a.widgets),
        )
    }

    #[tool(
        description = "Change a widget's position, size, z-order, dock area, container \
                       (parent, index), properties and/or Typed name (name; null or \"\" for \
                       an Auto name) in one undoable step. The widget (id) and the container \
                       (parent) are ids or Names. Only the fields you pass change. Returns the \
                       updated widget. Nothing changes if a value is invalid.",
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
            parent: a.parent,
            index: a.index,
            name: a.name,
        };
        to_text(self.ws().update_widget(&a.project, a.id, &changes))
    }

    #[tool(
        description = "Delete widgets by id or Name. All must exist, or nothing is deleted.",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    fn delete_widgets(&self, Parameters(a): Parameters<WidgetIdsArgs>) -> Result<String, String> {
        to_text(self.ws().delete_widgets(&a.project, &a.ids))
    }

    #[tool(
        description = "Duplicate widgets by id or Name; each copy is offset by 20 pixels and \
                       gets a new id (a Typed name gets a free _2, _3... suffix). All must \
                       exist. Returns the new widgets.",
        annotations(read_only_hint = false)
    )]
    fn duplicate_widgets(
        &self,
        Parameters(a): Parameters<WidgetIdsArgs>,
    ) -> Result<String, String> {
        to_text(self.ws().duplicate_widgets(&a.project, &a.ids))
    }

    #[tool(
        description = "Align widgets to the left, right, top or bottom edge of the group, or \
                       center them horizontally or vertically, in one undoable step. Needs \
                       at least 2 different widgets (ids or Names) that all exist. Returns \
                       the widgets.",
        annotations(read_only_hint = false, idempotent_hint = true)
    )]
    fn align_widgets(&self, Parameters(a): Parameters<AlignArgs>) -> Result<String, String> {
        to_text(self.ws().align_widgets(&a.project, &a.ids, &a.how))
    }

    #[tool(
        description = "Spread widgets evenly along an axis between the outermost two, in one \
                       undoable step. Needs at least 3 different widgets (ids or Names) that \
                       all exist. Returns the widgets.",
        annotations(read_only_hint = false, idempotent_hint = true)
    )]
    fn distribute_widgets(
        &self,
        Parameters(a): Parameters<DistributeArgs>,
    ) -> Result<String, String> {
        to_text(self.ws().distribute_widgets(&a.project, &a.ids, &a.axis))
    }

    #[tool(
        description = "Give widgets the width or height of the first one in the list, in \
                       one undoable step. Needs at least 2 different widgets (ids or Names) \
                       that all exist. Returns the widgets.",
        annotations(read_only_hint = false, idempotent_hint = true)
    )]
    fn match_widget_size(
        &self,
        Parameters(a): Parameters<MatchSizeArgs>,
    ) -> Result<String, String> {
        to_text(
            self.ws()
                .match_widget_size(&a.project, &a.ids, &a.dimension),
        )
    }

    #[tool(
        description = "Generate Rust egui source for a project, as plain text: a single \
                       file, separate files (Cargo.toml and src/main.rs) or just the state \
                       and UI function. The project is not changed.",
        annotations(read_only_hint = true)
    )]
    fn generate_code(&self, Parameters(a): Parameters<GenerateCodeArgs>) -> Result<String, String> {
        self.ws()
            .generate_code(&a.project, a.format.as_deref(), a.comments)
    }

    #[tool(
        description = "Render the project as a PNG image, the way the generated app would draw                        it (preview mode, with the enabled dock panels). Returns the image and                        a line with its size. With scale, draw at that many pixels per point;                        with show_ids, outline each widget and label it with its id; with                        widget, crop to that widget. With path, also write the PNG there.",
        annotations(read_only_hint = true)
    )]
    fn render_png(
        &self,
        Parameters(a): Parameters<RenderPngArgs>,
    ) -> Result<rmcp::model::CallToolResult, String> {
        use base64::Engine as _;
        let ws = self.ws();
        let widget = match a.widget {
            Some(r) => Some(ws.widget_id(&a.project, r)?),
            None => None,
        };
        let options = crate::render::RenderOptions {
            scale: a.scale.unwrap_or(1.0),
            show_ids: a.show_ids.unwrap_or(false),
            widget,
        };
        let (png, text) = ws.render_png(&a.project, &options, a.path.as_deref())?;
        drop(ws);
        let data = base64::engine::general_purpose::STANDARD.encode(png);
        Ok(rmcp::model::CallToolResult::success(vec![
            rmcp::model::ContentBlock::image(data, "image/png"),
            rmcp::model::ContentBlock::text(text),
        ]))
    }

    #[tool(
        description = "Undo the last change of a project (each project has its own history). \
                       Fails when there is nothing to undo.",
        annotations(read_only_hint = false)
    )]
    fn undo(&self, Parameters(a): Parameters<ProjectArgs>) -> Result<String, String> {
        to_text(self.ws().undo(&a.project))
    }

    #[tool(
        description = "Redo the last undone change of a project. Fails when there is \
                       nothing to redo.",
        annotations(read_only_hint = false)
    )]
    fn redo(&self, Parameters(a): Parameters<ProjectArgs>) -> Result<String, String> {
        to_text(self.ws().redo(&a.project))
    }

    #[tool(
        description = "Describe the project format: every widget kind with category, \
                       description and default size and properties, the dock areas, the \
                       rules of widget Names, a JSON schema of the project file and a small \
                       example project. Use it to \
                       write project JSON by hand, for example when turning existing egui \
                       code into a design.",
        annotations(read_only_hint = true)
    )]
    fn describe_format(&self) -> Result<String, String> {
        to_text(Workspace::describe_format())
    }

    #[tool(
        description = "Check project JSON text without opening it. Reports parse errors, \
                       fields that do not match the format, duplicate widget ids, invalid or \
                       duplicate Typed names, non-finite or non-positive sizes and \
                       out-of-range properties as a list of messages, plus warnings for \
                       ignored unknown fields.",
        annotations(read_only_hint = true)
    )]
    fn validate_project(&self, Parameters(a): Parameters<ValidateArgs>) -> Result<String, String> {
        to_text(Workspace::validate_project(&a.json))
    }
}

/// A non-empty string argument of a prompt request, trimmed.
fn prompt_argument<'a>(request: &'a GetPromptRequestParams, name: &str) -> Option<&'a str> {
    request
        .arguments
        .as_ref()?
        .get(name)?
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

#[tool_handler]
impl ServerHandler for RadBuilderMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_prompts()
                .enable_resources()
                .enable_skills()
                .build(),
        )
        .with_server_info(Implementation::new(
            "egui-rad-builder-mcp",
            env!("CARGO_PKG_VERSION"),
        ))
        .with_instructions(INSTRUCTIONS)
    }

    async fn list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, ErrorData> {
        let arguments = vec![
            PromptArgument::new("brief")
                .with_description(
                    "What to design: purpose, canvas size, dock panels, key widgets, look. \
                     Without it, the model asks the Brief questions first.",
                )
                .with_required(false),
            PromptArgument::new("project")
                .with_description("Name of an open project (or a project file) to continue.")
                .with_required(false),
        ];
        Ok(ListPromptsResult::with_all_items(vec![Prompt::new(
            DESIGN_PROMPT,
            Some(
                "Design an egui screen as a UI designer: Brief, build, render, critique, fix, \
                 validate.",
            ),
            Some(arguments),
        )]))
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, ErrorData> {
        if request.name != DESIGN_PROMPT {
            return Err(ErrorData::invalid_params(
                format!(
                    "unknown prompt '{}'; the prompt is '{DESIGN_PROMPT}'",
                    request.name
                ),
                None,
            ));
        }
        let text = designer::prompt_text(
            prompt_argument(&request, "brief"),
            prompt_argument(&request, "project"),
        );
        Ok(
            GetPromptResult::new(vec![PromptMessage::new_text(Role::User, text)])
                .with_description(designer::description())
                .into(),
        )
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        Ok(ListResourcesResult::with_all_items(vec![
            designer::resource(),
        ]))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        if request.uri != DESIGNER_SKILL_URI {
            return Err(ErrorData::resource_not_found(request.uri, None));
        }
        let contents = ResourceContents::text(DESIGNER_SKILL, DESIGNER_SKILL_URI)
            .with_mime_type("text/markdown");
        Ok(ReadResourceResult::new(vec![contents]).into())
    }

    async fn list_skills(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListSkillsResult, ErrorData> {
        Ok(ListSkillsResult::with_all_items(vec![designer::skill()]))
    }

    async fn get_skill(
        &self,
        request: GetSkillRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<GetSkillResult, ErrorData> {
        if request.uri != DESIGNER_SKILL_URI {
            return Err(ErrorData::invalid_params(
                format!("unknown skill {}", request.uri),
                None,
            ));
        }
        Ok(GetSkillResult::new(designer::skill()))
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
    fn render_png_returns_png_writes_path_and_reports_bad_widget() {
        let mut ws = ws_with("p");
        ws.add_widget("p", "Button", 10.0, 10.0, None).unwrap();
        let path = std::env::temp_dir().join("rb_render_png_test.png");
        let options = crate::render::RenderOptions::default();
        let (png, text) = ws.render_png("p", &options, path.to_str()).unwrap();
        assert_eq!(&png[1..4], b"PNG");
        assert!(
            text.contains("pixels") && text.contains("written to"),
            "{text}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), png);
        let _ = std::fs::remove_file(&path);
        let bad = crate::render::RenderOptions {
            widget: Some(WidgetId::new(999)),
            ..options
        };
        assert!(ws.render_png("p", &bad, None).unwrap_err().contains("999"));
        assert!(ws.render_png("zz", &options, None).is_err());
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
                "add_widgets",
                "align_widgets",
                "close_project",
                "delete_widgets",
                "describe_format",
                "distribute_widgets",
                "duplicate_widgets",
                "generate_code",
                "get_project",
                "import_project",
                "list_kinds",
                "list_projects",
                "match_widget_size",
                "new_project",
                "open_project",
                "redo",
                "render_png",
                "save_project",
                "undo",
                "update_widget",
                "validate_project",
            ]
        );
    }

    fn spec(v: Value) -> WidgetSpec {
        serde_json::from_value(v).unwrap()
    }

    fn ids_of(tree: &Value) -> Vec<u64> {
        tree["widgets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["id"].as_u64().unwrap())
            .collect()
    }

    fn project_of(ws: &Workspace, name: &str) -> Project {
        ws.entry(name).unwrap().editor.project().clone()
    }

    #[test]
    fn add_widgets_adds_a_tree_in_one_undo_step() {
        let mut ws = ws_with("p");
        let specs = [
            spec(json!({
                "kind": "Grid", "x": 10, "y": 20, "props": {"columns": 3},
                "children": [
                    {"kind": "Label", "props": {"text": "a"}},
                    {"kind": "Group", "children": [{"kind": "Button"}]},
                ]
            })),
            spec(json!({"kind": "button", "x": 5})),
        ];
        let tree = ws.add_widgets("p", None, None, &specs).unwrap();
        let top = tree["widgets"].as_array().unwrap();
        assert_eq!(top.len(), 2);
        assert_eq!(top[0]["kind"], "Grid");
        let kids = top[0]["children"].as_array().unwrap();
        assert_eq!(kids.len(), 2);
        assert_eq!(kids[1]["children"].as_array().unwrap().len(), 1);
        assert!(top[1]["children"].as_array().unwrap().is_empty());

        let p = project_of(&ws, "p");
        assert_eq!(p.widgets.len(), 5);
        assert!(p.parent_problems().is_empty());
        let grid = p
            .widget(WidgetId::new(top[0]["id"].as_u64().unwrap()))
            .unwrap();
        assert_eq!(grid.props.columns, 3);
        assert_eq!(grid.pos, pos2(10.0, 20.0));
        let group_id = WidgetId::new(kids[1]["id"].as_u64().unwrap());
        assert_eq!(p.children(grid.id).len(), 2);
        assert_eq!(p.children(group_id).len(), 1);
        // One undo step removes the whole tree.
        ws.undo("p").unwrap();
        assert!(project_of(&ws, "p").widgets.is_empty());
        assert!(ws.undo("p").is_err());
        // The id counter went back with it; the ids are reused without a clash.
        let again = ws.add_widgets("p", None, None, &specs).unwrap();
        assert_eq!(ids_of(&again), ids_of(&tree));
    }

    #[test]
    fn add_widgets_nests_in_a_container_at_an_index() {
        let mut ws = ws_with("p");
        let group = ws.add_widget("p", "Group", 0.0, 0.0, Some("Left")).unwrap()["id"]
            .as_u64()
            .unwrap();
        let first = ws.add_widgets(
            "p",
            Some(group.into()),
            None,
            &[spec(json!({"kind": "Label"}))],
        );
        let first = ids_of(&first.unwrap())[0];
        let added = ws
            .add_widgets(
                "p",
                Some(group.into()),
                Some(0),
                &[
                    spec(json!({"kind": "Button"})),
                    spec(json!({"kind": "Checkbox"})),
                ],
            )
            .unwrap();
        let added = ids_of(&added);
        let p = project_of(&ws, "p");
        let order: Vec<u64> = p
            .children(WidgetId::new(group))
            .iter()
            .map(|w| w.id.get())
            .collect();
        assert_eq!(order, vec![added[0], added[1], first]);
        // A child lies in the area of its container.
        assert!(
            p.children(WidgetId::new(group))
                .iter()
                .all(|w| w.area == DockArea::Left)
        );
        assert!(p.parent_problems().is_empty());
        // Roots can be placed too.
        let root = ws
            .add_widgets(
                "p",
                None,
                Some(0),
                &[spec(json!({"kind": "Label", "area": "Left"}))],
            )
            .unwrap();
        let p = project_of(&ws, "p");
        assert_eq!(p.roots(DockArea::Left)[0].id.get(), ids_of(&root)[0]);
    }

    #[test]
    fn a_failing_batch_changes_nothing() {
        let mut ws = ws_with("p");
        let label = ws.add_widget("p", "Label", 0.0, 0.0, None).unwrap()["id"]
            .as_u64()
            .unwrap();
        let group = ws.add_widget("p", "Group", 0.0, 0.0, None).unwrap()["id"]
            .as_u64()
            .unwrap();
        let before = ws.get_project("p", false).unwrap();
        let undo_before = ws.entry("p").unwrap().editor.can_undo();
        let good = json!({"kind": "Button", "children": []});
        for (parent, specs, expect) in [
            (
                None,
                vec![good.clone(), json!({"kind": "Nope"})],
                "widgets[1]: unknown widget kind",
            ),
            (
                None,
                vec![
                    good.clone(),
                    json!({"kind": "Label", "children": [{"kind": "Button"}]}),
                ],
                "widgets[1]: a Label is not a container",
            ),
            (
                None,
                vec![
                    json!({"kind": "Group", "children": [{"kind": "Button"}, {"kind": "Slider", "props": {"nope": 1}}]}),
                ],
                "widgets[0].children[1]: unknown property 'nope'",
            ),
            (
                None,
                vec![json!({"kind": "Group", "children": [{"kind": "Button", "width": -1}]})],
                "widgets[0].children[0]: width",
            ),
            (
                None,
                vec![json!({"kind": "Group", "children": [{"kind": "Button", "area": "Top"}]})],
                "differs from the area",
            ),
            (
                None,
                vec![json!({"kind": "Button", "x": null, "area": "Sky"})],
                "unknown dock area",
            ),
            (Some(label), vec![good.clone()], "not a container"),
            (Some(999), vec![good.clone()], "does not exist"),
            (None, vec![], "must not be empty"),
        ] {
            let specs: Vec<WidgetSpec> = specs.into_iter().map(spec).collect();
            let err = ws
                .add_widgets("p", parent.map(WidgetRef::from), None, &specs)
                .unwrap_err();
            assert!(err.contains(expect), "{err} does not contain {expect}");
            assert_eq!(ws.get_project("p", false).unwrap(), before, "{expect}");
            assert_eq!(ws.entry("p").unwrap().editor.can_undo(), undo_before);
        }
        assert!(ws.add_widgets("zz", None, None, &[spec(good)]).is_err());
        // The next id is the one it would have been.
        let next = ws.add_widget("p", "Label", 0.0, 0.0, None).unwrap();
        assert_eq!(next["id"].as_u64().unwrap(), group + 1);
    }

    fn big_project_json() -> String {
        // 1 Window > 1 Grid > 173 Labels = 175 widgets, children listed before their ids exist.
        let labels: Vec<Value> = (0..173)
            .map(|i| json!({"kind": {"t": "Label"}, "props": {"text": format!("l{i}")}}))
            .collect();
        let mut widgets = vec![
            json!({"kind": {"t": "Window"}}),
            json!({"kind": {"t": "Grid"}, "parent": 1, "props": {"columns": 4}}),
        ];
        widgets.extend(labels.into_iter().map(|mut l| {
            l["parent"] = json!(2);
            l
        }));
        for (i, w) in widgets.iter_mut().enumerate() {
            w["id"] = json!(i + 1);
        }
        json!({
            "widgets": widgets, "canvas_size": {"x": 400, "y": 300},
            "panel_top_enabled": false, "panel_bottom_enabled": false,
            "panel_left_enabled": false, "panel_right_enabled": false
        })
        .to_string()
    }

    #[test]
    fn import_project_loads_through_the_common_loader() {
        let mut ws = Workspace::new();
        let summary = ws.import_project(" big ", &big_project_json()).unwrap();
        assert_eq!(summary["name"], "big");
        assert_eq!(summary["widgets"], 175);
        assert_eq!(summary["path"], Value::Null);
        let p = project_of(&ws, "big");
        assert_eq!(p.format_version, FORMAT_VERSION);
        assert_eq!(p.children(WidgetId::new(2)).len(), 173);
        assert_eq!(
            p.widget(WidgetId::new(1)).unwrap().size,
            WidgetKind::Window.default_size()
        );
        assert!(check_project(&p).problems.is_empty());
        // The same file, opened from disk, gives the same project.
        let path = std::env::temp_dir().join(format!("rad_import_{}.json", std::process::id()));
        std::fs::write(&path, big_project_json()).unwrap();
        ws.open_project("disk", path.to_str().unwrap()).unwrap();
        std::fs::remove_file(&path).ok();
        assert_eq!(ws.get_project("disk", false), ws.get_project("big", false));

        // Duplicate ids are renumbered, a version 1 file is migrated.
        let dup = json!({
            "widgets": [{"kind": {"t": "Button"}, "id": 3}, {"kind": {"t": "Button"}, "id": 3}],
            "canvas_size": {"x": 1, "y": 1}, "panel_top_enabled": false,
            "panel_bottom_enabled": false, "panel_left_enabled": false,
            "panel_right_enabled": false
        });
        ws.import_project("dup", &dup.to_string()).unwrap();
        let ids: Vec<u64> = project_of(&ws, "dup")
            .widgets
            .iter()
            .map(|w| w.id.get())
            .collect();
        assert_eq!(ids, vec![3, 4]);
        assert_eq!(
            ws.add_widget("dup", "Label", 0.0, 0.0, None).unwrap()["id"],
            5
        );
    }

    #[test]
    fn import_project_reports_the_same_errors_as_open_project() {
        let mut ws = Workspace::new();
        let err = ws.import_project("a", "not json").unwrap_err();
        assert!(err.contains("cannot import 'a'"), "{err}");
        let err = ws
            .import_project("a", r#"{"format_version": 99, "widgets": []}"#)
            .unwrap_err();
        assert!(
            err.contains("newer than the newest supported version"),
            "{err}"
        );
        let err = ws
            .import_project("a", r#"{"widgets": [{"id": 1}]}"#)
            .unwrap_err();
        assert!(err.contains("widgets[0]: missing field `kind`"), "{err}");
        // The messages are the ones open_project gives for the same text.
        let path = std::env::temp_dir().join(format!("rad_import_bad_{}.json", std::process::id()));
        std::fs::write(&path, r#"{"widgets": [{"id": 1}]}"#).unwrap();
        let opened = ws.open_project("b", path.to_str().unwrap()).unwrap_err();
        std::fs::remove_file(&path).ok();
        assert!(
            opened.contains("widgets[0]: missing field `kind`"),
            "{opened}"
        );
        assert!(
            ws.list_projects().unwrap()["projects"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert!(ws.import_project(" ", "{}").is_err());
        ws.new_project("taken").unwrap();
        assert!(
            ws.import_project("taken", &big_project_json())
                .unwrap_err()
                .contains("already open")
        );
    }

    #[test]
    fn update_widget_nests_reorders_and_moves_subtrees() {
        let mut ws = ws_with("p");
        let tree = ws
            .add_widgets(
                "p",
                None,
                None,
                &[
                    spec(json!({"kind": "Group", "x": 10, "y": 10, "children": [
                        {"kind": "Label", "x": 12, "y": 12}, {"kind": "Button", "x": 14, "y": 14}
                    ]})),
                    spec(json!({"kind": "Vertical", "x": 200, "y": 0})),
                    spec(json!({"kind": "Label", "area": "Top"})),
                ],
            )
            .unwrap();
        let top = tree["widgets"].as_array().unwrap();
        let group = top[0]["id"].as_u64().unwrap();
        let label = top[0]["children"][0]["id"].as_u64().unwrap();
        let button = top[0]["children"][1]["id"].as_u64().unwrap();
        let vertical = top[1]["id"].as_u64().unwrap();
        let top_label = top[2]["id"].as_u64().unwrap();
        let order = |ws: &Workspace, parent: u64| -> Vec<u64> {
            project_of(ws, "p")
                .children(WidgetId::new(parent))
                .iter()
                .map(|w| w.id.get())
                .collect()
        };

        // Reorder alone: index without parent.
        let changes = WidgetChanges {
            index: Some(0),
            ..Default::default()
        };
        ws.update_widget("p", button, &changes).unwrap();
        assert_eq!(order(&ws, group), vec![button, label]);

        // Nest in another container, with the order.
        let changes = WidgetChanges {
            parent: Some(Some(vertical.into())),
            index: Some(0),
            ..Default::default()
        };
        let moved = ws.update_widget("p", label, &changes).unwrap();
        assert_eq!(moved["parent"], vertical);
        assert_eq!(order(&ws, vertical), vec![label]);
        assert_eq!(order(&ws, group), vec![button]);

        // Moving a container moves its subtree; the widget keeps its children.
        let before = project_of(&ws, "p")
            .widget(WidgetId::new(button))
            .unwrap()
            .pos;
        let changes = WidgetChanges {
            x: Some(110.0),
            y: Some(10.0),
            ..Default::default()
        };
        ws.update_widget("p", group, &changes).unwrap();
        let p = project_of(&ws, "p");
        assert_eq!(
            p.widget(WidgetId::new(button)).unwrap().pos,
            before + egui::vec2(100.0, 0.0)
        );
        assert_eq!(
            p.widget(WidgetId::new(label)).unwrap().pos,
            pos2(12.0, 12.0)
        );

        // Nesting a container takes its subtree along, with its area; null makes it a root.
        let changes = WidgetChanges {
            area: Some("Right".to_owned()),
            ..Default::default()
        };
        ws.update_widget("p", vertical, &changes).unwrap();
        let p = project_of(&ws, "p");
        assert_eq!(
            p.widget(WidgetId::new(label)).unwrap().area,
            DockArea::Right
        );
        let changes = WidgetChanges {
            parent: Some(None),
            ..Default::default()
        };
        ws.update_widget("p", label, &changes).unwrap();
        let p = project_of(&ws, "p");
        assert!(p.widget(WidgetId::new(label)).unwrap().parent.is_none());
        assert!(p.parent_problems().is_empty());

        // One undo step for the whole update.
        let before = ws.get_project("p", false).unwrap();
        let changes = WidgetChanges {
            parent: Some(Some(group.into())),
            x: Some(1.0),
            props: props(json!({"text": "moved"})),
            ..Default::default()
        };
        ws.update_widget("p", label, &changes).unwrap();
        ws.undo("p").unwrap();
        assert_eq!(ws.get_project("p", false).unwrap(), before);

        // Refusals change nothing: cycle, not a container, unknown parent, other area.
        let before = ws.get_project("p", false).unwrap();
        let cases = [
            (group, Some(Some(button)), "not a container"),
            (vertical, Some(Some(vertical)), "cannot be nested"),
            (label, Some(Some(999)), "does not exist"),
        ];
        for (id, parent, expect) in cases {
            let changes = WidgetChanges {
                parent: parent.map(|p| p.map(WidgetRef::from)),
                x: Some(77.0),
                ..Default::default()
            };
            let err = ws.update_widget("p", id, &changes).unwrap_err();
            assert!(err.contains(expect), "{err}");
            assert_eq!(ws.get_project("p", false).unwrap(), before);
        }
        let changes = WidgetChanges {
            parent: Some(Some(label.into())),
            ..Default::default()
        };
        assert!(ws.update_widget("p", vertical, &changes).is_err());
        // A cycle: nest the group in a container inside it.
        let inner = ws
            .add_widgets(
                "p",
                Some(group.into()),
                None,
                &[spec(json!({"kind": "Group"}))],
            )
            .unwrap();
        let inner = ids_of(&inner)[0];
        let before = ws.get_project("p", false).unwrap();
        let changes = WidgetChanges {
            parent: Some(Some(inner.into())),
            ..Default::default()
        };
        let err = ws.update_widget("p", group, &changes).unwrap_err();
        assert!(err.contains("cannot be nested"), "{err}");
        assert_eq!(ws.get_project("p", false).unwrap(), before);
        let _ = top_label;
    }

    #[test]
    fn update_parent_is_read_as_absent_or_null_or_id() {
        let args = |v: Value| serde_json::from_value::<UpdateWidgetArgs>(v).unwrap();
        let base = json!({"project": "p", "id": 1});
        assert_eq!(args(base.clone()).parent, None);
        let mut with = base.clone();
        with["parent"] = Value::Null;
        assert_eq!(args(with.clone()).parent, Some(None));
        with["parent"] = json!(7);
        assert_eq!(args(with.clone()).parent, Some(Some(WidgetRef::Id(7))));
        with["parent"] = json!("form");
        assert_eq!(
            args(with.clone()).parent,
            Some(Some(WidgetRef::Name("form".to_owned())))
        );
        // The widget and its name are read the same way.
        let named = args(json!({"project": "p", "id": "ok_button", "name": null}));
        assert_eq!(named.id, WidgetRef::Name("ok_button".to_owned()));
        assert_eq!(named.name, Some(None));
        assert_eq!(args(base).name, None);
    }

    #[test]
    fn compact_get_project_omits_defaults_and_loads_back_equal() {
        let mut ws = ws_with("p");
        ws.add_widgets(
            "p",
            None,
            None,
            &[
                spec(
                    json!({"kind": "Grid", "x": 4, "props": {"columns": 3, "striped": false},
                    "children": [
                        {"kind": "Label", "props": {"text": "hello"}},
                        {"kind": "Button", "width": 99},
                        {"kind": "Slider"}
                    ]}),
                ),
                spec(json!({"kind": "Window", "area": "Top", "children": [{"kind": "Label"}]})),
                spec(json!({"kind": "Label", "area": "Left"})),
            ],
        )
        .unwrap();
        ws.update_widget(
            "p",
            3,
            &WidgetChanges {
                z: Some(-4),
                ..Default::default()
            },
        )
        .unwrap();
        let full = ws.get_project("p", false).unwrap();
        let compact = ws.get_project("p", true).unwrap();
        assert!(
            compact.len() < full.len() / 2,
            "{} vs {}",
            compact.len(),
            full.len()
        );
        let value: Value = serde_json::from_str(&compact).unwrap();
        let widgets = value["widgets"].as_array().unwrap();
        let label = &widgets[1];
        assert_eq!(label["props"], json!({"text": "hello"}));
        assert!(label.get("size").is_none() && label.get("z").is_none());
        assert!(label.get("area").is_none() && widgets[0].get("parent").is_none());
        assert_eq!(label["parent"], 1);
        assert_eq!(widgets[1]["id"], 2);
        assert_eq!(
            widgets[2]["size"],
            json!({"x": 99.0, "y": WidgetKind::Button.default_size().y})
        );
        assert!(widgets[3].get("props").is_none());
        assert_eq!(widgets[2]["z"], -4);
        assert_eq!(widgets[4]["area"], "Top");
        assert!(widgets[5].get("area").is_some());
        // Without compact the output is the one the GUI saves, plus each widget's Name (all of
        // them Auto here, so marked).
        let saved_project = project_of(&ws, "p");
        let mut saved: Value = serde_json::from_str(&saved_project.to_json().unwrap()).unwrap();
        for (w, name) in saved["widgets"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .zip(saved_project.names())
        {
            w["name"] = json!(name);
            w["name_auto"] = json!(true);
        }
        assert_eq!(serde_json::from_str::<Value>(&full).unwrap(), saved);
        assert_eq!(widgets[5]["name"], "w5_label_6");
        assert_eq!(widgets[5]["name_auto"], true);

        let mut other = Workspace::new();
        other.import_project("q", &compact).unwrap();
        assert_eq!(project_of(&other, "q"), project_of(&ws, "p"));
        // And the compact text of the copy is the same text.
        assert_eq!(other.get_project("q", true).unwrap(), compact);
        // The big project too.
        other.import_project("big", &big_project_json()).unwrap();
        let c = other.get_project("big", true).unwrap();
        other.import_project("big2", &c).unwrap();
        assert_eq!(project_of(&other, "big2"), project_of(&other, "big"));
    }

    #[test]
    fn instructions_and_catalogs_cover_nesting_and_the_new_tools() {
        let kinds = Workspace::list_kinds().unwrap();
        let format = Workspace::describe_format().unwrap();
        let catalogs = [
            kinds["notes"].as_str().unwrap(),
            format["nesting"].as_str().unwrap(),
        ];
        let words = [
            "add_widgets",
            "import_project",
            "parent",
            "flow",
            "striped",
            "compact",
            "Horizontal",
            "Vertical",
            "HorizontalWrapped",
            "RightToLeft",
            "Grid",
        ];
        for word in words {
            assert!(INSTRUCTIONS.contains(word), "instructions: {word}");
            for text in catalogs {
                assert!(text.contains(word), "catalog: {word}");
            }
        }
        for word in ["design_ui", "egui-ui-designer", "brief", "Recipes"] {
            assert!(INSTRUCTIONS.contains(word), "instructions: {word}");
        }
    }

    #[test]
    fn the_designer_skill_parses_and_its_prompt_carries_the_arguments() {
        assert_eq!(designer::field("name"), DESIGNER_SKILL_NAME);
        assert!(designer::description().starts_with("Design an egui user interface"));
        assert!(designer::body().starts_with("# egui UI designer"));
        assert!(designer::skill().validate().is_ok());

        let bare = designer::prompt_text(None, None);
        assert!(bare.starts_with(designer::body().trim_end()));
        assert!(bare.contains("No Brief was given"));
        let briefed = designer::prompt_text(Some("A settings window"), Some("app"));
        assert!(briefed.contains("A settings window"));
        assert!(briefed.contains("`app`"));
        assert!(!briefed.contains("No Brief was given"));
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
            ws.get_project("a", false)
                .unwrap_err()
                .contains("no project named")
        );
        assert!(ws.close_project("a").is_err());
        assert!(ws.get_project("b", false).is_ok());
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
    fn update_accepts_and_checks_the_format_2_props() {
        let mut ws = ws_with("p");
        ws.add_widget("p", "DragValue", 0.0, 0.0, None).unwrap();
        let set = |ws: &mut Workspace, patch: Value| {
            let changes = WidgetChanges {
                props: props(patch),
                ..Default::default()
            };
            ws.update_widget("p", 1, &changes)
        };
        let w = set(
            &mut ws,
            json!({
                "hint": "h", "prefix": "~", "suffix": " mm", "decimals": 3, "step": 0.5,
                "speed": 0.1, "logarithmic": true, "disabled_tooltip": "off",
                "text_color": [1, 2, 3, 4], "weak": true, "strong": true, "italics": true,
                "text_size": 18.0
            }),
        )
        .unwrap();
        assert_eq!(w["props"]["suffix"], " mm");
        let w = set(
            &mut ws,
            json!({
                "fill_width": true, "fill_height": true, "lock_size": true,
                "lock_position": true, "keep_aspect": true
            }),
        )
        .unwrap();
        for flag in [
            "fill_width",
            "fill_height",
            "lock_size",
            "lock_position",
            "keep_aspect",
        ] {
            assert_eq!(w["props"][flag], true, "{flag}");
        }
        assert_eq!(w["props"]["decimals"], 3);
        assert_eq!(w["props"]["text_color"], json!([1, 2, 3, 4]));
        assert_eq!(w["parent"], Value::Null);
        // null clears an optional prop.
        let w = set(
            &mut ws,
            json!({"decimals": null, "step": null, "text_color": null}),
        );
        assert_eq!(w.unwrap()["props"]["step"], Value::Null);

        for (patch, needle) in [
            (json!({"decimals": 16}), "decimals"),
            (json!({"step": 0.0}), "step"),
            (json!({"step": -1.0}), "step"),
            (json!({"text_size": 0.0}), "text_size"),
            (json!({"text_size": -3.0}), "text_size"),
            (json!({"text_color": [1, 2, 3]}), "invalid property"),
            (json!({"speed": "fast"}), "invalid property"),
        ] {
            let err = set(&mut ws, patch.clone()).unwrap_err();
            assert!(err.contains(needle), "{patch}: {err}");
        }
        let mut p = WidgetKind::DragValue.default_props();
        p.speed = f64::NAN;
        assert!(check_props(&p).unwrap_err().contains("speed"));
        p.speed = 1.0;
        p.step = Some(f64::INFINITY);
        assert!(check_props(&p).unwrap_err().contains("step"));
        p.step = None;
        p.text_size = Some(f32::NAN);
        assert!(check_props(&p).unwrap_err().contains("text_size"));
        p.text_size = None;
        p.decimals = Some(MAX_DECIMALS);
        assert!(check_props(&p).is_ok());
    }

    #[test]
    fn validate_accepts_sparse_projects_and_refuses_newer_versions() {
        let sparse = json!({
            "format_version": 2,
            "widgets": [{ "kind": {"t": "Button"} },
                        { "kind": {"t": "Slider"}, "pos": {"x": 300.0, "y": 300.0} }],
            "canvas_size": { "x": 700.0, "y": 600.0 },
            "panel_top_enabled": false, "panel_bottom_enabled": false,
            "panel_left_enabled": false, "panel_right_enabled": false,
        });
        let r = validate(&sparse.to_string());
        assert_eq!(r["valid"], true, "{r}");
        assert_eq!(r["widgets"], 2);
        assert!(r["warnings"].as_array().unwrap().is_empty());

        let mut v1 = sparse.clone();
        v1.as_object_mut().unwrap().remove("format_version");
        assert_eq!(validate(&v1.to_string())["valid"], true);

        let mut newer = sparse;
        newer["format_version"] = json!(9);
        let r = validate(&newer.to_string());
        assert_eq!(r["valid"], false);
        assert!(problems(&r)[0].contains('9') && problems(&r)[0].contains('2'));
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
        let before = ws.get_project("p", false).unwrap();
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
        assert_eq!(ws.get_project("p", false).unwrap(), before);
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
        assert!(ws.delete_widgets("p", &[0u64; 0]).is_err());
        assert_eq!(ws.list_projects().unwrap()["projects"][0]["widgets"], 3);

        assert_eq!(ws.delete_widgets("p", &[1, 3]).unwrap()["removed"], 2);
        assert_eq!(ws.list_projects().unwrap()["projects"][0]["widgets"], 1);
    }

    #[test]
    fn layout_kinds_are_listed_with_their_defaults_and_accepted_by_name() {
        let kinds = Workspace::list_kinds().unwrap();
        let kinds = kinds["kinds"].as_array().unwrap();
        for name in [
            "Horizontal",
            "Vertical",
            "HorizontalWrapped",
            "RightToLeft",
            "Grid",
        ] {
            let kind = kinds
                .iter()
                .find(|k| k["kind"] == name)
                .unwrap_or_else(|| panic!("{name}"));
            assert_eq!(kind["category"], "Layout", "{name}");
            assert!(kind["default_size"][0].as_f64().unwrap() > 0.0, "{name}");
            assert!(
                kind["description"]
                    .as_str()
                    .unwrap()
                    .contains("Invisible layout"),
                "{name}"
            );
        }
        let grid = kinds.iter().find(|k| k["kind"] == "Grid").unwrap();
        assert_eq!(grid["default_props"]["columns"], 2);
        assert_eq!(grid["default_props"]["striped"], true);
        // The four visible containers default to a flow; nothing else sets the prop.
        for k in kinds {
            let flow = k["default_props"]["flow"].as_bool().unwrap();
            let expected = ["Group", "CollapsingHeader", "Window", "ScrollBox"]
                .contains(&k["kind"].as_str().unwrap());
            assert_eq!(flow, expected, "{}", k["kind"]);
        }
        let f = Workspace::describe_format().unwrap();
        let layout = f["categories"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == "Layout")
            .unwrap();
        assert_eq!(
            layout["kinds"],
            json!([
                "Horizontal",
                "Vertical",
                "HorizontalWrapped",
                "RightToLeft",
                "Grid"
            ])
        );
        let mut ws = ws_with("p");
        for (name, kind) in [
            ("horizontal wrapped", "HorizontalWrapped"),
            ("Right To Left", "RightToLeft"),
            ("grid", "Grid"),
            ("vertical", "Vertical"),
        ] {
            assert_eq!(
                ws.add_widget("p", name, 0.0, 0.0, None).unwrap()["kind"]["t"],
                kind
            );
        }
    }

    #[test]
    fn flow_striped_and_the_column_limit_are_props_like_the_others() {
        let mut ws = ws_with("p");
        ws.add_widget("p", "Grid", 0.0, 0.0, None).unwrap();
        ws.add_widget("p", "Group", 0.0, 0.0, None).unwrap();
        let set = |ws: &mut Workspace, id: u64, patch: Value| {
            let changes = WidgetChanges {
                props: props(patch),
                ..Default::default()
            };
            ws.update_widget("p", id, &changes)
        };
        let grid = set(&mut ws, 1, json!({"columns": 32, "striped": false})).unwrap();
        assert_eq!(grid["props"]["columns"], 32);
        assert_eq!(grid["props"]["striped"], false);
        let group = set(&mut ws, 2, json!({"flow": false})).unwrap();
        assert_eq!(group["props"]["flow"], false);
        assert!(
            set(&mut ws, 1, json!({"columns": 33}))
                .unwrap_err()
                .contains("between 1 and 32")
        );
        assert!(set(&mut ws, 1, json!({"columns": 0})).is_err());
        assert!(
            set(&mut ws, 1, json!({"flow": "yes"}))
                .unwrap_err()
                .contains("invalid property")
        );
        // A partial file without the new props opens with the kind defaults.
        let report = Workspace::validate_project(
            r#"{"widgets":[{"kind":{"t":"Group"}},{"kind":{"t":"Grid"},"pos":{"x":300,"y":300}}],
                "canvas_size":{"x":700,"y":600},"panel_top_enabled":false,
                "panel_bottom_enabled":false,"panel_left_enabled":false,
                "panel_right_enabled":false}"#,
        )
        .unwrap();
        assert_eq!(report["valid"], true, "{report}");
        assert!(
            report["warnings"].as_array().unwrap().is_empty(),
            "{report}"
        );
    }

    #[test]
    fn layout_tools_refuse_the_children_of_a_flow_container() {
        let mut ws = ws_with("p");
        let row = ws.add_widget("p", "Horizontal", 0.0, 0.0, None).unwrap()["id"]
            .as_u64()
            .unwrap();
        let ids: Vec<u64> = (0..3_i16)
            .map(|i| {
                ws.add_widget(
                    "p",
                    "Button",
                    10.0 * f32::from(i),
                    30.0 * f32::from(i),
                    None,
                )
                .unwrap()["id"]
                    .as_u64()
                    .unwrap()
            })
            .collect();
        let loose = ws.add_widget("p", "Button", 200.0, 200.0, None).unwrap()["id"]
            .as_u64()
            .unwrap();
        for id in &ids {
            ws.entry_mut("p")
                .unwrap()
                .editor
                .set_parent(WidgetId::new(*id), Some(WidgetId::new(row)), None)
                .unwrap();
        }
        let before = ws.get_project("p", false).unwrap();
        let undo_before = ws.entry("p").unwrap().editor.can_undo();

        let err = ws.align_widgets("p", &ids[..2], "left").unwrap_err();
        assert!(err.starts_with("cannot align_widgets: widget "), "{err}");
        assert!(err.contains(&format!("child of Horizontal {row}")), "{err}");
        assert!(err.contains("flow"), "{err}");
        assert!(err.ends_with("nothing was changed"), "{err}");
        let err = ws.distribute_widgets("p", &ids, "vertical").unwrap_err();
        assert!(err.contains("cannot distribute_widgets"), "{err}");
        assert!(err.contains("(2 more in the selection)"), "{err}");
        let err = ws
            .match_widget_size("p", &[loose, ids[0]], "width")
            .unwrap_err();
        assert!(
            err.contains(&format!("widget {} is a child of Horizontal", ids[0])),
            "{err}"
        );
        assert_eq!(ws.get_project("p", false).unwrap(), before);
        assert_eq!(ws.entry("p").unwrap().editor.can_undo(), undo_before);

        // The row itself, and widgets that are not in a flow, are laid out as before.
        ws.align_widgets("p", &[row, loose], "left").unwrap();
        // Switching a Group to absolute placement frees its children.
        let group = ws.add_widget("p", "Group", 300.0, 0.0, None).unwrap()["id"]
            .as_u64()
            .unwrap();
        let kid = ws.add_widget("p", "Button", 310.0, 10.0, None).unwrap()["id"]
            .as_u64()
            .unwrap();
        let kid2 = ws.add_widget("p", "Button", 330.0, 40.0, None).unwrap()["id"]
            .as_u64()
            .unwrap();
        for id in [kid, kid2] {
            ws.entry_mut("p")
                .unwrap()
                .editor
                .set_parent(WidgetId::new(id), Some(WidgetId::new(group)), None)
                .unwrap();
        }
        assert!(ws.align_widgets("p", &[kid, kid2], "left").is_err());
        let changes = WidgetChanges {
            props: props(json!({"flow": false})),
            ..Default::default()
        };
        ws.update_widget("p", group, &changes).unwrap();
        ws.align_widgets("p", &[kid, kid2], "left").unwrap();
    }

    #[test]
    fn validate_warns_that_a_layout_kind_has_no_tooltip() {
        let mut ws = ws_with("p");
        ws.add_widget("p", "Horizontal", 0.0, 0.0, None).unwrap();
        ws.add_widget("p", "Button", 400.0, 400.0, None).unwrap();
        let changes = |text: &str| WidgetChanges {
            props: props(json!({ "tooltip": text })),
            ..Default::default()
        };
        ws.update_widget("p", 1, &changes("tip")).unwrap();
        ws.update_widget("p", 2, &changes("tip")).unwrap();
        let report = Workspace::validate_project(&ws.get_project("p", false).unwrap()).unwrap();
        assert_eq!(report["valid"], true, "{report}");
        let warnings = report["warnings"].as_array().unwrap();
        assert_eq!(warnings.len(), 1, "{report}");
        let warning = warnings[0].as_str().unwrap();
        assert!(
            warning.contains("widgets[0]") && warning.contains("no tooltip of its own"),
            "{warning}"
        );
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

    /// Adds a button at (x, y) with the given width and height; returns its id.
    fn button(ws: &mut Workspace, x: f32, y: f32, w: f32, h: f32) -> u64 {
        let id = ws.add_widget("p", "Button", x, y, None).unwrap()["id"]
            .as_u64()
            .unwrap();
        let changes = WidgetChanges {
            width: Some(w),
            height: Some(h),
            ..Default::default()
        };
        ws.update_widget("p", id, &changes).unwrap();
        id
    }

    fn rect(ws: &Workspace, id: u64) -> [f32; 4] {
        let w = ws
            .entry("p")
            .unwrap()
            .editor
            .project()
            .widget(WidgetId::new(id))
            .unwrap()
            .clone();
        [w.pos.x, w.pos.y, w.size.x, w.size.y]
    }

    #[test]
    fn align_moves_widgets_and_is_one_undo_step() {
        let mut ws = ws_with("p");
        let a = button(&mut ws, 10.0, 0.0, 100.0, 20.0);
        let b = button(&mut ws, 50.0, 40.0, 60.0, 20.0);
        let c = button(&mut ws, 30.0, 80.0, 80.0, 40.0);

        let out = ws.align_widgets("p", &[a, b, c], "Left").unwrap();
        assert_eq!(out["widgets"].as_array().unwrap().len(), 3);
        assert_eq!(out["widgets"][1]["pos"]["x"], 10.0);
        assert_eq!(
            [rect(&ws, a)[0], rect(&ws, b)[0], rect(&ws, c)[0]],
            [10.0; 3]
        );

        ws.align_widgets("p", &[a, b, c], "right").unwrap();
        // The rightmost edge is a's (10 + 100).
        assert_eq!([rect(&ws, b)[0], rect(&ws, c)[0]], [50.0, 30.0]);
        ws.align_widgets("p", &[a, b], "center_vertical").unwrap();
        ws.align_widgets("p", &[a, b], "top").unwrap();
        assert_eq!(rect(&ws, a)[1], rect(&ws, b)[1]);
        ws.align_widgets("p", &[a, c], "bottom").unwrap();
        assert_eq!(
            rect(&ws, a)[1] + rect(&ws, a)[3],
            rect(&ws, c)[1] + rect(&ws, c)[3]
        );
        ws.align_widgets("p", &[a, b], "center_horizontal").unwrap();
        let center = |id| rect(&ws, id)[0] + rect(&ws, id)[2] / 2.0;
        assert_eq!(center(a), center(b));

        // One undo step per call.
        let before = ws.get_project("p", false).unwrap();
        ws.align_widgets("p", &[a, c], "left").unwrap();
        assert!(ws.entry_mut("p").unwrap().editor.undo());
        assert_eq!(ws.get_project("p", false).unwrap(), before);
    }

    #[test]
    fn layout_tools_reject_bad_input_without_changing_anything() {
        let mut ws = ws_with("p");
        let a = button(&mut ws, 10.0, 0.0, 100.0, 20.0);
        let b = button(&mut ws, 50.0, 40.0, 60.0, 20.0);
        let before = ws.get_project("p", false).unwrap();

        let err = ws.align_widgets("p", &[a], "left").unwrap_err();
        assert!(err.contains("at least 2"));
        // Repeating an id does not make two widgets.
        assert!(ws.align_widgets("p", &[a, a], "left").is_err());
        assert!(ws.distribute_widgets("p", &[a, b], "horizontal").is_err());
        assert!(
            ws.distribute_widgets("p", &[a, b, b], "horizontal")
                .is_err()
        );
        assert!(ws.match_widget_size("p", &[b], "width").is_err());
        assert!(ws.align_widgets("p", &[0u64; 0], "left").is_err());
        let err = ws.align_widgets("p", &[a, b, 99], "left").unwrap_err();
        assert!(err.contains("99") && err.contains("nothing was changed"));
        assert!(ws.match_widget_size("p", &[a, 98], "width").is_err());
        assert!(
            ws.align_widgets("p", &[a, b], "middle")
                .unwrap_err()
                .contains("valid values")
        );
        assert!(
            ws.distribute_widgets("p", &[a, b, b + 1], "diagonal")
                .is_err()
        );
        assert!(ws.match_widget_size("p", &[a, b], "depth").is_err());
        assert!(ws.align_widgets("nope", &[a, b], "left").is_err());

        assert_eq!(ws.get_project("p", false).unwrap(), before);
        // Only the failed calls ran: undo goes back to the updates, not past a layout step.
        let list = ws.list_projects().unwrap();
        assert_eq!(list["projects"][0]["can_redo"], false);
    }

    #[test]
    fn distribute_spaces_widgets_evenly() {
        let mut ws = ws_with("p");
        let a = button(&mut ws, 0.0, 0.0, 10.0, 10.0);
        let b = button(&mut ws, 20.0, 5.0, 10.0, 10.0);
        let c = button(&mut ws, 100.0, 50.0, 10.0, 10.0);
        // Ids in any order: widgets are sorted by position.
        let out = ws
            .distribute_widgets("p", &[c, a, b], "Horizontal")
            .unwrap();
        assert_eq!(out["widgets"].as_array().unwrap().len(), 3);
        assert_eq!(rect(&ws, a)[0], 0.0);
        assert_eq!(rect(&ws, b)[0], 50.0);
        assert_eq!(rect(&ws, c)[0], 100.0);
        assert_eq!(rect(&ws, b)[1], 5.0);

        ws.distribute_widgets("p", &[a, b, c], "vertical").unwrap();
        assert_eq!(rect(&ws, a)[1], 0.0);
        assert_eq!(rect(&ws, b)[1], 25.0);
        assert_eq!(rect(&ws, c)[1], 50.0);
    }

    #[test]
    fn match_size_copies_from_the_first_id() {
        let mut ws = ws_with("p");
        let a = button(&mut ws, 0.0, 0.0, 70.0, 30.0);
        let b = button(&mut ws, 0.0, 0.0, 10.0, 10.0);
        let c = button(&mut ws, 0.0, 0.0, 20.0, 20.0);
        ws.match_widget_size("p", &[b, a, c], "width").unwrap();
        assert_eq!(
            [rect(&ws, a)[2], rect(&ws, b)[2], rect(&ws, c)[2]],
            [10.0, 10.0, 10.0]
        );
        assert_eq!(
            [rect(&ws, a)[3], rect(&ws, b)[3], rect(&ws, c)[3]],
            [30.0, 10.0, 20.0]
        );
        ws.match_widget_size("p", &[a, b, c], "Height").unwrap();
        assert_eq!([rect(&ws, b)[3], rect(&ws, c)[3]], [30.0, 30.0]);
    }

    #[test]
    fn generate_code_supports_the_three_formats() {
        let mut ws = ws_with("p");
        ws.add_widget("p", "Button", 10.0, 10.0, None).unwrap();
        let before = ws.get_project("p", false).unwrap();
        let project = ws.entry("p").unwrap().editor.project().clone();

        let single = ws.generate_code("p", None, None).unwrap();
        assert_eq!(
            single,
            generate(
                &project,
                &CodegenOptions {
                    format: CodeGenFormat::SingleFile,
                    comments: true
                }
            )
        );
        assert!(single.contains("fn main"));
        assert_eq!(
            ws.generate_code("p", Some("single_file"), Some(true))
                .unwrap(),
            single
        );

        let separate = ws.generate_code("p", Some("Separate Files"), None).unwrap();
        assert_eq!(
            separate,
            generate(
                &project,
                &CodegenOptions {
                    format: CodeGenFormat::SeparateFiles,
                    comments: true
                }
            )
        );
        assert!(separate.contains("Cargo.toml"));
        let ui = ws.generate_code("p", Some("ui_only"), None).unwrap();
        assert_eq!(
            ui,
            generate(
                &project,
                &CodegenOptions {
                    format: CodeGenFormat::UiOnly,
                    comments: true
                }
            )
        );
        assert!(!ui.contains("fn main"));
        assert!(single != separate && single != ui && separate != ui);

        let plain = ws
            .generate_code("p", Some("single_file"), Some(false))
            .unwrap();
        assert!(plain.len() < single.len());

        assert!(
            ws.generate_code("p", Some("html"), None)
                .unwrap_err()
                .contains("valid values")
        );
        assert!(ws.generate_code("nope", None, None).is_err());
        assert_eq!(ws.get_project("p", false).unwrap(), before);
    }

    #[test]
    fn generate_code_carries_state_tooltips_disabled_and_hints() {
        let mut ws = ws_with("p");
        let tab_bar = ws.add_widget("p", "TabBar", 0.0, 0.0, None).unwrap()["id"]
            .as_u64()
            .unwrap();
        let window = ws.add_widget("p", "Window", 0.0, 0.0, None).unwrap()["id"]
            .as_u64()
            .unwrap();
        let checkbox = ws.add_widget("p", "Checkbox", 0.0, 0.0, None).unwrap()["id"]
            .as_u64()
            .unwrap();
        let text_edit = ws.add_widget("p", "TextEdit", 0.0, 0.0, None).unwrap()["id"]
            .as_u64()
            .unwrap();
        let set = |ws: &mut Workspace, id: u64, patch: Value| {
            let changes = WidgetChanges {
                props: props(patch),
                ..Default::default()
            };
            ws.update_widget("p", id, &changes).unwrap();
        };
        set(
            &mut ws,
            checkbox,
            json!({"tooltip": "Tick me", "enabled": false}),
        );
        set(
            &mut ws,
            text_edit,
            json!({"text": "start", "hint": "Search"}),
        );

        let single = ws.generate_code("p", None, Some(false)).unwrap();
        assert!(
            single.contains(&format!("    tab_{tab_bar}: usize,\n")),
            "{single}"
        );
        assert!(
            single.contains(&format!("            window_{window}_open: true,\n")),
            "{single}"
        );
        assert!(
            single.contains(&format!(
                "ui.add_enabled(false, egui::Checkbox::new(&mut state.checked_{checkbox}, \"Checkbox\")).on_hover_text(\"Tick me\");"
            )),
            "{single}"
        );
        assert!(
            single.contains(&format!(
                "            text_{text_edit}: \"start\".to_owned(),\n"
            )),
            "{single}"
        );
        assert!(single.contains(".hint_text(\"Search\")"), "{single}");

        // The UI-only output carries its state, with a Default impl and no imports.
        let ui = ws.generate_code("p", Some("ui_only"), Some(false)).unwrap();
        assert!(ui.contains("impl Default for GeneratedState {"), "{ui}");
        assert!(ui.contains(&format!("    tab_{tab_bar}: usize,\n")), "{ui}");
        assert!(!ui.lines().any(|l| l.starts_with("use ")), "{ui}");
    }

    #[test]
    fn undo_and_redo_work_per_project() {
        let mut ws = ws_with("a");
        ws.new_project("b").unwrap();
        assert!(ws.undo("a").unwrap_err().contains("nothing to undo"));
        assert!(ws.redo("a").unwrap_err().contains("nothing to redo"));
        ws.add_widget("a", "Label", 0.0, 0.0, None).unwrap();
        ws.add_widget("a", "Label", 0.0, 0.0, None).unwrap();
        ws.add_widget("b", "Label", 0.0, 0.0, None).unwrap();

        let s = ws.undo("a").unwrap();
        assert_eq!(s["widgets"], 1);
        assert_eq!(s["can_undo"], true);
        assert_eq!(s["can_redo"], true);
        // b is unaffected.
        assert_eq!(ws.list_projects().unwrap()["projects"][1]["widgets"], 1);
        let s = ws.redo("a").unwrap();
        assert_eq!(s["widgets"], 2);
        assert_eq!(s["can_redo"], false);
        ws.undo("a").unwrap();
        ws.undo("a").unwrap();
        assert_eq!(ws.list_projects().unwrap()["projects"][0]["widgets"], 0);
        assert!(ws.undo("a").is_err());
        assert!(ws.undo("missing").unwrap_err().contains("no project named"));

        // A new edit clears the redo stack.
        ws.add_widget("a", "Button", 0.0, 0.0, None).unwrap();
        assert!(ws.redo("a").is_err());
    }

    #[test]
    fn describe_format_says_which_kinds_use_each_new_prop() {
        let f = Workspace::describe_format().unwrap();
        let props = &f["project_schema"]["$defs"]["WidgetProps"]["properties"];
        let text_kinds = [
            "label",
            "heading",
            "checkbox",
            "link",
            "collapsing header",
            "group",
        ];
        for (prop, kinds) in [
            ("hint", vec!["text edit", "text area", "password"]),
            ("prefix", vec!["drag value", "slider"]),
            ("suffix", vec!["drag value", "slider"]),
            ("decimals", vec!["drag value", "slider"]),
            ("step", vec!["slider"]),
            ("speed", vec!["drag value"]),
            ("logarithmic", vec!["slider"]),
            ("disabled_tooltip", vec!["disabled"]),
            ("text_color", text_kinds.to_vec()),
            ("weak", vec!["same kinds as text_color"]),
            ("strong", vec!["same kinds as text_color"]),
            ("italics", vec!["same kinds as text_color"]),
            ("text_size", vec!["same kinds as text_color"]),
            (
                "flow",
                vec![
                    "group",
                    "collapsing header",
                    "window",
                    "scroll box",
                    "layout kind",
                ],
            ),
            ("striped", vec!["grid"]),
            ("fill_width", vec!["any widget"]),
            ("fill_height", vec!["any widget"]),
            ("lock_size", vec!["any widget"]),
            ("lock_position", vec!["any widget"]),
            ("keep_aspect", vec!["any widget"]),
            ("columns", vec!["columns widget", "grid"]),
        ] {
            let description = props[prop]["description"].as_str().unwrap_or_default();
            for kind in kinds {
                assert!(description.contains(kind), "{prop} does not say {kind}");
            }
        }
    }

    #[test]
    fn describe_format_matches_what_serde_produces() {
        let f = Workspace::describe_format().unwrap();
        assert_eq!(
            f["kinds"].as_array().unwrap().len(),
            WidgetKind::all().len()
        );
        assert_eq!(f["kinds"], Workspace::list_kinds().unwrap()["kinds"]);
        let button = f["kinds"]
            .as_array()
            .unwrap()
            .iter()
            .find(|k| k["kind"] == "Button")
            .unwrap();
        assert!(
            button["description"]
                .as_str()
                .unwrap()
                .starts_with("Clickable button.")
        );
        let cats: Vec<&str> = f["categories"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            cats,
            [
                "Basic",
                "Input",
                "Display",
                "Containers",
                "Layout",
                "Advanced"
            ]
        );
        let categorized: usize = f["categories"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["kinds"].as_array().unwrap().len())
            .sum();
        assert_eq!(categorized, WidgetKind::all().len());
        assert_eq!(f["dock_areas"].as_array().unwrap().len(), 6);

        // The hand-written schema lists exactly the fields serde writes.
        let schema = &f["project_schema"];
        let example = &f["example_project"];
        let keys = |v: &Value| {
            let mut k: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
            k.sort();
            k
        };
        let sorted = |mut k: Vec<String>| {
            k.sort();
            k
        };
        assert_eq!(keys(example), sorted(schema_keys(schema)));
        // The example widget has a Typed name; `name_auto` is only written by get_project.
        let mut example_widget_keys = keys(&example["widgets"][0]);
        example_widget_keys.push("name_auto".to_owned());
        assert_eq!(
            sorted(example_widget_keys),
            sorted(schema_keys(&schema["$defs"]["Widget"]))
        );
        assert_eq!(example["widgets"][0]["name"], "ok_button");
        assert!(f["names"].as_str().unwrap().contains("name_auto"));
        assert_eq!(
            keys(&example["widgets"][0]["props"]),
            sorted(schema_keys(&schema["$defs"]["WidgetProps"]))
        );
        // Only `kind` is required in a widget; every prop is optional.
        let required = |node: &Value| -> Vec<String> {
            let mut r: Vec<String> = node["required"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_owned())
                .collect();
            r.sort();
            r
        };
        assert_eq!(required(&schema["$defs"]["Widget"]), ["kind"]);
        assert!(required(&schema["$defs"]["WidgetProps"]).is_empty());
        // Every project field but format_version is required.
        let mut project_required = sorted(schema_keys(schema));
        project_required.retain(|k| k != "format_version");
        assert_eq!(required(schema), project_required);
        assert_eq!(example["format_version"], 2);
        assert_eq!(
            schema["$defs"]["Widget"]["properties"]["area"]["enum"][0],
            "Free"
        );
        // Every kind name in the schema deserializes, and serializes the same way.
        let names = schema["$defs"]["WidgetKind"]["properties"]["t"]["enum"]
            .as_array()
            .unwrap();
        assert_eq!(names.len(), WidgetKind::all().len());
        for (name, kind) in names.iter().zip(WidgetKind::all()) {
            assert_eq!(to_value(kind).unwrap(), json!({"t": name}));
        }
        // The example is a valid project.
        let report = Workspace::validate_project(&example.to_string()).unwrap();
        assert_eq!(report["valid"], true, "{report}");
        assert_eq!(report["widgets"], 1);
    }

    fn validate(text: &str) -> Value {
        Workspace::validate_project(text).unwrap()
    }

    fn problems(report: &Value) -> Vec<String> {
        report["problems"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p.as_str().unwrap().to_owned())
            .collect()
    }

    fn sample_json() -> Value {
        let mut ws = ws_with("p");
        ws.add_widget("p", "Button", 1.0, 2.0, None).unwrap();
        ws.add_widget("p", "Slider", 300.0, 300.0, None).unwrap();
        serde_json::from_str(&ws.get_project("p", false).unwrap()).unwrap()
    }

    #[test]
    fn validate_accepts_a_good_project() {
        let r = validate(&sample_json().to_string());
        assert_eq!(r["valid"], true);
        assert_eq!(r["widgets"], 2);
        assert!(problems(&r).is_empty());
        assert!(r["warnings"].as_array().unwrap().is_empty());
    }

    #[test]
    fn validate_reports_parse_and_format_errors() {
        let r = validate("not json");
        assert_eq!(r["valid"], false);
        assert!(problems(&r)[0].starts_with("not valid JSON"));
        assert_eq!(r["widgets"], Value::Null);

        let r = validate("[1, 2]");
        assert_eq!(r["valid"], false);
        assert!(problems(&r)[0].contains("project format"));
        assert!(r["hint"].as_str().unwrap().contains("describe_format"));

        let mut p = sample_json();
        p.as_object_mut().unwrap().remove("canvas_size");
        let r = validate(&p.to_string());
        assert!(problems(&r)[0].contains("canvas_size"), "{r}");

        // The message names the malformed widget.
        let mut p = sample_json();
        p["widgets"][1].as_object_mut().unwrap().remove("kind");
        p["widgets"][0]["kind"] = json!({"t": "Dial"});
        let r = validate(&p.to_string());
        let msgs = problems(&r);
        assert_eq!(msgs.len(), 2, "{r}");
        assert!(msgs[0].starts_with("widgets[0]") && msgs[0].contains("Dial"));
        assert!(msgs[1].starts_with("widgets[1]") && msgs[1].contains("kind"));

        // A mistyped prop is named too.
        let mut p = sample_json();
        p["widgets"][1]["props"]["text"] = json!(7);
        let r = validate(&p.to_string());
        let msgs = problems(&r);
        assert_eq!(msgs.len(), 1, "{r}");
        assert!(msgs[0].starts_with("widgets[1]"), "{msgs:?}");

        // A newer format version is refused, naming both versions.
        let mut p = sample_json();
        p["format_version"] = json!(3);
        let r = validate(&p.to_string());
        assert_eq!(r["valid"], false);
        let msgs = problems(&r);
        assert!(msgs[0].contains('3') && msgs[0].contains('2'), "{msgs:?}");
    }

    #[test]
    fn validate_reports_structural_problems() {
        let mut p = sample_json();
        p["widgets"][1]["id"] = p["widgets"][0]["id"].clone();
        p["widgets"][0]["size"] = json!({"x": -5.0, "y": 10.0});
        p["widgets"][1]["size"] = json!({"x": 10.0, "y": 0.0});
        p["widgets"][1]["props"]["month"] = json!(13);
        p["canvas_size"] = json!({"x": 0.0, "y": 600.0});
        let r = validate(&p.to_string());
        assert_eq!(r["valid"], false);
        let msgs = problems(&r);
        assert!(msgs.iter().any(|m| m.contains("canvas_size")), "{msgs:?}");
        assert!(
            msgs.iter()
                .any(|m| m.starts_with("widgets[0]") && m.contains("size") && m.contains("-5"))
        );
        assert!(
            msgs.iter()
                .any(|m| m.starts_with("widgets[1]") && m.contains("already used by widgets[0]"))
        );
        assert!(
            msgs.iter()
                .any(|m| m.starts_with("widgets[1]") && m.contains("size"))
        );
        assert!(
            msgs.iter()
                .any(|m| m.starts_with("widgets[1]") && m.contains("month"))
        );
        assert_eq!(r["widgets"], 2);
    }

    #[test]
    fn check_project_catches_non_finite_numbers() {
        let mut ws = ws_with("p");
        ws.add_widget("p", "Slider", 0.0, 0.0, None).unwrap();
        let mut project = ws.entry("p").unwrap().editor.project().clone();
        project.widgets[0].pos.x = f32::NAN;
        project.widgets[0].size.y = f32::INFINITY;
        project.widgets[0].props.max = f32::NAN;
        project.canvas_size.x = f32::NAN;
        let report = check_project(&project);
        assert_eq!(report.problems.len(), 4, "{:?}", report.problems);
        assert!(
            report
                .problems
                .iter()
                .any(|m| m.contains("pos must be finite"))
        );
        assert!(
            report
                .problems
                .iter()
                .any(|m| m.contains("max must be a finite"))
        );
    }

    #[test]
    fn validate_warns_about_ignored_fields_and_odd_ranges() {
        let mut p = sample_json();
        p["colour"] = json!(1);
        p["widgets"][0]["tip"] = json!("x");
        p["widgets"][0]["props"]["colour"] = json!([1, 2, 3, 4]);
        p["widgets"][1]["props"]["value"] = json!(500.0);
        let r = validate(&p.to_string());
        assert_eq!(r["valid"], true, "{r}");
        let w: Vec<&str> = r["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(w.len(), 4, "{w:?}");
        assert!(
            w.iter()
                .any(|m| m.starts_with("project") && m.contains("colour"))
        );
        assert!(
            w.iter()
                .any(|m| m.starts_with("widgets[0]:") && m.contains("tip"))
        );
        assert!(
            w.iter()
                .any(|m| m.starts_with("widgets[0].props") && m.contains("colour"))
        );
        assert!(
            w.iter()
                .any(|m| m.starts_with("widgets[1]") && m.contains("outside"))
        );

        let mut p = sample_json();
        p["widgets"][1]["props"]["min"] = json!(200.0);
        let r = validate(&p.to_string());
        assert!(
            r["warnings"][0]
                .as_str()
                .unwrap()
                .contains("greater than max")
        );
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
        assert_eq!(
            ws.get_project("q", false).unwrap(),
            ws.get_project("p", false).unwrap()
        );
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

    #[test]
    fn validate_reports_parent_problems() {
        let mut p = sample_json();
        let widgets = p["widgets"].as_array_mut().unwrap();
        // 1 Button -> unknown 99; 2 Slider -> 1 (a Button, not a container).
        widgets[0]["parent"] = json!(99);
        widgets[1]["parent"] = json!(1);
        let r = validate(&p.to_string());
        assert_eq!(r["valid"], false, "{r}");
        let msgs = problems(&r);
        assert!(
            msgs.iter().any(|m| m.contains("parent 99 does not exist")),
            "{msgs:?}"
        );
        assert!(
            msgs.iter().any(|m| m.contains("not a container")),
            "{msgs:?}"
        );

        // A cycle, and a child in another dock area than its parent.
        let mut p = sample_json();
        let widgets = p["widgets"].as_array_mut().unwrap();
        widgets[0]["kind"] = json!({"t": "Group"});
        widgets[1]["kind"] = json!({"t": "Group"});
        widgets[0]["parent"] = json!(2);
        widgets[1]["parent"] = json!(1);
        let msgs = problems(&validate(&p.to_string()));
        assert!(
            msgs.iter().any(|m| m.contains("its own ancestor")),
            "{msgs:?}"
        );
        let widgets = p["widgets"].as_array_mut().unwrap();
        widgets[0].as_object_mut().unwrap().remove("parent");
        widgets[1]["area"] = json!("Top");
        let msgs = problems(&validate(&p.to_string()));
        assert!(
            msgs.iter().any(|m| m.contains("differs from the area")),
            "{msgs:?}"
        );
    }

    #[test]
    fn validate_reports_layout_warnings() {
        let mut p = sample_json();
        let widgets = p["widgets"].as_array_mut().unwrap();
        widgets[0]["kind"] = json!({"t": "Group"});
        widgets[0]["pos"] = json!({"x": 0.0, "y": 0.0});
        widgets[0]["size"] = json!({"x": 400.0, "y": 300.0});
        widgets[1]["pos"] = json!({"x": 20.0, "y": 20.0});
        let r = validate(&p.to_string());
        assert_eq!(r["valid"], true, "{r}");
        let w = r["warnings"].as_array().unwrap();
        assert!(
            w.iter().any(|m| m
                .as_str()
                .unwrap()
                .contains("lies inside container 1 (Group) but is not its child")),
            "{w:?}"
        );
    }

    #[test]
    fn grognon_fixtures_validate_with_inside_container_warnings() {
        let fixtures = [
            (
                "beam-panel",
                include_str!("../../tests/fixtures/grognon/beam-panel.json"),
            ),
            (
                "camera",
                include_str!("../../tests/fixtures/grognon/camera.json"),
            ),
            (
                "connection",
                include_str!("../../tests/fixtures/grognon/connection.json"),
            ),
            ("log", include_str!("../../tests/fixtures/grognon/log.json")),
            (
                "main-window",
                include_str!("../../tests/fixtures/grognon/main-window.json"),
            ),
            ("map", include_str!("../../tests/fixtures/grognon/map.json")),
            (
                "spectrum",
                include_str!("../../tests/fixtures/grognon/spectrum.json"),
            ),
            (
                "stage",
                include_str!("../../tests/fixtures/grognon/stage.json"),
            ),
            (
                "workspace-window",
                include_str!("../../tests/fixtures/grognon/workspace-window.json"),
            ),
        ];
        let mut inside = 0;
        for (name, text) in fixtures {
            let r = validate(text);
            assert_eq!(r["valid"], true, "{name}: {r}");
            let w = r["warnings"].as_array().unwrap();
            let example = w
                .iter()
                .filter_map(|m| m.as_str())
                .find(|m| m.contains("lies inside container"));
            inside += usize::from(example.is_some());
            println!("FIXTURE {name}: {} warnings; example: {example:?}", w.len());
        }
        assert!(inside > 0);
    }

    // --- Names -------------------------------------------------------------------------------

    /// The Typed name of widget `id`, as stored.
    fn typed(ws: &Workspace, id: u64) -> Option<String> {
        project_of(ws, "p")
            .widget(WidgetId::new(id))
            .and_then(|w| w.name.clone())
    }

    /// A group named `form` holding a label named `title` and an unnamed text edit (ids 1-3),
    /// plus a root button named `ok` (id 4).
    fn named_ws() -> Workspace {
        let mut ws = ws_with("p");
        ws.add_widgets(
            "p",
            None,
            None,
            &[
                spec(json!({"kind": "Group", "name": "form", "children": [
                    {"kind": "Label", "name": "title"},
                    {"kind": "TextEdit"}
                ]})),
                spec(json!({"kind": "Button", "name": "ok", "x": 300})),
            ],
        )
        .unwrap();
        ws
    }

    #[test]
    fn add_widgets_sets_typed_names_and_returns_every_name() {
        let mut ws = ws_with("p");
        let tree = ws
            .add_widgets(
                "p",
                None,
                None,
                &[spec(json!({"kind": "Group", "name": "form", "children": [
                    {"kind": "Label", "name": "title"},
                    {"kind": "TextEdit"},
                    {"kind": "Checkbox", "name": ""}
                ]}))],
            )
            .unwrap();
        let group = &tree["widgets"][0];
        assert_eq!(group["name"], "form");
        assert!(group.get("name_auto").is_none());
        let kids = group["children"].as_array().unwrap();
        assert_eq!(kids[0]["name"], "title");
        // The Auto names start from the Typed name of the container.
        assert_eq!(kids[1]["name"], "form_text_3");
        assert_eq!(kids[1]["name_auto"], true);
        // An empty name is an Auto name.
        assert_eq!(kids[2]["name"], "form_checked_4");
        assert_eq!(typed(&ws, 1).as_deref(), Some("form"));
        assert_eq!(typed(&ws, 3), None);
        assert_eq!(typed(&ws, 4), None);

        // add_widget takes a name too, and returns the widget with its Name.
        let w = ws
            .add_named_widget("p", "Button", 0.0, 0.0, None, Some("ok"))
            .unwrap();
        assert_eq!(w["name"], "ok");
        assert!(w.get("name_auto").is_none());
        let w = ws.add_widget("p", "Button", 0.0, 0.0, None).unwrap();
        assert_eq!(w["name"], "button_6");
        assert_eq!(w["name_auto"], true);
    }

    #[test]
    fn invalid_or_taken_names_add_nothing() {
        let mut ws = named_ws();
        let before = ws.get_project("p", false).unwrap();
        for (entry, expect) in [
            (
                json!({"kind": "Label", "name": "Title"}),
                "widgets[0]: invalid name",
            ),
            (json!({"kind": "Label", "name": "fn"}), "Rust keyword"),
            (
                json!({"kind": "Label", "name": "9a"}),
                "starts with a digit",
            ),
            (
                json!({"kind": "Label", "name": "title"}),
                "the name `title` is already used by widget 2",
            ),
            // Taken by an Auto name.
            (
                json!({"kind": "Label", "name": "form_text_3"}),
                "already used by widget 3",
            ),
            // Two entries of the same batch.
            (
                json!({"kind": "Group", "children": [
                    {"kind": "Label", "name": "same"}, {"kind": "Label", "name": "same"}
                ]}),
                "widgets[0].children[1]: the name `same` is already used",
            ),
        ] {
            let err = ws.add_widgets("p", None, None, &[spec(entry)]).unwrap_err();
            assert!(err.contains(expect), "{err} does not contain {expect}");
            assert!(err.ends_with("nothing was added"), "{err}");
            assert_eq!(ws.get_project("p", false).unwrap(), before);
        }
        let err = ws
            .add_named_widget("p", "Label", 0.0, 0.0, None, Some("ok"))
            .unwrap_err();
        assert!(err.contains("already used by widget 4"), "{err}");
        assert_eq!(ws.get_project("p", false).unwrap(), before);
    }

    #[test]
    fn update_widget_renames_and_goes_back_to_auto() {
        let mut ws = named_ws();
        let rename = |name: Option<&str>| WidgetChanges {
            name: Some(name.map(str::to_owned)),
            ..Default::default()
        };
        // Addressed by Name, renamed in one undo step; the Auto names below follow.
        let out = ws
            .update_widget("p", "form", &rename(Some("login")))
            .unwrap();
        assert_eq!(out["name"], "login");
        assert_eq!(typed(&ws, 1).as_deref(), Some("login"));
        assert_eq!(
            project_of(&ws, "p").name_of(WidgetId::new(3)).unwrap(),
            "login_text_3"
        );
        ws.undo("p").unwrap();
        assert_eq!(typed(&ws, 1).as_deref(), Some("form"));
        // null (None) and "" go back to an Auto name.
        let out = ws.update_widget("p", "ok", &rename(None)).unwrap();
        assert_eq!(out["name"], "button_4");
        assert_eq!(out["name_auto"], true);
        assert_eq!(typed(&ws, 4), None);
        ws.update_widget("p", 2, &rename(Some(""))).unwrap();
        assert_eq!(typed(&ws, 2), None);
        // Refused names change nothing, even with other changes in the same call.
        let before = ws.get_project("p", false).unwrap();
        for (name, expect) in [
            ("Bad", "invalid name"),
            ("form", "already used by widget 1"),
            ("form_text_3", "already used by widget 3"),
        ] {
            let changes = WidgetChanges {
                x: Some(50.0),
                ..rename(Some(name))
            };
            let err = ws.update_widget("p", "button_4", &changes).unwrap_err();
            assert!(err.contains(expect), "{err}");
            assert_eq!(ws.get_project("p", false).unwrap(), before);
        }
    }

    #[test]
    fn every_widget_argument_takes_a_name() {
        let mut ws = named_ws();
        // parent by Name, in add_widgets and update_widget.
        let added = ws
            .add_widgets(
                "p",
                Some("form".into()),
                None,
                &[spec(json!({"kind": "Button"}))],
            )
            .unwrap();
        let inner = ids_of(&added)[0];
        assert_eq!(
            project_of(&ws, "p")
                .parent_of(WidgetId::new(inner))
                .unwrap()
                .id
                .get(),
            1
        );
        let changes = WidgetChanges {
            parent: Some(Some("form".into())),
            index: Some(0),
            ..Default::default()
        };
        let moved = ws.update_widget("p", "ok", &changes).unwrap();
        assert_eq!(moved["parent"], 1);
        assert_eq!(
            project_of(&ws, "p").children(WidgetId::new(1))[0].id.get(),
            4
        );
        // An Auto name addresses a widget as well as a Typed one; a string of digits is an id.
        let changes = WidgetChanges {
            parent: Some(None),
            ..Default::default()
        };
        ws.update_widget("p", "form_text_3", &changes).unwrap();
        ws.update_widget("p", "4", &changes).unwrap();
        assert!(project_of(&ws, "p").parent_of(WidgetId::new(4)).is_none());
        // Lists of ids and Names, mixed.
        let out = ws
            .align_widgets("p", &[WidgetRef::from("ok"), 3.into()], "left")
            .unwrap();
        assert_eq!(out["widgets"][0]["name"], "ok");
        ws.match_widget_size("p", &["ok", "text_3"], "width")
            .unwrap();
        let dup = ws.duplicate_widgets("p", &["ok"]).unwrap();
        assert_eq!(dup["widgets"][0]["name"], "ok_2");
        ws.distribute_widgets("p", &["ok", "ok_2", "text_3"], "horizontal")
            .unwrap();
        assert_eq!(ws.delete_widgets("p", &["ok_2"]).unwrap()["removed"], 1);
        // The widget render_png crops to.
        assert_eq!(ws.widget_id("p", "title").unwrap(), WidgetId::new(2));

        // Unknown names: a clear error, and nothing changes.
        let before = ws.get_project("p", false).unwrap();
        let err = ws
            .delete_widgets("p", &["nope", "title", "gone"])
            .unwrap_err();
        assert!(
            err.contains("no widget named `nope`, `gone` in project 'p'")
                && err.ends_with("nothing was changed"),
            "{err}"
        );
        let err = ws
            .update_widget("p", "nope", &WidgetChanges::default())
            .unwrap_err();
        assert!(err.contains("no widget named `nope`"), "{err}");
        let parent = WidgetChanges {
            parent: Some(Some("nope".into())),
            ..Default::default()
        };
        let err = ws.update_widget("p", "title", &parent).unwrap_err();
        assert!(err.contains("no widget named `nope`"), "{err}");
        let err = ws
            .add_widgets(
                "p",
                Some("nope".into()),
                None,
                &[spec(json!({"kind": "Label"}))],
            )
            .unwrap_err();
        assert!(err.contains("no widget named `nope`"), "{err}");
        assert!(ws.widget_id("p", "nope").is_err());
        assert_eq!(ws.get_project("p", false).unwrap(), before);
    }

    #[test]
    fn a_name_two_widgets_share_is_ambiguous() {
        // Only a hand-edited project can hold the same Typed name twice.
        let mut p = Project::default();
        for id in [1, 2] {
            let id = WidgetId::new(id);
            p.widgets.push(Widget {
                id,
                kind: WidgetKind::Label,
                pos: pos2(0.0, 0.0),
                size: WidgetKind::Label.default_size(),
                z: id.as_z(),
                area: DockArea::Free,
                props: WidgetKind::Label.default_props(),
                parent: None,
                name: Some("twin".to_owned()),
            });
        }
        let err = resolve_refs(&p, "p", &["twin".into()]).unwrap_err();
        assert!(err.contains("shared by widgets 1, 2; use an id"), "{err}");
        assert_eq!(
            resolve_refs(&p, "p", &[2.into(), " 1 ".into()]).unwrap(),
            [WidgetId::new(2), WidgetId::new(1)]
        );
    }

    #[test]
    fn get_project_marks_auto_names_and_round_trips_through_import() {
        let ws = named_ws();
        for compact in [false, true] {
            let text = ws.get_project("p", compact).unwrap();
            let value: Value = serde_json::from_str(&text).unwrap();
            let widgets = value["widgets"].as_array().unwrap();
            let names: Vec<(&str, bool)> = widgets
                .iter()
                .map(|w| (w["name"].as_str().unwrap(), w.get("name_auto").is_some()))
                .collect();
            assert_eq!(
                names,
                [
                    ("form", false),
                    ("title", false),
                    ("form_text_3", true),
                    ("ok", false)
                ],
                "compact {compact}"
            );
            // Import keeps the Auto name Auto: renaming the group still renames its child.
            let mut other = Workspace::new();
            other.import_project("p", &text).unwrap();
            assert_eq!(project_of(&other, "p"), project_of(&ws, "p"));
            assert_eq!(typed(&other, 3), None);
            other
                .update_widget(
                    "p",
                    1,
                    &WidgetChanges {
                        name: Some(Some("login".to_owned())),
                        ..Default::default()
                    },
                )
                .unwrap();
            assert_eq!(
                project_of(&other, "p").name_of(WidgetId::new(3)).unwrap(),
                "login_text_3"
            );
            assert!(
                other
                    .get_project("p", compact)
                    .unwrap()
                    .contains("login_text_3")
            );
            // validate_project agrees: no warning about name_auto.
            let report = validate(&text);
            assert_eq!(report["valid"], true, "{report}");
            assert!(
                report["warnings"].as_array().unwrap().is_empty(),
                "{report}"
            );
        }
    }

    /// Project JSON with the given Typed names on three labels (null for none).
    fn named_labels(names: [Option<&str>; 3]) -> String {
        let widgets: Vec<Value> = names
            .iter()
            .map(|n| json!({"kind": {"t": "Label"}, "name": n}))
            .collect();
        json!({
            "format_version": 2, "widgets": widgets, "canvas_size": {"x": 400, "y": 300},
            "panel_top_enabled": false, "panel_bottom_enabled": false,
            "panel_left_enabled": false, "panel_right_enabled": false
        })
        .to_string()
    }

    #[test]
    fn import_refuses_invalid_and_duplicate_typed_names() {
        let mut ws = Workspace::new();
        let err = ws
            .import_project("a", &named_labels([Some("x"), Some("Bad Name"), None]))
            .unwrap_err();
        assert!(
            err.contains("cannot import 'a': widgets[1] (id 2, Label): invalid name"),
            "{err}"
        );
        let err = ws
            .import_project("a", &named_labels([Some("x"), None, Some("x")]))
            .unwrap_err();
        assert!(
            err.contains(
                "widgets[2] (id 3, Label): the name `x` is already used by widgets[0] (id 1, Label)"
            ),
            "{err}"
        );
        assert!(
            ws.list_projects().unwrap()["projects"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        // An Auto name that a Typed name takes is suffixed, not refused.
        ws.import_project("b", &named_labels([Some("label_2"), None, None]))
            .unwrap();
        assert_eq!(
            project_of(&ws, "b").names(),
            ["label_2", "label_2_2", "label_3"]
        );
    }

    #[test]
    fn validate_reports_invalid_and_duplicate_typed_names() {
        let report = validate(&named_labels([Some("dup"), Some("type"), Some("dup")]));
        assert_eq!(report["valid"], false);
        let problems = problems(&report);
        assert!(
            problems
                .iter()
                .any(|p| p == "widgets[1] (id 2, Label): invalid name: `type` is a Rust keyword"),
            "{problems:?}"
        );
        assert!(
            problems.iter().any(|p| p.starts_with(
                "widgets[2] (id 3, Label): the name `dup` is already used by widgets[0] (id 1, Label)"
            )),
            "{problems:?}"
        );
        assert_eq!(problems.len(), 2, "{problems:?}");
        // A name marked name_auto is ignored, however it looks.
        let mut value: Value =
            serde_json::from_str(&named_labels([Some("Bad"), None, None])).unwrap();
        value["widgets"][0]["name_auto"] = json!(true);
        assert_eq!(validate(&value.to_string())["valid"], true);
    }
}
