//! Widget metadata and defaults used by the palette, inspector, and generator.
//!
//! The builder stores each dropped control as a `Widget` with a stable
//! `WidgetId`, a `WidgetKind`, layout metadata, and serializable
//! `WidgetProps`. These types are public so GUI-free callers (the project
//! operations in [`crate::ops`] and any external tooling) can build and edit
//! projects.

use egui::{Pos2, Rect, Vec2, pos2};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Stable identifier of a widget inside a [`crate::project::Project`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct WidgetId(u64);

impl WidgetId {
    /// Creates an identifier from its raw numeric value.
    pub const fn new(id: u64) -> Self {
        Self(id)
    }

    /// Returns the raw numeric value of the identifier.
    pub const fn get(&self) -> u64 {
        self.0
    }

    /// Returns the identifier as a z-order value (the default draw order of a new widget).
    pub const fn as_z(&self) -> i32 {
        self.0 as i32
    }
}

impl fmt::Display for WidgetId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

/// Region of the preview window a widget is placed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DockArea {
    /// Freely positioned inside the central canvas.
    #[default]
    Free,
    /// Top panel.
    Top,
    /// Bottom panel.
    Bottom,
    /// Left side panel.
    Left,
    /// Right side panel.
    Right,
    /// Central panel.
    Center,
}

impl DockArea {
    /// Returns every dock area.
    pub const fn all() -> &'static [DockArea] {
        &[
            DockArea::Free,
            DockArea::Top,
            DockArea::Bottom,
            DockArea::Left,
            DockArea::Right,
            DockArea::Center,
        ]
    }

    /// Returns the name used in project JSON.
    pub const fn name(&self) -> &'static str {
        match self {
            DockArea::Free => "Free",
            DockArea::Top => "Top",
            DockArea::Bottom => "Bottom",
            DockArea::Left => "Left",
            DockArea::Right => "Right",
            DockArea::Center => "Center",
        }
    }

    /// Returns what the area is.
    pub const fn description(&self) -> &'static str {
        match self {
            DockArea::Free => "Freely positioned inside the central canvas.",
            DockArea::Top => "Top panel.",
            DockArea::Bottom => "Bottom panel.",
            DockArea::Left => "Left side panel.",
            DockArea::Right => "Right side panel.",
            DockArea::Center => "Central panel.",
        }
    }
}

/// High-level palette groups used to organize available widget kinds.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WidgetCategory {
    /// Common text, click, selection, and separator controls.
    Basic,
    /// Controls that accept text, numeric, date, color, or selection input.
    Input,
    /// Passive or feedback-oriented controls.
    Display,
    /// Layout, grouping, and window-like controls.
    Containers,
    /// Invisible containers that place their children in a flow (rows, columns, grids).
    Layout,
    /// Specialized controls with more complex behavior or generated code.
    Advanced,
}

#[allow(dead_code)]
impl WidgetCategory {
    /// Returns all categories in palette display order.
    pub const fn all() -> &'static [WidgetCategory] {
        &[
            WidgetCategory::Basic,
            WidgetCategory::Input,
            WidgetCategory::Display,
            WidgetCategory::Containers,
            WidgetCategory::Layout,
            WidgetCategory::Advanced,
        ]
    }

    /// Returns the human-readable label for this category.
    pub const fn display_name(&self) -> &'static str {
        match self {
            WidgetCategory::Basic => "Basic",
            WidgetCategory::Input => "Input",
            WidgetCategory::Display => "Display",
            WidgetCategory::Containers => "Containers",
            WidgetCategory::Layout => "Layout",
            WidgetCategory::Advanced => "Advanced",
        }
    }

    /// Returns whether this category should be expanded by default.
    pub const fn default_open(&self) -> bool {
        !matches!(self, WidgetCategory::Advanced)
    }
}

/// One control placed on the design canvas.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Widget {
    /// Unique identifier within the project.
    pub id: WidgetId,
    /// Which egui control this widget is.
    pub kind: WidgetKind,
    /// Top-left corner relative to the canvas (or dock area).
    pub pos: Pos2,
    /// Desired size on the canvas.
    pub size: Vec2,
    /// Draw order; higher values are drawn on top.
    pub z: i32,
    /// Dock area the widget belongs to.
    pub area: DockArea,
    /// Kind-specific properties.
    pub props: WidgetProps,
    /// Container this widget is nested in, if any. The link only counts while it is valid: the
    /// parent exists, is a container, lies in the same dock area and does not close a cycle (see
    /// [`crate::project::Project::parent_problems`]). `pos` stays in canvas coordinates, not
    /// relative to the parent.
    #[serde(default)]
    pub parent: Option<WidgetId>,
    /// The Typed name of the widget, if the user (or an agent) gave it one; it is written to the
    /// project file as is. A widget without one has an Auto name, derived from its parent chain,
    /// kind and id and never stored (see [`crate::project::Project::names`]). Set it through
    /// [`crate::ops::rename_widget`], which keeps the Names valid and unique.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl Widget {
    /// Whether this widget places its children in a flow, in list order, by egui's layout (the
    /// x/y of a child then mean nothing): a Layout kind always does, and Group, CollapsingHeader,
    /// Window and ScrollBox do while `flow` is set.
    pub fn places_children_in_flow(&self) -> bool {
        self.kind.is_layout() || (self.kind.has_flow_prop() && self.props.flow)
    }

    /// Design-time content origin of this widget as a container: the offset from the top-left
    /// corner of its rect to the origin of its content, in canvas units (see
    /// [`WidgetKind::content_inset`], which this refines). The generated code and the designer
    /// read it to place the children of the container.
    ///
    /// A CollapsingHeader's body starts below its header row, and the row grows with the title
    /// `text_size`: egui's row is the title's height (about 1.16 times the size plus 1.5 points,
    /// measured against egui 0.33.3 from size 15 to 64, within a point) and at least 18, then
    /// 3 points of spacing. The other kinds do not depend on their props.
    pub fn content_inset(&self) -> Vec2 {
        match self.kind {
            WidgetKind::CollapsingHeader => {
                let title = self
                    .props
                    .text_size
                    .filter(|size| size.is_finite() && *size > 0.0)
                    .map_or(0.0, |size| 1.163 * size + 1.55);
                Vec2::new(
                    COLLAPSING_HEADER_CONTENT_INSET.x,
                    title.max(COLLAPSING_HEADER_MIN_ROW) + COLLAPSING_HEADER_SPACING,
                )
            }
            kind => kind.content_inset(),
        }
    }

    /// The content of this widget as a container placing its children by x/y, when its rect is
    /// `rect` (canvas coordinates): from the content origin ([`Self::content_inset`]) to the far
    /// edge of the content ([`WidgetKind::content_end_inset`]). A filled child stretches to its
    /// far edge (see [`Self::filled_size`]).
    pub fn content_rect_in(&self, rect: Rect) -> Rect {
        let min = rect.min + self.content_inset();
        let max = rect.max - self.kind.content_end_inset();
        Rect::from_min_max(min, max.max(min))
    }

    /// [`Self::content_rect_in`] its own rect.
    pub fn content_rect(&self) -> Rect {
        self.content_rect_in(Rect::from_min_size(self.pos, self.size))
    }

    /// Whether `fill_width` or `fill_height` is set.
    pub fn fills(&self) -> bool {
        self.props.fill_width || self.props.fill_height
    }

    /// The size this widget is drawn at, given `room`: the space from its top-left corner to the
    /// far edge of its parent's content when it is placed by x/y (the Canvas, or the dock panel,
    /// for a root), or the space left in the layout when it is in a flow. A filled axis
    /// (`fill_width`, `fill_height`) takes the room on that axis, never less than zero; the other
    /// axis keeps the widget's own size. This is the one rule of Fill: the canvas, the PNG
    /// renderer, the layout warnings and Fit to parent read it, and the generated code computes
    /// the same from the space egui has left (`ui.available_size()`).
    pub fn filled_size(&self, room: Vec2) -> Vec2 {
        Vec2::new(
            if self.props.fill_width {
                room.x.max(0.0)
            } else {
                self.size.x
            },
            if self.props.fill_height {
                room.y.max(0.0)
            } else {
                self.size.y
            },
        )
    }
}

/// The strict Rust keywords (up to the 2024 edition). No Name may be one, since a Name becomes a
/// field of the generated state struct.
const STRICT_KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "self", "Self", "static", "struct", "super", "trait", "true", "type",
    "unsafe", "use", "where", "while",
];

/// The reserved Rust keywords (up to the 2024 edition), refused as Names like the strict ones.
const RESERVED_KEYWORDS: &[&str] = &[
    "abstract", "become", "box", "do", "final", "gen", "macro", "override", "priv", "try",
    "typeof", "unsized", "virtual", "yield",
];

