---
bump: minor
floor: minor
---
- New `egui-rad-builder-mcp` binary: an MCP server (stdio) that lets an AI agent design egui UIs headlessly. It offers 19 tools: named projects (new, open, save, get, list, close), widget editing, align/distribute/match size, undo/redo, code generation in all three formats, and `describe_format` / `validate_project` for rebuilding an existing egui UI as a project.
- The `mcp` cargo feature (on by default) controls the server; build with `--no-default-features` to leave out rmcp and tokio.
- README documents the server and how to register it with an MCP client.
