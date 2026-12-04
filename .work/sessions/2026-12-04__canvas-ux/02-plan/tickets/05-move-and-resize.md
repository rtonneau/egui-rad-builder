# Ticket 05: move-and-resize

**Model:** heavy
**Effort:** high

**Acceptance Criteria:**
- [ ] Dragging a selected absolutely placed widget moves every selected absolutely placed widget by the same snapped offset. Widgets with `lock_position` stay put, and descendants of a selected container are moved once.
- [ ] A widget with `lock_position` cannot be dragged by its strips: they still select it and a drag does nothing. A flow child can still be re-dropped.
- [ ] A selected absolutely placed widget without `lock_size` shows 8 handles (4 corners, 4 edge midpoints). Edge handles change one axis, with resize cursors.
- [ ] The resize uses start rect + total offset. Size snaps to the grid (unless Alt is held or snap is off), keeps the minimum size and stays inside the Canvas/panel.
- [ ] Shift-drag resizes symmetrically about the widget's centre.
- [ ] With `keep_aspect`, the ratio is kept (edge handles adjust the other axis).
- [ ] The whole gesture is one undo step.
- [ ] Tests cover group move, the locks, an edge handle, Shift symmetric resize and keep_aspect.

**Files to Touch:**
- `src/canvas.rs`
- `src/app.rs`
- `src/ops.rs`

**Verification Step:**

Run:
```bash
cargo test
```

Expected:
All tests pass, including the new move/resize tests.

**Notes:**

The new rect is a pure function: `resize_rect(start, handle, offset, modifiers, keep_aspect, min, bounds)`. Unit-test it directly. Handles appear only on selected widgets, to cut clutter.
