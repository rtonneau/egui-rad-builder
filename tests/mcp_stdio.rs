//! End-to-end test of the MCP server binary over stdio.
//!
//! Spawns `egui-rad-builder-mcp`, speaks newline-delimited JSON-RPC 2.0 to it
//! and drives a realistic design session: create a project, add widgets, align,
//! generate code in every format, undo and redo. The generated code is compared
//! with what the library's code generator produces for the same project, which
//! is the code path the GUI uses.

#![cfg(feature = "mcp")]

use egui_rad_builder::app::CodeGenFormat;
use egui_rad_builder::codegen::{CodegenOptions, generate};
use egui_rad_builder::project::Project;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

/// How long to wait for one response before failing the test.
const TIMEOUT: Duration = Duration::from_secs(30);

/// A running server and the pipes to talk to it.
struct Client {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next_id: u64,
}

/// Outcome of a tool call: the `isError` flag and the text content.
struct ToolOutput {
    is_error: bool,
    text: String,
}

impl ToolOutput {
    /// Text of a successful call; panics with the server's message otherwise.
    fn ok(&self) -> &str {
        assert!(!self.is_error, "tool call failed: {}", self.text);
        &self.text
    }

    /// Text parsed as JSON; the call must have succeeded.
    fn json(&self) -> Value {
        serde_json::from_str(self.ok()).expect("tool result is JSON")
    }
}

