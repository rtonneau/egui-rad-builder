# Ticket 09: mcp-validate-warnings

**Status:** ✅ Done

## Local Test Result

`cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test`: all pass (245 lib tests, plus integration suites). Output saved to `.scratch/tests/2026-12-03__rad-builder-fidelity/evidence/09-verification.txt`.

## Review Notes

Parent (before implementation): base `304a256abed54f783ca93170b64a8b12641585f1`; pre-existing changes: none outside gps session state. Mode: delegate (general-purpose, opus, effort high); recovery passes used: 0.

`check_project` now adds `Project::parent_problems()` to problems and the new `Project::layout_warnings()` (src/project.rs) to warnings: sibling overlap (more than 2 px on both axes), widget inside a container's rect but not its child (smallest such container named), Free/Center widget outside the canvas, absolute child outside its parent's rect; flow children are skipped. Unit tests cover each warning and each problem. The nine grognon fixtures validate with no problems; six (beam-panel, camera, connection, log, stage, workspace-window) show `lies inside container` warnings. Existing validate tests that stacked widgets at the same position were given distinct positions.

Parent review and acceptance: no fresh reviewer, because the change is a read-only diagnostic (validate_project output) confined to `Project::layout_warnings`/`parent_problems` and the MCP check, and the parent read the full diff directly: smallest-host container rule, 2 px tolerance, flow children skipped, overlap suppressed when already reported as "inside container", existing tests de-stacked. The 9 grognon fixtures validate with no problems; 6 of them carry "inside container" warnings (e.g. stage: id 99 Small inside Group 98). Parent re-ran fmt --check, clippy -D warnings, cargo test: exit 0 (`.scratch/tests/2026-12-03__rad-builder-fidelity/09-parent-verify.txt`). Accepted: every Acceptance Criterion met. Requested/actual model: sonnet (medium), effort medium.

## Blockers / Challenges

None

## Commits

- b240d4f feat: validate_project parent problems and layout warnings (ticket 09)

## Time Spent

3m (ticket-start.js to ticket-complete.js)
