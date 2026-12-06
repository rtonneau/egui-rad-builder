# Ticket 03: designer-docs

**Model:** fast
**Model (Jev):** haiku-5.5 (confidence 0.92)
**Effort:** low

**Acceptance Criteria:**
- [ ] The README has a "Designer plugin" section: what it ships (skill, agent, MCP server registration); the install steps (`cargo install --path . --bin egui-rad-builder-mcp`, `/plugin marketplace add rtonneau/egui-rad-builder`, `/plugin install egui-ui-designer`); how to use it; and other MCP clients using the `design_ui` prompt or the MCP skill. The MCP Tools section mentions the prompt and the skill.
- [ ] A changelog fragment in `.work/changelog/` describes the feature.
- [ ] Claude.md "Recent Changes" gets a short entry.

**Files to Touch:**
- `README.md`
- `.work/changelog/2026-12-06__mcp-ui-designer-skill.md`
- `Claude.md`

**Verification Step:**

Run:
```bash
cargo test
```

Expected:
All tests pass (docs only; this proves nothing broke).

**Notes:**

Follow the style of the existing fragment `.work/changelog/2026-12-03__mcp-wrapper.md` and the README's MCP Server section.
