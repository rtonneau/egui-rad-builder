# Ticket 02: codegen-core-and-compile-test

**Status:** ✅ Done

## Local Test Result

Verification Step, run from `C:\DEV\RUST\egui-rad-builder` (full output: `.scratch/tests/2026-12-03__rad-builder-fidelity/evidence/02-verification.txt`):

```
cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test -- --nocapture
```

Result: exit 0.

- `cargo fmt --all -- --check`: clean. `cargo clippy --all-targets -- -D warnings`: no warnings.
- `cargo test`: lib 93 passed (was 83: 9 new codegen unit tests and 1 new MCP test), `codegen_compiles` 2 passed, `format_v2` 16 passed, `mcp_stdio` 2 passed.
- `codegen_compiles` prints `codegen_compiles: cargo check passed for 30 modules: case_every_kind_{single_file,separate_files,ui_only}, case_<grognon fixture>_{...}` for all 10 cases (every-kind fixture plus the 9 grognon fixtures) times 3 formats.
- Cold run (no `target/tmp/codegen_compiles/` yet): the whole `codegen_compiles` test binary took 21.9 s, including building eframe/egui/egui_extras/chrono in `target/tmp/codegen_compiles/target`. Warm runs: 1.5 to 3 s.

Does the compile test catch what it exists for (`evidence/02-mutation-checks.txt`, `evidence/02-compile-test-against-v0.2.2-generator.txt`): the v0.2.2 `src/codegen.rs` run against the same fixtures fails with 24 undeclared `tab_N`, 8 undeclared `window_N_open`, 12 `format!("date_picker_16", 16)` "argument never used" (a v0.2.2 DatePicker bug nobody had seen), 9 deprecated `from_id_source` and the `ui_only` missing `DatePickerButton` import. Reverting only the TabBar state field, or only `from_id_salt`, also fails the test.

**Correction pass 1** (three review findings; evidence in `.scratch/tests/2026-12-03__rad-builder-fidelity/evidence/`):

Verification Step re-run after the fixes, output in `02-verification-correction-pass-1.txt` (with `--nocapture`) and `02-verification-exact-command-correction-pass-1.txt` (the exact command): exit 0, fmt clean, clippy clean. `cargo test`: lib 94 passed (was 93: +1 `block_tooltips_go_on_the_interactive_control`), `codegen_compiles` 3 passed (+1 `the_every_kind_fixture_reaches_the_rarely_used_paths`), `format_v2` 16, `mcp_stdio` 2. The compile test still reports `cargo check passed for 30 modules`; the every-kind fixture grew from 4 to 6 widgets per kind (204 widgets). After deleting the temp crate, a forced re-check (`02-codegen-compiles-forced-recheck-correction-pass-1.txt`, `Checking cases` then `Finished`) passes too. Snapshots regenerated with `UPDATE_SNAPSHOTS=1`; the diff between the first-pass snapshot diff and the new one (`02-snapshot-diff-ignoring-whitespace.before-correction.txt` against `02-snapshot-diff-ignoring-whitespace.txt`) is exactly the four tooltip-decorated block lines of the fixture (Tree id 33, TabBar 29, DragValue 13, Placeholder 25) in each of the four files, nothing else.

Runtime check of the tooltip fix (`02-hover-probe.txt`; a throwaway crate, not committed): the generated single-file code with a tooltip on one widget of every kind, driven headless in egui 0.33.3 with the pointer resting on 24 sample points of each widget's rect. Every one of the 34 kinds opens a tooltip at points of its rect. A control experiment in the same harness reproduces the finding: with the tooltip on `ui.scope(..).response` a ComboBox, a labelled DragValue's value and its label show no tooltip; with the tooltip on the control's own response the ComboBox and the DragValue value show it (the label does not, by design).

## Review Notes

Parent (before implementation): base `9492551e2fbd1ff9f0c3e39e9a42cc3642c47d32`; pre-existing changes: only gps session state under `.work/` (owned by the gps scripts). Mode: delegate (implementer general-purpose, model opus, effort xhigh); recovery passes used: 0.

Implementer (single pass, no review rounds; changes left unstaged and uncommitted). Checked against the Acceptance Criteria:

