# Ticket 05: flow-layout-kinds

**Status:** ✅ Done

## Local Test Result

Command: `cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test` (exit 0). Output kept in `.scratch/tests/2026-12-03__rad-builder-fidelity/evidence/05-verification.txt`.

- fmt and clippy (`-D warnings`) clean; `cargo check --no-default-features --all-targets` clean.
- `cargo test`: lib 177 passed, `codegen_compiles` 5 passed (the new `flow` case compiles in single_file, separate_files and ui_only, next to every_kind, nested and the 9 grognon projects), `codegen_layout` 1 passed (now also runs generated flow code headless and checks the layout), `format_v2` 17 passed, `mcp_stdio` 2 passed.
- Generated code before (HEAD) and after this ticket is byte-identical for the 9 grognon fixtures (single_file and ui_only) and for the nested fixture; the every-kind output only gains 120 lines (the five new kinds) and loses none (`evidence/05-codegen-identical-to-head.txt`). Snapshots were regenerated with `UPDATE_SNAPSHOTS=1`; the diff is only the new kinds plus the renumbered duplicate MenuButton of the fixture (new kinds sit at the end of `WidgetKind::all()` so existing fixture ids stay put).

Correction pass 1: re-ran `cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test` (exit 0; output in `.scratch/tests/2026-12-03__rad-builder-fidelity/evidence/05-correction1-verification.txt`). Lib 179 passed (2 new codegen tests), `codegen_compiles` 5 passed (flow fixture now also has a Grid with a RadioGroup and Windows, sized Tree and Code), `codegen_layout` 1 passed (headless: a RadioGroup in a two-column Grid is one cell and a Window none), `format_v2` 17, `mcp_stdio` 2. No snapshot changed (the absolute paths and the grognon and nested output are untouched by construction; the snapshot and nested tests pass unmodified).

## Review Notes

Parent (before implementation): base `d2d7d1ece3a7ae2c1fd6dee4049f918bf253c2c8`; pre-existing changes: only gps session state under `.work/` (owned by the gps scripts). Mode: delegate (implementer general-purpose, model opus, effort high); recovery passes used: 0.

Checked against the Acceptance Criteria:

