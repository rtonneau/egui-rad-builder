# Ticket 06: gui-render-nesting-flow

**Model:** heavy
**Model (Jev):** opus-5.5 (confidence 0.65)
**Effort:** high

**Acceptance Criteria:**
- [ ] Canvas drawing moves out of `RadBuilderApp` into a reusable function (e.g. `src/canvas.rs`) that draws a project's areas with real egui layouts: containers draw their children, flow containers use the actual egui layout (Horizontal, Grid, ...), absolute children use their rects; it reports each widget's drawn rect for selection.
- [ ] Edit mode: selection boxes and resize handles on absolute widgets; flow children are selectable by their drawn rect (no resize handles); preview mode unchanged.
- [ ] Inspector: parent picker (None or any container that is not a descendant), Move up / Move down among siblings, `flow` toggle on visible containers, `striped` and `columns` on Grid; each edit is one undo step.
- [ ] Palette: a Layout section with the five new kinds.
- [ ] Opening the grognon fixtures in the GUI shows the same layout as before (no regression for flat projects).

**Files to Touch:**
- `src/canvas.rs`
- `src/app.rs`
- `src/lib.rs`
- `src/ops.rs`

**Verification Step:**

Run:
```bash
cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test && cargo build
```

Expected:
All pass; manual check: open tests/fixtures/grognon/stage.json and a nested/flow fixture in the GUI, nesting and flow render, inspector edits work and undo.

**Notes:**

render_png (ticket 10) reuses this drawing function headlessly, so it must not depend on eframe or app state beyond what it is passed (project, selection, edit/preview mode, grid).
