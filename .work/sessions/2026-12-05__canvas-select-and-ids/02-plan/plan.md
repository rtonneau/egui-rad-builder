# Implementation Plan

**Session:** canvas-select-and-ids
**Date:** 2026-12-06T07:29:06.736Z
**Estimated effort:** 1-2 days

## Strategy

Build the Name model first as pure, tested functions (no GUI), then let each consumer use it: codegen, the GUI inspector, the MCP server. The click-selects change in the canvas is independent of names and comes last, so the riskier egui hit-test work lands on top of a stable model.

## Tickets Overview

- **Ticket 1:** Name model: `Widget.name` (Typed name), validation, project-wide resolution of Auto names, rename / copy-suffix ops.
- **Ticket 2:** Codegen names state fields after the resolved Name (Window `<name>_open`); root snapshots unchanged.
- **Ticket 3:** GUI: inspector Name field (Auto marked, refusals in the status bar, undoable), parent picker shows Names.
- **Ticket 4:** MCP: `name` in add/update/import, Names returned by get_project, name problems in validate_project, any widget id parameter also accepts a Name; README.
- **Ticket 5:** Canvas: click on a body selects, drag moves, Ctrl/Cmd+click passes through, container background click selects and drag box-selects.

## Sequencing Rationale

Tickets 2-4 all read the resolver from ticket 1. Ticket 5 touches only `canvas.rs` (and docs) and can come last without blocking anything; it is last because it is the hardest to get right and must not be mixed with model changes in review.

## Risks & Mitigation

- **Risk:** the body sense steals input from nested children or from resize handles and strips → **Mitigation:** register body senses before children and before strips/handles so they lose the hit test to them; cover with canvas harness tests (click on nested child selects the child, handle drag still resizes).
- **Risk:** codegen output of existing projects changes unexpectedly → **Mitigation:** the existing snapshots (root widgets) must stay byte-identical; a new test pins the nested prefix.
- **Risk:** MCP id-or-name parameters break existing clients → **Mitigation:** numbers keep working as before; a string is only accepted where an id was; stdio tests cover both.

## Assumptions

- egui 0.33 lets a later `ui.interact` over a rect win over the body widget registered earlier in the same layer, and earlier registrations lose (as the existing strips rely on).
- Only Group, CollapsingHeader, Window and ScrollBox are visible containers (codes g, ch, w, sb); Layout kinds are skipped in Auto names; Columns/TabBar hold no children.
