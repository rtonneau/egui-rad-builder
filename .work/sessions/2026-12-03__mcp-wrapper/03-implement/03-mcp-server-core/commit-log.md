# Ticket 03: mcp-server-core

**Status:** ✅ Done

## Local Test Result

Command: `cargo build --bins && cargo test`

Result: both binaries build; `cargo test` ran 68 unit tests in the lib (including 9 new `mcp::tests`), 0 failed. Output in `.scratch/tests/2026-12-03__mcp-wrapper/evidence/verification.txt`.

Extra checks (same evidence file):
- `cargo build --no-default-features --bins` builds the GUI binary alone; `cargo tree --no-default-features -e normal -i tokio` reports tokio is not in the graph (AC 4).
- `cargo clippy --all-targets` and `cargo fmt --check` are clean.
- Live stdio session (`.scratch/tests/2026-12-03__mcp-wrapper/stdio_smoke.py`, output in `evidence/stdio_smoke.txt`) against `target/debug/egui-rad-builder-mcp.exe`: initialize, tools/list (11 tools), then new/open/save/get/list/close, add/update/delete/duplicate and list_kinds. Errors (duplicate project name, unknown kind, unknown property, unknown widget id, missing file, closed project) come back as `isError` tool results; the process exits 0 when stdin closes.

Not covered: no automated stdio integration test yet (ticket 05 owns it); the smoke script is a manual check.

## Review Notes

Acceptance Criteria:
1. Binary starts, speaks MCP over stdio, lists tools: verified live (see smoke output) and by the unit test `lists_expected_tools`.
2. Named projects with own history: `Workspace` keeps a `BTreeMap<String, Entry>` of `ops::Editor`; tools new_project, open_project, save_project (path optional once known), get_project (the JSON the GUI saves), list_projects, close_project. Names are caller handles (trimmed, non-empty, unique).
3. Widget tools list_kinds, add_widget, update_widget, delete_widgets, duplicate_widgets. Failures return `Result<String, String>` `Err`, which rmcp turns into `isError: true`; no unwrap or panic on user input. update_widget builds and validates the new widget first, so a bad value changes nothing, and applies it with `Editor::edit` as one undo step (a no-op update records none). delete and duplicate refuse the whole call if any id is unknown.
4. rmcp and tokio are optional dependencies behind a default-on `mcp` feature; the MCP bin has `required-features = ["mcp"]`; `mod mcp` is cfg-gated. The GUI code never references them, and `--no-default-features` removes tokio from the graph. A default build still compiles them into the lib.

rmcp: pinned `=3.12.1` (latest on crates.io today), features server, macros, transport-io. The API was checked in the crate source (`~/.cargo/registry/src/*/rmcp-3.12.1` plus 3.11.0 for macros docs): `ServerConfig`/`Implementation::new`, `#[tool_router]`/`#[tool_handler]`, `Parameters<T>`, `Result<T, E>` conversion to `is_error`, `stdio()`, `serve`/`waiting`. Differs from older 0.x memory (`ServerInfo` is now `ServerConfig`).

Design notes: add_widget takes only kind, x, y, area (defaults for the rest) because `Editor::add_widget` records its own undo step and adding props/size there would need a second step; use update_widget afterwards. Argument-shape errors (missing field, wrong type) and unknown tool names are reported by rmcp as JSON-RPC invalid-params protocol errors, not tool results. Tools return compact JSON text, not structured output. Kind names match leniently (`Button`, `image text button`); props are patched by field name with unknown keys rejected, plus range checks (finite numbers, month 1-12, day 1-31, columns 1-10, selected < items.len()).

Changes after review: replaced `#[expect(dead_code)]` on the router field with `#[allow]` because the expectation was unfulfilled in test builds; fixed three test assertions that assumed `Pos2` serializes as an array (it is `{x, y}`). Ran `cargo fmt` (only touched the new file). Review rounds: 0 external; self-review only.

## Blockers / Challenges

None blocking. crates.io access worked. The rmcp 3.x API differs from older versions, handled by reading the source. Python's default cp1252 decoding broke the first smoke run on the emoji in default props; fixed in the script with `encoding="utf-8"`.

## Commits

- 5cd7d4d feat: MCP server with project and widget tools (ticket 03)

## Time Spent

7m (ticket-start.js to ticket-complete.js)
