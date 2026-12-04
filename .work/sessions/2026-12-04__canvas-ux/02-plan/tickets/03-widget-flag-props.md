# Ticket 03: widget-flag-props

**Model:** medium
**Effort:** medium

**Acceptance Criteria:**
- [ ] `WidgetProps` has `fill_width`, `fill_height`, `lock_size`, `lock_position`, `keep_aspect` (bool, serde default false). v1 migration and v2 sparse loading fill them.
- [ ] The inspector shows a "Layout" block with Fill width, Fill height, Lock position, Lock size and Keep aspect ratio checkboxes. Each toggle is one undo step.
- [ ] MCP `add_widget`/`add_widgets`/`update_widget` accept them, compact `get_project` omits them when false, and the schema/validation know them.
- [ ] The README documents the props.
- [ ] Round-trip and MCP tests cover them.

**Files to Touch:**
- `src/widget/mod.rs`
- `src/project.rs`
- `src/app.rs`
- `src/mcp/mod.rs`
- `README.md`

**Verification Step:**

Run:
```bash
cargo test
```

Expected:
All tests pass, including the new prop round-trip and MCP tests.

**Notes:**

No behaviour yet: Fill, locks and aspect take effect in Tickets 5 and 7. Codegen ignores them for now, so the snapshots must not change.
