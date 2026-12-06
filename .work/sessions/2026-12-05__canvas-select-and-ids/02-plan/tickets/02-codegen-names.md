# Ticket 02: codegen-names

**Model:** medium
**Effort:** medium

**Acceptance Criteria:**
- [ ] `state_field` names each field after the widget's resolved Name (Window: `<name>_open`); every body that reads or writes state uses the same name.
- [ ] Existing codegen snapshots stay byte-identical.
- [ ] New tests: a nested TextEdit in Group 5 in Window 2 generates `w2_g5_text_7`; a Typed name `username` generates `state.username`; the generated code for a named project compiles in the existing compile check if there is one.

**Files to Touch:**
- `src/codegen.rs`

**Verification Step:**

Run:
```bash
cargo test --lib codegen && cargo clippy --all-targets -- -D warnings
```

Expected:
All codegen tests pass with unchanged snapshot files; no clippy warnings.

**Notes:**

Resolve names once per generation (`Project::names()`), not per widget. Leave `id_salt` and other egui ids id-based.
