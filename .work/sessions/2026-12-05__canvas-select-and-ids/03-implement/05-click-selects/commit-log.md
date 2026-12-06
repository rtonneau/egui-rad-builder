# Ticket 05: click-selects

**Status:** ✅ Done

## Local Test Result

Command, run from the repo root:

```
(cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --check; echo "EXIT=$?")
```

The full output is in `.scratch/tests/2026-12-05__canvas-select-and-ids/evidence/05-verification.txt`. It ends with `EXIT=0`.

- lib unit tests: 342 passed, 0 failed. That is 331 before this ticket plus 11 new canvas tests.
- Integration tests: codegen_compiles 6, codegen_layout 1, format_v2 18 and mcp_stdio 6, all passed. Doc-tests: 0.
- `cargo clippy --all-targets -- -D warnings`: no warnings.
- `cargo fmt --check`: clean.

## Review Notes

Base: d8547bca4e0e4d76b2b8a72b393f16b9be48d645

How each Acceptance Criterion is met (all in `src/canvas.rs` unless noted):

- (a) `Canvas::chrome` registers a body sense after the widget's content: `Sense::click_and_drag` over the rect the widget drew. Following the ticket Notes, the strips and the body feed one `Grab` into the new helper `Canvas::grabbed`. A click therefore selects the widget (Shift toggles it, through `click_select`), and a drag runs the existing strip path: group move, grid snapping, Alt, `lock_position` and the flow drop (`WidgetDrag`). The widget itself is never activated. Tests: `a_click_on_the_body_of_a_widget_selects_it_and_does_not_reach_the_widget`, `a_drag_on_the_body_of_a_widget_moves_it_as_a_drag_of_its_strips_does` (grid 10: 320 without Alt, 324 with Alt), `a_drag_on_the_body_of_a_selected_widget_moves_the_selection`, `a_body_drag_leaves_a_locked_widget_and_reports_the_drop_of_a_flow_child`.
- (b) `body_senses = edit_mode && !modifiers.command`, so with Ctrl (Cmd on macOS) held no body sense is registered and the click reaches the widget. If Ctrl is pressed during a body drag, the drag carries on (`is_being_dragged`). Test: `with_ctrl_held_a_click_on_the_body_reaches_the_widget`.
- (c) A container's body uses `Sense::click` only, so a drag on its background falls through to the box sense. Its place in the hit order is reserved at the start of `draw_children` by a hover sense on `Rect::NOTHING`, which puts it above the container's own header or title and below its children. `chrome` then sets its rect and sense. A floating Window (a Window in a flow) is on its own egui layer, so `window_senses` registers a body sense and a title-bar sense there. Tests: `a_click_on_the_background_of_a_container_selects_it_and_a_drag_there_draws_a_box`, `the_title_or_header_of_a_container_selects_it_and_its_children_win_over_it` (Group, CollapsingHeader, Window, ScrollBox and nested containers; Ctrl+click still opens and closes the header), `the_body_and_title_of_a_floating_window_select_it_and_its_children_win_over_it`.
- (d) The strips, resize handles (still registered last), empty Canvas click and box, Canvas edge resize and Preview mode are unchanged. Every existing canvas test passes without modification. New tests: `a_resize_handle_over_the_body_still_resizes_and_the_body_moves`, `preview_mode_lets_the_body_react_and_selects_nothing`. `disabled_tooltip` now runs after `chrome`, so the body sense does not hide it: `a_disabled_widget_shows_its_tooltip_over_its_body_in_edit_mode`.
- (e) The 11 harness tests above. README: the drag-onto-container line, workflow step 3 and the shortcuts table now cover click, Shift+click, Ctrl/Cmd+click and body drag. `Claude.md`: 3 rows added to the shortcuts table.

Mutation checks (canvas.rs was restored after each one):

- With `body_senses` forced to false, 10 of the 11 new tests fail. The Preview test passes, which is expected.
- Without the reservation in `draw_children`, 5 tests fail. Two of them are existing strip tests: `a_flow_child_is_selected_by_the_strips...` and `the_children_of_a_disabled_container_can_still_be_selected`.

Self-review of the diff: the strip click/drag logic moved from `chrome` into `grabbed` unchanged. A locked widget is still selected by a click and is neither reported nor moved by a drag, as before (previously a `continue`, now `!locked` checks).

Remaining gaps, none covered by tests:

- egui registers a ScrollBox's scrollbars after its content, so they stay above the ScrollBox's body sense. A click on a scrollbar therefore scrolls instead of selecting.
- Pressing or releasing Ctrl between the press and the release of a click changes which senses are registered at release, so that click can be lost. A drag is kept.
- Hovering a body does not change the cursor. The strips still show the Grab cursor.
- The GUI was not launched (no display). Behaviour was checked only through the headless canvas harness.

