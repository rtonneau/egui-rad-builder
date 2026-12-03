# Ticket 04: mcp-layout-codegen-ingest

**Model:** heavy
**Effort:** high

**Acceptance Criteria:**
- [ ] Tools for align, distribute and match size on widget id lists.
- [ ] generate_code returns single-file, separate-files or UI-only output.
- [ ] undo and redo tools work per project.
- [ ] describe_format returns the widget catalog (kinds, categories, defaults) and the project JSON schema.
- [ ] validate_project reports structural problems in a project JSON with clear messages.

**Files to Touch:**
- `src/mcp/mod.rs`
- `src/widget/mod.rs`

**Verification Step:**

Run:
```bash
cargo test
```

Expected:
All tests pass, including unit tests for each new tool handler.

**Notes:**

Ingest of existing egui code is agent-driven: these tools give the agent what it needs, there is no Rust parser.
