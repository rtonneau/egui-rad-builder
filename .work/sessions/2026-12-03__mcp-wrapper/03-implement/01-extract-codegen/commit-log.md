# Ticket 01: extract-codegen

**Status:** ✅ Done

## Local Test Result

`cargo test` -> lib: 32 passed, 0 failed (28 existing + 4 new codegen snapshot tests); main: 0 tests; doc-tests: 0. `cargo fmt --check` clean.

Byte-identity: before moving, a temporary test dumped output of all 3 formats x comments on/off for a fixture holding one widget of every kind (6 files) to `.scratch/tests/2026-12-03__mcp-wrapper/baseline/`. After the move the same dump went to `.../after/`; `diff -r baseline after` reported no differences. The temporary test was removed; the baseline files became the golden snapshots in `src/codegen_snapshots/`.

## Review Notes

- AC1: `src/codegen.rs` holds `generate(&Project, &CodegenOptions)` (single file, separate files, UI only); it takes no egui context. Module is crate-private (`mod codegen;` in lib.rs). Function bodies were moved verbatim into a private `Generator { project, codegen_comments }` so no emitted text changed. `CodeGenFormat` stays in app.rs and is imported by codegen.
- AC2: `RadBuilderApp::generate_code` now just calls `codegen::generate`; outputs byte-identical (diff above).
- AC3: existing tests pass; new tests `single_file_matches_snapshot`, `single_file_without_comments_matches_snapshot`, `separate_files_matches_snapshot`, `ui_only_matches_snapshot` pin output via `include_str!` golden files (extra files under `src/codegen_snapshots/`, beyond the ticket's list, needed to hold goldens).
- No review rounds yet.

## Blockers / Challenges

None

## Commits

- 6d1e3c2 refactor: extract codegen into GUI-free module (ticket 01)

## Time Spent

2m (ticket-start.js to ticket-complete.js)