1. Emitter split. `src/codegen.rs` is rebuilt around three layers: body (`Generator::body`: a `Body::Widget` value with optional shorthand, `sized` and `on_click`, a `Body::Block` of statements, or `Body::Window`), decorations (`decorate_widget`, `decorate_block`) and placement (`Generator::place`, taking `Placement::Absolute { origin }` where `origin` is the container's content-origin expression). `emit_widget(w, placement)` returns one self-contained statement block, so ticket 04 can recurse into children and ticket 05 can add a second `Placement` variant that emits no rect (not added now: an unused variant would fail clippy `-D warnings`). The state struct, its `Default` and every body that touches state come from one table, `state_field` (exhaustive over `WidgetKind`, so a new kind forces a decision).
2. State: `tab_N: usize` from `selected` (kept inside the item list) and `window_N_open: bool` = true are declared and initialised; unit test `tab_bar_and_window_declare_their_state` plus the compile test.
3. Decorations: `tooltip` gives `.on_hover_text(..)` on the widget response (widget values) or on `.response` of a scope around the body (compound kinds; a window uses `if let Some(window) = ..show(ctx, ..) { window.response.on_hover_text(..) }`). `enabled: false` gives `ui.add_enabled(false, W)`, or `ui.add_sized(size, |ui: &mut egui::Ui| ui.add_enabled(false, W))` for sized widgets (a closure is an `egui::Widget`), and `ui.add_enabled_ui(false, |ui| ..)` for ComboBox, MenuButton, RadioGroup, CollapsingHeader, DatePicker, ColorPicker, Group, ScrollBox, TabBar, Columns, Tree, Code, Placeholder, a DragValue with a label, and the contents of a Window. Enabled, tooltip-less widgets generate nothing extra (unit test `enabled_widgets_generate_no_extra_code` over every kind). Note for ticket 03: egui does not show `on_hover_text` on a disabled response, so a tooltip on a disabled widget only shows once `disabled_tooltip` (`on_disabled_hover_text`) is generated.
4. TextEdit/TextArea/Password: state holds `text`, `.hint_text(..)` only when `hint` is non-empty (TextArea gained hint support). DragValue: `.prefix/.suffix` from the new props, label omitted (bare `ui.add(DragValue)`) when `text` is empty.
5. `ui_only` is self-contained: state struct, `impl Default`, `generated_ui`, tree helpers when needed, `egui_extras::DatePickerButton` and `chrono::NaiveDate` fully qualified, `from_id_salt`. The old `ui_only` also leaked the "Application entry point" banner at its end; gone.
6. Compile test (`tests/codegen_compiles.rs`, `tests/support/mod.rs`): as specified, plus these choices: the temp crate's manifest is the generated `Cargo.toml` (package renamed, `[workspace]` appended so no ancestor workspace applies, edition 2021 as the generated manifest says) and the test asserts every case produces the same manifest; `#![deny(deprecated)]` in the wrapper so deprecated egui API in generated code fails the test; the compiler output is capped at 30000 characters in the failure message with the full log in `target/tmp/codegen_compiles/<crate>/cargo-check.log`; a second test (`a_compile_error_in_generated_code_fails_the_check`) proves the harness reports errors. The every-kind fixture has 4 widgets per kind (plain, tooltip, disabled, disabled with tooltip and text full of quotes, backslashes, braces, newlines, tabs and a non-ASCII letter).
7. Snapshots regenerated and reviewed (`evidence/02-snapshot-diff-ignoring-whitespace.txt` is `git diff -w` of the four files). The fixture no longer overrides TextEdit/Password `text` (so `text_9: ""` with `.hint_text("Type here")`, `pass_11: ""` with `.hint_text("password")`) and now gives every 4th widget a tooltip and every 5th widget `enabled: false`. Every hunk is one of: indentation (widgets now nest push_id > scope_builder > body, and sit at the indentation of their enclosing panel closure), tooltip/disabled decorations, `tab_N`/`window_N_open`, `from_id_salt`, the DatePicker fix, `hint` instead of `text` for hints, `ui.link(..)` becoming `ui.add(egui::Link::new(..))`, the `Default` impl in `ui_only`, or the removed imports. Snapshots can be rewritten with `UPDATE_SNAPSHOTS=1 cargo test --lib codegen` (new helper `assert_snapshot`, reads files at run time instead of `include_str!`).
8. MCP: `src/mcp/mod.rs` gains `generate_code_carries_state_tooltips_disabled_and_hints` (TabBar/Window state, a disabled Checkbox with tooltip, a TextEdit value and hint, `ui_only` with `Default` and no `use` lines); the existing `generate_code_supports_the_three_formats` and `tests/mcp_stdio.rs` pass unchanged because they compare against the library generator. The `generate_code` tool description and its `format` argument doc claimed `separate_files` has `state.rs` and `ui.rs` sections (it has only Cargo.toml and src/main.rs, as before) and `ui_only` lacked the Default impl; both corrected.

Generated-output changes beyond the Acceptance Criteria, all needed to make the output compile or to make the restructuring possible (call out if any should be backed out):
- DatePicker emitted `format!("date_picker_16", 16)` (a `format!` with an unused argument: it never compiled); now `.id_salt("date_picker_16")`.
- Single-file/separate-files no longer emit `use egui_extras::DatePickerButton; use chrono::NaiveDate;` (unused-import noise; both are now fully qualified so one state table serves all formats).
- Text goes through `lit()` (`escape` plus `\n`, `\r`, `\t`) so every statement stays on one line; needed because bodies are re-indented as blocks (a raw newline in a literal would have gained indentation). TextArea's default text is now `"Multi-line\ntext here"`.
- The tree helper and the example `GeneratedApp`/`main` are properly indented (the old `\`-continued strings stripped all indentation, and the two formats disagreed on tabs).
- `ui.link(..)` has `#[must_use]`; links now use `ui.add(egui::Link::new(..))`.

Not done, by design or scope: no `disabled_tooltip`, `RichText` styling, Slider/DragValue decimals/step/speed/logarithmic (ticket 03); containers still emit their placeholder contents and `parent` is ignored (ticket 04); no flow placement (ticket 05); README/CHANGELOG (ticket 11). Known limits left as they were: numbers are printed with `{:.3}` (a Slider range like 0.0001 prints as 0.000), a Window's `default_pos` inside a dock panel is relative to that panel's `ui.min_rect().min`, widgets with duplicate ids produce duplicate state fields (the loader does not normalise ids), and `cargo doc` fails on unresolved links in the module docs of `src/mcp/mod.rs` (pre-existing, not touched; CI does not run it). The GUI was not started; only generated code was compiled, never run.

Parent review round 1: independent reviewer (fresh general-purpose agent, opus, effort xhigh; base 9492551, full diff plus untracked tests) confirmed all criteria as written and reported:
- P2 `src/codegen.rs` `decorate_block` (and Window arm): tooltips on compound kinds are attached to a `ui.scope(..).response`, which egui 0.33.3 never marks hovered while the pointer is on the interactive child (`interaction.rs` stops the hover search at the topmost interactive widget; parent verified the source). Disposition: accepted, fix now.
- P3 `tests/support/mod.rs` fixture: DragValue with empty `text` and TextArea with a hint are never compiled. Disposition: accepted, fix now.
- P3 `src/app.rs:26` stale `SeparateFiles` doc (`state.rs`/`ui.rs` sections). Disposition: accepted, fix now.
Correction pass 1 of 1 started (same implementer, continued context): attach tooltips to the inner interactive control's response where a kind has one (ComboBox, MenuButton, CollapsingHeader header, DatePicker/ColorPicker buttons, TabBar tabs, labelled DragValue, Code, ScrollBox, RadioGroup rows), keep the scope response only for kinds without one, add the two fixture variants, fix the doc, re-run verification.

**Correction pass 1** (supersedes point 3's wording about compound-kind tooltips, "on `.response` of a scope around the body"; the `ui.scope` fallback is gone):

1. P2, tooltips of compound kinds. Confirmed in egui 0.33.3 (`interaction.rs` hover search; `scroll_area.rs`, `frame.rs`, `label.rs`, `area.rs`, `window.rs`, `combo_box.rs`, `collapsing_header.rs`, egui_extras `datepicker/button.rs`) and by the control experiment above. `decorate_block` now only handles `enabled` (`add_enabled_ui`); each block body attaches the tooltip itself, to the response of its own control:
   - ComboBox: `.show_ui(..).response` (the button); MenuButton: `ui.menu_button(..).response` (the button); CollapsingHeader: `.show(..).header_response`; DatePicker: the `ui.add(DatePickerButton)` response (the label beside it gets none); ColorPicker: the `color_edit_button_srgba` response; labelled DragValue: the DragValue response, not the label; Code: the `ui.add(TextEdit)` response inside the scroll area.
   - Per-item controls: every RadioButton of a RadioGroup, every `selectable_value` tab of a TabBar and the label of every column of Columns get `.on_hover_text(..)`.
   - Group and Placeholder: `Frame::show(..).response`; the frame allocates its rect after its content (`Frame::end`), so it is hovered together with whatever is inside. This is also what keeps Group right once ticket 04 puts children in it.
   - Tree and ScrollBox: `ScrollArea::show` returns no `Response` in 0.33.3, so with a tooltip the scroll area is bound (`let scroll = ..`) and followed by `ui.interact(scroll.inner_rect, scroll.id.with("tooltip"), egui::Sense::hover()).on_hover_text(..)`: a hover-only widget over the visible area, registered after the content, hence hovered together with it. Without a tooltip nothing changes.
   - Window arm: kept as `if let Some(window) = ..show(ctx, ..) { window.response.on_hover_text(..) }`. The window's response is egui's area widget, `Sense::drag()` for a movable window (the default, `area.rs` line ~506), so it is interactive and is hovered whatever is inside the window as long as no child senses a drag; the probe shows a tooltip at every sample point of an empty window.
   - Disabled handling is unchanged and consistent: a disabled block is wrapped in `add_enabled_ui(false, ..)` with the tooltip left on the same inner response, so egui shows it only through `on_disabled_hover_text` (ticket 03), exactly as for a disabled widget value.
   - Known limitations, not fixed: a tooltip on a Window is not shown while the pointer is on a text-selectable label inside the window (a selectable label senses click and drag, so it takes the drag; nothing to check yet, ticket 04 puts children in windows and should revisit it); a tooltip on a ScrollBox or Tree only shows over the scroll area's visible rect (that is the point); a tooltip on a RadioGroup, TabBar or Columns shows on the items, not in the gaps between them; a tooltip on a DatePicker, ColorPicker or labelled DragValue shows on the value control, not on its label. No kind is left without a reachable response.
   - Tests: `block_tooltips_go_on_the_interactive_control` checks the exact attachment point of 14 kinds (and that there is no `ui.scope(|ui|` and no tooltip on a label), the scroll-area overlay with and without a tooltip, and `disabled_widgets_use_add_enabled` now checks the disabled-plus-tooltip order. The module docs explain why a scope response cannot carry a tooltip.
2. P3, fixture paths never compiled. `tests/support/mod.rs` has 6 variants per kind instead of 4: the two new ones have an empty `text` and a hint on every text input (one enabled with a tooltip, one disabled), which compiles a bare `ui.add(DragValue)`, a bare `ui.add_enabled(false, DragValue)`, a TextArea with `.hint_text(..)` (enabled and disabled) and a Group without a title; the disabled-without-tooltip variant also has a value and no hint (a TextEdit and Password without `.hint_text`) and a prefix and suffix, and the tricky variant now sets a hint on every kind. A new test, `the_every_kind_fixture_reaches_the_rarely_used_paths`, fails if the fixture ever stops producing those code paths.
3. P3, `src/app.rs`: the `CodeGenFormat::SeparateFiles` doc now says "Generate a `Cargo.toml` and a `src/main.rs`, each under a `// FILE:` header in one text." No other doc or description in `src/` or `README.md` still mentions `state.rs` or `ui.rs`.

Also: `src/codegen.rs` was converted from CRLF to LF line endings in the working tree (the index is LF; no content change from that).

Parent re-review and acceptance: fresh reviewer (opus, effort xhigh; base 9492551, corrected diff) verified all three round-1 findings resolved against the egui 0.33.3 / egui_extras 0.33.0 sources and found no new regressions (no findings). Carried forward: ticket 04 must revisit tooltips on Columns and Window once they hold children; ticket 03 adds `disabled_tooltip`. Parent re-ran the Verification Step: exit 0; lib 94, codegen_compiles 3 (30 modules), format_v2 16, mcp_stdio 2 (`.scratch/tests/2026-12-03__rad-builder-fidelity/02-parent-verify.txt`). Accepted: all Acceptance Criteria met, verification credible, no unresolved actionable findings. Correction passes used: 1 of 1. Requested/actual model: opus (heavy), effort xhigh.

## Blockers / Challenges

None blocking. Met on the way:

- The new compile test immediately found v0.2.2 generator bugs outside the ticket text (DatePicker `format!` with an unused argument; `ui_only` missing imports), fixed as listed in Review Notes.
- Writing a `Cargo.lock`-pruned crate under `target/tmp` works without network access once the main crate has built (the repo lock covers every dependency); the test does not pass `--offline`, so `CARGO_NET_OFFLINE` is honoured if set.
- The working tree mixes CRLF and LF source files (index is LF everywhere); the new files are LF and `src/codegen.rs` stayed CRLF. Git normalises on add; no content impact.

## Commits

- f8d83af feat: rebuild codegen emitter, fix section 1 bugs, add cargo-check compile test (ticket 02)

## Time Spent

45m (ticket-start.js to ticket-complete.js)
