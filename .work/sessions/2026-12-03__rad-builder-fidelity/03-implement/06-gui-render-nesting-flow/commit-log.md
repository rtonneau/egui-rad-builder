# Ticket 06: gui-render-nesting-flow

**Status:** ✅ Done

## Local Test Result

Command: `cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test && cargo build`
Result: exit 0. fmt clean, clippy clean, `cargo test`: lib 193 passed (was 180: new canvas and inspector tests), codegen_compiles 5, codegen_layout 1, format_v2 17, mcp_stdio 2, all passed, `cargo build` finished. Output: `.scratch/tests/2026-12-03__rad-builder-fidelity/evidence/06-verification.txt`.
Fixture regression: before the refactor I dumped every painted text, rect and line of 5 grognon fixtures (stage, beam-panel, camera, main-window, map) with the old `draw_widget`; after it the dumps are byte-identical (`diff` empty): `evidence/06-before/*.txt` vs `evidence/06-after/*.txt`. The permanent test `canvas::tests::the_grognon_fixtures_keep_their_flat_layout` checks all 9 fixtures: every widget's drawn rect is `origin + pos`, size, and drawing changes nothing in the project.
GUI smoke: `target/debug/egui-rad-builder.exe` ran 8 s until killed by `timeout` (exit 124), no panic (`evidence/06-gui-smoke.txt`). It was not driven interactively.
Manual GUI check still advised (no interactive display here). Look at: (1) open `tests/fixtures/grognon/stage.json`: layout as before; (2) build a Horizontal, a Grid (columns 2) and a Group with `flow` on, put labels and buttons in them via the inspector Parent picker, and check they are laid out in order, that a click on the strip just outside a flow child selects it, and that Move up / Move down reorder the row or the grid cells; (3) toggle `flow`, Grid `striped` and `columns` and press Ctrl+Z once after each; (4) a Window child of a flow container opens as a floating egui window; (5) dock panels: a widget at (10, 10) in the Left panel now lies 8, 2 further in (content origin of the panel), as generated; (6) a disabled container with children: the children look disabled but can still be clicked.

Correction pass 1: re-ran `cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test && cargo build`: exit 0, lib 196 passed (3 new), other suites unchanged; output in `evidence/06-verification-correction-pass-1.txt`. The painted-output dump of the 5 grognon fixtures was repeated after the final edits (`evidence/06-after2/*.txt`): `diff` against `evidence/06-before/*.txt` is empty for all 5. Mutation check: with the old clamp and the old strips, `a_dragged_widget_stays_inside_its_dock_panel`, `a_child_at_the_edge_of_its_layout_is_selected_before_the_layout` and `the_first_child_of_a_flowed_layout_is_selectable` fail.

## Review Notes

Parent (before implementation): base `cb735ba7e37aa5c6d0e3127e30c4adc34b4e23b0`; pre-existing changes: only gps session state under `.work/` (owned by the gps scripts). Mode: delegate (implementer general-purpose, model opus, effort high); recovery passes used: 0.

Review rounds: 0 (implementer self-check only; no reviewer findings yet).

Acceptance Criteria:
- Canvas out of `RadBuilderApp`: new `src/canvas.rs` (`pub mod canvas`), `canvas::show(ctx, &mut Project, &mut Vec<WidgetId>, &CanvasOptions{grid_size, show_grid, edit_mode}) -> CanvasOutput{areas, drawn}`; no eframe or app state (ticket 10 can call it from `ctx.run`). Containers draw their children in their own body (Group frame, CollapsingHeader, ScrollBox, Window frame); the five Layout kinds and flow Group/CollapsingHeader/ScrollBox/Window use the real egui calls (`ui.horizontal`, `vertical`, `horizontal_wrapped`, `with_layout(right_to_left)`, `egui::Grid` with `end_row` from the shared `codegen::grid_rows`); absolute children are placed at `origin + pos - container.pos - inset` like the generated code; flow leaf sizing follows `has_default_size/width/height` (now `pub(crate)` in codegen). `drawn` has one rect per widget (own rect when absolute, the rect egui gave it in a flow).
- Edit mode: selection outline and four strips on every widget; absolute widgets keep drag and the resize handle; flow children get click-only strips (no drag, no handle). Preview mode: same drawing, no strips or handles (test `preview_mode_draws_the_same_rects_without_selection_handles`).
- Inspector: Parent picker (None or any container that is not the widget or a descendant: new `ops::parent_candidates`), Move up / Move down (new `ops::sibling_position` to disable at the ends), each one undo step via `undoable_edit` (none when nothing changes). `flow`, `striped`, `columns` were already in the inspector from ticket 05.
- Palette: the Layout section with the five kinds already existed (ticket 05); a test now checks it.
- Fixtures: see the diff evidence above.
- Carried forward from ticket 04: dock panel widgets are placed from `ui.min_rect().min` read at the top of the panel (same as `generated_ui`), also for the drop origin and the grid; tests `children_of_containers_in_a_dock_panel_lie_from_the_content_origin_of_the_panel` and `absolute_children_lie_where_the_generated_code_puts_them` compare with an independent `ui.min_rect().min` read in egui, and the flow test uses the expectations of `check_flow` of `tests/codegen_layout.rs` (same egui calls, same numbers), so designer = generated.

