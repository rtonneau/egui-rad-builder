# Ticket 01: extract-codegen

**Model:** medium
**Effort:** medium

**Acceptance Criteria:**
- [ ] Single-file, separate-files and UI-only codegen live in a GUI-free module taking a project and options, with no egui context needed.
- [ ] `RadBuilderApp` calls the module; generated output for fixture projects is byte-identical to before.
- [ ] Existing tests pass; a new test pins generated output for a fixture project.

**Files to Touch:**
- `src/app.rs`
- `src/codegen.rs`
- `src/lib.rs`

**Verification Step:**

Run:
```bash
cargo test
```

Expected:
All tests pass, including the new codegen snapshot test.

**Notes:**

Capture baseline output from the current code before moving it, and compare after. Project is crate-private; keep the module crate-visible for now if needed.
