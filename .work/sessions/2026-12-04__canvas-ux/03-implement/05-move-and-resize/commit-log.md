# Ticket 05: move-and-resize

**Status:** ✅ Done

## Local Test Result

Evidence is in `.scratch/tests/2026-12-04__canvas-ux/evidence/` (`05-cargo-test.txt`, `05-clippy.txt`, `05-fmt.txt`).

- `cargo test`: exit 0. Lib 268 passed (7 new); codegen_compiles 5, codegen_layout 1, format_v2 18, mcp_stdio 4 passed; 0 failed.
- New tests, all ok:
  - `canvas::tests::dragging_a_selected_widget_moves_the_selection_by_one_snapped_offset`: group move on a grid of 8. A selected Group and its selected child move once. A `lock_position` member stays put, and so does an unselected widget. The group stops where a member would leave the canvas. Dragging an unselected widget moves it alone. A group drag reports no drop.
  - `canvas::tests::lock_position_keeps_a_widget_selectable_but_not_dragged`: a click selects it, a drag changes nothing and reports no `WidgetDrag`, and its handles still resize it. A flow child with `lock_position` still reports its drop.
  - `canvas::tests::lock_size_hides_the_handles_and_a_flow_child_has_none`: a drag where the handle would be moves the widget by its strip.
  - `canvas::tests::an_edge_handle_changes_one_axis_and_the_size_snaps_to_the_grid`: Right, Top, and Left with Alt held (no snapping).
  - `canvas::tests::shift_resizes_about_the_centre_and_keep_aspect_keeps_the_ratio`: Shift plus the Right handle; `keep_aspect` with the corner (the dominant axis) and the Bottom edge (the other axis is adjusted about its centre).
  - `canvas::tests::a_resize_keeps_the_minimum_and_stays_inside_the_area`: tests the pure `resize_rect` (minimum, bounds, symmetric bounds, aspect with bounds, grid).
  - `app::tests::a_group_move_and_a_handle_resize_are_one_undo_step_each`: through `run_frame`.
- Changed test: `canvas::tests::an_absolute_widget_is_dragged_by_its_strips_and_resized_by_its_handle`. An unselected widget now has no handles, and the selected widget is resized from `ResizeHandle::BottomRight` (8 handles drawn).
- `cargo clippy --all-targets -- -D warnings`: exit 0.
- `cargo fmt --check`: exit 0, after `cargo fmt`.

## Review Notes

Checked against the Acceptance Criteria:

- Group move (`canvas::GroupMove`, built in `Canvas::group_move`):
  - When the grabbed widget is selected, the movers are the selected widgets that are placed by x/y and have no `lock_position`, reduced with `ops::outermost`. A selected widget inside a selected container therefore moves once, through `ops::translate_descendants`. When the grabbed widget is not selected, it moves alone.
  - The offset is `DragGesture::target(...) - start` of the grabbed widget (snap of start + total press offset, clamped as before), then cut so that no member leaves its area further than it already was. The area rooms come from `Canvas::area_bounds`: canvas size, panels as drawn, and last frame's values kept in ctx temp data.
  - The whole selection moves by one rigid offset. It stops when any member reaches an area edge.
- `lock_position`: the strips of an absolutely placed locked widget still sense clicks, so they select it. A drag does nothing, reports no `WidgetDrag` (so no drop or re-parent) and shows no Grab cursor. A flow child is not affected, so it can still be re-dropped.
- Handles: there are 8 (`ResizeHandle::ALL`), shown only for a selected, absolutely placed widget without `lock_size`, in edit mode. They sit on the middle line of the strips (`rect.expand(STRIP_WIDTH / 2)`), with a 10×10 hit area and an 8×8 drawn square. They are registered after the strips, so they win the hit test. Each has a matching resize cursor (NwSe, NeSw, Horizontal, Vertical). The old 12 px corner handle, which was drawn on every absolute widget, is gone.
- `resize_rect(start, handle, offset, ResizeModifiers { symmetric, grid }, keep_aspect, min, bounds)` is pure:
  - It starts from the start rect plus the total press offset, and the size snaps to the grid, which is off with Alt or when snapping is off.
  - With `keep_aspect`, a corner follows the axis that changed more, and an edge adjusts the other axis about its centre.
  - The rect stays inside the area. A widget that already crosses it can shrink but cannot grow further.
  - The minimum is `MIN_WIDGET_SIZE` (20×16, as before).
