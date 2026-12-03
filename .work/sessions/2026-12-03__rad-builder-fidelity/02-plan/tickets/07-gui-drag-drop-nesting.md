# Ticket 07: gui-drag-drop-nesting

**Model:** heavy
**Model (Jev):** opus-5.5 (confidence 0.64)
**Effort:** high

**Acceptance Criteria:**
- [ ] While dragging an existing widget or a palette item, the deepest container under the pointer (excluding the dragged widget's own subtree) is highlighted; over a flow container an insertion line shows the slot nearest the pointer.
- [ ] Dropping onto a container nests the widget (absolute container: keeps the dropped canvas position; flow container: inserted at the shown slot); dropping outside every container un-nests it (parent cleared, area from the drop location).
- [ ] Dragging a container moves its subtree; dragging a flow child reorders it within or moves it between containers.
- [ ] Each drop is one undo step; an unchanged drop adds none.
- [ ] Drop-target resolution (deepest container, slot index) is a pure function with unit tests.

**Files to Touch:**
- `src/canvas.rs`
- `src/app.rs`
- `src/ops.rs`

**Verification Step:**

Run:
```bash
cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test && cargo build
```

Expected:
All pass; manual check in the GUI: drag a Label into a Group and a Horizontal, reorder in a Grid, drag out to the canvas, undo each step.

**Notes:**

The current drag uses edge strips and per-frame drag deltas (`draw_widget`); nesting is decided on release.
