# Ticket 05: mcp-integration-test-docs

**Model:** medium
**Effort:** high

**Acceptance Criteria:**
- [ ] An integration test spawns the server over stdio and drives: create project, add widgets, align, generate code in all three formats, undo/redo.
- [ ] Code generated through MCP equals GUI-path code for the same project.
- [ ] README documents the server, its tools and how to register it with an MCP client.
- [ ] A changelog fragment records the feature.

**Files to Touch:**
- `tests/mcp_stdio.rs`
- `README.md`

**Verification Step:**

Run:
```bash
cargo test --test mcp_stdio
```

Expected:
The integration test passes.

**Notes:**

Use the changelog fragment mechanism gps provides at finish.
