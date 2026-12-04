# Ticket 07: fill

**Model:** heavy
**Effort:** high

**Acceptance Criteria:**
- [ ] A widget with `fill_width` placed by x/y is drawn from its x to the right edge of its parent's content rect (the Canvas or panel for a root). `fill_height` does the same vertically.
- [ ] In a flow, a filled widget takes the available width/height.
- [ ] The width/height resize handles of a filled axis are hidden.
- [ ] `render_png` draws the same rects.
- [ ] Codegen sizes a filled axis with the available space (`ui.available_width()` / `available_height()`) instead of the fixed number, for absolute and flow placement. The generated project compiles.
- [ ] The existing snapshots are unchanged, and a new snapshot covers fill.
- [ ] A Fit to parent command (inspector button and Align menu) sets pos to the parent's content origin and size to its content size, one undo step. It is refused for flow children with a message.
- [ ] The MCP stdio test adds a filled widget and validates/renders it.

**Files to Touch:**
- `src/canvas.rs`
- `src/render.rs`
- `src/codegen.rs`
- `src/codegen_snapshots/`
- `src/ops.rs`
- `src/app.rs`
- `tests/mcp_stdio.rs`
- `README.md`

**Verification Step:**

Run:
```bash
cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --check
```

Expected:
All tests pass, no clippy warnings, and fmt is clean.

**Notes:**

Follow the existing test `absolute_children_lie_where_the_generated_code_puts_them` to compare the canvas with codegen placement. Keep the effective-size logic in one function used by the canvas and render.
