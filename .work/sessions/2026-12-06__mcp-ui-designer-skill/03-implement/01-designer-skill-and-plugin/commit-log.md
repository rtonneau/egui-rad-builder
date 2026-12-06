# Ticket 01: designer-skill-and-plugin

**Status:** ✅ Done

## Local Test Result

Ran `cargo test --test designer_recipes && cargo clippy --all-targets -- -D warnings && cargo fmt --check && cargo test --test mcp_stdio` (output in `.scratch/tests/2026-12-06__mcp-ui-designer-skill/01-verify.txt`): exit 0. designer_recipes 2 passed (`the_skill_has_the_four_recipes`, `every_recipe_builds_a_valid_project`), mcp_stdio 6 passed, no clippy warnings, fmt clean. `claude plugin validate ./plugin` and `claude plugin validate .` both report "Validation passed" (only advisory warnings: no icon, no README install line, which ticket 3 adds).

## Review Notes

Base: 592542a53d2540827ebf1c5cde6083fb1c4ef34f. No changes existed before (the working tree was clean apart from the session record). Implemented inline.

- SKILL.md: has frontmatter (name, a description that triggers on designing an egui UI), the Brief (5 points), the 7-step workflow (saves only when asked), the layout idioms, the critique checklist (8 points plus the design aids note), and 4 Recipes as `json recipe` blocks (with `json recipe-project` headers for the two that use dock panels). It names only MCP tools. One short section hands the Brief to a `ui-designer` agent "if your client offers one", which still reads correctly in other clients.
- Agent: `model: inherit`, `skills: [egui-ui-designer]`, `tools` lists Read, Write and the 22 MCP tools by their full plugin names (`mcp__plugin_egui-ui-designer_egui-rad-builder__*`, the pattern from the Claude Code docs; wildcards for plugin servers aren't documented, so each tool is listed). The body covers building from the Brief, the assumptions, the render/critique loop (at most 5 passes) and the report (summary, Names, assumptions, open issues, files including the PNG path).
- Manifests: the root marketplace.json lists `./plugin`. plugin.json is `egui-ui-designer` 0.2.2, author Romain Tonneau. `.mcp.json` runs `egui-rad-builder-mcp` from PATH. Field names were checked against the docs (through the claude-code-guide agent) and `claude plugin validate`.
- Recipes were designed against the live server and rendered. Fixes made after looking at the renders: a RightToLeft action row took the whole remaining height in a vertical flow, so the Recipes use Horizontal and the idioms explain this; dock panels need their flags turned on, and no tool does that, so the Recipes use `import_project` with a project header; windows and cards were shrunk to fit their content.
- The test: the stdio `Client` moved from `tests/mcp_stdio.rs` into `tests/mcp_client/mod.rs`, shared with the new `tests/designer_recipes.rs`, which parses the Recipe blocks out of SKILL.md (`include_str!`) and asserts that `validate_project` returns no problems and no warnings and that `render_png` succeeds.

## Blockers / Challenges

- No MCP tool sets `canvas_size` or the dock-panel flags, so placing a widget with `area: Top` doesn't show the panel. Workaround in the skill: `import_project` with a project header. A possible follow-up: an `update_project` tool.
- `render_png` draws design aids (a frame around every widget, and the dashed outline and caption of Layout kinds) that the generated app doesn't draw. The skill tells the designer to ignore them. A possible follow-up: a `render_png` option that hides them.

## Commits

- c8a7061 feat: egui UI designer skill, ui-designer agent and Claude Code plugin (ticket 01)

## Time Spent

8m (ticket-start.js to ticket-complete.js)
