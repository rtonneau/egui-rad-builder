# Ticket 08: mcp-batch-import-nesting

**Model:** heavy
**Model (Jev):** opus-5.5 (confidence 0.3)
**Effort:** high

**Acceptance Criteria:**
- [ ] `add_widgets(project, parent?, index?, widgets: [{kind, x?, y?, width?, height?, area?, props?, children?}])`: all-or-nothing, one undo step, returns the new ids in the same tree shape; kinds and props validated like `add_widget`; children only allowed under containers.
- [ ] `import_project(name, json)`: creates a named project from JSON text through the common loader (migration, defaults, id normalization), reporting the same messages as open_project.
- [ ] `update_widget` accepts `parent` (id or null) and `index`, using the ops from ticket 04 (cycle and container checks); moving a container moves its subtree.
- [ ] `get_project` accepts `compact: true` and then omits props equal to the kind defaults (and default fields); without it output is unchanged.
- [ ] list_kinds, describe_format and the server instructions cover the Layout kinds, `parent`, `flow`, `striped` and the add_widgets/import_project tools.
- [ ] Unit tests for each tool, including a failing batch that changes nothing and a 175-widget import.

**Files to Touch:**
- `src/mcp/mod.rs`
- `src/project.rs`
- `src/ops.rs`

**Verification Step:**

Run:
```bash
cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test
```

Expected:
All pass, including the new MCP tool tests.

**Notes:**

Compact output must load back to the same project (test: compact JSON -> import_project -> equal project).
