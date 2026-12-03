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
    /// Every styling and number-format prop set, a Spinner with a label and a vertical
    /// Separator; the disabled tooltip is set too.
    Styled,
}

/// How a widget of the every-kind fixture is decorated.
#[derive(Clone, Copy)]
struct Variant {
    enabled: bool,
    tooltip: bool,
    text: Text,
}

const VARIANTS: [Variant; 8] = [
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
    Variant {
        enabled: true,
        tooltip: true,
        text: Text::Styled,
    },
    Variant {
        enabled: false,
        tooltip: true,
        text: Text::Styled,
    },
];

/// Text that has to be escaped to stay a one-line Rust string literal.
const TRICKY: &str = "Say \"hi\" \\ {braces} caf\u{e9}\nnext\ttab";

/// Eight widgets of every kind, one per variant above: plain, with a tooltip, disabled, disabled
/// with a tooltip and awkward text, two with an empty `text` and a hint (one enabled with a
/// tooltip, one disabled) and two with every styling and number-format prop set (one enabled, one
/// disabled, both with both tooltips). The widgets spread over every dock area, and all four
/// panels are enabled.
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
                Text::Styled => {
                    props.disabled_tooltip = format!("Disabled tooltip of widget {id}");
                    props.text_color = Some([200, 40, 40, 255]);
                    props.weak = true;
                    props.strong = true;
                    props.italics = true;
                    props.text_size = Some(17.5);
                    props.prefix = "~".to_owned();
                    props.suffix = " ms".to_owned();
                    props.decimals = Some(1);
                    props.step = Some(0.5);
                    props.speed = 0.25;
                    props.logarithmic = true;
                    // A logarithmic slider needs a positive range.
                    props.min = 0.1;
                    props.max = 1000.0;
                    props.value = 10.0;
                    if *kind == WidgetKind::Spinner {
                        props.text = "Loading".to_owned();
                    }
                }
            }
            let mut size = kind.default_size();
            // A separator taller than wide is vertical.
            if *kind == WidgetKind::Separator && variant.text == Text::Styled {
                size = egui::vec2(size.y, size.x);
            }
            project.widgets.push(Widget {
                id,
                kind: *kind,
                pos: pos2(
                    10.0 + 20.0 * (next_id % 7) as f32,
                    20.0 * (next_id % 11) as f32,
                ),
                size,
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

/// Adds a widget of `kind` at canvas position `pos` to `project`, nested in `parent` (which must
/// be added before it; the child lies in the area of its parent), then shapes it with `edit`.
fn put(
    project: &mut Project,
    id: u64,
    kind: WidgetKind,
    pos: (f32, f32),
    parent: Option<u64>,
    edit: impl FnOnce(&mut Widget),
) {
    let area = parent
        .and_then(|parent| project.widget(WidgetId::new(parent)))
        .map_or(DockArea::Free, |parent| parent.area);
    let mut widget = Widget {
        id: WidgetId::new(id),
        kind,
        pos: pos2(pos.0, pos.1),
        size: kind.default_size(),
        z: id as i32,
        area,
        props: kind.default_props(),
        parent: parent.map(WidgetId::new),
    };
    edit(&mut widget);
    project.widgets.push(widget);
}

/// Nested containers: every container kind with absolute children, containers inside containers
/// (a Group in a CollapsingHeader in a Group, a ScrollBox in a Window, a Window in a Group), a
/// disabled container with a tooltip, a child that is disabled itself, a child with a lower `z`
/// than its earlier siblings (painted, and so generated, first), and a container in a dock panel.
///
/// Child positions are canvas coordinates: the children lie where the designer draws them, not
/// at an offset from the container.
pub fn nested_project() -> Project {
    let mut project = Project::default();
    let p = &mut project;
    let size = |w: &mut Widget, width: f32, height: f32| w.size = egui::vec2(width, height);

    // A Group holding a CollapsingHeader that holds a Group.
    put(p, 1, WidgetKind::Group, (20.0, 20.0), None, |w| {
        w.props.text = "Outer group".to_owned();
        w.props.tooltip = "The outer group".to_owned();
        size(w, 400.0, 330.0);
    });
    put(p, 2, WidgetKind::Label, (35.0, 60.0), Some(1), |_| {});
    put(p, 3, WidgetKind::TextEdit, (35.0, 90.0), Some(1), |w| {
        w.props.text = "typed".to_owned();
    });
    put(
        p,
        4,
        WidgetKind::CollapsingHeader,
        (35.0, 140.0),
        Some(1),
        |w| {
            w.props.text = "Nested header".to_owned();
            w.props.tooltip = "The header".to_owned();
            size(w, 340.0, 170.0);
        },
    );
    put(p, 5, WidgetKind::Button, (60.0, 190.0), Some(4), |w| {
        w.props.tooltip = "Inside the header".to_owned();
    });
    put(p, 6, WidgetKind::Group, (60.0, 230.0), Some(4), |w| {
        w.props.text = "Inner group".to_owned();
        w.props.horizontal = true;
        size(w, 280.0, 70.0);
    });
    put(p, 7, WidgetKind::Checkbox, (75.0, 262.0), Some(6), |_| {});
    // Lower z than its earlier sibling: painted first, so emitted first.
    put(p, 8, WidgetKind::ComboBox, (35.0, 115.0), Some(1), |w| {
        w.z = -1
    });

    // A ScrollBox with a child far below its visible area, and a Group inside it.
    put(p, 10, WidgetKind::ScrollBox, (460.0, 20.0), None, |w| {
        size(w, 220.0, 160.0);
        w.props.tooltip = "Scrolls".to_owned();
    });
    put(p, 11, WidgetKind::Label, (470.0, 30.0), Some(10), |_| {});
    put(p, 12, WidgetKind::Button, (470.0, 60.0), Some(10), |_| {});
    put(p, 13, WidgetKind::Slider, (470.0, 220.0), Some(10), |_| {});
    put(p, 14, WidgetKind::Group, (470.0, 120.0), Some(10), |w| {
        size(w, 150.0, 70.0)
    });
    put(p, 15, WidgetKind::Label, (480.0, 150.0), Some(14), |w| {
        w.props.text = "In a scroll box".to_owned();
    });

    // A Window with children, one of them a ScrollBox with a child, and a Tree and a TabBar.
    put(p, 20, WidgetKind::Window, (460.0, 260.0), None, |w| {
        w.props.text = "Tools".to_owned();
        w.props.tooltip = "A window".to_owned();
        size(w, 280.0, 260.0);
    });
    put(p, 21, WidgetKind::Label, (480.0, 330.0), Some(20), |_| {});
    put(
        p,
        22,
        WidgetKind::DragValue,
        (480.0, 360.0),
        Some(20),
        |_| {},
    );
    put(
        p,
        23,
        WidgetKind::ScrollBox,
        (480.0, 395.0),
        Some(20),
        |w| size(w, 200.0, 70.0),
    );
    put(p, 24, WidgetKind::Label, (490.0, 405.0), Some(23), |w| {
        w.props.text = "In a window scroll box".to_owned();
    });
    put(p, 25, WidgetKind::TabBar, (480.0, 470.0), Some(20), |_| {});
    put(p, 26, WidgetKind::Tree, (700.0, 330.0), Some(20), |w| {
        size(w, 30.0, 40.0)
    });

    // A disabled Group with a tooltip, holding enabled children and a disabled child.
    put(p, 30, WidgetKind::Group, (20.0, 380.0), None, |w| {
        w.props.text = "Disabled group".to_owned();
        w.props.enabled = false;
        w.props.tooltip = "Off".to_owned();
        w.props.disabled_tooltip = "Disabled group".to_owned();
        size(w, 300.0, 130.0);
    });
    put(p, 31, WidgetKind::Button, (35.0, 420.0), Some(30), |_| {});
    put(p, 32, WidgetKind::Checkbox, (35.0, 460.0), Some(30), |w| {
        w.props.enabled = false
    });
    // A Window nested in the Group: floats at the position it is given.
    put(p, 33, WidgetKind::Window, (200.0, 420.0), Some(30), |w| {
        size(w, 100.0, 60.0)
    });
    put(p, 34, WidgetKind::Label, (210.0, 480.0), Some(33), |_| {});

    // A disabled CollapsingHeader and a disabled ScrollBox and Window, with children.
    put(
        p,
        40,
        WidgetKind::CollapsingHeader,
        (340.0, 380.0),
        None,
        |w| {
            w.props.enabled = false;
            size(w, 100.0, 130.0);
        },
    );
    put(p, 41, WidgetKind::Label, (370.0, 420.0), Some(40), |_| {});
    put(p, 42, WidgetKind::ScrollBox, (20.0, 530.0), None, |w| {
        w.props.enabled = false;
        size(w, 200.0, 60.0);
    });
    put(p, 43, WidgetKind::Label, (30.0, 540.0), Some(42), |_| {});
    put(p, 44, WidgetKind::Window, (240.0, 530.0), None, |w| {
        w.props.enabled = false;
        w.props.text = "Disabled window".to_owned();
        size(w, 200.0, 100.0);
    });
    put(p, 45, WidgetKind::Button, (260.0, 600.0), Some(44), |_| {});

    // A container of a dock panel, with a child in the panel.
    put(p, 50, WidgetKind::Group, (10.0, 10.0), None, |w| {
        w.area = DockArea::Left;
        size(w, 160.0, 90.0);
    });
    put(p, 51, WidgetKind::Label, (20.0, 40.0), Some(50), |_| {});

    project.panel_left_enabled = true;
    project
}
