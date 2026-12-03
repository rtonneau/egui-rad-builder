# Ticket 01: format-v2-loader

**Status:** ✅ Done

## Local Test Result

Command: `cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test` (also `cargo clippy --no-default-features --all-targets -- -D warnings`). Output saved in `.scratch/tests/2026-12-03__rad-builder-fidelity/evidence/verification-01.txt`.

- fmt: clean. clippy (default and `--no-default-features`): no warnings.
- cargo test: lib 83 passed, `tests/format_v2.rs` 16 passed (grognon open, counts, round trip, migration, sparse defaults, version refusal), `tests/mcp_stdio.rs` 2 passed. 0 failed.
- Codegen snapshot files are unchanged (`git status` shows no change under `src/codegen_snapshots/`).

## Review Notes

Parent (before implementation): base `44984b063c7f7107d8353a4c11865dd4a96c0b2e`; pre-existing changes: only gps session state under `.work/` (owned by the gps scripts). Mode: delegate (implementer general-purpose, model opus, effort high); recovery passes used: 0.

Checked against each Acceptance Criterion:

- `Project.format_version` (written as 2, missing = 1, above 2 gives `ProjectError::UnsupportedVersion` whose message names both versions); `Project::from_value` is the one loader (`from_json`, `load`, `Editor::from_json/open`, GUI load and Import JSON, MCP `open_project` and `validate_project` all go through it). It migrates v1, fills id (next free after the largest id), pos (0,0), size, z (= id), area (Free) and props (merged over the kind defaults), and errors read `widgets[i]: ...`. Only `kind` is required per widget.
- Migration: TextEdit/TextArea hint "", Password hint "password", Spinner text "". It runs only for unversioned files and only on a `props` object that is present (a v0.2.2 widget always has one); a hint already in the file is kept.
- `WidgetProps` has the 12 new props; `Widget.parent` is stored and round-tripped. Kind defaults: TextEdit text "" and hint "Type here", Password text "" and hint "password", Spinner text "".
- GUI and `save_project` write every prop (test asserts 30 props plus `parent: null`); the loader writes nothing.
- 9 grognon files copied byte for byte (`cmp` checked) to `tests/fixtures/grognon/`; test checks the counts (stage 175, beam-panel 153, camera 45, connection 34, log 13, main-window 30, map 12, spectrum 8, workspace-window 12), that load keeps id/z/text/tooltip/enabled, and a lossless save/load/save.
- MCP: schema requires only `kind` per widget (props: nothing required), lists `format_version`, `parent` and the new props (the schema is now built in `props_schema()` because `json!` hit the recursion limit); `merge_props` accepts the new props (null clears optional ones); `check_props` checks speed and step finite, step > 0, decimals <= 15, text_size > 0 and finite. Project-level fields (`widgets`, `canvas_size`, panel flags) stay required.

Changes beyond the files named in the ticket, and why:

- `src/codegen.rs` (tests only): the snapshot fixture sets TextEdit text "Type here" and Password text "password" after `default_props()`, because the kind defaults changed and codegen does not use `hint` yet; this keeps the snapshots byte-identical. The snapshot comparison also strips CRLF line endings: on this Windows checkout (`core.autocrlf`) the snapshot files are CRLF, and the 4 snapshot tests already failed at base commit 44984b0 before any change of mine (checked on a `git archive` copy of HEAD).
- `src/history.rs` and test fixtures in `src/ops.rs`/`src/project.rs`: `parent: None` added to `Widget` literals.
- `src/app.rs`: the `ProjectError` matches use a catch-all arm; Import JSON now shows "Import failed: ..." in the status bar instead of ignoring the error.
- `src/mcp/mod.rs`: removed `widget_format_errors` (replaced by the loader's `Invalid` list); the old test that removed a widget `text` prop now removes `kind`, and the schema test expects `required` = `["kind"]`.

Gap: the GUI does not draw `hint` and codegen does not use the new props yet (later tickets), so a new TextEdit shows an empty box in the GUI.

Parent review and acceptance: independent reviewer (fresh general-purpose agent, opus, effort high; base 44984b0, full diff plus untracked fixtures and tests, fixtures `cmp`-identical to the grognon originals) reported no defects and two P3 observations.
- P3 `src/codegen.rs` fixture/defaults: a freshly spawned TextEdit/Password now generates an empty initial value and empty hint, because codegen ignores `hint` until ticket 02. Disposition: accepted as an interim state; ticket 02's acceptance criterion (`.hint_text(..)` from `hint`) restores it.
- P3 `src/project.rs:30` serde default of `format_version` is 2, so a direct `serde_json::from_*::<Project>` would skip migration. Disposition: no change now (every in-tree path uses `Project::from_value`); later tickets must keep loading through `from_value`.
Parent re-ran the Verification Step plus `cargo clippy --no-default-features --all-targets -- -D warnings`: exit 0; lib 83, format_v2 16, mcp_stdio 2 passed (`.scratch/tests/2026-12-03__rad-builder-fidelity/01-parent-verify.txt`). Accepted: every Acceptance Criterion met, verification credible, no unresolved actionable findings. Requested/actual model: opus (heavy), effort high.

## Blockers / Challenges

- `json!` recursion limit when the schema grew: split the WidgetProps schema into its own function.
- Pre-existing: the 4 codegen snapshot tests failed on this Windows checkout (CRLF snapshots, LF output); fixed in the test comparison, not in codegen.
- No product decision was needed. Judgment call for the parent: v1 migration skips a widget that has no `props` object, so an unversioned sparse TextEdit gets the new default hint "Type here".

## Commits

- 13a6766 feat: format v2 loader with migration, kind-default filling and new props (ticket 01)

## Time Spent

14m (ticket-start.js to ticket-complete.js)
