//! The generated code lays its widgets out where the designer drew them.
//!
//! `codegen_compiles` only checks that the generated code compiles. This test runs it: it
//! generates the UI-only code of a few projects, builds one small runner crate out of them (it
//! needs `egui` only), runs every `generated_ui` for a few frames in a headless egui context and
//! reads where the text of each label was painted. A label has no padding, so its text lies at
//! the top-left corner of its rect, which is the origin of its dock area (read from a label at
//! 0, 0) plus the canvas position of the widget, however deeply the widget is nested in
//! containers.
//!
//! The runner crate lives under `CARGO_TARGET_TMPDIR` with a target directory of its own, for the
//! reason `codegen_compiles` gives. The first run builds egui there (about 15 seconds); later runs
//! only build the runner.

use egui::pos2;
use egui_rad_builder::app::CodeGenFormat;
use egui_rad_builder::codegen::{CodegenOptions, generate};
use egui_rad_builder::project::Project;
use egui_rad_builder::widget::{DockArea, Widget, WidgetId, WidgetKind};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A project to run, with how far (in points) a label may be from where the canvas puts it.
struct Probe {
    name: &'static str,
    project: Project,
    tolerance: f32,
}

/// A widget with a three-letter `text`, which the runner reports the position of when it is a
/// Label or a Heading.
fn widget(
    id: u64,
    kind: WidgetKind,
    text: &str,
    pos: (f32, f32),
    size: (f32, f32),
    parent: Option<u64>,
    area: DockArea,
) -> Widget {
    let mut props = kind.default_props();
    props.text = text.to_owned();
    // The probes place the children of a container by their canvas positions, not in a flow.
    props.flow = false;
    Widget {
        id: WidgetId::new(id),
        kind,
        pos: pos2(pos.0, pos.1),
        size: egui::vec2(size.0, size.1),
        z: id as i32,
        area,
        props,
        parent: parent.map(WidgetId::new),
        name: None,
    }
}

/// The widgets of `area`, with the id and the area filled in.
struct Area {
    area: DockArea,
    next_id: u64,
    widgets: Vec<Widget>,
}

impl Area {
    fn new(area: DockArea) -> Self {
        // The label that gives the origin of the area.
        let mut this = Self {
            area,
            next_id: 1,
            widgets: Vec::new(),
        };
        this.add(WidgetKind::Label, "ORG", (0.0, 0.0), (100.0, 24.0), None);
        this
    }

    /// Adds a widget and returns its id.
    fn add(
        &mut self,
        kind: WidgetKind,
        text: &str,
        pos: (f32, f32),
        size: (f32, f32),
        parent: Option<u64>,
    ) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.widgets
            .push(widget(id, kind, text, pos, size, parent, self.area));
        id
    }

    /// The widget with the id `id`.
    fn get(&mut self, id: u64) -> &mut Widget {
        &mut self.widgets[id as usize - 1]
    }
}