impl Client {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_egui-rad-builder-mcp"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn egui-rad-builder-mcp");
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().expect("piped stdout");
        let (tx, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            stdin,
            lines,
            next_id: 0,
        }
    }

    fn send(&mut self, message: &Value) {
        let stdin = self.stdin.as_mut().expect("stdin open");
        writeln!(stdin, "{message}").expect("write request");
        stdin.flush().expect("flush request");
    }

    /// Sends a request and returns the response with the matching id.
    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let line = self
                .lines
                .recv_timeout(TIMEOUT)
                .unwrap_or_else(|e| panic!("no response to {method}: {e}"));
            let message: Value = serde_json::from_str(&line)
                .unwrap_or_else(|e| panic!("server wrote non-JSON to stdout ({e}): {line}"));
            if message.get("id") == Some(&json!(id)) {
                return message;
            }
        }
    }

    fn handshake(&mut self) -> Value {
        let response = self.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": {"name": "mcp_stdio test", "version": "0"}
            }),
        );
        self.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        response["result"].clone()
    }

    fn call(&mut self, tool: &str, arguments: Value) -> ToolOutput {
        let response = self.request("tools/call", json!({"name": tool, "arguments": arguments}));
        let result = response
            .get("result")
            .unwrap_or_else(|| panic!("protocol error calling {tool}: {response}"));
        let text = result["content"]
            .as_array()
            .and_then(|c| c.first())
            .and_then(|c| c["text"].as_str())
            .unwrap_or_default()
            .to_owned();
        ToolOutput {
            is_error: result["isError"].as_bool().unwrap_or(false),
            text,
        }
    }

    /// Closes stdin and waits for the server to exit on its own.
    fn shutdown(mut self) {
        drop(self.stdin.take());
        let deadline = std::time::Instant::now() + TIMEOUT;
        loop {
            match self.child.try_wait().expect("poll server") {
                Some(status) => {
                    assert!(status.success(), "server exited with {status}");
                    return;
                }
                None if std::time::Instant::now() > deadline => {
                    let _ = self.child.kill();
                    panic!("server did not exit after stdin was closed");
                }
                None => thread::sleep(Duration::from_millis(20)),
            }
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // Reaps the process when a test fails before shutdown().
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn xs(widgets: &Value) -> Vec<f64> {
    widgets["widgets"]
        .as_array()
        .expect("widgets array")
        .iter()
        .map(|w| w["pos"]["x"].as_f64().expect("pos.x"))
        .collect()
}

/// Code the library generates for project JSON, as the GUI would.
fn library_code(project_json: &str, format: CodeGenFormat, comments: bool) -> String {
    let project = Project::from_json(project_json).expect("project JSON loads");
    generate(&project, &CodegenOptions { format, comments })
}

#[test]
fn drives_a_design_session_over_stdio() {
    let mut c = Client::start();

    // Handshake and tool catalog.
    let init = c.handshake();
    assert_eq!(init["serverInfo"]["name"], "egui-rad-builder-mcp");
    assert!(init["capabilities"]["tools"].is_object());
    let listed = c.request("tools/list", json!({}));
    let mut names: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .map(|t| t["name"].as_str().expect("tool name"))
        .collect();
    names.sort_unstable();
    assert_eq!(names.len(), 22, "tools: {names:?}");
    for expected in [
        "new_project",
        "add_widget",
        "align_widgets",
        "generate_code",
        "undo",
        "redo",
        "describe_format",
        "render_png",
    ] {
        assert!(names.contains(&expected), "missing tool {expected}");
    }

    // Create a project and add widgets.
    let created = c.call("new_project", json!({"project": "demo"})).json();
    assert_eq!(created["name"], "demo");
    assert_eq!(created["widgets"], 0);
    let rendered = c.request(
        "tools/call",
        json!({"name": "render_png", "arguments": {"project": "demo"}}),
    );
    let content = rendered["result"]["content"].as_array().expect("content");
    assert_eq!(content[0]["type"], "image");
    assert_eq!(content[0]["mimeType"], "image/png");
    assert!(
        content[0]["data"]
            .as_str()
            .is_some_and(|d| d.starts_with("iVBOR"))
    );
    assert!(
        content[1]["text"]
            .as_str()
            .is_some_and(|t| t.contains("pixels"))
    );
    let bad = c.call("render_png", json!({"project": "demo", "widget": 999}));
    assert!(bad.is_error, "{}", bad.text);

    let button = c
        .call(
            "add_widget",
            json!({"project": "demo", "kind": "Button", "x": 10, "y": 20}),
        )
        .json();
    let label = c
        .call(
            "add_widget",
            json!({"project": "demo", "kind": "Label", "x": 80, "y": 60}),
        )
        .json();
    let slider = c
        .call(
            "add_widget",
            json!({"project": "demo", "kind": "Slider", "x": 200, "y": 10}),
        )
        .json();
    let ids: Vec<u64> = [&button, &label, &slider]
        .iter()
        .map(|w| w["id"].as_u64().expect("widget id"))
        .collect();
    assert_eq!(ids.len(), 3);
    c.call(
        "update_widget",
        json!({"project": "demo", "id": ids[0], "props": {"text": "Go"}}),
    )
    .json();

    // Align: all widgets end up on the leftmost edge, as one undo step.
    let before_align = c
        .call("get_project", json!({"project": "demo"}))
        .ok()
        .to_owned();
    let aligned = c
        .call(
            "align_widgets",
            json!({"project": "demo", "ids": ids, "how": "left"}),
        )
        .json();
    assert_eq!(xs(&aligned), [10.0, 10.0, 10.0]);
    let after_align = c
        .call("get_project", json!({"project": "demo"}))
        .ok()
        .to_owned();
    assert_ne!(before_align, after_align);

    // Code generation through MCP matches the library generator on the same
    // project, in all three formats, with and without comments.
    let formats = [
        ("single_file", CodeGenFormat::SingleFile),
        ("separate_files", CodeGenFormat::SeparateFiles),
        ("ui_only", CodeGenFormat::UiOnly),
    ];
    let mut outputs: Vec<String> = Vec::new();
    for (name, format) in formats {
        for comments in [true, false] {
            let mcp_code = c
                .call(
                    "generate_code",
                    json!({"project": "demo", "format": name, "comments": comments}),
                )
                .ok()
                .to_owned();
            assert!(!mcp_code.is_empty(), "{name} produced no code");
            assert_eq!(
                mcp_code,
                library_code(&after_align, format, comments),
                "{name} (comments: {comments}) differs from the library generator"
            );
            if comments {
                outputs.push(mcp_code);
            }
        }
    }
    // The three formats are really different outputs.
    assert_ne!(outputs[0], outputs[1]);
    assert_ne!(outputs[0], outputs[2]);
    assert_ne!(outputs[1], outputs[2]);
    // Omitted options default to a single file with comments.
    let default_code = c
        .call("generate_code", json!({"project": "demo"}))
        .ok()
        .to_owned();
    assert_eq!(default_code, outputs[0]);
    // Generating code does not change the project.
    assert_eq!(
        c.call("get_project", json!({"project": "demo"})).ok(),
        after_align
    );

    // Undo reverts the align; redo restores it exactly.
    let undone = c.call("undo", json!({"project": "demo"})).json();
    assert_eq!(undone["can_redo"], true);
    assert_eq!(
        c.call("get_project", json!({"project": "demo"})).ok(),
        before_align
    );
    let code_undone = c
        .call("generate_code", json!({"project": "demo"}))
        .ok()
        .to_owned();
    assert_eq!(
        code_undone,
        library_code(&before_align, CodeGenFormat::SingleFile, true)
    );
    assert_ne!(code_undone, default_code);
    let redone = c.call("redo", json!({"project": "demo"})).json();
    assert_eq!(redone["can_redo"], false);
    assert_eq!(
        c.call("get_project", json!({"project": "demo"})).ok(),
        after_align
    );
    let redo_again = c.call("redo", json!({"project": "demo"}));
    assert!(redo_again.is_error, "redo with nothing to redo must fail");

    // Undo all the way back to the empty project, then fail cleanly.
    let mut undos = 0;
    while !c.call("undo", json!({"project": "demo"})).is_error {
        undos += 1;
        assert!(undos < 20, "undo never ran out of history");
    }
    assert_eq!(undos, 5); // align, update, three adds
    let empty = c.call("list_projects", json!({})).json();
    assert_eq!(empty["projects"][0]["widgets"], 0);

    // Errors are tool errors and the server keeps answering.
    let missing = c.call("get_project", json!({"project": "nope"}));
    assert!(missing.is_error && missing.text.contains("no project named"));
    let bad_kind = c.call("add_widget", json!({"project": "demo", "kind": "Teapot"}));
    assert!(bad_kind.is_error && bad_kind.text.contains("unknown widget kind"));
    assert!(c.call("list_kinds", json!({})).json()["kinds"].is_array());

    c.shutdown();
}

#[test]
fn saved_projects_round_trip_and_validate() {
    let mut c = Client::start();
    c.handshake();

    c.call("new_project", json!({"project": "one"})).json();
    c.call(
        "add_widget",
        json!({"project": "one", "kind": "Checkbox", "x": 5, "y": 6, "area": "Top"}),
    )
    .json();
    let json_text = c
        .call("get_project", json!({"project": "one"}))
        .ok()
        .to_owned();

    // The project JSON validates and is what the library loads.
    let report = c
        .call("validate_project", json!({"json": json_text}))
        .json();
    assert_eq!(report["valid"], true, "report: {report}");
    assert_eq!(report["widgets"], 1);
    let bad = c.call("validate_project", json!({"json": "{bad"})).json();
    assert_eq!(bad["valid"], false);

    // Save, reopen under another name, and get the same project back.
    let path = std::env::temp_dir().join(format!("rad-mcp-stdio-{}.json", std::process::id()));
    let path_text = path.to_str().expect("utf-8 temp path").to_owned();
    c.call("save_project", json!({"project": "one", "path": path_text}))
        .json();
    let opened = c
        .call("open_project", json!({"project": "two", "path": path_text}))
        .json();
    assert_eq!(opened["widgets"], 1);
    let reopened = c
        .call("get_project", json!({"project": "two"}))
        .ok()
        .to_owned();
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        serde_json::from_str::<Value>(&reopened).expect("JSON"),
        serde_json::from_str::<Value>(&json_text).expect("JSON")
    );
    assert_eq!(
        c.call("generate_code", json!({"project": "two"})).ok(),
        library_code(&json_text, CodeGenFormat::SingleFile, true)
    );

    c.shutdown();
}

/// Ids of one node of an `add_widgets` result, children first-level only.
fn child_ids(node: &Value) -> Vec<u64> {
    node["children"]
        .as_array()
        .expect("children array")
        .iter()
        .map(|c| c["id"].as_u64().expect("child id"))
        .collect()
}

#[test]
fn builds_nested_layouts_and_reads_them_back_over_stdio() {
    let mut c = Client::start();
    c.handshake();
    c.call("new_project", json!({"project": "ui"})).json();

    // One call adds a Window holding a striped Grid with three children.
    let added = c
        .call(
            "add_widgets",
            json!({"project": "ui", "widgets": [{
                "kind": "Window", "x": 10, "y": 10, "width": 300, "height": 200,
                "children": [{
                    "kind": "Grid", "props": {"columns": 2, "striped": true},
                    "children": [
                        {"kind": "Label", "props": {"text": "Name"}},
                        {"kind": "TextEdit", "props": {"hint": "your name"}},
                        {"kind": "Button", "props": {"text": "Send"}}
                    ]
                }]
            }]}),
        )
        .json();
    let window = &added["widgets"][0];
    assert_eq!(window["kind"], "Window");
    let grid_ids = child_ids(window);
    assert_eq!(grid_ids.len(), 1);
    let grid = &window["children"][0];
    assert_eq!(grid["kind"], "Grid");
    assert_eq!(child_ids(grid).len(), 3);
    assert_eq!(
        c.call("list_projects", json!({})).json()["projects"][0]["widgets"],
        5
    );

    // The whole tree is one undo step; redo brings it back.
    c.call("undo", json!({"project": "ui"})).json();
    assert_eq!(
        c.call("list_projects", json!({})).json()["projects"][0]["widgets"],
        0
    );
    c.call("redo", json!({"project": "ui"})).json();

    // A batch with a bad entry fails as a whole and changes nothing.
    let bad = c.call(
        "add_widgets",
        json!({"project": "ui", "widgets": [{"kind": "Button"}, {"kind": "Label", "children": [{"kind": "Button"}]}]}),
    );
    assert!(
        bad.is_error && bad.text.contains("not a container"),
        "{}",
        bad.text
    );
    assert_eq!(
        c.call("list_projects", json!({})).json()["projects"][0]["widgets"],
        5
    );

    // Compact output is shorter, still holds the parent links and loads back
    // to the same project through import_project.
    let full = c
        .call("get_project", json!({"project": "ui"}))
        .ok()
        .to_owned();
    let compact = c
        .call("get_project", json!({"project": "ui", "compact": true}))
        .ok()
        .to_owned();
    assert!(compact.len() < full.len(), "compact is not shorter");
    let compact_json: Value = serde_json::from_str(&compact).expect("compact JSON");
    assert_eq!(compact_json["format_version"], 2);
    let parents = compact_json["widgets"]
        .as_array()
        .expect("widgets")
        .iter()
        .filter(|w| w.get("parent").is_some_and(|p| !p.is_null()))
        .count();
    assert_eq!(parents, 4);
    let imported = c
        .call(
            "import_project",
            json!({"project": "copy", "json": compact}),
        )
        .json();
    assert_eq!(imported["widgets"], 5);
    assert_eq!(
        serde_json::from_str::<Value>(c.call("get_project", json!({"project": "copy"})).ok())
            .expect("JSON"),
        serde_json::from_str::<Value>(&full).expect("JSON")
    );
    let bad_import = c.call("import_project", json!({"project": "x", "json": "{bad"}));
    assert!(bad_import.is_error, "{}", bad_import.text);

    // Nesting a widget with update_widget moves it into the container.
    let loose = c
        .call(
            "add_widget",
            json!({"project": "ui", "kind": "Checkbox", "x": 400, "y": 300}),
        )
        .json();
    let moved = c
        .call(
            "update_widget",
            json!({"project": "ui", "id": loose["id"], "parent": grid_ids[0], "index": 0}),
        )
        .json();
    assert_eq!(moved["parent"], json!(grid_ids[0]));

    // The renderer draws the tree, with ids and cropped to the Window.
    let rendered = c.request(
        "tools/call",
        json!({"name": "render_png", "arguments": {
            "project": "ui", "show_ids": true, "widget": window["id"]
        }}),
    );
    let content = rendered["result"]["content"].as_array().expect("content");
    assert_eq!(content[0]["type"], "image");
    assert!(
        content[0]["data"]
            .as_str()
            .is_some_and(|d| d.starts_with("iVBOR"))
    );
    assert!(
        content[1]["text"]
            .as_str()
            .is_some_and(|t| t.contains("pixels"))
    );

    c.shutdown();
}

#[test]
fn validate_project_reports_layout_warnings_over_stdio() {
    let mut c = Client::start();
    c.handshake();
    c.call("new_project", json!({"project": "w"})).json();
    c.call(
        "add_widget",
        json!({"project": "w", "kind": "Group", "x": 0, "y": 0}),
    )
    .json();
    c.call(
        "update_widget",
        json!({"project": "w", "id": 1, "width": 400, "height": 300}),
    )
    .json();
    // Lies inside the Group's rect but is not its child.
    c.call(
        "add_widget",
        json!({"project": "w", "kind": "Label", "x": 20, "y": 20}),
    )
    .json();
    let text = c
        .call("get_project", json!({"project": "w"}))
        .ok()
        .to_owned();
    let report = c.call("validate_project", json!({"json": text})).json();
    assert_eq!(report["valid"], true, "report: {report}");
    let warnings: Vec<&str> = report["warnings"]
        .as_array()
        .expect("warnings")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        warnings
            .iter()
            .any(|m| m.contains("lies inside container 1") && m.contains("not its child")),
        "{warnings:?}"
    );

    // Nesting the label removes the warning.
    c.call(
        "update_widget",
        json!({"project": "w", "id": 2, "parent": 1}),
    )
    .json();
    let text = c
        .call("get_project", json!({"project": "w"}))
        .ok()
        .to_owned();
    let report = c.call("validate_project", json!({"json": text})).json();
    assert!(
        !report["warnings"]
            .to_string()
            .contains("lies inside container"),
        "report: {report}"
    );

    // A file from a newer format is refused.
    let newer = c
        .call(
            "validate_project",
            json!({"json": "{\"format_version\": 99, \"widgets\": []}"}),
        )
        .json();
    assert_eq!(newer["valid"], false);

    c.shutdown();
}

