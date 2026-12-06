//! The generated code compiles.
//!
//! Generates code for the every-kind fixture, the nested fixture (every container with absolute
//! children, containers inside containers, disabled containers), the flow fixture (every Layout
//! kind, flow containers, grids, children with a size of their own) and the grognon projects in every
//! format and checks it all with one `cargo check`: a temporary crate under `CARGO_TARGET_TMPDIR` holds one module
//! per case and format. The crate gets its own target directory, because the build directory of
//! the `cargo test` that runs this test is locked until the tests finish. The first run builds
//! eframe there (a minute or two); later runs only check the generated modules.

mod support;

use egui_rad_builder::app::CodeGenFormat;
use egui_rad_builder::codegen::{CodegenOptions, generate};
use egui_rad_builder::project::Project;
use egui_rad_builder::widget::WidgetKind;
use std::path::{Path, PathBuf};
use std::process::Command;

/// How much of the compiler output a failure message carries; the rest is in `cargo-check.log`.
const MAX_REPORTED_OUTPUT: usize = 30_000;

/// A named project to generate code for.
struct Case {
    name: String,
    project: Project,
}

fn cases() -> Vec<Case> {
    let mut cases = vec![
        Case {
            name: "every_kind".to_owned(),
            project: support::every_kind_project(),
        },
        Case {
            name: "nested".to_owned(),
            project: support::nested_project(),
        },
        Case {
            name: "flow".to_owned(),
            project: support::flow_project(),
        },
        Case {
            name: "fill".to_owned(),
            project: support::fill_project(),
        },
    ];
    for name in support::GROGNON {
        cases.push(Case {
            name: name.replace('-', "_"),
            project: support::grognon_project(name),
        });
    }
    cases
}

fn generate_as(project: &Project, format: CodeGenFormat) -> String {
    generate(
        project,
        &CodegenOptions {
            format,
            comments: true,
        },
    )
}

/// Splits `separate_files` output into `(file name, contents)` at its `// FILE:` headers.
fn split_files(output: &str) -> Vec<(String, String)> {
    let lines: Vec<&str> = output.lines().collect();
    let headers: Vec<usize> = (0..lines.len())
        .filter(|&i| lines[i].starts_with("// FILE: "))
        .collect();
    let is_rule = |line: &str| line.starts_with("// ====");
    headers
        .iter()
        .enumerate()
        .map(|(n, &at)| {
            assert!(
                at > 0 && is_rule(lines[at - 1]) && is_rule(lines[at + 1]),
                "the header at line {} is not between two rules",
                at + 1
            );
            // The file runs from after the closing rule to before the next header's opening rule.
            let end = headers.get(n + 1).map_or(lines.len(), |next| next - 1);
            let name = lines[at].trim_start_matches("// FILE: ").to_owned();
            (name, lines[at + 2..end].join("\n") + "\n")
        })
        .collect()
}

/// The modules of one case: its code in each format, in a module of its own.
///
/// Returns the module sources and the `Cargo.toml` text the case's `separate_files` output has.
fn modules_of(case: &Case) -> (Vec<(String, String)>, String) {
    let name = &case.name;
    let mut modules = Vec::new();

    modules.push((
        format!("case_{name}_single_file"),
        generate_as(&case.project, CodeGenFormat::SingleFile),
    ));

    let separate = generate_as(&case.project, CodeGenFormat::SeparateFiles);
    let files = split_files(&separate);
    let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["Cargo.toml", "src/main.rs"], "{name}");
    let manifest = files[0].1.clone();
    modules.push((format!("case_{name}_separate_files"), files[1].1.clone()));

    // The UI-only output relies on `egui` being in scope.
    let ui_only = generate_as(&case.project, CodeGenFormat::UiOnly);
    modules.push((
        format!("case_{name}_ui_only"),
        format!("use eframe::egui;\n\n{ui_only}"),
    ));
    (modules, manifest)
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

