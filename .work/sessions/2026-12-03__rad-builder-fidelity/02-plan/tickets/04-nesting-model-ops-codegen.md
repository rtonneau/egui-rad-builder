# Ticket 04: nesting-model-ops-codegen

**Model:** heavy
**Model (Jev):** opus-5.5 (confidence 0.68)
**Effort:** xhigh

**Acceptance Criteria:**
- [ ] `Project` tree helpers: children of a widget in list order, descendants, roots per area, `is_container` (Group, CollapsingHeader, Window, ScrollBox for now), and `parent_problems()` reporting unknown parent ids, non-container parents, cycles, and area mismatches.
- [ ] Loader: a child without `area` inherits its parent's area.
- [ ] ops: delete removes the whole subtree; duplicate copies the subtree with remapped ids and parent links; moving a container (`Editor` move/translate, align, distribute) moves its descendants by the same delta; `set_parent(id, parent, index)` with cycle check and area inheritance; `move_among_siblings(id, delta)`; all single undo steps.
- [ ] Codegen: containers emit their children inside their body (Group frame, CollapsingHeader body, Window body, ScrollBox content), children placed absolutely relative to the container's content origin (canvas coordinates minus the container's design-time content origin); ScrollBox allocates the children's extent so it scrolls; containers without children keep today's placeholder content.
- [ ] GUI: the widget list is no longer sorted by z in place (draw order uses a sorted index list); children are drawn after their parent.
- [ ] Compile test gains a nested fixture (every container with absolute children, two levels deep, disabled container) in all three formats; unit tests for every op above.

**Files to Touch:**
- `src/project.rs`
- `src/widget/mod.rs`
- `src/ops.rs`
- `src/codegen.rs`
- `src/app.rs`
- `tests/codegen_compiles.rs`

**Verification Step:**

Run:
```bash
cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test
```

Expected:
All pass, including the nested fixture compile cases and the new ops tests.

**Notes:**

ADR 0001: child x/y stay canvas coordinates. Design-time content offsets per container kind (CollapsingHeader header height, Window title bar, Group frame margin) are constants in one place so the GUI and codegen agree.
