# Session: canvas-select-and-ids

**Date:** 2026-12-05T22:38:13.194Z
**Status:** Grill phase complete

## Problem Statement

1. In Edit mode a click on a widget's body activates the widget (presses a Button, opens a CollapsingHeader, focuses a TextEdit) instead of selecting it; only the thin strips around a widget select it.
2. Widgets have no user-facing identity besides kind + numeric id ("Button 7"), and generated state fields are id-based (`state.text_7`). Users want each widget to have a Name that is unique but that they can choose.

## Context & Constraints

- **Current behavior:** `canvas.rs` draws each widget's real egui body (interactive in Edit mode) and registers selection/drag strips around it in `chrome()`; Shift+click on a strip toggles selection; a click on empty Canvas clears the selection and a drag starts a Box selection (`box_sense` / `box_select`), also from a container's background. Codegen names one state field per widget in `codegen.rs::state_field` as `<prefix>_<id>` (Window: `window_<id>_open`). The parent picker and inspector show `"<Kind> <id>"`.
- **Pain point:** selecting a widget requires hitting a thin strip; generated code has opaque field names nobody can choose.
- **Dependencies:** keep Preview mode (F5), Shift+click toggle, Box selection on empty Canvas, strips, resize handles, undo/redo batching, format_version 2 (ADR 0004), absolute child positions (ADR 0001), flow order (ADR 0003). Root widgets in existing projects must generate exactly the same code as today.
- **Tech stack:** Rust, egui/eframe 0.33, serde JSON, the MCP server in `src/mcp`, codegen snapshot tests in `src/codegen_snapshots`, stdio tests in `tests/mcp_stdio.rs`.

## Success Metrics

- In Edit mode a plain click on a widget's body selects it (Shift+click toggles it in the selection), a drag on the body moves it (for a widget in a Flow, drops it as the strips do), and the widget is not activated; Ctrl+click (Cmd on macOS, egui `modifiers.command`) passes the click to the widget.
- A click (no drag) on a container's empty background selects the container; a drag there still box-selects its children. Empty Canvas click/drag and Preview mode behave as before.
- Every widget has a unique snake_case Name (ASCII lowercase, digits, `_`, not starting with a digit, not a Rust keyword) used as its generated state field name (Window: `<name>_open`); typed duplicates or invalid names are refused with a message; pasted/duplicated/imported copies of Typed names get a free suffix (`_2`, `_3`…).
- Auto names: today's field base (`text_7`, `checked_5`, `sel_3`, `window_2`; `<kind_snake>_<id>` for stateless kinds) prefixed by the parent chain with short container codes (`w`, `g`, `ch`, `sb` + id), Layout kinds skipped, stopping at the nearest ancestor with a Typed name; recomputed on every move; never stored. Existing codegen snapshots of root widgets are unchanged.
- The inspector has an editable Name field marking Auto names (clearing reverts to auto); the parent picker shows Names. MCP: `add_widgets`, `update_widget`, `import_project` accept `name`; `get_project` returns it; `validate_project` reports invalid/duplicate names; every tool taking a widget id also accepts a Name. Tests cover all of this; `cargo test`, `cargo clippy` and `cargo fmt --check` pass.

## Architecture & Approach

- **Selection:** in Edit mode, after a widget body is drawn, register a click-and-drag sense over the body rect (so it wins the hit test over the body) unless `command` is held, routing click/drag to the same selection and move logic the strips use (shared helper in `chrome()`); children are registered after their containers so they win. For containers, the body sense only reacts to clicks on the background; drags on the background keep feeding Box selection.
- **Names:** add `name: Option<String>` (Typed name, `#[serde(default, skip_serializing_if = "Option::is_none")]`) to `Widget`. A pure function in the project/widget model resolves every widget's Name (Typed, or Auto from the parent chain with collision suffixes) for the whole project; codegen, inspector, parent picker, ops and MCP all use it. Validation helpers (snake_case, keyword list, uniqueness) live next to it; ops for rename, paste/duplicate/import suffixing.
- **MCP:** a widget reference type that accepts a numeric id or a Name string, resolved through the same function; `name` in add/update/import schemas; `validate_project` gains name problems.
- **Format:** `name` is optional, so format_version stays 2; Auto names are never written.

## Assumptions & Trade-offs

- Nested widgets in existing projects get prefixed field names once (accepted, ADR 0005); Auto names of nested widgets change when moved or when an ancestor is renamed.
- A Typed name never changes on its own; if an Auto name collides with a Typed name, the Auto name takes the suffix.
- Not doing: addressing widgets by name in the GUI search, renaming identifiers inside `on_click` user code, Names for Columns/TabBar children (they hold none).
- Ctrl+click pass-through is the only way to interact with widgets in Edit mode; Preview mode remains the full interactive mode.

## Open Questions

- Exact short codes beyond `w`/`g`/`ch`/`sb` are not needed: only those four visible container kinds exist besides Layout kinds (skipped).

## Notes

- Glossary terms added: Name, Typed name, Auto name. ADR 0005 records the Typed/Auto name design.
- User chose: click selects with Ctrl+click pass-through; container background click selects, drag box-selects; snake_case rule; MCP addressing by Name; reject typed collisions, suffix copies.
