# Ticket 02: extract-project-ops

**Status:** ✅ Done

## Local Test Result

`cargo test && cargo clippy --all-targets` -> lib: 59 passed, 0 failed (32 existing + 27 new: 8 in project.rs, 19 in ops.rs); main and doc-tests: 0 tests. Clippy: no warnings, exit 0. Also clean: `cargo fmt --check`, `cargo doc --no-deps` (`rustdoc::broken_intra_doc_links` is denied; `missing_docs` is warned and produced nothing), `cargo build --release`. Output kept in `.scratch/tests/2026-12-03__mcp-wrapper/evidence/02-cargo-test.txt` and `02-cargo-clippy.txt`. The 4 codegen snapshot tests from ticket 01 still pass. The GUI was not launched; its behavior is covered by code review (see below) and the existing tests.

## Review Notes

- AC1: new `src/ops.rs` has free functions on `&mut Project` plus explicit `&[WidgetId]` lists: `delete_widgets`, `duplicate_widgets`, `insert_copy` (paste), `spawn_widget`, `align_widgets` (enum `Align`: Left, Right, CenterHorizontal, Top, Bottom, CenterVertical), `distribute_widgets` (enum `Axis`), `match_widget_size` (enum `MatchSize`: Width, Height). Bodies keep the old arithmetic and fold order. Unknown and repeated ids are skipped, and the min-count preconditions (2 for align and match, 3 for distribute) are checked on resolved widgets and return `false`. This also removes a possible `len() - 1` underflow panic in the old distribute code when selected ids no longer resolved.
- AC2: `ops::Editor` owns a `Project`, `next_id` and the existing `History`. Methods: `add_widget`, `delete`, `duplicate`, `align`, `distribute`, `match_size`, `edit` (generic closure, pushes undo only on change), `undo`, `redo`, `can_undo`, `can_redo`, `from_project`/`from_json`/`open`, `save`/`to_json`. Same snapshot type and stack rules as the GUI (push before change, new action clears redo, dedupe, depth 50); selection is not tracked so snapshots carry an empty selection. Difference from the GUI: `Editor` only records undo when the operation applied (the GUI keeps its own earlier push-then-mutate behavior).
- AC3: `RadBuilderApp` keeps selection, `History` and `push_undo` (interactive pending snapshots stay as they were), and delegates delete, duplicate, paste, spawn, the 6 aligns, 2 distributes, 2 matches, save, load, JSON export/import and id normalization to `ops` and `Project`. Guards (selected empty, len < 2 or < 3) and the push_undo-before-mutation order are unchanged, so undo snapshots are identical. Load/save status messages ("Save failed", "Serialization failed", "Load failed", "Parse failed") are kept by matching on `ProjectError::{Io, Json}`.
- AC4: now public and documented: `project` (`Project` with pub fields, `ProjectError`, `IdNormalization`; `to_json`, `from_json`, `load`, `save`, `next_free_id`, `normalize_widget_ids`, `widget`, `widget_mut`), `ops`, `codegen` (`generate`, `CodegenOptions`, made public so the MCP binary can call codegen), and `widget` types `Widget`, `WidgetId` (added `get`), `WidgetKind`, `WidgetProps`, `DockArea` (were `pub(crate)`; docs added to every variant and field). `missing_docs` stays on and clean; docs build.
- AC5: tests cover every operation (delete, duplicate, paste copy, spawn, 6 aligns, 2 distributes, 2 matches, precondition failures) plus Editor undo/redo/redo-clearing/depth and JSON/file round trips, id normalization, widget lookup.
- Beyond the ticket's file list: `src/widget/mod.rs` (types made public with docs, needed for AC4) and `src/codegen.rs` (visibility only). In `src/app.rs` I also fixed warnings that were already there so clippy reports none: 10 `Stroke::new(<float>, ..)` literals now `_f32` (rustc future-compat lint about f32 fallback) and the `#[cfg(test)] mod tests` moved to the end of the file (clippy `items_after_test_module`). `src/history.rs` is unchanged (still crate-private; `Editor` exposes its behavior).
- Not done on purpose: nudge and z-order in `update()` still live in the GUI (not in the ticket's list).
- No review rounds yet.

## Blockers / Challenges

- The working tree is CRLF while HEAD is LF (autocrlf); edited files were written back in their existing line-ending style.
- One of my new tests had a wrong expected value (duplicate id renumbering); fixed the test, not the code.
- `cargo doc` flagged module-level intra-doc links because lib.rs adds outer docs to the modules; links were changed to full `crate::...` paths.

## Commits

- 34b8a94 refactor: extract project and widget ops into GUI-free public API (ticket 02)

## Time Spent

6m (ticket-start.js to ticket-complete.js)
