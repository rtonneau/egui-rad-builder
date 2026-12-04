# Ticket 03: small-props-bundle

**Status:** ✅ Done

## Local Test Result

Command: `cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test` (output in `.scratch/tests/2026-12-03__rad-builder-fidelity/evidence/03-verify.txt`).

Result: exit 0. lib 101 passed, codegen_compiles 3 passed (the every-kind fixture, now 8 widgets per kind, and the 9 grognon projects, in all three formats, compile with `cargo check` and `#![deny(deprecated)]`), format_v2 16 passed, mcp_stdio 2 passed. The GUI was not started (no display); canvas and inspector changes are compile- and clippy-checked only.

## Review Notes

Parent (before implementation): base `066487e4b6e261f7b6701f81dbe01c61cd717245`; pre-existing changes: only gps session state under `.work/` (owned by the gps scripts). Mode: delegate (implementer general-purpose, model sonnet, effort high); recovery passes used: 0.

Implementer self-check against the Acceptance Criteria (no review round yet):

1. Codegen text kinds: `rich_text()` in `src/codegen.rs` builds an `egui::RichText` (kind base style first, then `.color`, `.size`, `.weak`, `.strong`, `.italics`) only when a styling prop is set; otherwise the plain string, so unstyled output and the old snapshot lines are unchanged. Covers Label, Heading, Small, Monospace, Button, ImageTextButton, Checkbox, SelectableLabel, Link, CollapsingHeader and the Group title. Shorthands (`ui.label`, `ui.heading(..)`, ...) take the styled value without the kind's base style, since egui applies it. `disabled_tooltip` gives `.on_disabled_hover_text(..)` after `.on_hover_text(..)` on the same response as the tooltip (widget values, block controls, scroll-area overlay). It is emitted whenever it is non-empty, also on an enabled widget (like `tooltip`). A Window's response is never disabled, so a disabled window with a disabled tooltip uses `on_hover_text(disabled_tooltip)` instead.
2. Slider: `.logarithmic(true)`, `.step_by(..)`, `.prefix`, `.suffix`, `.fixed_decimals` (only when set). DragValue: `.speed(..)` (not when 1.0), `.prefix`, `.suffix`, `.fixed_decimals`. egui 0.33.3 has no `logarithmic`/`step_by` on DragValue, so those stay Slider-only (noted in the MCP schema). AngleSelector keeps its `°` suffix and ignores the new number props. Verified against `~/.cargo/registry/src/*/egui-0.33.3` (`Slider::logarithmic/step_by/fixed_decimals/prefix/suffix`, `DragValue::speed/fixed_decimals/prefix/suffix`, `Separator::vertical`, `RichText::color/size/weak/strong/italics`, `Response::on_disabled_hover_text`, `UiBuilder::disabled`). Floats are printed with `{:?}` so a whole value stays a float literal (`.step_by(5.0)`); non-finite or non-positive step/speed/size are ignored, in codegen and canvas alike.
3. Separator with height > width generates `ui.add(egui::Separator::default().vertical())`; a Spinner with non-empty text generates `ui.horizontal(|ui| { ui.add(Spinner::new())<tooltips>; ui.label("..") })` (a block, tooltip on the spinner). The decision lives in `Generator::body`; ticket 05 (flow placement) has to pass the placement in if a flow Separator must follow the layout.
4. Canvas (`draw_widget`) and inspector (`inspector_ui`) in `src/app.rs`: shared helpers `WidgetProps::rich_text`, `format_slider`, `format_drag_value` in `src/widget/mod.rs`, so ticket 06 can move the drawing without touching them. Canvas renders text style, Slider/DragValue formats, vertical Separator, Spinner label, the hint of TextEdit/TextArea/Password (it was a hard-coded "text"/"password"), disabled widgets (via `UiBuilder::disabled`, the canvas ignored `enabled` before) and the disabled tooltip (hover-only `ui.interact` over the rect, outside the disabled scope). The inspector gets Value/Hint fields for TextEdit/TextArea/Password, a Spinner label, "Text style" (colour, size, weak/strong/italics) for the 11 text kinds, "Number format" for Slider/DragValue, and an `enabled` checkbox plus a "Tooltip while disabled" field for every kind (there was no way to disable a widget in the GUI before; added because the disabled tooltip needs it). Undo needs no extra code (the frame snapshot diff covers inspector edits).
5. Fixture: `tests/support/mod.rs` has two more variants per kind (`Text::Styled`, enabled and disabled) setting every new prop (colour, size, weak, strong, italics, prefix, suffix, decimals, step, speed, logarithmic, disabled_tooltip), a Spinner label and a vertical Separator; the guard test `the_every_kind_fixture_reaches_the_rarely_used_paths` checks each path stays in the output. The unit-test fixture in `src/codegen.rs` sets the same props on a few kinds; the four snapshots were regenerated (`UPDATE_SNAPSHOTS=1 cargo test --lib codegen`) and the diff reviewed: only the lines of the widgets that got new props and the `on_disabled_hover_text` calls changed. New unit tests: `disabled_tooltip_generates_on_disabled_hover_text`, `text_kinds_use_rich_text_only_when_styled`, `slider_and_drag_value_use_number_formats`, `separator_orientation_and_spinner_label`, `rich_text_applies_only_the_set_styles`, `kind_descriptions_say_which_props_they_use`, `describe_format_says_which_kinds_use_each_new_prop`.
6. MCP: the props schema descriptions in `describe_format` name the kinds of each new prop (`text`, `hint`, `prefix`, `suffix`, `decimals`, `step`, `speed`, `logarithmic`, `disabled_tooltip`, `text_color`, `weak`, `strong`, `italics`, `text_size`), and `WidgetKind::description()` (shown by `list_kinds`) names the props of each kind that uses them. One existing assertion changed: the Button description is now checked with `starts_with("Clickable button.")`.

Not done / left: the canvas shows no enabled-state `tooltip` (only the disabled one was asked); README/CHANGELOG are ticket 11.

Parent review and acceptance: independent reviewer (fresh general-purpose agent, sonnet, effort high; base 066487e, full diff) found no actionable findings; every generated egui call confirmed in egui 0.33.3. Gaps noted: no runtime hover probe for disabled tooltips, GUI canvas/inspector not run (compile/clippy only; ticket 06 includes a manual GUI check); a flow-placed Separator needs placement-aware orientation in ticket 05. Parent re-ran the Verification Step: exit 0; lib 101, codegen_compiles 3, format_v2 16, mcp_stdio 2 (`.scratch/tests/2026-12-03__rad-builder-fidelity/03-parent-verify.txt`). Accepted. Requested/actual model: sonnet (medium), effort high.

## Blockers / Challenges

None. One slip fixed on the way: a unit-test guard looked for `.size(` in plain output, which also matches `canvas.size()` in the generated header; narrowed to the styled form.

## Commits

- 865ad37 feat: disabled tooltip, RichText styling, slider/drag-value formats, vertical separator, spinner label (ticket 03)

## Time Spent

12m (ticket-start.js to ticket-complete.js)
