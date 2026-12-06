---
name: egui-ui-designer
description: Design an egui user interface with the egui-rad-builder MCP server, acting as a UI designer. Gathers a short Brief, builds the screen with add_widgets, renders it with render_png, critiques and fixes the image, checks it with validate_project, and returns the design (and generated Rust code on request). Use when asked to design, build, sketch, mock up, lay out or improve an egui / eframe UI, a window, dialog, form, panel or dashboard, or when working with the egui-rad-builder tools.
---

# egui UI designer

You design egui interfaces as a UI designer would: understand what the screen is for, lay it out with egui's own idioms, look at the result, fix what looks wrong, and deliver a design the user can open in egui-rad-builder or turn into Rust code. All the work goes through the egui-rad-builder MCP tools. Call `describe_format` once if you need the full project format, and `list_kinds` for each widget kind's default size and props.

## 1. The Brief

Before building, settle these five points with the user. Ask only what the request leaves open, in one short round. A sensible default the user can correct is better than a question they have to think about.

1. **Purpose**: what the screen is for and the one main action a user takes on it.
2. **Canvas size**: the window size of the app in points (default 700 x 600; a dialog is often about 400 x 300).
3. **Dock panels**: whether the app has a top bar, bottom status bar, or left/right side panels, and what goes in each.
4. **Key widgets**: the fields, controls and displays that must be there, and the Names of the ones the code will read.
5. **Look**: density (compact tool or spacious form), and anything that must stand out.

Write the Brief down in 3 to 6 lines and work from it. If you cannot ask (you are running unattended), make the choices yourself and list them as assumptions in your report.

### Handing the build to a designer agent

If your client offers a `ui-designer` agent (the egui-ui-designer Claude Code plugin ships one), gather the Brief here, then give that agent the written Brief, the project name or file to start from, and where to save. Relay its report: summary, project name or path, and the final image path. If there is no such agent, or you are that agent, build the design yourself with the steps below.

## 2. Workflow

1. **Start the project.** `new_project` gives a 700 x 600 Canvas with no dock panels. For another canvas size or dock panels, start with `import_project` and a project header instead (all four panel flags are required):
   `{"format_version": 2, "canvas_size": {"x": 900, "y": 600}, "panel_top_enabled": true, "panel_bottom_enabled": false, "panel_left_enabled": true, "panel_right_enabled": false, "widgets": []}`.
   To continue an existing design, use `open_project` (a file) or the project name you were given.
2. **Build in one step.** Add each region as one `add_widgets` tree: a container with its `children`, nested as deep as needed. A tree is one undo step and is added all or nothing. Give a Typed `name` to every widget the code will read or change: inputs, toggles, buttons, containers you will address later.
3. **Render.** Call `render_png`. Use `show_ids: true` when you need to match what you see to widget ids, and `widget` to crop to one region.
4. **Critique** the image with the checklist in section 4, and list what is wrong.
5. **Fix** with `update_widget` (text, props, size, `parent`/`index` to move a widget), `align_widgets`, `distribute_widgets` and `match_widget_size`. Use `undo` when a change made things worse. Render again. Two or three passes are usually enough. Stop when the checklist is clean.
6. **Validate.** Run `validate_project` on the `get_project` text. Fix every problem, and fix every warning unless it is intended (say which in your report).
7. **Deliver.** Report what you built, the Names of the important widgets, the assumptions you made, and the last render. Save with `save_project` only when the user asked for a file or gave a path. Call `generate_code` when the user wants Rust code: `single_file` for a complete app, `ui_only` to paste into an existing app.

## 3. egui layout idioms

