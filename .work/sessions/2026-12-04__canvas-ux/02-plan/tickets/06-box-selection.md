# Ticket 06: box-selection

**Model:** heavy
**Effort:** medium

**Acceptance Criteria:**
- [ ] In edit mode, a drag starting on empty Canvas, an empty panel area or a container's background (not on a strip, handle or interactive leaf) draws a translucent selection box.
- [ ] On release (and live during the drag), the selection becomes the widgets whose drawn rect lies fully inside the box. With Alt held, it is the widgets whose rect intersects the box. With Shift held, they are added to the selection present at the start.
- [ ] A click on empty Canvas without a drag clears the selection, unless Shift is held.
- [ ] Preview mode has no box selection.
- [ ] Tests cover the inside rule, the Alt touching rule, Shift add and click-to-clear.

**Files to Touch:**
- `src/canvas.rs`
- `src/app.rs`

**Verification Step:**

Run:
```bash
cargo test
```

Expected:
All tests pass, including the box selection tests.

**Notes:**

Use the `drawn` rects of `CanvasOutput` (screen coordinates), and remove or replace the dead `widgets_in_rect`. Register the background sense before the widgets so strips and handles win the hit test.
