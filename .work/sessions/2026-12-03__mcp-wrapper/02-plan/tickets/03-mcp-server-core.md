# Ticket 03: mcp-server-core

**Model:** heavy
**Effort:** high

**Acceptance Criteria:**
- [ ] `egui-rad-builder-mcp` binary starts, speaks MCP over stdio and lists its tools.
- [ ] Named in-memory projects, each with its own history: new, open (path), save (path), get (JSON), list, close.
- [ ] Widget tools: list_kinds, add, update (props and geometry), delete, duplicate; errors are returned as MCP tool errors, not panics.
- [ ] The GUI binary does not depend on tokio for its own code path.

**Files to Touch:**
- `Cargo.toml`
- `src/bin/egui-rad-builder-mcp.rs`
- `src/mcp/mod.rs`

**Verification Step:**

Run:
```bash
cargo build --bins && cargo test
```

Expected:
Both binaries build and tests pass.

**Notes:**

Verify the rmcp API against the pinned crate source. Project names are caller-chosen handles.