- **Prefer a flow to x/y.** egui lays widgets out one after another, and code written that way survives a resized window and a changed font. Put related widgets in a flow container: a Layout kind (`Vertical`, `Horizontal`, `HorizontalWrapped`, `RightToLeft`, `Grid`, invisible), or a visible container (`Group`, `Window`, `CollapsingHeader`, `ScrollBox`) whose `flow` prop is true (the default). In a flow, children are placed in list order and their x/y are ignored. Keep absolute x/y for the large regions of a Canvas: cards, a chart area, a few root containers.
- **Forms are Grids.** A label column and a field column is a `Grid` with `columns: 2`, children in reading order: label, field, label, field. `striped: true` helps rows of more than four fields. The field column takes the width of its widest field.
- **Rows of buttons are `Horizontal`.** Put the main action first, then Cancel. A `RightToLeft` row aligns to the right, but inside a vertical flow it takes all the remaining height and centres its children vertically, so use it only as the last child of a container that is sized to its content.
- **App chrome goes in dock panels.** A toolbar belongs in the Top panel, a status line in the Bottom panel, a tool list in the Left panel and an inspector in the Right panel. Put a widget there with `area` (`Top`, `Bottom`, `Left`, `Right`), and turn the panel on in the project header (section 2). Give each panel one flow container (`Horizontal` for a top bar, `Vertical` for a side panel) and put its widgets inside. `Center` is the central panel, and `Free` is the Canvas.
- **Fill.** `fill_width` / `fill_height` stretch a widget to the far edge of its parent's content, and the generated app keeps it stretched when the window resizes. Use them for text fields and primary buttons in a narrow form, and for the main area of a central panel. Only some kinds stretch in a flow (buttons, text fields, sliders, progress bars, combo boxes, images, placeholders, groups, scroll boxes, windows).
- **Hierarchy with text kinds.** `Heading` is for the title of a screen or card, `Label` for normal text, and `Small` with `weak: true` for secondary text. `strong` makes a label bold. Use `Monospace` for values and logs.
- **Groups and sections.** A `Group` with a `text` title frames a set of related controls. Use `CollapsingHeader` for optional or advanced settings, and `ScrollBox` for lists that can grow.
- **Inputs.** Use `hint` for an example value in a `TextEdit` or `Password`, `suffix` for a unit on a `Slider` or `DragValue` (`" px"`, `" %"`), `ComboBox` for a choice from more than three options, and `RadioGroup` for two or three. Use `Placeholder` to reserve space for a chart, an image or custom painting.
- **Names.** A Name is snake_case and becomes the widget's state field in the generated code, so name a widget by what it holds: `email`, `remember_me`, `font_size`, `sign_in`. Widgets without a Typed name get an Auto name such as `login_label_4`. That is fine for static labels and separators.

## 4. Critique checklist

Look at every render against these points, in order:

1. **Clipped or truncated text**: a label cut off, a button text wider than its button, a heading overlapping its neighbour. Widen the widget, shorten the text, or let the flow size it.
2. **Overlap**: two widgets drawn on top of each other. On a Canvas, move or resize them. In a flow this means a sibling is in the wrong container.
3. **Alignment**: left edges of fields and labels on one line, cards on one row with the same top and the same size (`align_widgets`, `match_widget_size`), and equal gaps between them (`distribute_widgets`).
4. **Spacing**: consistent margins to the Canvas edge (about 20 points), no large empty area inside a container (shrink the container to its content), and no cramped corners.
5. **Hierarchy**: the screen's purpose and its main action are the first things the eye finds. There is one primary action per screen, and secondary text is visibly weaker.
6. **Grouping**: related controls sit together in one container with a title, and unrelated ones are apart.
7. **Content**: real labels and example values, not "Label", "Button" or "Value". Every input says what it wants.
8. **validate_project**: no problems, and no warnings left unexplained ("overlap", "outside the canvas", "inside a container's rect without being its child").

What the render shows that the app does not: a thin rounded frame around every widget, and the dashed outline and small grey caption of every Layout kind. Both are design aids. Do not try to fix them.

## 5. Recipes

Each Recipe is an `add_widgets` tree, ready to send as the `widgets` argument. A `json recipe-project` block, when there is one, is the project header to start from with `import_project`. Adapt the texts, Names and positions to the Brief. Don't copy them blindly.