#[test]
fn validates_and_renders_a_filled_widget_over_stdio() {
    let mut c = Client::start();
    c.handshake();
    c.call("new_project", json!({"project": "f"})).json();
    // Stored sizes too big for their parents: filled, the widgets fit where they are drawn.
    let added = c
        .call(
            "add_widgets",
            json!({"project": "f", "widgets": [
                {
                    "kind": "Placeholder", "x": 100, "y": 500, "width": 900, "height": 60,
                    "props": {"fill_width": true}
                },
                {
                    "kind": "Group", "x": 0, "y": 0, "width": 300, "height": 200,
                    "props": {"flow": false},
                    "children": [{
                        "kind": "Button", "x": 20, "y": 40, "width": 500,
                        "props": {"fill_width": true}
                    }]
                }
            ]}),
        )
        .json();
    let filled = added["widgets"][0]["id"].clone();
    let text = c
        .call("get_project", json!({"project": "f"}))
        .ok()
        .to_owned();
    let report = c.call("validate_project", json!({"json": text})).json();
    assert_eq!(report["valid"], true, "report: {report}");
    assert_eq!(report["warnings"], json!([]), "report: {report}");

    // Cropped to the filled widget: from x = 100 to the right edge of the 700 wide canvas.
    let rendered = c.request(
        "tools/call",
        json!({"name": "render_png", "arguments": {"project": "f", "widget": filled}}),
    );
    let content = rendered["result"]["content"].as_array().expect("content");
    assert_eq!(content[0]["type"], "image");
    let size = content[1]["text"].as_str().expect("size text");
    let (width, height) = size
        .split(" pixels")
        .next()
        .and_then(|s| s.split_once(" x "))
        .map(|(w, h)| (w.parse::<i64>().unwrap(), h.parse::<i64>().unwrap()))
        .unwrap_or_else(|| panic!("no size in {size:?}"));
    assert!((width - 600).abs() <= 2, "{size}");
    assert!((height - 60).abs() <= 2, "{size}");

    // Without Fill, the same stored width sticks out of the canvas.
    c.call(
        "update_widget",
        json!({"project": "f", "id": filled, "props": {"fill_width": false}}),
    )
    .json();
    let text = c
        .call("get_project", json!({"project": "f"}))
        .ok()
        .to_owned();
    let report = c.call("validate_project", json!({"json": text})).json();
    assert!(
        report["warnings"]
            .to_string()
            .contains("extends outside the canvas"),
        "report: {report}"
    );

    c.shutdown();
}

