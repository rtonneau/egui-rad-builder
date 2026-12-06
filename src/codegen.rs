//! GUI-free code generation: turns a [`crate::project::Project`] into Rust source text.
//!
//! No egui context is required; everything is a pure function of the project
//! and [`CodegenOptions`](crate::codegen::CodegenOptions).
//!
//! The code of one widget is built in three layers that know nothing about each other:
//!
//! * the body (`Generator::body`): the kind-specific egui calls, as a widget value or as
//!   statements, without any position or enabled state;
//! * the decorations (`decorate_widget`, `decorate_block`): `enabled` and `tooltip`, wrapped
//!   around a body;
//! * the placement (`Generator::place`): where the result goes inside its container, given an
//!   expression for the container's content origin.
//!
//! A container (Group, CollapsingHeader, Window, ScrollBox) with children emits them inside its
//! body, each placed absolutely from `origin`, a `let` at the top of the body that holds the
//! container's content origin (`ui.min_rect().min`). A dock panel reads its origin the same way,
//! once, before its first widget: read in the `push_id` of each widget, `ui.min_rect().min` would
//! be wherever the cursor of the panel has got to, and the second widget would lie below the
//! first. A child keeps its canvas coordinates in the project; the generator subtracts the
//! design-time content origin of the container, its own position plus
//! [`crate::widget::Widget::content_inset`], so a child lands where the designer drew it. A
//! ScrollBox also allocates the extent of its children, so that it scrolls to reach them. A
//! container without children keeps its placeholder content. Siblings (and the widgets of a dock
//! area) are emitted in `z` order, equal `z` in list order: later code paints over earlier code.
//!
//! The scope of a placed child takes the layout of the `ui` it is emitted in, so children are
//! never emitted inside a horizontal layout: a scope in one is centred across, and an unsized
//! child (a label) would sit in the middle of its rect instead of at its top-left corner. The
//! `horizontal` layout of a Group arranges its title and the separator below it, and nothing
//! else; the children are emitted after it, in the frame.
//!
//! The content inset is what egui lays out with its default style and fonts. The one part that
//! depends on a prop, the header row of a CollapsingHeader that grows with the `text_size` of its
//! title, is a linear fit to egui 0.33.3 that is within a point of it from size 15 to 64 (checked
//! at 1, 1.5 and 2 pixels per point); other fonts or a different style move the body by more, and
//! the children of such a header are off by as much.
//!
//! A tooltip is attached to the response of the control the user points at. For a widget value
//! that is the response of `ui.add`, which `decorate_widget` knows. A block of statements
//! (ComboBox, TabBar, ...) is the one place that knows which of its calls is the control, so its
//! body attaches the tooltip itself; `decorate_block` only handles `enabled`. The response of a
//! plain scope around the block would be no use: egui registers it before its children, and its
//! hover search stops at the topmost interactive widget, so the scope is not hovered while the
//! pointer is on any control inside it.
//!
//! The tooltip of a container with children is attached like the tooltip of one without. It was
//! probed with egui 0.33.3 over a Label, a Button, a TextEdit, a Checkbox, a selectable Button and
//! a Slider as children: a Group and a ScrollBox show it over their whole rect, children included
//! (the frame registers its response after its content; the scroll area gets a hover-only
//! overlay), and so does a Window, whose response is the window area (title bar, frame and body).
//! A CollapsingHeader shows it over its header row only: the body is not part of the header's
//! response, and the children in the body can carry tooltips of their own. Columns holds no
//! children yet.
//!
//! A container places its children in one of two ways. Absolute placement is described above. A
//! flow (the Layout kinds Horizontal, Vertical, HorizontalWrapped, RightToLeft and Grid always, and
//! a Group, CollapsingHeader, Window or ScrollBox with its `flow` prop set) emits the children in
//! list order and leaves their place to egui: no `push_id`, no `scope_builder`, no `origin`. A
//! Layout kind is one egui call around its children (`ui.horizontal`, `ui.vertical`,
//! `ui.horizontal_wrapped`, `ui.with_layout(egui::Layout::right_to_left(..), ..)`,
//! `egui::Grid::new(..).num_columns(n).striped(..)` with an `ui.end_row()` after every `columns`
//! children and after the last, possibly short, row), so the output reads like hand-written egui.
//! A Layout kind has no tooltip of its own: it is not a control, and egui would show the tooltip of
//! its response only where no child is under the pointer. A Group in a flow wraps its content in
//! `ui.vertical` or, with `horizontal`, `ui.horizontal`, because its frame would otherwise take the
//! layout of the container it is in.
//!
//! A child in a flow emits a size only when it differs from the default size of its kind and the
//! kind has a size setting of its own: the minimum size of a Button, the desired width of a
//! TextEdit, Password, TextArea or Code, the desired size of a ProgressBar, the width of a
//! ComboBox, `fit_to_exact_size` of an Image, `ui.add_sized` for a Slider or AngleSelector, the
//! minimum size of a Group, the maximum size of a ScrollBox and the default size of a Window. A
//! Placeholder always emits its size, because the size is all it is. A Separator in a flow is
//! `ui.separator()`: egui draws it across the layout, so it is vertical in a row; its aspect ratio
//! decides only when it is placed absolutely.
//!
//! Fill (`fill_width`, `fill_height`) is read at run time, so a filled widget follows the window
//! where the designer stretches it to the Canvas. A parent with a filled child placed by x/y
//! reads `let available = ui.available_size();` once, at the top of its content (after `origin`;
//! for the Canvas, before the painter that marks its extent takes room), and the placed size of
//! the child on a filled axis is the room left from its offset, `(available.x - x).max(0.0)`. A
//! container that is itself a child in a flow gets no rect, and egui would give its content the
//! room left in the flow; there `available` is the stored content size of the container on an
//! axis it does not fill, where the designer ends the child too (`content_available_line`). A
//! parent without a filled child reads nothing, so the code of a project without Fill is what it
//! was. In the body the filled axis is `ui.available_width()` or `ui.available_height()`: the room
//! of the scope for a placed widget, the room left in the layout for a child in a flow. The
//! designer sizes the same widget with [`crate::widget::Widget::filled_size`], from the content
//! rect of its parent or `ui.available_size()` in a flow.
//!
//! The fields of the generated `GeneratedState` and their initial values come from one per-kind
//! table, `state_field`.

use crate::{
    app::CodeGenFormat,
    project::Project,
    widget::{DockArea, Widget, WidgetId, WidgetKind, WidgetProps, escape},
};
use egui::Vec2;
use std::collections::HashMap;

/// Options controlling generated output.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct CodegenOptions {
    /// Output shape (single file, separate files, UI function only).
    pub format: CodeGenFormat,
    /// Whether to add explanatory comments to the output.
    pub comments: bool,
}

/// Generates Rust source for `project` using `options`.
pub fn generate(project: &Project, options: &CodegenOptions) -> String {
    let mut names = HashMap::new();
    for (w, name) in project.widgets.iter().zip(project.names()) {
        names.entry(w.id).or_insert(name);
    }
    let generator = Generator {
        project,
        comments: options.comments,
        names,
    };
    match options.format {
        CodeGenFormat::SingleFile => generator.generate_single_file(),
        CodeGenFormat::SeparateFiles => generator.generate_separate_files(),
        CodeGenFormat::UiOnly => generator.generate_ui_only(),
    }
}

/// Helpers the generated code needs when the project has a Tree widget.
const TREE_HELPERS: &str = r#"#[derive(Clone)]
struct GenTreeNode { label: String, children: Vec<GenTreeNode> }

fn gen_show_tree(ui: &mut egui::Ui, nodes: &[GenTreeNode], path: &mut Vec<usize>) {
    for (idx, n) in nodes.iter().enumerate() {
        if n.children.is_empty() { ui.label(&n.label); }
        else {
            path.push(idx);
            egui::CollapsingHeader::new(&n.label).id_salt(("tree_node", path.clone())).show(ui, |ui| gen_show_tree(ui, &n.children, path));
            path.pop();
        }
    }
}
"#;

/// The example eframe application that ends a single-file output.
const APP_AND_MAIN: &str = r#"pub struct GeneratedApp {
    state: GeneratedState,
}

impl Default for GeneratedApp {
    fn default() -> Self {
        Self { state: Default::default() }
    }
}

impl eframe::App for GeneratedApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        generated_ui(ctx, &mut self.state);
    }
}

fn main() -> eframe::Result<()> {
    let native_options = eframe::NativeOptions::default();
    eframe::run_native(
        "Generated UI",
        native_options,
        Box::new(|_cc| Ok(Box::new(GeneratedApp::default()))),
    )
}
"#;

/// The four dock panels of `generated_ui`: area, state flag, and the panel constructor.
const PANELS: [(DockArea, &str, &str); 4] = [
    (
        DockArea::Top,
        "enable_top",
        "egui::TopBottomPanel::top(\"gen_top\")",
    ),
    (
        DockArea::Bottom,
        "enable_bottom",
        "egui::TopBottomPanel::bottom(\"gen_bottom\")",
    ),
    (
        DockArea::Left,
        "enable_left",
        "egui::SidePanel::left(\"gen_left\")",
    ),
    (
        DockArea::Right,
        "enable_right",
        "egui::SidePanel::right(\"gen_right\")",
    ),
];

struct Generator<'a> {
    project: &'a Project,
    comments: bool,
    /// The Name of each widget by id, resolved once ([`Project::names`]). It names the state
    /// field of the widget.
    names: HashMap<WidgetId, String>,
}

impl Generator<'_> {
    /// The Name of `w`.
    fn name(&self, w: &Widget) -> &str {
        self.names.get(&w.id).map_or("", String::as_str)
    }
}

/// Where the code of a widget goes inside its container.
enum Placement<'a> {
    /// At the widget's own x/y (canvas coordinates), in a `scope_builder` rect measured from
    /// `origin`, an expression for the container's content origin (a `Pos2`). `offset` is the
    /// canvas position of that origin: zero for a dock area, the container's position plus its
    /// content inset for a container, so that the rect lies at `x/y - offset` from `origin`.
    ///
    Absolute { origin: &'a str, offset: Vec2 },
    /// In the flow of the container: egui's layout places the widget, in the order of the code.
    Flow,
}

/// The code of the children of a container.
struct Children {
    /// One block per child, one after the other.
    code: String,
    /// Bottom-right corner of the union of the children's rects, from the content origin of the
    /// container and never negative: the size the content needs to reach every child. Zero for a
    /// flow.
    extent: Vec2,
    /// Whether the children are in the flow of the container (no `origin`, no rects).
    flow: bool,
    /// The statements that start the content of the container when the children are placed by
    /// x/y: `let origin = ..` and, when a child fills, `let available = ..`. Empty for a flow.
    origin: String,
}

/// Where the rows of a Grid end: see [`grid_rows`].
pub(crate) struct GridRows {
    /// For each child, whether `ui.end_row()` follows it.
    pub(crate) end_row_after: Vec<bool>,
    /// Whether `ui.end_row()` follows the last child, which ends a short last row.
    pub(crate) end_row_last: bool,
}

/// Where the Grid `w` ends its rows, given the kinds of its children in list order: after every
/// `columns` cells and after the last, possibly short, row. A child is one cell: its body is one
/// widget of the grid (see `Generator::body`), except a Window, which floats and allocates nothing
/// in the grid, so it is no cell and never ends a row. The generated code and the designer both
/// read this, so a grid has the same rows in both. A container that is not a Grid has no rows.
pub(crate) fn grid_rows(w: &Widget, children: &[WidgetKind]) -> GridRows {
    let mut rows = GridRows {
        end_row_after: vec![false; children.len()],
        end_row_last: false,
    };
    if w.kind != WidgetKind::Grid {
        return rows;
    }
    let columns = w.props.columns.max(1);
    let mut cells = 0;
    for (i, kind) in children.iter().enumerate() {
        if *kind != WidgetKind::Window {
            cells += 1;
            rows.end_row_after[i] = cells % columns == 0;
        }
    }
    rows.end_row_last = cells % columns != 0;
    rows
}

/// `value` with one decimal, never `-0.0`.
fn coord(value: f32) -> String {
    let text = format!("{value:.1}");
    if text == "-0.0" {
        "0.0".to_owned()
    } else {
        text
    }
}

/// Whether the size of `w` is the default size of its kind (to within rounding): a child in a flow
/// emits a size only when it is not. A filled axis is never the default: it is sized by the room
/// left (see [`width_expr`]).
pub(crate) fn has_default_size(w: &Widget) -> bool {
    !w.fills() && (w.size - w.kind.default_size()).abs().max_elem() < 0.05
}

/// Whether the width of `w` is the default width of its kind, and not filled.
pub(crate) fn has_default_width(w: &Widget) -> bool {
    !w.props.fill_width && (w.size.x - w.kind.default_size().x).abs() < 0.05
}

/// Whether the height of `w` is the default height of its kind, and not filled.
pub(crate) fn has_default_height(w: &Widget) -> bool {
    !w.props.fill_height && (w.size.y - w.kind.default_size().y).abs() < 0.05
}

/// The width of `w` in its body: the number, or with `fill_width` the width the `ui` it is drawn
/// in has left, `ui.available_width()`. At the top of the scope of a widget placed by x/y that is
/// the width of its (filled) rect; in a flow it is the width left in the layout.
fn width_expr(w: &Widget) -> String {
    if w.props.fill_width {
        "ui.available_width()".to_owned()
    } else {
        format!("{:.1}", w.size.x)
    }
}

/// The height of `w` in its body, as [`width_expr`] the width.
fn height_expr(w: &Widget) -> String {
    if w.props.fill_height {
        "ui.available_height()".to_owned()
    } else {
        format!("{:.1}", w.size.y)
    }
}

/// `egui::vec2(width, height)` of `w`, filled axes included ([`width_expr`], [`height_expr`]).
fn size_expr(w: &Widget) -> String {
    format!("egui::vec2({},{})", width_expr(w), height_expr(w))
}

/// The length of a filled axis of a widget placed by x/y that starts `at` from the content origin
/// of its parent: what is left of `room` (the content size of the parent, `available.x` or
/// `available.y`, read at the top of the parent's content) from there on, never negative.
fn room_left(room: &str, at: f32) -> String {
    let at = coord(at);
    if at == "0.0" {
        room.to_owned()
    } else if let Some(back) = at.strip_prefix('-') {
        format!("{room} + {back}")
    } else {
        format!("({room} - {at}).max(0.0)")
    }
}

/// The size of the rect of `w` placed by x/y in a parent whose content origin lies at `offset` in
/// canvas coordinates: the numbers, or on a filled axis what is left of the parent's content
/// from the widget on ([`room_left`] of `available`).
fn placed_size(w: &Widget, offset: Vec2) -> String {
    let axis = |filled: bool, room: &str, at: f32, own: f32| {
        if filled {
            room_left(room, at)
        } else {
            format!("{own:.1}")
        }
    };
    format!(
        "egui::vec2({},{})",
        axis(
            w.props.fill_width,
            "available.x",
            w.pos.x - offset.x,
            w.size.x
        ),
        axis(
            w.props.fill_height,
            "available.y",
            w.pos.y - offset.y,
            w.size.y
        ),
    )
}

/// The statement that reads the content size of a parent whose children are placed by x/y, when
/// one of them fills (`available`, which [`room_left`] reads); nothing otherwise, so a project
/// without Fill generates what it always did. It goes at the top of the parent's content, before
/// anything is added there.
fn available_line(children: &[&Widget]) -> &'static str {
    if children.iter().any(|c| c.fills()) {
        "let available = ui.available_size();
"
    } else {
        ""
    }
}

/// [`available_line`] for the content of the container `w`, which places its children by x/y.
/// Placed by x/y itself, `w` gets a rect, and the room of its content is what egui has left
/// there. In a flow (`in_flow`) egui would give the content the room left in the flow instead,
/// and a frame or a scroll area would grow to it; the designer ends a filled child at the content
/// edge of `w` as drawn, its stored size on an axis `w` does not fill. So in a flow the room is
/// that stored content size on such an axis, and what egui has left only on an axis `w` fills.
fn content_available_line(w: &Widget, children: &[&Widget], in_flow: bool) -> String {
    let line = available_line(children);
    if line.is_empty() || !in_flow || (w.props.fill_width && w.props.fill_height) {
        return line.to_owned();
    }
    let content = w.content_rect().size().max(Vec2::ZERO);
    let axis = |filled: bool, len: f32, room: &str| {
        if filled {
            room.to_owned()
        } else {
            format!("{len:.1}")
        }
    };
    format!(
        "let available = egui::vec2({},{});
",
        axis(w.props.fill_width, content.x, "ui.available_width()"),
        axis(w.props.fill_height, content.y, "ui.available_height()"),
    )
}

/// What a widget draws, independent of where it is placed and how it is decorated.
enum Body {
    /// One egui widget value, added with `ui.add*`.
    Widget(WidgetBody),
    /// Statements that run in the widget's own `ui` (kinds made of several egui calls).
    Block(String),
    /// A floating `egui::Window`: it is not placed in the parent `ui`. `contents` are the
    /// statements of its body.
    Window { contents: String },
}

/// A body that is one egui widget value.
struct WidgetBody {
    /// The widget value, e.g. `egui::Button::new("Go")`.
    widget: String,
    /// The `ui.xxx(..)` shortcut that does what `ui.add(widget)` does, used when it applies.
    shorthand: Option<String>,
    /// Size the widget to the widget's rect (`ui.add_sized`).
    sized: bool,
    /// Statements to run when the widget is clicked.
    on_click: Option<String>,
}

impl WidgetBody {
    fn new(widget: String) -> Self {
        Self {
            widget,
            shorthand: None,
            sized: false,
            on_click: None,
        }
    }

    fn shorthand(mut self, call: String) -> Self {
        self.shorthand = Some(call);
        self
    }

    fn sized(mut self) -> Self {
        self.sized = true;
        self
    }

    fn on_click(mut self, statements: String) -> Self {
        self.on_click = Some(statements);
        self
    }
}

/// One field of the generated `GeneratedState`.
struct StateField {
    name: String,
    ty: &'static str,
    /// Rust expression of the initial value.
    init: String,
}