/// Builds a crate named `crate_name` out of `modules` and runs `cargo check` on it.
///
/// `manifest` is a `Cargo.toml` as the `separate_files` output has it. Returns the compiler
/// output, or an error message that carries it.
fn cargo_check(
    crate_name: &str,
    manifest: &str,
    modules: &[(String, String)],
) -> Result<String, String> {
    let tmp = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("codegen_compiles");
    let crate_dir = tmp.join(crate_name);
    // One target directory for every crate, so that the dependencies are built once.
    let target_dir = tmp.join("target");

    // The generated manifest, as its own package and workspace.
    assert!(manifest.contains("name = \"generated-ui\""), "{manifest}");
    let manifest = manifest.replace(
        "name = \"generated-ui\"",
        &format!("name = \"{crate_name}\""),
    );
    write_if_changed(
        &crate_dir.join("Cargo.toml"),
        &format!("{manifest}\n[workspace]\n"),
    );

    // Deprecated egui API in the generated code is an error; unused code is not.
    let mut lib = String::from("#![allow(dead_code, unused)]\n#![deny(deprecated)]\n");
    for (name, code) in modules {
        lib.push_str(&format!("\nmod {name} {{\n{code}\n}}\n"));
    }
    write_if_changed(&crate_dir.join("src").join("lib.rs"), &lib);

    // The repository's lock file keeps the dependencies at the versions the rest of the tests
    // use; cargo prunes it to this crate's dependencies.
    let repo_lock = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.lock");
    std::fs::copy(&repo_lock, crate_dir.join("Cargo.lock"))
        .unwrap_or_else(|e| panic!("{}: {e}", repo_lock.display()));

    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .arg("check")
        .arg("--color=never")
        .current_dir(&crate_dir)
        .env("CARGO_TARGET_DIR", &target_dir)
        .output()
        .map_err(|e| format!("could not run cargo: {e}"))?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let log = crate_dir.join("cargo-check.log");
    std::fs::write(&log, &text).unwrap();

    if output.status.success() {
        return Ok(text);
    }
    let shown: String = text.chars().take(MAX_REPORTED_OUTPUT).collect();
    let cut = if shown.len() < text.len() {
        "\n[output cut]"
    } else {
        ""
    };
    Err(format!(
        "cargo check failed ({}) in {}\nfull output: {}\n{shown}{cut}",
        output.status,
        crate_dir.display(),
        log.display(),
    ))
}

#[test]
fn generated_code_compiles() {
    let cases = cases();
    let mut modules = Vec::new();
    let mut manifest: Option<String> = None;
    for case in &cases {
        let (case_modules, case_manifest) = modules_of(case);
        modules.extend(case_modules);
        // The dependencies are the same for every project; one manifest drives the crate.
        match &manifest {
            None => manifest = Some(case_manifest),
            Some(first) => assert_eq!(first, &case_manifest, "{}", case.name),
        }
    }
    assert_eq!(modules.len(), cases.len() * 3);

    let manifest = manifest.expect("at least one case");
    match cargo_check("cases", &manifest, &modules) {
        Ok(_) => {
            let names: Vec<&str> = modules.iter().map(|(name, _)| name.as_str()).collect();
            println!(
                "codegen_compiles: cargo check passed for {} modules: {}",
                names.len(),
                names.join(", ")
            );
        }
        Err(message) => panic!("{message}"),
    }
}

#[test]
fn a_compile_error_in_generated_code_fails_the_check() {
    let (_, manifest) = modules_of(&cases()[0]);
    let broken = vec![(
        "case_broken".to_owned(),
        "fn answer() -> u32 { \"not a number\" }".to_owned(),
    )];
    let message = cargo_check("broken", &manifest, &broken).expect_err("the check must fail");
    assert!(message.contains("error[E0308]"), "{message}");
    assert!(message.contains("not a number"), "{message}");
}

#[test]
fn the_every_kind_fixture_reaches_the_rarely_used_paths() {
    let code = generate_as(&support::every_kind_project(), CodeGenFormat::SingleFile);
    for (path, needle) in [
        (
            "a DragValue without a label",
            "|ui| { ui.add(egui::DragValue::new(&mut state.drag_",
        ),
        (
            "a disabled DragValue without a label",
            "|ui| { ui.add_enabled(false, egui::DragValue::new(&mut state.drag_",
        ),
        (
            "a TextArea with a hint",
            ".desired_rows(5).hint_text(\"A hint\")",
        ),
        (
            "a disabled tooltip",
            ".on_disabled_hover_text(\"Disabled tooltip of widget",
        ),
        (
            "a RichText with every style",
            ".color(egui::Color32::from_rgba_unmultiplied(200, 40, 40, 255)).size(17.5).weak().strong().italics()",
        ),
        (
            "a heading with its own style and every prop",
            "egui::RichText::new(\"Heading\").heading().color(",
        ),
        (
            "a Slider with every number format",
            ".logarithmic(true).step_by(0.5).prefix(\"~\").suffix(\" ms\").fixed_decimals(1)",
        ),
        (
            "a DragValue with a speed and decimals",
            ".speed(0.25).prefix(\"~\").suffix(\" ms\").fixed_decimals(1)",
        ),
        (
            "a vertical Separator",
            "egui::Separator::default().vertical()",
        ),
        ("a Spinner with a label", "ui.label(\"Loading\");"),
    ] {
        assert!(code.contains(needle), "the fixture has no {path}");
    }
    assert!(
        code.lines().any(|line| {
            line.contains("egui::TextEdit::singleline(&mut state.text_")
                && !line.contains("hint_text")
        }),
        "the fixture has no TextEdit without a hint"
    );
}

