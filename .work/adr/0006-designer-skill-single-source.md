# One designer SKILL.md, shipped as plugin skill, MCP prompt and MCP skill

_ADR 0006, recorded 2026-12-06 (session 2026-12-06__mcp-ui-designer-skill)._

<!-- Format adapted from mattpocock-skills' domain-modeling (ADR-FORMAT.md): https://github.com/mattpocock/skills.git -->

The UI-design guidance lives in one file, `plugin/skills/egui-ui-designer/SKILL.md`. The Claude Code plugin ships it as a skill, which its `ui-designer` agent preloads, and the MCP server compiles it in with `include_str!` and serves it both as the `design_ui` prompt and as an SEP-2640 skill. This was chosen over separate texts so that Claude Code users and users of other MCP clients get the same advice, and it can't drift from the tools. Consequence: the SKILL.md must make sense to a client without the plugin (it names only MCP tools, never Claude Code tools), and editing it changes the server binary.
