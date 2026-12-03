# Ticket 04: mcp-layout-codegen-ingest

**Status:** ✅ Done

## Local Test Result

`cargo test` -> exit 0, `test result: ok. 81 passed; 0 failed` (lib; the bins and doc-tests have 0 tests). Output: `.scratch/tests/2026-12-03__mcp-wrapper/evidence/04-cargo-test.txt`.

Also run: `cargo clippy --all-targets` (no warnings, `evidence/04-cargo-clippy.txt`), `cargo fmt --check` (clean), `cargo build --no-default-features` (GUI alone still builds).

New unit tests in `src/mcp/mod.rs`: `align_moves_widgets_and_is_one_undo_step`, `layout_tools_reject_bad_input_without_changing_anything`, `distribute_spaces_widgets_evenly`, `match_size_copies_from_the_first_id`, `generate_code_supports_the_three_formats`, `undo_and_redo_work_per_project`, `describe_format_matches_what_serde_produces`, `validate_accepts_a_good_project`, `validate_reports_parse_and_format_errors`, `validate_reports_structural_problems`, `check_project_catches_non_finite_numbers`, `validate_warns_about_ignored_fields_and_odd_ranges`; `lists_expected_tools` now expects 19 tools. One new test in `src/widget/mod.rs` (`test_widget_kind_descriptions_and_dock_areas`).

Stdio smoke against the built `egui-rad-builder-mcp.exe` (`stdio_smoke_04.py`, output `evidence/04-stdio_smoke.txt`): tools/list shows 19 tools; align, distribute, match size, undo, redo, generate_code (ui_only), validate_project and describe_format return the expected results and errors come back as tool errors.

## Review Notes

- Align/distribute/match size: tools `align_widgets` (how: left/right/top/bottom/center_horizontal/center_vertical), `distribute_widgets` (axis), `match_widget_size` (dimension), each on an id list through `ops` via `Editor` (one undo step). All ids are validated first (all-or-nothing), and the minimum number of different ids (2, 3, 2) is enforced with a clear error. Results return the affected widgets.
- generate_code: `single_file` (default), `separate_files`, `ui_only`, optional `comments` (default true, as in the GUI); returns plain source text; test compares against `codegen::generate` for each format.
- undo/redo: per project via `Editor`; an empty stack is a tool error ("nothing to undo/redo"); success returns the project summary with can_undo/can_redo.
- describe_format: kinds (with new `WidgetKind::description()`), categories, dock areas (new `DockArea::all/name/description` in `src/widget/mod.rs`), a hand-written JSON Schema (draft 2020-12, no new dependency) and an example project generated from an Editor. The test checks the schema property and required sets against the keys serde writes, and the kind enum against `WidgetKind::all()`.
- validate_project: takes JSON text; reports `problems` (invalid JSON, format mismatch with per-widget index, duplicate ids, non-positive or non-finite size/pos/canvas, property range checks via the existing `check_props`) and `warnings` (unknown fields that serde would silently drop, min > max, value outside min..max), plus `valid`, `widgets` count and a `hint`.
- Decision: the tool names are `align_widgets`, `distribute_widgets`, `match_widget_size`, `generate_code`, `undo`, `redo`, `describe_format`, `validate_project`. `list_kinds` also gained a `description` field.
- Review rounds: 0 (self-review only). Changed after the first test run: one test expectation (match size copies from the first id of the list, I had assumed a different first id).

## Blockers / Challenges

None. Remaining gap: validate_project reports only the first property-range problem per widget (it reuses `check_props`, which stops at the first failure).

## Commits

- af3b509 feat: MCP layout, codegen, undo/redo, describe_format and validate tools (ticket 04)

## Time Spent

6m (ticket-start.js to ticket-complete.js)