#[test]
fn the_nested_fixture_reaches_every_container_path() {
    let project = support::nested_project();
    assert_eq!(
        project.parent_problems(),
        vec![],
        "the fixture nests validly"
    );
    let code = generate_as(&project, CodeGenFormat::SingleFile);
    for (path, needle) in [
        (
            "a Group with children",
            "egui::Frame::group(ui.style()).show(ui, |ui| {\n",
        ),
        (
            "a horizontal Group inside a CollapsingHeader inside a Group",
            "ui.horizontal(|ui| { ui.strong(\"Inner group\"); ui.separator(); });",
        ),
        (
            "a CollapsingHeader with children",
            ".default_open(state.g1_open_4).show(ui, |ui| {\n",
        ),
        (
            "a ScrollBox that allocates the extent of its children",
            "ui.set_min_size(egui::vec2(230.0,224.0));",
        ),
        (
            "a ScrollBox with a tooltip overlay",
            "}); ui.interact(scroll.inner_rect, scroll.id.with(\"tooltip\")",
        ),
        (
            "a Window with children and a tooltip",
            "}) { window.response.on_hover_text(\"A window\"); }",
        ),
        (
            "a Window nested in a Group",
            ".open(&mut state.g30_window_33_open).show(ctx, |ui| {\n",
        ),
        ("a ScrollBox in a Window", ".id_salt((\"scroll_box\", 23))"),
        (
            "a disabled Group with children",
            "ui.add_enabled_ui(false, |ui| {\n",
        ),
        (
            "a disabled child",
            "ui.add_enabled(false, egui::Checkbox::new(",
        ),
        (
            "a disabled Window with children",
            "ui.add_enabled_ui(false, |ui| {\n                    let origin = ui.min_rect().min;",
        ),
        (
            "a child placed before the container's other children by z",
            "ui.push_id((\"widget\", 8), |ui| {",
        ),
        (
            "the origin of a dock panel, read once",
            "            let origin = ui.min_rect().min;\n            ui.push_id((\"widget\", 50), |ui| {",
        ),
        ("a child left of the content origin", "origin + egui::vec2("),
    ] {
        assert!(code.contains(needle), "the fixture has no {path}:\n{code}");
    }
    // The child of a container is placed from the container's content origin.
    assert!(
        code.matches("let origin = ui.min_rect().min;").count() >= 10,
        "every container with children opens its origin:\n{code}"
    );
    // The z order: widget 8 has the lowest z among the children of the Group 1, so it comes first.
    let eight = code.find("(\"widget\", 8)").expect("widget 8");
    let two = code.find("(\"widget\", 2)").expect("widget 2");
    assert!(eight < two, "{code}");
}

