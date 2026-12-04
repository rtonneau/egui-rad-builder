# Ticket 04: canvas-edge-and-size

**Status:** ✅ Done

## Local Test Result

Evidence is in `.scratch/tests/2026-12-04__canvas-ux/evidence/` (`04-cargo-test.txt`, `04-clippy.txt`, `04-fmt.txt`).

- `cargo test`: exit 0. Lib 261 passed (6 new); codegen_compiles 5, codegen_layout 1, format_v2 18, mcp_stdio 4 passed; 0 failed.
- New tests, all ok:
  - `canvas::tests::a_canvas_edge_resize_snaps_the_dragged_side_and_keeps_the_minimum` (pure `CanvasEdge::resize` and `fitted_canvas_size`)
  - `canvas::tests::dragging_the_canvas_edges_and_corner_resizes_the_canvas` (right, bottom, corner; snap, Alt, snap off, 100×100 minimum, no edges in preview mode)
  - `canvas::tests::a_widget_flush_with_the_canvas_edge_keeps_its_strips_over_the_edge`
  - `canvas::tests::the_canvas_edge_is_drawn_with_its_size_and_widgets_outside_it_are_outlined` (edit and preview mode; selected-and-outside; `canvas_edge: false`)
  - `app::tests::dragging_the_canvas_corner_resizes_it_snapped_in_one_undo_step` (through `run_frame`)
  - `app::tests::fit_canvas_to_view_sizes_the_canvas_to_the_central_panel_in_one_undo_step` (clicks View → Fit canvas to view)
- `cargo clippy --all-targets -- -D warnings`: exit 0.
- `cargo fmt --check`: exit 0.

## Review Notes

Checked against the Acceptance Criteria:

- Border, dimming and `W × H` label: `canvas::show` draws the border (1 px, outside the rect) and dims the central panel around the Canvas (four pieces of the panel clip rect). It writes the size label in the bottom-right corner inside the Canvas, over the widgets. All of this happens in edit and preview mode. A new `CanvasOptions::canvas_edge` (default true) controls it, and `render.rs` sets it to false so that `render_png` output is unchanged.
- Edge drag:
  - In edit mode, strips just outside the right and bottom edges (`CANVAS_STRIP_WIDTH` = 10) and a 10×10 handle at the corner resize `project.canvas_size`.
  - The resize follows the ticket 02 `DragGesture` pattern: the start size as a point, the total offset from the press origin, snapping unless Alt is held or snap is off, then a 100×100 minimum (`CanvasEdge::resize`).
  - The edges are processed before the widgets are drawn, so the same frame draws the new size.
  - The run_frame pending-snapshot mechanism already batches the drag into one undo step, the same way as widget drags. The app test checks this.
- Hit priority: the canvas strips are registered before the widget strips and are wider (10 vs 6), so a widget flush with the edge keeps its strips and resize handle. The outer 4 px of the edge still resize the Canvas.
  - The canvas strips sense click+drag, not drag only. With drag only, egui's hit test gives a press on the canvas strip to a nearby click+drag widget strip that the canvas strip contains, so the edge could not be grabbed next to a flush widget. A test caught this.
- Out-of-Canvas widgets: widgets are never moved or deleted when the Canvas shrinks. When a drawn rect does not lie inside the Canvas, an unselected widget gets an orange 1.5 px outline instead of the grey one. A selected widget keeps its blue outline and gets an orange outline 3 px outside it.
- Fit canvas to view: `CanvasOutput::view` reports the central panel's content rect (`ui.max_rect()`), and the app keeps it in `canvas_view`. View → Fit canvas to view sets `canvas_size` to its floored size (minimum 100) through `undoable_edit`, as one undo step.
  - Changed after testing: I first set a status message on success. The status line above the menu bar shrinks the central panel right after the fit, so the fitted Canvas overflowed while the message was shown. The message is gone.

Outside the ticket's file list:

- `src/render.rs`: one option line (`canvas_edge: false`).
- `src/app.rs`: the ticket 03 test `the_flow_toggle_striped_and_columns_edits_are_one_undo_step_each` had a `clippy::type_complexity` error under `--all-targets`. It is fixed with a local `type Flag` alias, test code only.

Not done: README line 66 still says the canvas size is changed in the Settings menu. It does not mention the edge drag or Fit canvas to view.

Parent acceptance (base 913d4a42296e1a5e95368d36652fb05cfd4a5a1e): no independent reviewer. The change is GUI-only canvas drawing and interaction plus one render option that keeps `render_png` output unchanged, with no persisted-format or API change. The parent inspected the scope and the render diff; the implementer's evidence shows test, clippy and fmt passing. The parent also updated README Basic Workflow step 4, the gap the implementer reported. Accepted.

## Blockers / Challenges

- egui's hit test gave presses next to a flush widget to the widget strip; fixed by having the canvas strips sense clicks too (see Review Notes).
- The success status message shrank the view right after Fit; removed.
- `cargo clippy --all-targets -- -D warnings` failed on a ticket 03 test; fixed (see Review Notes).

## Commits

- d712d52 feat: visible canvas edge, drag to resize, fit canvas to view (ticket 04)

## Time Spent

10m (ticket-start.js to ticket-complete.js)
