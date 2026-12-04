# Implementation Plan

**Session:** canvas-ux
**Date:** 2026-12-04T07:03:07.361Z
**Estimated effort:** 2 days

## Strategy

Start with the quick visible fix (Generate Code), then the grid/snap foundation that every gesture uses. Next, add the 5 new props as plain data so later tickets only add behaviour. Then the Canvas edge and size, the move/resize gestures (which use the locks and keep_aspect), box selection, and finally Fill. Fill touches codegen, render_png and snapshots, so it goes last, on a stable canvas.

## Tickets Overview

- **Ticket 1:** Generate Code / Export JSON switch the right panel to the Code tab.
- **Ticket 2:** Grid: default 8 px, separate Snap to grid toggle, faint lines skipped under 4 px. Snapping uses the total drag offset; Alt bypasses it.
- **Ticket 3:** The 5 new props (`fill_width`, `fill_height`, `lock_size`, `lock_position`, `keep_aspect`) in the model, the inspector, the MCP schema/validation and the README, with no behaviour yet beyond serialization.
- **Ticket 4:** Canvas edge: border, dimmed outside, `W × H` label. Edge and corner drag resizes `canvas_size` (snapped, one undo step). Out-of-Canvas widgets get a warning outline. View → Fit canvas to view.
- **Ticket 5:** Move and resize:
  - Dragging a selected widget moves the whole selection, skipping `lock_position`.
  - 8 handles, and size snaps to the grid.
  - Shift-drag resizes symmetrically about the centre.
  - `keep_aspect` keeps the ratio; `lock_size` hides the handles.
- **Ticket 6:** Box selection: fully-inside by default, Alt for touching, Shift to add. Starts on empty Canvas or a container background.
- **Ticket 7:** Fill:
  - `fill_width`/`fill_height` on the Canvas, in `render_png` and in codegen (available space).
  - Fit to parent command (inspector and Align menu).
  - Snapshots and MCP stdio coverage.

## Sequencing Rationale

- Ticket 1 is independent and delivers immediate value.
- Ticket 2 rewrites the drag arithmetic (start + offset, then snap) that Tickets 4, 5 and 6 build on.
- Ticket 3 puts the props in place so Tickets 5 and 7 only add behaviour.
- Ticket 4 gives the Canvas a visible edge before gestures clamp to it.
- Ticket 6 needs the gesture state from Ticket 5 to tell a box drag from a widget drag.
- Ticket 7 changes codegen output and is the most cross-cutting, so it goes last.

## Risks & Mitigation

- **Risk:** egui hit-testing between the box selection, widget strips, handles and interactive leaf widgets conflicts, and a press starts the wrong gesture. → **Mitigation:** register the background (box) sense first, so strips and handles registered later win. Add headless tests in `canvas.rs`/`app.rs` that press at known points and assert which gesture started.
- **Risk:** Fill semantics in codegen differ from the canvas drawing. → **Mitigation:** one shared size function, plus tests comparing canvas `drawn` rects and `render_png` against the generated layout, the same pattern as the existing absolute-children test.
- **Risk:** Changing the default grid (1 → 8) changes existing tests that assume grid 1. → **Mitigation:** tests set `grid_size` explicitly. Update only the tests that relied on the default.
- **Risk:** Group move and ADR 0001 make descendants move twice when both a container and its child are selected. → **Mitigation:** skip selected widgets whose ancestor is also selected, and add a test.

## Assumptions

- egui 0.33 APIs (`ui.interact`, modifiers, `available_width`) are enough. No new dependency is needed.
- Grid settings stay in app state; `canvas_size` stays in the project.
- Lock and keep_aspect are GUI-only, and codegen ignores them.
