# Ticket 01: designer-skill-and-plugin

**Model:** heavy
**Model (Jev):** opus-5.5 (confidence 0.59)
**Effort:** high

**Acceptance Criteria:**
- [ ] `plugin/skills/egui-ui-designer/SKILL.md` has valid skill frontmatter (`name`, a `description` that triggers on designing or building an egui UI). It covers: the Brief questions (purpose, canvas size, dock panels, key widgets, look); the workflow (Brief, build with `add_widgets`, `render_png`, critique, fix, `validate_project`, report, save only when asked or given a path); egui layout idioms (flow versus x/y, Layout kinds, Grid for forms, dock panels for app chrome, Fill, Names that make good state fields); a render-critique checklist (alignment, spacing, overlap, truncated text, hierarchy, `validate_project` warnings); and Recipes for a settings dialog, a login form, a dashboard and a tool palette with an inspector, each a fenced `json` `add_widgets` entries block.
- [ ] The SKILL.md names only MCP tools and plain-language actions, never Claude Code tools, except one short section on how a Claude Code skill hands the Brief to the `ui-designer` agent. That section still reads correctly in other clients.
- [ ] `plugin/agents/ui-designer.md`: `name`, `description`, `model: inherit`, tools limited to the egui-rad-builder MCP tools plus Read and Write, and the skill preloaded. Its body says: build from the Brief it was given; with none, state its assumptions; iterate render and critique; return a summary, the project name or path and the final PNG path.
- [ ] `plugin/.claude-plugin/plugin.json` (name `egui-ui-designer`, version 0.2.2), `plugin/.mcp.json` (server `egui-rad-builder`, command `egui-rad-builder-mcp`) and the root `.claude-plugin/marketplace.json` listing `./plugin`. Frontmatter and manifest fields match the current Claude Code docs.
- [ ] A test extracts every Recipe JSON block from the SKILL.md, adds each to a fresh project through the server's `add_widgets`, and asserts that `validate_project` on the resulting `get_project` text reports no problems.

**Files to Touch:**
- `plugin/skills/egui-ui-designer/SKILL.md`
- `plugin/agents/ui-designer.md`
- `plugin/.claude-plugin/plugin.json`
- `plugin/.mcp.json`
- `.claude-plugin/marketplace.json`
- `tests/designer_recipes.rs`

**Verification Step:**

Run:
```bash
cargo test --test designer_recipes && cargo clippy --all-targets -- -D warnings
```

Expected:
The Recipe test passes for all 4 Recipes; no clippy warnings.

**Notes:**

Ask the claude-code-guide agent, or read the Claude Code docs, for the plugin agent frontmatter (`skills`, `tools`) and the MCP tool names of a plugin-provided server. Reuse the stdio spawn helpers of `tests/mcp_stdio.rs`, by copying or extracting them into a shared `tests/common` module. Render each Recipe with `render_png` while writing it, and fix what looks wrong. The Recipes must look good, not only validate.
