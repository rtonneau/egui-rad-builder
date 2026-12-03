# Ticket 05: mcp-integration-test-docs

**Status:** ✅ Done

## Local Test Result

`cargo test --test mcp_stdio` -> `running 2 tests`, `saved_projects_round_trip_and_validate ... ok`, `drives_a_design_session_over_stdio ... ok`, `test result: ok. 2 passed; 0 failed`.

Also: `cargo test` (all targets): lib 81 passed, mcp_stdio 2 passed, 0 failed. `cargo fmt --check` clean. `cargo clippy --all-targets -- -D warnings` clean. `cargo test --no-default-features --test mcp_stdio` compiles and runs 0 tests (file is gated by the `mcp` feature).

Output kept in `.scratch/tests/2026-12-03__mcp-wrapper/evidence/05-cargo-test-mcp_stdio.txt` and `05-cargo-test-all.txt`.

## Review Notes

Review rounds: 0 (implementer self-check only).

- AC1: `tests/mcp_stdio.rs` spawns `CARGO_BIN_EXE_egui-rad-builder-mcp`, speaks newline-delimited JSON-RPC (initialize, tools/list with 19 tools, tools/call). The session creates a project, adds Button/Label/Slider, updates a widget, aligns left (all x == 10), generates code in single_file, separate_files and ui_only (comments on and off), undoes and redoes, undoes to empty (5 steps) and checks tool errors keep the server alive. A second test covers validate_project, save_project, open_project round trip. Responses are read through a reader thread with a 30 s timeout, so a hung server fails the test instead of blocking; the child is killed on drop.
- AC2: each MCP `generate_code` result is asserted equal to `codegen::generate` run on `Project::from_json(get_project output)` with the same format and comments flag (the call the GUI's `generate_code` makes). Also checked: the three formats differ, defaults equal single_file with comments, and generating does not change the project.
- AC3: README gained an "MCP Server" section: build, `claude mcp add` (binary and `cargo run` forms), generic `mcpServers` JSON config, Windows path note, table of all 19 tools, test command.
- AC4: not done by me, per the parent's instruction (changelog fragment is handled at finish; CHANGELOG.md untouched).
- README's older "Current local result: 20 passed" line under Test was left as is (out of scope, already stale).

## Blockers / Challenges

None. One compile error on the first draft (moving a value in a match guard in the reader thread), fixed by using `map_while(Result::ok)`.

## Commits

- baf722a test: stdio integration test and README for the MCP server (ticket 05)

## Time Spent

2m (ticket-start.js to ticket-complete.js)
