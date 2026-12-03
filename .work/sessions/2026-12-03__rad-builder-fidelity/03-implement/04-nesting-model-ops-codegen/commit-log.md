# Ticket 04: nesting-model-ops-codegen

**Status:** ✅ Done

## Local Test Result

Verification Step, run from `C:\DEV\RUST\egui-rad-builder` (full output: `.scratch/tests/2026-12-03__rad-builder-fidelity/evidence/04-verification.txt`):

```
cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test
```

Result: exit status 0. fmt clean, clippy clean (`-D warnings`), `cargo test`: lib 150 passed (was 101 before this ticket; the new ones are the nesting tests in `project`, `ops`, `codegen`, `widget`, `app`), `tests/codegen_compiles.rs` 4 passed, `tests/format_v2.rs` 16 passed, `tests/mcp_stdio.rs` 2 passed, 0 failed, 0 ignored.

The compile test now has 33 modules (11 cases x single_file, separate_files, ui_only), the new case being `nested`. A forced recheck (`target/tmp/codegen_compiles/cases/src/lib.rs` deleted, so cargo re-checks all modules) passed: `evidence/04-codegen-compiles-forced-recheck.txt`.

Extra evidence (all under `.scratch/tests/2026-12-03__rad-builder-fidelity/evidence/`):

- `04-mutation-checks.txt`: 14 deliberate breakages of the new behaviour (container insets, offset subtraction, z order, delete/duplicate/set_parent/align/loader/draw order, in-place sort, drag and nudge carrying descendants); every one is caught by a new test.
- `04-e2e-label-positions.txt`: the generated UI-only code of a nested project run headless in a scratch crate (egui 0.33.3 only): all five probe labels (children of a Group, a CollapsingHeader in the Group, a ScrollBox, a Window, and a Group inside the Window) are drawn exactly at canvas origin + their canvas position.
- `04-container-hover-probe.txt`: the tooltip re-check carried forward from ticket 02 (see Review Notes).
- `04-compile-test-first-run.txt`: first run of the compile test with the nested case.

Not run: the GUI by hand (no interactive session here). The GUI changes are covered headless instead: `app::tests` drive the real `preview_panels_ui` for a frame sequence (list not sorted in place, a drag of a container moves its descendants by the same delta, nudge, delete and duplicate of a container with undo).

**Correction pass 1.** Verification Step re-run after the fixes (full output: `.scratch/tests/2026-12-03__rad-builder-fidelity/evidence/04-correction-pass-1-verification.txt`):

```
cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test
```

Result: exit status 0. fmt clean, clippy clean, `cargo test`: lib 156 passed (was 150), `tests/codegen_compiles.rs` 4, new `tests/codegen_layout.rs` 1, `tests/format_v2.rs` 16, `tests/mcp_stdio.rs` 2, 0 failed. The compile test was forced to recheck all 33 modules (`evidence/04-correction-pass-1-compile-forced-recheck.txt`). Other evidence in the same directory: `04-correction-pass-1-before.txt` and `04-correction-pass-1-after.txt` (positions of the probe labels before and after the fix, same three projects, headless egui 0.33.3), `04-correction-pass-1-mutation-checks.txt` (the reintroduced flaws are caught by the new tests). The probe test builds a small runner crate that depends on egui only: 12 s from an empty target directory, under a second afterwards.

## Review Notes

Implementer pass (before parent acceptance; no review rounds yet). Checked against the Acceptance Criteria:

1. Tree helpers: `Project::children` (list order), `descendants` (pre-order), `roots(area)`, `parent_of`, `is_container` (and `WidgetKind::is_container`: Group, CollapsingHeader, Window, ScrollBox), `draw_order`, `parent_problems()` (`ParentProblem`: UnknownParent, NotContainer, AreaMismatch, Cycle per widget on a cycle, with `Display` text for MCP). The helpers count only valid links (parent exists, is a container, same area, closes no cycle); a widget with a bad link is a root, so codegen and the GUI never drop a widget (tested for every problem kind).
2. Loader: a widget with `parent` and no `area` takes the area of its parent, or of the nearest ancestor that gives one, whatever the list order (test with the parent after the child and a cycle).
3. ops: `delete_widgets` (subtree, clears links to removed widgets), `duplicate_widgets` (subtree, remapped ids and parent links, root copy stays in its container, a widget listed with its container is copied once, z order of the children kept), `insert_copy`/paste drops a parent that is gone or in another area, `translate_widgets`, `move_widget_to`, `translate_descendants`, align and distribute (descendants follow the nearest listed ancestor; a listed descendant is aligned by the rule), `set_parent(id, parent, index)` (unknown ids, non-container, cycle by the stored links, area inheritance for the subtree, index among siblings counted without the widget, no list change when nothing changes), `move_among_siblings`, `set_area`, `outermost`, `ParentError`. `Editor` has `translate`, `move_to`, `set_parent`, `move_among_siblings`, `set_area`; each records one undo step and none when it fails or changes nothing (one test walks all of them).
4. Codegen: containers with children emit them inside the body, placed from a `let origin = ui.min_rect().min;` at the top of the body: Group (frame, set_min_size of the widget size minus the 2 x 7 margin, then title and children in the layout), CollapsingHeader, Window (inside the disabled scope when disabled), ScrollBox (also `ui.set_min_size(extent of the children)`, so it scrolls). Offsets are `child.pos - (container.pos + WidgetKind::content_inset)`; `Placement::Absolute { origin, offset }` keeps room for the flow variant of ticket 05. Childless containers are byte-identical to before (the four existing snapshots pass untouched); `nested_single_file.txt` is the new snapshot. The inset constants (Group 7,7; CollapsingHeader 18,21; Window 7,40.7; ScrollBox 0,0) live in `src/widget/mod.rs` and are checked against real egui layout by a headless test (`content_insets_match_the_egui_layout`), which also checks that `set_min_size` sets a ScrollArea's content size.
5. GUI: the in-place `sort_by_key(z)` is gone; the canvas draws by `Project::draw_order()` (parents before children, siblings by z, list never reordered). Moving a container (canvas drag via `draw_at`, inspector x/y, arrow-key nudge) moves its descendants; inspector Delete and the area picker go through `ops::delete_widgets`/`ops::set_area`.
6. Compile test: `support::nested_project()` (every container with children, a Group in a CollapsingHeader in a Group, a ScrollBox in a Window, a Window in a Group, disabled Group/CollapsingHeader/ScrollBox/Window, a disabled child, a lower-z child, a container in the Left panel), in all three formats, plus `the_nested_fixture_reaches_every_container_path`. Unit tests for every op above.

