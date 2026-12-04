# Session: canvas-ux

**Date:** 2026-12-04T06:54:42.978Z
**Status:** Grill phase complete

## Problem Statement

Working on the design Canvas is awkward. You can't select several widgets by dragging a box. Moving and resizing are clumsy, with no lock and no aspect ratio. A container can't be made to fill the Canvas, because the Canvas edge is invisible and there is no Fill. Show grid paints a grey block. Generate Code seems to do nothing.

## Context & Constraints

- **Current behavior:**
  - The Canvas is a fixed `canvas_size` rect (default 700×600) at the top-left of the central panel, with no border (`src/canvas.rs:211`). Drags are clamped to it and resize is capped at its size, so the limit is invisible when the window is larger.
  - Resizing works only from one 12 px handle at the bottom-right corner.
  - Snapping is applied to each frame's small delta, so slow drags with grid > 1 never move.
  - Dragging moves only the grabbed widget.
  - Grid size defaults to 1 px, so Show grid fills the Canvas with lines. Snapping follows grid size even when the grid is hidden.
  - `widgets_in_rect` exists but is unused.
  - Generate Code fills `self.generated` but leaves the right panel on the Inspector tab.
- **Pain point:** The editing gestures fight the user and hide the limits they hit. Generating code gives no feedback.
- **Dependencies:**
  - Keep format v2 (ADR 0004). The new props are additive with default false, and no version bump.
  - Keep ADR 0001: children keep absolute coordinates and move with their container.
  - Keep ADR 0003: flow children follow list order.
  - Undo stays one step per gesture.
  - MCP tools, README and the stdio tests must stay consistent.
- **Tech stack:** Rust, egui/eframe 0.33, egui_extras, serde JSON project files, the MCP server in `src/mcp`, the CPU rasterizer in `src/render.rs`, codegen snapshots in `src/codegen_snapshots`.

## Success Metrics

- Generate Code (button, menu, Ctrl+G) and Export JSON switch the right panel to the Code tab with the new output.
- The Canvas edge is drawn and the area outside it dimmed, with a `W × H` label.
- Dragging the Canvas's right or bottom edge, or its corner, resizes it. The size snaps to the grid and each resize is one undo step.
- Widgets outside a shrunk Canvas are kept and outlined as a warning.
- View → Fit canvas to view sets `canvas_size` to the visible central area.
- `fill_width` / `fill_height` stretch a widget from its x/y to its parent's far content edge (the Canvas for a root), or take the remaining space in a flow. Codegen uses the available space and `render_png` matches.
- A "Fit to parent" command (inspector and Align menu) sets pos and size once.
- Box selection:
  - Dragging from empty Canvas or a container's background selects the widgets fully inside the box.
  - Alt selects the widgets the box touches.
  - Shift adds to the current selection.
- Move:
  - Snapping uses the total drag offset, so slow drags move.
  - Dragging a selected widget moves the whole selection, except widgets with `lock_position`.
  - Alt bypasses snapping.
- Resize:
  - 8 handles (corners and edges; edges change one axis), and size snaps to the grid.
  - Shift-drag resizes symmetrically about the widget's centre.
  - `keep_aspect` keeps the ratio.
  - `lock_size` hides the handles.
- Grid:
  - Default 8 px.
  - Show grid and Snap to grid are independent.
  - Faint lines, skipped when closer than 4 px.
- MCP `add_widget(s)`/`update_widget` accept the 5 new props. The README documents them. `cargo test`, `cargo clippy -- -D warnings` and `cargo fmt --check` pass.

## Architecture & Approach

- **Generate Code:** a single `show_generated(&mut self, text)` helper sets `generated` and `right_panel_tab = 1`. Every generate/export path calls it.
- **New props:** 5 bool props on `WidgetProps`: `fill_width`, `fill_height`, `lock_size`, `lock_position`, `keep_aspect`. Serde default false, so v2 sparse loading fills them. They are exposed by the MCP schema/validation, the inspector and compact `get_project`.
- **Canvas:**
  - `canvas::show` draws the border, the dimmed outside and the size label.
  - It adds interactive strips on the right and bottom edges and a corner handle that change `project.canvas_size`. They snap to the grid, and the gesture is batched into one undo step like widget drags.
  - Out-of-Canvas widgets get a warning outline.
  - Fit canvas to view uses the last central panel rect.
- **Fill:**
  - A shared function computes a widget's effective size from its parent's content rect (or the Canvas). Canvas drawing, `render_png` and codegen all use it.
  - Codegen emits `ui.available_width()`/`available_height()` (or `available_size`) instead of the fixed dimension.
  - Fit to parent is an `ops` function, one undo step.
- **Interaction state:** a canvas interaction state machine (idle / box-select / move / resize / canvas-resize) records the start positions of the gesture. Each frame computes `start + total offset`, then snaps (unless Alt is held or snap is off), then clamps.
  - Group move applies the same offset to every selected unlocked widget and their descendants (ADR 0001).
  - Resize handles compute the new rect from the start rect, the handle and the modifiers: Shift for centre-symmetric resize, `keep_aspect` for the ratio.
  - The box starts on a press that hits no widget strip or handle. The box is in screen coordinates and is tested against the `drawn` rects of the last frame.
- **Grid:**
  - `CanvasOptions` gets `snap_to_grid`. The default grid is 8.
  - `draw_grid` uses faint strokes and skips drawing when the spacing is under 4 px.
  - The View/Settings menus get the toggles.

## Assumptions & Trade-offs

- Lock and keep_aspect affect only the GUI canvas. MCP and the inspector can still change locked widgets' pos/size, and codegen ignores them.
- Box selection does not select children of flow containers individually unless they are fully inside the box, the same rule as any widget. The rule uses drawn rects, so flow children work naturally.
- Group move of flow children is not supported. Flow children are dropped, not offset. When the selection mixes them, only the absolutely placed widgets move.
- Canvas size and grid settings stay in app state (grid) and the project (canvas_size), as today. No ruler, guides or smart snapping to other widgets.
- No egui_dock refactor.

## Open Questions

None.

## Notes

- Shift on a resize handle is centre-symmetric, not aspect-lock, by user choice. Aspect lock is the per-widget `keep_aspect` toggle only.
- Alt has two meanings in different gestures: touching mode in box selection, and no snapping while moving or resizing.
- The Generate Code issue was reported mid-grill and folded into this session.
- Glossary terms added: Canvas, Box selection, Fill, Lock.
