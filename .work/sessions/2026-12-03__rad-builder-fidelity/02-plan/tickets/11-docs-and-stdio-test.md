# Ticket 11: docs-and-stdio-test

**Model:** fast
**Model (Jev):** haiku-5.5 (confidence 0.2)
**Effort:** medium

**Acceptance Criteria:**
- [ ] `tests/mcp_stdio.rs` exercises add_widgets (nested tree), import_project, get_project compact, validate_project warnings and render_png over stdio.
- [ ] README documents format v2 (format_version, optional props, parent, flow, Layout kinds, new props) and every MCP tool; Claude.md roadmap notes updated.
- [ ] The full check suite passes.

**Files to Touch:**
- `tests/mcp_stdio.rs`
- `README.md`
- `Claude.md`

**Verification Step:**

Run:
```bash
cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test
```

Expected:
All pass.

**Notes:**

The CHANGELOG fragment is written by /gps finish.
