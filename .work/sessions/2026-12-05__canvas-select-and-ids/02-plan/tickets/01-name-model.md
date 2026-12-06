# Ticket 01: name-model

**Model:** heavy
**Effort:** high

**Acceptance Criteria:**
- [ ] `Widget` has `name: Option<String>` (`#[serde(default, skip_serializing_if = "Option::is_none")]`); old files load unchanged, format_version stays 2, files without names round-trip without a `name` key.
- [ ] `is_valid_name(&str)`: ASCII lowercase/digits/`_`, not empty, not starting with a digit, not a Rust keyword (strict + reserved).
- [ ] `Project::names()` (or equivalent) resolves every widget's Name: Typed name as is; Auto name = today's field base (`text`, `pass`, `textarea`, `code`, `checked`, `sel`, `open`, `value`, `progress`, `angle`, `drag`, `tab`, `date`, `color`…; Window `window`; stateless kinds `<kind_snake>`) + `_<id>`, prefixed by the parent chain (`w`/`g`/`ch`/`sb` + id per visible container, Layout kinds skipped, stopping at the nearest ancestor with a Typed name, whose name is used) joined with `_`; an Auto name colliding with a Typed name (or another Auto name) takes the next free `_2`, `_3`… suffix.
- [ ] Ops: `rename_widget(project, id, Option<String>) -> Result<(), String>` refuses invalid names and names already in use (by any other widget's resolved Name); `None`/empty reverts to Auto. Duplicate, paste and insert-copy give copies of Typed names the next free suffix; copies of Auto widgets stay Auto. `Editor::rename` wraps it as one undo step.
- [ ] Unit tests for each rule above, including the `w2_g5_text_7` / `settings_g5_text_7` examples and a Horizontal being skipped.

**Files to Touch:**
- `src/widget/mod.rs`
- `src/project.rs`
- `src/ops.rs`

**Verification Step:**

Run:
```bash
cargo test --lib && cargo clippy --all-targets -- -D warnings
```

Expected:
All tests pass (including the new name tests); clippy reports no warnings.

**Notes:**

Keep the resolver pure and deterministic (list order). Codegen's `state_field` prefixes are the reference for field bases; extract a `field_base(kind)` the codegen can reuse in ticket 2. `parent_problems` already defines when a `parent` link counts: use only valid links for the chain.
