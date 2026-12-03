# Session: mcp-wrapper

**Date:** 2026-12-03T13:04:59.952Z
**Status:** Grill phase complete

## Problem Statement

An AI agent cannot design egui UIs with egui-rad-builder: the project model and code generation are only reachable through the GUI. We want an MCP server wrapping the builder so an agent can create, edit, lay out and generate code for projects headlessly, and rebuild an existing egui UI as a builder-compatible project.

## Context & Constraints

- **Current behavior:** Codegen (`generate_single_file`, `generate_separate_files`, `generate_ui_only`), alignment/distribute/match-size, duplicate and undo/redo are private methods on `RadBuilderApp` (src/app.rs, ~3300 lines) tied to GUI state and selection. `Project` is crate-private. Codegen is one-way; there is no ingest path.
- **Pain point:** Nothing is scriptable or callable without a window.
- **Dependencies:** Keep GUI behavior and existing tests unchanged; project JSON format stays compatible. Rust edition 2024, egui/eframe 0.33.
- **Tech stack:** Rust, serde/serde_json, official `rmcp` SDK (stdio transport; brings tokio).

## Success Metrics

- The GUI behaves as before and all existing tests pass after the refactor.
- A new binary `egui-rad-builder-mcp` speaks MCP over stdio and exposes the agreed tools; a stdio integration test creates a project, adds/edits widgets, aligns them, generates code in all three formats, and undoes/redoes.
- Code generated through MCP is identical to GUI-generated code for the same project.

## Architecture & Approach

- Extract a GUI-free core module (project operations, selection-free layout ops over widget id lists, History, codegen in 3 formats) from app.rs; the GUI delegates to it.
- Second binary `src/bin/egui-rad-builder-mcp.rs` using rmcp over stdio. State: many named in-memory projects (caller-chosen names), each with its own undo history; open/save by file path, nothing on disk unless saved.
- Tools: project new/open/save/get/list/close; widget list_kinds/add/update (props and geometry)/delete/duplicate; align, distribute, match size; generate_code (single/separate/ui-only); undo/redo; describe_format (widget catalog + JSON schema) and validate_project.
- Ingest of existing egui code is agent-driven: the calling agent reads the code and builds the project through the tools, guided by describe_format and validate_project. No Rust parser.

## Assumptions & Trade-offs

- Not doing: driving the running GUI, HTTP/SSE transport, a syn-based parser (possible later follow-up), workspace split.
- Assumes adding tokio via rmcp is acceptable for the second binary only.
- Open/save accept caller-supplied paths; no sandboxing beyond that.

## Open Questions

- Exact rmcp version/API to use; to be verified against the crate during implementation.

## Notes

Size: Standard. User chose /gps auto, so the run continues through plan, ship and finish.