#[test]
fn the_flow_fixture_reaches_every_layout_and_flow_path() {
    let project = support::flow_project();
    assert_eq!(
        project.parent_problems(),
        vec![],
        "the fixture nests validly"
    );
    // Every Layout kind is in the fixture, and so is each kind in a flow.
    for kind in WidgetKind::all().iter().filter(|k| k.is_layout()) {
        assert!(project.widgets.iter().any(|w| w.kind == *kind), "{kind:?}");
    }
    for format in [
        CodeGenFormat::SingleFile,
        CodeGenFormat::SeparateFiles,
        CodeGenFormat::UiOnly,
    ] {
        let code = generate_as(&project, format);
        for (path, needle) in [
            ("a Horizontal", "ui.horizontal(|ui| {\n"),
            ("a Vertical", "ui.vertical(|ui| {\n"),
            ("a HorizontalWrapped", "ui.horizontal_wrapped(|ui| {\n"),
            (
                "a RightToLeft",
                "ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {",
            ),
            (
                "a striped Grid",
                "egui::Grid::new(\"grid_8\").num_columns(2).striped(true).show(ui, |ui| {\n",
            ),
            (
                "a Grid without stripes",
                "egui::Grid::new(\"grid_14\").num_columns(3).striped(false).show(ui, |ui| {\n",
            ),
            ("a row of a Grid", "ui.end_row();"),
            (
                "a CollapsingHeader in a flow, with its tooltip",
                ".show(ui, |ui| {\n                    ui.horizontal(|ui| {\n                        ui.label(\"X\");",
            ),
            (
                "a Separator in a flow",
                "                    ui.separator();\n                    egui::Grid::new(\"grid_8\")",
            ),
            (
                "a DragValue with a unit in a row",
                "ui.add(egui::DragValue::new(&mut state.ch1_drag_4).range(0.000..=100.000).suffix(\" mm\")).on_hover_text(\"Millimetres\");",
            ),
            (
                "a Window in a flow",
                "egui::Window::new(\"Plain window\").open(&mut state.window_63_open).show(ctx, |ui| {",
            ),
            (
                "a Window with a size of its own",
                ".default_size(egui::vec2(320.0,240.0)).open(&mut state.window_56_open)",
            ),
            (
                "a ScrollBox with a size of its own, in a flow",
                ".id_salt((\"scroll_box\", 58)).max_width(236.0).max_height(86.0)",
            ),
            (
                "a ScrollBox of the default size, in a flow",
                ".id_salt((\"scroll_box\", 61)).auto_shrink([false,false])",
            ),
            (
                "a Group in a flow",
                "ui.set_min_size(egui::vec2(236.0,136.0));\n                    ui.vertical(|ui| {\n                        ui.strong(\"Group\"); ui.separator();",
            ),
            (
                "a horizontal Group in a flow",
                "ui.set_min_size(egui::vec2(286.0,46.0));",
            ),
            (
                "a Button with a size of its own",
                ".min_size(egui::vec2(240.0,50.0))",
            ),
            (
                "a TextEdit with a width of its own",
                ".desired_width(300.0)",
            ),
            ("a ComboBox with a width of its own", ".width(120.0)"),
            (
                "a Slider with a size of its own",
                "ui.add_sized(egui::vec2(300.0,24.0), egui::Slider::new(",
            ),
            (
                "a ProgressBar with a size of its own",
                ".desired_width(300.0).desired_height(30.0)",
            ),
            (
                "an Image with a size of its own",
                ".fit_to_exact_size(egui::vec2(64.0,48.0))",
            ),
            ("a Placeholder", "ui.set_min_size(egui::vec2(120.0,40.0));"),
            (
                "a Group that is not a flow, in a flow",
                "let origin = ui.min_rect().min;",
            ),
            (
                "a disabled Layout kind placed by rect",
                "ui.add_enabled_ui(false, |ui| {\n",
            ),
            (
                "a Tree with a maximum height in a flow",
                ".id_salt((\"tree_scroll\", 84)).max_width(200.0).max_height(80.0).auto_shrink([false,false])",
            ),
            (
                "a Code editor with a maximum height in a flow",
                ".id_salt((\"code_scroll\", 82)).max_height(150.0)",
            ),
            (
                "a Window in a Grid",
                "egui::Window::new(\"Last in a grid\")",
            ),
            (
                "a RadioGroup in a Grid, as one cell",
                "ui.vertical(|ui| {\n                        let items = vec![\"Option A\"",
            ),
            (
                "an absolutely placed Layout kind",
                "ui.push_id((\"widget\", 400), |ui| {",
            ),
        ] {
            assert!(
                code.contains(needle),
                "{format:?}: the fixture has no {path}"
            );
        }
        // The widgets of a flow are plain calls: only the widgets placed by rect have an id scope.
        for id in [2, 3, 8, 9, 31, 36, 51, 71, 101] {
            assert!(
                !code.contains(&format!("(\"widget\", {id})")),
                "{format:?}: widget {id} is in a flow and needs no scope"
            );
        }
    }
}

#[test]
fn the_fill_fixture_reaches_every_fill_path() {
    let project = support::fill_project();
    assert_eq!(
        project.parent_problems(),
        vec![],
        "the fixture nests validly"
    );
    let code = generate_as(&project, CodeGenFormat::SingleFile);
    for (path, needle) in [
        (
            "the room of the canvas",
            "egui::vec2(700.0, 600.0));\n        let available = ui.available_size();",
        ),
        (
            "a root filling both ways",
            "egui::vec2((available.x - 20.0).max(0.0),(available.y - 20.0).max(0.0))",
        ),
        (
            "the room of a container's content",
            "let origin = ui.min_rect().min;\n                    let available = ui.available_size();",
        ),
        ("a filled body", "ui.available_width()"),
        ("a body filling the height", "ui.available_height()"),
        (
            "a filled scroll box",
            ".max_width(ui.available_width() - 4.0)",
        ),
        (
            "the room of a container in a flow, its stored content",
            "let available = egui::vec2(",
        ),
        (
            "the room of a container in a flow, on an axis it fills",
            "let available = egui::vec2(ui.available_width(),",
        ),
    ] {
        assert!(code.contains(needle), "the fixture has no {path}:\n{code}");
    }
}
