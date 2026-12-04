# Ticket 04: canvas-edge-and-size

**Model:** heavy
**Effort:** high

**Acceptance Criteria:**
- [ ] The Canvas border is drawn, the central-panel area outside it is dimmed, and a `W × H` label sits at its bottom-right corner (edit and preview mode).
- [ ] Dragging the right edge, the bottom edge or the corner handle resizes `project.canvas_size`. The size snaps to the grid (unless Alt is held or snap is off), has a minimum of 100×100, and the whole drag is one undo step.
- [ ] Widgets whose rect extends outside the Canvas are kept and drawn with a warning (orange) outline.
- [ ] View → Fit canvas to view sets `canvas_size` to the visible central panel size, as one undo step.
- [ ] Headless tests cover the edge drag and Fit canvas to view.

**Files to Touch:**
- `src/canvas.rs`
- `src/app.rs`

**Verification Step:**

Run:
```bash
cargo test
```

Expected:
All tests pass, including the canvas resize tests.

**Notes:**

`CanvasOutput` can report the central panel rect for Fit canvas to view. Undo batching follows the existing interactive-transaction pattern used for widget drags.