/// Why `name` cannot be a widget's Name, or `None` when it can: a Name is not empty, holds only
/// ASCII lowercase letters, digits and `_`, does not start with a digit, is not `_` alone and is
/// not a Rust keyword (strict or reserved), so it is a snake_case Rust identifier.
pub fn name_problem(name: &str) -> Option<String> {
    if name.is_empty() {
        return Some("a name cannot be empty".to_owned());
    }
    if let Some(c) = name
        .chars()
        .find(|c| !(c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_'))
    {
        return Some(format!(
            "`{name}` holds {c:?}: a name uses only lowercase ASCII letters, digits and `_`"
        ));
    }
    if name.starts_with(|c: char| c.is_ascii_digit()) {
        return Some(format!("`{name}` starts with a digit"));
    }
    if name == "_" {
        return Some("`_` alone is not an identifier".to_owned());
    }
    if STRICT_KEYWORDS.contains(&name) || RESERVED_KEYWORDS.contains(&name) {
        return Some(format!("`{name}` is a Rust keyword"));
    }
    None
}

/// Whether `name` can be a widget's Name; see [`name_problem`] for the rules.
pub fn is_valid_name(name: &str) -> bool {
    name_problem(name).is_none()
}

/// `name` itself when it is free, otherwise the first free `<base>_<n>`: a `name` that already
/// ends in `_<number>` counts up from that number (`ok_2` gives `ok_3`), any other from 2 (`ok`
/// gives `ok_2`). This is the Name a copy of a widget with a Typed name gets. A valid `name`
/// gives a valid Name.
pub fn next_free_name(name: &str, is_taken: impl Fn(&str) -> bool) -> String {
    if !is_taken(name) {
        return name.to_owned();
    }
    let (base, start) = match name.rsplit_once('_') {
        Some((base, digits))
            if !base.is_empty()
                && !digits.is_empty()
                && digits.bytes().all(|b| b.is_ascii_digit()) =>
        {
            (
                base,
                digits.parse::<u64>().map_or(2, |n| n.saturating_add(1)),
            )
        }
        _ => (name, 2),
    };
    (start..)
        .map(|n| format!("{base}_{n}"))
        .find(|candidate| !is_taken(candidate))
        .unwrap_or_else(|| format!("{name}_2"))
}

/// The egui control a [`Widget`] represents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "t", content = "c")]
pub enum WidgetKind {
    /// Drop-down menu button.
    MenuButton,
    /// Plain text label.
    Label,
    /// Large heading text.
    Heading,
    /// Small secondary text.
    Small,
    /// Monospace text.
    Monospace,
    /// Clickable button.
    Button,
    /// Button with an icon and text.
    ImageTextButton,
    /// Checkbox with a label.
    Checkbox,
    /// Single-line text input.
    TextEdit,
    /// Multi-line text input.
    TextArea,
    /// Numeric slider.
    Slider,
    /// Progress bar.
    ProgressBar,
    /// Group of radio buttons.
    RadioGroup,
    /// Clickable link-style label.
    Link,
    /// Hyperlink to a URL.
    Hyperlink,
    /// Label that can be toggled selected.
    SelectableLabel,
    /// Drop-down selection box.
    ComboBox,
    /// Horizontal separator line.
    Separator,
    /// Collapsible section header.
    CollapsingHeader,
    /// Date picker button.
    DatePicker,
    /// Angle selection control.
    AngleSelector,
    /// Password text input.
    Password,
    /// Tree of nested labels.
    Tree,
    /// Compact draggable numeric input.
    DragValue,
    /// Loading spinner.
    Spinner,
    /// RGBA color picker.
    ColorPicker,
    /// Monospace code editor.
    Code,
    /// Image placeholder with a URI.
    Image,
    /// Colored rectangle for layout mockups.
    Placeholder,
    /// Bordered container with a title.
    Group,
    /// Scrollable content area.
    ScrollBox,
    /// Tab selection bar.
    TabBar,
    /// Multi-column layout container.
    Columns,
    /// Floating window with a title bar.
    Window,
    /// Invisible container that places its children in a row, left to right.
    Horizontal,
    /// Invisible container that places its children in a column, top to bottom.
    Vertical,
    /// Invisible container that places its children in a row that wraps onto the next line.
    HorizontalWrapped,
    /// Invisible container that places its children in a row, right to left.
    RightToLeft,
    /// Invisible container that places its children in a grid with a fixed column count.
    Grid,
}

/// Content origin of a [`WidgetKind::Group`] frame: the inner margin (6) and the stroke (1) of
/// `egui::Frame::group`.
const GROUP_CONTENT_INSET: Vec2 = Vec2::new(7.0, 7.0);

/// Content origin of a [`WidgetKind::CollapsingHeader`] body with the default title size: the
/// indent of the body (`spacing.indent`, 18) and the header row (18) plus `item_spacing.y` (3).
const COLLAPSING_HEADER_CONTENT_INSET: Vec2 = Vec2::new(18.0, 21.0);

/// Height of the header row of a collapsing header, at least this (`interact_size.y`).
const COLLAPSING_HEADER_MIN_ROW: f32 = 18.0;

/// Vertical space between the header row and the body of a collapsing header
/// (`item_spacing.y`).
const COLLAPSING_HEADER_SPACING: f32 = 3.0;

/// Content origin of a [`WidgetKind::Window`]: the window margin (6) and the stroke (1) on the
/// left, and the title bar (the heading font height plus the window margin) and the stroke
/// below it on top.
const WINDOW_CONTENT_INSET: Vec2 = Vec2::new(7.0, 40.7);

/// Far edge of the content of a [`WidgetKind::Window`] frame on the canvas: the window margin (6)
/// and the stroke (1) on the right and at the bottom.
const WINDOW_CONTENT_END_INSET: Vec2 = Vec2::new(7.0, 7.0);

/// Far edge of the content of a [`WidgetKind::ScrollBox`]: its scroll area is 4 points narrower
/// and lower than its rect (`max_width(width - 4)`, `max_height(height - 4)`).
const SCROLL_BOX_CONTENT_END_INSET: Vec2 = Vec2::new(4.0, 4.0);

impl WidgetKind {
    /// Whether widgets of this kind are containers: they can hold other widgets as children (see
    /// [`Widget::parent`]).
    pub const fn is_container(&self) -> bool {
        self.is_layout()
            || matches!(
                self,
                WidgetKind::Group
                    | WidgetKind::CollapsingHeader
                    | WidgetKind::Window
                    | WidgetKind::ScrollBox
            )
    }

    /// Whether this kind is a Layout kind: an invisible container whose only job is to place its
    /// children in a flow (Horizontal, Vertical, HorizontalWrapped, RightToLeft, Grid). It always
    /// places them in order, so it has no `flow` prop.
    pub const fn is_layout(&self) -> bool {
        matches!(
            self,
            WidgetKind::Horizontal
                | WidgetKind::Vertical
                | WidgetKind::HorizontalWrapped
                | WidgetKind::RightToLeft
                | WidgetKind::Grid
        )
    }

    /// Whether this kind is a visible container with a `flow` prop: Group, CollapsingHeader,
    /// Window and ScrollBox.
    pub const fn has_flow_prop(&self) -> bool {
        self.is_container() && !self.is_layout()
    }

    /// Design-time content origin of a container: the offset, in canvas units, from the top-left
    /// corner of its rect to the origin of its content. A child at canvas position `pos` of a
    /// container at `container.pos` is placed at `pos - container.pos - inset` from the origin of
    /// the container's content in the generated code. The designer and the generator both read
    /// these constants, so they agree on where the children are.
    ///
    /// The values are what egui 0.33 lays out with its default style and fonts: a `Frame::group`
    /// (Group), the indented body below the header row of a `CollapsingHeader`, and the content
    /// below the title bar of a `Window`. A `ScrollArea` (ScrollBox) starts its content at its own
    /// corner. Every other kind has no content and returns zero.
    ///
    /// This is the inset of a widget with the default styling. The header row of a
    /// CollapsingHeader grows with the size of its title, so use [`Widget::content_inset`], which
    /// knows the props, for a widget at hand.
    pub const fn content_inset(&self) -> Vec2 {
        match self {
            WidgetKind::Group => GROUP_CONTENT_INSET,
            WidgetKind::CollapsingHeader => COLLAPSING_HEADER_CONTENT_INSET,
            WidgetKind::Window => WINDOW_CONTENT_INSET,
            _ => Vec2::ZERO,
        }
    }

    /// The far edge of the content of a container: the offset, in canvas units, from the
    /// bottom-right corner of its rect back to the bottom-right corner of its content, where a
    /// filled child placed by x/y ends. A `Frame::group` (Group) and the window frame (Window)
    /// have their margin and stroke there, a ScrollBox its 4 points of slack; a CollapsingHeader
    /// body reaches the edge of the rect. Every other kind returns zero.
    pub const fn content_end_inset(&self) -> Vec2 {
        match self {
            WidgetKind::Group => GROUP_CONTENT_INSET,
            WidgetKind::Window => WINDOW_CONTENT_END_INSET,
            WidgetKind::ScrollBox => SCROLL_BOX_CONTENT_END_INSET,
            _ => Vec2::ZERO,
        }
    }

    /// The base of the Auto name of a widget of this kind, which `_<id>` follows: the prefix of
    /// the generated state field (`text` for a TextEdit, `checked` for a Checkbox, `window` for a
    /// Window, whose field is `<name>_open`), and the kind in snake_case for the kinds that keep
    /// no state (`label`, `image_text_button`, `group`).
    pub const fn field_base(&self) -> &'static str {
        match self {
            WidgetKind::TextEdit => "text",
            WidgetKind::Password => "pass",
            WidgetKind::TextArea => "textarea",
            WidgetKind::Code => "code",
            WidgetKind::Checkbox => "checked",
            WidgetKind::SelectableLabel
            | WidgetKind::RadioGroup
            | WidgetKind::ComboBox
            | WidgetKind::MenuButton => "sel",
            WidgetKind::CollapsingHeader => "open",
            WidgetKind::Window => "window",
            WidgetKind::Slider => "value",
            WidgetKind::ProgressBar => "progress",
            WidgetKind::AngleSelector => "angle",
            WidgetKind::DragValue => "drag",
            WidgetKind::TabBar => "tab",
            WidgetKind::DatePicker => "date",
            WidgetKind::ColorPicker => "color",
            // These kinds keep no state: the kind in snake_case.
            WidgetKind::Label => "label",
            WidgetKind::Small => "small",
            WidgetKind::Monospace => "monospace",
            WidgetKind::Heading => "heading",
            WidgetKind::Button => "button",
            WidgetKind::ImageTextButton => "image_text_button",
            WidgetKind::Link => "link",
            WidgetKind::Hyperlink => "hyperlink",
            WidgetKind::Separator => "separator",
            WidgetKind::Tree => "tree",
            WidgetKind::Spinner => "spinner",
            WidgetKind::Image => "image",
            WidgetKind::Placeholder => "placeholder",
            WidgetKind::Group => "group",
            WidgetKind::ScrollBox => "scroll_box",
            WidgetKind::Columns => "columns",
            WidgetKind::Horizontal => "horizontal",
            WidgetKind::Vertical => "vertical",
            WidgetKind::HorizontalWrapped => "horizontal_wrapped",
            WidgetKind::RightToLeft => "right_to_left",
            WidgetKind::Grid => "grid",
        }
    }

    /// The short code a visible container of this kind adds, followed by its id, to the Auto
    /// names of the widgets nested in it: `w` (Window), `g` (Group), `ch` (CollapsingHeader) and
    /// `sb` (ScrollBox). Layout kinds, being invisible, and the kinds that hold no children have
    /// none.
    pub const fn name_code(&self) -> Option<&'static str> {
        match self {
            WidgetKind::Window => Some("w"),
            WidgetKind::Group => Some("g"),
            WidgetKind::CollapsingHeader => Some("ch"),
            WidgetKind::ScrollBox => Some("sb"),
            _ => None,
        }
    }

    /// Returns the category this widget belongs to (for palette organization)
    #[allow(dead_code)]
    pub const fn category(&self) -> WidgetCategory {
        match self {
            // Basic: simple display and interaction elements
            WidgetKind::Label
            | WidgetKind::Button
            | WidgetKind::ImageTextButton
            | WidgetKind::Checkbox
            | WidgetKind::Link
            | WidgetKind::Hyperlink
            | WidgetKind::SelectableLabel
            | WidgetKind::Separator => WidgetCategory::Basic,

            // Input: user data entry widgets
            WidgetKind::TextEdit
            | WidgetKind::TextArea
            | WidgetKind::Password
            | WidgetKind::Slider
            | WidgetKind::DragValue
            | WidgetKind::ComboBox
            | WidgetKind::RadioGroup
            | WidgetKind::DatePicker
            | WidgetKind::AngleSelector
            | WidgetKind::ColorPicker => WidgetCategory::Input,

            // Display: output and feedback widgets
            WidgetKind::Heading
            | WidgetKind::Small
            | WidgetKind::Monospace
            | WidgetKind::ProgressBar
            | WidgetKind::Spinner
            | WidgetKind::Image
            | WidgetKind::Placeholder => WidgetCategory::Display,

            // Containers: layout and grouping widgets
            WidgetKind::Group
            | WidgetKind::ScrollBox
            | WidgetKind::Columns
            | WidgetKind::TabBar
            | WidgetKind::Window
            | WidgetKind::CollapsingHeader => WidgetCategory::Containers,

            // Layout: invisible containers that place their children in a flow
            WidgetKind::Horizontal
            | WidgetKind::Vertical
            | WidgetKind::HorizontalWrapped
            | WidgetKind::RightToLeft
            | WidgetKind::Grid => WidgetCategory::Layout,

            // Advanced: complex or specialized widgets
            WidgetKind::MenuButton | WidgetKind::Tree | WidgetKind::Code => {
                WidgetCategory::Advanced
            }
        }
    }

    /// Returns the display name for this widget kind (used in palette)
    #[allow(dead_code)]
    pub const fn display_name(&self) -> &'static str {
        match self {
            WidgetKind::MenuButton => "Menu Button",
            WidgetKind::Label => "Label",
            WidgetKind::Heading => "Heading",
            WidgetKind::Small => "Small",
            WidgetKind::Monospace => "Monospace",
            WidgetKind::Button => "Button",
            WidgetKind::ImageTextButton => "Image + Text Button",
            WidgetKind::Checkbox => "Checkbox",
            WidgetKind::TextEdit => "TextEdit",
            WidgetKind::TextArea => "Text Area",
            WidgetKind::Slider => "Slider",
            WidgetKind::ProgressBar => "ProgressBar",
            WidgetKind::RadioGroup => "Radio Group",
            WidgetKind::Link => "Link",
            WidgetKind::Hyperlink => "Hyperlink",
            WidgetKind::SelectableLabel => "Selectable Label",
            WidgetKind::ComboBox => "Combo Box",
            WidgetKind::Separator => "Separator",
            WidgetKind::CollapsingHeader => "Collapsing Header",
            WidgetKind::DatePicker => "Date Picker",
            WidgetKind::AngleSelector => "Angle Selector",
            WidgetKind::Password => "Password",
            WidgetKind::Tree => "Tree",
            WidgetKind::DragValue => "Drag Value",
            WidgetKind::Spinner => "Spinner",
            WidgetKind::ColorPicker => "Color Picker",
            WidgetKind::Code => "Code Editor",
            WidgetKind::Image => "Image",
            WidgetKind::Placeholder => "Placeholder",
            WidgetKind::Group => "Group",
            WidgetKind::ScrollBox => "Scroll Box",
            WidgetKind::TabBar => "Tab Bar",
            WidgetKind::Columns => "Columns",
            WidgetKind::Window => "Window",
            WidgetKind::Horizontal => "Horizontal",
            WidgetKind::Vertical => "Vertical",
            WidgetKind::HorizontalWrapped => "Horizontal Wrapped",
            WidgetKind::RightToLeft => "Right To Left",
            WidgetKind::Grid => "Grid",
        }
    }

    /// Returns a one-line description of the egui control this kind generates.
    pub const fn description(&self) -> &'static str {
        match self {
            WidgetKind::MenuButton => "Drop-down menu button.",
            WidgetKind::Label => {
                "Plain text label. Uses the text style props text_color, text_size, weak, strong and italics."
            }
            WidgetKind::Heading => {
                "Large heading text. Uses the text style props text_color, text_size, weak, strong and italics."
            }
            WidgetKind::Small => {
                "Small secondary text. Uses the text style props text_color, text_size, weak, strong and italics."
            }
            WidgetKind::Monospace => {
                "Monospace text. Uses the text style props text_color, text_size, weak, strong and italics."
            }
            WidgetKind::Button => {
                "Clickable button. Uses the text style props text_color, text_size, weak, strong and italics."
            }
            WidgetKind::ImageTextButton => {
                "Button with an icon and text. Uses the text style props text_color, text_size, weak, strong and italics."
            }
            WidgetKind::Checkbox => {
                "Checkbox with a label. Uses the text style props text_color, text_size, weak, strong and italics."
            }
            WidgetKind::TextEdit => {
                "Single-line text input. `text` is the initial value, `hint` the placeholder."
            }
            WidgetKind::TextArea => {
                "Multi-line text input. `text` is the initial value, `hint` the placeholder."
            }
            WidgetKind::Slider => {
                "Numeric slider. Uses the number format props prefix, suffix, decimals, step and logarithmic."
            }
            WidgetKind::ProgressBar => "Progress bar.",
            WidgetKind::RadioGroup => "Group of radio buttons.",
            WidgetKind::Link => {
                "Clickable link-style label. Uses the text style props text_color, text_size, weak, strong and italics."
            }
            WidgetKind::Hyperlink => "Hyperlink to a URL.",
            WidgetKind::SelectableLabel => {
                "Label that can be toggled selected. Uses the text style props text_color, text_size, weak, strong and italics."
            }
            WidgetKind::ComboBox => "Drop-down selection box.",
            WidgetKind::Separator => {
                "Separator line: horizontal, or vertical when the widget is taller than wide."
            }
            WidgetKind::CollapsingHeader => {
                "Collapsible section header. Uses the text style props text_color, text_size, weak, strong and italics. With `flow` true its children are placed in order below the header, otherwise at their own x/y."
            }
            WidgetKind::DatePicker => "Date picker button.",
            WidgetKind::AngleSelector => {
                "Angle selection control: a slider in degrees that always shows the degree sign."
            }
            WidgetKind::Password => {
                "Password text input. `text` is the initial value, `hint` the placeholder."
            }
            WidgetKind::Tree => "Tree of nested labels.",
            WidgetKind::DragValue => {
                "Compact draggable numeric input; `text` is the label on its left. Uses the number format props prefix, suffix, decimals and speed."
            }
            WidgetKind::Spinner => {
                "Loading spinner; `text`, when not empty, is a label shown beside it."
            }
            WidgetKind::ColorPicker => "RGBA color picker.",
            WidgetKind::Code => "Monospace code editor.",
            WidgetKind::Image => "Image placeholder with a URI.",
            WidgetKind::Placeholder => "Colored rectangle for layout mockups.",
            WidgetKind::Group => {
                "Bordered container with a title. Uses (on the title) the text style props text_color, text_size, weak, strong and italics. With `flow` true its children are placed in order by the group's layout (`horizontal` lays them out in a row), otherwise at their own x/y."
            }
            WidgetKind::ScrollBox => {
                "Scrollable content area. With `flow` true its children are placed in order by the scroll area's layout, otherwise at their own x/y."
            }
            WidgetKind::TabBar => "Tab selection bar.",
            WidgetKind::Columns => "Multi-column layout container.",
            WidgetKind::Window => {
                "Floating window with a title bar. With `flow` true its children are placed in order by the window's layout, otherwise at their own x/y."
            }
            WidgetKind::Horizontal => {
                "Invisible layout: its children (in list order) are placed left to right, `ui.horizontal`. Placed by x/y and size only when it is not itself in a flow. Has no tooltip of its own: put tooltips on the children."
            }
            WidgetKind::Vertical => {
                "Invisible layout: its children (in list order) are placed top to bottom, `ui.vertical`. Placed by x/y and size only when it is not itself in a flow. Has no tooltip of its own: put tooltips on the children."
            }
            WidgetKind::HorizontalWrapped => {
                "Invisible layout: its children (in list order) are placed left to right and wrap onto the next line, `ui.horizontal_wrapped`. Placed by x/y and size only when it is not itself in a flow. Has no tooltip of its own: put tooltips on the children."
            }
            WidgetKind::RightToLeft => {
                "Invisible layout: its children (in list order) are placed right to left, `Layout::right_to_left`. Placed by x/y and size only when it is not itself in a flow. Has no tooltip of its own: put tooltips on the children."
            }
            WidgetKind::Grid => {
                "Invisible layout: its children (in list order) fill a grid row by row with `columns` columns, `egui::Grid`; `striped` shades every other row. Placed by x/y and size only when it is not itself in a flow. Has no tooltip of its own: put tooltips on the children."
            }
        }
    }

    /// Returns all widget kinds in a given category
    #[allow(dead_code)]
    pub fn widgets_in_category(category: WidgetCategory) -> Vec<WidgetKind> {
        Self::all()
            .iter()
            .filter(|k| k.category() == category)
            .copied()
            .collect()
    }

    /// Returns all widget kinds
    #[allow(dead_code)]
    pub const fn all() -> &'static [WidgetKind] {
        &[
            WidgetKind::Label,
            WidgetKind::Button,
            WidgetKind::ImageTextButton,
            WidgetKind::Checkbox,
            WidgetKind::Link,
            WidgetKind::Hyperlink,
            WidgetKind::SelectableLabel,
            WidgetKind::Separator,
            WidgetKind::TextEdit,
            WidgetKind::TextArea,
            WidgetKind::Password,
            WidgetKind::Slider,
            WidgetKind::DragValue,
            WidgetKind::ComboBox,
            WidgetKind::RadioGroup,
            WidgetKind::DatePicker,
            WidgetKind::AngleSelector,
            WidgetKind::ColorPicker,
            WidgetKind::Heading,
            WidgetKind::Small,
            WidgetKind::Monospace,
            WidgetKind::ProgressBar,
            WidgetKind::Spinner,
            WidgetKind::Image,
            WidgetKind::Placeholder,
            WidgetKind::Group,
            WidgetKind::ScrollBox,
            WidgetKind::Columns,
            WidgetKind::TabBar,
            WidgetKind::Window,
            WidgetKind::CollapsingHeader,
            WidgetKind::MenuButton,
            WidgetKind::Tree,
            WidgetKind::Code,
            WidgetKind::Horizontal,
            WidgetKind::Vertical,
            WidgetKind::HorizontalWrapped,
            WidgetKind::RightToLeft,
            WidgetKind::Grid,
        ]
    }

    /// Returns the default size for a widget of this kind.
    /// Centralized to avoid duplication between spawn_widget and ghost preview.
    pub fn default_size(&self) -> egui::Vec2 {
        use egui::vec2;
        match self {
            WidgetKind::MenuButton => vec2(180.0, 28.0),
            WidgetKind::Label => vec2(140.0, 24.0),
            WidgetKind::Button => vec2(160.0, 32.0),
            WidgetKind::ImageTextButton => vec2(200.0, 36.0),
            WidgetKind::Checkbox => vec2(160.0, 28.0),
            WidgetKind::TextEdit => vec2(220.0, 36.0),
            WidgetKind::Slider => vec2(220.0, 24.0),
            WidgetKind::ProgressBar => vec2(220.0, 20.0),
            WidgetKind::RadioGroup => vec2(200.0, 80.0),
            WidgetKind::Link => vec2(160.0, 20.0),
            WidgetKind::Hyperlink => vec2(200.0, 20.0),
            WidgetKind::SelectableLabel => vec2(180.0, 24.0),
            WidgetKind::ComboBox => vec2(220.0, 28.0),
            WidgetKind::Separator => vec2(220.0, 8.0),
            WidgetKind::CollapsingHeader => vec2(260.0, 80.0),
            WidgetKind::DatePicker => vec2(200.0, 28.0),
            WidgetKind::AngleSelector => vec2(220.0, 28.0),
            WidgetKind::Password => vec2(220.0, 36.0),
            WidgetKind::Tree => vec2(260.0, 200.0),
            WidgetKind::TextArea => vec2(280.0, 120.0),
            WidgetKind::DragValue => vec2(180.0, 24.0),
            WidgetKind::Spinner => vec2(32.0, 32.0),
            WidgetKind::ColorPicker => vec2(200.0, 28.0),
            WidgetKind::Code => vec2(300.0, 150.0),
            WidgetKind::Heading => vec2(200.0, 32.0),
            WidgetKind::Small => vec2(120.0, 20.0),
            WidgetKind::Monospace => vec2(140.0, 20.0),
            WidgetKind::Image => vec2(150.0, 150.0),
            WidgetKind::Placeholder => vec2(200.0, 100.0),
            WidgetKind::Group => vec2(250.0, 150.0),
            WidgetKind::ScrollBox => vec2(200.0, 150.0),
            WidgetKind::TabBar => vec2(300.0, 32.0),
            WidgetKind::Columns => vec2(300.0, 120.0),
            WidgetKind::Window => vec2(280.0, 180.0),
            WidgetKind::Horizontal => vec2(300.0, 36.0),
            WidgetKind::Vertical => vec2(200.0, 120.0),
            WidgetKind::HorizontalWrapped => vec2(300.0, 72.0),
            WidgetKind::RightToLeft => vec2(300.0, 36.0),
            WidgetKind::Grid => vec2(300.0, 100.0),
        }
    }

    /// Returns the default properties for a widget of this kind.
    pub fn default_props(&self) -> WidgetProps {
        match self {
            WidgetKind::MenuButton => {
                let mut p = WidgetProps {
                    text: "Menu".into(),
                    ..Default::default()
                };
                p.items = vec!["First".into(), "Second".into(), "Third".into()];
                p.selected = 0;
                p
            }
            WidgetKind::Label => WidgetProps {
                text: "Label".into(),
                ..Default::default()
            },
            WidgetKind::Button => WidgetProps {
                text: "Button".into(),
                ..Default::default()
            },
            WidgetKind::ImageTextButton => WidgetProps {
                text: "Button".into(),
                icon: "🖼️".into(),
                ..Default::default()
            },
            WidgetKind::Checkbox => WidgetProps {
                text: "Checkbox".into(),
                ..Default::default()
            },
            WidgetKind::TextEdit => WidgetProps {
                text: "".into(),
                hint: "Type here".into(),
                ..Default::default()
            },
            WidgetKind::Slider => WidgetProps {
                text: "Value".into(),
                min: 0.0,
                max: 100.0,
                value: 42.0,
                checked: false,
                ..Default::default()
            },
            WidgetKind::ProgressBar => WidgetProps {
                text: "".into(),
                value: 0.25,
                min: 0.0,
                max: 1.0,
                checked: false,
                ..Default::default()
            },
            WidgetKind::RadioGroup => {
                let mut p = WidgetProps {
                    text: "Radio Group".into(),
                    ..Default::default()
                };
                p.items = vec!["Option A".into(), "Option B".into(), "Option C".into()];
                p.selected = 0;
                p
            }
            WidgetKind::Link => WidgetProps {
                text: "Link text".into(),
                ..Default::default()
            },
            WidgetKind::Hyperlink => WidgetProps {
                text: "Open website".into(),
                url: "https://example.com".into(),
                ..Default::default()
            },
            WidgetKind::SelectableLabel => WidgetProps {
                text: "Selectable".into(),
                checked: false,
                ..Default::default()
            },
            WidgetKind::ComboBox => {
                let mut p = WidgetProps {
                    text: "Choose one".into(),
                    ..Default::default()
                };
                p.items = vec!["Red".into(), "Green".into(), "Blue".into()];
                p.selected = 0;
                p
            }
            WidgetKind::Separator => WidgetProps::default(),
            WidgetKind::CollapsingHeader => WidgetProps {
                text: "Section".into(),
                checked: true, // default open
                flow: true,
                ..Default::default()
            },
            WidgetKind::DatePicker => WidgetProps {
                text: "Pick a date".into(),
                year: 2025,
                month: 1,
                day: 1,
                ..Default::default()
            },
            WidgetKind::AngleSelector => WidgetProps {
                text: "Angle (deg)".into(),
                min: 0.0,
                max: 360.0,
                value: 45.0,
                ..Default::default()
            },
            WidgetKind::Password => WidgetProps {
                text: "".into(),
                hint: "password".into(),
                ..Default::default()
            },
            WidgetKind::Tree => {
                let mut p = WidgetProps {
                    text: "Tree".into(),
                    ..Default::default()
                };
                // Indentation (two spaces = one level) to define hierarchy
                p.items = vec![
                    "Animals".into(),
                    "  Mammals".into(),
                    "    Dogs".into(),
                    "    Cats".into(),
                    "  Birds".into(),
                    "Plants".into(),
                    "  Trees".into(),
                    "  Flowers".into(),
                ];
                p
            }
            WidgetKind::TextArea => WidgetProps {
                text: "Multi-line\ntext here".into(),
                ..Default::default()
            },
            WidgetKind::DragValue => WidgetProps {
                text: "Value".into(),
                value: 42.0,
                min: 0.0,
                max: 100.0,
                ..Default::default()
            },
            WidgetKind::Spinner => WidgetProps {
                text: "".into(),
                ..Default::default()
            },
            WidgetKind::ColorPicker => WidgetProps {
                text: "Color".into(),
                color: [100, 149, 237, 255],
                ..Default::default()
            },
            WidgetKind::Code => WidgetProps {
                text: "fn main() {\n    println!(\"Hello\");\n}".into(),
                ..Default::default()
            },
            WidgetKind::Heading => WidgetProps {
                text: "Heading".into(),
                ..Default::default()
            },
            WidgetKind::Small => WidgetProps {
                text: "Small text".into(),
                ..Default::default()
            },
            WidgetKind::Monospace => WidgetProps {
                text: "code_value".into(),
                ..Default::default()
            },
            WidgetKind::Image => WidgetProps {
                text: "image.png".into(),
                url: "file://image.png".into(),
                ..Default::default()
            },
            WidgetKind::Placeholder => WidgetProps {
                text: "Placeholder".into(),
                color: [128, 128, 128, 128],
                ..Default::default()
            },
            WidgetKind::Group => WidgetProps {
                text: "Group".into(),
                flow: true,
                ..Default::default()
            },
            WidgetKind::ScrollBox => WidgetProps {
                text: "Scroll content here...".into(),
                flow: true,
                ..Default::default()
            },
            WidgetKind::TabBar => WidgetProps {
                items: vec!["Tab 1".into(), "Tab 2".into(), "Tab 3".into()],
                selected: 0,
                ..Default::default()
            },
            WidgetKind::Columns => WidgetProps {
                text: "Column content".into(),
                columns: 2,
                ..Default::default()
            },
            WidgetKind::Window => WidgetProps {
                text: "Window Title".into(),
                flow: true,
                ..Default::default()
            },
            WidgetKind::Horizontal
            | WidgetKind::Vertical
            | WidgetKind::HorizontalWrapped
            | WidgetKind::RightToLeft => WidgetProps {
                text: self.display_name().into(),
                ..Default::default()
            },
            WidgetKind::Grid => WidgetProps {
                text: "Grid".into(),
                columns: 2,
                striped: true,
                ..Default::default()
            },
        }
    }
}

