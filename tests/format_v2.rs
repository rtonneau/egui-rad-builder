//! Project format version 2: one loader, sparse input, v1 migration, version check and the
//! grognon projects (real-world v0.2.2 files) as fixtures.

use egui_rad_builder::ops::Editor;
use egui_rad_builder::project::{FORMAT_VERSION, Project, ProjectError};
use egui_rad_builder::widget::{DockArea, WidgetId, WidgetKind};
use serde_json::{Value, json};
use std::path::PathBuf;

/// (file name, widget count) of the grognon fixtures.
const GROGNON: [(&str, usize); 9] = [
    ("beam-panel", 153),
    ("camera", 45),
    ("connection", 34),
    ("log", 13),
    ("main-window", 30),
    ("map", 12),
    ("spectrum", 8),
    ("stage", 175),
    ("workspace-window", 12),
];

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("grognon")
        .join(format!("{name}.json"))
}

/// A project JSON with the given widgets and the project fields every file must have.
fn project_json(widgets: Value) -> String {
    json!({
        "widgets": widgets,
        "canvas_size": { "x": 700.0, "y": 600.0 },
        "panel_top_enabled": false,
        "panel_bottom_enabled": false,
        "panel_left_enabled": false,
        "panel_right_enabled": false,
    })
    .to_string()
}

fn kind(name: &str) -> Value {
    json!({ "t": name })
}