fn probes() -> Vec<Probe> {
    use WidgetKind::*;
    let mut probes = Vec::new();

    // A horizontal group: its layout is for the title only. A Label, a Heading and a ScrollBox
    // with a Label in it, all taller than their text.
    let mut canvas = Area::new(DockArea::Free);
    let group = canvas.add(Group, "Grp", (50.0, 60.0), (300.0, 300.0), None);
    canvas.get(group).props.horizontal = true;
    canvas.add(Label, "AAA", (60.0, 110.0), (100.0, 40.0), Some(group));
    canvas.add(Heading, "HHH", (60.0, 160.0), (100.0, 50.0), Some(group));
    let scroll = canvas.add(ScrollBox, "Scr", (60.0, 230.0), (200.0, 80.0), Some(group));
    canvas.add(Label, "SSS", (70.0, 240.0), (100.0, 24.0), Some(scroll));
    probes.push(Probe {
        name: "horizontal_group",
        project: Project {
            widgets: canvas.widgets,
            ..Project::default()
        },
        tolerance: 0.1,
    });

    // Every container kind, a vertical group included, and containers in containers: a
    // CollapsingHeader in a Group, a Group in a Window, a ScrollBox in the canvas.
    let mut canvas = Area::new(DockArea::Free);
    let group = canvas.add(Group, "Grp", (50.0, 60.0), (300.0, 200.0), None);
    canvas.add(Label, "AAA", (60.0, 100.0), (100.0, 24.0), Some(group));
    let header = canvas.add(
        CollapsingHeader,
        "Hdr",
        (60.0, 140.0),
        (250.0, 100.0),
        Some(group),
    );
    canvas.add(Label, "BBB", (90.0, 180.0), (100.0, 24.0), Some(header));
    let window = canvas.add(Window, "Win", (400.0, 50.0), (280.0, 200.0), None);
    canvas.add(Label, "CCC", (420.0, 110.0), (100.0, 24.0), Some(window));
    let inner = canvas.add(Group, "Inn", (420.0, 150.0), (200.0, 80.0), Some(window));
    canvas.add(Label, "EEE", (440.0, 190.0), (100.0, 24.0), Some(inner));
    let scroll = canvas.add(ScrollBox, "Scr", (50.0, 300.0), (250.0, 100.0), None);
    canvas.add(Label, "DDD", (60.0, 310.0), (100.0, 24.0), Some(scroll));
    probes.push(Probe {
        name: "nested",
        project: Project {
            widgets: canvas.widgets,
            ..Project::default()
        },
        tolerance: 0.1,
    });

    // The title of a CollapsingHeader makes its header row taller, and its body starts lower:
    // the inset follows the title size, to within a point.
    let mut canvas = Area::new(DockArea::Free);
    let mut y = 40.0;
    for (n, text_size) in [None, Some(16.0), Some(24.0), Some(32.0), Some(48.0)]
        .into_iter()
        .enumerate()
    {
        let header = canvas.add(CollapsingHeader, "Hdr", (50.0, y), (250.0, 120.0), None);
        canvas.get(header).props.text_size = text_size;
        let inset = canvas.get(header).content_inset();
        let label = ["LA1", "LA2", "LA3", "LA4", "LA5"][n];
        canvas.add(
            Label,
            label,
            (50.0 + inset.x + 5.0, y + inset.y + 6.0),
            (100.0, 24.0),
            Some(header),
        );
        y += 130.0 + text_size.unwrap_or(0.0) * 2.0;
    }
    probes.push(Probe {
        name: "header_titles",
        project: Project {
            widgets: canvas.widgets,
            canvas_size: egui::vec2(700.0, 1000.0),
            ..Project::default()
        },
        tolerance: 1.0,
    });

    // The roots of a dock panel: all of them from the origin of the panel, not from where the
    // cursor of the panel has got to.
    let mut left = Area::new(DockArea::Left);
    left.add(Label, "AAA", (10.0, 10.0), (100.0, 24.0), None);
    left.add(Label, "BBB", (10.0, 100.0), (100.0, 24.0), None);
    left.add(Label, "CCC", (10.0, 160.0), (100.0, 24.0), None);
    let group = left.add(Group, "Grp", (10.0, 220.0), (200.0, 100.0), None);
    left.add(Label, "DDD", (30.0, 260.0), (100.0, 24.0), Some(group));
    probes.push(Probe {
        name: "left_panel",
        project: Project {
            widgets: left.widgets,
            panel_left_enabled: true,
            ..Project::default()
        },
        tolerance: 0.1,
    });
    let mut top = Area::new(DockArea::Top);
    top.add(Label, "AAA", (10.0, 10.0), (100.0, 24.0), None);
    top.add(Label, "BBB", (200.0, 10.0), (100.0, 24.0), None);
    probes.push(Probe {
        name: "top_panel",
        project: Project {
            widgets: top.widgets,
            panel_top_enabled: true,
            ..Project::default()
        },
        tolerance: 0.1,
    });
    probes
}

