# Ticket 02: grid-and-snap

**Status:** ✅ Done

## Local Test Result

`cargo test` (output in .scratch/tests/2026-12-04__canvas-ux/evidence/02-cargo-test.txt): lib 255 passed, 0 failed; integration suites 5, 1, 17, 4 passed. Includes the new `a_slow_drag_of_one_point_per_frame_moves_a_widget_on_a_grid_of_ten` (24 px at 1 px/frame, grid 10 -> x=120; Alt or snap off -> 124) and `a_drag_gesture_snaps_the_start_plus_the_total_and_stays_inside_the_area`. `cargo clippy --all-targets` clean.

## Review Notes

- Grid default 8: `CanvasOptions::default` and `RadBuilderApp::default`.
- `snap_to_grid` (default true) in `CanvasOptions` and the app; Settings -> "Snap to grid" checkbox, independent of View -> Show Grid.
- Grid lines: stroke is `from_white_alpha(10)`; `draw_grid` returns early under `MIN_GRID_LINE_SPACING` (4 px).
- Drag: new `DragGesture { start, total }` (canvas.rs) kept in egui temp memory keyed by widget id, cleared at drag start/stop. `target(grid, max)` = clamp(snap(start + total)). `total` is the pointer's offset from `press_origin` (so the pixels egui swallows before a drag starts count; fallback: summed deltas). Reusable for tickets 05/06.
- Alt skips snapping; `snap_to_grid` false skips it. `snap_pos_with_grid` now returns the point for grid <= 0.
- App `snap_pos` (palette drop, area picker) honours the setting; arrow nudge steps by the grid when snapping, 1 px otherwise (nudge itself does not round the position).
- Existing app tests that relied on grid 1 now set `grid_size: 1.0, snap_to_grid: false` explicitly; the area-picker test sets grid 10 and snap on.
- Not done: Alt-skip is tested via the headless run's modifiers; no manual GUI check.

Parent acceptance (base c0fdec181d1db58a5bfebf65c0d0019da96fc49f): no independent reviewer, because the change is localized to drag arithmetic and grid drawing and has no persisted-state or API change. The parent read the diff: `DragGesture` uses start + offset from press origin, then snap, then clamp; Alt and snap-off skip the snap; the grid is skipped under 4 px with faint lines; the default is 8. Tests pass per implementer evidence. Accepted.

## Blockers / Challenges

egui swallows the first few points of a drag, so summing `drag_delta` gave 118 instead of 124 for a 24 px drag; fixed by measuring from `press_origin`.

## Commits

- a49ec41 feat: grid default 8, separate snap toggle, drag snaps total offset (ticket 02)

## Time Spent

5m (ticket-start.js to ticket-complete.js)
