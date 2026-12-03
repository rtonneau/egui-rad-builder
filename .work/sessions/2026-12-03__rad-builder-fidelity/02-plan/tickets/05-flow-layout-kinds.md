# Ticket 05: flow-layout-kinds

**Model:** heavy
**Model (Jev):** opus-5.5 (confidence 0.65)
**Effort:** high

**Acceptance Criteria:**
- [ ] New kinds Horizontal, Vertical, HorizontalWrapped, RightToLeft, Grid (category Layout in the palette metadata), with defaults; new props `flow` (visible containers; default true for new containers) and `striped` (Grid); Grid uses `columns` (limit raised to 32).
- [ ] Codegen: flow containers emit children in list order with no rect placement: `ui.horizontal`, `ui.vertical`, `ui.horizontal_wrapped`, `ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), ..)`, `egui::Grid::new(..).num_columns(n).striped(..)` with `ui.end_row()` every `columns` children; a visible container with `flow: true` stacks children in its body; flow children emit a size only when it differs from the kind default and the kind has a size setting.
- [ ] A Layout kind itself placed absolutely gets a rect; nested inside a flow it is placed by the flow.
- [ ] ops: align/distribute/match size reject children of flow containers with a clear message.
- [ ] GUI: the new kinds render (minimal: a dashed outline with the layout name and its children) so the app compiles and opens such projects; full rendering comes in ticket 06.
- [ ] Compile test gains a flow fixture (every layout kind, nested flows, grid with striping and an incomplete last row, flow CollapsingHeader/Window/Group/ScrollBox) in all three formats.

**Files to Touch:**
- `src/widget/mod.rs`
- `src/project.rs`
- `src/codegen.rs`
- `src/ops.rs`
- `src/app.rs`
- `src/mcp/mod.rs`
- `tests/codegen_compiles.rs`

**Verification Step:**

Run:
```bash
cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test
```

Expected:
All pass, including the flow fixture compile cases.

**Notes:**

ADRs 0002 and 0003. Generated flow code should read like hand-written egui (see the design preview: CollapsingHeader > Horizontal > Label + DragValue).
