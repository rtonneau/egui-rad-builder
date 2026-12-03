# Ticket 03: small-props-bundle

**Model:** medium
**Model (Jev):** sonnet-5.5 (confidence 0.22)
**Effort:** high

**Acceptance Criteria:**
- [ ] Codegen: `disabled_tooltip` generates `.on_disabled_hover_text(..)`; text kinds (Label, Heading, Small, Monospace, Button, ImageTextButton, Checkbox, SelectableLabel, Link, CollapsingHeader and Group titles) use `egui::RichText` with `text_color`, `weak`, `strong`, `italics`, `text_size` when set, and plain strings otherwise.
- [ ] Codegen: Slider and DragValue use `logarithmic`, `decimals` (`fixed_decimals`), `step` (`step_by`), `prefix`, `suffix`; DragValue uses `speed`; AngleSelector keeps its degree suffix.
- [ ] Codegen: an absolutely placed Separator taller than wide generates `egui::Separator::default().vertical()`; a Spinner with non-empty `text` generates the spinner with a label beside it.
- [ ] GUI canvas renders the same props (colour, weak, strong, italics, size, decimals, suffix, vertical separator, spinner label, disabled tooltip on hover when disabled) and the inspector edits them for the kinds that use them; TextEdit/TextArea/Password inspector shows separate Value and Hint fields.
- [ ] The compile test's every-kind fixture sets every new prop at least once; snapshots updated.
- [ ] MCP list_kinds/describe_format descriptions say which kinds use each new prop.

**Files to Touch:**
- `src/codegen.rs`
- `src/codegen_snapshots/*.txt`
- `src/app.rs`
- `src/widget/mod.rs`
- `src/mcp/mod.rs`
- `tests/codegen_compiles.rs`

**Verification Step:**

Run:
```bash
cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test
```

Expected:
All pass, including the compile test with every new prop set.

**Notes:**

camera.json Slider text "Exposure (ms, logarithmic, 1 decimal)" is the motivating case. Keep generated code minimal: no `.weak()` etc. when unset.
