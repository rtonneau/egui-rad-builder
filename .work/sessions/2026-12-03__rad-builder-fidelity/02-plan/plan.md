# Implementation Plan

**Session:** rad-builder-fidelity
**Date:** 2026-12-03T15:41:18.248Z
**Estimated effort:** 3-4 days

## Strategy

Foundation first, then fidelity, then editing, then agent tooling. Ticket 01 makes the format versioned and lenient (one loader, migration, kind-default filling) and lands the grognon fixtures, so every later ticket is tested against real projects. Ticket 02 rebuilds codegen around placement/body/decorations, fixes every section 1 bug and adds the compile test that guards all later codegen work. Tickets 03-05 add the small props, nesting and flow layouts on that emitter (each extending the compile test). Tickets 06-07 bring the GUI up to the new model (rendering, then drag and drop). Tickets 08-10 extend the MCP server (batch and import, validation warnings, render_png, which reuses the canvas drawing from 06). Ticket 11 closes with the stdio integration test and docs.

## Tickets Overview

- **Ticket 1:** Format v2: format_version, one lenient loader with v1 migration and kind-default filling, new props and `parent` in the model, grognon fixtures.
- **Ticket 2:** Codegen restructure plus all section 1 fixes (state fields, tooltip, enabled, hint, DragValue suffix, self-contained ui_only) and the cargo-check compile test.
- **Ticket 3:** Small props bundle in codegen, GUI canvas and inspector (disabled tooltip, RichText, Slider/DragValue options, vertical Separator, Spinner label).
- **Ticket 4:** Nesting: tree helpers and checks, subtree ops, nested codegen for absolute children, GUI stops sorting in place.
- **Ticket 5:** Flow layout kinds (Horizontal, Vertical, HorizontalWrapped, RightToLeft, Grid) and the `flow` flag, with flow codegen.
- **Ticket 6:** GUI renders nesting and flow from a reusable canvas module; inspector and palette support.
- **Ticket 7:** GUI drag and drop with auto-nest, insertion line, un-nest and subtree moves.
- **Ticket 8:** MCP add_widgets (tree), import_project, update_widget parent/index, get_project compact, catalog and schema.
- **Ticket 9:** MCP validate_project parent problems and overlap/outside warnings.
- **Ticket 10:** render_png: headless egui with a CPU rasterizer, MCP tool with path, scale, show_ids and crop.
- **Ticket 11:** stdio integration test for the new tools; README and Claude.md.

## Sequencing Rationale

The loader (01) must exist before any new prop or kind can be saved or tested; the emitter restructure and compile test (02) must precede every codegen feature so each one is compile-checked. Nesting (04) precedes flow (05) because flow kinds are containers. The canvas module (06) precedes drag and drop (07) and render_png (10), which both build on it. MCP tools (08, 09) need the nesting ops and kinds from 04-05. Docs and the stdio test (11) describe the finished surface.

## Risks & Mitigation

- **Risk:** The codegen restructure changes output for every kind → **Mitigation:** the compile test on every kind and the 9 grognon files in all formats, plus reviewed snapshot diffs.
- **Risk:** A nested `cargo check` inside `cargo test` blocks on the build lock or is slow → **Mitigation:** its own `CARGO_TARGET_DIR`, a copied Cargo.lock, one crate with all cases as modules, CI cache.
- **Risk:** v1 migration or default filling alters old projects → **Mitigation:** the loader never writes; round-trip and migration tests on all 9 grognon files; full props still written on save.
- **Risk:** GUI drag and drop is intricate and hard to unit-test → **Mitigation:** rendering (06) split from dragging (07); drop-target resolution is a pure, tested function; manual GUI checks recorded in the commit logs.
- **Risk:** CPU rasterizer bugs produce misleading screenshots → **Mitigation:** pixel-level tests, a sample PNG of stage.json inspected by eye, fidelity limited to what an agent needs.

## Assumptions

- egui/eframe/egui_extras stay at 0.33; the compile test resolves the same versions through the copied Cargo.lock and can download crates on its first run.
- CI keeps installing libxkbcommon/libwayland; `cargo check` of the generated crate needs no extra system packages.
- The grognon fixtures are copied unchanged (user-approved for this public fork); re-extracting grognon with the new features is out of scope.