/// Kind-specific properties of a [`Widget`]; unused fields are ignored by a given kind.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WidgetProps {
    /// Label, button or text-input text.
    pub text: String,
    /// Checked state (checkbox).
    pub checked: bool,
    /// Current value (slider, progress bar, drag value).
    pub value: f32,
    /// Minimum value (slider, drag value).
    pub min: f32,
    /// Maximum value (slider, drag value).
    pub max: f32,
    /// Entries for list-based widgets (radio group, combo box, tree, tab bar).
    pub items: Vec<String>,
    /// Index of the selected entry.
    pub selected: usize,
    /// Target URL (hyperlink, image).
    pub url: String,
    /// Year of the stored date.
    pub year: i32,
    /// Month of the stored date (1-12).
    pub month: u32,
    /// Day of the stored date (1-31).
    pub day: u32,
    /// Icon text (image-text button).
    pub icon: String,
    /// RGBA color, 0-255 per channel.
    pub color: [u8; 4],
    /// Optional tooltip text (empty for none).
    pub tooltip: String,
    /// Lay out children horizontally (group).
    pub horizontal: bool,
    /// Whether the widget is enabled.
    pub enabled: bool,
    /// Column count (columns widget, grid).
    pub columns: usize,
    /// Placeholder shown while a text input is empty.
    pub hint: String,
    /// Text shown before the number (drag value, slider).
    pub prefix: String,
    /// Text shown after the number (drag value, slider).
    pub suffix: String,
    /// Fixed number of decimals shown (drag value, slider); `None` for automatic.
    pub decimals: Option<usize>,
    /// Step the value snaps to (slider); `None` for continuous.
    pub step: Option<f64>,
    /// Drag speed in value units per pixel (drag value).
    pub speed: f64,
    /// Logarithmic scale (slider).
    pub logarithmic: bool,
    /// Tooltip shown while the widget is disabled (empty for none).
    pub disabled_tooltip: String,
    /// RGBA text color; `None` keeps the theme color.
    pub text_color: Option<[u8; 4]>,
    /// Weak (dimmed) text.
    pub weak: bool,
    /// Strong (emphasized) text.
    pub strong: bool,
    /// Italic text.
    pub italics: bool,
    /// Text size in points; `None` keeps the style's size.
    pub text_size: Option<f32>,
    /// Place the children in order by the container's layout instead of at their own x/y (group,
    /// collapsing header, window, scroll box; a layout kind always does).
    pub flow: bool,
    /// Shade every other row (grid).
    pub striped: bool,
    /// Fill the width of the parent: placed by x/y, the widget stretches from its x to the far
    /// edge of its parent's content (the Canvas, or the dock panel, for a root); in a flow it
    /// takes the width left. See [`Widget::filled_size`].
    pub fill_width: bool,
    /// Fill the height of the parent, as `fill_width` does the width.
    pub fill_height: bool,
    /// Lock the size against resizing: the canvas shows no resize handles (GUI canvas only).
    pub lock_size: bool,
    /// Lock the position against moving: the canvas does not drag it, and its resize handles keep
    /// its top-left corner (GUI canvas only).
    pub lock_position: bool,
    /// Keep the aspect ratio while resizing with the handles of the canvas (GUI canvas only).
    pub keep_aspect: bool,
}