#[test]
fn names_widgets_and_addresses_them_by_name_over_stdio() {
    let mut c = Client::start();
    c.handshake();
    c.call("new_project", json!({"project": "n"})).json();

    // Typed names in a tree; the result gives every Name and marks the Auto ones.
    let added = c
        .call(
            "add_widgets",
            json!({"project": "n", "widgets": [
                {"kind": "Group", "name": "form", "props": {"flow": false}, "children": [
                    {"kind": "TextEdit", "name": "email"},
                    {"kind": "Checkbox"}
                ]},
                {"kind": "Button", "name": "send", "x": 300, "y": 10}
            ]}),
        )
        .json();
    let form = &added["widgets"][0];
    assert_eq!(form["name"], "form");
    assert_eq!(form["children"][0]["name"], "email");
    assert_eq!(form["children"][1]["name"], "form_checked_3");
    assert_eq!(form["children"][1]["name_auto"], true);
    let single = c
        .call(
            "add_widget",
            json!({"project": "n", "kind": "Label", "x": 300, "y": 60, "name": "status"}),
        )
        .json();
    assert_eq!(single["name"], "status");

    // A taken or invalid name is a tool error that changes nothing.
    for (name, expect) in [
        ("email", "already used by widget 2"),
        ("Send!", "invalid name"),
    ] {
        let refused = c.call(
            "add_widget",
            json!({"project": "n", "kind": "Label", "name": name}),
        );
        assert!(
            refused.is_error && refused.text.contains(expect),
            "{}",
            refused.text
        );
    }
    assert_eq!(
        c.call("list_projects", json!({})).json()["projects"][0]["widgets"],
        5
    );

    // update_widget addresses the widget and its new container by Name, and renames it.
    let moved = c
        .call(
            "update_widget",
            json!({"project": "n", "id": "send", "parent": "form", "index": 0,
                   "name": "submit"}),
        )
        .json();
    assert_eq!(moved["parent"], 1);
    assert_eq!(moved["name"], "submit");
    // null goes back to an Auto name, which follows the container's Typed name.
    let auto = c
        .call(
            "update_widget",
            json!({"project": "n", "id": "submit", "name": null}),
        )
        .json();
    assert_eq!(auto["name"], "form_button_4");
    assert_eq!(auto["name_auto"], true);

    // Lists of widgets take Names (and ids) too.
    let aligned = c
        .call(
            "align_widgets",
            json!({"project": "n", "ids": ["status", "form_button_4", 2], "how": "left"}),
        )
        .json();
    assert!(
        aligned["widgets"]
            .as_array()
            .expect("widgets")
            .iter()
            .any(|w| w["name"] == "status"),
        "{aligned}"
    );
    let rendered = c.request(
        "tools/call",
        json!({"name": "render_png", "arguments": {"project": "n", "widget": "form"}}),
    );
    assert_eq!(
        rendered["result"]["content"][0]["type"], "image",
        "{rendered}"
    );

    // An unknown Name is a clear tool error.
    let unknown = c.call(
        "delete_widgets",
        json!({"project": "n", "ids": ["status", "nope"]}),
    );
    assert!(
        unknown.is_error && unknown.text.contains("no widget named `nope`"),
        "{}",
        unknown.text
    );
    let unknown = c.call(
        "update_widget",
        json!({"project": "n", "id": "email", "parent": "nowhere"}),
    );
    assert!(
        unknown.is_error && unknown.text.contains("no widget named `nowhere`"),
        "{}",
        unknown.text
    );

    // get_project marks Auto names; importing the text keeps them Auto, so renaming the
    // container still renames its children.
    let text = c
        .call("get_project", json!({"project": "n", "compact": true}))
        .ok()
        .to_owned();
    let value: Value = serde_json::from_str(&text).expect("JSON");
    let marked: Vec<(String, bool)> = value["widgets"]
        .as_array()
        .expect("widgets")
        .iter()
        .map(|w| {
            (
                w["name"].as_str().expect("name").to_owned(),
                w["name_auto"] == true,
            )
        })
        .collect();
    assert!(marked.contains(&("form".to_owned(), false)), "{marked:?}");
    assert!(
        marked.contains(&("form_checked_3".to_owned(), true)),
        "{marked:?}"
    );
    c.call("import_project", json!({"project": "copy", "json": text}))
        .json();
    c.call(
        "update_widget",
        json!({"project": "copy", "id": "form", "name": "signup"}),
    )
    .json();
    let copy = c
        .call("get_project", json!({"project": "copy"}))
        .ok()
        .to_owned();
    assert!(copy.contains("signup_checked_3"), "{copy}");
    assert!(copy.contains("signup_button_4"), "{copy}");
    // The generated state fields carry the Names, as the library generates them.
    let code = c
        .call("generate_code", json!({"project": "copy"}))
        .ok()
        .to_owned();
    assert!(code.contains("signup_checked_3"), "{code}");
    assert_eq!(code, library_code(&copy, CodeGenFormat::SingleFile, true));

    // validate_project reports invalid and duplicate Typed names; import refuses them.
    let mut bad = value.clone();
    bad["widgets"][1]["name"] = json!("form");
    bad["widgets"][1]
        .as_object_mut()
        .expect("widget")
        .remove("name_auto");
    bad["widgets"][2]["name"] = json!("Bad-Name");
    bad["widgets"][2]
        .as_object_mut()
        .expect("widget")
        .remove("name_auto");
    let report = c
        .call("validate_project", json!({"json": bad.to_string()}))
        .json();
    assert_eq!(report["valid"], false, "{report}");
    let problems = report["problems"].to_string();
    assert!(
        problems.contains("the name `form` is already used by widgets[0]"),
        "{report}"
    );
    assert!(problems.contains("invalid name"), "{report}");
    let refused = c.call(
        "import_project",
        json!({"project": "bad", "json": bad.to_string()}),
    );
    assert!(
        refused.is_error
            && refused
                .text
                .contains("already used by widgets[0] (id 1, Group)"),
        "{}",
        refused.text
    );

    c.shutdown();
}
