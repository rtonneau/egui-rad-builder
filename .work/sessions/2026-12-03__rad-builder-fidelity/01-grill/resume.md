# Session: rad-builder-fidelity

**Date:** 2026-12-03T15:28:30.105Z
**Status:** Grill phase complete

## Problem Statement

Using the egui-rad-builder MCP server (v0.2.2) to turn a real egui app (grognon, ~9k lines across a main window and 8 views) into 9 projects showed that `generate_code` emits code that does not compile (TabBar and Window use undeclared state fields), silently drops saved details (`tooltip`, `enabled`), misuses props (TextEdit `text` doubles as `hint_text`; a DragValue unit can only be a label beside the field), and that the project format cannot hold what real egui UIs use constantly: nesting (collapsing headers and windows were faked as frames behind loose widgets), flow layouts (`ui.horizontal`, `egui::Grid`), a disabled-state tooltip, text styling, and Slider/DragValue options (logarithmic, decimals, suffix, step). The MCP tools were also too slow for large projects (175 widgets one call at a time; every widget repeats all 17 props), and an agent cannot see the layout it builds.

## Context & Constraints

- **Current behavior:** `src/codegen.rs` builds code by string concatenation, one big `format!` per kind, each wrapped in an absolute `scope_builder` rect; the state struct is listed by hand per kind and misses `tab_N` and `window_N_open`; `ui_only` has no `Default` impl and relies on imports it does not emit. `WidgetProps` is one flat struct of 17 props; serde requires every field. Widgets have no parent; containers (Group, CollapsingHeader, Window, ScrollBox) emit placeholder contents. The GUI sorts `project.widgets` by `z` in place every frame. The MCP server (`src/mcp/mod.rs`) has new/open/save/get/list/close, list_kinds, add/update/delete/duplicate widget(s), align/distribute/match size, generate_code, undo/redo, describe_format, validate_project.
- **Pain point:** generated code does not compile for TabBar/Window; fidelity is lost on every real UI; building large projects through MCP is impractical, so all 4 grognon extractions wrote JSON from a script; agents work blind.
- **Dependencies:** projects saved by v0.2.2, including the 9 grognon files (`C:\DEV\RUST\grognon\design\rad\*.json`), must still open. Existing GUI behaviour and tests keep working (codegen snapshots are updated deliberately). CI (`.github/workflows/ci.yml`: check, fmt, clippy -D warnings, test, build) stays green.
- **Tech stack:** Rust edition 2024, egui/eframe/egui_extras 0.33 (egui 0.33.3 has `DragValue::suffix/prefix/speed/fixed_decimals`, `Slider::logarithmic/step_by/fixed_decimals/suffix`, `Response::on_disabled_hover_text`, `Ui::add_enabled/add_enabled_ui`, `ComboBox::from_id_salt`), serde/serde_json, rmcp 3.12.1 (supports `Content::image` and `CallToolResult`), a PNG encoder (`png` crate) for render_png.

## Success Metrics

- The 9 grognon projects, copied unchanged to `tests/fixtures/grognon/`, open, survive a save/load round trip, and generate code that passes `cargo check` in single_file, separate_files and ui_only.
- A compile test in the default `cargo test` generates code for every widget kind (old and new) and a nested/flow fixture in all three formats, writes it into a temporary crate, and runs `cargo check` in its own target dir; it passes locally and in CI.
- Generated code declares `tab_N` and `window_N_open`, emits `.on_hover_text`, `.on_disabled_hover_text` and `add_enabled`/`add_enabled_ui`, keeps a TextEdit value separate from its `.hint_text`, and emits DragValue/Slider `.prefix/.suffix`, decimals, step, speed and logarithmic.
- A v0.2.2 project loads as format version 1 and is migrated so the new props reproduce v0.2.2 output (no TextEdit hint, no Spinner label, Password hint "password"); a project with a newer format version is refused with a clear error.
- Containers nest children in the generated code; flow containers generate plain `ui.horizontal`/`ui.vertical`/`ui.horizontal_wrapped`/right-to-left `ui.with_layout`/`egui::Grid` with `end_row()`; absolute children are placed relative to their container's content origin.
- In the GUI, dragging a widget onto a container nests it (insertion line in flow containers), dragging it out un-nests it, and moving/deleting/duplicating a container carries its subtree; a saved and reopened project is identical.
- Through MCP, `add_widgets` builds a nested tree in one call and one undo step; `import_project` creates a project from JSON text; `get_project compact:true` omits default props; `validate_project` warns about uncontained overlaps and widgets outside the canvas or their parent; `render_png` returns a PNG image of the canvas.

## Architecture & Approach