/// Flow layouts: every Layout kind and the visible containers with `flow` on, each placed by rect
/// on the canvas and holding labels with text of their own. Where egui puts the labels is checked
/// by `check_flow`; the positions of the children in the project mean nothing.
fn flow_project() -> Project {
    use WidgetKind::*;
    let mut canvas = Area::new(DockArea::Free);
    let nowhere = (999.0, 999.0);
    let small = (100.0, 24.0);
    let labels = |canvas: &mut Area, parent: u64, texts: &[&str]| {
        for text in texts {
            canvas.add(Label, text, nowhere, small, Some(parent));
        }
    };
    let row = canvas.add(Horizontal, "row", (50.0, 100.0), (400.0, 40.0), None);
    labels(&mut canvas, row, &["H1", "H2", "H3"]);
    let column = canvas.add(Vertical, "column", (50.0, 200.0), (200.0, 100.0), None);
    labels(&mut canvas, column, &["V1", "V2", "V3"]);
    let reversed = canvas.add(RightToLeft, "reversed", (50.0, 320.0), (400.0, 40.0), None);
    labels(&mut canvas, reversed, &["R1", "R2"]);
    let grid = canvas.add(Grid, "grid", (50.0, 400.0), (300.0, 150.0), None);
    canvas.get(grid).props.columns = 2;
    labels(&mut canvas, grid, &["G1", "G2", "G3", "G4", "G5"]);
    let wrapped = canvas.add(
        HorizontalWrapped,
        "wrapped",
        (50.0, 600.0),
        (130.0, 150.0),
        None,
    );
    // Buttons: a label breaks its own text where it does not fit, a button moves to the next line.
    for text in ["WWWWWWWWWW", "XXXXXXXXXX", "YYYYYYYYYY"] {
        canvas.add(Button, text, nowhere, small, Some(wrapped));
    }
    let header = canvas.add(
        CollapsingHeader,
        "Hdr",
        (500.0, 100.0),
        (250.0, 100.0),
        None,
    );
    canvas.get(header).props.flow = true;
    labels(&mut canvas, header, &["C1", "C2"]);
    let group = canvas.add(Group, "Grp", (500.0, 300.0), (200.0, 100.0), None);
    canvas.get(group).props.flow = true;
    labels(&mut canvas, group, &["P1", "P2"]);
    let scroll = canvas.add(ScrollBox, "Scr", (500.0, 450.0), (200.0, 100.0), None);
    canvas.get(scroll).props.flow = true;
    labels(&mut canvas, scroll, &["S1", "S2"]);
    // Layouts in layouts: a row of two columns.
    let outer = canvas.add(Horizontal, "outer", (500.0, 600.0), (300.0, 100.0), None);
    let left = canvas.add(Vertical, "left", nowhere, small, Some(outer));
    labels(&mut canvas, left, &["L1", "L2"]);
    let right = canvas.add(Vertical, "right", nowhere, small, Some(outer));
    labels(&mut canvas, right, &["M1", "M2"]);
    // A radio group is one cell of a grid, however many radio buttons it has; a Window is none.
    let cells = canvas.add(Grid, "cells", (50.0, 800.0), (400.0, 200.0), None);
    canvas.get(cells).props.columns = 2;
    let radio = canvas.add(RadioGroup, "radio", nowhere, small, Some(cells));
    canvas.get(radio).props.items = vec!["RA".to_owned(), "RB".to_owned(), "RC".to_owned()];
    labels(&mut canvas, cells, &["RL1", "RL2", "RL3"]);
    canvas.add(Window, "Win", nowhere, small, Some(cells));
    Project {
        widgets: canvas.widgets,
        canvas_size: egui::vec2(900.0, 1100.0),
        ..Project::default()
    }
}

