# Implementation Plan

**Session:** mcp-wrapper
**Date:** 2026-12-03T13:11:33.102Z
**Estimated effort:** 2-3 days

## Strategy

Refactor first, then build on it. Extract codegen and project operations from the GUI-bound `RadBuilderApp` into GUI-free modules (GUI delegates, behavior unchanged), then add the MCP binary in two steps (lifecycle and widget tools, then layout, codegen, history and ingest-support tools), then an end-to-end test and docs.

## Tickets Overview

- **Ticket 1:** Extract codegen into a GUI-free module.
- **Ticket 2:** Extract project and widget operations (layout, duplicate, delete, history) into a GUI-free public API.
- **Ticket 3:** MCP binary with rmcp over stdio: named projects, project lifecycle and widget CRUD tools.
- **Ticket 4:** MCP layout, generate_code, undo/redo, describe_format and validate_project tools.
- **Ticket 5:** Stdio integration test with codegen parity check, README and changelog.

## Sequencing Rationale

Tickets 1 and 2 are pure refactors that keep the GUI green and give the server something to call. Ticket 3 sets up the server skeleton and state model; ticket 4 adds the rest of the tools on it; ticket 5 verifies everything end to end.

## Risks & Mitigation

- **Risk:** The refactor of a 3300-line app.rs changes GUI behavior or generated code. → **Mitigation:** Snapshot generated code from fixture projects before the refactor and assert byte-identical output after; run the existing tests each ticket.
- **Risk:** The rmcp API differs from what is remembered. → **Mitigation:** Read the crate source and docs for the pinned version before writing the server.
- **Risk:** Adding tokio affects the GUI binary's build. → **Mitigation:** Keep rmcp and tokio usable only by the MCP binary (optional feature or bin-only dependency use) and check `cargo build` of both.

## Assumptions

- Adding rmcp/tokio is acceptable.
- Project JSON stays compatible with files saved by the GUI.
- Caller-supplied file paths for open/save are trusted.
