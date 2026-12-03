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
//! The fields of the generated `GeneratedState` and their initial values come from one per-kind
//! table, `state_field`.

use crate::{
    app::CodeGenFormat,
    project::Project,
    widget::{DockArea, Widget, WidgetKind, WidgetProps, escape},
};
use egui::Vec2;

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
    let generator = Generator {
        project,
        comments: options.comments,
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
}

/// Where the code of a widget goes inside its container.
enum Placement<'a> {
    /// At the widget's own x/y (canvas coordinates), in a `scope_builder` rect measured from
    /// `origin`, an expression for the container's content origin (a `Pos2`). `offset` is the
    /// canvas position of that origin: zero for a dock area, the container's position plus its
    /// content inset for a container, so that the rect lies at `x/y - offset` from `origin`.
    ///
    /// Flow placement (children placed by egui's layout) emits no rect; it is a second variant
    /// of this enum.
    Absolute { origin: &'a str, offset: Vec2 },
}

/// The code of the children of a container.
struct Children {
    /// One block per child, one after the other.
    code: String,
    /// Bottom-right corner of the union of the children's rects, from the content origin of the
    /// container and never negative: the size the content needs to reach every child.
    extent: Vec2,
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
fn state_field(w: &Widget) -> Option<StateField> {
    let p = &w.props;
    let name = |prefix: &str| format!("{prefix}_{}", w.id);
    let field = |name: String, ty: &'static str, init: String| Some(StateField { name, ty, init });
    match w.kind {
        WidgetKind::TextEdit => field(name("text"), "String", string_init(&p.text)),
        WidgetKind::Password => field(name("pass"), "String", string_init(&p.text)),
        WidgetKind::TextArea => field(name("textarea"), "String", string_init(&p.text)),
        WidgetKind::Code => field(name("code"), "String", string_init(&p.text)),
        WidgetKind::Checkbox => field(name("checked"), "bool", p.checked.to_string()),
        WidgetKind::SelectableLabel => field(name("sel"), "bool", p.checked.to_string()),
        WidgetKind::CollapsingHeader => field(name("open"), "bool", p.checked.to_string()),
        WidgetKind::Window => field(format!("window_{}_open", w.id), "bool", "true".into()),
        WidgetKind::Slider => field(name("value"), "f32", format!("{:.3}", p.value)),
        WidgetKind::ProgressBar => field(
            name("progress"),
            "f32",
            format!("{:.3}", p.value.clamp(0.0, 1.0)),
        ),
        WidgetKind::AngleSelector => field(name("angle"), "f32", format!("{:.3}", p.value)),
        WidgetKind::DragValue => field(name("drag"), "f32", format!("{:.3}", p.value)),
        WidgetKind::RadioGroup | WidgetKind::ComboBox | WidgetKind::MenuButton => field(
            name("sel"),
            "usize",
            selected_index(p.selected, p.items.len()).to_string(),
        ),
        WidgetKind::TabBar => field(
            name("tab"),
            "usize",
            selected_index(p.selected, p.items.len()).to_string(),
        ),
        WidgetKind::DatePicker => field(
            name("date"),
            "chrono::NaiveDate",
            format!(
                "chrono::NaiveDate::from_ymd_opt({}, {}, {}).unwrap()",
                p.year,
                p.month.clamp(1, 12),
                p.day.clamp(1, 28)
            ),
        ),
        WidgetKind::ColorPicker => field(
            name("color"),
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
        | WidgetKind::Columns => None,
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
    let size = format!("egui::vec2({:.1},{:.1})", w.size.x, w.size.y);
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
            .filter_map(state_field)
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
            format!("let origin = ui.min_rect().min;\n{widgets}")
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
    /// `None` when it has none.
    fn children_of(&self, w: &Widget) -> Option<Children> {
        if !w.kind.is_container() {
            return None;
        }
        let mut children = self.project.children(w.id);
        if children.is_empty() {
            return None;
        }
        children.sort_by_key(|c| c.z);
        let content_origin = w.pos.to_vec2() + w.content_inset();
        let placement = Placement::Absolute {
            origin: "origin",
            offset: content_origin,
        };
        let extent = children.iter().fold(Vec2::ZERO, |extent, c| {
            extent.max(c.pos.to_vec2() - content_origin + c.size)
        });
        let code = children
            .iter()
            .map(|c| self.emit_widget(c, &placement))
            .collect::<Vec<_>>()
            .join("\n");
        Some(Children { code, extent })
    }

    /// The code of one widget: a block that does not end with a newline.
    fn emit_widget(&self, w: &Widget, placement: &Placement) -> String {
        let children = self.children_of(w);
        let code = match self.body(w, children.as_ref()) {
            Body::Widget(body) => self.place(w, placement, &decorate_widget(w, &body)),
            Body::Block(statements) => self.place(w, placement, &decorate_block(w, &statements)),
            Body::Window { contents } => self.window(w, placement, &contents),
        };
        closure_block(
            &format!("ui.push_id((\"widget\", {}), |ui| {{", w.id),
            &code,
            "});",
        )
    }

    /// Places `statements` at the widget's rect.
    fn place(&self, w: &Widget, placement: &Placement, statements: &str) -> String {
        let Placement::Absolute { origin, offset } = placement;
        let open = format!(
            "ui.scope_builder(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size({origin} + egui::vec2({},{}), egui::vec2({:.1},{:.1}))), |ui| {{",
            coord(w.pos.x - offset.x),
            coord(w.pos.y - offset.y),
            w.size.x,
            w.size.y
        );
        closure_inline_or_block(&open, statements, "});")
    }

    /// A window floats on its own: it is positioned with `default_pos`, not placed in a rect, and
    /// its decorations go inside and around `show`.
    fn window(&self, w: &Widget, placement: &Placement, contents: &str) -> String {
        let Placement::Absolute { origin, offset } = placement;
        let contents = if w.props.enabled {
            contents.to_owned()
        } else {
            closure_inline_or_block("ui.add_enabled_ui(false, |ui| {", contents, "});")
        };
        let open = format!(
            "egui::Window::new(\"{}\").default_pos({origin} + egui::vec2({},{})).default_size(egui::vec2({:.1},{:.1})).open(&mut state.window_{}_open).show(ctx, |ui| {{",
            lit(&w.props.text),
            coord(w.pos.x - offset.x),
            coord(w.pos.y - offset.y),
            w.size.x,
            w.size.y,
            w.id,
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

    /// The kind-specific code of a widget; `children` is the code of the children of a container.
    fn body(&self, w: &Widget, children: Option<&Children>) -> Body {
        let p = &w.props;
        let id = w.id;
        let text = lit(&p.text);
        let (width, height) = (w.size.x, w.size.y);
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
                Body::Widget(WidgetBody::new(format!("egui::Button::new({})", styled(""))).sized())
            }
            WidgetKind::ImageTextButton => {
                let label = format!("format!(\"{{}}  {{}}\", \"{}\", \"{text}\")", lit(&p.icon));
                Body::Widget(
                    WidgetBody::new(format!(
                        "egui::Button::new({})",
                        rich_text(p, &label, "")
                    ))
                    .sized(),
                )
            }
            WidgetKind::Checkbox => Body::Widget(
                WidgetBody::new(format!(
                    "egui::Checkbox::new(&mut state.checked_{id}, {})",
                    styled("")
                ))
                .shorthand(format!(
                    "ui.checkbox(&mut state.checked_{id}, {})",
                    styled("")
                )),
            ),
            WidgetKind::TextEdit => Body::Widget(
                WidgetBody::new(format!(
                    "egui::TextEdit::singleline(&mut state.text_{id}){}",
                    optional_call("hint_text", &p.hint)
                ))
                .sized(),
            ),
            WidgetKind::Password => Body::Widget(
                WidgetBody::new(format!(
                    "egui::TextEdit::singleline(&mut state.pass_{id}).password(true){}",
                    optional_call("hint_text", &p.hint)
                ))
                .sized(),
            ),
            WidgetKind::TextArea => Body::Widget(
                WidgetBody::new(format!(
                    "egui::TextEdit::multiline(&mut state.textarea_{id}).desired_rows(5){}",
                    optional_call("hint_text", &p.hint)
                ))
                .sized(),
            ),
            WidgetKind::Slider => Body::Widget(
                WidgetBody::new(format!(
                    "egui::Slider::new(&mut state.value_{id}, {:.3}..={:.3}){}{}{}.text(\"{text}\")",
                    p.min,
                    p.max,
                    if p.logarithmic { ".logarithmic(true)" } else { "" },
                    p.step
                        .and_then(float_lit)
                        .map(|step| format!(".step_by({step})"))
                        .unwrap_or_default(),
                    number_format(p),
                ))
                .sized(),
            ),
            WidgetKind::AngleSelector => Body::Widget(
                WidgetBody::new(format!(
                    "egui::Slider::new(&mut state.angle_{id}, {:.3}..={:.3}).suffix(\"°\").text(\"{text}\")",
                    p.min, p.max
                ))
                .sized(),
            ),
            WidgetKind::ProgressBar => Body::Widget(
                WidgetBody::new(format!(
                    "egui::ProgressBar::new(state.progress_{id}).show_percentage()"
                ))
                .sized(),
            ),
            WidgetKind::Link => Body::Widget(WidgetBody::new(format!(
                "egui::Link::new({})",
                styled("")
            ))),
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
                    "egui::Button::selectable(state.sel_{id}, {})",
                    styled("")
                ))
                .on_click(format!("state.sel_{id} = !state.sel_{id};")),
            ),
            // An absolutely placed separator is a vertical line when its rect is taller than wide;
            // otherwise the layout decides, which is a horizontal line in the placed rect.
            WidgetKind::Separator if height > width => {
                Body::Widget(WidgetBody::new("egui::Separator::default().vertical()".to_owned()))
            }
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
                "egui::Image::new(\"{}\").fit_to_exact_size(egui::vec2({width:.1},{height:.1}))",
                lit(&p.url)
            ))),
            WidgetKind::DragValue => {
                let drag = format!(
                    "egui::DragValue::new(&mut state.drag_{id}).range({:.3}..={:.3}){}{}",
                    p.min,
                    p.max,
                    // egui's default speed is 1.0.
                    match float_lit(p.speed) {
                        Some(speed) if p.speed != 1.0 && p.speed > 0.0 => format!(".speed({speed})"),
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
        for (i, it) in items.iter().enumerate() {{ if ui.button(it).clicked() {{ state.sel_{id} = i; ui.close_kind(egui::UiKind::Menu); }} }}
    }}){button};
}});"#,
                items = items_vec(&p.items),
                button = response_tooltip("response", &tip),
            )),
            // Every radio button gets the tooltip.
            WidgetKind::RadioGroup => Body::Block(format!(
                r#"let items = {items};
for (i, it) in items.iter().enumerate() {{ if ui.add(egui::RadioButton::new(state.sel_{id} == i, it)){tip}.clicked() {{ state.sel_{id} = i; }} }}"#,
                items = items_vec(&p.items),
            )),
            WidgetKind::ComboBox => Body::Block(format!(
                r#"let items = {items};
egui::ComboBox::from_id_salt({id})
    .width({width:.1})
    .selected_text(items.get(state.sel_{id}).cloned().unwrap_or_else(|| "".to_string()))
    .show_ui(ui, |ui| {{
        for (i, it) in items.iter().enumerate() {{ ui.selectable_value(&mut state.sel_{id}, i, it.clone()); }}
    }}){button};"#,
                items = items_vec(&p.items),
                button = response_tooltip("response", &tip),
            )),
            WidgetKind::CollapsingHeader => {
                let open = format!(
                    "egui::CollapsingHeader::new({title}).id_salt((\"collapsing_header\", {id})).default_open(state.open_{id}).show(ui, |ui| {{",
                    title = styled(""),
                );
                let header = response_tooltip("header_response", &tip);
                match children {
                    None => Body::Block(format!(
                        "{open} ui.label(\"… place your inner content here …\"); }}){header};"
                    )),
                    Some(children) => Body::Block(closure_block(
                        &open,
                        &format!("let origin = ui.min_rect().min;\n{}", children.code),
                        &format!("}}){header};"),
                    )),
                }
            }
            WidgetKind::DatePicker => Body::Block(format!(
                "ui.horizontal(|ui| {{ ui.label(\"{text}\"); ui.add(egui_extras::DatePickerButton::new(&mut state.date_{id}).id_salt(\"date_picker_{id}\")){tip}; }});"
            )),
            WidgetKind::ColorPicker => Body::Block(format!(
                "ui.horizontal(|ui| {{ ui.label(\"{text}\"); egui::color_picker::color_edit_button_srgba(ui, &mut state.color_{id}, egui::color_picker::Alpha::OnlyBlend){tip}; }});"
            )),
            // The editor is the control; the scroll area around it has no response.
            WidgetKind::Code => Body::Block(format!(
                "egui::ScrollArea::vertical().id_salt((\"code_scroll\", {id})).auto_shrink([false,false]).show(ui, |ui| {{ ui.add(egui::TextEdit::multiline(&mut state.code_{id}).code_editor().desired_width({width:.1}).desired_rows(8)){tip}; }});"
            )),
            WidgetKind::Tree => {
                let items = if p.items.is_empty() {
                    vec!["Root".into(), "  Child".into()]
                } else {
                    p.items.clone()
                };
                let nodes = nodes_to_literal(&parse_nodes(&items));
                let (bind, overlay) = scroll_area_tooltip(&tip);
                Body::Block(format!(
                    "let nodes: Vec<GenTreeNode> = {nodes}; {bind}egui::ScrollArea::vertical().id_salt((\"tree_scroll\", {id})).auto_shrink([false,false]).show(ui, |ui| {{ let mut path = Vec::new(); gen_show_tree(ui, &nodes, &mut path); }});{overlay}"
                ))
            }
            // The frame's response is registered after its content, so it is hovered with it.
            WidgetKind::Placeholder => {
                let c = p.color;
                Body::Block(format!(
                    "egui::Frame::NONE.fill(egui::Color32::from_rgba_unmultiplied({},{},{},{})).corner_radius(4.0).show(ui, |ui| {{ ui.set_min_size(egui::vec2({width:.1},{height:.1})); ui.centered_and_justified(|ui| ui.label(\"{text}\")); }}){frame};",
                    c[0], c[1], c[2], c[3],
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
                match children {
                    None => Body::Block(format!(
                        "egui::Frame::group(ui.style()).show(ui, |ui| {{ ui.set_min_size(egui::vec2({:.1},{:.1})); ui.{layout}(|ui| {{ {title}{}/* group contents */ }}); }}){frame};",
                        width - 12.0,
                        height - 12.0,
                        if title.is_empty() { "" } else { " " },
                    )),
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
                        // both sides, which is what puts the content origin at the inset.
                        let inset = w.content_inset();
                        let content = format!(
                            "ui.set_min_size(egui::vec2({},{}));\nlet origin = ui.min_rect().min;\n{title}{}",
                            coord((width - 2.0 * inset.x).max(0.0)),
                            coord((height - 2.0 * inset.y).max(0.0)),
                            children.code,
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
                let open = format!(
                    "{bind}egui::ScrollArea::both().id_salt((\"scroll_box\", {id})).max_width({:.1}).max_height({:.1}).auto_shrink([false,false]).show(ui, |ui| {{",
                    width - 4.0,
                    height - 4.0,
                );
                match children {
                    None => Body::Block(format!("{open} ui.label(\"{text}\"); }});{overlay}")),
                    // The scroll area scrolls over what its content allocates: the extent of the
                    // children, wherever their widgets end up using less.
                    Some(children) => Body::Block(closure_block(
                        &open,
                        &format!(
                            "let origin = ui.min_rect().min;\nui.set_min_size(egui::vec2({},{}));\n{}",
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
                            "ui.selectable_value(&mut state.tab_{id}, {i}, \"{}\"){tip}; ",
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
                    Some(children) => {
                        format!("let origin = ui.min_rect().min;\n{}", children.code)
                    }
                },
            },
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

    /// A widget of `kind` at `pos` in the Free area, nested in `parent`.
    fn widget_at(id: u64, kind: WidgetKind, pos: (f32, f32), parent: Option<u64>) -> Widget {
        Widget {
            id: WidgetId::new(id),
            kind,
            pos: pos2(pos.0, pos.1),
            size: kind.default_size(),
            z: id as i32,
            area: DockArea::Free,
            props: kind.default_props(),
            parent: parent.map(WidgetId::new),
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
            "tab_2: usize,",
            "window_3_open: bool,",
            "checked_4: bool,",
            "open_5: bool,",
        ] {
            assert_eq!(
                code.matches(&format!("    {field}\n")).count(),
                1,
                "{field}\n{code}"
            );
        }
    }
}