#[test]
fn grognon_projects_open_with_the_right_widget_counts() {
    for (name, count) in GROGNON {
        let project = Project::load(fixture(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(project.widgets.len(), count, "{name}");
        assert_eq!(project.format_version, FORMAT_VERSION, "{name}");
        let editor = Editor::open(fixture(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(editor.project().widgets.len(), count, "{name}");
    }
}

#[test]
fn grognon_projects_keep_their_widgets_and_round_trip_losslessly() {
    for (name, _) in GROGNON {
        let text = std::fs::read_to_string(fixture(name)).unwrap();
        let raw: Value = serde_json::from_str(&text).unwrap();
        let project = Project::from_json(&text).unwrap();

        // Nothing the v0.2.2 file said is lost or changed on load.
        for (i, (w, r)) in project
            .widgets
            .iter()
            .zip(raw["widgets"].as_array().unwrap())
            .enumerate()
        {
            let at = format!("{name} widgets[{i}]");
            assert_eq!(w.id.get(), r["id"].as_u64().unwrap(), "{at}");
            assert_eq!(i64::from(w.z), r["z"].as_i64().unwrap(), "{at}");
            assert_eq!(w.props.text, r["props"]["text"].as_str().unwrap(), "{at}");
            assert_eq!(
                w.props.tooltip,
                r["props"]["tooltip"].as_str().unwrap(),
                "{at}"
            );
            assert_eq!(
                w.props.enabled,
                r["props"]["enabled"].as_bool().unwrap(),
                "{at}"
            );
            assert_eq!(w.parent, None, "{at}");
        }

        // Save, load, save again: equal projects and identical text.
        let saved = project.to_json().unwrap();
        let again = Project::from_json(&saved).unwrap();
        assert_eq!(again, project, "{name}");
        assert_eq!(again.to_json().unwrap(), saved, "{name}");
    }
}

#[test]
fn grognon_projects_are_migrated_from_version_1() {
    for (name, _) in GROGNON {
        let text = std::fs::read_to_string(fixture(name)).unwrap();
        let raw: Value = serde_json::from_str(&text).unwrap();
        assert!(raw.get("format_version").is_none(), "{name} is a v1 file");
        let project = Project::from_json(&text).unwrap();
        for w in &project.widgets {
            match w.kind {
                WidgetKind::TextEdit | WidgetKind::TextArea => {
                    assert_eq!(w.props.hint, "", "{name} id {}", w.id);
                }
                WidgetKind::Password => assert_eq!(w.props.hint, "password", "{name}"),
                WidgetKind::Spinner => assert_eq!(w.props.text, "", "{name}"),
                _ => {}
            }
        }
    }
}

/// A version 1 file has no `flow` and no children: its containers get the kind default, and
/// since they hold nothing the generated code is the placeholder it always was.
#[test]
fn version_1_containers_keep_their_generated_code() {
    use egui_rad_builder::app::CodeGenFormat;
    use egui_rad_builder::codegen::{CodegenOptions, generate};
    let containers = [
        "Group",
        "CollapsingHeader",
        "Window",
        "ScrollBox",
        "Columns",
    ];
    let v1 = |flow: Option<bool>| {
        let widgets: Vec<Value> = containers
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let mut props = json!({ "text": "Text" });
                if let Some(flow) = flow {
                    props["flow"] = json!(flow);
                }
                json!({ "id": i + 1, "kind": kind(name), "pos": { "x": 10.0, "y": 20.0 * i as f64 },
                        "size": { "x": 200.0, "y": 100.0 }, "area": "Free", "props": props })
            })
            .collect();
        Project::from_json(&project_json(Value::Array(widgets))).unwrap()
    };
    let loaded = v1(None);
    for w in &loaded.widgets {
        // New props are filled from the kind defaults: a flow for the visible containers only.
        assert_eq!(w.props.flow, w.kind.has_flow_prop(), "{:?}", w.kind);
        assert!(!w.props.striped, "{:?}", w.kind);
        assert_eq!(w.parent, None);
    }
    let code = |project: &Project, format| {
        generate(
            project,
            &CodegenOptions {
                format,
                comments: true,
            },
        )
    };
    for format in [CodeGenFormat::SingleFile, CodeGenFormat::UiOnly] {
        // Whatever `flow` is, a container without children generates the same placeholder.
        assert_eq!(
            code(&loaded, format),
            code(&v1(Some(false)), format),
            "{format:?}"
        );
        assert_eq!(
            code(&loaded, format),
            code(&v1(Some(true)), format),
            "{format:?}"
        );
        let text = code(&loaded, format);
        for placeholder in [
            "/* group contents */",
            "place your inner content here",
            "/* window contents */",
            "ui.label(\"Text\")",
        ] {
            assert!(text.contains(placeholder), "{format:?}: {placeholder}");
        }
        assert!(!text.contains("let origin"), "{format:?}");
    }
    // The grognon projects hold no children: every container of theirs is such a placeholder.
    for (name, _) in GROGNON {
        let project = Project::load(fixture(name)).unwrap();
        for w in project.widgets.iter().filter(|w| w.kind.is_container()) {
            assert!(project.children(w.id).is_empty(), "{name} widget {}", w.id);
        }
        assert!(
            !code(&project, CodeGenFormat::SingleFile).contains("let origin"),
            "{name}"
        );
    }
}

#[test]
fn a_sparse_widget_gets_the_kind_defaults() {
    let p = Project::from_json(&project_json(json!([{ "kind": kind("Button") }]))).unwrap();
    let w = &p.widgets[0];
    assert_eq!(w.id, WidgetId::new(1));
    assert_eq!(w.kind, WidgetKind::Button);
    assert_eq!(w.pos, egui::pos2(0.0, 0.0));
    assert_eq!(w.size, WidgetKind::Button.default_size());
    assert_eq!(w.z, 1);
    assert_eq!(w.area, DockArea::Free);
    assert_eq!(w.props, WidgetKind::Button.default_props());
    assert_eq!(w.parent, None);
    assert_eq!(p.format_version, 2);
}

#[test]
fn every_kind_loads_from_just_its_kind_with_its_own_defaults() {
    for k in WidgetKind::all() {
        let name = format!("{k:?}");
        let p = Project::from_json(&project_json(json!([{ "kind": kind(&name) }]))).unwrap();
        assert_eq!(p.widgets[0].kind, *k);
        assert_eq!(p.widgets[0].size, k.default_size(), "{name}");
        assert_eq!(p.widgets[0].props, k.default_props(), "{name}");
    }
}

#[test]
fn partial_props_are_merged_over_the_kind_defaults() {
    let p = Project::from_json(&project_json(json!([{
        "kind": kind("Slider"),
        "pos": { "x": 5.0, "y": 6.0 },
        "props": { "max": 10.0, "suffix": " mm", "decimals": 2 },
    }])))
    .unwrap();
    let w = &p.widgets[0];
    let mut expected = WidgetKind::Slider.default_props();
    expected.max = 10.0;
    expected.suffix = " mm".into();
    expected.decimals = Some(2);
    assert_eq!(w.props, expected);
    assert_eq!(w.pos, egui::pos2(5.0, 6.0));
    assert_eq!(w.size, WidgetKind::Slider.default_size());
}

#[test]
fn missing_ids_continue_after_the_largest_id_and_z_follows_the_id() {
    let p = Project::from_json(&project_json(json!([
        { "kind": kind("Label"), "id": 5, "z": -3 },
        { "kind": kind("Label") },
        { "kind": kind("Label"), "id": 2 },
        { "kind": kind("Label") },
    ])))
    .unwrap();
    let ids: Vec<u64> = p.widgets.iter().map(|w| w.id.get()).collect();
    assert_eq!(ids, [5, 6, 2, 7]);
    let zs: Vec<i32> = p.widgets.iter().map(|w| w.z).collect();
    assert_eq!(zs, [-3, 6, 2, 7]);
}

#[test]
fn version_1_files_are_migrated() {
    let p = Project::from_json(&project_json(json!([
        { "kind": kind("TextEdit"), "props": { "text": "Filter" } },
        { "kind": kind("TextArea"), "props": { "text": "Notes" } },
        { "kind": kind("Password"), "props": { "text": "password" } },
        { "kind": kind("Spinner"), "props": { "text": "Label" } },
        { "kind": kind("Label"), "props": { "text": "Keep" } },
    ])))
    .unwrap();
    assert_eq!(p.format_version, 2);
    let w = &p.widgets;
    assert_eq!(
        (w[0].props.text.as_str(), w[0].props.hint.as_str()),
        ("Filter", "")
    );
    assert_eq!(
        (w[1].props.text.as_str(), w[1].props.hint.as_str()),
        ("Notes", "")
    );
    assert_eq!(
        (w[2].props.text.as_str(), w[2].props.hint.as_str()),
        ("password", "password")
    );
    assert_eq!(w[3].props.text, "");
    assert_eq!(w[4].props.text, "Keep");
}

#[test]
fn version_2_files_are_not_migrated() {
    let mut value: Value = serde_json::from_str(&project_json(json!([
        { "kind": kind("TextEdit") },
        { "kind": kind("Spinner"), "props": { "text": "Busy" } },
    ])))
    .unwrap();
    value["format_version"] = json!(2);
    let p = Project::from_value(value).unwrap();
    assert_eq!(p.widgets[0].props.text, "");
    assert_eq!(p.widgets[0].props.hint, "Type here");
    assert_eq!(p.widgets[1].props.text, "Busy");
}

#[test]
fn a_newer_format_version_is_refused_naming_both_versions() {
    let mut value: Value = serde_json::from_str(&project_json(json!([]))).unwrap();
    value["format_version"] = json!(3);
    let err = Project::from_value(value.clone()).unwrap_err();
    assert!(matches!(
        err,
        ProjectError::UnsupportedVersion {
            found: 3,
            supported: 2
        }
    ));
    let message = err.to_string();
    assert!(
        message.contains("version 3") && message.contains("version 2"),
        "{message}"
    );
    assert!(Project::from_json(&value.to_string()).is_err());
    assert!(Editor::from_json(&value.to_string()).is_err());
}

#[test]
fn a_bad_format_version_is_an_error() {
    for bad in [json!(0), json!("2"), json!(1.5), json!(null), json!(-1)] {
        let mut value: Value = serde_json::from_str(&project_json(json!([]))).unwrap();
        value["format_version"] = bad.clone();
        let err = Project::from_value(value).unwrap_err();
        assert!(err.to_string().contains("format_version"), "{bad}: {err}");
    }
}

#[test]
fn errors_name_the_widget() {
    let err = Project::from_json(&project_json(json!([
        { "kind": kind("Label") },
        { "pos": { "x": 0.0, "y": 0.0 } },
        { "kind": kind("Dial") },
        { "kind": kind("Label"), "props": { "text": 7 } },
        { "kind": kind("Label"), "props": [] },
        7,
    ])))
    .unwrap_err();
    let ProjectError::Invalid(problems) = err else {
        panic!("expected Invalid");
    };
    assert_eq!(problems.len(), 5, "{problems:?}");
    assert!(problems[0].starts_with("widgets[1]") && problems[0].contains("kind"));
    assert!(problems[1].starts_with("widgets[2]") && problems[1].contains("Dial"));
    assert!(problems[2].starts_with("widgets[3]"));
    assert!(problems[3].starts_with("widgets[4]") && problems[3].contains("props"));
    assert!(problems[4].starts_with("widgets[5]"));
}

#[test]
fn project_level_errors_are_still_reported() {
    assert!(matches!(
        Project::from_json("not json"),
        Err(ProjectError::Json(_))
    ));
    assert!(matches!(
        Project::from_json("[1, 2]"),
        Err(ProjectError::Json(_))
    ));
    let err = Project::from_json(r#"{"widgets": []}"#).unwrap_err();
    assert!(err.to_string().contains("canvas_size"), "{err}");
}

#[test]
fn saving_writes_every_field_and_the_version() {
    let p = Project::from_json(&project_json(json!([{ "kind": kind("Button") }]))).unwrap();
    let saved: Value = serde_json::from_str(&p.to_json().unwrap()).unwrap();
    assert_eq!(saved["format_version"], 2);
    let w = saved["widgets"][0].as_object().unwrap();
    for key in ["id", "kind", "pos", "size", "z", "area", "props", "parent"] {
        assert!(w.contains_key(key), "{key}");
    }
    assert_eq!(w["parent"], Value::Null);
    let props = w["props"].as_object().unwrap();
    let keys: Vec<&str> = props.keys().map(String::as_str).collect();
    for key in [
        "text",
        "checked",
        "value",
        "min",
        "max",
        "items",
        "selected",
        "url",
        "year",
        "month",
        "day",
        "icon",
        "color",
        "tooltip",
        "horizontal",
        "enabled",
        "columns",
        "hint",
        "prefix",
        "suffix",
        "decimals",
        "step",
        "speed",
        "logarithmic",
        "disabled_tooltip",
        "text_color",
        "weak",
        "strong",
        "italics",
        "text_size",
        "flow",
        "striped",
        "fill_width",
        "fill_height",
        "lock_size",
        "lock_position",
        "keep_aspect",
    ] {
        assert!(keys.contains(&key), "{key}");
    }
    assert_eq!(props.len(), 37);
}

#[test]
fn parent_is_stored_and_round_trips() {
    let p = Project::from_json(&project_json(json!([
        { "kind": kind("Group"), "id": 1 },
        { "kind": kind("Button"), "id": 2, "parent": 1 },
    ])))
    .unwrap();
    assert_eq!(p.widgets[0].parent, None);
    assert_eq!(p.widgets[1].parent, Some(WidgetId::new(1)));
    let again = Project::from_json(&p.to_json().unwrap()).unwrap();
    assert_eq!(again, p);
}

#[test]
fn the_editor_loads_sparse_projects_and_saves_them_in_full() {
    let editor = Editor::from_json(&project_json(json!([
        { "kind": kind("Label") },
        { "kind": kind("Label") },
    ])))
    .unwrap();
    assert_eq!(editor.project().widgets.len(), 2);
    assert_eq!(editor.next_id(), 3);
    let saved: Value = serde_json::from_str(&editor.to_json().unwrap()).unwrap();
    assert_eq!(saved["widgets"][1]["id"], 2);
    assert_eq!(saved["widgets"][1]["props"]["text"], "Label");
}

#[test]
fn layout_flag_props_default_false_and_round_trip() {
    let p = Project::from_json(&project_json(json!([
        { "kind": kind("Button"), "id": 1 },
        { "kind": kind("Label"), "id": 2, "props": {
            "fill_width": true, "fill_height": true, "lock_size": true,
            "lock_position": true, "keep_aspect": true } },
    ])))
    .unwrap();
    let a = &p.widgets[0].props;
    assert!(!a.fill_width && !a.fill_height && !a.lock_size && !a.lock_position && !a.keep_aspect);
    let b = &p.widgets[1].props;
    assert!(b.fill_width && b.fill_height && b.lock_size && b.lock_position && b.keep_aspect);
    for text in [p.to_json().unwrap(), p.to_compact_json().unwrap()] {
        assert_eq!(Project::from_json(&text).unwrap(), p);
    }
    // Compact output leaves out false flags and keeps true ones.
    let compact: Value = serde_json::from_str(&p.to_compact_json().unwrap()).unwrap();
    assert!(
        compact["widgets"][0]
            .get("props")
            .is_none_or(|v| v.get("fill_width").is_none())
    );
    assert_eq!(compact["widgets"][1]["props"]["lock_size"], true);
}
