# Ticket 02: server-prompt-and-skill

**Status:** ✅ Done

## Local Test Result

Ran `cargo test && cargo clippy --all-targets -- -D warnings && cargo build --no-default-features && cargo fmt --check` (output in `.scratch/tests/2026-12-06__mcp-ui-designer-skill/02-verify.txt`): exit 0. Lib 344 passed, mcp_stdio 7 passed (new: `serves_the_designer_skill_as_a_prompt_and_a_skill_over_stdio`), designer_recipes 2 passed, other suites passed; no clippy warnings; the GUI-only build succeeds; fmt clean.

## Review Notes

Base: f37eeea4665a0a74e53ea50dca3393f9af31e321 (after ticket 1). Implemented inline.

- Capabilities: tools, prompts, resources, and the SEP-2640 extension `io.modelcontextprotocol/skills` (via `enable_skills()`). The stdio test asserts all of them.
- `prompts/list` returns `design_ui` with the optional `brief` and `project` arguments. `prompts/get` returns one user message: the SKILL.md body (frontmatter stripped), then a "This session" section with the project to continue and the Brief, or "No Brief was given. Start by asking ... the Brief questions". An unknown prompt is a -32602 error that names `design_ui`.
- `skills/list` and `skills/get` return the `egui-ui-designer` entry (frontmatter name and description parsed from the file, a one-file manifest with a sha256 digest and the size; `Skill::validate()` passes in a unit test). `resources/list` and `resources/read` serve the full SKILL.md bytes; the stdio test compares them with `include_str!` of the plugin file. An unknown skill or resource URI is an error.
- The text comes from `include_str!("../../plugin/skills/egui-ui-designer/SKILL.md")`, written by hand without rmcp's `skills-fs` feature (no new dependency).
- `INSTRUCTIONS` mention `design_ui`, the `egui-ui-designer` skill, `brief` and Recipes; the existing unit test checks these words.

## Blockers / Challenges

None.

## Commits

- 3621822 feat(mcp): serve the Designer skill as the design_ui prompt and an SEP-2640 skill (ticket 02)

## Time Spent

5m (ticket-start.js to ticket-complete.js)