- Shift held while dragging a handle resizes symmetrically about the centre.
- Undo: the `run_frame` pending snapshot batches each gesture into one step. The app test checks this for a group move and for a resize.
- MCP descriptions of `lock_size`, `lock_position` and `keep_aspect` (src/mcp/mod.rs), the `WidgetProps` doc comments (src/widget/mod.rs) and the README props table now describe the GUI effect. They state that it is GUI-only (MCP and inspector edits ignore the flags, as does codegen). README Basic Workflow step 3 mentions group move, the 8 handles, Alt and Shift. `fill_*` stay "stored only" (ticket 07).

Design choices to confirm at acceptance:

- A drag that moves more than one widget is a pure move: either a group, or a widget carried by a selected container around it. It reports no `WidgetDrag`, so release does not re-parent anything. Without this, the stale start-of-drag rects that `drag_widget` uses could un-nest a child carried with its selected container, or nest a member into another moving member. Dragging one widget alone still nests and un-nests as before.
- A resize from the left or top handle changes the container's pos but does not move its descendants (ADR 0001 covers moves, and children keep canvas coordinates).
- When the grabbed widget already lies outside its area, its own clamp still pulls it inside, as before this ticket, and the group follows by the same offset.

Outside the ticket's file list: `src/mcp/mod.rs`, `src/widget/mod.rs` (doc comments only) and `README.md`, as the parent asked. `src/ops.rs` was not changed: `outermost` and `translate_descendants` were enough.

### Independent review (round 1, base 8d517488f8006b018419ff41e95b86ee6687260e)

Fresh reviewer (opus/high): 1 P2, 1 P3, plus design notes.
- **P2** `src/canvas.rs:1351-1394`: a selected widget's handles are registered inside its own `chrome()`, so a later widget's strips (a neighbour with higher z, or the parent container) win the hit test over them. **Disposition:** accept; register the handles in a final pass after all chrome, plus a test with neighbour buttons 8 px apart.
- **P3** `src/canvas.rs:1386-1388`: a flow container's handles sit on its first child's strips. **Disposition:** accept; place them off the children's zones (around `grab`), plus a test.
- **Design** (parent decision): `lock_position` must also pin `pos` during a resize. Keep only the Right, Bottom and BottomRight handles and ignore Shift-centre for such widgets.
- **Trivial:** stale doc comment at `canvas.rs:1166`. Fix it.
- Accepted as documented: a group drag is move-only (no re-nesting), left/top container resize leaves children in place (ADR 0001), and the grabbed widget's clamp applies to the group.

Correction pass 1 (the one recovery allowance) was sent to the implementer.

#### Correction pass 1 results (implementer)

- **P2, fixed.** `chrome()` no longer registers handles. It pushes a `PendingHandles { index, around, bounds, clip }` for each selected x/y widget without `lock_size`.
  - The new `Canvas::resize_handles(ui)` registers and draws them after all the chrome of a panel. It is called at the end of `panel()` (dock panels) and after `draw_roots` in the central panel.
  - The handles are sorted by nesting depth, outer first, so a child's handles win over its container's and siblings keep their draw order.
  - The hit and paint rects are clipped to the clip rect of the `Ui` the widget was drawn in, so a child of a scroll box keeps its clip.
  - Test `the_handles_of_a_selected_widget_win_over_the_strips_drawn_after_it` covers two cases. First, two buttons 8 px apart with the lower-z one selected: its Right handle resizes it, and the neighbour does not move. Second, a selected child near the right edge of its x/y Group: its Right handle resizes it, and the Group is unchanged. With the handles temporarily re-registered inside `chrome()`, this test fails.
- **P3, fixed.** Handles lie around `grab`, the zone that includes the children's strips (for any other widget it is the widget's rect).
  - Test `the_handles_of_a_flow_container_stay_off_its_children`: a selected Horizontal as high as its labels; a click on the left strip of its first child, at mid-height, selects the child and changes nothing. With the handles temporarily placed around the body rect, this test fails.
- **Parent decision, done.** `lock_position` keeps `pos` during a resize. Only the Right, Bottom and BottomRight handles are shown (`ResizeHandle::keeps_origin`).
  - `ResizeModifiers` gained `pinned`. In `resize_rect` it anchors both axes at the low side, ignores Shift, and makes `keep_aspect` on an edge handle grow the other axis down/right instead of about its centre.
  - Tests:
    - `lock_position_keeps_the_corner_of_a_resized_widget`: only those 3 handles are drawn; Shift plus the Right handle with `keep_aspect` keeps pos (96, 96) and gives 144×48.
    - `a_resize_keeps_the_minimum_and_stays_inside_the_area`: pure pinned cases added.
  - The MCP `lock_position` description, the `WidgetProps` doc comment and the README props table now say this. `.work/GLOSSARY.md` (Lock) was not touched; it is the parent's to update if wanted.