Decisions worth the parent's attention:

- Codegen emits roots and siblings in z order (equal z keeps list order). Without it the GUI change would have regressed: the GUI used to sort the list by z every frame, so a "bring to front" showed up in the generated order; ADR 0003 says z only orders absolutely placed siblings. Existing fixtures have z = id = list order, so no snapshot changed.
- Carried forward from ticket 02: the Window tooltip. Probed with egui 0.33.3 (a tooltip on each container, six kinds of children): the Window response shows its tooltip over its whole rect including Button, TextEdit, Checkbox, selectable Button and Slider children; Group and ScrollBox too; a CollapsingHeader's tooltip covers its header row only (the body is not part of `header_response`). No fix needed; documented in the `codegen.rs` module docs. Columns holds no children in this ticket.
- Duplicate returns the ids of the copies of the listed widgets only (not of their descendants); the MCP `duplicate_widgets` tool therefore still returns only those widgets.
- Clipboard copy/paste is still one widget (a pasted container comes without its children); only Duplicate copies a subtree.

Parent (before implementation): base `b2ed6ba2ff114401fdfa90d1da9b4533511e3c9c`; pre-existing changes: only gps session state under `.work/` (owned by the gps scripts). Mode: delegate (implementer general-purpose, model opus, effort xhigh); recovery passes used: 0.

Parent review round 1: independent reviewer (fresh agent, opus, effort xhigh; base b2ed6ba) confirmed the criteria and reported:
- P2 `src/codegen.rs` `place()` / Group branch: child scopes inherit the `ui.horizontal` layout (left_to_right, Align::Center) of a horizontal Group, so unsized children are vertically centred, and ScrollArea content inside may get a wrong origin. Disposition: accepted, fix now (top-down layout on child scopes or emit children outside the wrapper) plus a headless position probe for a horizontal Group (Label + ScrollBox child).
- P3 CollapsingHeader content inset fixed while the title can be enlarged via `text_size`. Disposition: accepted; measure if cheap, else document as a known limitation.
- P3 (pre-existing) inspector Delete and Area picker record no undo step. Disposition: accepted, fix now (subtree delete makes it matter more).
- P3 (pre-existing) align/distribute/match size record an undo step on no-op. Disposition: deferred (outside scope; ops behaviour unchanged by this ticket).
- P3 (pre-existing) second and later roots in a dock panel may be offset by the first root's height (origin taken from an advanced cursor). Disposition: check headlessly in this pass and fix if real (codegen placement is this ticket's area).
Correction pass 1 of 1 started (same implementer, continued context).

**Correction pass 1.** Findings of the review, in the order given:

