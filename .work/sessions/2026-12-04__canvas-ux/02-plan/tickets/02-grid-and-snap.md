# Ticket 02: grid-and-snap

**Model:** medium
**Effort:** medium

**Acceptance Criteria:**
- [ ] Default grid size is 8 px.
- [ ] `CanvasOptions` has `snap_to_grid` (default true), with a Settings → Snap to grid checkbox independent of View → Show grid.
- [ ] Grid lines are faint and not drawn when the spacing is under 4 px.
- [ ] A widget drag records the start position and sets `pos = snap(start + total offset)`, so a drag of many small deltas moves the widget. A test drags 1 px per frame with grid 10 and the widget moves.
- [ ] Holding Alt while dragging skips snapping. Snapping is off when `snap_to_grid` is false.
- [ ] Nudge and the drop of new widgets use the snap setting.

**Files to Touch:**
- `src/canvas.rs`
- `src/app.rs`
- `src/widget/mod.rs`

**Verification Step:**

Run:
```bash
cargo test
```

Expected:
All tests pass, including the slow-drag snap test.

**Notes:**

Gesture start state can live in egui temp memory keyed by widget id, or in a small struct passed via `CanvasOptions`/the app. Tests that relied on grid 1 must set it explicitly.
