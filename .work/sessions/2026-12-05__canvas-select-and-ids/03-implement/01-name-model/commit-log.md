# Ticket 01: name-model

**Status:** ✅ Done

## Local Test Result

Verification Step, run from the repository root:

```bash
cargo test --lib && cargo clippy --all-targets -- -D warnings
```

- `cargo test --lib`: `test result: ok. 317 passed; 0 failed; 0 ignored` (exit 0). The 21 new name tests all pass:
  `widget::tests::{valid_names_are_snake_case_identifiers, strict_and_reserved_keywords_are_refused, next_free_name_keeps_a_free_name_and_counts_up_otherwise, field_bases_follow_the_generated_state_fields, only_visible_containers_have_a_name_code}`,
  `project::tests::{root_auto_names_are_the_field_base_and_id, nested_auto_names_carry_the_parent_chain, layout_kinds_are_skipped_in_the_chain, only_valid_parent_links_make_the_chain, an_auto_name_that_is_taken_gets_the_next_free_suffix, an_auto_name_under_a_typed_ancestor_can_collide_too, typed_names_are_kept_as_they_are, the_resolver_is_deterministic, files_without_names_round_trip_without_a_name_key, typed_names_round_trip_and_old_files_load_without_names}`,
  `ops::tests::{rename_sets_and_clears_a_typed_name, rename_refuses_invalid_and_used_names, copies_of_typed_names_get_the_next_free_suffix_and_auto_copies_stay_auto, a_pasted_typed_name_that_is_free_is_kept, a_copy_avoids_an_auto_name_too, editor_rename_is_one_undo_step}`.
- `cargo clippy --all-targets -- -D warnings`: `Finished`, no warnings (exit 0).
- Extra checks: `cargo fmt --check` clean; full `cargo test` (lib + `codegen_compiles`, `codegen_layout`, `mcp_stdio`, ...) all `ok` (317 + 6 + 1 + 18 + 5 passed, exit 0); `cargo doc --no-deps --lib` reports no warning in the touched files (the warnings it prints are pre-existing, in other modules).
- Output kept in `.scratch/tests/2026-12-05__canvas-select-and-ids/evidence/` (`01-cargo-test-lib.txt`, `01-cargo-clippy.txt`, `01-cargo-test-all.txt`).

## Review Notes

Base: 06327af2f0830a981d4be5c7d437648d204ec5a6

Checked against the Acceptance Criteria:

- **`Widget::name`**: `name: Option<String>` with `#[serde(default, skip_serializing_if = "Option::is_none")]` (`src/widget/mod.rs`). `FORMAT_VERSION` stays 2. Tests: a project without names serializes no `name` key (pretty and compact JSON) and round-trips equal; a Typed name round-trips (pretty and compact); a version 1 file and a version 2 file with `"name": null` load with no Typed name.
- **`is_valid_name`**: plus `name_problem(&str) -> Option<String>` (the reason, for messages and the later `validate_project`). Rules: not empty, only `[a-z0-9_]`, not starting with a digit, not a strict or reserved keyword (2024 edition list, `gen` included). Also refuses `_` alone, which is not a Rust identifier (a small addition to the AC's rules; flag it if unwanted). Weak keywords (`union`, ...) are allowed since they are valid field names.
- **Resolver**: `Project::names() -> Vec<String>` (by widget index) and `Project::name_of(id)`, in `src/project.rs`. It's pure and follows list order. It uses only valid parent links (`parent_indices()`, the same nesting `parent_problems` defines). `WidgetKind::field_base()` holds the codegen `state_field` prefixes (Window `window`, stateless kinds in snake_case) for ticket 2 to reuse; codegen itself is untouched. `WidgetKind::name_code()` gives `w`/`g`/`ch`/`sb` (Layout kinds `None`, skipped). Collisions: every Typed name is reserved first, then each raw Auto name for its first widget; any other Auto widget takes the first free `_2`, `_3`, ... suffix. A Typed name is used as is, even when a hand-edited file repeats it (`validate_project` will report that in a later ticket). An empty Typed name counts as none. Tests cover `w2_g5_text_7`, `settings_g5_text_7`, the nearest Typed ancestor ending the chain, `ch`/`sb` codes, a Horizontal and a Grid being skipped, invalid links (non-container, unknown, other area, cycle) and Auto vs Typed and Auto vs Auto collisions.
- **Ops**: `rename_widget(project, id, Option<String>) -> Result<(), String>` refuses unknown ids, invalid names and names that are another widget's resolved Name (Typed or Auto). `None` or `""` reverts to Auto. `Editor::rename` is one undo step, and records nothing when refused or a no-op. Duplicate (`duplicate_widgets`), paste (`paste_widgets`) and `insert_copy` now call `free_copied_names`: a copy keeps its Typed name when no other widget has it as its Name (for example cut then paste), otherwise it gets `next_free_name`. That function counts up from an existing numeric suffix (`ok` gives `ok_2`, `ok_2` gives `ok_3`, `sensor_1` gives `sensor_2`) and skips Auto names too. Copies of Auto widgets stay Auto. `insert_subtree` (private) now returns all copy ids instead of the root id.
- **Decisions to confirm**: keeping a free Typed name on paste, and counting up from an existing `_<n>` suffix instead of appending `_2` to it (`ok_2` gives `ok_3`, not `ok_2_2`). Both read the AC's "next free suffix" as the friendlier option.
- **Scope note**: adding a field to `Widget` made every `Widget { .. }` literal outside the three listed files need `name: None`. This touched `src/app.rs`, `src/canvas.rs`, `src/codegen.rs` (tests), `src/history.rs`, `src/mcp/mod.rs`, `src/render.rs`, `tests/codegen_layout.rs` and `tests/support/mod.rs`, one line each with no behavior change. MCP schemas, codegen field names, the inspector and the parent picker are left to later tickets.

**Parent review (independent reviewer, opus/high, base 06327af):** REVIEWED, no findings (P0-P3: 0). Design choices accepted by parent: paste after cut keeps a free Typed name ("next free" includes the name itself); numeric suffixes count up (ok_2 -> ok_3); bare `_` refused (not an identifier); invalid/duplicate names in hand-edited files are left for validate_project (ticket 04). Minor gap noted: no explicit paste test of an Auto widget (same path as duplicate, tested). Verification: evidence files newer than the last source edit; reviewer re-ran fmt --check clean. Accepted: all acceptance criteria met.

## Blockers / Challenges

None. The only friction was the mechanical `name: None` additions to `Widget` literals in files outside the ticket's list (see Review Notes).

## Commits

- 25852fc feat: widget Names with Typed and Auto names (ticket 01)

## Time Spent

16m (ticket-start.js to ticket-complete.js)
