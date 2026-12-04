# Ticket 09: mcp-validate-warnings

**Model:** medium
**Model (Jev):** sonnet-5.5 (confidence 0.32)
**Effort:** medium

**Acceptance Criteria:**
- [ ] validate_project reports parent problems (unknown id, non-container parent, cycle, area mismatch) as problems.
- [ ] Warnings: two absolutely placed siblings that overlap; when one lies inside a container's rect but is not its child, the message says "lies inside container N (Kind) but is not its child"; widgets (Free/Center) extending outside the canvas; absolute children outside their parent's rect. Flow children are skipped.
- [ ] The grognon fixtures validate with no problems; their warnings include the expected "inside container" cases (e.g. widgets drawn over Group/CollapsingHeader frames).
- [ ] Unit tests for each warning and problem.

**Files to Touch:**
- `src/mcp/mod.rs`
- `src/project.rs`

**Verification Step:**

Run:
```bash
cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test
```

Expected:
All pass, including the new validation tests.

**Notes:**

Overlap uses rect intersection with a small tolerance (e.g. more than 2 px on both axes) so touching widgets do not warn.
