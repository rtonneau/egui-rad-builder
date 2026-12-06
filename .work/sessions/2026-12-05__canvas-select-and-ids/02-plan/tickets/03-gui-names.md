# Ticket 03: gui-names

**Model:** medium
**Effort:** medium

**Acceptance Criteria:**
- [ ] The inspector shows a Name text field for the selected widget; an Auto name is shown as a hint/marked "(auto)"; committing (Enter / focus lost) calls the rename op as one undo step; a refusal shows the reason in the status bar and keeps the old name; clearing reverts to Auto.
- [ ] The parent picker lists candidates by Name (with kind), e.g. `settings (Window)`.
- [ ] App tests cover rename, refusal and undo.

**Files to Touch:**
- `src/app.rs`

**Verification Step:**

Run:
```bash
cargo test --lib app && cargo clippy --all-targets -- -D warnings
```

Expected:
All app tests pass; no clippy warnings.

**Notes:**

Edit a local buffer and apply on commit, not on every keystroke, so partial names are not refused while typing.