impl WidgetProps {
    /// `text` as an `egui::RichText` styled by `text_color`, `text_size`, `weak`, `strong` and
    /// `italics`; unset props leave it plain. Used by the canvas for the text kinds.
    pub fn rich_text(&self, text: impl Into<String>) -> egui::RichText {
        let mut rich = egui::RichText::new(text);
        if let Some([r, g, b, a]) = self.text_color {
            rich = rich.color(egui::Color32::from_rgba_unmultiplied(r, g, b, a));
        }
        if let Some(size) = self
            .text_size
            .filter(|size| size.is_finite() && *size > 0.0)
        {
            rich = rich.size(size);
        }
        if self.weak {
            rich = rich.weak();
        }
        if self.strong {
            rich = rich.strong();
        }
        if self.italics {
            rich = rich.italics();
        }
        rich
    }

    /// Gives a slider the number format of the props: `prefix`, `suffix`, `decimals`, `step` and
    /// `logarithmic`.
    pub fn format_slider<'a>(&self, slider: egui::Slider<'a>) -> egui::Slider<'a> {
        let mut slider = slider.logarithmic(self.logarithmic);
        if !self.prefix.is_empty() {
            slider = slider.prefix(&self.prefix);
        }
        if !self.suffix.is_empty() {
            slider = slider.suffix(&self.suffix);
        }
        if let Some(decimals) = self.decimals {
            slider = slider.fixed_decimals(decimals);
        }
        if let Some(step) = self.step.filter(|step| step.is_finite() && *step > 0.0) {
            slider = slider.step_by(step);
        }
        slider
    }

    /// Gives a drag value the number format of the props: `prefix`, `suffix`, `decimals` and
    /// `speed`.
    pub fn format_drag_value<'a>(&self, drag: egui::DragValue<'a>) -> egui::DragValue<'a> {
        let mut drag = drag;
        if !self.prefix.is_empty() {
            drag = drag.prefix(&self.prefix);
        }
        if !self.suffix.is_empty() {
            drag = drag.suffix(&self.suffix);
        }
        if let Some(decimals) = self.decimals {
            drag = drag.fixed_decimals(decimals);
        }
        if self.speed.is_finite() && self.speed > 0.0 {
            drag = drag.speed(self.speed);
        }
        drag
    }
}