/// Filled right-to-left rows holding one label each. A label in a right-to-left row ends at the
/// right edge of the row, and the texts are as wide, so how far right of "IH" (a row 100 wide at
/// x = 50) a label lies is how much further right its row ends than x = 150:
/// - "HI": a root at x = 50 filling the width, to the right edge of the window;
/// - "VR": filling the width in a Vertical 300 wide at x = 50 (the row ends at 350);
/// - "GR": filling the width at x = 60 in a Group (x by x) at x = 50, 300 wide, to the inner
///   edge of its frame (343);
/// - "FG": the same in a Group (x by x) 300 wide that is the child of a Vertical 600 wide at
///   x = 50: to the inner edge of the Group (343), not of the Vertical.
///
/// `src/canvas.rs` runs the same "HI", "IH" and "FG" rows in the designer, on the Canvas.
fn fill_project() -> Project {
    use WidgetKind::*;
    let mut canvas = Area::new(DockArea::Free);
    let row = |canvas: &mut Area, pos, parent, fill: bool, text: &str| {
        let id = canvas.add(RightToLeft, "row", pos, (100.0, 30.0), parent);
        canvas.get(id).props.fill_width = fill;
        canvas.add(Label, text, (0.0, 0.0), (40.0, 24.0), Some(id));
    };
    row(&mut canvas, (50.0, 100.0), None, true, "HI");
    row(&mut canvas, (50.0, 200.0), None, false, "IH");
    let column = canvas.add(Vertical, "column", (50.0, 300.0), (300.0, 100.0), None);
    row(&mut canvas, (0.0, 0.0), Some(column), true, "VR");
    let group = canvas.add(Group, "Grp", (50.0, 450.0), (300.0, 120.0), None);
    row(&mut canvas, (60.0, 500.0), Some(group), true, "GR");
    let column = canvas.add(Vertical, "column", (50.0, 650.0), (600.0, 200.0), None);
    let group = canvas.add(Group, "Grp", (0.0, 0.0), (300.0, 120.0), Some(column));
    row(&mut canvas, (10.0, 50.0), Some(group), true, "FG");
    Project {
        widgets: canvas.widgets,
        ..Project::default()
    }
}

/// Checks where `generated_ui` of [`fill_project`] painted its labels, on a window 1000 wide.
fn check_fill(at: &dyn Fn(&str) -> (f32, f32)) {
    let origin = at("ORG");
    let fixed = at("IH").0;
    // The central panel has the same margin on both sides: its content ends at 1000 - origin.x.
    for (text, ends_at) in [
        ("HI", 1000.0 - 2.0 * origin.0),
        ("VR", 350.0),
        ("GR", 343.0),
        ("FG", 343.0),
    ] {
        let gap = at(text).0 - fixed;
        assert!(
            (gap - (ends_at - 150.0)).abs() <= 1.0,
            "the row of {text:?} ends {gap} points right of the fixed one, not {}",
            ends_at - 150.0
        );
    }
}

/// Checks where `generated_ui` of [`flow_project`] painted its labels: the order and the direction
/// of each layout, and the cells of the grid. `at` gives where a text was painted.
fn check_flow(at: &dyn Fn(&str) -> (f32, f32)) {
    let origin = at("ORG");
    let same_y = |a: &str, b: &str| {
        assert!(
            (at(a).1 - at(b).1).abs() < 1.0,
            "{a} and {b} are not on one line"
        );
    };
    let same_x = |a: &str, b: &str| {
        assert!(
            (at(a).0 - at(b).0).abs() < 1.0,
            "{a} and {b} are not in one column"
        );
    };
    let right_of = |a: &str, b: &str| assert!(at(a).0 > at(b).0 + 1.0, "{a} is not right of {b}");
    let below = |a: &str, b: &str| assert!(at(a).1 > at(b).1 + 1.0, "{a} is not below {b}");

    // Horizontal: left to right, on one line, starting at the rect of the layout.
    right_of("H2", "H1");
    right_of("H3", "H2");
    same_y("H1", "H2");
    same_y("H2", "H3");
    assert!(
        (at("H1").0 - (origin.0 + 50.0)).abs() < 1.0,
        "{:?}",
        at("H1")
    );
    assert!(at("H1").1 >= origin.1 + 100.0 - 1.0 && at("H1").1 < origin.1 + 140.0);
    // Vertical: top to bottom, in one column.
    below("V2", "V1");
    below("V3", "V2");
    same_x("V1", "V3");
    assert!(
        (at("V1").0 - (origin.0 + 50.0)).abs() < 1.0
            && (at("V1").1 - (origin.1 + 200.0)).abs() < 1.0
    );
    // RightToLeft: the first child is the rightmost.
    right_of("R1", "R2");
    same_y("R1", "R2");
    // Grid with two columns: row by row, the last row short.
    right_of("G2", "G1");
    same_y("G1", "G2");
    below("G3", "G1");
    same_x("G3", "G1");
    same_x("G4", "G2");
    same_y("G3", "G4");
    below("G5", "G3");
    same_x("G5", "G1");
    // A wrapped row starts a new line when the next button does not fit.
    below("XXXXXXXXXX", "WWWWWWWWWW");
    below("YYYYYYYYYY", "XXXXXXXXXX");
    // The body of the CollapsingHeader and the content of the Group and ScrollBox stack.
    for (a, b) in [("C1", "C2"), ("P1", "P2"), ("S1", "S2")] {
        below(b, a);
        same_x(a, b);
    }
    assert!(
        at("C1").0 > origin.0 + 500.0 + 10.0,
        "the body of a header is indented: {:?}",
        at("C1")
    );
    below("P1", "Grp");
    // The radio group fills the first cell, as a column; the label follows in the second cell of
    // the row, and the next row starts below the radio buttons.
    below("RB", "RA");
    below("RC", "RB");
    same_x("RA", "RC");
    right_of("RL1", "RA");
    below("RL2", "RC");
    right_of("RL3", "RL2");
    same_y("RL2", "RL3");
    // Two columns side by side, each stacked.
    right_of("M1", "L1");
    same_y("L1", "M1");
    below("L2", "L1");
    below("M2", "M1");
    same_x("L1", "L2");
    same_x("M1", "M2");
}

