# Ticket 07: fill

**Status:** ✅ Done

## Local Test Result

Ran from the repository root `cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --check` (output in `.scratch/tests/2026-12-04__canvas-ux/evidence/07-verify.log`): exit 0.

- `cargo test`: library 293 passed, codegen_compiles 6, codegen_layout 1, format_v2 18, mcp_stdio 5; 0 failed.
- `cargo clippy --all-targets -- -D warnings`: no warnings.
- `cargo fmt --check`: clean.

New tests:
- `src/canvas.rs`: `a_filled_widget_reaches_the_far_edge_of_the_content_of_its_parent` (roots, Group, filled Group with filled child, CollapsingHeader, ScrollBox, Window; every drawn rect equals `Project::effective_rects`; stored size kept), `a_filled_root_of_a_dock_panel_reaches_the_edge_of_the_panel`, `a_filled_widget_in_a_flow_takes_the_room_left`, `the_resize_handles_of_a_filled_axis_are_hidden` (8 / 2 / 2 / 0 handles; keep_aspect ignored when filled), `a_filled_row_ends_at_the_canvas_edge_as_the_generated_one_ends_at_the_window`.
- `src/codegen.rs`: `fill_project_matches_snapshot` (new `src/codegen_snapshots/fill_single_file.txt`; the existing snapshots are unchanged), `a_filled_axis_is_sized_by_the_room_left`, `without_fill_no_room_is_read`.
- `src/ops.rs`: `fit_to_parent_takes_the_content_of_the_parent_and_moves_the_children_along`, `fit_to_parent_is_refused_for_flow_children_and_unknown_panels`.
- `src/app.rs`: `fit_to_parent_of_the_inspector_is_one_undo_step_and_refused_in_a_flow`.
- `src/render.rs`: `a_filled_widget_is_cropped_to_the_rect_the_canvas_gives_it`.
- `tests/codegen_compiles.rs`: a `fill` case (`support::fill_project`: every kind filled both ways as a root and in a Vertical, filled children by x/y in Group, ScrollBox, CollapsingHeader and Window, a filled Button after a Label in a Horizontal, filled roots of the left and top panels) compiles in all three formats; `the_fill_fixture_reaches_every_fill_path`.
- `tests/codegen_layout.rs`: a `fill` probe runs the generated code on a 1000 wide window: a filled root row ends at the right edge of the central panel (984 - 150 = 834 points right of a fixed row), a filled row in a 300 wide Vertical at 350, a filled row placed in a Group at the inner edge of its frame (343); all within 1 point.
- `tests/mcp_stdio.rs`: `validates_and_renders_a_filled_widget_over_stdio` (add_widgets with a filled root wider than the canvas and a filled child wider than its Group: valid, no warnings; render_png cropped to the filled root is 600 x 60; clearing the flag brings back the outside-the-canvas warning).

## Review Notes

Checked against the Acceptance Criteria:

- Placed by x/y: `Widget::filled_size(room)` is the one rule; the canvas passes `far - pos` with `far` the parent's `content_rect().max` (new `WidgetKind::content_end_inset`: Group and Window 7, ScrollBox 4) or, for a root, the Canvas size or the room of the dock panel read at its top (`AreaGeometry::room`). `Project::effective_rects` applies the same rule to the model and is used by `layout_warnings` (validate_project) and Fit to parent; the canvas test asserts the drawn rects equal it. render_png crops to the canvas's drawn rect, so it gets the same rect.
- In a flow: the canvas and the generated code both use `ui.available_size()` / `ui.available_width()` at the child.
- Resize handles of a filled axis are hidden (`ResizeHandle::changes_filled_axis`); corner handles disappear with either axis; keep_aspect does not apply to a filled widget.
- Codegen: a parent with a filled child placed by x/y reads `let available = ui.available_size();` once at the top of its content and the child's size is `(available.x - x).max(0.0)`; bodies use `ui.available_width()/height()`. Projects without Fill generate exactly as before (all existing snapshots unchanged, `without_fill_no_room_is_read`). The generated fill project compiles, and the runtime probe matches the designer within 1 point.
- Fit to parent: `ops::fit_to_parent` (pos = parent content origin, size = content size, descendants moved along, outermost first); inspector Layout block button and Align menu item, one undo step (no step when nothing changed); refused with a status message for a child of a flow container and for a root of a dock panel whose room is not known yet.
- MCP fill_width/fill_height descriptions and README now describe the real behaviour and Fit to parent; the module docs of `codegen.rs` and `canvas.rs` describe Fill.

Remaining gaps: a filled Window's generated `default_size` is the room it starts with; egui keeps the window's own size after that, so it does not follow later window resizes. Fill of a Separator does not change its orientation in the generated code (the stored aspect still decides). The content of a Window in the designer is approximated by its fixed insets, so a child filled inside a Window can differ from the runtime by a few points if the title row height differs.

### Independent review (round 1, base 1872f6c0935a3fe790eee774d3e859e1c41ebed2)