impl Default for WidgetProps {
    fn default() -> Self {
        Self {
            text: "Label".into(),
            checked: false,
            value: 0.5,
            min: 0.0,
            max: 1.0,
            items: vec![],
            selected: 0,
            url: "https://example.com".into(),
            year: 2024,
            month: 1,
            day: 1,
            icon: "🖼️".into(),
            color: [100, 149, 237, 255], // cornflower blue
            tooltip: String::new(),
            horizontal: false,
            enabled: true,
            columns: 2,
            hint: String::new(),
            prefix: String::new(),
            suffix: String::new(),
            decimals: None,
            step: None,
            speed: 1.0,
            logarithmic: false,
            disabled_tooltip: String::new(),
            text_color: None,
            weak: false,
            strong: false,
            italics: false,
            text_size: None,
            flow: false,
            striped: false,
            fill_width: false,
            fill_height: false,
            lock_size: false,
            lock_position: false,
            keep_aspect: false,
        }
    }
}

pub(crate) fn snap_pos_with_grid(p: Pos2, grid: f32) -> Pos2 {
    if grid <= 0.0 {
        return p;
    }
    pos2((p.x / grid).round() * grid, (p.y / grid).round() * grid)
}

pub(crate) fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn test_snap_pos_with_grid() {
        // Test snapping to grid of 10
        assert_eq!(snap_pos_with_grid(pos2(5.0, 5.0), 10.0), pos2(10.0, 10.0));
        assert_eq!(snap_pos_with_grid(pos2(4.9, 4.9), 10.0), pos2(0.0, 0.0));
        assert_eq!(snap_pos_with_grid(pos2(15.0, 25.0), 10.0), pos2(20.0, 30.0));

        // Test snapping to grid of 1 (no-op for integers)
        assert_eq!(snap_pos_with_grid(pos2(5.4, 3.6), 1.0), pos2(5.0, 4.0));

        // Test snapping to grid of 8
        assert_eq!(snap_pos_with_grid(pos2(12.0, 20.0), 8.0), pos2(16.0, 24.0));
    }

    #[test]
    fn test_escape() {
        // Test basic strings
        assert_eq!(escape("hello"), "hello");

        // Test backslash escaping
        assert_eq!(escape("path\\to\\file"), "path\\\\to\\\\file");

        // Test quote escaping
        assert_eq!(escape("say \"hello\""), "say \\\"hello\\\"");

        // Test combined
        assert_eq!(escape("c:\\path\\\"file\""), "c:\\\\path\\\\\\\"file\\\"");
    }

    #[test]
    fn test_widget_kind_descriptions_and_dock_areas() {
        for kind in WidgetKind::all() {
            assert!(!kind.description().is_empty(), "{kind:?}");
        }
        assert_eq!(DockArea::all().len(), 6);
        assert_eq!(DockArea::all()[0], DockArea::Free);
        for area in DockArea::all() {
            assert_eq!(format!("{area:?}"), area.name());
            assert!(!area.description().is_empty());
        }
    }

    #[test]
    fn test_widget_kind_default_size() {
        // All widget kinds should return positive dimensions
        let kinds = [
            WidgetKind::Label,
            WidgetKind::Button,
            WidgetKind::Checkbox,
            WidgetKind::TextEdit,
            WidgetKind::Slider,
            WidgetKind::ProgressBar,
            WidgetKind::RadioGroup,
            WidgetKind::ComboBox,
            WidgetKind::Separator,
            WidgetKind::Spinner,
            WidgetKind::ColorPicker,
            WidgetKind::Group,
            WidgetKind::Window,
        ];

        for kind in kinds {
            let size = kind.default_size();
            assert!(size.x > 0.0, "{:?} should have positive width", kind);
            assert!(size.y > 0.0, "{:?} should have positive height", kind);
        }
    }

    #[test]
    fn test_widget_kind_default_props() {
        // Test that default props are reasonable
        let label_props = WidgetKind::Label.default_props();
        assert_eq!(label_props.text, "Label");

        let button_props = WidgetKind::Button.default_props();
        assert_eq!(button_props.text, "Button");

        let slider_props = WidgetKind::Slider.default_props();
        assert!(slider_props.min < slider_props.max);
        assert!(slider_props.value >= slider_props.min);
        assert!(slider_props.value <= slider_props.max);

        let combobox_props = WidgetKind::ComboBox.default_props();
        assert!(!combobox_props.items.is_empty());
        assert!(combobox_props.selected < combobox_props.items.len());
    }

    #[test]
    fn test_widget_props_default() {
        let props = WidgetProps::default();
        assert!(!props.text.is_empty());
        assert!(props.min <= props.max);
        assert_eq!(props.columns, 2);
        assert!(props.enabled);
    }

    #[test]
    fn rich_text_applies_only_the_set_styles() {
        let plain = WidgetProps::default().rich_text("x");
        assert_eq!(plain, egui::RichText::new("x"));

        let props = WidgetProps {
            text_color: Some([1, 2, 3, 4]),
            text_size: Some(20.0),
            weak: true,
            strong: true,
            italics: true,
            ..WidgetProps::default()
        };
        let expected = egui::RichText::new("x")
            .color(egui::Color32::from_rgba_unmultiplied(1, 2, 3, 4))
            .size(20.0)
            .weak()
            .strong()
            .italics();
        assert_eq!(props.rich_text("x"), expected);
        // A size that is not positive and finite is ignored.
        let bad = WidgetProps {
            text_size: Some(f32::NAN),
            ..WidgetProps::default()
        };
        assert_eq!(bad.rich_text("x"), egui::RichText::new("x"));
    }

    #[test]
    fn kind_descriptions_say_which_props_they_use() {
        for kind in [
            WidgetKind::Label,
            WidgetKind::Heading,
            WidgetKind::Small,
            WidgetKind::Monospace,
            WidgetKind::Button,
            WidgetKind::ImageTextButton,
            WidgetKind::Checkbox,
            WidgetKind::SelectableLabel,
            WidgetKind::Link,
            WidgetKind::CollapsingHeader,
            WidgetKind::Group,
        ] {
            assert!(kind.description().contains("text_color"), "{kind:?}");
        }
        for (kind, props) in [
            (WidgetKind::Slider, "logarithmic"),
            (WidgetKind::DragValue, "speed"),
            (WidgetKind::TextEdit, "hint"),
            (WidgetKind::TextArea, "hint"),
            (WidgetKind::Password, "hint"),
            (WidgetKind::Spinner, "label"),
            (WidgetKind::Separator, "vertical"),
        ] {
            assert!(kind.description().contains(props), "{kind:?}");
        }
    }

    #[test]
    fn layout_kinds_are_invisible_containers_that_always_flow() {
        let layouts = [
            WidgetKind::Horizontal,
            WidgetKind::Vertical,
            WidgetKind::HorizontalWrapped,
            WidgetKind::RightToLeft,
            WidgetKind::Grid,
        ];
        for kind in WidgetKind::all() {
            assert_eq!(kind.is_layout(), layouts.contains(kind), "{kind:?}");
            assert_eq!(
                kind.category() == WidgetCategory::Layout,
                kind.is_layout(),
                "{kind:?}"
            );
            // A visible container has the `flow` prop; a layout kind needs none.
            assert_eq!(
                kind.has_flow_prop(),
                kind.is_container() && !kind.is_layout(),
                "{kind:?}"
            );
            let widget = Widget {
                id: WidgetId::new(1),
                kind: *kind,
                pos: pos2(0.0, 0.0),
                size: kind.default_size(),
                z: 1,
                area: DockArea::Free,
                props: kind.default_props(),
                parent: None,
                name: None,
            };
            // A new visible container flows, a leaf has no children to place.
            assert_eq!(
                widget.places_children_in_flow(),
                kind.is_container(),
                "{kind:?}"
            );
            assert_eq!(widget.props.flow, kind.has_flow_prop(), "{kind:?}");
            assert!(kind.default_size().x > 0.0 && kind.default_size().y > 0.0);
        }
        // `flow` off makes a visible container place its children by x/y; a layout kind ignores it.
        let mut group = WidgetKind::Group.default_props();
        group.flow = false;
        let group = Widget {
            id: WidgetId::new(1),
            kind: WidgetKind::Group,
            pos: pos2(0.0, 0.0),
            size: WidgetKind::Group.default_size(),
            z: 1,
            area: DockArea::Free,
            props: group,
            parent: None,
            name: None,
        };
        assert!(!group.places_children_in_flow());
        let mut row = group.clone();
        row.kind = WidgetKind::Horizontal;
        assert!(row.places_children_in_flow());
        // The grid has its own props: columns and striping.
        let grid = WidgetKind::Grid.default_props();
        assert_eq!(grid.columns, 2);
        assert!(grid.striped);
        assert!(!WidgetKind::Horizontal.default_props().striped);
    }

    #[test]
    fn container_kinds_are_the_ones_that_hold_children() {
        let containers: Vec<WidgetKind> = WidgetKind::all()
            .iter()
            .copied()
            .filter(WidgetKind::is_container)
            .collect();
        assert_eq!(containers.len(), 9, "{containers:?}");
        for kind in [
            WidgetKind::Group,
            WidgetKind::CollapsingHeader,
            WidgetKind::Window,
            WidgetKind::ScrollBox,
            WidgetKind::Horizontal,
            WidgetKind::Vertical,
            WidgetKind::HorizontalWrapped,
            WidgetKind::RightToLeft,
            WidgetKind::Grid,
        ] {
            assert!(kind.is_container(), "{kind:?}");
        }
        // Only a container has a content origin of its own.
        for kind in WidgetKind::all() {
            if !kind.is_container() {
                assert_eq!(kind.content_inset(), Vec2::ZERO, "{kind:?}");
            }
        }
    }

    /// Runs `show` for a few frames of a headless egui context (a window needs two to get through
    /// its sizing pass) at `pixels_per_point`; only the last frame's measurements matter.
    fn run_frames_at(pixels_per_point: f32, mut show: impl FnMut(&egui::Context)) {
        let ctx = egui::Context::default();
        for frame in 0..4 {
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 900.0),
                )),
                time: Some(f64::from(frame) * 0.1),
                predicted_dt: 0.1,
                ..Default::default()
            };
            if let Some(viewport) = input.viewports.get_mut(&egui::ViewportId::ROOT) {
                viewport.native_pixels_per_point = Some(pixels_per_point);
            }
            let _ = ctx.run(input, |ctx| show(ctx));
        }
    }

    fn run_frames(show: impl FnMut(&egui::Context)) {
        run_frames_at(1.0, show);
    }

    /// The designer and the generator place the children of a container from
    /// `WidgetKind::content_inset`; this is where egui really starts the content of each
    /// container, measured the way the generated code measures it (`ui.min_rect().min` first
    /// thing in the body). It fails when an egui update moves the content.
    #[test]
    fn content_insets_match_the_egui_layout() {
        // For each container: where its rect starts and where its content starts.
        let mut starts: Vec<(WidgetKind, Pos2, Pos2)> = Vec::new();
        let mut scroll_content = None;
        run_frames(|ctx| {
            starts.clear();
            egui::CentralPanel::default().show(ctx, |ui| {
                let canvas = ui.min_rect().min;
                let rect_at = |x: f32, y: f32| {
                    egui::Rect::from_min_size(canvas + egui::vec2(x, y), egui::vec2(250.0, 150.0))
                };
                let rect = rect_at(50.0, 40.0);
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        starts.push((WidgetKind::Group, rect.min, ui.min_rect().min));
                    });
                });
                let rect = rect_at(50.0, 240.0);
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                    egui::CollapsingHeader::new("Section")
                        .id_salt("measure")
                        .default_open(true)
                        .show(ui, |ui| {
                            starts.push((
                                WidgetKind::CollapsingHeader,
                                rect.min,
                                ui.min_rect().min,
                            ));
                            ui.label("child");
                        });
                });
                let rect = rect_at(400.0, 40.0);
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                    let output = egui::ScrollArea::both()
                        .id_salt("measure")
                        .max_width(196.0)
                        .max_height(146.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            starts.push((WidgetKind::ScrollBox, rect.min, ui.min_rect().min));
                            ui.set_min_size(egui::vec2(400.0, 300.0));
                        });
                    scroll_content = Some(output.content_size);
                });
                let at = canvas + egui::vec2(400.0, 300.0);
                egui::Window::new("Title")
                    .default_pos(at)
                    .default_size(egui::vec2(280.0, 180.0))
                    .show(ctx, |ui| {
                        starts.push((WidgetKind::Window, at, ui.min_rect().min));
                        ui.label("child");
                    });
            });
        });
        assert_eq!(starts.len(), 4, "{starts:?}");
        for (kind, rect_min, content_min) in starts {
            let measured = content_min - rect_min;
            let inset = kind.content_inset();
            assert!(
                (measured - inset).abs().max_elem() < 0.05,
                "{kind:?}: egui starts the content at {measured:?}, content_inset is {inset:?}"
            );
        }
        // A scroll area scrolls over what its content ui allocates: `set_min_size` of the
        // children's extent, as a generated ScrollBox does, is the content size.
        assert_eq!(scroll_content, Some(egui::vec2(400.0, 300.0)));
    }

    /// A collapsing header whose title has `text_size`: its widget, and where egui starts the body
    /// relative to the top of the header, at `pixels_per_point`.
    fn header_with_title_size(text_size: Option<f32>, pixels_per_point: f32) -> (Widget, Vec2) {
        let mut widget = Widget {
            id: WidgetId::new(1),
            kind: WidgetKind::CollapsingHeader,
            pos: pos2(0.0, 0.0),
            size: WidgetKind::CollapsingHeader.default_size(),
            z: 1,
            area: DockArea::Free,
            props: WidgetKind::CollapsingHeader.default_props(),
            parent: None,
            name: None,
        };
        widget.props.text_size = text_size;
        let mut measured = None;
        run_frames_at(pixels_per_point, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let rect = egui::Rect::from_min_size(
                    ui.min_rect().min + egui::vec2(50.0, 40.0),
                    egui::vec2(250.0, 150.0),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                    egui::CollapsingHeader::new(widget.props.rich_text("Section"))
                        .id_salt("measure")
                        .default_open(true)
                        .show(ui, |ui| {
                            measured = Some(ui.min_rect().min - rect.min);
                            ui.label("child");
                        });
                });
            });
        });
        (widget, measured.expect("the body ran"))
    }

    /// The body of a collapsing header starts below a header row that grows with the title size;
    /// `Widget::content_inset` follows it, within a point, so that children stay where the
    /// designer drew them when the title is large.
    #[test]
    fn collapsing_header_inset_follows_the_title_size() {
        let sizes = [
            None,
            Some(8.0),
            Some(14.0),
            Some(15.0),
            Some(16.0),
            Some(18.0),
            Some(24.0),
            Some(32.0),
            Some(48.0),
            Some(64.0),
        ];
        for pixels_per_point in [1.0, 1.5, 2.0] {
            for text_size in sizes {
                let (widget, measured) = header_with_title_size(text_size, pixels_per_point);
                let inset = widget.content_inset();
                assert!(
                    (measured - inset).abs().max_elem() < 1.0,
                    "title size {text_size:?} at {pixels_per_point} px per point: egui starts the                      body at {measured:?}, content_inset is {inset:?}"
                );
            }
        }
        // The default and the kind constant agree; an unusable size is ignored.
        let (plain, _) = header_with_title_size(None, 1.0);
        assert_eq!(
            plain.content_inset(),
            WidgetKind::CollapsingHeader.content_inset()
        );
        for text_size in [Some(f32::NAN), Some(-4.0), Some(0.0), Some(f32::INFINITY)] {
            let (mut widget, _) = header_with_title_size(None, 1.0);
            widget.props.text_size = text_size;
            assert_eq!(
                widget.content_inset(),
                WidgetKind::CollapsingHeader.content_inset(),
                "{text_size:?}"
            );
        }
        // Only the header depends on its props.
        let (mut group, _) = header_with_title_size(Some(40.0), 1.0);
        group.kind = WidgetKind::Group;
        assert_eq!(group.content_inset(), WidgetKind::Group.content_inset());
    }

    #[test]
    fn test_dock_area_default() {
        let area = DockArea::default();
        assert_eq!(area, DockArea::Free);
    }

    #[test]
    fn test_widget_id_display() {
        let id = WidgetId::new(42);
        assert_eq!(format!("{}", id), "42");
    }

    #[test]
    fn test_widget_id_z_order() {
        let id = WidgetId::new(100);
        assert_eq!(id.as_z(), 100);
    }

    #[test]
    fn test_widget_category_all() {
        // All categories should be present
        let categories = WidgetCategory::all();
        assert_eq!(categories.len(), 6);
        assert!(categories.contains(&WidgetCategory::Basic));
        assert!(categories.contains(&WidgetCategory::Input));
        assert!(categories.contains(&WidgetCategory::Display));
        assert!(categories.contains(&WidgetCategory::Containers));
        assert!(categories.contains(&WidgetCategory::Layout));
        assert!(categories.contains(&WidgetCategory::Advanced));
    }

    #[test]
    fn test_widget_category_display_order_and_labels() {
        let labels: Vec<_> = WidgetCategory::all()
            .iter()
            .map(WidgetCategory::display_name)
            .collect();

        assert_eq!(
            labels,
            vec![
                "Basic",
                "Input",
                "Display",
                "Containers",
                "Layout",
                "Advanced"
            ]
        );
    }

    #[test]
    fn test_widget_category_default_open_policy() {
        for category in WidgetCategory::all() {
            assert_eq!(
                category.default_open(),
                !matches!(category, WidgetCategory::Advanced),
                "{category:?} default-open policy changed"
            );
        }
    }

    #[test]
    fn test_widget_kind_categories() {
        // Test a few widgets are in correct categories
        assert_eq!(WidgetKind::Label.category(), WidgetCategory::Basic);
        assert_eq!(WidgetKind::Button.category(), WidgetCategory::Basic);
        assert_eq!(WidgetKind::TextEdit.category(), WidgetCategory::Input);
        assert_eq!(WidgetKind::Slider.category(), WidgetCategory::Input);
        assert_eq!(WidgetKind::ProgressBar.category(), WidgetCategory::Display);
        assert_eq!(WidgetKind::Group.category(), WidgetCategory::Containers);
        assert_eq!(WidgetKind::Tree.category(), WidgetCategory::Advanced);
    }

    #[test]
    fn test_widget_kind_all_have_categories() {
        // All widgets should have a valid category
        for kind in WidgetKind::all() {
            let _category = kind.category(); // Should not panic
            let _name = kind.display_name(); // Should not panic
        }
    }

    #[test]
    fn test_widget_kind_display_names() {
        assert_eq!(WidgetKind::Label.display_name(), "Label");
        assert_eq!(
            WidgetKind::ImageTextButton.display_name(),
            "Image + Text Button"
        );
        assert_eq!(
            WidgetKind::CollapsingHeader.display_name(),
            "Collapsing Header"
        );
    }

    #[test]
    fn test_widgets_in_category() {
        let basic_widgets = WidgetKind::widgets_in_category(WidgetCategory::Basic);
        assert!(basic_widgets.contains(&WidgetKind::Label));
        assert!(basic_widgets.contains(&WidgetKind::Button));
        assert!(!basic_widgets.contains(&WidgetKind::TextEdit)); // Input, not Basic

        let input_widgets = WidgetKind::widgets_in_category(WidgetCategory::Input);
        assert!(input_widgets.contains(&WidgetKind::TextEdit));
        assert!(input_widgets.contains(&WidgetKind::Slider));
    }

    #[test]
    fn valid_names_are_snake_case_identifiers() {
        for name in [
            "ok",
            "settings",
            "text_7",
            "w2_g5_text_7",
            "_private",
            "a1",
            "__",
            "union",
        ] {
            assert!(is_valid_name(name), "{name} should be valid");
        }
        for name in [
            "",
            "_",
            "7up",
            "0",
            "Name",
            "camelCase",
            "with space",
            "dash-ed",
            "caf\u{e9}",
            "ok!",
        ] {
            assert!(!is_valid_name(name), "{name:?} should be refused");
            assert!(name_problem(name).is_some());
        }
    }

    #[test]
    fn strict_and_reserved_keywords_are_refused() {
        for name in [
            "fn", "let", "match", "self", "type", "struct", "async", "dyn", "static", "true",
        ] {
            assert!(!is_valid_name(name), "strict keyword {name}");
            assert!(name_problem(name).unwrap().contains("keyword"));
        }
        for name in [
            "abstract", "box", "do", "gen", "try", "yield", "macro", "priv",
        ] {
            assert!(!is_valid_name(name), "reserved keyword {name}");
        }
        // A keyword inside a longer name is fine.
        assert!(is_valid_name("fn_1") && is_valid_name("my_type"));
    }

    #[test]
    fn next_free_name_keeps_a_free_name_and_counts_up_otherwise() {
        let taken = ["ok", "ok_2", "ok_3", "sensor_1", "fn_9", "_2"];
        let is_taken = |n: &str| taken.contains(&n);
        assert_eq!(next_free_name("free", is_taken), "free");
        assert_eq!(next_free_name("ok", is_taken), "ok_4");
        assert_eq!(next_free_name("ok_2", is_taken), "ok_4");
        assert_eq!(next_free_name("sensor_1", is_taken), "sensor_2");
        // The base alone may be a keyword: the suffixed name is still valid.
        assert_eq!(next_free_name("fn_9", is_taken), "fn_10");
        // No base before the digits: the whole name takes the suffix.
        assert_eq!(next_free_name("_2", is_taken), "_2_2");
        for name in ["ok_4", "sensor_2", "fn_10", "_2_2"] {
            assert!(is_valid_name(name));
        }
    }

    #[test]
    fn field_bases_follow_the_generated_state_fields() {
        let cases = [
            (WidgetKind::TextEdit, "text"),
            (WidgetKind::Password, "pass"),
            (WidgetKind::TextArea, "textarea"),
            (WidgetKind::Code, "code"),
            (WidgetKind::Checkbox, "checked"),
            (WidgetKind::SelectableLabel, "sel"),
            (WidgetKind::RadioGroup, "sel"),
            (WidgetKind::ComboBox, "sel"),
            (WidgetKind::MenuButton, "sel"),
            (WidgetKind::CollapsingHeader, "open"),
            (WidgetKind::Window, "window"),
            (WidgetKind::Slider, "value"),
            (WidgetKind::ProgressBar, "progress"),
            (WidgetKind::AngleSelector, "angle"),
            (WidgetKind::DragValue, "drag"),
            (WidgetKind::TabBar, "tab"),
            (WidgetKind::DatePicker, "date"),
            (WidgetKind::ColorPicker, "color"),
            (WidgetKind::Label, "label"),
            (WidgetKind::ImageTextButton, "image_text_button"),
            (WidgetKind::ScrollBox, "scroll_box"),
            (WidgetKind::HorizontalWrapped, "horizontal_wrapped"),
            (WidgetKind::RightToLeft, "right_to_left"),
        ];
        for (kind, base) in cases {
            assert_eq!(kind.field_base(), base, "{kind:?}");
        }
        // Every base makes a valid Name with an id.
        for kind in WidgetKind::all() {
            assert!(
                is_valid_name(&format!("{}_12", kind.field_base())),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn only_visible_containers_have_a_name_code() {
        assert_eq!(WidgetKind::Window.name_code(), Some("w"));
        assert_eq!(WidgetKind::Group.name_code(), Some("g"));
        assert_eq!(WidgetKind::CollapsingHeader.name_code(), Some("ch"));
        assert_eq!(WidgetKind::ScrollBox.name_code(), Some("sb"));
        for kind in WidgetKind::all() {
            let visible_container = kind.is_container() && !kind.is_layout();
            assert_eq!(kind.name_code().is_some(), visible_container, "{kind:?}");
        }
    }
}