- **Trivial, fixed.** The `chrome()` doc comment now says that selected x/y widgets get resize handles, registered later by `resize_handles`.
- Verification (evidence `05-cargo-test-pass1.txt`, `05-clippy-pass1.txt`, `05-fmt-pass1.txt`):
  - `cargo test`: exit 0. Lib 271 passed (3 new in this pass); codegen_compiles 5, codegen_layout 1, format_v2 18, mcp_stdio 4.
  - `cargo clippy --all-targets -- -D warnings`: exit 0.
  - `cargo fmt --check`: exit 0.

### Independent re-review (round 2, fresh reviewer, same base)

The round 1 P2, P3, `lock_position` decision and doc comment are fixed. Two new P3 findings:
- **P3** `src/canvas.rs:1393-1397`, `1451-1466`, `1147-1163`: `PendingHandles` doesn't keep the layer. The handles of an x/y child inside a floating `egui::Window` are registered and painted on the panel's background layer, so the Window's area covers them: they are hidden and inert. This is a regression from pass 1. Fix: flush the handles inside the `floating_window` show closure, plus a test.
- **P3** `src/canvas.rs:207-212`, `1456-1458`: a flow container's handles still cover the outer 2 px of its children's strips. Fix: centre them so the hit rect stays outside `around`, and move the test press to `child.min.x - 5`.

The one recovery allowance is used up, so the parent asked the user whether to allow a second correction pass.

#### Correction pass 2 results (implementer)

- **P3 (floating Window layer), fixed.** `floating_window` sets the outer `pending_handles` aside before `window.show`. It calls `self.resize_handles(ui)` at the end of the show closure, on the Window's own layer and after the strips of its contents, then puts the outer list back. A collapsed window draws no contents, so it has no handles to flush.
  - Test `the_handles_of_a_child_of_a_floating_window_resize_it`: a Window with `flow` false, in a Vertical so that it floats, holds an x/y Button that is selected. Its 8 handles are drawn, and its Right handle widens it by 16 with pos unchanged.
  - With pass 1's code restored (no set-aside and no flush), this test fails.
- **P3 (flow container handles over child strips), fixed.** New `HANDLE_HIT` (= `HANDLE_SIZE` + 2 = 10) and `ResizeHandle::center_outside(zone)`, which centres a handle at `HANDLE_HIT / 2` outside the zone. When `around != rect` (`PendingHandles::outside`, a container whose zone holds its children's strips), the whole hit square lies outside `around`. Every other widget keeps the handles on the middle line of its strips.
  - Test `the_handles_of_a_flow_container_stay_off_its_children` now presses at three points: `child.min.x - 5` on the left strip at mid-height, and `child.min.x - 5` on the top and bottom strips near the row's corners. Each click selects the child and leaves the project unchanged.
  - The test also checks that no handle's hit square overlaps the child's zone, and that the row's Right handle still resizes it (400 → 416, pos unchanged).
  - With `outside` forced to false, this test fails.
- Verification (evidence `05-cargo-test-pass2.txt`, `05-clippy-pass2.txt`, `05-fmt-pass2.txt`):
  - `cargo test`: exit 0. Lib 272 passed (1 new test plus 1 extended); codegen_compiles 5, codegen_layout 1, format_v2 18, mcp_stdio 4.
  - `cargo clippy --all-targets -- -D warnings`: exit 0.
  - `cargo fmt --check`: exit 0.

### Parent acceptance

Correction pass 2 was approved by the user. Both round 2 P3s are fixed in narrow, test-backed changes: the floating Window flushes its own handles on its own layer (`take`, then `resize_handles` in the show closure, then restore), and flow-container handles are moved outside the child zone. The parent reran `cargo test` with every suite passing (272 lib tests) and checked the `floating_window` change directly. No third review: the remaining diff is two local fixes that the parent assessed directly, each with a test that fails without it. Accepted.

## Blockers / Challenges

- First app-level test run: the fixture's Label 5 (x 600, width 140) already crossed the 700 px canvas, so the grabbed widget's clamp pulled the whole group left by 40. This is intended behaviour. The test now widens the canvas.
- A test pressing the middle of a selected widget's top strip hit the Top resize handle. Tests that drag selected widgets now press the strip 20 px from its left end (`strip_point`).
- Otherwise none.

## Commits

- 80df4dc feat: group move, 8 resize handles, Shift centre resize, locks and keep aspect (ticket 05)

## Time Spent

42m (ticket-start.js to ticket-complete.js)