**Format v2 (project.rs, widget/mod.rs).** Top-level `format_version` (missing = 1 = v0.2.2; this release writes 2; newer = error). One loader used by the GUI and every MCP entry point: parse to a JSON value, migrate v1 to v2 (TextEdit/TextArea hint empty, Password hint "password", Spinner text cleared), fill every missing widget field (id, pos, size, z, area, props) and every missing prop from the kind defaults, then build the typed `Project`. The GUI and `save_project` write every prop; `get_project` takes `compact: true` to drop props equal to the kind defaults (ADR 0004). `Widget` gains `parent: Option<WidgetId>`; children keep absolute canvas coordinates (ADR 0001). New invisible Layout kinds: Horizontal, Vertical, HorizontalWrapped, RightToLeft, Grid (`columns`, `striped`); Group, CollapsingHeader, Window and ScrollBox get a `flow` prop (in-order vs x/y placement; new containers default to flow) (ADR 0002). Flow order is the order in the widgets list; a Grid ends a row every `columns` children (ADR 0003). New props: `hint`, `prefix`, `suffix`, `decimals`, `step`, `speed`, `logarithmic`, `disabled_tooltip`, `text_color` (RGBA or null), `weak`, `strong`, `italics`, `text_size`, `flow`, `striped`. Spinner `text` is an optional label beside the spinner; DragValue `text` stays the label on the left; an absolutely placed Separator is vertical when taller than wide. Project tree helpers: children in list order, descendants, container check, parent validation (unknown id, non-container parent, cycle, area mismatch: a child inherits its parent's area).

**Codegen (codegen.rs).** Rebuilt as a recursive emitter: per widget, a placement (absolute `scope_builder` at the rect relative to its container's content origin, or nothing in a flow), a body (kind-specific code, a widget value where egui allows it), and decorations (`RichText` styling; `add_enabled` or `add_enabled_ui` when disabled; `.on_hover_text`; `.on_disabled_hover_text`). Containers recurse into their children; with no children they keep today's placeholder content. The state struct and its `Default` come from one per-kind table, which declares `tab_N: usize` and `window_N_open: bool`. In a flow, a child's size is emitted only when it differs from the kind default and the kind has a size setting (desired width, ComboBox width, min size). `ui_only` becomes self-contained: state struct, `Default` impl and UI function, with fully qualified paths, compiling wherever `egui` is in scope. `from_id_source` becomes `from_id_salt`. Snapshots are regenerated.

**Compile test (tests/).** One temporary crate under `target/` with one module per case (every kind fixture, nested/flow fixture, 9 grognon fixtures; times single_file, separate_files split into Cargo.toml and main.rs, ui_only wrapped with `use eframe::egui;`), the main crate's Cargo.lock copied in, and `cargo check` in a dedicated target dir so it does not block on the outer build lock. Runs in the default `cargo test`.

**ops.rs.** Subtree-aware delete, duplicate and move (moving a container moves its descendants); set parent with index (cycle check, area inheritance); reorder among siblings; align/distribute/match size move descendants with their widget and reject children of flow containers.

**GUI (app.rs).** `draw_widget` becomes recursive and renders containers with their children, using real egui layouts for flow. The widget list is no longer sorted in place; absolute siblings are drawn in z order. Full drag & drop: while dragging (existing widget or palette item) the deepest container under the pointer is highlighted, with an insertion line in a flow container; dropping nests (auto-nest), dropping outside every container un-nests. Inspector: parent picker, move up/down among siblings, and the new props. Palette: the Layout kinds. Edits are single undo steps.

**MCP (mcp/mod.rs).** New `add_widgets` (items `{kind, x?, y?, width?, height?, area?, props?, children?}`, optional `parent` and `index`, all-or-nothing, one undo step, returns ids in tree shape); `import_project` (name + JSON text); `update_widget` gains `parent` (id or null) and `index`; `get_project` gains `compact`; `validate_project` adds problems for parent errors and warnings for overlaps with no container (phrased "lies inside container X but is not its child" when applicable), widgets outside the canvas, and absolute children outside their parent; `render_png` (project, optional `path`, `scale`, `show_ids`, `widget` crop) returns MCP image content. list_kinds, describe_format (schema: only `kind` required) and the server instructions cover the new kinds and props.

**render_png.** Runs egui headless on the same canvas drawing code as the GUI (preview mode: no selection chrome; enabled dock panels included), tessellates, rasterizes the meshes on the CPU (textured triangles, clip rects, alpha blending, egui's font atlas), and encodes a PNG; optional id overlay (outline and id per widget) and crop to one widget. Built with the `mcp` feature.

**Docs.** README (MCP tools, format v2, nesting and flow), CHANGELOG fragment, Claude.md roadmap notes.

## Assumptions & Trade-offs

- Not doing: a Plot kind; Columns or TabBar as containers (children per column or tab); re-extracting the grognon projects with the new features (a task in the grognon repo; the fixtures are copied as they are today); a parser for existing egui code.
- Compatibility is one-way plus graceful: the new build opens every v0.2.2 file; v0.2.2 opens files saved by the new build as long as they use no new kinds (serde ignores the new fields; nested children still draw in place because coordinates stay absolute); files with new kinds are refused by v0.2.2 with an "unknown variant" error, never silently changed. Rolling back the release loses nothing on disk.
- Old TextEdits keep `text` as their value: grognon fields whose text was really a hint ("Filter text", "<target name>") show as prefilled values until re-extracted.
- Flow children's x/y are ignored by codegen and by the GUI layout; switching a container from flow to absolute keeps their stored x/y.
- The compile test downloads and builds eframe, egui_extras and chrono once in its own target dir (about 1-3 minutes the first time, about 10-20 s later); CI caches it with the rest of `target/`.
- The grognon fixtures are published in a public fork; the user approved copying all 9.
- render_png shows the builder canvas, not a run of the generated program; both use the same egui widgets, so they differ only where the generated app's window size differs from the canvas.

## Open Questions

- Exact layout of the GUI drag & drop code (the current edge-strip drag handles and per-frame drag deltas) is to be worked out during implementation; behaviour is fixed above.
- CPU rasterizer fidelity (text anti-aliasing, rounded corners) only needs to be good enough for an agent to judge a layout; pixel parity with a GPU renderer is not a goal.

## Notes

Size: High-risk (project-format change with migration, public MCP tool API). User chose `/gps auto`; ticket approval is still required before writing the plan. Grill decisions recorded in ADRs 0001-0004 and `.work/GLOSSARY.md` (Container, Layout kind, Flow, Absolute placement, Format version, Kind defaults). Real-world test data: `C:\DEV\RUST\grognon\design\rad\*.json` (stage.json 175 widgets, beam-panel.json 153; 13 separators all taller than wide; 36 disabled widgets and 39 tooltips in stage.json; DragValue units stored in `text`; Slider text encoding "logarithmic, 1 decimal").