1. New kinds Horizontal, Vertical, HorizontalWrapped, RightToLeft, Grid, `WidgetCategory::Layout` (palette metadata and a "Layout" palette section), kind defaults and sizes; new props `flow` (true by kind default for Group, CollapsingHeader, Window, ScrollBox; false in `WidgetProps::default()` and for every other kind) and `striped` (Grid default true); `columns` limit raised to 32 (MCP and inspector). `is_container` now includes the Layout kinds; `is_layout`, `has_flow_prop`, `Widget::places_children_in_flow` added.
2. Codegen: flow children are emitted in list order with no push_id, no rect and no origin; `ui.horizontal`, `ui.vertical`, `ui.horizontal_wrapped`, `ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), ..)`, `egui::Grid::new("grid_N").num_columns(n).striped(b).show(..)` with `ui.end_row()` after every `columns` children and after the last (short) row. A flow CollapsingHeader/Window/ScrollBox stacks its children in its body; a flow Group wraps its content in `ui.vertical` or `ui.horizontal` (its frame takes the parent's layout otherwise). The design preview generates exactly the expected block (test `the_design_preview_generates_plain_egui`). egui calls checked against egui-0.33.3 (`Grid::new/num_columns/striped/show`, `Ui::end_row`, `horizontal_wrapped`, `with_layout`, `Layout::right_to_left`; `Frame::group`, `CollapsingHeader`, `ScrollArea` inherit or force layouts as read in the source).
3. Size policy in a flow: emitted only when it differs from the kind default and the kind has a size setting (Button/ImageTextButton `.min_size`, TextEdit/Password/TextArea/Code `.desired_width`, ProgressBar `.desired_width/.desired_height`, ComboBox `.width`, Image `.fit_to_exact_size`, Slider/AngleSelector `ui.add_sized`, Group `ui.set_min_size`, ScrollBox `.max_width/.max_height`, Window `.default_size`). Two choices to review: a Placeholder always emits its size (the size is all it is), and a flow Group or ScrollBox that is itself placed by rect (not in a flow) keeps its rect size, since the rect is its size. A Separator in a flow is `ui.separator()` (egui picks the orientation from the layout); by rect the aspect ratio still decides.
4. A Layout kind placed absolutely gets its scope rect; nested in a flow it is a plain call. Layout kinds have no tooltip of their own (documented in the kind description and module docs, and `validate_project` warns when `tooltip` or `disabled_tooltip` is set on one); `enabled` works through `add_enabled_ui`. I did not probe egui's hover for `ui.horizontal(..).response`, so this is a documented limit, not a verified one.
5. ops: `flow_children`, `flow_child_refusal` and `FlowChild` (clear message naming the widget, the container and how to go on); `align_widgets`, `distribute_widgets`, `match_widget_size` return false and change nothing for a flow child; MCP `align_widgets`/`distribute_widgets`/`match_widget_size` return the message as a tool error before anything changes; the GUI shows it in the status bar and pushes no undo step.
6. GUI: the new kinds draw a dashed outline with the layout name (children are drawn in place as before; real flow rendering is ticket 06); palette Layout section; inspector: `flow` checkbox for the four visible containers, Columns and "striped rows" for Grid; the inspector match is exhaustive again.
7. Compile test: `support::flow_project()` has every Layout kind alone and nested in each other and in the four visible containers, a striped Grid with an incomplete last row, a Grid without stripes, a Grid in a Grid cell, children with sizes of their own, a Vertical holding three variants (plain, tooltip, disabled with both tooltips) of every non-container kind, a container with `flow` off inside a flow, a disabled and an empty Layout kind, a flow container in a dock panel; it compiles in all three formats. `nested_project` and the other fixtures that rely on absolute placement now set `flow: false` explicitly (`support::put` users, `widget_at`/`node`/`widget` helpers, `codegen_layout::widget`).

Compatibility: v1 files (and the grognon fixtures) get `flow: true`/`striped: false` from the kind defaults; their containers have no children so their code is unchanged (checked byte for byte against HEAD, see above, and by `version_1_containers_keep_their_generated_code`). Only unreleased format-2 files written by the earlier tickets of this session would change meaning (children without `flow`); none exist in the repo.

Beyond the listed files: `tests/support/mod.rs`, `tests/codegen_layout.rs` (existing test needed `flow: false`; it also gained a headless run of the flow fixture checking row/column/grid/right-to-left/wrapped/header/group/scroll layout, which found no problem), `tests/format_v2.rs` (prop count 30 -> 32 and the v1 container test), snapshots. MCP kinds/categories/props come from `WidgetKind::all()` and the schema (`flow`, `striped`, columns max 32, `parent` description updated); I did not touch the server `INSTRUCTIONS` text since `parent` cannot be set through MCP until a later ticket.

Parent review round 1: independent reviewer (fresh agent, opus, effort high; base d2d7d1e) reported:
- P2 `src/codegen.rs` RadioGroup body in a Grid: each radio button takes its own cell, so the `end_row` accounting breaks. Disposition: accepted, fix now (wrap a flow RadioGroup in `ui.vertical`, or `ui.horizontal` if `horizontal`), with a Grid+RadioGroup fixture and headless check.
- P3 `src/codegen.rs` `flow_children`: a Window child counts as a Grid cell although `Window::show` allocates nothing. Disposition: accepted, fix now (exclude Window from row accounting).
- P3 Tree/Code in a flow take all remaining height. Disposition (parent decision): emit `.max_height(h)` (and width where relevant) when the size differs from the kind default, consistent with the flow size policy; otherwise unbounded as hand-written egui.
Correction pass 1 of 1 started (same implementer, continued context).

Correction pass 1 (all three findings fixed):

1. RadioGroup in a flow is emitted inside `ui.vertical(|ui| { .. })`, so it is one widget and one grid cell; absolute output is unchanged. I scanned every body: RadioGroup was the only kind that adds several widgets to the current ui (ComboBox, MenuButton, TabBar, DatePicker, ColorPicker, DragValue/Spinner with label, Tree, Code, Columns, Placeholder and the containers each add one; `ui.interact` for a tooltip overlay allocates nothing). A unit test asserts that no kind other than RadioGroup produces a `ui.vertical` in a flow. `support::flow_project` gained a Grid (id 23) with [RadioGroup, Label, Window, Label, Label, Window], and the headless check in `tests/codegen_layout.rs` has a two-column Grid with a RadioGroup of three buttons: the label lands right of the first radio button, and the next row starts below the last one.
2. `flow_children` counts cells and skips Windows: a Window child is emitted in place but is no cell and never ends a row; the trailing `end_row` is only emitted when the last row is short. Unit test `a_window_in_a_grid_is_no_cell_and_a_radio_group_is_one` (trailing Window, Window in the middle, only a Window, radio group row accounting).
3. Tree and Code in a flow: when the size differs from the kind default they get `.max_height(h)` (Tree also `.max_width(w)` when its width differs; Code already carries `.desired_width`); default size and absolute placement are unchanged. Unit test `a_tree_or_code_in_a_flow_gets_a_maximum_height_when_it_is_not_the_default_size`; the compile fixture has a sized Tree and the sized Code editor.

Parent re-review and acceptance: fresh reviewer (opus, effort high; base d2d7d1e, corrected diff) confirmed all three round-1 findings resolved and output for projects without flow children unaffected (no findings). `src/codegen_snapshots/nested_single_file.txt` differs from HEAD only in line endings (`git diff -w` empty). Parent re-ran the Verification Step: exit 0; lib 179, codegen_compiles 5, codegen_layout 1, format_v2 17, mcp_stdio 2 (`.scratch/tests/2026-12-03__rad-builder-fidelity/05-parent-verify.txt`). Accepted. Correction passes used: 1 of 1. Requested/actual model: opus (heavy), effort high.

## Blockers / Challenges

Challenges and open points:

- `cargo test --test codegen_layout` first failed because its helper builds containers with kind defaults (now `flow: true`) and absolute child positions: fixed in the helper, not by changing codegen.
- Python-written edits mixed line endings in the working copy (files are CRLF in the working tree, LF in the index); I normalised every touched file back to its original ending, `git ls-files --eol` shows no `w/mixed`.
- A `Label` in `ui.horizontal_wrapped` breaks its own text instead of moving to the next line (egui lays out its first row from the cursor), so the wrap probe uses Buttons.
- Not done: no probe that a tooltip on a Layout kind's `InnerResponse` would show (dropped on purpose, with a validate warning); the Group/ScrollBox flow containers do not get a layout of their own when placed in a horizontal parent except the Group (documented in the codegen module docs); GUI flow rendering and drag and drop are tickets 06+.

## Commits

- 2ce0982 feat: flow layout kinds and flow containers with hand-written-style codegen (ticket 05)

## Time Spent

31m (ticket-start.js to ticket-complete.js)
