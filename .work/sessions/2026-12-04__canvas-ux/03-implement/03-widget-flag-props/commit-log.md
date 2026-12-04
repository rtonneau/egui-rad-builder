# Ticket 03: widget-flag-props

**Status:** ✅ Done

## Local Test Result

`cargo test` (after `cargo fmt`): all suites pass (255 lib tests, plus 5, 1, 18, 4 integration tests; 0 failed). Output: `.scratch/tests/2026-12-04__canvas-ux/evidence/03-cargo-test.txt`. Codegen snapshots unchanged.

## Review Notes

Added 5 bool props to `WidgetProps` (serde via struct; v1 migration and v2 sparse loading fill from `default_props`, compact JSON omits false). Inspector "Layout" block (`layout_flags_ui` in `src/app.rs`); one-undo-step test per checkbox. MCP schema and describe_format updated; update_widget test covers the flags. README props table row added. Round-trip test in `tests/format_v2.rs`; prop count 32 -> 37. No review rounds yet.

Parent acceptance (base 4f455694528b802e3c3f3a3a15e58da0ac44d314): no independent reviewer. The change is additive data with serde defaults, the v2 format is unchanged (ADR 0004), and the parent inspected the diff. `cargo fmt --check` is clean. The MCP descriptions say "no effect yet"; tickets 05 and 07 must update them when the behaviour lands. `recursion_limit` was raised for the `json!` schema literal, which is acceptable. Accepted.

## Blockers / Challenges

The WidgetProps schema `json!` literal hit the macro recursion limit; added `#![recursion_limit = "256"]` to `src/lib.rs` (outside the ticket file list, needed to compile).

## Commits

- b806475 feat: fill, lock and keep-aspect widget props (ticket 03)

## Time Spent

3m (ticket-start.js to ticket-complete.js)
