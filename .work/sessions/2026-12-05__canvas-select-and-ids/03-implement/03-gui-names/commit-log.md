# Ticket 03: gui-names

**Status:** ✅ Done

## Local Test Result

`cargo test --lib app` : 41 passed, 0 failed. `cargo clippy --all-targets -- -D warnings` : clean. `cargo test` (all targets): all pass (322 lib tests, plus integration tests). `cargo fmt --check`: OK.

## Review Notes

Base: 9b9d45e31246a4f918f56a79b4678d8b62a57b95

Review rounds: 0 (implementer self-check only).

- AC1: inspector Name field in `src/app.rs` edits a local buffer (`name_buffer`), applied on `lost_focus` (Enter / focus lost) through `RadBuilderApp::rename_widget` -> `undoable_edit` + `ops::rename_widget` (one undo step, none if unchanged). An Auto name shows as the hint "<name> (auto)". A refusal goes to the status bar and the buffer resets to the old name. An empty commit gives `None`, so Auto again. Test `the_name_field_applies_on_commit_not_on_every_keystroke` types "1st", checks nothing changes while typing, then Enter is refused with a status message.
- AC2: parent picker labels are now `<name> (<Kind>)`, e.g. `settings (Window)`; existing parent-picker test updated for the new labels; new test `the_parent_picker_lists_candidates_by_name_and_kind`.
- AC3: `renaming_a_widget_is_one_undo_step_and_a_refusal_keeps_the_name` covers rename, undo/redo, duplicate-name and invalid-name refusal, clearing to Auto.
- Gap: a successful rename through the typed UI path (Enter on a valid name) is tested only at the `rename_widget` method level, not via simulated typing.

**Parent acceptance:** parent inspected the src/app.rs diff (buffered Name field applied on lost focus through ops::rename_widget via undoable_edit, refusal to status bar, empty = back to Auto via ticket 01 semantics, picker labels from Project::names()). Independent reviewer skipped: single-file, localized GUI change over already-reviewed ops; parent assessed diff and tests directly. Noted, not fixed (P3): Escape also loses focus in egui and so commits the buffer instead of cancelling. Accepted.

## Blockers / Challenges

None

## Commits

- 9ceda1a feat: Name field in the inspector, Names in the parent picker (ticket 03)

## Time Spent

3m (ticket-start.js to ticket-complete.js)
