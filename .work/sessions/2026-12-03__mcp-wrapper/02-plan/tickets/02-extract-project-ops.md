# Ticket 02: extract-project-ops

**Model:** heavy
**Effort:** high

**Acceptance Criteria:**
- [ ] Duplicate, delete, align (6 ways), distribute (2), match width/height and widget spawn operate on a Project and widget id lists in a GUI-free module.
- [ ] History (undo/redo) is usable from that module without the GUI.
- [ ] `RadBuilderApp` delegates to it; GUI behavior is unchanged.
- [ ] A public API (documented, `missing_docs` clean) exposes what the MCP binary needs, including JSON load/save of projects.
- [ ] Unit tests cover each operation.

**Files to Touch:**
- `src/app.rs`
- `src/ops.rs`
- `src/history.rs`
- `src/project.rs`
- `src/lib.rs`

**Verification Step:**

Run:
```bash
cargo test && cargo clippy --all-targets
```

Expected:
All tests pass and clippy reports no warnings.

**Notes:**

Selection stays in the GUI; core functions take explicit id lists. Keep undo snapshot semantics the same as today.