/// What a runner prints for a probe or a control: `name|text|x|y` per painted text.
type Painted = HashMap<(String, String), (f32, f32)>;

/// Hand-written code with the flaw the generator once had: absolutely placed scopes inside a
/// horizontal layout. The probe has to see it, or it would not see the flaw come back.
const CONTROL: &str = r#"
fn generated_ui(ctx: &egui::Context, _state: &mut GeneratedState) {
    egui::CentralPanel::default().show(ctx, |ui| {
        let canvas = ui.min_rect().min;
        ui.horizontal(|ui| {
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                    canvas + egui::vec2(60.0, 110.0),
                    egui::vec2(100.0, 40.0),
                )),
                |ui| {
                    ui.label("AAA");
                },
            );
        });
    });
}
#[derive(Default)]
struct GeneratedState;
"#;

/// The runner: one module per case, each with the generated code and a `run` that paints it for
/// a few frames and returns the text of the last one.
fn runner(modules: &[(String, String)]) -> String {
    let mut main = String::from(
        r#"#![allow(dead_code, unused)]

fn text_positions(shapes: &[egui::epaint::ClippedShape], out: &mut Vec<(String, f32, f32)>) {
    fn walk(shape: &egui::Shape, out: &mut Vec<(String, f32, f32)>) {
        match shape {
            egui::Shape::Text(t) => out.push((t.galley.text().to_owned(), t.pos.x, t.pos.y)),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    for clipped in shapes {
        walk(&clipped.shape, out);
    }
}

fn run_frames(mut ui: impl FnMut(&egui::Context)) -> Vec<(String, f32, f32)> {
    let ctx = egui::Context::default();
    let mut texts = Vec::new();
    for frame in 0..6 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 1200.0),
            )),
            time: Some(frame as f64 * 0.1),
            predicted_dt: 0.1,
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| ui(ctx));
        texts.clear();
        text_positions(&output.shapes, &mut texts);
    }
    texts
}
"#,
    );
    for (name, code) in modules {
        main.push_str(&format!(
            "\nmod {name} {{\n{code}\npub fn run() -> Vec<(String, f32, f32)> {{\n    let mut state = GeneratedState::default();\n    crate::run_frames(|ctx| generated_ui(ctx, &mut state))\n}}\n}}\n"
        ));
    }
    main.push_str("\nfn main() {\n");
    for (name, _) in modules {
        main.push_str(&format!(
            "    for (text, x, y) in {name}::run() {{ println!(\"{name}|{{text}}|{{x}}|{{y}}\"); }}\n"
        ));
    }
    main.push_str("}\n");
    main
}

