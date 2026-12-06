# Implementation Plan

**Session:** mcp-ui-designer-skill
**Date:** 2026-12-06T22:01:09.257Z
**Estimated effort:** 1 day

## Strategy

First write the content: the Designer skill with its Recipes, plus the plugin and agent that ship it, together with a test that runs every Recipe through the real server. Next, the server serves the same SKILL.md as the `design_ui` prompt and as an SEP-2640 skill. Docs come last, once the names and behavior are final.

## Tickets Overview

- **Ticket 1:** The Designer skill (SKILL.md with workflow, idioms, critique checklist, Recipes, Brief questions), the `ui-designer` agent, the plugin and marketplace manifests, and a test that runs every Recipe through `add_widgets` and `validate_project`.
- **Ticket 2:** The MCP server serves the SKILL.md as the `design_ui` prompt (`brief`, `project`) and as an SEP-2640 skill, `INSTRUCTIONS` mention the prompt, and stdio tests cover both.
- **Ticket 3:** The README "Designer plugin" section (install, usage, other clients), a changelog fragment and a Claude.md recent-changes entry.

## Sequencing Rationale

Ticket 2 compiles in the SKILL.md that ticket 1 writes, and its tests check the content. Ticket 3 documents the names and install steps the first two settle.

## Risks & Mitigation

- **Risk:** Claude Code's plugin-agent frontmatter may not accept `skills:` preloading or the plugin MCP tool names → **Mitigation:** check the Claude Code docs (plugins and subagents reference) before writing the agent, and use the documented `mcp__plugin_<plugin>_<server>__<tool>` names, or leave `tools` unset with a note if wildcards aren't supported.
- **Risk:** Recipe JSON in the SKILL.md rots as the format changes → **Mitigation:** the Recipe test parses the fenced JSON blocks out of the file and runs them through the server.
- **Risk:** SEP-2640 types in rmcp 3.12.1 may change in later rmcp versions → **Mitigation:** rmcp is pinned (`=3.12.1`), and the skill handler is small and covered by a stdio test.

## Assumptions

- `list_skills`/`get_skill` are on `ServerHandler` without the `skills-fs` feature (checked in the rmcp 3.12.1 source).
- The user installs the server binary on PATH with `cargo install --path . --bin egui-rad-builder-mcp`.
- The GUI-only build (`--no-default-features`) doesn't change.
