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

**Canvas**:
The design surface for the Center and Free areas: a rect of `canvas_size` that stands for the window of the generated app. Its edge is drawn and the space outside it is dimmed.
_Avoid_: central panel, view (the central panel can be larger than the Canvas)

**Box selection**:
Selecting widgets by dragging a rectangle from empty Canvas or a container's background. It selects the widgets fully inside the rectangle, or every widget it touches while Alt is held. Shift adds to the current selection.
_Avoid_: marquee, rubber band, lasso

**Fill**:
The `fill_width` / `fill_height` props: the widget stretches from its own x (or y) to the far edge of its parent's content (the Canvas for a root), and the generated code uses the space left.
_Avoid_: stretch, expand, full size

**Name**:
A widget's unique snake_case identifier in the project; it names the widget's generated state field and can address the widget in MCP tools. It is either a Typed name or an Auto name.
_Avoid_: label (a Label is a widget kind), id (the numeric WidgetId), identifier

**Typed name**:
A Name the user (or an agent) set explicitly; it is stored in the project file and never changes on its own.
_Avoid_: custom name, user name

**Auto name**:
The Name of a widget without a Typed name, derived on the fly from its parent chain and its kind and id (e.g. `w2_g5_text_7`); never stored.
_Avoid_: default name, generated name

**Lock**:
The `lock_size` / `lock_position` props: they stop the Canvas from resizing or moving the widget. The inspector and MCP can still change it, and codegen ignores them.
_Avoid_: pin, freeze

### Designer

**Designer skill**:
The one SKILL.md (`egui-ui-designer`) that teaches an agent to design an egui UI with the MCP tools: Brief, build, render, critique, fix. It ships as a Claude Code skill, as the MCP prompt `design_ui` and as an MCP skill.
_Avoid_: designer prompt, UI guide

**Brief**:
The short written statement of what to design (purpose, canvas size, dock panels, key widgets, look) that the Designer skill gathers from the user before building.
_Avoid_: spec, requirements

**Recipe**:
A ready `add_widgets` tree in the Designer skill for a common screen (settings dialog, login form, dashboard, tool palette with inspector).
_Avoid_: template (reserved for a future project template feature), snippet
