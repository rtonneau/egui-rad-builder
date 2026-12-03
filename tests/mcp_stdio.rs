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