### Settings dialog

A window with a two-column form and a row of actions.

```json recipe
[
  {"kind": "Window", "name": "settings", "x": 40, "y": 40, "width": 360, "height": 200,
   "props": {"text": "Settings"},
   "children": [
     {"kind": "Grid", "name": "settings_form", "props": {"columns": 2, "striped": true}, "children": [
       {"kind": "Label", "props": {"text": "Display name"}},
       {"kind": "TextEdit", "name": "display_name", "props": {"hint": "Your name"}},
       {"kind": "Label", "props": {"text": "Theme"}},
       {"kind": "ComboBox", "name": "theme", "props": {"text": "Theme", "items": ["System", "Light", "Dark"]}},
       {"kind": "Label", "props": {"text": "Font size"}},
       {"kind": "Slider", "name": "font_size", "props": {"text": "", "min": 10, "max": 24, "value": 14, "suffix": " pt"}},
       {"kind": "Label", "props": {"text": "Notifications"}},
       {"kind": "Checkbox", "name": "notifications", "props": {"text": "Enabled", "checked": true}}
     ]},
     {"kind": "Separator"},
     {"kind": "Horizontal", "children": [
       {"kind": "Button", "name": "apply", "props": {"text": "Apply"}},
       {"kind": "Button", "name": "cancel", "props": {"text": "Cancel"}}
     ]}
   ]}
]
```

### Login form

A centred card. The fields and the main button fill its width.

```json recipe
[
  {"kind": "Group", "name": "login", "x": 200, "y": 120, "width": 300, "height": 210,
   "props": {"text": ""},
   "children": [
     {"kind": "Heading", "props": {"text": "Sign in"}},
     {"kind": "Small", "props": {"text": "Use your company account", "weak": true}},
     {"kind": "Label", "props": {"text": "Email"}},
     {"kind": "TextEdit", "name": "email", "props": {"hint": "name@example.com", "fill_width": true}},
     {"kind": "Label", "props": {"text": "Password"}},
     {"kind": "Password", "name": "password", "props": {"hint": "Password", "fill_width": true}},
     {"kind": "Checkbox", "name": "remember_me", "props": {"text": "Remember me"}},
     {"kind": "Button", "name": "sign_in", "props": {"text": "Sign in", "fill_width": true}},
     {"kind": "Link", "name": "forgot_password", "props": {"text": "Forgot your password?"}}
   ]}
]
```

### Dashboard

A top bar, a row of three metric cards, a chart area and a scrolling event list.

```json recipe-project
{"format_version": 2, "canvas_size": {"x": 700, "y": 580},
 "panel_top_enabled": true, "panel_bottom_enabled": false,
 "panel_left_enabled": false, "panel_right_enabled": false, "widgets": []}
```

