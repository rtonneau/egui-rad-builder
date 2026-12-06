# Ticket 04: mcp-names

**Status:** ✅ Done

## Local Test Result

Verification Step, run from the repo root (output kept in
`.scratch/tests/2026-12-05__canvas-select-and-ids/evidence/04-verification.txt`):

```bash
cargo test && cargo clippy --all-targets -- -D warnings
```

Exit 0. `cargo test`: lib 331 passed, codegen_compiles 6 passed, codegen_layout 1 passed,
format_v2 18 passed, mcp_stdio 6 passed (the new `names_widgets_and_addresses_them_by_name_over_stdio`
included), 0 failed. `cargo clippy --all-targets -- -D warnings`: finished, no warnings.

`cargo fmt --check`: exit 0 (`evidence/04-fmt-check.txt`).

Extra checks: `cargo check --no-default-features` (GUI-only build) finishes; the published
`tools/list` input schemas of `update_widget`, `delete_widgets`, `add_widgets` and `render_png`
show `WidgetRef` as `anyOf [integer, string]` (`evidence/04-tool-schemas.txt`).

New unit tests in `src/mcp/mod.rs`: `add_widgets_sets_typed_names_and_returns_every_name`,
`invalid_or_taken_names_add_nothing`, `update_widget_renames_and_goes_back_to_auto`,
`every_widget_argument_takes_a_name`, `a_name_two_widgets_share_is_ambiguous`,
`get_project_marks_auto_names_and_round_trips_through_import`,
`import_refuses_invalid_and_duplicate_typed_names`,
`validate_reports_invalid_and_duplicate_typed_names`; `update_parent_is_read_as_absent_or_null_or_id`
extended to Name strings and `name: null`. New loader test in `src/project.rs`:
`name_auto_true_keeps_an_auto_name`.

## Review Notes

Base: 38579af87a73a0e5c6a83462ba96441073677668

Checked against the Acceptance Criteria:

- `name` accepted by `add_widget` (new `Workspace::add_named_widget`; `add_widget` delegates with
  no name), each `add_widgets` entry (`WidgetSpec.name`), `update_widget` (`name`: absent = keep,
  `null`/`""` = back to Auto, string = Typed) and `import_project` (names in the JSON). All go
  through `ops::rename_widget`, so invalid names and names already used by another widget (Typed
  or Auto) are errors and nothing changes (one undo step on success). This fixes the ticket 01
  review note: `build_specs` no longer drops `name`. Import checks the Typed names as given and
  refuses invalid ones and duplicates, naming both widgets (`widgets[2] (id 3, Label): the name
  `x` is already used by widgets[0] (id 1, Label)`); nothing is suffixed.
- `get_project` (full and compact) writes each widget's resolved Name in `name` and adds
  `name_auto: true` for an Auto name. Chosen scheme: the loader (`Project::from_value`, so
  import_project, open_project, validate_project and the GUI alike) drops `name` when
  `name_auto` is true, so a get_project -> import_project round trip keeps Auto names Auto (tested:
  renaming the container of an imported widget still renames its Auto child). `name_auto` must be
  a boolean or null; anything else is a load error. Widgets returned by add_widget, add_widgets
  (tree nodes), update_widget, duplicate_widgets and the layout tools carry the same fields.
- One `WidgetRef` type (`#[serde(untagged)]` number | string, `From<u64>`, `From<&str>`,
  `From<String>`) and one resolver, `resolve_refs`. Switched: `update_widget` `id` and `parent`,
  `add_widgets` `parent`, `ids` of delete/duplicate/align/distribute/match_widget_size, and
  `render_png` `widget`. A string of digits is read as an id (a Name cannot start with a digit).
  Unknown Names give `no widget named `nope` in project 'p' (get_project shows each widget's
  name)` (all unknown Names in one message); a Name two widgets share (only possible in a
  hand-built project) is refused with "use an id". Unknown numeric ids keep their previous
  messages.
- `validate_project` reports invalid Typed names and duplicate Typed names (via the shared
  `name_problems`, also used by import); a `name` marked `name_auto: true` is ignored.
- Docs: `INSTRUCTIONS`, a new `names` entry in describe_format (`NAME_NOTES`: rules, Typed vs
  Auto, `name_auto`, id-or-name references), `name`/`name_auto` in the project schema, the example
  project now carries a Typed name (`ok_button`), tool descriptions and arg docs, README (format
  bullets for `name` and `name_auto`, a paragraph on id-or-Name arguments, the tools table,
  the stdio test summary). `tests/mcp_stdio.rs` covers setting names (tree and single),
  refused names, update by Name (id, parent, rename, back to Auto), lists of Names, render_png by
  Name, unknown-Name errors, the compact get_project -> import round trip, generated code with the
  names, and validate_project / import_project name problems.

Deviation from Files to Touch: `src/project.rs` also changed (loader: `drop_auto_name` in
`build_widget`, doc of `from_value`, one test). Handling `name_auto` in the one loader keeps
import_project, open_project, validate_project and the GUI in agreement; doing it only in the
MCP import would let a saved get_project text freeze Auto names when opened elsewhere.

Behavior changes to note: get_project's non-compact output is no longer byte-identical to the
saved file (it carries `name`/`name_auto`, and the keys are re-serialized through
`serde_json::Value`, so they come out sorted); it still loads to the same project. The Workspace
methods taking widget lists are now generic over `Into<WidgetRef>`, `add_widgets` takes
`Option<WidgetRef>`, `WidgetChanges.parent` is `Option<Option<WidgetRef>>` and
`WidgetChanges.name` is new; existing unit tests were adapted (`.into()`, `&[0u64; 0]` for empty
lists) and two assertions updated (full get_project vs saved JSON plus names; schema keys vs the
example widget plus `name_auto`).

Not changed: `open_project` does not refuse duplicate Typed names in a file (not asked by the
ticket; validate_project reports them). Pre-existing oddity left alone: the render_png tool
description in `src/mcp/mod.rs` has runs of spaces where a line continuation was lost
("draw                        it"), as at the base commit.

**Parent review (independent reviewer, opus/high, base 38579af):** REVIEWED, no findings (P0-P3: 0). Reviewer confirmed every widget argument goes through WidgetRef/resolve_refs, names go through rename_widget, name_auto round trip handled in the shared loader (src/project.rs change justified), validate_project reports name problems, docs and stdio tests cover it. Gap (clippy flags not echoed in evidence) closed: parent re-ran cargo clippy --all-targets -- -D warnings, clean. Known, accepted: non-compact get_project keys now sorted (not byte-identical to saved file, loads back identically); open_project accepts duplicate Typed names (validate_project reports them). Accepted.

## Blockers / Challenges

None. Shell heredocs dropped `\` line continuations from Rust string literals on the first edit;
fixed with the Edit tool and later edits went through script files.

## Commits

- 9b47500 feat: widget Names in the MCP server, id-or-Name widget references (ticket 04)

## Time Spent

20m (ticket-start.js to ticket-complete.js)