/// The state field a widget needs, if any. This is the one per-kind table: the generated struct,
/// its `Default` and every body that reads or writes state are built from these names.
///
/// `name` is the Name of `w`: its field is that name, and a Window's is `<name>_open`.
fn state_field(w: &Widget, name: &str) -> Option<StateField> {
    let p = &w.props;
    let owned = name.to_owned();
    let field = |name: String, ty: &'static str, init: String| Some(StateField { name, ty, init });
    match w.kind {
        WidgetKind::TextEdit => field(owned.clone(), "String", string_init(&p.text)),
        WidgetKind::Password => field(owned.clone(), "String", string_init(&p.text)),
        WidgetKind::TextArea => field(owned.clone(), "String", string_init(&p.text)),
        WidgetKind::Code => field(owned.clone(), "String", string_init(&p.text)),
        WidgetKind::Checkbox => field(owned.clone(), "bool", p.checked.to_string()),
        WidgetKind::SelectableLabel => field(owned.clone(), "bool", p.checked.to_string()),
        WidgetKind::CollapsingHeader => field(owned.clone(), "bool", p.checked.to_string()),
        WidgetKind::Window => field(format!("{name}_open"), "bool", "true".into()),
        WidgetKind::Slider => field(owned.clone(), "f32", format!("{:.3}", p.value)),
        WidgetKind::ProgressBar => field(
            owned.clone(),
            "f32",
            format!("{:.3}", p.value.clamp(0.0, 1.0)),
        ),
        WidgetKind::AngleSelector => field(owned.clone(), "f32", format!("{:.3}", p.value)),
        WidgetKind::DragValue => field(owned.clone(), "f32", format!("{:.3}", p.value)),
        WidgetKind::RadioGroup | WidgetKind::ComboBox | WidgetKind::MenuButton => field(
            owned.clone(),
            "usize",
            selected_index(p.selected, p.items.len()).to_string(),
        ),
        WidgetKind::TabBar => field(
            owned.clone(),
            "usize",
            selected_index(p.selected, p.items.len()).to_string(),
        ),
        WidgetKind::DatePicker => field(
            owned.clone(),
            "chrono::NaiveDate",
            format!(
                "chrono::NaiveDate::from_ymd_opt({}, {}, {}).unwrap()",
                p.year,
                p.month.clamp(1, 12),
                p.day.clamp(1, 28)
            ),
        ),
        WidgetKind::ColorPicker => field(
            owned.clone(),
            "egui::Color32",
            format!(
                "egui::Color32::from_rgba_unmultiplied({}, {}, {}, {})",
                p.color[0], p.color[1], p.color[2], p.color[3]
            ),
        ),
        // These kinds keep no state.
        WidgetKind::Label
        | WidgetKind::Small
        | WidgetKind::Monospace
        | WidgetKind::Heading
        | WidgetKind::Button
        | WidgetKind::ImageTextButton
        | WidgetKind::Link
        | WidgetKind::Hyperlink
        | WidgetKind::Separator
        | WidgetKind::Tree
        | WidgetKind::Spinner
        | WidgetKind::Image
        | WidgetKind::Placeholder
        | WidgetKind::Group
        | WidgetKind::ScrollBox
        | WidgetKind::Columns
        | WidgetKind::Horizontal
        | WidgetKind::Vertical
        | WidgetKind::HorizontalWrapped
        | WidgetKind::RightToLeft
        | WidgetKind::Grid => None,
    }
}

/// The selected entry of a list, kept inside the list.
fn selected_index(selected: usize, len: usize) -> usize {
    if len == 0 { 0 } else { selected.min(len - 1) }
}

fn string_init(text: &str) -> String {
    format!("\"{}\".to_owned()", lit(text))
}

/// Escapes text for a Rust string literal that stays on one line.
fn lit(s: &str) -> String {
    escape(s)
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t")
}

/// `.name("value")`, or nothing when `value` is empty.
fn optional_call(name: &str, value: &str) -> String {
    if value.is_empty() {
        String::new()
    } else {
        format!(".{name}(\"{}\")", lit(value))
    }
}

/// `.on_hover_text(..)` and `.on_disabled_hover_text(..)` for the tooltips of `p`, each left out
/// when empty. egui shows the first while the response is enabled and the second while it is
/// disabled.
fn tooltip_calls(p: &WidgetProps) -> String {
    format!(
        "{}{}",
        optional_call("on_hover_text", &p.tooltip),
        optional_call("on_disabled_hover_text", &p.disabled_tooltip)
    )
}

/// A float as a Rust literal (`13.0`, never `13`), or `None` when it is not finite and positive
/// (the props that use it, text size, step and speed, ignore other values).
fn float_lit<T: Copy + Into<f64> + std::fmt::Debug>(value: T) -> Option<String> {
    let number: f64 = value.into();
    (number.is_finite() && number > 0.0).then(|| format!("{value:?}"))
}

/// The text value of a text kind: `text`, a Rust expression for a string, as it is when `p`
/// styles no text. Otherwise an `egui::RichText` made of `text`, the kind's own `base` style
/// (`.heading()`, ...) and the styling props: `text_color`, `text_size`, `weak`, `strong`,
/// `italics`.
fn rich_text(p: &WidgetProps, text: &str, base: &str) -> String {
    let mut styled = base.to_owned();
    if let Some([r, g, b, a]) = p.text_color {
        styled.push_str(&format!(
            ".color(egui::Color32::from_rgba_unmultiplied({r}, {g}, {b}, {a}))"
        ));
    }
    if let Some(size) = p.text_size.and_then(float_lit) {
        styled.push_str(&format!(".size({size})"));
    }
    for (on, method) in [
        (p.weak, "weak"),
        (p.strong, "strong"),
        (p.italics, "italics"),
    ] {
        if on {
            styled.push_str(&format!(".{method}()"));
        }
    }
    if styled.is_empty() {
        text.to_owned()
    } else {
        format!("egui::RichText::new({text}){styled}")
    }
}

/// The calls that give a Slider or a DragValue its number format: `prefix`, `suffix` and the
/// fixed number of `decimals`.
fn number_format(p: &WidgetProps) -> String {
    let decimals = p
        .decimals
        .map(|decimals| format!(".fixed_decimals({decimals})"))
        .unwrap_or_default();
    format!(
        "{}{}{decimals}",
        optional_call("prefix", &p.prefix),
        optional_call("suffix", &p.suffix)
    )
}

