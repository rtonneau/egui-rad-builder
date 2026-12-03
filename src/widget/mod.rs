//! Widget metadata and defaults used by the palette, inspector, and generator.
//!
//! The builder stores each dropped control as a `Widget` with a stable
//! `WidgetId`, a `WidgetKind`, layout metadata, and serializable
//! `WidgetProps`. These types are public so GUI-free callers (the project
//! operations in [`crate::ops`] and any external tooling) can build and edit
//! projects.

use egui::{Pos2, Vec2, pos2};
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
    /// Container this widget is nested in, if any (stored and round-tripped; not used yet).
    #[serde(default)]
    pub parent: Option<WidgetId>,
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
}

impl WidgetKind {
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
                "Collapsible section header. Uses the text style props text_color, text_size, weak, strong and italics."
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
                "Bordered container with a title. Uses (on the title) the text style props text_color, text_size, weak, strong and italics."
            }
            WidgetKind::ScrollBox => "Scrollable content area.",
            WidgetKind::TabBar => "Tab selection bar.",
            WidgetKind::Columns => "Multi-column layout container.",
            WidgetKind::Window => "Floating window with a title bar.",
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
                ..Default::default()
            },
            WidgetKind::ScrollBox => WidgetProps {
                text: "Scroll content here...".into(),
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
    /// Column count (columns widget).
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
        }
    }
}

pub(crate) fn snap_pos_with_grid(p: Pos2, grid: f32) -> Pos2 {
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
        assert_eq!(categories.len(), 5);
        assert!(categories.contains(&WidgetCategory::Basic));
        assert!(categories.contains(&WidgetCategory::Input));
        assert!(categories.contains(&WidgetCategory::Display));
        assert!(categories.contains(&WidgetCategory::Containers));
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
            vec!["Basic", "Input", "Display", "Containers", "Advanced"]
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
}
