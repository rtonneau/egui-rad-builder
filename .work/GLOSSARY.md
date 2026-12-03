# egui-rad-builder glossary

egui-rad-builder designs egui user interfaces as data (a Project of Widgets) and generates Rust/egui code from them, through a desktop GUI or an MCP server for AI agents.

<!-- Format adapted from mattpocock-skills' domain-modeling (GLOSSARY-FORMAT.md): https://github.com/mattpocock/skills.git -->

<!--
How to add a term (the moment it is resolved, not in a batch at the end):

**Term**:
One or two sentences: what it IS, not what it does.
_Avoid_: the other words people use for it

- Be opinionated: one word per concept; list the others under _Avoid_.
- Only terms specific to this project. General programming concepts and
  implementation details don't belong here: this is a glossary, not a spec.
- Group terms under "### <area>" subheadings once natural clusters emerge.
-->

## Language

**Container**:
A widget that can hold other widgets as its children: Group, CollapsingHeader, Window, ScrollBox, and the Layout kinds.
_Avoid_: parent widget, frame (a Frame is only how a Group is drawn)

**Layout kind**:
An invisible Container whose only job is to place its children in a Flow: Horizontal, Vertical, HorizontalWrapped, RightToLeft, Grid.
_Avoid_: layout container, layout widget

**Flow**:
Placement of a Container's children one after another, in list order, by egui's layout, ignoring their x/y.
_Avoid_: auto layout, stacking

**Absolute placement**:
Placement of a widget at its own x/y (canvas coordinates), as on the design canvas.
_Avoid_: free layout, manual position

**Format version**:
The integer `format_version` at the top of a project file; a file without it is version 1 (v0.2.2).
_Avoid_: schema version, file version

**Kind defaults**:
The size and props a widget kind starts with; they fill every field a project file leaves out.
_Avoid_: default props (when meaning the generic WidgetProps::default)