/// `vec!["a".to_string(), ..]` of the entries of a list widget (one placeholder entry if empty).
fn items_vec(items: &[String]) -> String {
    let entries = if items.is_empty() {
        "\"Item\".to_string()".to_owned()
    } else {
        items
            .iter()
            .map(|s| format!("\"{}\".to_string()", lit(s)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    format!("vec![{entries}]")
}

/// Prefixes every non-empty line of `text` with `levels` indentation steps (4 spaces each).
fn indent(text: &str, levels: usize) -> String {
    let pad = "    ".repeat(levels);
    text.split_inclusive('\n')
        .map(|line| {
            if line.trim_end_matches('\n').is_empty() {
                line.to_owned()
            } else {
                format!("{pad}{line}")
            }
        })
        .collect()
}

/// `open body close`: on one line when `body` is a single line, else the indented body between
/// `open` and `close`.
fn closure_inline_or_block(open: &str, body: &str, close: &str) -> String {
    if body.contains('\n') {
        closure_block(open, body, close)
    } else {
        format!("{open} {body} {close}")
    }
}

/// `open`, the indented `body`, then `close`, each on its own line.
fn closure_block(open: &str, body: &str, close: &str) -> String {
    format!(
        "{open}\n{}\n{close}",
        indent(body, 1).trim_end_matches('\n')
    )
}

/// Wraps the statements of a widget value body with its decorations: `enabled` and `tooltip`.
fn decorate_widget(w: &Widget, body: &WidgetBody) -> String {
    let widget = &body.widget;
    let size = size_expr(w);
    let mut call = match (w.props.enabled, body.sized) {
        (true, true) => format!("ui.add_sized({size}, {widget})"),
        (true, false) => match &body.shorthand {
            Some(shorthand) => shorthand.clone(),
            None => format!("ui.add({widget})"),
        },
        // `add_sized` lays the widget out itself, so the disabled `add` goes inside it.
        (false, true) => {
            format!("ui.add_sized({size}, |ui: &mut egui::Ui| ui.add_enabled(false, {widget}))")
        }
        (false, false) => format!("ui.add_enabled(false, {widget})"),
    };
    call.push_str(&tooltip_calls(&w.props));
    match &body.on_click {
        Some(on_click) => format!("if {call}.clicked() {{ {on_click} }}"),
        None => format!("{call};"),
    }
}

/// Wraps the statements of a block body with its decoration `enabled`. The block attached its
/// tooltip to its own control (see the module docs); a disabled block keeps it there, and egui
/// shows `on_hover_text` only while the response is enabled, like for a disabled widget value.
fn decorate_block(w: &Widget, statements: &str) -> String {
    if w.props.enabled {
        statements.to_owned()
    } else {
        closure_inline_or_block("ui.add_enabled_ui(false, |ui| {", statements, "});")
    }
}

/// `.name` followed by the tooltip call, or nothing when there is no tooltip: the way to the
/// response of a block's control (`.response`, `.header_response`) and its tooltip.
fn response_tooltip(name: &str, tooltip: &str) -> String {
    if tooltip.is_empty() {
        String::new()
    } else {
        format!(".{name}{tooltip}")
    }
}

/// The scroll area code of a kind whose scroll area is its whole control (Tree, ScrollBox):
/// `ScrollArea::show` returns no `Response`, so the tooltip goes on a hover-only widget over the
/// visible area, registered after the content so that it is hovered together with the content.
/// Returns what comes before the `ScrollArea` expression and what comes after its statement.
fn scroll_area_tooltip(tooltip: &str) -> (&'static str, String) {
    if tooltip.is_empty() {
        ("", String::new())
    } else {
        (
            "let scroll = ",
            format!(
                " ui.interact(scroll.inner_rect, scroll.id.with(\"tooltip\"), egui::Sense::hover()){tooltip};"
            ),
        )
    }
}

impl Generator<'_> {
    /// Generate all code in a single file
    fn generate_single_file(&self) -> String {
        let mut out = String::new();

        // Header comment
        if self.comments {
            out.push_str("// =============================================================================\n");
            out.push_str("// Generated by egui RAD GUI Builder\n");
            out.push_str("// https://github.com/timschmidt/egui-rad-builder\n");
            out.push_str("// =============================================================================\n\n");
        } else {
            out.push_str("// --- generated by egui RAD GUI Builder ---\n");
        }

        out.push_str("use eframe::egui;\n\n");
        out.push_str(&self.helpers());
        out.push_str(&self.state_items());
        out.push_str(&self.ui_function());
        out.push('\n');

        // ---------- Example eframe app, calling generated_ui with ctx ----------
        if self.comments {
            out.push_str("// =============================================================================\n");
            out.push_str("// Application entry point\n");
            out.push_str("// =============================================================================\n\n");
        }
        out.push_str(APP_AND_MAIN);
        out
    }

    /// Generate code split into separate conceptual files (shown with file headers)
    fn generate_separate_files(&self) -> String {
        let single = self.generate_single_file();

        // For now, show the code with clear section headers
        // A future enhancement could actually save separate files
        let mut out = String::new();

        out.push_str(
            "// =============================================================================\n",
        );
        out.push_str("// FILE: Cargo.toml\n");
        out.push_str(
            "// =============================================================================\n",
        );
        out.push_str("[package]\n");
        out.push_str("name = \"generated-ui\"\n");
        out.push_str("version = \"0.1.0\"\n");
        out.push_str("edition = \"2021\"\n\n");
        out.push_str("[dependencies]\n");
        out.push_str("eframe = \"0.33\"\n");
        out.push_str("egui = \"0.33\"\n");
        out.push_str("egui_extras = { version = \"0.33\", features = [\"chrono\"] }\n");
        out.push_str("chrono = \"0.4\"\n\n");

        out.push_str(
            "// =============================================================================\n",
        );
        out.push_str("// FILE: src/main.rs\n");
        out.push_str(
            "// =============================================================================\n",
        );
        out.push_str(&single);

        out
    }

    /// Generate only the state and the UI function (for embedding in existing code).
    ///
    /// The output needs `egui` in scope; the date picker also needs the `egui_extras` (with its
    /// `chrono` feature) and `chrono` crates.
    fn generate_ui_only(&self) -> String {
        let mut out = String::new();

        if self.comments {
            out.push_str("// UI function generated by egui RAD GUI Builder\n");
            out.push_str("// Embed this in your existing application\n");
            out.push_str("// Needs `egui` in scope (for example `use eframe::egui;`); a date picker also needs\n");
            out.push_str("// the `egui_extras` (feature `chrono`) and `chrono` crates.\n\n");
        }

        // The UI function references the state, so the output carries it too.
        out.push_str("// Required state struct for the UI\n");
        out.push_str(&self.helpers());
        out.push_str(&self.state_items());
        out.push_str("// Call this function from your eframe::App::update method:\n");
        out.push_str("// generated_ui(ctx, &mut self.state);\n\n");
        out.push_str(&self.ui_function());
        out
    }

    /// The support code the widgets need (each item followed by a blank line).
    fn helpers(&self) -> String {
        let has_tree = self
            .project
            .widgets
            .iter()
            .any(|w| matches!(w.kind, WidgetKind::Tree));
        if has_tree {
            format!("{TREE_HELPERS}\n")
        } else {
            String::new()
        }
    }

    /// `struct GeneratedState` and its `Default`, followed by a blank line.
    fn state_items(&self) -> String {
        let fields: Vec<StateField> = self
            .project
            .widgets
            .iter()
            .filter_map(|w| state_field(w, self.name(w)))
            .collect();
        let flag = |on: bool| if on { "true" } else { "false" };
        let mut out = String::new();

        out.push_str("struct GeneratedState {\n");
        out.push_str(
            "    enable_top: bool, enable_bottom: bool, enable_left: bool, enable_right: bool,\n",
        );
        for f in &fields {
            out.push_str(&format!("    {}: {},\n", f.name, f.ty));
        }
        out.push_str("}\n\n");

        out.push_str("impl Default for GeneratedState {\n");
        out.push_str("    fn default() -> Self {\n");
        out.push_str("        Self {\n");
        out.push_str(&format!(
            "            enable_top: {}, enable_bottom: {}, enable_left: {}, enable_right: {},\n",
            flag(self.project.panel_top_enabled),
            flag(self.project.panel_bottom_enabled),
            flag(self.project.panel_left_enabled),
            flag(self.project.panel_right_enabled),
        ));
        for f in &fields {
            out.push_str(&format!("            {}: {},\n", f.name, f.init));
        }
        out.push_str("        }\n");
        out.push_str("    }\n");
        out.push_str("}\n\n");
        out
    }

    /// `fn generated_ui`: the dock panels, then the central canvas.
    fn ui_function(&self) -> String {
        let mut out = String::new();
        out.push_str("fn generated_ui(ctx: &egui::Context, state: &mut GeneratedState) {\n");

        for (area, flag, panel) in PANELS {
            out.push_str(&format!("    if state.{flag} {{\n"));
            out.push_str(&format!("        {panel}\n"));
            out.push_str("            .resizable(true)\n");
            out.push_str("            .show(ctx, |ui| {\n");
            out.push_str(&indent(&self.panel_widgets(area), 3));
            out.push_str("            });\n");
            out.push_str("    }\n");
        }

        // CENTER (+ FREE): use CentralPanel; widgets are placed absolutely within it.
        out.push_str("    egui::CentralPanel::default().show(ctx, |ui| {\n");
        // fixed logical canvas (keeps your designed size)
        out.push_str(&format!(
            "        let canvas = egui::Rect::from_min_size(ui.min_rect().min, egui::vec2({:.1}, {:.1}));\n",
            self.project.canvas_size.x, self.project.canvas_size.y
        ));
        // The room of the filled roots is the panel, read before the canvas takes its place.
        let mut roots = self.project.roots(DockArea::Center);
        roots.extend(self.project.roots(DockArea::Free));
        out.push_str(&indent(available_line(&roots), 2));
        out.push_str("        let _ = ui.allocate_painter(canvas.size(), egui::Sense::hover());\n");
        out.push_str(&indent(
            &self.area_widgets(&[DockArea::Center, DockArea::Free], "canvas.min"),
            2,
        ));
        out.push_str("    });\n");
        out.push_str("}\n");
        out
    }

    /// The body of a dock panel: its widgets, placed from the origin of the panel, which is read
    /// once before the first of them. Read in the `push_id` of each widget instead, it would be
    /// where the cursor of the panel has got to, below everything placed before.
    fn panel_widgets(&self, area: DockArea) -> String {
        let widgets = self.area_widgets(&[area], "origin");
        if widgets.is_empty() {
            widgets
        } else {
            format!(
                "let origin = ui.min_rect().min;\n{}{widgets}",
                available_line(&self.project.roots(area))
            )
        }
    }

    /// The code of the widgets of the given areas (in that order, each in project order), placed
    /// absolutely from `origin`.
    fn area_widgets(&self, areas: &[DockArea], origin: &str) -> String {
        let placement = Placement::Absolute {
            origin,
            offset: Vec2::ZERO,
        };
        areas
            .iter()
            .flat_map(|area| {
                // Absolute siblings are painted in z order; equal z keeps list order.
                let mut roots = self.project.roots(*area);
                roots.sort_by_key(|w| w.z);
                roots
            })
            .map(|w| format!("{}\n", self.emit_widget(w, &placement)))
            .collect()
    }

    /// The code of the children of the container `w`, placed from its content origin `origin`;
    /// `None` when it has none. `in_flow` is whether `w` itself is a child in a flow (see
    /// [`content_available_line`]).
    fn children_of(&self, w: &Widget, in_flow: bool) -> Option<Children> {
        if !w.kind.is_container() {
            return None;
        }
        let mut children = self.project.children(w.id);
        if children.is_empty() {
            return None;
        }
        if w.places_children_in_flow() {
            return Some(Children {
                code: self.flow_children(w, &children),
                extent: Vec2::ZERO,
                flow: true,
                origin: String::new(),
            });
        }
        children.sort_by_key(|c| c.z);
        let content_origin = w.pos.to_vec2() + w.content_inset();
        let placement = Placement::Absolute {
            origin: "origin",
            offset: content_origin,
        };
        // A filled axis of a child reaches as far as the content does, so it needs no room of
        // its own (`filled_size` of no room is zero there).
        let extent = children.iter().fold(Vec2::ZERO, |extent, c| {
            extent.max(c.pos.to_vec2() - content_origin + c.filled_size(Vec2::ZERO))
        });
        let origin = format!(
            "let origin = ui.min_rect().min;\n{}",
            content_available_line(w, &children, in_flow)
        );
        let code = children
            .iter()
            .map(|c| self.emit_widget(c, &placement))
            .collect::<Vec<_>>()
            .join("\n");
        Some(Children {
            code,
            extent,
            flow: false,
            origin,
        })
    }

    /// The code of the children of the flow container `w`, in list order. A Grid ends a row after
    /// every `columns` cells and after the last, possibly short, row. A child is one cell: its
    /// body is one widget of the grid (see `Generator::body`), except a Window, which floats and
    /// allocates nothing in the grid, so it is no cell and never ends a row.
    fn flow_children(&self, w: &Widget, children: &[&Widget]) -> String {
        let kinds: Vec<WidgetKind> = children.iter().map(|child| child.kind).collect();
        let rows = grid_rows(w, &kinds);
        let mut lines = Vec::with_capacity(children.len() * 2);
        for (child, ends_row) in children.iter().zip(&rows.end_row_after) {
            lines.push(self.emit_widget(child, &Placement::Flow));
            if *ends_row {
                lines.push("ui.end_row();".to_owned());
            }
        }
        if rows.end_row_last {
            lines.push("ui.end_row();".to_owned());
        }
        lines.join("\n")
    }

    /// The code of one widget: a block that does not end with a newline.
    fn emit_widget(&self, w: &Widget, placement: &Placement) -> String {
        let in_flow = matches!(placement, Placement::Flow);
        let children = self.children_of(w, in_flow);
        let code = match self.body(w, children.as_ref(), in_flow) {
            Body::Widget(body) => self.place(w, placement, &decorate_widget(w, &body)),
            Body::Block(statements) => self.place(w, placement, &decorate_block(w, &statements)),
            Body::Window { contents } => self.window(w, placement, &contents),
        };
        match placement {
            // A widget placed by rect gets an id of its own: its auto id would depend on the
            // cursor of the container.
            Placement::Absolute { .. } => closure_block(
                &format!("ui.push_id((\"widget\", {}), |ui| {{", w.id),
                &code,
                "});",
            ),
            // In a flow the widgets are plain egui calls, one after the other.
            Placement::Flow => code,
        }
    }

    /// Places `statements` at the widget's rect.
    fn place(&self, w: &Widget, placement: &Placement, statements: &str) -> String {
        let Placement::Absolute { origin, offset } = placement else {
            return statements.to_owned();
        };
        let open = format!(
            "ui.scope_builder(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size({origin} + egui::vec2({},{}), {})), |ui| {{",
            coord(w.pos.x - offset.x),
            coord(w.pos.y - offset.y),
            placed_size(w, *offset),
        );
        closure_inline_or_block(&open, statements, "});")
    }

    /// A window floats on its own: it is positioned with `default_pos`, not placed in a rect, and
    /// its decorations go inside and around `show`.
    fn window(&self, w: &Widget, placement: &Placement, contents: &str) -> String {
        let contents = if w.props.enabled {
            contents.to_owned()
        } else {
            closure_inline_or_block("ui.add_enabled_ui(false, |ui| {", contents, "});")
        };
        // A window in a flow has no place to float to: egui picks one. Its size is emitted only
        // when it is not the default.
        let size = match placement {
            Placement::Absolute { offset, .. } => Some(placed_size(w, *offset)),
            Placement::Flow => (!has_default_size(w)).then(|| size_expr(w)),
        };
        let position = match placement {
            Placement::Absolute { origin, offset } => format!(
                ".default_pos({origin} + egui::vec2({},{}))",
                coord(w.pos.x - offset.x),
                coord(w.pos.y - offset.y)
            ),
            Placement::Flow => String::new(),
        };
        let size = size.map_or_else(String::new, |size| format!(".default_size({size})"));
        let open = format!(
            "egui::Window::new(\"{}\"){position}{size}.open(&mut state.{}_open).show(ctx, |ui| {{",
            lit(&w.props.text),
            self.name(w),
        );
        let show = closure_inline_or_block(&open, &contents, "})");
        // The response of a window is never disabled (only its contents are), so its tooltip is
        // the disabled one while the window is disabled, when there is one.
        let shown = if !w.props.enabled && !w.props.disabled_tooltip.is_empty() {
            &w.props.disabled_tooltip
        } else {
            &w.props.tooltip
        };
        let tooltip = optional_call("on_hover_text", shown);
        if tooltip.is_empty() {
            format!("{show};")
        } else {
            format!("if let Some(window) = {show} {{ window.response{tooltip}; }}")
        }
    }

    /// The kind-specific code of a widget; `children` is the code of the children of a container
    /// and `flow` whether the widget is placed by the flow of its container, which changes where
    /// its size goes (see the module docs).
    fn body(&self, w: &Widget, children: Option<&Children>, flow: bool) -> Body {
        let p = &w.props;
        let id = w.id;
        let field = self.name(w);
        let text = lit(&p.text);
        let (width, height) = (w.size.x, w.size.y);
        // The width and height in the code: the numbers, or on a filled axis the room left.
        let (fw, fh) = (width_expr(w), height_expr(w));
        // How a widget with a size setting is sized: by its rect when placed absolutely, and in a
        // flow only when its size is not the default of its kind.
        let sized = |body: WidgetBody| {
            if !flow || !has_default_size(w) {
                body.sized()
            } else {
                body
            }
        };
        // A flow child whose width differs from the default gets `.desired_width(..)`.
        let desired_width = if flow && !has_default_width(w) {
            format!(".desired_width({fw})")
        } else {
            String::new()
        };
        // A scroll area in a flow (Tree, Code) takes all the height that is left unless it has a
        // maximum height, which it gets when its size is not the default.
        let flow_max_height = if flow && !has_default_size(w) {
            format!(".max_height({fh})")
        } else {
            String::new()
        };
        // A flow child that is a button gets its size as the minimum size.
        let min_size = if flow && !has_default_size(w) {
            format!(".min_size({})", size_expr(w))
        } else {
            String::new()
        };
        // `.on_hover_text(..)` and `.on_disabled_hover_text(..)` for the kinds whose body attaches
        // the tooltip itself (blocks).
        let tip = tooltip_calls(p);
        // The text of a text kind: a plain string, or a `RichText` when the props style it.
        let styled = |base: &str| rich_text(p, &format!("\"{text}\""), base);
        match w.kind {
            WidgetKind::Label => Body::Widget(
                WidgetBody::new(format!("egui::Label::new({})", styled("")))
                    .shorthand(format!("ui.label({})", styled(""))),
            ),
            WidgetKind::Small => Body::Widget(
                WidgetBody::new(format!("egui::Label::new({})", styled(".small()")))
                    .shorthand(format!("ui.small({})", styled(""))),
            ),
            WidgetKind::Monospace => Body::Widget(
                WidgetBody::new(format!("egui::Label::new({})", styled(".monospace()")))
                    .shorthand(format!("ui.monospace({})", styled(""))),
            ),
            WidgetKind::Heading => Body::Widget(
                WidgetBody::new(format!("egui::Label::new({})", styled(".heading()")))
                    .shorthand(format!("ui.heading({})", styled(""))),
            ),
            WidgetKind::Button => {
                let button = format!("egui::Button::new({}){min_size}", styled(""));
                Body::Widget(if flow {
                    WidgetBody::new(button)
                } else {
                    WidgetBody::new(button).sized()
                })
            }
            WidgetKind::ImageTextButton => {
                let label = format!("format!(\"{{}}  {{}}\", \"{}\", \"{text}\")", lit(&p.icon));
                let button = format!("egui::Button::new({}){min_size}", rich_text(p, &label, ""));
                Body::Widget(if flow {
                    WidgetBody::new(button)
                } else {
                    WidgetBody::new(button).sized()
                })
            }
            WidgetKind::Checkbox => Body::Widget(
                WidgetBody::new(format!(
                    "egui::Checkbox::new(&mut state.{field}, {})",
                    styled("")
                ))
                .shorthand(format!("ui.checkbox(&mut state.{field}, {})", styled(""))),
            ),
            WidgetKind::TextEdit => {
                let edit = format!(
                    "egui::TextEdit::singleline(&mut state.{field}){desired_width}{}",
                    optional_call("hint_text", &p.hint)
                );
                Body::Widget(if flow {
                    WidgetBody::new(edit)
                } else {
                    WidgetBody::new(edit).sized()
                })
            }
            WidgetKind::Password => {
                let edit = format!(
                    "egui::TextEdit::singleline(&mut state.{field}).password(true){desired_width}{}",
                    optional_call("hint_text", &p.hint)
                );
                Body::Widget(if flow {
                    WidgetBody::new(edit)
                } else {
                    WidgetBody::new(edit).sized()
                })
            }
            WidgetKind::TextArea => {
                let edit = format!(
                    "egui::TextEdit::multiline(&mut state.{field}).desired_rows(5){desired_width}{}",
                    optional_call("hint_text", &p.hint)
                );
                Body::Widget(if flow {
                    WidgetBody::new(edit)
                } else {
                    WidgetBody::new(edit).sized()
                })
            }
            WidgetKind::Slider => Body::Widget(sized(WidgetBody::new(format!(
                "egui::Slider::new(&mut state.{field}, {:.3}..={:.3}){}{}{}.text(\"{text}\")",
                p.min,
                p.max,
                if p.logarithmic {
                    ".logarithmic(true)"
                } else {
                    ""
                },
                p.step
                    .and_then(float_lit)
                    .map(|step| format!(".step_by({step})"))
                    .unwrap_or_default(),
                number_format(p),
            )))),
            WidgetKind::AngleSelector => Body::Widget(sized(WidgetBody::new(format!(
                "egui::Slider::new(&mut state.{field}, {:.3}..={:.3}).suffix(\"°\").text(\"{text}\")",
                p.min, p.max
            )))),
            WidgetKind::ProgressBar => {
                let bar = format!(
                    "egui::ProgressBar::new(state.{field}){}{}.show_percentage()",
                    if flow && !has_default_width(w) {
                        format!(".desired_width({fw})")
                    } else {
                        String::new()
                    },
                    if flow && !has_default_height(w) {
                        format!(".desired_height({fh})")
                    } else {
                        String::new()
                    },
                );
                Body::Widget(if flow {
                    WidgetBody::new(bar)
                } else {
                    WidgetBody::new(bar).sized()
                })
            }
            WidgetKind::Link => {
                Body::Widget(WidgetBody::new(format!("egui::Link::new({})", styled(""))))
            }
            WidgetKind::Hyperlink => {
                let url = lit(&p.url);
                Body::Widget(
                    WidgetBody::new(format!(
                        "egui::Hyperlink::from_label_and_url(\"{text}\", \"{url}\")"
                    ))
                    .shorthand(format!("ui.hyperlink_to(\"{text}\", \"{url}\")")),
                )
            }
            WidgetKind::SelectableLabel => Body::Widget(
                WidgetBody::new(format!(
                    "egui::Button::selectable(state.{field}, {})",
                    styled("")
                ))
                .on_click(format!("state.{field} = !state.{field};")),
            ),
            // An absolutely placed separator is a vertical line when its rect is taller than wide
            // (its stored size: Fill does not turn it); otherwise the layout decides, which is a
            // horizontal line in the placed rect.
            WidgetKind::Separator if height > width && !flow => Body::Widget(WidgetBody::new(
                "egui::Separator::default().vertical()".to_owned(),
            )),
            WidgetKind::Separator => Body::Widget(
                WidgetBody::new("egui::Separator::default()".to_owned())
                    .shorthand("ui.separator()".to_owned()),
            ),
            WidgetKind::Spinner if p.text.is_empty() => {
                Body::Widget(WidgetBody::new("egui::Spinner::new()".to_owned()))
            }
            // The tooltip goes on the spinner, not on the label beside it.
            WidgetKind::Spinner => Body::Block(format!(
                "ui.horizontal(|ui| {{ ui.add(egui::Spinner::new()){tip}; ui.label(\"{text}\"); }});"
            )),
            WidgetKind::Image => Body::Widget(WidgetBody::new(format!(
                "egui::Image::new(\"{}\"){}",
                lit(&p.url),
                if flow && has_default_size(w) {
                    String::new()
                } else {
                    format!(".fit_to_exact_size({})", size_expr(w))
                }
            ))),
            WidgetKind::DragValue => {
                let drag = format!(
                    "egui::DragValue::new(&mut state.{field}).range({:.3}..={:.3}){}{}",
                    p.min,
                    p.max,
                    // egui's default speed is 1.0.
                    match float_lit(p.speed) {
                        Some(speed) if p.speed != 1.0 && p.speed > 0.0 =>
                            format!(".speed({speed})"),
                        _ => String::new(),
                    },
                    number_format(p),
                );
                if p.text.is_empty() {
                    Body::Widget(WidgetBody::new(drag))
                } else {
                    // The tooltip goes on the value, not on the label beside it.
                    Body::Block(format!(
                        "ui.horizontal(|ui| {{ ui.label(\"{text}\"); ui.add({drag}){tip}; }});"
                    ))
                }
            }
            WidgetKind::MenuButton => Body::Block(format!(
                r#"let items = {items};
ui.push_id(("menu_button", {id}), |ui| {{
    ui.menu_button("{text}", |ui| {{
        for (i, it) in items.iter().enumerate() {{ if ui.button(it).clicked() {{ state.{field} = i; ui.close_kind(egui::UiKind::Menu); }} }}
    }}){button};
}});"#,
                items = items_vec(&p.items),
                button = response_tooltip("response", &tip),
            )),
            // Every radio button gets the tooltip.
            WidgetKind::RadioGroup => {
                let radios = format!(
                    r#"let items = {items};
for (i, it) in items.iter().enumerate() {{ if ui.add(egui::RadioButton::new(state.{field} == i, it)){tip}.clicked() {{ state.{field} = i; }} }}"#,
                    items = items_vec(&p.items),
                );
                // Every radio button is a widget of its own: in a flow they must be one, or a
                // grid would give each its own cell and a row would run them side by side.
                Body::Block(if flow {
                    closure_block("ui.vertical(|ui| {", &radios, "});")
                } else {
                    radios
                })
            }
            WidgetKind::ComboBox => Body::Block(format!(
                r#"let items = {items};
egui::ComboBox::from_id_salt({id}){combo_width}
    .selected_text(items.get(state.{field}).cloned().unwrap_or_else(|| "".to_string()))
    .show_ui(ui, |ui| {{
        for (i, it) in items.iter().enumerate() {{ ui.selectable_value(&mut state.{field}, i, it.clone()); }}
    }}){button};"#,
                items = items_vec(&p.items),
                button = response_tooltip("response", &tip),
                combo_width = if flow && has_default_width(w) {
                    String::new()
                } else {
                    format!("\n    .width({fw})")
                },
            )),
            WidgetKind::CollapsingHeader => {
                let open = format!(
                    "egui::CollapsingHeader::new({title}).id_salt((\"collapsing_header\", {id})).default_open(state.{field}).show(ui, |ui| {{",
                    title = styled(""),
                );
                let header = response_tooltip("header_response", &tip);
                match children {
                    None => Body::Block(format!(
                        "{open} ui.label(\"… place your inner content here …\"); }}){header};"
                    )),
                    Some(children) if children.flow => Body::Block(closure_block(
                        &open,
                        &children.code,
                        &format!("}}){header};"),
                    )),
                    Some(children) => Body::Block(closure_block(
                        &open,
                        &format!("{}{}", children.origin, children.code),
                        &format!("}}){header};"),
                    )),
                }
            }
            WidgetKind::DatePicker => Body::Block(format!(
                "ui.horizontal(|ui| {{ ui.label(\"{text}\"); ui.add(egui_extras::DatePickerButton::new(&mut state.{field}).id_salt(\"date_picker_{id}\")){tip}; }});"
            )),
            WidgetKind::ColorPicker => Body::Block(format!(
                "ui.horizontal(|ui| {{ ui.label(\"{text}\"); egui::color_picker::color_edit_button_srgba(ui, &mut state.{field}, egui::color_picker::Alpha::OnlyBlend){tip}; }});"
            )),
            // The editor is the control; the scroll area around it has no response.
            WidgetKind::Code => Body::Block(format!(
                "egui::ScrollArea::vertical().id_salt((\"code_scroll\", {id})){flow_max_height}.auto_shrink([false,false]).show(ui, |ui| {{ ui.add(egui::TextEdit::multiline(&mut state.{field}).code_editor(){code_width}.desired_rows(8)){tip}; }});",
                code_width = if flow && has_default_width(w) {
                    String::new()
                } else {
                    format!(".desired_width({fw})")
                },
            )),
            WidgetKind::Tree => {
                let items = if p.items.is_empty() {
                    vec!["Root".into(), "  Child".into()]
                } else {
                    p.items.clone()
                };
                let nodes = nodes_to_literal(&parse_nodes(&items));
                let (bind, overlay) = scroll_area_tooltip(&tip);
                let max_width = if flow && !has_default_width(w) {
                    format!(".max_width({fw})")
                } else {
                    String::new()
                };
                Body::Block(format!(
                    "let nodes: Vec<GenTreeNode> = {nodes}; {bind}egui::ScrollArea::vertical().id_salt((\"tree_scroll\", {id})){max_width}{flow_max_height}.auto_shrink([false,false]).show(ui, |ui| {{ let mut path = Vec::new(); gen_show_tree(ui, &nodes, &mut path); }});{overlay}"
                ))
            }
            // The frame's response is registered after its content, so it is hovered with it.
            WidgetKind::Placeholder => {
                let c = p.color;
                Body::Block(format!(
                    "egui::Frame::NONE.fill(egui::Color32::from_rgba_unmultiplied({},{},{},{})).corner_radius(4.0).show(ui, |ui| {{ ui.set_min_size({size}); ui.centered_and_justified(|ui| ui.label(\"{text}\")); }}){frame};",
                    c[0],
                    c[1],
                    c[2],
                    c[3],
                    size = size_expr(w),
                    frame = response_tooltip("response", &tip),
                ))
            }
            WidgetKind::Group => {
                let title = if p.text.is_empty() {
                    String::new()
                } else {
                    format!("ui.strong({}); ui.separator();", styled(""))
                };
                let layout = if p.horizontal {
                    "horizontal"
                } else {
                    "vertical"
                };
                let frame = response_tooltip("response", &tip);
                // The size of the content of the frame: on a filled axis all the frame has, which
                // is the room of the group less its margins.
                let inner = |filled: bool, axis: &str, value: f32| {
                    if filled {
                        format!("ui.available_{axis}()")
                    } else {
                        coord(value.max(0.0))
                    }
                };
                let inset = w.content_inset();
                let content_size = format!(
                    "egui::vec2({},{})",
                    inner(p.fill_width, "width", width - 2.0 * inset.x),
                    inner(p.fill_height, "height", height - 2.0 * inset.y),
                );
                match children {
                    None => Body::Block(format!(
                        "egui::Frame::group(ui.style()).show(ui, |ui| {{ ui.set_min_size(egui::vec2({},{})); ui.{layout}(|ui| {{ {title}{}/* group contents */ }}); }}){frame};",
                        if p.fill_width {
                            "ui.available_width()".to_owned()
                        } else {
                            format!("{:.1}", width - 12.0)
                        },
                        if p.fill_height {
                            "ui.available_height()".to_owned()
                        } else {
                            format!("{:.1}", height - 12.0)
                        },
                        if title.is_empty() { "" } else { " " },
                    )),
                    Some(children) if children.flow => {
                        // The frame takes the layout of the container the group is in, so the
                        // content gets a layout of its own, as in the placeholder above. The
                        // title and the separator are part of it: a row when `horizontal`.
                        // Placed by rect, the group is as large as its rect; in a flow it is as
                        // large as its content unless the size is not the default.
                        let min_size = if flow && has_default_size(w) {
                            String::new()
                        } else {
                            format!("ui.set_min_size({content_size});\n")
                        };
                        let title = if title.is_empty() {
                            String::new()
                        } else {
                            format!("{title}\n")
                        };
                        let content = closure_block(
                            &format!("ui.{layout}(|ui| {{"),
                            &format!("{title}{}", children.code),
                            "});",
                        );
                        Body::Block(closure_block(
                            "egui::Frame::group(ui.style()).show(ui, |ui| {",
                            &format!("{min_size}{content}"),
                            &format!("}}){frame};"),
                        ))
                    }
                    Some(children) => {
                        // The layout of the group arranges its title and the separator below
                        // it, and nothing else. The children are placed by rect and must not
                        // run inside a horizontal layout: a scope in it would inherit the
                        // centred cross alignment and put an unsized child (a label) in the
                        // middle of its rect. A vertical layout is the frame's own.
                        let title = match (title.is_empty(), p.horizontal) {
                            (true, _) => String::new(),
                            (false, false) => format!("{title}\n"),
                            (false, true) => format!(
                                "{}\n",
                                closure_inline_or_block("ui.horizontal(|ui| {", &title, "});")
                            ),
                        };
                        // The frame is as large as the widget: its content plus the margin on
                        // both sides, which is what puts the content origin at the inset. The
                        // room of the children is read before the title takes its place.
                        let content = format!(
                            "ui.set_min_size({content_size});\n{}{title}{}",
                            children.origin, children.code,
                        );
                        Body::Block(closure_block(
                            "egui::Frame::group(ui.style()).show(ui, |ui| {",
                            &content,
                            &format!("}}){frame};"),
                        ))
                    }
                }
            }
            WidgetKind::ScrollBox => {
                let (bind, overlay) = scroll_area_tooltip(&tip);
                // In a flow the scroll area has a maximum size only when its size is not the
                // default.
                let max_size = if flow && has_default_size(w) {
                    String::new()
                } else {
                    let slack = |filled: bool, axis: &str, value: f32| {
                        if filled {
                            format!("ui.available_{axis}() - 4.0")
                        } else {
                            format!("{:.1}", value - 4.0)
                        }
                    };
                    format!(
                        ".max_width({}).max_height({})",
                        slack(p.fill_width, "width", width),
                        slack(p.fill_height, "height", height),
                    )
                };
                let open = format!(
                    "{bind}egui::ScrollArea::both().id_salt((\"scroll_box\", {id})){max_size}.auto_shrink([false,false]).show(ui, |ui| {{",
                );
                match children {
                    None => Body::Block(format!("{open} ui.label(\"{text}\"); }});{overlay}")),
                    Some(children) if children.flow => Body::Block(closure_block(
                        &open,
                        &children.code,
                        &format!("}});{overlay}"),
                    )),
                    // The scroll area scrolls over what its content allocates: the extent of the
                    // children, wherever their widgets end up using less.
                    Some(children) => Body::Block(closure_block(
                        &open,
                        &format!(
                            "{}ui.set_min_size(egui::vec2({},{}));\n{}",
                            children.origin,
                            coord(children.extent.x),
                            coord(children.extent.y),
                            children.code
                        ),
                        &format!("}});{overlay}"),
                    )),
                }
            }
            // Every tab gets the tooltip.
            WidgetKind::TabBar => {
                let tabs: String = p
                    .items
                    .iter()
                    .enumerate()
                    .map(|(i, tab)| {
                        format!(
                            "ui.selectable_value(&mut state.{field}, {i}, \"{}\"){tip}; ",
                            lit(tab)
                        )
                    })
                    .collect();
                Body::Block(format!("ui.horizontal(|ui| {{ {tabs}}});"))
            }
            // Every column's label gets the tooltip.
            WidgetKind::Columns => Body::Block(format!(
                "ui.columns({}, |columns| {{ for col in columns.iter_mut() {{ col.label(\"{text}\"){tip}; }} }});",
                p.columns.max(1),
            )),
            WidgetKind::Window => Body::Window {
                contents: match children {
                    None => "/* window contents */".to_owned(),
                    Some(children) if children.flow => children.code.clone(),
                    Some(children) => format!("{}{}", children.origin, children.code),
                },
            },
            // One egui call around the children; the tooltip props are not applied (see the
            // module docs).
            WidgetKind::Horizontal
            | WidgetKind::Vertical
            | WidgetKind::HorizontalWrapped
            | WidgetKind::RightToLeft
            | WidgetKind::Grid => {
                let open = match w.kind {
                    WidgetKind::Horizontal => "ui.horizontal(|ui| {".to_owned(),
                    WidgetKind::Vertical => "ui.vertical(|ui| {".to_owned(),
                    WidgetKind::HorizontalWrapped => "ui.horizontal_wrapped(|ui| {".to_owned(),
                    WidgetKind::RightToLeft => {
                        "ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {"
                            .to_owned()
                    }
                    _ => format!(
                        "egui::Grid::new(\"grid_{id}\").num_columns({}).striped({}).show(ui, |ui| {{",
                        p.columns.max(1),
                        p.striped
                    ),
                };
                let contents = match children {
                    Some(children) => children.code.clone(),
                    None => format!("/* {} contents */", w.kind.display_name().to_lowercase()),
                };
                Body::Block(closure_inline_or_block(&open, &contents, "});"))
            }
        }
    }
}

/// A node of the Tree widget's `items`, where two leading spaces mean one level of nesting.
#[derive(Clone)]
struct TreeNode {
    label: String,
    children: Vec<TreeNode>,
}

fn parse_nodes(lines: &[String]) -> Vec<TreeNode> {
    let items: Vec<(usize, String)> = lines
        .iter()
        .map(|s| {
            let indent = s.chars().take_while(|c| *c == ' ').count() / 2;
            (indent, s.trim().to_string())
        })
        .filter(|(_, s)| !s.is_empty())
        .collect();

    fn build<I: Iterator<Item = (usize, String)>>(
        it: &mut std::iter::Peekable<I>,
        level: usize,
    ) -> Vec<TreeNode> {
        let mut out = Vec::new();
        while let Some((ind, _)) = it.peek().cloned() {
            if ind != level {
                break;
            }
            let (_, label) = it.next().unwrap();
            let children = build(it, level + 1);
            out.push(TreeNode { label, children });
        }
        out
    }

    let mut it = items.into_iter().peekable();
    build(&mut it, 0)
}

/// The `vec![GenTreeNode { .. }, ..]` literal of a node list.
fn nodes_to_literal(nodes: &[TreeNode]) -> String {
    fn one(n: &TreeNode) -> String {
        let kids = if n.children.is_empty() {
            "vec![]".to_string()
        } else {
            format!(
                "vec![{}]",
                n.children.iter().map(one).collect::<Vec<_>>().join(", ")
            )
        };
        format!(
            "GenTreeNode {{ label: \"{}\".to_string(), children: {} }}",
            lit(&n.label),
            kids
        )
    }
    format!(
        "vec![{}]",
        nodes.iter().map(one).collect::<Vec<_>>().join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::WidgetId;
    use egui::pos2;

    /// One widget of every kind, spread across dock areas, with two panels enabled. Every
    /// fourth widget has a tooltip and every fifth is disabled, so the snapshots show both.
    fn fixture_project() -> Project {
        let areas = [
            DockArea::Free,
            DockArea::Top,
            DockArea::Bottom,
            DockArea::Left,
            DockArea::Right,
            DockArea::Center,
        ];
        let mut kinds: Vec<WidgetKind> = WidgetKind::all().to_vec();
        kinds.push(WidgetKind::MenuButton);
        let mut project = Project::default();
        for (i, k) in kinds.iter().enumerate() {
            let id = WidgetId::new(i as u64 + 1);
            let mut props = k.default_props();
            if i % 4 == 0 {
                props.tooltip = format!("Tip {id}");
            }
            if i % 5 == 1 {
                props.enabled = false;
                props.disabled_tooltip = format!("Off {id}");
            }
            let mut size = k.default_size();
            match k {
                // Text styling, one prop combination per kind.
                WidgetKind::Label => {
                    props.text_color = Some([200, 30, 30, 255]);
                    props.italics = true;
                }
                WidgetKind::Heading => {
                    props.strong = true;
                    props.text_size = Some(28.0);
                }
                WidgetKind::Small => props.weak = true,
                WidgetKind::Button => props.text_color = Some([0, 128, 0, 200]),
                WidgetKind::Checkbox => props.weak = true,
                WidgetKind::CollapsingHeader => props.italics = true,
                WidgetKind::Group => props.text_size = Some(18.5),
                // Number formats.
                WidgetKind::Slider => {
                    props.logarithmic = true;
                    props.min = 0.1;
                    props.max = 1000.0;
                    props.decimals = Some(1);
                    props.step = Some(0.5);
                    props.prefix = "~".into();
                    props.suffix = " ms".into();
                }
                WidgetKind::DragValue => {
                    props.speed = 0.25;
                    props.decimals = Some(2);
                    props.prefix = "x".into();
                    props.suffix = " mm".into();
                }
                WidgetKind::Spinner => props.text = "Loading".into(),
                WidgetKind::Separator => size = egui::vec2(8.0, 120.0),
                _ => {}
            }
            project.widgets.push(Widget {
                id,
                kind: *k,
                pos: pos2(10.0 + i as f32, 20.0),
                size,
                z: id.as_z(),
                area: areas[i % 6],
                props,
                parent: None,
                name: None,
            });
        }
        project.panel_top_enabled = true;
        project.panel_left_enabled = true;
        project
    }

    /// A project with a single widget of `kind`, shaped by `edit`.
    fn project_with(kind: WidgetKind, edit: impl FnOnce(&mut Widget)) -> Project {
        let mut widget = Widget {
            id: WidgetId::new(7),
            kind,
            pos: pos2(10.0, 20.0),
            size: kind.default_size(),
            z: 7,
            area: DockArea::Free,
            props: kind.default_props(),
            parent: None,
            name: None,
        };
        edit(&mut widget);
        Project {
            widgets: vec![widget],
            ..Project::default()
        }
    }

    fn gen_with(format: CodeGenFormat, comments: bool) -> String {
        generate(&fixture_project(), &CodegenOptions { format, comments })
    }

    fn single_file(project: &Project) -> String {
        generate(
            project,
            &CodegenOptions {
                format: CodeGenFormat::SingleFile,
                comments: false,
            },
        )
    }

    /// The first line of `code` that contains `needle`, trimmed.
    fn line_with<'a>(code: &'a str, needle: &str) -> &'a str {
        code.lines()
            .find(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("no line contains {needle:?} in:\n{code}"))
            .trim()
    }

    /// Compares `actual` with `src/codegen_snapshots/<name>`. Run the tests with
    /// `UPDATE_SNAPSHOTS=1` to rewrite the snapshots, then review the diff.
    fn assert_snapshot(name: &str, actual: &str) {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join("codegen_snapshots")
            .join(name);
        if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
            std::fs::write(&path, actual).unwrap();
            return;
        }
        // Snapshots may be checked out with CRLF line endings (Windows `core.autocrlf`).
        let expected = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
            .replace("\r\n", "\n");
        if actual != expected {
            let line = actual
                .lines()
                .zip(expected.lines())
                .position(|(a, e)| a != e)
                .unwrap_or_else(|| actual.lines().count().min(expected.lines().count()));
            panic!(
                "{name} differs from the generated code at line {}:\n  generated: {}\n  snapshot:  {}\n\
                 Rerun with UPDATE_SNAPSHOTS=1 to rewrite the snapshots, then review the diff.",
                line + 1,
                actual.lines().nth(line).unwrap_or("<end of output>"),
                expected.lines().nth(line).unwrap_or("<end of file>"),
            );
        }
    }

    #[test]
    fn single_file_matches_snapshot() {
        assert_snapshot(
            "single_file.txt",
            &gen_with(CodeGenFormat::SingleFile, true),
        );
    }

    #[test]
    fn single_file_without_comments_matches_snapshot() {
        assert_snapshot(
            "single_file_no_comments.txt",
            &gen_with(CodeGenFormat::SingleFile, false),
        );
    }

    #[test]
    fn separate_files_matches_snapshot() {
        assert_snapshot(
            "separate_files.txt",
            &gen_with(CodeGenFormat::SeparateFiles, true),
        );
    }

    #[test]
    fn ui_only_matches_snapshot() {
        assert_snapshot("ui_only.txt", &gen_with(CodeGenFormat::UiOnly, true));
    }

    #[test]
    fn tab_bar_and_window_declare_their_state() {
        let tabs = single_file(&project_with(WidgetKind::TabBar, |w| w.props.selected = 2));
        assert!(tabs.contains("    tab_7: usize,\n"), "{tabs}");
        assert!(tabs.contains("            tab_7: 2,\n"), "{tabs}");
        assert!(tabs.contains("ui.selectable_value(&mut state.tab_7, 2, \"Tab 3\");"));

        // A selection past the last tab is kept inside the list.
        let past = single_file(&project_with(WidgetKind::TabBar, |w| w.props.selected = 9));
        assert!(past.contains("            tab_7: 2,\n"), "{past}");

        let window = single_file(&project_with(WidgetKind::Window, |_| {}));
        assert!(window.contains("    window_7_open: bool,\n"), "{window}");
        assert!(
            window.contains("            window_7_open: true,\n"),
            "{window}"
        );
        assert!(window.contains(".open(&mut state.window_7_open)"));
    }

    #[test]
    fn tooltip_generates_on_hover_text() {
        let tip = |w: &mut Widget| w.props.tooltip = "Say \"hi\"\nnow".into();
        let button = single_file(&project_with(WidgetKind::Button, tip));
        assert!(
            button.contains(
                "ui.add_sized(egui::vec2(160.0,32.0), egui::Button::new(\"Button\")).on_hover_text(\"Say \\\"hi\\\"\\nnow\");"
            ),
            "{button}"
        );
        // A shorthand widget keeps its shorthand.
        let label = single_file(&project_with(WidgetKind::Label, tip));
        assert!(
            label.contains("ui.label(\"Label\").on_hover_text(\"Say \\\"hi\\\"\\nnow\");"),
            "{label}"
        );
        // A window decorates the response of `show`.
        let window = single_file(&project_with(WidgetKind::Window, tip));
        assert!(
            window.contains("if let Some(window) = egui::Window::new(\"Window Title\")"),
            "{window}"
        );
        assert!(
            window.contains("window.response.on_hover_text(\"Say"),
            "{window}"
        );
        // No tooltip, no call.
        let plain = single_file(&project_with(WidgetKind::Button, |_| {}));
        assert!(!plain.contains("on_hover_text"), "{plain}");
    }

    /// egui hovers a scope only while no interactive widget is under the pointer, so a tooltip on
    /// the response of a scope around a block never shows over its controls: every block kind
    /// puts it on the response of its own control.
    #[test]
    fn block_tooltips_go_on_the_interactive_control() {
        let tip = |w: &mut Widget| w.props.tooltip = "tip".into();
        let generated = |kind: WidgetKind| single_file(&project_with(kind, tip));
        // (kind, the code that must be in the output, how often)
        let cases: [(WidgetKind, &str, usize); 14] = [
            (
                WidgetKind::ComboBox,
                "}).response.on_hover_text(\"tip\");",
                1,
            ),
            (
                WidgetKind::MenuButton,
                "}).response.on_hover_text(\"tip\");",
                1,
            ),
            (
                WidgetKind::RadioGroup,
                "egui::RadioButton::new(state.sel_7 == i, it)).on_hover_text(\"tip\").clicked()",
                1,
            ),
            (
                WidgetKind::CollapsingHeader,
                "}).header_response.on_hover_text(\"tip\");",
                1,
            ),
            (
                WidgetKind::DatePicker,
                ".id_salt(\"date_picker_7\")).on_hover_text(\"tip\");",
                1,
            ),
            (
                WidgetKind::ColorPicker,
                "egui::color_picker::Alpha::OnlyBlend).on_hover_text(\"tip\");",
                1,
            ),
            (
                WidgetKind::DragValue,
                "ui.add(egui::DragValue::new(&mut state.drag_7).range(0.000..=100.000)).on_hover_text(\"tip\");",
                1,
            ),
            (WidgetKind::TabBar, "\").on_hover_text(\"tip\"); ", 3),
            (
                WidgetKind::Code,
                ".desired_rows(8)).on_hover_text(\"tip\");",
                1,
            ),
            (
                WidgetKind::Columns,
                "col.label(\"Column content\").on_hover_text(\"tip\");",
                1,
            ),
            (
                WidgetKind::Group,
                "/* group contents */ }); }).response.on_hover_text(\"tip\");",
                1,
            ),
            (
                WidgetKind::Placeholder,
                "ui.label(\"Placeholder\")); }).response.on_hover_text(\"tip\");",
                1,
            ),
            (
                WidgetKind::Tree,
                "let scroll = egui::ScrollArea::vertical()",
                1,
            ),
            (
                WidgetKind::ScrollBox,
                "let scroll = egui::ScrollArea::both()",
                1,
            ),
        ];
        for (kind, expected, count) in cases {
            let code = generated(kind);
            assert_eq!(code.matches(expected).count(), count, "{kind:?}\n{code}");
            // The tooltip is not on a scope around the block ...
            assert!(!code.contains("ui.scope(|ui|"), "{kind:?}\n{code}");
            // ... and not on the label beside a labelled control.
            assert!(
                !code.contains("ui.label(\"Value\").on_hover_text"),
                "{kind:?}"
            );
            assert!(
                !code.contains("ui.label(\"Color\").on_hover_text"),
                "{kind:?}"
            );
            assert!(
                !code.contains("ui.label(\"Pick a date\").on_hover_text"),
                "{kind:?}"
            );
        }
        // A scroll area has no response: a hover-only widget over its visible area, registered
        // after the content, carries the tooltip.
        for kind in [WidgetKind::Tree, WidgetKind::ScrollBox] {
            let code = generated(kind);
            assert!(
                code.contains(
                    "ui.interact(scroll.inner_rect, scroll.id.with(\"tooltip\"), egui::Sense::hover()).on_hover_text(\"tip\");"
                ),
                "{kind:?}\n{code}"
            );
            // Without a tooltip the scroll area is left as it was.
            let plain = single_file(&project_with(kind, |_| {}));
            assert!(
                !plain.contains("scroll.inner_rect") && !plain.contains("let scroll"),
                "{kind:?}\n{plain}"
            );
        }
    }

    #[test]
    fn disabled_widgets_use_add_enabled() {
        let off = |w: &mut Widget| w.props.enabled = false;
        // A widget value goes through `add_enabled`; a sized one keeps its size.
        let check = single_file(&project_with(WidgetKind::Checkbox, off));
        assert!(
            check.contains(
                "ui.add_enabled(false, egui::Checkbox::new(&mut state.checked_7, \"Checkbox\"));"
            ),
            "{check}"
        );
        let slider = single_file(&project_with(WidgetKind::Slider, off));
        assert!(
            slider.contains("ui.add_sized(egui::vec2(220.0,24.0), |ui: &mut egui::Ui| ui.add_enabled(false, egui::Slider::new(&mut state.value_7, 0.000..=100.000).text(\"Value\")));"),
            "{slider}"
        );
        // A clickable widget still reacts to clicks.
        let selectable = single_file(&project_with(WidgetKind::SelectableLabel, off));
        assert!(
            selectable.contains("if ui.add_enabled(false, egui::Button::selectable(state.sel_7, \"Selectable\")).clicked() { state.sel_7 = !state.sel_7; }"),
            "{selectable}"
        );
        // Compound kinds and containers are disabled as a whole.
        for kind in [
            WidgetKind::ComboBox,
            WidgetKind::MenuButton,
            WidgetKind::RadioGroup,
            WidgetKind::CollapsingHeader,
            WidgetKind::DatePicker,
            WidgetKind::ColorPicker,
            WidgetKind::Group,
            WidgetKind::ScrollBox,
            WidgetKind::Window,
        ] {
            let code = single_file(&project_with(kind, off));
            assert!(
                code.contains("ui.add_enabled_ui(false, |ui| {"),
                "{kind:?}\n{code}"
            );
            assert!(!code.contains("ui.add_enabled(false"), "{kind:?}\n{code}");
        }
        // Disabled and tooltip together: the tooltip stays on the control, inside the disabled
        // scope; egui then shows it only through `on_disabled_hover_text`, as for widget values.
        let both = single_file(&project_with(WidgetKind::Group, |w| {
            off(w);
            w.props.tooltip = "tip".into();
        }));
        let open = both
            .find("ui.add_enabled_ui(false, |ui| {")
            .expect("disabled scope");
        let tooltip = both.find(".on_hover_text(\"tip\")").expect("tooltip");
        assert!(open < tooltip, "{both}");
        assert!(
            both.contains("}).response.on_hover_text(\"tip\"); });"),
            "{both}"
        );
    }

    #[test]
    fn enabled_widgets_generate_no_extra_code() {
        for kind in WidgetKind::all() {
            let code = single_file(&project_with(*kind, |_| {}));
            assert!(!code.contains("add_enabled"), "{kind:?}\n{code}");
            assert!(!code.contains("on_hover_text"), "{kind:?}\n{code}");
            assert!(!code.contains("ui.scope(|ui|"), "{kind:?}\n{code}");
        }
    }

    #[test]
    fn text_inputs_keep_their_value_apart_from_the_hint() {
        for (kind, field, constructor) in [
            (WidgetKind::TextEdit, "text_7", "singleline"),
            (WidgetKind::Password, "pass_7", "singleline"),
            (WidgetKind::TextArea, "textarea_7", "multiline"),
        ] {
            let set = |w: &mut Widget| {
                w.props.text = "value".into();
                w.props.hint = "Type \"here\"".into();
            };
            let with_hint = single_file(&project_with(kind, set));
            assert!(
                with_hint.contains(&format!("            {field}: \"value\".to_owned(),\n")),
                "{kind:?}\n{with_hint}"
            );
            let edit = line_with(&with_hint, &format!("TextEdit::{constructor}"));
            assert!(
                edit.contains(".hint_text(\"Type \\\"here\\\"\")"),
                "{kind:?}\n{edit}"
            );
            assert!(!edit.contains("\"value\""), "{kind:?}\n{edit}");

            let no_hint = single_file(&project_with(kind, |w| {
                w.props.text = "value".into();
                w.props.hint.clear();
            }));
            assert!(!no_hint.contains("hint_text"), "{kind:?}\n{no_hint}");
        }
        // A TextEdit with only a hint starts empty.
        let hint_only = single_file(&project_with(WidgetKind::TextEdit, |_| {}));
        assert!(hint_only.contains("            text_7: \"\".to_owned(),\n"));
        assert!(hint_only.contains(".hint_text(\"Type here\")"));
    }

    #[test]
    fn drag_value_uses_prefix_suffix_and_an_optional_label() {
        let set = |w: &mut Widget| {
            w.props.prefix = "~".into();
            w.props.suffix = " ms".into();
        };
        let labelled = single_file(&project_with(WidgetKind::DragValue, set));
        let line = line_with(&labelled, "DragValue::new");
        assert!(line.contains("ui.label(\"Value\");"), "{line}");
        assert!(
            line.contains(".range(0.000..=100.000).prefix(\"~\").suffix(\" ms\")"),
            "{line}"
        );

        // An empty label is omitted: the value is a widget of its own.
        let bare = single_file(&project_with(WidgetKind::DragValue, |w| {
            set(w);
            w.props.text.clear();
        }));
        let line = line_with(&bare, "DragValue::new");
        assert!(!line.contains("ui.label"), "{line}");
        assert!(!line.contains("horizontal"), "{line}");
        assert!(
            line.contains("ui.add(egui::DragValue::new(&mut state.drag_7)"),
            "{line}"
        );

        // Without prefix and suffix the calls are left out.
        let plain = single_file(&project_with(WidgetKind::DragValue, |_| {}));
        assert!(
            !plain.contains(".prefix(") && !plain.contains(".suffix("),
            "{plain}"
        );
    }

    #[test]
    fn disabled_tooltip_generates_on_disabled_hover_text() {
        let both = |w: &mut Widget| {
            w.props.enabled = false;
            w.props.tooltip = "on".into();
            w.props.disabled_tooltip = "off \"x\"".into();
        };
        // A widget value: both calls on the response of `add`.
        let button = single_file(&project_with(WidgetKind::Button, both));
        assert!(
            button.contains(").on_hover_text(\"on\").on_disabled_hover_text(\"off \\\"x\\\"\");"),
            "{button}"
        );
        // A shorthand and a clickable widget keep their shape.
        let label = single_file(&project_with(WidgetKind::Label, |w| {
            w.props.disabled_tooltip = "off".into();
        }));
        assert!(
            label.contains("ui.label(\"Label\").on_disabled_hover_text(\"off\");"),
            "{label}"
        );
        let selectable = single_file(&project_with(WidgetKind::SelectableLabel, both));
        assert!(
            selectable.contains(
                ").on_hover_text(\"on\").on_disabled_hover_text(\"off \\\"x\\\"\").clicked()"
            ),
            "{selectable}"
        );
        // A block: on the control, inside the disabled scope.
        let combo = single_file(&project_with(WidgetKind::ComboBox, both));
        assert!(
            combo.contains("}).response.on_hover_text(\"on\").on_disabled_hover_text(\"off"),
            "{combo}"
        );
        let open = combo
            .find("ui.add_enabled_ui(false")
            .expect("disabled scope");
        assert!(
            open < combo.find("on_disabled_hover_text").unwrap(),
            "{combo}"
        );
        // A window's response is never disabled: its disabled tooltip replaces the tooltip.
        let window = single_file(&project_with(WidgetKind::Window, both));
        assert!(
            window.contains("window.response.on_hover_text(\"off"),
            "{window}"
        );
        assert!(!window.contains("on_disabled_hover_text"), "{window}");
        // Nothing set, nothing generated.
        let plain = single_file(&project_with(WidgetKind::Button, |_| {}));
        assert!(!plain.contains("on_disabled_hover_text"), "{plain}");
    }

    #[test]
    fn text_kinds_use_rich_text_only_when_styled() {
        let styled = |w: &mut Widget| {
            w.props.text_color = Some([1, 2, 3, 4]);
            w.props.text_size = Some(13.0);
            w.props.weak = true;
            w.props.strong = true;
            w.props.italics = true;
        };
        let rich = "egui::RichText::new(\"TEXT\").color(egui::Color32::from_rgba_unmultiplied(1, 2, 3, 4)).size(13.0).weak().strong().italics()";
        // (kind, the text the kind shows, the code that must be in the output)
        let cases = [
            (WidgetKind::Label, "Label", "ui.label(RICH)"),
            (WidgetKind::Heading, "Heading", "ui.heading(RICH)"),
            (WidgetKind::Small, "Small text", "ui.small(RICH)"),
            (WidgetKind::Monospace, "code_value", "ui.monospace(RICH)"),
            (WidgetKind::Button, "Button", "egui::Button::new(RICH)"),
            (
                WidgetKind::Checkbox,
                "Checkbox",
                "ui.checkbox(&mut state.checked_7, RICH)",
            ),
            (
                WidgetKind::SelectableLabel,
                "Selectable",
                "egui::Button::selectable(state.sel_7, RICH)",
            ),
            (WidgetKind::Link, "Link text", "egui::Link::new(RICH)"),
            (
                WidgetKind::CollapsingHeader,
                "Section",
                "egui::CollapsingHeader::new(RICH)",
            ),
            (WidgetKind::Group, "Group", "ui.strong(RICH)"),
        ];
        for (kind, text, expected) in cases {
            let rich = rich.replace("TEXT", text);
            let code = single_file(&project_with(kind, styled));
            assert!(
                code.contains(&expected.replace("RICH", &rich)),
                "{kind:?}\n{code}"
            );
            // Unset, the text stays a plain string (or the kind's own style).
            let plain = single_file(&project_with(kind, |_| {}));
            assert!(
                !plain.contains(".weak()")
                    && !plain.contains(".italics()")
                    && !plain.contains(".color(egui")
                    && !plain.contains(".size(13.0)")
                    && !plain.contains(".strong().")
                    && !plain.contains("RichText::new(\"Label"),
                "{kind:?}\n{plain}"
            );
        }
        // Where the kind has no shorthand to apply its own style (a disabled widget), the style
        // comes first in the `RichText`.
        let heading = single_file(&project_with(WidgetKind::Heading, |w| {
            styled(w);
            w.props.enabled = false;
        }));
        assert!(
            heading.contains("egui::Label::new(egui::RichText::new(\"Heading\").heading().color("),
            "{heading}"
        );
        let image_button = single_file(&project_with(WidgetKind::ImageTextButton, |w| {
            w.props.italics = true;
        }));
        assert!(
            image_button.contains("egui::Button::new(egui::RichText::new(format!(\"{}  {}\", "),
            "{image_button}"
        );
        // Only the listed kinds are styled.
        let hyperlink = single_file(&project_with(WidgetKind::Hyperlink, styled));
        assert!(!hyperlink.contains("RichText"), "{hyperlink}");
    }

    #[test]
    fn slider_and_drag_value_use_number_formats() {
        let slider = single_file(&project_with(WidgetKind::Slider, |w| {
            w.props.logarithmic = true;
            w.props.decimals = Some(1);
            w.props.step = Some(0.5);
            w.props.prefix = "~".into();
            w.props.suffix = " ms".into();
        }));
        assert!(
            slider.contains("egui::Slider::new(&mut state.value_7, 0.000..=100.000).logarithmic(true).step_by(0.5).prefix(\"~\").suffix(\" ms\").fixed_decimals(1).text(\"Value\")"),
            "{slider}"
        );
        // A whole step is still a float literal.
        let whole = single_file(&project_with(WidgetKind::Slider, |w| {
            w.props.step = Some(5.0)
        }));
        assert!(whole.contains(".step_by(5.0)"), "{whole}");
        let plain = single_file(&project_with(WidgetKind::Slider, |_| {}));
        for call in [
            "logarithmic",
            "step_by",
            "prefix",
            "suffix",
            "fixed_decimals",
        ] {
            assert!(!plain.contains(call), "{call}\n{plain}");
        }

        let drag = single_file(&project_with(WidgetKind::DragValue, |w| {
            w.props.speed = 0.25;
            w.props.decimals = Some(0);
            w.props.suffix = " mm".into();
        }));
        assert!(
            drag.contains(".range(0.000..=100.000).speed(0.25).suffix(\" mm\").fixed_decimals(0)"),
            "{drag}"
        );
        // The default speed and the Slider-only props are left out.
        let default_speed = single_file(&project_with(WidgetKind::DragValue, |w| {
            w.props.logarithmic = true;
            w.props.step = Some(2.0);
        }));
        for call in ["speed", "logarithmic", "step_by", "fixed_decimals"] {
            assert!(!default_speed.contains(call), "{call}\n{default_speed}");
        }

        // The angle selector keeps its degree suffix and the Slider-only props stay out.
        let angle = single_file(&project_with(WidgetKind::AngleSelector, |w| {
            w.props.suffix = "ignored".into();
            w.props.logarithmic = true;
        }));
        assert!(
            angle.contains(".suffix(\"°\").text(\"Angle (deg)\")"),
            "{angle}"
        );
        assert!(
            !angle.contains("ignored") && !angle.contains("logarithmic"),
            "{angle}"
        );
    }

    #[test]
    fn separator_orientation_and_spinner_label() {
        let tall = single_file(&project_with(WidgetKind::Separator, |w| {
            w.size = egui::vec2(8.0, 120.0);
        }));
        assert!(
            tall.contains("ui.add(egui::Separator::default().vertical());"),
            "{tall}"
        );
        for size in [egui::vec2(220.0, 8.0), egui::vec2(20.0, 20.0)] {
            let flat = single_file(&project_with(WidgetKind::Separator, |w| w.size = size));
            assert!(flat.contains("ui.separator();"), "{flat}");
            assert!(!flat.contains("vertical"), "{flat}");
        }

        let plain = single_file(&project_with(WidgetKind::Spinner, |_| {}));
        assert!(plain.contains("ui.add(egui::Spinner::new());"), "{plain}");
        assert!(!plain.contains("horizontal"), "{plain}");
        let labelled = single_file(&project_with(WidgetKind::Spinner, |w| {
            w.props.text = "Loading".into();
            w.props.tooltip = "tip".into();
        }));
        assert!(
            labelled.contains(
                "ui.horizontal(|ui| { ui.add(egui::Spinner::new()).on_hover_text(\"tip\"); ui.label(\"Loading\"); });"
            ),
            "{labelled}"
        );
    }

    #[test]
    fn ui_only_is_self_contained() {
        let project = fixture_project();
        let code = generate(
            &project,
            &CodegenOptions {
                format: CodeGenFormat::UiOnly,
                comments: false,
            },
        );
        assert!(code.contains("struct GeneratedState {"), "{code}");
        assert!(code.contains("impl Default for GeneratedState {"), "{code}");
        assert!(code.contains("fn generated_ui("), "{code}");
        assert!(code.contains("struct GenTreeNode"), "{code}");
        assert!(
            code.contains("egui_extras::DatePickerButton::new("),
            "{code}"
        );
        assert!(code.contains("chrono::NaiveDate"), "{code}");
        // Nothing relies on an import the output does not carry.
        for line in code.lines() {
            assert!(!line.trim_start().starts_with("use "), "{line}");
        }
        assert_eq!(
            code.matches("NaiveDate").count(),
            code.matches("chrono::NaiveDate").count(),
            "{code}"
        );
        assert_eq!(
            code.matches("DatePickerButton").count(),
            code.matches("egui_extras::DatePickerButton").count(),
            "{code}"
        );
        assert!(!code.contains("eframe::Result"), "{code}");
        // The deprecated constructor is gone everywhere.
        for format in [
            CodeGenFormat::SingleFile,
            CodeGenFormat::SeparateFiles,
            CodeGenFormat::UiOnly,
        ] {
            let code = generate(
                &project,
                &CodegenOptions {
                    format,
                    comments: true,
                },
            );
            assert!(code.contains("ComboBox::from_id_salt("), "{format:?}");
            assert!(!code.contains("from_id_source"), "{format:?}");
        }
    }

    #[test]
    fn text_is_escaped_to_one_line() {
        let code = single_file(&project_with(WidgetKind::Label, |w| {
            w.props.text = "a\"b\\c\nd\te\r{}".into();
        }));
        assert!(
            code.contains("ui.label(\"a\\\"b\\\\c\\nd\\te\\r{}\");"),
            "{code}"
        );
    }

    #[test]
    fn date_picker_has_a_valid_id_salt() {
        let code = single_file(&project_with(WidgetKind::DatePicker, |_| {}));
        assert!(code.contains(".id_salt(\"date_picker_7\")"), "{code}");
        assert!(!code.contains("format!(\"date_picker"), "{code}");
    }

    /// A widget of `kind` at `pos` in the Free area, nested in `parent`. A container places its
    /// children absolutely (`flow` off); see `flow_at` for a flow.
    fn widget_at(id: u64, kind: WidgetKind, pos: (f32, f32), parent: Option<u64>) -> Widget {
        let mut props = kind.default_props();
        props.flow = false;
        Widget {
            id: WidgetId::new(id),
            kind,
            pos: pos2(pos.0, pos.1),
            size: kind.default_size(),
            z: id as i32,
            area: DockArea::Free,
            props,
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

    /// A Group with a Label and a CollapsingHeader (with a Button), a Window with a ScrollBox
    /// (with a Label), and a disabled Group with a Checkbox.
    fn nested_fixture() -> Project {
        use WidgetKind::*;
        let mut tooltip = widget_at(1, Group, (20.0, 20.0), None);
        tooltip.props.tooltip = "Outer".into();
        tooltip.size = egui::vec2(300.0, 200.0);
        let mut header = widget_at(3, CollapsingHeader, (40.0, 90.0), Some(1));
        header.size = egui::vec2(250.0, 110.0);
        let mut window = widget_at(5, Window, (400.0, 30.0), None);
        window.props.tooltip = "A window".into();
        let mut scroll = widget_at(6, ScrollBox, (420.0, 90.0), Some(5));
        scroll.size = egui::vec2(180.0, 80.0);
        let mut off = widget_at(8, Group, (20.0, 260.0), None);
        off.props.enabled = false;
        project_of(vec![
            tooltip,
            widget_at(2, Label, (35.0, 60.0), Some(1)),
            header,
            widget_at(4, Button, (70.0, 140.0), Some(3)),
            window,
            scroll,
            widget_at(7, Label, (430.0, 100.0), Some(6)),
            off,
            widget_at(9, Checkbox, (35.0, 300.0), Some(8)),
        ])
    }

    #[test]
    fn nested_project_matches_snapshot() {
        let code = single_file(&nested_fixture());
        assert_snapshot("nested_single_file.txt", &code);
    }

    /// The arguments of the `Rect::from_min_size(..)` of the widget with the given id in `code`:
    /// where it is placed and how large.
    fn rect_of(code: &str, id: u64) -> String {
        let at = code
            .find(&format!("ui.push_id((\"widget\", {id}), |ui| {{"))
            .unwrap_or_else(|| {
                panic!(
                    "widget {id} is not in:
{code}"
                )
            });
        let rest = &code[at..];
        let from = rest.find("Rect::from_min_size(").unwrap() + "Rect::from_min_size(".len();
        let rest = &rest[from..];
        // The size is the last `vec2(..)`; `)))` closes it, `from_min_size` and `max_rect`.
        rest[..rest.find(")))").unwrap() + 1].to_owned()
    }

    #[test]
    fn children_are_placed_from_the_content_origin_of_their_container() {
        // (container kind, its content inset)
        for (kind, inset) in [
            (WidgetKind::Group, (7.0, 7.0)),
            (WidgetKind::CollapsingHeader, (18.0, 21.0)),
            (WidgetKind::Window, (7.0, 40.7)),
            (WidgetKind::ScrollBox, (0.0, 0.0)),
        ] {
            assert_eq!(
                kind.content_inset(),
                egui::vec2(inset.0, inset.1),
                "{kind:?}"
            );
            // The container is at (100, 50); the child 3 right and 4 down of the content origin.
            let child = widget_at(
                2,
                WidgetKind::Label,
                (100.0 + inset.0 + 3.0, 50.0 + inset.1 + 4.0),
                Some(1),
            );
            let code = single_file(&project_of(vec![
                widget_at(1, kind, (100.0, 50.0), None),
                child,
            ]));
            assert!(
                code.contains("origin + egui::vec2(3.0,4.0), egui::vec2(140.0,24.0))"),
                "{kind:?}\n{code}"
            );
            // The container itself is placed in the canvas as before.
            assert!(
                code.contains("let origin = ui.min_rect().min;"),
                "{kind:?}\n{code}"
            );
        }
    }

    #[test]
    fn children_of_children_use_the_content_origin_of_their_own_container() {
        // Group (100, 50) > CollapsingHeader (120, 90) > Label (150, 130)
        let code = single_file(&project_of(vec![
            widget_at(1, WidgetKind::Group, (100.0, 50.0), None),
            widget_at(2, WidgetKind::CollapsingHeader, (120.0, 90.0), Some(1)),
            widget_at(3, WidgetKind::Label, (150.0, 130.0), Some(2)),
        ]));
        // The header from the Group's content origin (107, 57); the Label from the header's
        // (138, 111). All coordinates are canvas coordinates.
        assert!(
            rect_of(&code, 1).contains("canvas.min + egui::vec2(100.0,50.0)"),
            "{code}"
        );
        assert_eq!(
            rect_of(&code, 2),
            "origin + egui::vec2(13.0,33.0), egui::vec2(260.0,80.0)"
        );
        assert_eq!(
            rect_of(&code, 3),
            "origin + egui::vec2(12.0,19.0), egui::vec2(140.0,24.0)"
        );
        // Each container opens its own `origin`: the Label uses the nearest.
        assert_eq!(
            code.matches("let origin = ui.min_rect().min;").count(),
            2,
            "{code}"
        );
        let label_at = code.find("\"widget\", 3").unwrap();
        let header_origin = code.rfind("let origin = ui.min_rect().min;").unwrap();
        assert!(header_origin < label_at);
    }

    #[test]
    fn a_child_up_and_left_of_the_content_origin_gets_negative_offsets() {
        let code = single_file(&project_of(vec![
            widget_at(1, WidgetKind::Group, (100.0, 100.0), None),
            widget_at(2, WidgetKind::Label, (50.0, 60.0), Some(1)),
            // Exactly at the content origin, and just short of it: never `-0.0`.
            widget_at(3, WidgetKind::Label, (107.0, 107.0), Some(1)),
            widget_at(4, WidgetKind::Label, (106.96, 107.0), Some(1)),
        ]));
        assert!(code.contains("origin + egui::vec2(-57.0,-47.0)"), "{code}");
        assert!(code.contains("origin + egui::vec2(0.0,0.0)"), "{code}");
        assert!(!code.contains("-0.0"), "{code}");
        assert_eq!(coord(-0.04), "0.0");
        assert_eq!(coord(-0.06), "-0.1");
    }

    #[test]
    fn containers_without_children_keep_their_placeholder_content() {
        for (kind, placeholder) in [
            (WidgetKind::Group, "/* group contents */"),
            (
                WidgetKind::CollapsingHeader,
                "place your inner content here",
            ),
            (WidgetKind::Window, "/* window contents */"),
            (
                WidgetKind::ScrollBox,
                "ui.label(\"Scroll content here...\")",
            ),
        ] {
            let code = single_file(&project_with(kind, |_| {}));
            assert!(code.contains(placeholder), "{kind:?}\n{code}");
            assert!(!code.contains("let origin"), "{kind:?}\n{code}");
            // And a child takes the placeholder's place.
            let nested = single_file(&project_of(vec![
                widget_at(1, kind, (10.0, 20.0), None),
                widget_at(2, WidgetKind::Label, (30.0, 90.0), Some(1)),
            ]));
            assert!(!nested.contains(placeholder), "{kind:?}\n{nested}");
            assert!(
                nested.contains("let origin = ui.min_rect().min;"),
                "{kind:?}\n{nested}"
            );
        }
    }

    #[test]
    fn a_group_with_children_keeps_its_title_and_places_the_children_in_the_frame() {
        let group = |horizontal: bool, title: &str| {
            let mut group = widget_at(1, WidgetKind::Group, (10.0, 20.0), None);
            group.props.horizontal = horizontal;
            group.props.text = title.to_owned();
            single_file(&project_of(vec![
                group,
                widget_at(2, WidgetKind::Label, (30.0, 90.0), Some(1)),
            ]))
        };
        let at = |code: &str, needle: &str| {
            code.find(needle)
                .unwrap_or_else(|| panic!("no {needle:?} in:\n{code}"))
        };
        // The title of a horizontal group is a row: the title and the separator beside it.
        let code = group(true, "Group");
        let (frame, min_size, origin, row, child) = (
            at(&code, "egui::Frame::group(ui.style()).show(ui, |ui| {"),
            at(&code, "ui.set_min_size(egui::vec2(236.0,136.0));"),
            at(&code, "let origin = ui.min_rect().min;"),
            at(
                &code,
                "ui.horizontal(|ui| { ui.strong(\"Group\"); ui.separator(); });",
            ),
            at(&code, "(\"widget\", 2)"),
        );
        assert!(
            frame < min_size && min_size < origin && origin < row && row < child,
            "{code}"
        );
        // The child is not inside the row: a scope in a horizontal layout inherits its centred
        // cross alignment and centres an unsized child (a label) in its rect. It is placed in
        // the frame, at the indentation of the row.
        let indentation = |needle: &str| {
            let line_start = code[..at(&code, needle)].rfind('\n').unwrap() + 1;
            code[line_start..].len() - code[line_start..].trim_start().len()
        };
        assert_eq!(
            indentation("ui.horizontal(|ui| {"),
            indentation("ui.push_id((\"widget\", 2)"),
            "{code}"
        );
        assert!(!code.contains("ui.vertical"), "{code}");
        // A vertical group puts the title in the frame, whose layout is vertical already.
        let code = group(false, "Group");
        assert!(
            code.contains("ui.strong(\"Group\"); ui.separator();\n"),
            "{code}"
        );
        assert!(
            !code.contains("ui.vertical") && !code.contains("ui.horizontal"),
            "{code}"
        );
        // Without a title there is no row at all.
        for horizontal in [false, true] {
            let untitled = group(horizontal, "");
            assert!(
                !untitled.contains("ui.strong")
                    && !untitled.contains("ui.horizontal")
                    && !untitled.contains("ui.vertical"),
                "{untitled}"
            );
        }
    }

    #[test]
    fn a_scroll_box_allocates_the_extent_of_its_children() {
        // The container at (460, 20); children at 10 and 200 below its top, the lower one 220 wide.
        let code = single_file(&project_of(vec![
            widget_at(1, WidgetKind::ScrollBox, (460.0, 20.0), None),
            widget_at(2, WidgetKind::Button, (470.0, 30.0), Some(1)),
            widget_at(3, WidgetKind::Slider, (470.0, 220.0), Some(1)),
        ]));
        // Button 160 wide at x 10, Slider 220 wide at x 10 and 24 high at y 200.
        assert!(
            code.contains("ui.set_min_size(egui::vec2(230.0,224.0));"),
            "{code}"
        );
        let origin = code.find("let origin = ui.min_rect().min;").unwrap();
        let extent = code
            .find("ui.set_min_size(egui::vec2(230.0,224.0));")
            .unwrap();
        let first_child = code.find("(\"widget\", 2)").unwrap();
        assert!(origin < extent && extent < first_child, "{code}");
        // A child left of and above the origin does not make the extent negative.
        let code = single_file(&project_of(vec![
            widget_at(1, WidgetKind::ScrollBox, (460.0, 20.0), None),
            widget_at(2, WidgetKind::Label, (300.0, 10.0), Some(1)),
        ]));
        assert!(
            code.contains("ui.set_min_size(egui::vec2(0.0,14.0));"),
            "{code}"
        );
    }

    #[test]
    fn container_tooltips_stay_on_their_own_control_with_children() {
        let tip = |kind: WidgetKind| {
            let mut container = widget_at(1, kind, (10.0, 20.0), None);
            container.props.tooltip = "tip".into();
            single_file(&project_of(vec![
                container,
                widget_at(2, WidgetKind::Label, (30.0, 90.0), Some(1)),
            ]))
        };
        // The frame of a Group is registered after its content, so it is hovered with it.
        assert!(tip(WidgetKind::Group).contains("}).response.on_hover_text(\"tip\");"));
        assert!(
            tip(WidgetKind::CollapsingHeader)
                .contains("}).header_response.on_hover_text(\"tip\");")
        );
        let scroll = tip(WidgetKind::ScrollBox);
        assert!(
            scroll.contains("let scroll = egui::ScrollArea::both()"),
            "{scroll}"
        );
        assert!(
            scroll.contains("}); ui.interact(scroll.inner_rect, scroll.id.with(\"tooltip\"), egui::Sense::hover()).on_hover_text(\"tip\");"),
            "{scroll}"
        );
        // The window area answers for the window; the closing brace of `show` is followed by it.
        let window = tip(WidgetKind::Window);
        assert!(window.contains("if let Some(window) = egui::Window::new(\"Window Title\")"));
        assert!(
            window.contains("}) { window.response.on_hover_text(\"tip\"); }"),
            "{window}"
        );
        // No scope around any of them.
        for code in [
            tip(WidgetKind::Group),
            tip(WidgetKind::CollapsingHeader),
            scroll,
            window,
        ] {
            assert!(!code.contains("ui.scope(|ui|"), "{code}");
        }
    }

    #[test]
    fn a_disabled_container_disables_its_children() {
        for kind in [
            WidgetKind::Group,
            WidgetKind::CollapsingHeader,
            WidgetKind::ScrollBox,
            WidgetKind::Window,
        ] {
            let mut container = widget_at(1, kind, (10.0, 20.0), None);
            container.props.enabled = false;
            // The child itself is enabled; the disabled scope around the container covers it.
            let code = single_file(&project_of(vec![
                container,
                widget_at(2, WidgetKind::Button, (50.0, 90.0), Some(1)),
            ]));
            let off = code
                .find("ui.add_enabled_ui(false, |ui| {")
                .unwrap_or_else(|| panic!("{kind:?}\n{code}"));
            let child = code.find("(\"widget\", 2)").unwrap();
            assert!(off < child, "{kind:?}\n{code}");
            assert_eq!(code.matches("add_enabled").count(), 1, "{kind:?}\n{code}");
            // The child's own `enabled` still counts.
            let mut button = widget_at(2, WidgetKind::Button, (50.0, 90.0), Some(1));
            button.props.enabled = false;
            let code = single_file(&project_of(vec![
                widget_at(1, kind, (10.0, 20.0), None),
                button,
            ]));
            assert!(
                code.contains("ui.add_enabled(false, egui::Button::new("),
                "{kind:?}\n{code}"
            );
        }
    }

    #[test]
    fn siblings_are_emitted_in_z_order() {
        let mut high = widget_at(2, WidgetKind::Label, (30.0, 90.0), Some(1));
        high.z = 40;
        let mut low = widget_at(3, WidgetKind::Label, (30.0, 120.0), Some(1));
        low.z = -3;
        let mut top_root = widget_at(4, WidgetKind::Label, (300.0, 0.0), None);
        top_root.z = 100;
        let mut bottom_root = widget_at(5, WidgetKind::Label, (300.0, 50.0), None);
        bottom_root.z = -100;
        let code = single_file(&project_of(vec![
            widget_at(1, WidgetKind::Group, (10.0, 20.0), None),
            high,
            low,
            top_root,
            bottom_root,
        ]));
        let at = |id: u64| code.find(&format!("(\"widget\", {id})")).unwrap();
        // Roots: 5 (-100), 1 (1), 4 (100); the Group's children: 3 (-3) before 2 (40).
        assert!(
            at(5) < at(1) && at(1) < at(3) && at(3) < at(2) && at(2) < at(4),
            "{code}"
        );
        // Equal z keeps the list order.
        let mut a = widget_at(2, WidgetKind::Label, (30.0, 90.0), Some(1));
        let mut b = widget_at(3, WidgetKind::Label, (30.0, 120.0), Some(1));
        a.z = 9;
        b.z = 9;
        let code = single_file(&project_of(vec![
            widget_at(1, WidgetKind::Group, (10.0, 20.0), None),
            b,
            a,
        ]));
        let at = |id: u64| code.find(&format!("(\"widget\", {id})")).unwrap();
        assert!(at(3) < at(2), "{code}");
    }

    #[test]
    fn a_widget_with_a_bad_parent_link_is_still_generated_once() {
        use WidgetKind::*;
        let mut elsewhere = widget_at(14, Label, (30.0, 90.0), Some(1));
        elsewhere.area = DockArea::Left;
        let project = Project {
            panel_left_enabled: true,
            ..project_of(vec![
                widget_at(1, Group, (10.0, 20.0), None),
                widget_at(2, Label, (30.0, 90.0), Some(99)), // unknown parent
                widget_at(3, Label, (30.0, 90.0), Some(2)),  // parent is not a container
                widget_at(4, Label, (30.0, 90.0), Some(1)),  // fine
                widget_at(5, Group, (30.0, 90.0), Some(6)),  // 5 and 6 are each other's parents
                widget_at(6, Group, (30.0, 90.0), Some(5)),
                widget_at(7, Group, (30.0, 90.0), Some(7)), // its own parent
                widget_at(8, Label, (30.0, 90.0), Some(5)), // below the cycle
                elsewhere,                                  // parent in another area
            ])
        };
        assert!(!project.parent_problems().is_empty());
        for format in [CodeGenFormat::SingleFile, CodeGenFormat::UiOnly] {
            let code = generate(
                &project,
                &CodegenOptions {
                    format,
                    comments: false,
                },
            );
            for w in &project.widgets {
                assert_eq!(
                    code.matches(&format!("ui.push_id((\"widget\", {}), |ui| {{", w.id))
                        .count(),
                    1,
                    "widget {} in {format:?}\n{code}",
                    w.id
                );
            }
        }
    }

    #[test]
    fn children_in_a_dock_panel_are_placed_from_their_container_there() {
        let mut group = widget_at(1, WidgetKind::Group, (10.0, 10.0), None);
        group.area = DockArea::Left;
        let mut label = widget_at(2, WidgetKind::Label, (20.0, 40.0), Some(1));
        label.area = DockArea::Left;
        let project = Project {
            panel_left_enabled: true,
            ..project_of(vec![group, label])
        };
        let code = single_file(&project);
        // The Group is placed from the panel, the Label from the Group's content origin; the
        // central panel has neither.
        assert!(code.contains("origin + egui::vec2(10.0,10.0)"), "{code}");
        assert!(code.contains("origin + egui::vec2(3.0,23.0)"), "{code}");
        let central = code.find("egui::CentralPanel").unwrap();
        assert!(!code[central..].contains("(\"widget\", 2)"), "{code}");
        assert!(!code[central..].contains("(\"widget\", 1)"), "{code}");
    }

    #[test]
    fn the_roots_of_a_dock_panel_share_the_origin_of_the_panel() {
        // Read in the push_id of a widget, `ui.min_rect().min` is where the cursor of the panel
        // has got to: the second root would be placed below the first one (measured with egui
        // 0.33.3: 28 points down for a label).
        let panel_widget = |id: u64, area: DockArea, x: f32| {
            let mut w = widget_at(id, WidgetKind::Label, (x, 10.0), None);
            w.area = area;
            w
        };
        let project = Project {
            panel_top_enabled: true,
            panel_left_enabled: true,
            ..project_of(vec![
                panel_widget(1, DockArea::Top, 10.0),
                panel_widget(2, DockArea::Top, 200.0),
                panel_widget(3, DockArea::Left, 10.0),
                panel_widget(4, DockArea::Right, 10.0),
            ])
        };
        let code = single_file(&project);
        // One origin per panel that has widgets, read first thing in the panel.
        assert_eq!(code.matches("let origin = ui.min_rect().min;").count(), 3);
        for panel in ["gen_top", "gen_left", "gen_right"] {
            let from = code.find(panel).unwrap();
            let body = &code[from..];
            let origin = body.find("let origin = ui.min_rect().min;").unwrap();
            let first = body.find("ui.push_id").unwrap();
            assert!(origin < first, "{panel}\n{code}");
        }
        // A panel without widgets has none, and no widget reads the origin on its own.
        let bottom = code.find("gen_bottom").unwrap();
        let next = code[bottom..].find("if state.enable_left").unwrap();
        assert!(!code[bottom..bottom + next].contains("origin"), "{code}");
        assert!(!code.contains("ui.min_rect().min +"), "{code}");
        for x in ["10.0", "200.0"] {
            assert!(
                code.contains(&format!("origin + egui::vec2({x},10.0)")),
                "{x}\n{code}"
            );
        }
        // The canvas of the central panel keeps its own origin.
        let central = code.find("egui::CentralPanel").unwrap();
        assert!(code[central..].contains("let canvas = "), "{code}");
    }

    #[test]
    fn children_of_a_collapsing_header_with_a_large_title_are_placed_below_it() {
        let mut header = widget_at(1, WidgetKind::CollapsingHeader, (100.0, 50.0), None);
        header.props.text_size = Some(32.0);
        let inset = header.content_inset();
        // The header row is as tall as the title, so the body starts lower than by default.
        assert!(inset.y > WidgetKind::CollapsingHeader.content_inset().y + 15.0);
        let child = widget_at(
            2,
            WidgetKind::Label,
            (100.0 + inset.x + 3.0, 50.0 + inset.y + 4.0),
            Some(1),
        );
        let code = single_file(&project_of(vec![header, child]));
        assert!(code.contains("origin + egui::vec2(3.0,4.0)"), "{code}");
        assert!(code.contains(".size(32.0)"), "{code}");
    }

    /// A widget of `kind` in a flow (a child of `parent`): its position means nothing, and a
    /// container keeps the kind default `flow: true`.
    fn flow_at(id: u64, kind: WidgetKind, parent: Option<u64>) -> Widget {
        let mut w = Widget {
            props: kind.default_props(),
            ..widget_at(id, kind, (999.0, 999.0), parent)
        };
        w.z = 1000 - id as i32;
        w
    }

    /// Whether `code` holds `block` (lines of Rust, no indentation) at the depth of a widget placed
    /// by rect in the central panel: three levels below the panel's closure.
    fn contains_block(code: &str, block: &str) -> bool {
        code.contains(&indent(block, 4))
    }

    /// The design preview of the session: a CollapsingHeader in flow with a Horizontal (a Label
    /// and a DragValue with a unit), a Separator and a striped Grid of two columns. It must read
    /// like egui written by hand.
    #[test]
    fn the_design_preview_generates_plain_egui() {
        use WidgetKind::*;
        let mut drag = flow_at(4, DragValue, Some(2));
        drag.props.text.clear();
        drag.props.suffix = " mm".into();
        let mut grid = flow_at(6, Grid, Some(1));
        grid.props.columns = 2;
        grid.props.striped = true;
        let mut x = flow_at(3, Label, Some(2));
        x.props.text = "X".into();
        let code = single_file(&project_of(vec![
            flow_at(1, CollapsingHeader, None),
            flow_at(2, Horizontal, Some(1)),
            x,
            drag,
            flow_at(5, Separator, Some(1)),
            grid,
            flow_at(7, Label, Some(6)),
            flow_at(8, Button, Some(6)),
            flow_at(9, Checkbox, Some(6)),
        ]));
        let expected = r#"egui::CollapsingHeader::new("Section").id_salt(("collapsing_header", 1)).default_open(state.open_1).show(ui, |ui| {
    ui.horizontal(|ui| {
        ui.label("X");
        ui.add(egui::DragValue::new(&mut state.ch1_drag_4).range(0.000..=100.000).suffix(" mm"));
    });
    ui.separator();
    egui::Grid::new("grid_6").num_columns(2).striped(true).show(ui, |ui| {
        ui.label("Label");
        ui.add(egui::Button::new("Button"));
        ui.end_row();
        ui.checkbox(&mut state.ch1_checked_9, "Checkbox");
        ui.end_row();
    });
});"#;
        assert!(contains_block(&code, expected), "{code}");
        // Nothing of the placement: no scope per child, no origin, no id scope in the flow.
        for id in 2..=9 {
            assert!(
                !code.contains(&format!("(\"widget\", {id})")),
                "{id}\n{code}"
            );
        }
        assert_eq!(code.matches("scope_builder").count(), 1, "{code}");
        assert!(!code.contains("let origin"), "{code}");
    }

    #[test]
    fn each_layout_kind_is_one_egui_call_around_its_children_in_list_order() {
        use WidgetKind::*;
        for (kind, open) in [
            (Horizontal, "ui.horizontal(|ui| {"),
            (Vertical, "ui.vertical(|ui| {"),
            (HorizontalWrapped, "ui.horizontal_wrapped(|ui| {"),
            (
                RightToLeft,
                "ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {",
            ),
            (
                Grid,
                "egui::Grid::new(\"grid_1\").num_columns(2).striped(true).show(ui, |ui| {",
            ),
        ] {
            // The z values run against the list: the order of the code is the list order.
            let code = single_file(&project_of(vec![
                flow_at(1, kind, None),
                flow_at(2, Label, Some(1)),
                flow_at(3, Button, Some(1)),
                flow_at(4, Checkbox, Some(1)),
            ]));
            assert!(code.contains(open), "{kind:?}\n{code}");
            let at = |needle: &str| {
                code.find(needle)
                    .unwrap_or_else(|| panic!("{needle}\n{code}"))
            };
            assert!(
                at(open) < at("ui.label(\"Label\")")
                    && at("ui.label(\"Label\")") < at("egui::Button::new")
                    && at("egui::Button::new") < at("ui.checkbox("),
                "{kind:?}\n{code}"
            );
            // Placed by rect on its own; its children by the layout.
            assert_eq!(code.matches("scope_builder").count(), 1, "{kind:?}\n{code}");
            assert_eq!(code.matches("push_id").count(), 1, "{kind:?}\n{code}");
        }
    }

    #[test]
    fn a_grid_ends_a_row_every_columns_children_and_after_the_last() {
        let rows = |columns: usize, children: usize| {
            let mut grid = flow_at(1, WidgetKind::Grid, None);
            grid.props.columns = columns;
            let mut widgets = vec![grid];
            widgets
                .extend((0..children).map(|i| flow_at(2 + i as u64, WidgetKind::Label, Some(1))));
            let code = single_file(&project_of(widgets));
            // Where each end_row lies among the labels: the number of labels before it.
            let mut labels = 0;
            let mut breaks = Vec::new();
            for line in code.lines() {
                if line.contains("ui.label(\"Label\")") {
                    labels += 1;
                }
                if line.trim() == "ui.end_row();" {
                    breaks.push(labels);
                }
            }
            (breaks, code)
        };
        // Five children in two columns: an incomplete last row, ended as well.
        assert_eq!(rows(2, 5).0, vec![2, 4, 5]);
        assert_eq!(rows(2, 4).0, vec![2, 4]);
        assert_eq!(rows(3, 7).0, vec![3, 6, 7]);
        // One column: a row each; more columns than children: one row.
        assert_eq!(rows(1, 3).0, vec![1, 2, 3]);
        assert_eq!(rows(32, 3).0, vec![3]);
        assert!(rows(32, 3).1.contains(".num_columns(32)"));
        // A zero column count is read as one; the grid gets no `num_columns(0)`.
        let (breaks, code) = rows(0, 2);
        assert_eq!(breaks, vec![1, 2]);
        assert!(code.contains(".num_columns(1)"), "{code}");
        // Without stripes the call says so; a Grid without children keeps a placeholder.
        let mut grid = flow_at(1, WidgetKind::Grid, None);
        grid.props.striped = false;
        let code = single_file(&project_of(vec![grid]));
        assert!(
            code.contains(".striped(false).show(ui, |ui| { /* grid contents */ });"),
            "{code}"
        );
        assert!(!code.contains("end_row"), "{code}");
    }

    #[test]
    fn a_window_in_a_grid_is_no_cell_and_a_radio_group_is_one() {
        use WidgetKind::*;
        // Where each end_row lies among the cells (a Label, the Radio group, the Window): the
        // number of cells before it.
        let breaks = |children: Vec<Widget>| {
            let mut grid = flow_at(1, Grid, None);
            grid.props.columns = 2;
            let mut widgets = vec![grid];
            widgets.extend(children);
            let code = single_file(&project_of(widgets));
            let mut cells = 0;
            let mut breaks = Vec::new();
            for line in code.lines() {
                let line = line.trim();
                if line.starts_with("ui.label(")
                    || line == "ui.vertical(|ui| {"
                    || line.starts_with("egui::Window::new(")
                {
                    // The Window is no cell; the vertical of the radio group is one.
                    cells += usize::from(!line.starts_with("egui::Window"));
                }
                if line == "ui.end_row();" {
                    breaks.push(cells);
                }
            }
            (breaks, code)
        };
        // A trailing Window adds no empty row; one in the middle does not take a cell.
        let (b, _) = breaks(vec![
            flow_at(2, Label, Some(1)),
            flow_at(3, Label, Some(1)),
            flow_at(4, Window, Some(1)),
        ]);
        assert_eq!(b, vec![2]);
        let (b, code) = breaks(vec![
            flow_at(2, Label, Some(1)),
            flow_at(3, Window, Some(1)),
            flow_at(4, Label, Some(1)),
            flow_at(5, Label, Some(1)),
        ]);
        assert_eq!(b, vec![2, 3], "{code}");
        // Only a Window: no cell, no row.
        let (b, code) = breaks(vec![flow_at(2, Window, Some(1))]);
        assert!(b.is_empty() && !code.contains("end_row"), "{code}");
        // A radio group is one cell: [RadioGroup, Label] is a whole row of two columns.
        let (b, code) = breaks(vec![
            flow_at(2, RadioGroup, Some(1)),
            flow_at(3, Label, Some(1)),
            flow_at(4, Label, Some(1)),
        ]);
        assert_eq!(b, vec![2, 3], "{code}");
        // The radio buttons are the content of one vertical layout, one level into the grid.
        assert!(
            code.contains(&indent("ui.vertical(|ui| {\n    let items = vec![", 5)),
            "{code}"
        );
        // Placed by rect, a radio group stays what it was: the scope is its own layout.
        let absolute = single_file(&project_of(vec![widget_at(
            1,
            RadioGroup,
            (0.0, 0.0),
            None,
        )]));
        assert!(!absolute.contains("ui.vertical"), "{absolute}");
        // No other kind adds more than one widget to its ui: only a RadioGroup wraps.
        for kind in WidgetKind::all().iter().filter(|k| !k.is_container()) {
            let code = single_file(&project_of(vec![
                flow_at(1, Horizontal, None),
                flow_at(2, *kind, Some(1)),
            ]));
            let vertical = code.contains("ui.vertical(");
            assert_eq!(vertical, *kind == RadioGroup, "{kind:?}\n{code}");
        }
    }

    #[test]
    fn a_tree_or_code_in_a_flow_gets_a_maximum_height_when_it_is_not_the_default_size() {
        use WidgetKind::*;
        let one = |kind: WidgetKind, size: Option<(f32, f32)>| {
            let mut child = flow_at(2, kind, Some(1));
            if let Some((width, height)) = size {
                child.size = egui::vec2(width, height);
            }
            single_file(&project_of(vec![flow_at(1, Vertical, None), child]))
        };
        for kind in [Tree, Code] {
            // The default size: the scroll area is left as it was.
            let plain = one(kind, None);
            assert!(
                !plain.contains("max_height") && !plain.contains("max_width"),
                "{kind:?}\n{plain}"
            );
            let (width, height) = {
                let d = kind.default_size();
                (d.x, d.y)
            };
            let tall = one(kind, Some((width, 90.0)));
            assert!(
                tall.contains(").max_height(90.0).auto_shrink([false,false])"),
                "{kind:?}\n{tall}"
            );
            assert!(!tall.contains("max_width"), "{kind:?}\n{tall}");
            // Placed by rect, the rect is the size: nothing is added.
            let by_rect = single_file(&project_of(vec![Widget {
                size: egui::vec2(width + 40.0, 90.0),
                ..widget_at(1, kind, (0.0, 0.0), None)
            }]));
            assert!(!by_rect.contains("max_height"), "{kind:?}\n{by_rect}");
            let _ = height;
        }
        // A Tree also gets a maximum width when its width is not the default.
        let wide = one(Tree, Some((300.0, 90.0)));
        assert!(
            wide.contains(".max_width(300.0).max_height(90.0).auto_shrink([false,false])"),
            "{wide}"
        );
        // A Code editor has its desired width already.
        let wide = one(Code, Some((400.0, 90.0)));
        assert!(
            wide.contains(".desired_width(400.0)") && wide.contains(".max_height(90.0)"),
            "{wide}"
        );
        // A tooltip overlay goes on after the scroll area, as before.
        let mut tree = flow_at(2, Tree, Some(1));
        tree.size = egui::vec2(260.0, 90.0);
        tree.props.tooltip = "tip".into();
        let code = single_file(&project_of(vec![flow_at(1, Vertical, None), tree]));
        assert!(
            code.contains("let scroll = egui::ScrollArea::vertical()"),
            "{code}"
        );
        assert!(code.contains(".max_height(90.0)"), "{code}");
    }

    #[test]
    fn a_layout_kind_without_children_keeps_a_placeholder_and_has_no_tooltip() {
        for kind in WidgetKind::all().iter().filter(|k| k.is_layout()) {
            let code = single_file(&project_with(*kind, |w| {
                w.props.tooltip = "tip".into();
                w.props.disabled_tooltip = "off".into();
            }));
            let name = kind.display_name().to_lowercase();
            assert!(
                code.contains(&format!("{{ /* {name} contents */ }});")),
                "{kind:?}\n{code}"
            );
            // A layout is not a control: egui would show the tooltip only where no child is.
            assert!(!code.contains("on_hover_text"), "{kind:?}\n{code}");
            assert!(!code.contains("on_disabled_hover_text"), "{kind:?}\n{code}");
            // An absolutely placed layout gets its rect.
            assert!(
                code.contains(
                    "max_rect(egui::Rect::from_min_size(canvas.min + egui::vec2(10.0,20.0)"
                )
            );
            let off = single_file(&project_with(*kind, |w| w.props.enabled = false));
            assert!(
                off.contains("ui.add_enabled_ui(false, |ui| {"),
                "{kind:?}\n{off}"
            );
        }
    }

    #[test]
    fn a_layout_kind_in_a_flow_is_placed_by_the_flow_and_one_placed_by_rect_gets_a_rect() {
        use WidgetKind::*;
        let mut outer = flow_at(1, Vertical, None);
        outer.pos = pos2(30.0, 40.0);
        outer.size = egui::vec2(222.0, 111.0);
        let code = single_file(&project_of(vec![
            outer,
            flow_at(2, Horizontal, Some(1)),
            flow_at(3, Label, Some(2)),
            flow_at(4, Grid, Some(1)),
            flow_at(5, Label, Some(4)),
        ]));
        // Only the outer Vertical has a rect: at its position and with its size.
        assert_eq!(code.matches("Rect::from_min_size").count(), 2, "{code}"); // canvas + widget
        assert!(
            code.contains(
                "Rect::from_min_size(canvas.min + egui::vec2(30.0,40.0), egui::vec2(222.0,111.0))"
            ),
            "{code}"
        );
        assert!(
            !code.contains("(\"widget\", 2)") && !code.contains("(\"widget\", 4)"),
            "{code}"
        );
    }

    #[test]
    fn a_visible_container_with_flow_stacks_its_children_in_its_body() {
        use WidgetKind::*;
        // The container is itself a child in the flow of a Vertical, so that its size is the default
        // one in a flow; one level deeper than a widget placed by rect.
        let kids = |kind: WidgetKind| {
            single_file(&project_of(vec![
                flow_at(100, Vertical, None),
                flow_at(1, kind, Some(100)),
                flow_at(2, Label, Some(1)),
                flow_at(3, Button, Some(1)),
            ]))
        };
        let contains_block = |code: &str, block: &str| code.contains(&indent(block, 5));
        let header = kids(CollapsingHeader);
        assert!(
            contains_block(
                &header,
                "egui::CollapsingHeader::new(\"Section\").id_salt((\"collapsing_header\", 1)).default_open(state.open_1).show(ui, |ui| {\n    ui.label(\"Label\");\n    ui.add(egui::Button::new(\"Button\"));\n});"
            ),
            "{header}"
        );
        // A group wraps its content in a layout of its own, with the title in it.
        let group = kids(Group);
        assert!(
            contains_block(
                &group,
                "egui::Frame::group(ui.style()).show(ui, |ui| {\n    ui.vertical(|ui| {\n        ui.strong(\"Group\"); ui.separator();\n        ui.label(\"Label\");\n        ui.add(egui::Button::new(\"Button\"));\n    });\n});"
            ),
            "{group}"
        );
        let mut horizontal = flow_at(1, Group, Some(100));
        horizontal.props.horizontal = true;
        horizontal.props.text.clear();
        let group = single_file(&project_of(vec![
            flow_at(100, Vertical, None),
            horizontal,
            flow_at(2, Label, Some(1)),
        ]));
        assert!(
            contains_block(
                &group,
                "egui::Frame::group(ui.style()).show(ui, |ui| {\n    ui.horizontal(|ui| {\n        ui.label(\"Label\");\n    });\n});"
            ),
            "{group}"
        );
        let scroll = kids(ScrollBox);
        assert!(
            contains_block(
                &scroll,
                "egui::ScrollArea::both().id_salt((\"scroll_box\", 1)).auto_shrink([false,false]).show(ui, |ui| {\n    ui.label(\"Label\");\n    ui.add(egui::Button::new(\"Button\"));\n});"
            ),
            "{scroll}"
        );
        let window = kids(Window);
        assert!(
            window.contains("egui::Window::new(\"Window Title\").open(&mut state.window_1_open).show(ctx, |ui| {"),
            "{window}"
        );
        assert!(
            !window.contains("default_pos") && !window.contains("default_size"),
            "{window}"
        );
        // None of them reads an origin or places a child by rect: only the Vertical has a rect.
        for code in [&header, &group, &scroll, &window] {
            assert!(!code.contains("let origin"), "{code}");
            assert_eq!(code.matches("scope_builder").count(), 1, "{code}");
        }
        // Placed by rect, a flow Group fills its rect, and a flow ScrollBox and Window carry the size.
        let by_rect = |kind: WidgetKind| {
            single_file(&project_of(vec![
                flow_at(1, kind, None),
                flow_at(2, Label, Some(1)),
            ]))
        };
        assert!(by_rect(Group).contains("ui.set_min_size(egui::vec2(236.0,136.0));"));
        assert!(by_rect(ScrollBox).contains(".max_width(196.0).max_height(146.0)"));
        assert!(by_rect(Window).contains(".default_size(egui::vec2(280.0,180.0))"));
        // Tooltips and a disabled state stay on the container itself.
        let mut tip = flow_at(1, Group, None);
        tip.props.tooltip = "tip".into();
        tip.props.enabled = false;
        let code = single_file(&project_of(vec![tip, flow_at(2, Label, Some(1))]));
        assert!(
            code.contains("ui.set_min_size(egui::vec2(236.0,136.0));"),
            "{code}"
        );
        assert!(
            code.contains("}).response.on_hover_text(\"tip\");"),
            "{code}"
        );
        assert!(code.contains("ui.add_enabled_ui(false, |ui| {"), "{code}");
    }

    #[test]
    fn flow_off_keeps_the_absolute_children_of_every_visible_container() {
        for kind in [
            WidgetKind::Group,
            WidgetKind::CollapsingHeader,
            WidgetKind::Window,
            WidgetKind::ScrollBox,
        ] {
            let child = |flow: bool| {
                let mut container = widget_at(1, kind, (100.0, 50.0), None);
                container.props.flow = flow;
                single_file(&project_of(vec![
                    container,
                    widget_at(2, WidgetKind::Label, (150.0, 150.0), Some(1)),
                ]))
            };
            let absolute = child(false);
            assert!(
                absolute.contains("let origin = ui.min_rect().min;"),
                "{kind:?}\n{absolute}"
            );
            assert!(absolute.contains("(\"widget\", 2)"), "{kind:?}\n{absolute}");
            let flow = child(true);
            assert!(
                !flow.contains("let origin") && !flow.contains("(\"widget\", 2)"),
                "{kind:?}\n{flow}"
            );
            assert!(flow.contains("ui.label(\"Label\")"), "{kind:?}\n{flow}");
        }
    }

    #[test]
    fn containers_with_a_flow_and_no_children_keep_their_placeholder_content() {
        // The kind default is a flow; with no child the output is what it was before flows.
        for kind in [
            WidgetKind::Group,
            WidgetKind::CollapsingHeader,
            WidgetKind::Window,
            WidgetKind::ScrollBox,
        ] {
            let on = single_file(&project_with(kind, |w| w.props.flow = true));
            let off = single_file(&project_with(kind, |w| w.props.flow = false));
            assert_eq!(on, off, "{kind:?}");
            assert!(!on.contains("let origin"), "{kind:?}\n{on}");
        }
    }

    #[test]
    fn flow_children_emit_a_size_only_when_it_differs_from_the_default() {
        use WidgetKind::*;
        let one = |kind: WidgetKind, size: Option<(f32, f32)>| {
            let mut child = flow_at(2, kind, Some(1));
            if let Some((width, height)) = size {
                child.size = egui::vec2(width, height);
            }
            let mut widgets = vec![flow_at(1, Vertical, None), child];
            // A container with no child keeps its placeholder, which has a size of its own.
            if kind.is_container() {
                widgets.push(flow_at(3, Label, Some(2)));
            }
            single_file(&project_of(widgets))
        };
        // (kind, a size that is not the default, what that size adds)
        let cases: [(WidgetKind, (f32, f32), &str); 12] = [
            (Button, (200.0, 50.0), ".min_size(egui::vec2(200.0,50.0))"),
            (
                ImageTextButton,
                (200.0, 50.0),
                ".min_size(egui::vec2(200.0,50.0))",
            ),
            (TextEdit, (300.0, 36.0), ".desired_width(300.0)"),
            (Password, (300.0, 36.0), ".desired_width(300.0)"),
            (TextArea, (300.0, 120.0), ".desired_width(300.0)"),
            (
                Slider,
                (300.0, 24.0),
                "ui.add_sized(egui::vec2(300.0,24.0), egui::Slider::new(",
            ),
            (
                AngleSelector,
                (300.0, 28.0),
                "ui.add_sized(egui::vec2(300.0,28.0), egui::Slider::new(",
            ),
            (
                ProgressBar,
                (300.0, 30.0),
                ".desired_width(300.0).desired_height(30.0)",
            ),
            (ComboBox, (100.0, 28.0), ".width(100.0)"),
            (
                Image,
                (64.0, 48.0),
                ".fit_to_exact_size(egui::vec2(64.0,48.0))",
            ),
            (Code, (400.0, 150.0), ".desired_width(400.0)"),
            (
                Group,
                (180.0, 90.0),
                "ui.set_min_size(egui::vec2(166.0,76.0));",
            ),
        ];
        for (kind, size, expected) in cases {
            let plain = one(kind, None);
            let sized = one(kind, Some(size));
            assert!(sized.contains(expected), "{kind:?}\n{sized}");
            assert!(!plain.contains(expected), "{kind:?}\n{plain}");
            for call in [
                "add_sized",
                ".min_size(",
                "desired_width",
                "desired_height",
                "fit_to_exact_size",
                ".width(",
                "set_min_size",
            ] {
                assert!(!plain.contains(call), "{kind:?} {call}\n{plain}");
            }
        }
        // Only the width of a TextEdit counts, not its height.
        let tall = one(TextEdit, Some((220.0, 90.0)));
        assert!(!tall.contains("desired_width"), "{tall}");
        // A Placeholder is its size: always emitted.
        assert!(one(Placeholder, None).contains("ui.set_min_size(egui::vec2(200.0,100.0));"));
        // A ScrollBox and a Window carry theirs when it is not the default.
        let scroll = |size: Option<(f32, f32)>| {
            let mut container = flow_at(2, ScrollBox, Some(1));
            if let Some((width, height)) = size {
                container.size = egui::vec2(width, height);
            }
            single_file(&project_of(vec![
                flow_at(1, Vertical, None),
                container,
                flow_at(3, Label, Some(2)),
            ]))
        };
        assert!(scroll(Some((300.0, 100.0))).contains(".max_width(296.0).max_height(96.0)"));
        assert!(!scroll(None).contains("max_width"));
        // The same widget placed by rect keeps its size as before.
        let absolute = single_file(&project_of(vec![widget_at(1, Button, (10.0, 20.0), None)]));
        assert!(
            absolute.contains("ui.add_sized(egui::vec2(160.0,32.0), egui::Button::new("),
            "{absolute}"
        );
        let absolute = single_file(&project_of(vec![widget_at(
            1,
            ComboBox,
            (10.0, 20.0),
            None,
        )]));
        assert!(absolute.contains(".width(220.0)"), "{absolute}");
    }

    #[test]
    fn a_separator_in_a_flow_follows_the_layout() {
        use WidgetKind::*;
        let mut tall = flow_at(2, Separator, Some(1));
        tall.size = egui::vec2(8.0, 120.0);
        let code = single_file(&project_of(vec![flow_at(1, Horizontal, None), tall]));
        assert!(code.contains("ui.separator();"), "{code}");
        assert!(!code.contains("vertical()"), "{code}");
        // Placed by rect, the aspect ratio still decides.
        let mut tall = widget_at(1, Separator, (0.0, 0.0), None);
        tall.size = egui::vec2(8.0, 120.0);
        let code = single_file(&project_of(vec![tall]));
        assert!(
            code.contains("egui::Separator::default().vertical()"),
            "{code}"
        );
    }

    #[test]
    fn widgets_in_a_flow_keep_their_decorations() {
        use WidgetKind::*;
        let mut combo = flow_at(2, ComboBox, Some(1));
        combo.props.tooltip = "tip".into();
        let mut off = flow_at(3, Button, Some(1));
        off.props.enabled = false;
        off.props.disabled_tooltip = "why".into();
        let mut window = flow_at(4, Window, Some(1));
        window.props.tooltip = "w".into();
        let code = single_file(&project_of(vec![
            flow_at(1, Vertical, None),
            combo,
            off,
            window,
        ]));
        assert!(
            code.contains("}).response.on_hover_text(\"tip\");"),
            "{code}"
        );
        assert!(
            code.contains("ui.add_enabled(false, egui::Button::new(\"Button\")).on_disabled_hover_text(\"why\");"),
            "{code}"
        );
        assert!(
            code.contains("window.response.on_hover_text(\"w\")"),
            "{code}"
        );
        // The state of every kind in a flow is declared.
        assert!(
            code.contains("    sel_2: usize,\n") && code.contains("    window_4_open: bool,\n"),
            "{code}"
        );
    }

    #[test]
    fn nested_widgets_declare_their_state_once() {
        use WidgetKind::*;
        let code = single_file(&project_of(vec![
            widget_at(1, Group, (10.0, 20.0), None),
            widget_at(2, TabBar, (30.0, 90.0), Some(1)),
            widget_at(3, Window, (30.0, 140.0), Some(1)),
            widget_at(4, Checkbox, (60.0, 200.0), Some(3)),
            widget_at(5, CollapsingHeader, (30.0, 300.0), None),
        ]));
        for field in [
            "g1_tab_2: usize,",
            "g1_window_3_open: bool,",
            "g1_w3_checked_4: bool,",
            "open_5: bool,",
        ] {
            assert_eq!(
                code.matches(&format!("    {field}\n")).count(),
                1,
                "{field}\n{code}"
            );
        }
    }

    /// Every state field is named after the Name of its widget, and every body that reads or
    /// writes it uses the same name.
    #[test]
    fn state_fields_are_named_after_the_widget_names() {
        use WidgetKind::*;
        let code = single_file(&project_of(vec![
            widget_at(2, Window, (0.0, 0.0), None),
            widget_at(5, Group, (10.0, 30.0), Some(2)),
            widget_at(7, TextEdit, (20.0, 60.0), Some(5)),
        ]));
        assert!(
            code.contains(
                "    w2_g5_text_7: String,
"
            ),
            "{code}"
        );
        assert!(code.contains("            w2_g5_text_7: "), "{code}");
        assert!(code.contains("&mut state.w2_g5_text_7)"), "{code}");
        assert!(
            code.contains(
                "    window_2_open: bool,
"
            ),
            "{code}"
        );
        assert!(code.contains(".open(&mut state.window_2_open)"), "{code}");
    }

    #[test]
    fn a_typed_name_is_the_state_field() {
        use WidgetKind::*;
        let mut user = widget_at(7, TextEdit, (20.0, 60.0), None);
        user.name = Some("username".into());
        let mut window = widget_at(2, Window, (0.0, 0.0), None);
        window.name = Some("settings".into());
        let slider = widget_at(4, Slider, (20.0, 100.0), Some(2));
        let code = single_file(&project_of(vec![user, window, slider]));
        assert!(
            code.contains(
                "    username: String,
"
            ),
            "{code}"
        );
        assert!(code.contains("&mut state.username)"), "{code}");
        assert!(
            code.contains(
                "    settings_open: bool,
"
            ),
            "{code}"
        );
        assert!(code.contains(".open(&mut state.settings_open)"), "{code}");
        // The Auto name of a child of a Typed window starts with that name.
        assert!(code.contains("    settings_value_4: f32,"), "{code}");
        assert!(!code.contains("text_7"), "{code}");
        // The egui ids stay id-based.
        assert!(!code.contains("\"username\""), "{code}");
    }

    /// Filled widgets of every placement: roots of the canvas (a Placeholder filling the width, a
    /// Group filling both ways with a filled Button in it, a ScrollBox and a Window filling the
    /// width), a TextEdit filling a Vertical, a Button filling what a Horizontal has left after a
    /// Label, and a root of the left panel filling its height.
    pub(crate) fn fill_fixture() -> Project {
        use WidgetKind::*;
        let fill = |mut w: Widget, width: bool, height: bool| {
            w.props.fill_width = width;
            w.props.fill_height = height;
            w
        };
        let mut docked = fill(widget_at(10, Label, (5.0, 10.0), None), false, true);
        docked.area = DockArea::Left;
        let flow_child = |id, kind, parent| {
            let mut w = flow_at(id, kind, Some(parent));
            w.pos = egui::pos2(0.0, 0.0);
            w
        };
        let mut project = project_of(vec![
            fill(widget_at(1, Placeholder, (20.0, 10.0), None), true, false),
            fill(widget_at(2, Group, (20.0, 80.0), None), true, true),
            fill(widget_at(3, Button, (40.0, 110.0), Some(2)), true, false),
            fill(widget_at(4, ScrollBox, (0.0, 300.0), None), true, false),
            fill(widget_at(5, Window, (300.0, 40.0), None), true, false),
            widget_at(6, Vertical, (20.0, 420.0), None),
            fill(flow_child(7, TextEdit, 6), true, false),
            widget_at(8, Horizontal, (20.0, 500.0), None),
            flow_child(9, Label, 8),
            fill(flow_child(11, Button, 8), true, false),
            docked,
        ]);
        project.panel_left_enabled = true;
        project
    }

    #[test]
    fn fill_project_matches_snapshot() {
        let code = single_file(&fill_fixture());
        assert_snapshot("fill_single_file.txt", &code);
    }

    #[test]
    fn a_filled_axis_is_sized_by_the_room_left() {
        let code = single_file(&fill_fixture());
        // Placed by x/y: from the widget to the far edge of the content of its parent, read once
        // at the top of the parent's content, before anything takes room there.
        assert_eq!(
            rect_of(&code, 1),
            "origin + egui::vec2(20.0,10.0), egui::vec2((available.x - 20.0).max(0.0),100.0)"
                .replace("origin", "canvas.min")
        );
        assert!(
            code.contains(
                "let canvas = egui::Rect::from_min_size(ui.min_rect().min, egui::vec2(700.0, 600.0));\n        let available = ui.available_size();\n        let _ = ui.allocate_painter("
            ),
            "{code}"
        );
        // The Group fills both ways; its frame takes all the room it has, and its Button fills
        // the width of its content from where it is (7 is the margin of the frame).
        assert!(
            rect_of(&code, 2).ends_with(
                "egui::vec2((available.x - 20.0).max(0.0),(available.y - 80.0).max(0.0)"
            ),
            "{}",
            rect_of(&code, 2)
        );
        assert!(
            code.contains("ui.set_min_size(egui::vec2(ui.available_width(),ui.available_height()));\nlet origin = ui.min_rect().min;\nlet available = ui.available_size();".replace('\n', "\n                    ").as_str()),
            "{code}"
        );
        assert!(rect_of(&code, 3).ends_with("egui::vec2((available.x - 13.0).max(0.0),32.0)"));
        assert!(
            line_with(&code, "egui::Button::new(\"Button\")")
                .contains("ui.add_sized(egui::vec2(ui.available_width(),32.0)"),
            "{code}"
        );
        // A root at x = 0 takes the whole width; a scroll box keeps its 4 points of slack.
        assert!(rect_of(&code, 4).ends_with("egui::vec2(available.x,150.0)"));
        assert!(code.contains(".max_width(ui.available_width() - 4.0).max_height(146.0)"));
        // A window starts at the size it would fill.
        assert!(
            line_with(&code, "egui::Window::new(")
                .contains(".default_size(egui::vec2((available.x - 300.0).max(0.0),180.0))"),
            "{code}"
        );
        // In a flow: the room left in the layout when the widget comes.
        assert!(
            line_with(&code, "state.text_7").contains(".desired_width(ui.available_width())"),
            "{code}"
        );
        assert!(
            line_with(&code, "egui::Button::new(\"Button\").min_size")
                .contains(".min_size(egui::vec2(ui.available_width(),32.0))"),
            "{code}"
        );
        // A root of a dock panel fills the panel.
        assert!(
            code.contains(
                "let origin = ui.min_rect().min;\n            let available = ui.available_size();"
            ),
            "{code}"
        );
        assert!(rect_of(&code, 10).ends_with("egui::vec2(140.0,(available.y - 10.0).max(0.0)"));
    }

    #[test]
    fn without_fill_no_room_is_read() {
        for project in [fixture_project(), nested_fixture()] {
            let code = single_file(&project);
            assert!(!code.contains("available"), "{code}");
        }
        // A parent reads its room only when one of its own children fills.
        let mut project = nested_fixture();
        project.widgets[6].props.fill_width = true; // the Label in the ScrollBox
        let code = single_file(&project);
        assert_eq!(
            code.matches("let available = ui.available_size();").count(),
            1
        );
        assert!(rect_of(&code, 7).ends_with("egui::vec2((available.x - 10.0).max(0.0),24.0)"));
    }
}
