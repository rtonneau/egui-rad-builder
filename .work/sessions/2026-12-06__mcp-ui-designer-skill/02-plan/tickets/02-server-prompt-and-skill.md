# Ticket 02: server-prompt-and-skill

**Model:** medium
**Model (Jev):** sonnet-5.5 (confidence 0.37)
**Effort:** medium

**Acceptance Criteria:**
- [ ] The server declares the prompts capability, and `prompts/list` returns `design_ui` with optional arguments `brief` and `project`.
- [ ] `prompts/get design_ui` returns the SKILL.md body (frontmatter stripped) as the message text. It appends the Brief and the project to continue when given, and with no `brief` it tells the model to ask the Brief questions first.
- [ ] The server declares the SEP-2640 skills capability. `skills/list` returns the `egui-ui-designer` skill (frontmatter parsed from the file), and `skills/get` and `resources/read` of its URI return the full SKILL.md. The text comes from `include_str!` of the plugin file, without the `skills-fs` feature.
- [ ] `INSTRUCTIONS` mention the `design_ui` prompt, and the existing unit test on `INSTRUCTIONS` is extended.
- [ ] `tests/mcp_stdio.rs` covers `prompts/list`, `prompts/get` with and without `brief`, `skills/list` and `skills/get`.

**Files to Touch:**
- `src/mcp/mod.rs`
- `tests/mcp_stdio.rs`

**Verification Step:**

Run:
```bash
cargo test && cargo clippy --all-targets -- -D warnings && cargo build --no-default-features
```

Expected:
All tests pass, no clippy warnings, and the GUI-only build succeeds.

**Notes:**

The skill's model types are in rmcp `src/model/skill.rs`, and the `ServerHandler::list_skills`/`get_skill` defaults are in `src/handler/server.rs` (~line 755). Use the rmcp prompt router or a hand-written `list_prompts`/`get_prompt`, whichever fits the existing `#[tool_handler]` setup.