1. P2, absolute children inside a horizontal Group. Reproduced first: with `horizontal` set, a Label 40 high at canvas y 110 was painted 12.5 points low, a Heading 50 high 14.5 low, and the ScrollBox content origin 42.5 low (`04-correction-pass-1-before.txt`). Fix: the layout of a Group arranges its title and the separator only. Children are emitted after it, in the frame (whose layout is the vertical one it inherits), never inside `ui.horizontal`; a vertical group no longer wraps its title in `ui.vertical` either, since that was the frame's own layout. Chosen over `.layout(top_down)` on every placed scope because it leaves every other placed widget byte-identical. The canvas in `app.rs` already draws children as widgets of their own (peers in the panel `ui`, at canvas position, never inside the group's layout), so nothing changed there; `a_horizontal_group_does_not_change_how_the_canvas_draws_its_children` pins that (and checks that its measurement can see a layout change). New `tests/codegen_layout.rs` generates UI-only code for a horizontal Group (Label, Heading, ScrollBox with a Label), a nested project (every container kind, a Group in a Window, a CollapsingHeader in a Group), four header title sizes and two dock panels, builds a runner crate depending on egui only, runs the code headless and asserts that every label is painted at the origin of its area plus its canvas position (within 0.1 point, 1 point for the large header titles); a control with hand-written code that has the old flaw makes sure the probe sees it.
2. P3, CollapsingHeader inset. Cheap, so derived: the header row is `max(18, 1.163 * text_size + 1.55)` plus 3 points of spacing (a fit to egui 0.33.3, within 0.7 point from title size 15 to 64 at 1, 1.5 and 2 pixels per point; before, a size 32 title put the children 21 points too high). It is `Widget::content_inset()` (the kind constants stay in `WidgetKind::content_inset`), used by codegen for the offset of children; `collapsing_header_inset_follows_the_title_size` measures real egui for ten sizes at three pixel ratios, and the codegen module docs state the limit (other fonts or styles move the body). The GUI has no use for the inset yet: it draws children as peers at their canvas positions; ticket 06 reads `Widget::content_inset` for the same placement.
3. P3, inspector undo. Delete and the Area picker now go through `delete_widget` and `move_to_area`, which `push_undo()` first; the picker no longer snaps the position inside the closure before the snapshot (it snaps after it, with the children following), so undo restores the exact old position. Two tests click the real buttons headlessly (the Delete button; the Area combo box and its Top entry) and undo once.
4. P3, second and later roots of a dock panel. Real (pre-existing): in a Left panel, roots at y 10, 100 and 160 were painted at 12, 130 and 308; in a Top panel a second root beside the first was 28 points low. `ui.min_rect().min` was read in the `push_id` child of each widget, after the cursor of the panel had moved on. Fix: each panel that has widgets reads `let origin = ui.min_rect().min;` once, first thing, and its widgets use `origin` (same as containers). The four existing snapshots changed only by that (checked: HEAD text plus the origin line and `origin +` for `ui.min_rect().min +` equals the new text); `nested_single_file.txt` changed by the dropped `ui.vertical` wrapper. Probe: `left_panel` and `top_panel` in `tests/codegen_layout.rs`.

Not changed, as instructed: the no-op undo behaviour of align, distribute and match size.

Parent re-review and acceptance: fresh reviewer (opus, effort xhigh; base b2ed6ba, corrected diff) confirmed all accepted round-1 findings resolved (horizontal Group, CollapsingHeader inset fit, inspector undo, dock-panel roots), snapshot changes only the intended `origin` lines, the `tests/codegen_layout.rs` probe sound, and no new regressions (no findings). Carried forward: ticket 06 aligns the designer's dock-panel origin (`clip_rect().min`) with the generated one (`min_rect().min`, 8,2 further in); ticket 08 makes MCP `update_widget` x/y move a container's subtree and refreshes stale MCP texts; GUI copy/paste of a container still drops its children (ticket 07, drag and drop/clipboard); align/distribute/match-size no-op undo stays deferred. Parent re-ran the Verification Step: exit 0; lib 156, codegen_compiles 4, codegen_layout 1, format_v2 16, mcp_stdio 2 (`.scratch/tests/2026-12-03__rad-builder-fidelity/04-parent-verify.txt`). Accepted. Correction passes used: 1 of 1. Requested/actual model: opus (heavy), effort xhigh.

## Blockers / Challenges

No blocker. Notes for the parent:

- `src/mcp/mod.rs` is not in this ticket's file list and is untouched, so until ticket 08: an MCP `update_widget` x/y change of a container does not move its descendants (ADR 0001 consequence; `Editor::move_to` / `translate` are there for it), and the texts of `delete_widgets` ("removed" now counts descendants), `duplicate_widgets` and the `describe_format` schema (`parent`: "not used yet") are stale.
- `cargo doc --no-deps` fails on three unresolved intra-doc links that already existed in `src/mcp/mod.rs` (`Workspace`, `RadBuilderMcp`, `Editor`); the links added by this ticket resolve. CI does not run `cargo doc`.
- Found while checking finding 4 (not changed, pre-existing): for dock panels the designer and the generator disagree on the origin. The GUI draws a panel's widgets from `ui.clip_rect().min` (the corner of the panel rect, e.g. (0, 20) for a Left panel under a Top panel), the generated code from `ui.min_rect().min` (the content origin, the panel's inner margin (8, 2) further in). A widget at (10, 10) in a panel is therefore 8 and 2 points further right and down in a generated app than in the designer, nested or not. The canvas of the central panel agrees (both use `min_rect().min`). Needs a decision (move the GUI to the content origin, or have the generator subtract the margin) and belongs with ticket 06, which rebuilds the canvas drawing.
- Windows with equal titles share an egui id (`Window::new(title)`); existing behaviour, not changed.

## Commits

- c008123 feat: widget nesting with subtree ops and nested codegen (ticket 04)

## Time Spent

1h 05m (ticket-start.js to ticket-complete.js)