Changes beyond the file list, and why:
- `src/codegen.rs`: `has_default_*` made `pub(crate)`; new `grid_rows` (where a Grid ends rows, Window is no cell) shared by `flow_children` and the canvas. Generated output unchanged (snapshots pass).
- `src/history.rs`: `revision()` counter. `src/app.rs`: `update` now calls `run_frame(ctx)` (headless testable). A click that changes the project is released with no button down, so the old frame-level history logic never recorded it: a toggled checkbox (`flow`, `striped`, `enabled`, ...) was not undoable. `run_frame` now pushes the frame's start snapshot when the project changed, nothing was pending and the frame took no history step itself. Test `the_flow_toggle_striped_and_columns_edits_are_one_undo_step_each` fails without it (checked by mutation).
- The `edit_mode` flag in egui temp data is gone (it is `CanvasOptions::edit_mode`). The never-firing `resp.clicked()` of a `Sense::hover()` response on the canvas background was dropped.
- Existing app tests: the `widget()` helper now sets `flow = false` (children by x/y, as the codegen probe does); `every_layout_kind_...` test rewritten for laid-out children.

Deliberate deviations from the generated program (documented in the `canvas` module docs): an empty Layout kind in a flow draws its name (so it can be seen and selected); an absolute Window is a frame in its rect (a Window child of a flow is a real floating `egui::Window`, no `open` flag so it cannot be closed); a disabled container with children is not greyed as a whole, its children are, one by one (a disabled `Ui` registers no selection strips); ScrollBox border is painted around the scroll viewport instead of in a Frame (so content origin equals the generated one); Label placed absolutely keeps its centred drawing (unchanged on purpose, flat fixtures must not change), in a flow it is `ui.label` like the generated code.

Known limits: the 6 px strips of a flow child overlap the neighbours' edges in tight layouts (vertical spacing is 3 px); where a container's strips and a child's strips coincide (child at the very corner of a ScrollBox) the container wins; the outer half of the resize handle shares its area with the bottom and right strips (pre-existing; the inner half resizes). A container dragged on the canvas: its children follow one frame later (they are drawn inside it before the drag is applied), the container itself already lagged one frame before.

Parent review round 1: independent reviewer (fresh agent, opus, effort high; base cb735ba) reported:
- P2 `src/canvas.rs` selection strips: a container's strips are registered after its children's, and a flowed Layout kind's rect equals the union of its children, so edge children's strips are fully occluded (egui hit-test favours the later widget); e.g. a lone Label in a Vertical inside a Horizontal cannot be selected. Disposition: accepted, fix now with a test.
- P3 `src/canvas.rs` dock-panel drag clamp still uses the clip-rect size while the origin moved inside the margin. Disposition: accepted, fix now.
- P3 `src/codegen.rs:856-859` `lines.join(` with a raw line break literal. Disposition: accepted, restore "
".
- Unresolved question (dock-panel widgets now appear shifted by the panel margin in the designer): parent disposition: intended; the designer now matches generated code (fidelity goal of this session), no user decision needed.
Correction pass 1 of 1 started (same implementer, continued context).
Correction pass 1 of 1 done (same implementer):
- P2 fixed in `Canvas::chrome`: the hit zone of a container that places its children in a flow is no longer its rect but the rect united with the outer boundary of the strips of each of its children that lies inside it (Windows aside, as they float); the container's strips start there, so they lie outside the children's whatever the registration order, and nested layouts get bands 6 px apart (Label, Vertical, Horizontal). Nothing changes for widgets without flow children, so flat projects keep their strips. Tests: `a_child_at_the_edge_of_its_layout_is_selected_before_the_layout` ((a) a lone Label in a Vertical in a Horizontal is selected by its strip, the Vertical and the Horizontal by the bands outside it, the Horizontal also on its free right side, (c)), `the_first_child_of_a_flowed_layout_is_selectable` ((b), on the flow project). Side effect: the grab zone of such a container is shifted out by 6 px per nesting level of flow children that touch its edge, the outline stays on its rect.
- P3 fixed: dock-panel `bounds` is now `rect.max - origin`, so a dragged or resized widget stays inside the panel (test `a_dragged_widget_stays_inside_its_dock_panel`).
- P3 fixed: `lines.join("\n")` was restored in `flow_children` (an earlier Python edit of mine had put a real line break in the literal).

Parent re-review and acceptance: fresh reviewer (opus, effort high; base cb735ba, corrected diff) confirmed all round-1 findings resolved, the canvas free of eframe/app dependencies, and flat grognon paint dumps identical (no findings). Remaining gap, carried to the final report: no interactive GUI session was run (only an 8 s launch smoke test and headless tests); the user should open tests/fixtures/grognon/stage.json and a nested/flow project once. Parent re-ran the Verification Step: exit 0; lib 196, codegen_compiles 5, codegen_layout 1, format_v2 17, mcp_stdio 2, build OK (`.scratch/tests/2026-12-03__rad-builder-fidelity/06-parent-verify.txt`). Accepted. Correction passes used: 1 of 1. Requested/actual model: opus (heavy), effort high.

## Blockers / Challenges

- A disabled `Ui` registers the selection strips as non-interactive, so children inside a disabled container scope could not be selected; solved with per-child disabling (see above).
- egui paints the text of a Label in a `horizontal_wrapped` row from the start of the row (indent inside the galley), so text positions cannot tell two wrapped labels apart; the tests use the drawn rects there.
- Test clock: reusing one `egui::Context` with a restarted time panics in emath's history; tests keep one clock per context.
- `cargo doc` still reports unresolved links in the mcp module (`RadBuilderMcp`, `Editor`, `Workspace`), which are not from this ticket; the links of `canvas` resolve.
- No blockers.

## Commits

- b014fde feat: reusable canvas rendering nesting and flow, inspector parent and order controls (ticket 06)

## Time Spent

34m (ticket-start.js to ticket-complete.js)
