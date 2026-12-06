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
                name: None,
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
        name: None,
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

    // Every container here places its children by x/y; the kind default is a flow.
    for widget in &mut project.widgets {
        widget.props.flow = false;
    }
    project.panel_left_enabled = true;
    project
}

/// Flow layouts: every Layout kind (alone, nested in each other and in the visible containers), a
/// flow CollapsingHeader, Window, Group and ScrollBox, a Grid with striping and an incomplete last
/// row, a Grid without striping, children with a size that is not the default of their kind, a
/// Vertical that holds one widget of every other kind (some disabled, some with a tooltip), a
/// container with `flow` off inside a flow, and Layout kinds placed absolutely (one disabled, one
/// in a dock panel).
///
/// The `pos` of a child in a flow is not used by the generator: the fixture gives them nonsense.
pub fn flow_project() -> Project {
    let mut project = Project::default();
    let p = &mut project;
    let size = |w: &mut Widget, width: f32, height: f32| w.size = egui::vec2(width, height);
    let nowhere = (999.0, 999.0);

    // The design preview: a CollapsingHeader in flow, a Horizontal (Label + DragValue with a unit),
    // a Separator and a striped Grid.
    put(
        p,
        1,
        WidgetKind::CollapsingHeader,
        (20.0, 20.0),
        None,
        |w| {
            w.props.text = "Position".to_owned();
            w.props.tooltip = "The position".to_owned();
        },
    );
    put(p, 2, WidgetKind::Horizontal, nowhere, Some(1), |_| {});
    put(p, 3, WidgetKind::Label, nowhere, Some(2), |w| {
        w.props.text = "X".to_owned();
    });
    put(p, 4, WidgetKind::DragValue, nowhere, Some(2), |w| {
        w.props.text.clear();
        w.props.suffix = " mm".to_owned();
        w.props.tooltip = "Millimetres".to_owned();
    });
    put(p, 5, WidgetKind::Separator, nowhere, Some(2), |_| {});
    put(p, 6, WidgetKind::Button, nowhere, Some(2), |_| {});
    put(p, 7, WidgetKind::Separator, nowhere, Some(1), |_| {});
    // Five children in two columns: the last row is incomplete.
    put(p, 8, WidgetKind::Grid, nowhere, Some(1), |w| {
        w.props.columns = 2;
        w.props.striped = true;
    });
    put(p, 9, WidgetKind::Label, nowhere, Some(8), |_| {});
    put(p, 10, WidgetKind::TextEdit, nowhere, Some(8), |_| {});
    put(p, 11, WidgetKind::Label, nowhere, Some(8), |_| {});
    put(p, 12, WidgetKind::Slider, nowhere, Some(8), |_| {});
    put(p, 13, WidgetKind::Checkbox, nowhere, Some(8), |_| {});
    // Without stripes, with a whole number of rows, and a Grid in a Grid cell.
    put(p, 14, WidgetKind::Grid, nowhere, Some(1), |w| {
        w.props.columns = 3;
        w.props.striped = false;
    });
    for id in 15..=20 {
        put(p, id, WidgetKind::Label, nowhere, Some(14), |_| {});
    }
    put(p, 21, WidgetKind::Grid, nowhere, Some(14), |w| {
        w.props.columns = 1;
    });
    put(p, 22, WidgetKind::Button, nowhere, Some(21), |_| {});

    // A Grid whose cells are a RadioGroup (one cell, however many radio buttons), a Window (no
    // cell) and Labels: the rows are two cells wide.
    put(p, 23, WidgetKind::Grid, nowhere, Some(1), |w| {
        w.props.columns = 2
    });
    put(p, 24, WidgetKind::RadioGroup, nowhere, Some(23), |_| {});
    put(p, 25, WidgetKind::Label, nowhere, Some(23), |_| {});
    put(p, 26, WidgetKind::Window, nowhere, Some(23), |w| {
        w.props.text = "In a grid".to_owned();
    });
    put(p, 27, WidgetKind::Label, nowhere, Some(23), |_| {});
    put(p, 28, WidgetKind::Label, nowhere, Some(23), |_| {});
    put(p, 29, WidgetKind::Window, nowhere, Some(23), |w| {
        w.props.text = "Last in a grid".to_owned();
    });

    // The other Layout kinds, nested in each other.
    put(p, 30, WidgetKind::Vertical, (320.0, 20.0), None, |_| {});
    put(
        p,
        31,
        WidgetKind::HorizontalWrapped,
        nowhere,
        Some(30),
        |_| {},
    );
    for id in 32..=34 {
        put(p, id, WidgetKind::Button, nowhere, Some(31), |_| {});
    }
    put(p, 35, WidgetKind::RightToLeft, nowhere, Some(30), |_| {});
    put(p, 36, WidgetKind::Button, nowhere, Some(35), |_| {});
    put(p, 37, WidgetKind::Label, nowhere, Some(35), |_| {});
    put(p, 38, WidgetKind::Horizontal, nowhere, Some(30), |_| {});
    put(p, 39, WidgetKind::Vertical, nowhere, Some(38), |_| {});
    put(p, 40, WidgetKind::Label, nowhere, Some(39), |_| {});
    put(p, 41, WidgetKind::Label, nowhere, Some(39), |_| {});
    put(p, 42, WidgetKind::RightToLeft, nowhere, Some(38), |_| {});
    put(p, 43, WidgetKind::Checkbox, nowhere, Some(42), |_| {});

    // A flow Group (vertical, titled, with a tooltip) and a horizontal one that is larger than
    // its default; a flow Window; a flow ScrollBox of a size of its own, and one of the default.
    put(p, 50, WidgetKind::Group, (320.0, 300.0), None, |w| {
        w.props.tooltip = "A group".to_owned();
    });
    put(p, 51, WidgetKind::Label, nowhere, Some(50), |_| {});
    put(p, 52, WidgetKind::Button, nowhere, Some(50), |_| {});
    put(p, 53, WidgetKind::Group, nowhere, Some(50), |w| {
        w.props.horizontal = true;
        w.props.text.clear();
        size(w, 300.0, 60.0);
    });
    put(p, 54, WidgetKind::Label, nowhere, Some(53), |_| {});
    put(p, 55, WidgetKind::Label, nowhere, Some(53), |_| {});
    put(p, 56, WidgetKind::Window, (20.0, 400.0), None, |w| {
        w.props.text = "Tools".to_owned();
        w.props.tooltip = "A window".to_owned();
        size(w, 320.0, 240.0);
    });
    put(p, 57, WidgetKind::Label, nowhere, Some(56), |_| {});
    put(p, 58, WidgetKind::ScrollBox, nowhere, Some(56), |w| {
        w.props.tooltip = "Scrolls".to_owned();
        size(w, 240.0, 90.0);
    });
    put(p, 59, WidgetKind::Label, nowhere, Some(58), |_| {});
    put(p, 60, WidgetKind::Button, nowhere, Some(58), |_| {});
    put(p, 61, WidgetKind::ScrollBox, nowhere, Some(56), |_| {});
    put(p, 62, WidgetKind::Label, nowhere, Some(61), |_| {});
    // A window with the default size, in a flow of its own.
    put(p, 63, WidgetKind::Window, nowhere, Some(30), |w| {
        w.props.text = "Plain window".to_owned();
    });
    put(p, 64, WidgetKind::Label, nowhere, Some(63), |_| {});

    // Children with a size of their own, in a flow: each has a size setting that the generator
    // emits only because it is not the default of the kind.
    put(p, 70, WidgetKind::Vertical, (700.0, 20.0), None, |_| {});
    let sized = [
        (WidgetKind::Button, (240.0, 50.0)),
        (WidgetKind::ImageTextButton, (260.0, 50.0)),
        (WidgetKind::TextEdit, (300.0, 36.0)),
        (WidgetKind::Password, (180.0, 36.0)),
        (WidgetKind::TextArea, (360.0, 120.0)),
        (WidgetKind::Slider, (300.0, 24.0)),
        (WidgetKind::AngleSelector, (150.0, 28.0)),
        (WidgetKind::ProgressBar, (300.0, 30.0)),
        (WidgetKind::ComboBox, (120.0, 28.0)),
        (WidgetKind::Image, (64.0, 48.0)),
        (WidgetKind::Placeholder, (120.0, 40.0)),
        (WidgetKind::Code, (400.0, 150.0)),
        (WidgetKind::Group, (180.0, 90.0)),
    ];
    for (i, (kind, (width, height))) in sized.into_iter().enumerate() {
        put(p, 71 + i as u64, kind, nowhere, Some(70), |w| {
            size(w, width, height)
        });
    }
    // A Tree and a Code editor are scroll areas that take the height that is left, unless they
    // have a size of their own.
    put(p, 84, WidgetKind::Tree, nowhere, Some(70), |w| {
        size(w, 200.0, 80.0)
    });
    put(p, 85, WidgetKind::Tree, nowhere, Some(70), |_| {});
    // The one that is not a flow: its children keep their x/y inside the container.
    put(p, 90, WidgetKind::Group, nowhere, Some(70), |w| {
        w.props.flow = false;
        w.pos = egui::pos2(700.0, 500.0);
        size(w, 200.0, 90.0);
    });
    put(p, 91, WidgetKind::Label, (715.0, 530.0), Some(90), |_| {});

    // One widget of every kind that is not a container, in a flow: the plain, the disabled one
    // with a tooltip and a disabled tooltip, and the ones that own a state.
    put(p, 100, WidgetKind::Vertical, (1000.0, 20.0), None, |_| {});
    let mut id = 101;
    for kind in WidgetKind::all().iter().filter(|k| !k.is_container()) {
        for variant in 0..3 {
            put(p, id, *kind, nowhere, Some(100), |w| {
                if variant >= 1 {
                    w.props.tooltip = format!("Tooltip of widget {id}");
                }
                if variant == 2 {
                    w.props.enabled = false;
                    w.props.disabled_tooltip = format!("Disabled tooltip of widget {id}");
                }
            });
            id += 1;
        }
    }

    // Layout kinds placed absolutely get a rect; one is disabled, one has no children.
    put(p, 400, WidgetKind::Horizontal, (20.0, 700.0), None, |w| {
        size(w, 300.0, 40.0);
    });
    put(p, 401, WidgetKind::Button, nowhere, Some(400), |_| {});
    put(p, 402, WidgetKind::Label, nowhere, Some(400), |_| {});
    put(p, 403, WidgetKind::Grid, (340.0, 700.0), None, |w| {
        w.props.enabled = false;
        w.props.tooltip = "Not applied to a layout".to_owned();
        size(w, 300.0, 80.0);
    });
    put(p, 404, WidgetKind::Label, nowhere, Some(403), |_| {});
    put(p, 405, WidgetKind::Vertical, (700.0, 700.0), None, |_| {});
    // A flow container in a dock panel, and a Layout kind in a panel that has no children.
    put(p, 410, WidgetKind::Horizontal, (10.0, 10.0), None, |w| {
        w.area = DockArea::Left;
    });
    put(p, 411, WidgetKind::Label, nowhere, Some(410), |_| {});
    put(p, 412, WidgetKind::Button, nowhere, Some(410), |_| {});
    put(p, 413, WidgetKind::RightToLeft, (10.0, 60.0), None, |w| {
        w.area = DockArea::Left;
    });

    project.panel_left_enabled = true;
    project
}

