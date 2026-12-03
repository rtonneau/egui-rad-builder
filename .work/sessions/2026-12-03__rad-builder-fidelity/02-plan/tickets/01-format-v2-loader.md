# Ticket 01: format-v2-loader

**Model:** heavy
**Model (Jev):** opus-5.5 (confidence 0.56)
**Effort:** high

**Acceptance Criteria:**
- [ ] `Project` has `format_version` (written as 2); a file without it loads as version 1; a version above 2 is refused with an error naming both versions.
- [ ] One loader (`Project::from_json`, used by `load`, `Editor::from_json/open`, the GUI and every MCP entry point) parses to a JSON value, migrates v1 to v2, fills every missing widget field (id, pos, size, z, area, props) and every missing prop from the kind defaults, then builds the typed project; only `kind` is required per widget.
- [ ] v1 to v2 migration: TextEdit and TextArea get an empty `hint`, Password gets hint "password", Spinner `text` is cleared.
- [ ] `WidgetProps` gains `hint`, `prefix`, `suffix`, `decimals` (Option<usize>), `step` (Option<f64>), `speed` (f64), `logarithmic`, `disabled_tooltip`, `text_color` (Option<[u8;4]>), `weak`, `strong`, `italics`, `text_size` (Option<f32>); `Widget` gains `parent: Option<WidgetId>` (stored and round-tripped; no behaviour yet). Kind defaults set sensible values (TextEdit text "" and hint "Type here", Password text "" and hint "password", Spinner text "").
- [ ] The GUI and `save_project` still write every prop; nothing is written on load.
- [ ] The 9 grognon projects are copied unchanged to `tests/fixtures/grognon/`; a test opens each, checks widget counts (stage 175, beam-panel 153, ...), and checks save/load round trip is lossless.
- [ ] Tests: sparse widget input (`{"kind":{"t":"Button"}}`) gets kind defaults; v1 migration values; newer version refused; existing project/MCP tests pass.
- [ ] MCP `describe_format` schema lists only `kind` as required, includes `format_version`, `parent` and the new props; `merge_props` accepts the new props; `check_props` validates them (finite numbers, decimals <= 15, text_size > 0, step > 0).

**Files to Touch:**
- `src/project.rs`
- `src/widget/mod.rs`
- `src/ops.rs`
- `src/app.rs`
- `src/mcp/mod.rs`
- `tests/fixtures/grognon/*.json`
- `tests/format_v2.rs`

**Verification Step:**

Run:
```bash
cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test
```

Expected:
fmt and clippy clean; all tests pass, including the new grognon open/round-trip and migration tests.

**Notes:**

Codegen snapshots must not change in this ticket (new props are not used yet). serde's per-field defaults cannot see the kind, so fill defaults on the `serde_json::Value` before deserializing (merge the widget's props object over `to_value(kind.default_props())`). `id` missing: assign the next free id after loading; `z` missing: the id; `area` missing: Free (or the parent's area once parents exist). Keep error messages pointing at `widgets[i]`. ADR 0004.
