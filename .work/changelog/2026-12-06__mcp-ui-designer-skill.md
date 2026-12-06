---
bump: minor
floor: minor
---
- New Designer skill (`plugin/skills/egui-ui-designer/SKILL.md`): it teaches an agent to design an egui screen with the MCP tools. It covers the Brief to settle first, the build / render / critique / fix / validate workflow, egui layout idioms, a critique checklist, and four Recipes (settings dialog, login form, dashboard, tool palette with an inspector).
- MCP: the server serves this skill as the `design_ui` prompt (optional `brief` and `project` arguments) and as an MCP skill (SEP-2640 `skills/list`, `skills/get`, and `resources/read` of `skill://egui-ui-designer/SKILL.md`). The server instructions mention them.
- New Claude Code plugin `egui-ui-designer`, in `plugin/`. The repository is its marketplace. It ships the skill, a `ui-designer` agent that builds, renders and refines a design from a Brief, and the registration of the `egui-rad-builder-mcp` server, which must be on `PATH`. Install it with `/plugin marketplace add rtonneau/egui-rad-builder` and `/plugin install egui-ui-designer@egui-rad-builder`.
- A test builds every Recipe through the server, and checks that `validate_project` reports nothing.