/// Fill everywhere: one widget of every kind filling both ways as a root of the canvas (a
/// container placing its filled Label by x/y) and as a child of a Vertical (a container holding
/// its filled Label in a flow), a Group, ScrollBox,
/// CollapsingHeader and Window holding filled children placed by x/y (and a Group and a filled
/// ScrollBox doing so as children of the Vertical), a Horizontal where a filled
/// Button takes what a Label leaves, and filled roots of the left and top panels.
pub fn fill_project() -> Project {
    let mut project = Project::default();
    let p = &mut project;
    let fill = |w: &mut Widget, width: bool, height: bool| {
        w.props.fill_width = width;
        w.props.fill_height = height;
    };
    let nowhere = (999.0, 999.0);
    let mut id = 1;
    put(p, 1000, WidgetKind::Vertical, (400.0, 20.0), None, |_| {});
    for (i, kind) in WidgetKind::all().iter().enumerate() {
        let y = 20.0 + 30.0 * i as f32;
        // The root places its children by x/y, the one in the Vertical (by default) in a flow.
        put(p, id, *kind, (20.0, y), None, |w| {
            fill(w, true, true);
            w.props.flow = false;
        });
        put(p, id + 1, *kind, nowhere, Some(1000), |w| {
            fill(w, true, i % 2 == 0)
        });
        if kind.is_container() {
            put(
                p,
                id + 2,
                WidgetKind::Label,
                (30.0, y + 40.0),
                Some(id),
                |w| fill(w, true, false),
            );
            put(p, id + 3, WidgetKind::Label, nowhere, Some(id + 1), |w| {
                fill(w, true, false)
            });
        }
        id += 4;
    }

    // Containers placing filled children by x/y, one inside another.
    put(p, 2000, WidgetKind::Group, (20.0, 1200.0), None, |w| {
        w.size = egui::vec2(400.0, 300.0);
        w.props.flow = false;
    });
    put(
        p,
        2001,
        WidgetKind::ScrollBox,
        (40.0, 1240.0),
        Some(2000),
        |w| {
            fill(w, true, false);
            w.props.flow = false;
        },
    );
    put(
        p,
        2002,
        WidgetKind::Button,
        (50.0, 1250.0),
        Some(2001),
        |w| fill(w, true, false),
    );
    put(
        p,
        2003,
        WidgetKind::CollapsingHeader,
        (40.0, 1400.0),
        Some(2000),
        |w| {
            w.props.checked = true;
            w.props.flow = false;
        },
    );
    put(
        p,
        2004,
        WidgetKind::TextArea,
        (60.0, 1430.0),
        Some(2003),
        |w| fill(w, true, true),
    );
    put(p, 2005, WidgetKind::Window, (500.0, 1200.0), None, |w| {
        w.props.flow = false;
    });
    put(
        p,
        2006,
        WidgetKind::Placeholder,
        (510.0, 1250.0),
        Some(2005),
        |w| fill(w, true, true),
    );

    // Containers in a flow placing filled children by x/y: the room is the stored content size,
    // or what egui has left on an axis the container fills.
    put(p, 2100, WidgetKind::Group, nowhere, Some(1000), |w| {
        w.props.flow = false;
    });
    put(
        p,
        2101,
        WidgetKind::Button,
        (1009.0, 1030.0),
        Some(2100),
        |w| fill(w, true, true),
    );
    put(p, 2102, WidgetKind::ScrollBox, nowhere, Some(1000), |w| {
        w.props.flow = false;
        fill(w, true, false);
    });
    put(
        p,
        2103,
        WidgetKind::Label,
        (1005.0, 1005.0),
        Some(2102),
        |w| fill(w, true, false),
    );

    // What a row has left after a label.
    put(p, 3000, WidgetKind::Horizontal, (20.0, 1600.0), None, |w| {
        w.size = egui::vec2(400.0, 40.0);
    });
    put(p, 3001, WidgetKind::Label, nowhere, Some(3000), |_| {});
    put(p, 3002, WidgetKind::Button, nowhere, Some(3000), |w| {
        fill(w, true, false)
    });

    // Roots of dock panels.
    put(p, 4000, WidgetKind::Placeholder, (5.0, 10.0), None, |w| {
        w.area = DockArea::Left;
        fill(w, false, true);
    });
    put(p, 4001, WidgetKind::Button, (5.0, 5.0), None, |w| {
        w.area = DockArea::Top;
        fill(w, true, false);
    });
    project.panel_left_enabled = true;
    project.panel_top_enabled = true;
    project
}
