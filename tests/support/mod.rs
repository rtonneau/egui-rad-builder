//! Fixtures shared by the integration tests.

use egui::pos2;
use egui_rad_builder::project::Project;
use egui_rad_builder::widget::{DockArea, Widget, WidgetId, WidgetKind};
use std::path::PathBuf;

/// The grognon projects (real-world v0.2.2 files) in `tests/fixtures/grognon/`.
pub const GROGNON: [&str; 9] = [
    "beam-panel",
    "camera",
    "connection",
    "log",
    "main-window",
    "map",
    "spectrum",
    "stage",
    "workspace-window",
];

/// Loads a grognon fixture through the one project loader.
pub fn grognon_project(name: &str) -> Project {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("grognon")
        .join(format!("{name}.json"));
    Project::load(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// How the text props of a widget of the every-kind fixture are set.
#[derive(Clone, Copy, PartialEq)]
enum Text {
    /// The kind's defaults.
    Default,
    /// Characters that need escaping in every text prop.
    Tricky,
    /// A value and no hint on the text inputs.
    ValueWithoutHint,
    /// An empty `text` (a DragValue without label, a Group without title, an empty value) and
    /// a hint on every text input, including the TextArea.
    EmptyWithHint,
}

/// How a widget of the every-kind fixture is decorated.
#[derive(Clone, Copy)]
struct Variant {
    enabled: bool,
    tooltip: bool,
    text: Text,
}

const VARIANTS: [Variant; 6] = [
    Variant {
        enabled: true,
        tooltip: false,
        text: Text::Default,
    },
    Variant {
        enabled: true,
        tooltip: true,
        text: Text::Default,
    },
    Variant {
        enabled: false,
        tooltip: false,
        text: Text::ValueWithoutHint,
    },
    Variant {
        enabled: false,
        tooltip: true,
        text: Text::Tricky,
    },
    Variant {
        enabled: true,
        tooltip: true,
        text: Text::EmptyWithHint,
    },
    Variant {
        enabled: false,
        tooltip: false,
        text: Text::EmptyWithHint,
    },
];

/// Text that has to be escaped to stay a one-line Rust string literal.
const TRICKY: &str = "Say \"hi\" \\ {braces} caf\u{e9}\nnext\ttab";

/// Six widgets of every kind, one per variant above: plain, with a tooltip, disabled, disabled
/// with a tooltip and awkward text, and two with an empty `text` and a hint (one enabled with a
/// tooltip, one disabled). The widgets spread over every dock area, and all four panels are
/// enabled.
pub fn every_kind_project() -> Project {
    let mut project = Project::default();
    let mut next_id = 1u64;
    for kind in WidgetKind::all() {
        for variant in VARIANTS {
            let id = WidgetId::new(next_id);
            let mut props = kind.default_props();
            props.enabled = variant.enabled;
            if variant.tooltip {
                props.tooltip = if variant.text == Text::Tricky {
                    TRICKY.to_owned()
                } else {
                    format!("Tooltip of widget {id}")
                };
            }
            match variant.text {
                Text::Default => {}
                Text::Tricky => {
                    props.text = TRICKY.to_owned();
                    props.icon = TRICKY.to_owned();
                    props.url = TRICKY.to_owned();
                    props.hint = TRICKY.to_owned();
                    props.prefix = TRICKY.to_owned();
                    props.suffix = TRICKY.to_owned();
                    for item in &mut props.items {
                        item.push_str(TRICKY);
                    }
                }
                Text::ValueWithoutHint => {
                    props.text = "A value".to_owned();
                    props.hint.clear();
                    props.prefix = "~".to_owned();
                    props.suffix = " ms".to_owned();
                }
                Text::EmptyWithHint => {
                    props.text.clear();
                    props.hint = "A hint".to_owned();
                }
            }
            project.widgets.push(Widget {
                id,
                kind: *kind,
                pos: pos2(
                    10.0 + 20.0 * (next_id % 7) as f32,
                    20.0 * (next_id % 11) as f32,
                ),
                size: kind.default_size(),
                z: id.as_z(),
                area: DockArea::all()[next_id as usize % DockArea::all().len()],
                props,
                parent: None,
            });
            next_id += 1;
        }
    }
    project.panel_top_enabled = true;
    project.panel_bottom_enabled = true;
    project.panel_left_enabled = true;
    project.panel_right_enabled = true;
    project
}