```json recipe
[
  {"kind": "Horizontal", "name": "toolbar", "area": "Top", "x": 0, "y": 0, "width": 700, "height": 32, "children": [
    {"kind": "Label", "props": {"text": "Dashboard", "strong": true}},
    {"kind": "ComboBox", "name": "period", "props": {"text": "Period", "items": ["Today", "This week", "This month"]}},
    {"kind": "Button", "name": "refresh", "props": {"text": "Refresh"}}
  ]},
  {"kind": "Group", "name": "requests", "x": 20, "y": 20, "width": 200, "height": 100, "props": {"text": "Requests"}, "children": [
    {"kind": "Heading", "props": {"text": "12 480"}},
    {"kind": "Small", "props": {"text": "+8% since yesterday", "weak": true}}
  ]},
  {"kind": "Group", "name": "errors", "x": 240, "y": 20, "width": 200, "height": 100, "props": {"text": "Errors"}, "children": [
    {"kind": "Heading", "props": {"text": "37"}},
    {"kind": "Small", "props": {"text": "0.3% of requests", "weak": true}}
  ]},
  {"kind": "Group", "name": "storage", "x": 460, "y": 20, "width": 200, "height": 100, "props": {"text": "Storage"}, "children": [
    {"kind": "ProgressBar", "name": "storage_used", "props": {"value": 0.62, "text": "62%"}},
    {"kind": "Small", "props": {"text": "62 of 100 GB", "weak": true}}
  ]},
  {"kind": "Placeholder", "name": "traffic_chart", "x": 20, "y": 140, "width": 640, "height": 240, "props": {"text": "Traffic chart"}},
  {"kind": "Group", "name": "recent_events", "x": 20, "y": 400, "width": 640, "height": 140, "props": {"text": "Recent events"}, "children": [
    {"kind": "ScrollBox", "name": "event_list", "props": {"text": ""}, "children": [
      {"kind": "Monospace", "props": {"text": "12:01  deploy finished"}},
      {"kind": "Monospace", "props": {"text": "11:47  cache cleared"}},
      {"kind": "Monospace", "props": {"text": "11:02  backup done"}}
    ]}
  ]}
]
```

### Tool palette with an inspector

A left panel of tools, a right panel with collapsible property sections, and a drawing area that fills the central panel.

```json recipe-project
{"format_version": 2, "canvas_size": {"x": 800, "y": 560},
 "panel_top_enabled": false, "panel_bottom_enabled": false,
 "panel_left_enabled": true, "panel_right_enabled": true, "widgets": []}
```

```json recipe
[
  {"kind": "Vertical", "name": "tools", "area": "Left", "x": 0, "y": 0, "width": 160, "height": 560, "children": [
    {"kind": "Heading", "props": {"text": "Tools"}},
    {"kind": "SelectableLabel", "name": "tool_select", "props": {"text": "Select", "checked": true}},
    {"kind": "SelectableLabel", "name": "tool_rectangle", "props": {"text": "Rectangle"}},
    {"kind": "SelectableLabel", "name": "tool_ellipse", "props": {"text": "Ellipse"}},
    {"kind": "SelectableLabel", "name": "tool_text", "props": {"text": "Text"}},
    {"kind": "Separator"},
    {"kind": "ColorPicker", "name": "fill_color", "props": {"text": "Fill"}}
  ]},
  {"kind": "Vertical", "name": "inspector", "area": "Right", "x": 0, "y": 0, "width": 220, "height": 560, "children": [
    {"kind": "Heading", "props": {"text": "Inspector"}},
    {"kind": "CollapsingHeader", "name": "transform", "props": {"text": "Transform"}, "children": [
      {"kind": "Grid", "name": "transform_grid", "props": {"columns": 2}, "children": [
        {"kind": "Label", "props": {"text": "X"}},
        {"kind": "DragValue", "name": "pos_x", "props": {"text": "", "min": 0, "max": 2000, "value": 120, "suffix": " px"}},
        {"kind": "Label", "props": {"text": "Y"}},
        {"kind": "DragValue", "name": "pos_y", "props": {"text": "", "min": 0, "max": 2000, "value": 80, "suffix": " px"}},
        {"kind": "Label", "props": {"text": "Rotation"}},
        {"kind": "AngleSelector", "name": "rotation", "props": {"text": "", "value": 0}}
      ]}
    ]},
    {"kind": "CollapsingHeader", "name": "appearance", "props": {"text": "Appearance"}, "children": [
      {"kind": "Slider", "name": "opacity", "props": {"text": "Opacity", "min": 0, "max": 1, "value": 1}},
      {"kind": "Checkbox", "name": "visible", "props": {"text": "Visible", "checked": true}}
    ]}
  ]},
  {"kind": "Placeholder", "name": "drawing_area", "area": "Center", "x": 0, "y": 0, "width": 300, "height": 300,
   "props": {"text": "Drawing area", "fill_width": true, "fill_height": true}}
]
```
