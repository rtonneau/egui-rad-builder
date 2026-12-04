# Ticket 06: box-selection

**Status:** ✅ Done

## Local Test Result

Ran from the repository root (outputs in `.scratch/tests/2026-12-04__canvas-ux/evidence/06-*.txt`):

- `cargo test`: exit 0. Library 281 passed (9 new box selection tests), codegen_compiles 5, codegen_layout 1, format_v2 18, mcp_stdio 4; 0 failed.
- `cargo clippy --all-targets -- -D warnings`: exit 0, no warnings.
- `cargo fmt --check`: exit 0.

New tests in `src/canvas.rs`: `box_selection_takes_the_widgets_wholly_inside_or_with_touching_every_one_it_meets` (pure rule: inside, touching, Shift base, undrawn widgets), `a_box_dragged_on_empty_canvas_selects_the_widgets_inside_it` (including a box from a Group's background), `with_alt_the_box_selects_every_widget_it_touches`, `with_shift_the_box_adds_to_the_selection_present_at_the_start`, `the_box_is_painted_and_selects_live_during_the_drag`, `a_click_on_empty_canvas_clears_the_selection_unless_shift_is_held`, `a_drag_on_a_strip_moves_the_widget_and_draws_no_box`, `a_box_in_a_dock_panel_selects_its_widgets`, `preview_mode_has_no_box_selection`. The existing canvas-edge, strip, handle and drop tests still pass.

## Review Notes

Checked against the Acceptance Criteria:

- Start: each panel (`Canvas::panel`) and the central panel register a `click_and_drag` sense (`Canvas::box_sense`) before anything else (before the canvas-edge strips in the central panel), so strips, handles, canvas-edge strips and interactive leaves win the egui hit test. The sense covers `ui.max_rect()` minus the panel resize grab radius, so it does not steal the dock panels' resize lines. Container bodies have no sense of their own, so a press on a container's background reaches it; in edit mode a ScrollBox no longer scrolls by dragging its content (`ScrollSource { drag: !edit_mode }`), so a box can start there too. Floating Windows are their own layer and keep their own drag (window move).
- Selection: `box_selection` (pure, `pub` in `canvas`) uses the `drawn` rects (screen coordinates, so children of a floating Window count by their drawn rects): wholly inside, or with Alt intersecting; Shift adds to the selection saved when the drag began. It is applied every frame of the drag (live) and on release, after all panels are drawn (`Canvas::box_select` at the end of `show`). The box is clipped to the panel it started in.
- Paint: translucent fill plus a `BOX_SELECT` outline on an `Order::Foreground` layer painter, over the widgets.
- Click without a drag on the sense clears the selection unless Shift is held.
- Preview mode registers no sense and drops any gesture state.
- Removed the dead `widgets_in_rect` and the unused `drag_select_start` field from `src/app.rs`.
- README: the usage step and the Shortcuts table document box selection, Alt, Shift and click-to-clear.

Remaining gaps: a child of a ScrollBox scrolled out of view still counts by its unclipped drawn rect; a press on a selectable Label starts text selection rather than a box (egui senses drags on selectable labels), which matches "not on an interactive leaf".

Parent acceptance (base 57423b8d441c19b84e8c0bec400a6977bd3db6e4): no independent reviewer. The change is GUI-only selection state in `canvas.rs`, with no persisted-format or API change, and it is registered before the existing strips and handles, so their hit priority stays as tested. The implementer's evidence shows test, clippy and fmt passing, with 9 new tests. Known gaps accepted as documented: a scrolled-out ScrollBox child counts by its unclipped rect; a selectable Label starts text selection; a floating Window body still drags. Accepted.

## Blockers / Challenges

None

## Commits

- 72abd94 feat: box selection with Alt touching and Shift add (ticket 06)

## Time Spent

7m (ticket-start.js to ticket-complete.js)
