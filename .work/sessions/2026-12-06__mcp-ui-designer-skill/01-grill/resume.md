# Session: mcp-ui-designer-skill

**Date:** 2026-12-06T21:40:37.963Z
**Status:** Grill phase complete

## Problem Statement

The egui-rad-builder MCP server gives an agent the tools to build an egui UI, but no guidance on how to design one well. An agent has to work out on its own the workflow (Brief, build, render, critique, fix), egui layout idioms, and what a good screen looks like. The server should ship a Designer skill and a `ui-designer` agent that act as a UI designer and help build the UI.

## Context & Constraints

- **Current behavior:** The server (`src/mcp/mod.rs`, rmcp 3.12.1) has tools and a long `INSTRUCTIONS` string that covers the tool semantics only. It has no prompts and no skills. Users register it by hand with `claude mcp add`.
- **Pain point:** There is no design workflow, no layout idioms, no render-critique loop and no ready screens (Recipes), so every agent starts from nothing and the results vary.
- **Dependencies:** The MCP tool surface stays as it is. The Designer skill must name only MCP tools (no Claude Code tools), because the server serves it to any client. The server is behind the `mcp` feature, so the GUI-only build must not change.
- **Tech stack:** Rust, rmcp 3.12.1 (prompt macros, SEP-2640 skills model, hand-written `list_skills`/`get_skill`, `include_str!`), and the Claude Code plugin format (marketplace.json, plugin.json, skills/, agents/, .mcp.json).

## Success Metrics

- `/plugin marketplace add rtonneau/egui-rad-builder`, then `/plugin install egui-ui-designer`, gives the `egui-ui-designer` skill, the `ui-designer` agent and the registered `egui-rad-builder` MCP server (binary on PATH after `cargo install --path . --bin egui-rad-builder-mcp`).
- The server answers `prompts/list` with `design_ui` (optional args `brief`, `project`). `prompts/get` returns the SKILL.md text plus the arguments, and with no `brief` it tells the model to ask the Brief questions first. `tests/mcp_stdio.rs` checks this.
- The server lists the same SKILL.md in `skills/list` and returns it from `skills/get` (SEP-2640). `tests/mcp_stdio.rs` checks this.
- A test pulls every Recipe JSON block out of SKILL.md, runs it through `add_widgets`, and gets no problems from `validate_project`.
- The README has a "Designer plugin" section with install steps, and there is a changelog fragment. `cargo test`, `cargo clippy` and `cargo fmt --check` pass, with and without default features.

## Architecture & Approach

One source (ADR 0006): `plugin/skills/egui-ui-designer/SKILL.md`.

- **Plugin** (the repo also serves as the marketplace): `.claude-plugin/marketplace.json` at the root points to `plugin/`. `plugin/.claude-plugin/plugin.json` takes the crate's version (0.2.2). `plugin/.mcp.json` runs `egui-rad-builder-mcp` from PATH.
- **Skill** `egui-ui-designer`: the tool workflow; egui layout idioms (flow versus x/y, Grid for forms, dock panels for app chrome, Fill, good Names); a render-critique checklist (alignment, spacing, overlap, truncated text, hierarchy) with `validate_project` as the gate; Recipes as `add_widgets` trees (settings dialog, login form, dashboard, tool palette with inspector); the Brief questions (purpose, canvas size, dock panels, key widgets, look). It saves only when asked or given a path. In Claude Code the skill asks the Brief in the main thread, then hands the written Brief to the agent.
- **Agent** `plugin/agents/ui-designer.md`: `model: inherit`; tools are the egui-rad-builder MCP tools plus Read and Write; preloads the skill. It builds, runs `render_png`, critiques, fixes and runs `validate_project`, then returns a summary, the project name or path and the final PNG path. Called without a Brief, it states its assumptions.
- **Server:** a `design_ui` prompt (rmcp prompt router) and an SEP-2640 skill (`enable_skills` capability, `list_skills`/`get_skill` serving the `include_str!` text), and `INSTRUCTIONS` mention the prompt.

## Assumptions & Trade-offs

- We assume the user installs the binary on PATH. The plugin doesn't build it, because running `cargo run` from `.mcp.json` would hit the client's connect timeout on the first build.
- SEP-2640 is a draft extension that few clients support yet. It costs little because it is written by hand, with no `skills-fs` feature.
- The skill and agent are Claude Code specific. Other clients get the same text through the prompt or the MCP skill, but no subagent.
- Out of scope: new MCP tools, project templates as a GUI feature, MCP prompts per Recipe.

## Open Questions

- Whether Claude Code's plugin agent frontmatter accepts `skills:` preloading and MCP tool names in `tools:` for a plugin-provided server (`mcp__plugin_<plugin>_<server>__*` naming). Check this against the docs during implementation.
- Whether rmcp 3.12.1's `ServerHandler` exposes `list_skills`/`get_skill` without the `skills-fs` feature. Check this in its source.

## Notes

- New glossary terms: Designer skill, Brief, Recipe. ADR 0006: one SKILL.md shipped three ways.
- The user picked /gps auto after approving the design.