Fresh reviewer (opus/high): 2 P2, 1 P3, 1 P3 docs. Parent dispositions: all accepted.
- **P2** `canvas.rs:1088`, `project.rs:480` vs `codegen.rs:351`: a filled child of a container that is itself in a flow (Group with flow=false, ScrollBox, CollapsingHeader) ends at the stored content edge on the canvas, but at the flow's remaining width in the generated code. **Fix:** cap the generated `available` at the container's stored content size where the designer uses it, plus a canvas-vs-codegen case (Vertical → Group flow=false → filled Label).
- **P2** `canvas.rs:1748`, `1753`, `ops.rs:478`: group move and drop clamp with the stored size, so a filled widget jumps. **Fix:** clamp a filled axis with the drawn/filled size (or the minimum), in both the move and `clamp_pos`, plus a test (fill_width, x=650, stored width 120, vertical drag keeps x=650).
- **P3** `canvas.rs:2297` vs `codegen.rs:1229`: a filled Separator's direction differs between the designer and the generated code. **Fix:** both decide on the stored size.
- **P3 docs** `mcp/mod.rs:397-398`, `README.md:108`: they overstate Fill for Layout kinds and CollapsingHeader in a flow, and for `validate_project` of dock panel roots. **Fix:** make the wording match the behaviour.

Correction pass 1 was sent to the implementer.

### Correction pass 1 (implementer)

All four findings fixed:
- **P2 container in a flow:** `codegen.rs` `content_available_line`: a container that is itself a child in a flow and holds filled children placed by x/y reads `let available = egui::vec2(CW, CH);`, its stored content size (`Widget::content_rect`) on an axis it does not fill, and `ui.available_width()` / `ui.available_height()` on an axis it fills. That is the edge the canvas ends the child at (`draw_children`: the content rect of the container as drawn). A container placed by x/y, and every project without such a case, generates as before (all snapshots unchanged). New canvas test `a_filled_child_of_a_container_in_a_flow_ends_at_the_content_edge_of_the_container` and a new "FG" case in the `fill` probe of `tests/codegen_layout.rs` (Vertical 600 wide, then a Group with flow off 300 wide, then a filled row). Both end at 343, 193 points right of the fixed row; without the fix the generated room would be what the Vertical has left, so the row would end near its edge (by reading of egui, not run). `support::fill_project` gains a Group with flow off and a filled ScrollBox in the Vertical, each with filled children, and `the_fill_fixture_reaches_every_fill_path` checks both forms of the line, so they are compiled.
- **P2 move and drop clamp:** a filled axis now counts at `MIN_WIDGET_SIZE` (20 x 16) when a widget is kept inside its area: `Canvas::group_move` (grabbed size and members) and `ops::drop_widget` (`clamp_pos` of `w.filled_size(MIN_WIDGET_SIZE)`). New tests `canvas::a_filled_widget_is_kept_inside_by_its_drawn_size_when_it_is_moved` (fill_width at x = 648 with stored width 120 on the 700 wide canvas: a vertical drag of 48 keeps x = 648, on the grid of 8) and `ops::a_drop_keeps_a_filled_axis_inside_by_its_minimum_size_not_its_stored_one` (x = 650 stays at 650; a far drop stops at 700 - 20).
- **P3 Separator:** the canvas decides the direction of a placed Separator on its stored size (`leaf` takes `stored_size`), as the generated code does; the comments on both sides say Fill does not turn it.
- **P3 docs:** the MCP `fill_width` / `fill_height` descriptions and README now say that in a flow only kinds egui can size there stretch (Button, ImageTextButton, TextEdit, Password, TextArea, Code, Slider, AngleSelector, ProgressBar, ComboBox, Image, Tree, Placeholder, Group, ScrollBox, Window), and that Layout kinds, CollapsingHeader and the other kinds keep their natural size. They also say that `validate_project` checks a root of a dock panel at its stored size. The module docs of `codegen.rs` describe the room of a container in a flow.

Verification: `target/tmp/codegen_compiles` removed first, so the compile check built fresh (26.8 s). Then `cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --check` exited 0: library 296, codegen_compiles 6, codegen_layout 1, format_v2 18, mcp_stdio 5, 0 failed; clippy clean; fmt clean. Output in `.scratch/tests/2026-12-04__canvas-ux/evidence/07-verify-pass1.log`.

### Re-review (round 2, fresh reviewer, same base) and parent acceptance

A fresh reviewer (opus/medium) found all 4 round-1 findings fixed: no findings and no regressions (no snapshot change, `available` correctly scoped). The parent reran `cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --check`: exit 0, 296 lib tests plus codegen_compiles 6, codegen_layout 1, format_v2 18 and mcp_stdio 5 passing (`.scratch/tests/2026-12-04__canvas-ux/07-parent-verify.txt`). Known gaps accepted as documented: a filled Window follows only its initial size at run time, and a child filled inside a Window is approximate by its frame inset. Accepted.

## Blockers / Challenges

None blocking. Line endings differ by file (CRLF and LF); edits were made with a helper that keeps each file's endings, and `git diff --stat` shows only the intended lines. The first `fill_project` fixture left the root containers in flow (the default), so it did not reach the placed-child path; fixed by setting `flow = false` on them, which the reach test now guards.

## Commits

- 5392bad feat: fill width/height on canvas, render and codegen; fit to parent (ticket 07)

## Time Spent

50m (ticket-start.js to ticket-complete.js)