**Review round 1 (independent reviewer, opus/high, base d8547bc):** 1 finding. P2 src/canvas.rs:1607-1611: a container body senses clicks only, so egui gives a drag on its background to an unrelated click_and_drag body lying under it (e.g. a Label under a higher-z absolute Window/Group) instead of starting a Box selection (criterion c). Parent disposition: valid, fix. Correction pass 1 of 1 started: make panel container bodies click_and_drag and route their drag into box_events (keep the panel box surface on Canvas); floating Window bodies stay click-only; add a test (higher-z container over an unrelated leaf: drag on background draws a box, leaf does not move).

**Correction pass 1 result.** The fix follows the reviewer's suggestion. It supersedes the "`Sense::click` only" wording in (c) above for containers drawn in a panel.

- `Canvas` keeps `box_surface`: the rect that `box_sense` computes for the panel being drawn, or none when the panel has no box sense. Its drag accounting moved into a shared helper, `Canvas::box_drag`.
- In `chrome`, a container's body in a panel now uses `Sense::click_and_drag`. A click still selects the container through `grabbed`. A drag goes through `box_drag` into `box_events`, bounded by `box_surface`, so it becomes a Box selection and nothing under the container can take it.
- When the panel has no box surface, the container body stays click-only. Leaf bodies are unchanged.
- Floating Window bodies and title senses (`window_senses`) stay click-only, so a drag still moves the egui window. Their layer sits above the panel, so nothing underneath can take that drag.
- The module docs and the `window_senses` doc now say this. README and `Claude.md` already said a drag on a container's background draws a box, so they are unchanged.

New test: `a_drag_on_the_background_of_a_container_over_another_widget_draws_a_box`, run for both Group and Window. The setup is a root container at (50, 50), 400 x 300, with z 5. Under it, and not its children, are a Label at (120, 120) and a Button at (300, 250). The test checks four things:

- A click over the Label selects the container.
- A drag from there selects `[3]`, the Button wholly inside the box.
- With Alt, the same drag selects `[1, 2, 3]`.
- The project is unchanged after both drags, so the Label did not move.

Red/green:

- Before the fix, the test failed with selection `[1]`, not `[3]`: the drag went to the Label.
- With the fix temporarily disabled (the container body back to click-only), it fails the same way. Output: `.scratch/tests/2026-12-05__canvas-select-and-ids/evidence/05-r2-mutation.txt`. `canvas.rs` was restored afterwards (`cmp` identical).

Verification (same command as above): the output is in `.scratch/tests/2026-12-05__canvas-select-and-ids/evidence/05-verification-r2.txt` and ends with `EXIT=0`.

- lib: 343 passed, 0 failed (the 342 from round 1 plus the new test).
- Integration: codegen_compiles 6, codegen_layout 1, format_v2 18 and mcp_stdio 6, all passed.
- `cargo clippy --all-targets -- -D warnings`: no warnings. `cargo fmt --check`: clean.

Consequence, untested: a container body now takes any drag on its rect. Where a container lies over the Canvas edge strips, a drag there draws a box instead of resizing the Canvas. Leaf bodies and widget strips already win over the edges in the same way, and the edges are registered first by design (see `canvas_edges`).

**Review round 2 (same reviewer, re-review of corrected diff):** REVIEWED, no findings; round-1 P2 fixed. Parent closed the timestamp gap by re-running cargo test (all targets: 343 lib + integration, 0 failed), clippy -D warnings and fmt --check on the final files: all clean (.scratch/tests/.../05-parent-verify.txt). Accepted with known limits (documented, untested): container overlapping the Canvas-edge strips box-selects instead of resizing the Canvas; background drag of a container inside a floating Window box-selects instead of moving the window; ScrollBox scrollbar click scrolls; Ctrl toggled mid-click can lose the click; no hover cursor on bodies; GUI not launched (headless harness only).

## Blockers / Challenges

No blockers. Challenges:

- **Hit order.** egui ranks the widgets of a layer by their first registration in a pass, and the later one wins a tie. A container's body has to sit above its own header or title but below its children. The fix registers its id early with a hover sense on `Rect::NOTHING` and updates it in `chrome`. egui's `Ui::new` uses the same trick. Hover senses skip the id-clash check, so there is no debug warning.
- **Floating Windows** live on their own Area layer. Their senses are registered on that layer through `Ui::new(...).layer_id(...)`, and `chrome` gets no body for them. egui draws the title bar after the content, so a separate title sense keeps a click there from collapsing the window.
- **Overflowing leaf content.** Content that overflows a leaf's rect could win the hit test through egui's thin-back-widget rule. A leaf's body rect is therefore the union of its rect and what it drew.
- **Test points.** The first runs put two test points in the wrong place: the resize-handle point needed the handle's 10 pt hit square, and the floating-window point needed the auto-sized window layout. Both were adjusted. An absolutely placed CollapsingHeader keeps its stored rect when closed, so the header test checks whether the child text is painted.

## Commits

- fda97ec feat: click a widget body to select it, Ctrl+click to use it (ticket 05)

## Time Spent

38m (ticket-start.js to ticket-complete.js)
