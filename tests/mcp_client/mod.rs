//! A client for the MCP server binary over stdio, shared by the integration tests.
//!
//! It spawns `egui-rad-builder-mcp` and speaks newline-delimited JSON-RPC 2.0 to it.

#![allow(dead_code)]

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

/// How long to wait for one response before failing the test.
pub const TIMEOUT: Duration = Duration::from_secs(30);

/// A running server and the pipes to talk to it.
pub struct Client {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next_id: u64,
}

/// Outcome of a tool call: the `isError` flag and the text content.
pub struct ToolOutput {
    pub is_error: bool,
    pub text: String,
}

impl ToolOutput {
    /// Text of a successful call; panics with the server's message otherwise.
    pub fn ok(&self) -> &str {
        assert!(!self.is_error, "tool call failed: {}", self.text);
        &self.text
    }

    /// Text parsed as JSON; the call must have succeeded.
    pub fn json(&self) -> Value {
        serde_json::from_str(self.ok()).expect("tool result is JSON")
    }
}

impl Client {
    pub fn start() -> Self {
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

    pub fn send(&mut self, message: &Value) {
        let stdin = self.stdin.as_mut().expect("stdin open");
        writeln!(stdin, "{message}").expect("write request");
        stdin.flush().expect("flush request");
    }

    /// Sends a request and returns the response with the matching id.
    pub fn request(&mut self, method: &str, params: Value) -> Value {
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

    pub fn handshake(&mut self) -> Value {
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

    pub fn call(&mut self, tool: &str, arguments: Value) -> ToolOutput {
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
    pub fn shutdown(mut self) {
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