/// Writes `contents` to `path` unless it is already there, so unchanged files keep their mtime.
fn write_if_changed(path: &Path, contents: &str) {
    if std::fs::read_to_string(path).is_ok_and(|old| old == contents) {
        return;
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(path, contents).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
}

/// Builds and runs the runner made of `modules`; returns the painted text of every module.
fn run(modules: &[(String, String)]) -> Painted {
    let crate_dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("layout_probe");
    write_if_changed(
        &crate_dir.join("Cargo.toml"),
        "[package]\nname = \"layout-probe\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\negui = \"0.33\"\n\n[workspace]\n",
    );
    write_if_changed(&crate_dir.join("src").join("main.rs"), &runner(modules));
    // The lock file of the repository keeps egui at the version the rest of the tests use.
    let repo_lock = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.lock");
    std::fs::copy(&repo_lock, crate_dir.join("Cargo.lock"))
        .unwrap_or_else(|e| panic!("{}: {e}", repo_lock.display()));

    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .args(["run", "--quiet", "--color=never"])
        .current_dir(&crate_dir)
        .env("CARGO_TARGET_DIR", crate_dir.join("target"))
        .output()
        .unwrap_or_else(|e| panic!("could not run cargo: {e}"));
    assert!(
        output.status.success(),
        "the layout runner failed ({}) in {}:\n{}{}",
        output.status,
        crate_dir.display(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let mut painted = Painted::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let mut parts = line.splitn(4, '|');
        let (Some(name), Some(text), Some(x), Some(y)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        painted.insert(
            (name.to_owned(), text.to_owned()),
            (x.parse().unwrap(), y.parse().unwrap()),
        );
    }
    painted
}

fn ui_only(project: &Project) -> String {
    generate(
        project,
        &CodegenOptions {
            format: CodeGenFormat::UiOnly,
            comments: false,
        },
    )
}

#[test]
fn generated_code_lays_out_where_the_designer_drew_it() {
    let probes = probes();
    let mut modules: Vec<(String, String)> = Vec::new();
    for probe in &probes {
        assert_eq!(probe.project.parent_problems(), vec![], "{}", probe.name);
        modules.push((probe.name.to_owned(), ui_only(&probe.project)));
    }
    let flow = flow_project();
    assert_eq!(flow.parent_problems(), vec![]);
    modules.push(("flow".to_owned(), ui_only(&flow)));
    let fill = fill_project();
    assert_eq!(fill.parent_problems(), vec![]);
    modules.push(("fill".to_owned(), ui_only(&fill)));
    modules.push(("control_horizontal".to_owned(), CONTROL.to_owned()));
    let painted = run(&modules);

    let mut checked = 0;
    for probe in &probes {
        let at = |text: &str| {
            painted
                .get(&(probe.name.to_owned(), text.to_owned()))
                .unwrap_or_else(|| panic!("{}: no text {text:?} was painted", probe.name))
        };
        // The label at 0, 0 of the area is at the origin of the area.
        let origin = *at("ORG");
        for w in &probe.project.widgets {
            if !matches!(w.kind, WidgetKind::Label | WidgetKind::Heading) || w.props.text == "ORG" {
                continue;
            }
            let (x, y) = *at(&w.props.text);
            let expected = (origin.0 + w.pos.x, origin.1 + w.pos.y);
            assert!(
                (x - expected.0).abs() <= probe.tolerance
                    && (y - expected.1).abs() <= probe.tolerance,
                "{}: {:?} is painted at ({x}, {y}), the canvas has it at {expected:?} (origin {origin:?} + {:?})",
                probe.name,
                w.props.text,
                w.pos
            );
            checked += 1;
        }
    }
    // The probes are not vacuous: 3 + 5 + 5 + 4 + 2 labels.
    assert_eq!(checked, 19);

    // The flow layouts: egui places the labels, in the order of the widget list.
    check_flow(&|text: &str| {
        *painted
            .get(&("flow".to_owned(), text.to_owned()))
            .unwrap_or_else(|| panic!("flow: no text {text:?} was painted"))
    });

    // Fill: a filled row ends at the edge of the room its parent has at run time.
    check_fill(&|text: &str| {
        *painted
            .get(&("fill".to_owned(), text.to_owned()))
            .unwrap_or_else(|| panic!("fill: no text {text:?} was painted"))
    });

    // The control shows what a scope inside a horizontal layout does, so that this test can
    // see the flaw if it comes back: the label is centred in its 40 high rect.
    let control = painted[&("control_horizontal".to_owned(), "AAA".to_owned())];
    let origin = painted[&("horizontal_group".to_owned(), "ORG".to_owned())];
    assert!(
        control.1 > origin.1 + 110.0 + 5.0,
        "the control label is at {control:?}: not displaced, the probe is blind to the flaw"
    );
}
