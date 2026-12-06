# Ticket 04: mcp-names

**Model:** heavy
**Effort:** high

**Acceptance Criteria:**
- [ ] `add_widgets` (tree nodes), `add_widget` if present, `update_widget` and `import_project` accept `name`; invalid or taken names are errors (import: copies are not suffixed, duplicates are an error naming both widgets).
- [ ] `get_project` returns each widget's resolved `name` (compact too); Auto names are marked so a round-trip through import does not freeze them (e.g. `name_auto: true`, or only Typed names in `name` plus a separate resolved field — pick one and document it).
- [ ] Every tool parameter that takes a widget id (or list of ids, parent) also accepts a Name string; unknown names give a clear error.
- [ ] `validate_project` reports invalid and duplicate Typed names.
- [ ] `describe_format` and README document `name`, the rules and id-or-name references; `tests/mcp_stdio.rs` covers setting a name, addressing by name, and the validation report.

**Files to Touch:**
- `src/mcp/mod.rs`
- `tests/mcp_stdio.rs`
- `README.md`

**Verification Step:**

Run:
```bash
cargo test && cargo clippy --all-targets -- -D warnings
```

Expected:
All unit and stdio tests pass; no clippy warnings.

**Notes:**

Add one `WidgetRef` (untagged number | string) deserialized type and a single resolve function, then switch the parameters to it.
