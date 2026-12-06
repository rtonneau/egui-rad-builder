# egui-rad-builder

`egui-rad-builder` is an early-stage RAD GUI builder for Rust [`egui`](https://github.com/emilk/egui) applications. It provides a visual drag-and-drop canvas, widget inspector, JSON project save/load, and Rust code generation for `eframe`/`egui` apps.

Current crate version: `0.2.2`

The generated UIs are intended to compile and run, but the project is still under active development. Expect rough edges in generated-code ergonomics.

<img src="doc/egui-rad-builder-screenshot.png" width=45% alt="egui RAD builder screenshot"/> <img src="doc/ui-screenshot.png" width=45% alt="Generated UI"/>

## Current Status

Implemented:

- Drag-and-drop widget palette with categorized widgets.
- Central canvas plus optional top, bottom, left, and right panel areas.
- Inspector for widget text, sizing, position, values, colors, item lists, URLs, tooltips, enabled state, and widget-specific options.
- Widgets nest. Drag a widget (by its body or its strips) onto a container to nest it (or out of one to un-nest it), and the inspector has a parent picker and Move up / Move down for the order among siblings.
- Multi-select, copy/paste, duplicate, delete, select all, alignment, distribution, and match-size actions.
- Configurable grid display and grid snapping.
- Edit and preview modes. Preview mode hides selection handles and lets widgets behave more like the generated app.
- Project save/load through native file dialogs using JSON-based `.json` or `.rad` files.
- JSON export/import through the generated output panel.
- Rust code generation with single-file, separate-file, and UI-function-only output modes.
- Optional generated-code comments, auto-generation, and syntax-highlighted code preview.
- CI checks for `cargo check`, `cargo fmt`, `cargo clippy`, `cargo test`, and release build.

Supported widget types include:

- Basic: Label, Button, Image + Text Button, Checkbox, Link, Hyperlink, Selectable Label, Separator
- Text/display: Heading, Small, Monospace, Progress Bar, Spinner, Image, Placeholder
- Input: TextEdit, Text Area, Password, Slider, Drag Value, Combo Box, Radio Group, Date Picker, Angle Selector, Color Picker
- Containers: Group, Scroll Box, Columns, Tab Bar, Window, Collapsing Header
- Layout (invisible containers that only place their children): Horizontal, Vertical, Horizontal Wrapped, Right to Left, Grid
- Advanced: Menu Button, Tree, Code Editor

## Build

```shell
cargo build
```

On Linux, native GUI dependencies for `eframe`/`winit` may be required. The CI environment installs:

```shell
sudo apt-get install -y libxkbcommon-dev libwayland-dev
```

## Run

```shell
cargo run
```

## Test

```shell
cargo test
```

## Basic Workflow

1. Run the builder with `cargo run`.
2. Drag widgets from the palette into the central canvas or enabled panel areas.
3. Select a widget and edit its properties in the Inspector tab. In Edit mode a click on a widget selects it (`Shift` toggles it in the selection) instead of using it: a button is not pressed, a text field not focused. A click on a container's background selects the container, and a click on a widget inside it selects that widget. Hold `Ctrl` (`Cmd` on macOS) to click the widget itself. A widget is dragged by its body or by the strips around it; a container is dragged by its strips. Dragging a selected widget moves every selected widget placed by x/y by the same offset. A selected widget placed by x/y has 8 resize handles (corners and edge middles); the size snaps to the grid, Alt skips the snapping, and Shift resizes about the widget's centre. Drag on empty canvas, an empty panel area or a container's background to draw a selection box: it selects the widgets wholly inside it, every widget it touches with Alt held, and adds them to the selection with Shift held. A click on empty canvas clears the selection (not with Shift).
4. The canvas is the window of the generated app; its edge is drawn and the area outside it dimmed. Resize it by dragging its right or bottom edge or its corner, or with View → Fit canvas to view; the Settings menu also sets canvas size, grid size, snap to grid, panel visibility, and code generation options.
5. Use Preview mode or `F5` to interact with the designed UI without selection handles.
6. Click `Generate Code` or press `Ctrl+G`.
7. Copy the generated Rust into an app, or use the separate-file output as a starting point.

Generated single-file apps currently expect dependencies similar to:

```toml
[dependencies]
chrono = "0.4.42"
eframe = "0.33.0"
egui = "0.33.0"
egui_extras = { version = "0.33.0", features = ["chrono"] }
```

The builder itself also depends on `rfd`, `serde`, `serde_json`, and `syntect` for file dialogs, project serialization, and highlighted code preview.

## Project Format (version 2)

A project is a JSON file (`.json` or `.rad`). The GUI saves it, the MCP server reads and writes it, and you can write one by hand. `describe_format` (MCP) returns the schema and an example.

- `format_version`: write `2`. A file without it is version 1 and is migrated when opened; a version above 2 is refused.
- Top level: `widgets`, `canvas_size` (`x`, `y`), and the four booleans `panel_top_enabled`, `panel_bottom_enabled`, `panel_left_enabled`, `panel_right_enabled`.
- A widget needs only `kind` (written `{"t": "Button"}`). Every other field is optional and is filled from the kind's defaults when the file is opened: `id` (the next free one), `pos` (0, 0), `size` (the kind's default size), `z` (the id), `area` (`Free`) and `props`. A partial `props` object is merged over the kind's default props. `list_kinds` shows the defaults.
- `parent`: the id of the container the widget is nested in, or `null` for a root. A child lies in the dock area of its container. The children of a container are generated inside it in the order of the `widgets` list. Duplicate ids are renumbered when the file is opened.
- `name`: the widget's Typed name, optional. Every widget has a Name, unique in the project, which is also the name of its generated state field (a Window's is `<name>_open`). A Name is snake_case: lowercase ASCII letters, digits and `_`, not starting with a digit, not `_` alone and not a Rust keyword. A widget without a Typed name has an Auto name, which is never written to the file: the kind's field base and the id (`text_7`, `checked_5`, `button_3`), preceded by the codes of its visible containers (`w` Window, `g` Group, `ch` Collapsing Header, `sb` Scroll Box, each with its id; Layout kinds add nothing) up to the nearest container with a Typed name, which adds that name (`settings_g5_text_7`). An Auto name already taken gets a `_2`, `_3`... suffix. A copy (paste, duplicate) of a widget with a Typed name gets the next free suffix.
- `name_auto`: written only by the MCP `get_project`, next to the `name` of a widget with an Auto name. When it is `true` the loader ignores that `name`, so `get_project` output opens with the same Typed and Auto names.
- Containers are Group, Collapsing Header, Window, Scroll Box, Columns, Tab Bar and the five Layout kinds.

Layout kinds (`Horizontal`, `Vertical`, `HorizontalWrapped`, `RightToLeft`, `Grid`) draw nothing of their own; they place their children one after another in the matching egui layout. `Grid` ends a row after `columns` children (1 to 32) and `striped` shades every other row.

`flow` (a prop of Group, Collapsing Header, Window and Scroll Box; true for new widgets) chooses how those containers place their children. With `flow` true the children follow one another in list order and their `pos` is not used. With `flow` false each child is placed at its own `pos`. A Layout kind always flows. `horizontal` picks the direction of a flowing Group.

Props added in format 2, all optional. Each one applies only to the kinds named; other kinds ignore it:

| Prop | Used by |
| --- | --- |
| `hint` | Text Edit, Text Area, Password: placeholder shown while empty (`text` stays the initial value) |
| `prefix`, `suffix`, `decimals` | Drag Value, Slider (`decimals` null means automatic) |
| `step`, `logarithmic` | Slider |
| `speed` | Drag Value |
| `disabled_tooltip` | any widget: tooltip shown while `enabled` is false |
| `text_color`, `weak`, `strong`, `italics`, `text_size` | text widgets: Label, Heading, Small, Monospace, Button, Image + Text Button, Checkbox, Selectable Label, Link, Collapsing Header, and the title of a Group |
| `flow` | containers, see above |
| `fill_width`, `fill_height`, `lock_position`, `lock_size`, `keep_aspect` | any widget, default false. The inspector shows them in a "Layout" block. Lock position, Lock size and Keep aspect ratio act on the GUI canvas only: a widget with `lock_position` is selected but not dragged by its strips and keeps its top-left corner when resized (right, bottom and bottom-right handles only), one with `lock_size` has no resize handles, and `keep_aspect` keeps the ratio while a handle resizes it; MCP and inspector edits ignore them, and so does the generated code. Fill width/height stretch the widget: placed by x/y, from its x (y) to the right edge (bottom) of its parent's content, the Canvas or the dock panel for a root. In a flow, a filled axis takes the room the layout has left only for a kind egui can size there (Button, ImageTextButton, TextEdit, Password, TextArea, Code, Slider, AngleSelector, ProgressBar, ComboBox, Image, Tree, Placeholder, Group, ScrollBox, Window); the others, Layout kinds and CollapsingHeader included, keep their natural size. The stored size is kept for when the flag is cleared, and the resize handles of a filled axis are hidden. The canvas and `render_png` draw the filled size; `validate_project` checks it too, except for a root of a dock panel, whose room only the GUI knows, which it checks at its stored size. The generated code reads the space the window gives, so a filled widget follows the window. The "Fit to parent" button of the Layout block (and of the Align menu, for the selection) instead sets the position to the parent's content origin and the size to its content size once, as one undo step; it is refused for a child in a flow |
| `striped`, `columns` | `striped`: Grid. `columns`: Columns and Grid |

Example, with defaults left out:

```json
{
  "format_version": 2,
  "canvas_size": {"x": 400, "y": 300},
  "panel_top_enabled": false, "panel_bottom_enabled": false,
  "panel_left_enabled": false, "panel_right_enabled": false,
  "widgets": [
    {"id": 1, "kind": {"t": "Grid"}, "props": {"columns": 2, "striped": true}},
    {"id": 2, "kind": {"t": "Label"}, "parent": 1, "props": {"text": "Name"}},
    {"id": 3, "kind": {"t": "TextEdit"}, "parent": 1, "props": {"hint": "your name"}}
  ]
}
```

## MCP Server

The crate also builds `egui-rad-builder-mcp`, a [Model Context Protocol](https://modelcontextprotocol.io) server that lets an AI agent design egui interfaces without the desktop GUI. It speaks JSON-RPC over stdio, keeps named in-memory projects, and uses the same project model, layout operations, undo history and code generator as the app. A project saved by the server opens in the GUI and the other way round.

The server is behind the `mcp` Cargo feature, which is on by default. Build only the GUI with `cargo build --no-default-features`.

```shell
cargo build --release --bin egui-rad-builder-mcp
```

The binary is `target/release/egui-rad-builder-mcp` (`.exe` on Windows). It reads requests on stdin and writes responses on stdout; nothing else is written to stdout. Closing stdin stops it.

### Register it with an MCP client

With Claude Code (use the absolute path of the binary):

```shell
claude mcp add egui-rad-builder -- /path/to/egui-rad-builder/target/release/egui-rad-builder-mcp
```

Or run it straight from the source tree:

```shell
claude mcp add egui-rad-builder -- cargo run --quiet --release --manifest-path /path/to/egui-rad-builder/Cargo.toml --bin egui-rad-builder-mcp
```

Any other client that supports stdio servers takes a configuration like this (the file name and top-level key depend on the client; `mcpServers` is the common form):

```json
{
  "mcpServers": {
    "egui-rad-builder": {
      "command": "/path/to/egui-rad-builder/target/release/egui-rad-builder-mcp",
      "args": []
    }
  }
}
```

On Windows, write the path with forward slashes or doubled backslashes, for example `C:/dev/egui-rad-builder/target/release/egui-rad-builder-mcp.exe`.

### Tools

A project is created (or loaded) under a name of your choice, and that name is the handle every other tool takes in its `project` argument. Each project has its own undo/redo history. Coordinates are canvas pixels with the origin at the top-left corner. Failures (unknown project, bad argument, I/O error) come back as tool errors, and a failed edit changes nothing.

Widgets are named by id or by Name (see `name` in [Project Format](#project-format-version-2)). Every argument that takes a widget, `id` and `parent` of `update_widget`, `parent` of `add_widgets`, `ids` of `delete_widgets`, `duplicate_widgets`, `align_widgets`, `distribute_widgets` and `match_widget_size`, and `widget` of `render_png`, takes a number (an id) or a string (a Name, Typed or Auto; a string of digits is read as an id). An unknown Name is a tool error. `add_widget`, `add_widgets` (per entry) and `update_widget` take `name` to give a Typed name; `update_widget` with `name` `null` or `""` goes back to an Auto name. A Typed name that breaks the rules, or that is already another widget's Name (Typed or Auto), is refused. Results that return widgets (`add_widget`, `add_widgets`, `update_widget`, `duplicate_widgets` and the layout tools) give each one's Name the way `get_project` does.

| Tool | What it does |
| --- | --- |
| `new_project` | Create an empty project under a name. |
| `open_project` | Load a project JSON file (saved by the GUI or `save_project`) under a name. |
| `save_project` | Write a project to a JSON file; without `path`, overwrite the file it was opened from or last saved to. |
| `get_project` | Return the whole project as JSON (the format the GUI saves), with each widget's Name in `name`; an Auto name also gets `name_auto: true`, so the text loads back without turning Auto names into Typed ones. With `compact: true`, leave out every field and prop equal to the default; the result loads back to the same project. |
| `import_project` | Create a project under a name from project JSON text, through the same loader as `open_project`: older formats are migrated, left-out fields take the kind's defaults, duplicate ids are renumbered, a `name` marked `name_auto: true` is dropped. A Typed name that breaks the rules, or one two widgets share, refuses the import (with both widgets named); it is not suffixed as a copy would be. |
| `list_projects` | List open projects with widget count, file path and undo/redo availability. |
| `close_project` | Close a project and discard unsaved changes and its history. |
| `list_kinds` | List the widget kinds with category, default size and default properties. |
| `add_widget` | Add a widget of a kind at `x`, `y` in a dock area (`Free`, `Top`, `Bottom`, `Left`, `Right`, `Center`), optionally with a Typed `name`. Returns the widget with its id and Name. |
| `add_widgets` | Add a tree of widgets in one undo step, all or nothing. Each entry has a `kind` and optionally `x`, `y`, `width`, `height`, `area`, `props`, `name` and, for a container, `children`. Optional `parent` (an id or a Name) and `index` nest the entries in an existing container at a position. Returns the new ids and Names in the same tree shape. |
| `update_widget` | Change a widget's position, size, z-order, dock area, container (`parent`, `index`), properties and/or Typed name (`name`) in one undo step. `id` is the widget's id or Name. `parent` nests the widget in a container (an id or a Name) or makes it a root (`null`); `index` is its place among the new siblings. `name` `null` or `""` gives the widget an Auto name again. Moving a container moves everything in it. |
| `delete_widgets` | Delete widgets by id or Name; all must exist. |
| `duplicate_widgets` | Duplicate widgets by id or Name; copies are offset by 20 pixels and get new ids, and a copy of a Typed name gets the next free `_2`, `_3`... suffix. |
| `align_widgets` | Align widgets to `left`, `right`, `top`, `bottom`, or center them (`center_horizontal`, `center_vertical`). Needs 2 or more widgets. |
| `distribute_widgets` | Spread widgets evenly along `horizontal` or `vertical` between the outermost two. Needs 3 or more widgets. |
| `match_widget_size` | Give widgets the `width` or `height` of the first id. Needs 2 or more widgets. |
| `generate_code` | Generate Rust source as text: `single_file` (default), `separate_files` or `ui_only`; `comments` defaults to true. Does not change the project. |
| `render_png` | Render the project as a PNG image, the way the generated app draws it (preview mode, with the enabled dock panels). Returns the image and a line with its size. `scale` sets pixels per point, `show_ids` outlines each widget and labels it with its id, `widget` crops to that widget, `path` also writes the PNG to a file. |
| `undo` | Undo the last change of a project; an error when there is nothing to undo. |
| `redo` | Redo the last undone change; an error when there is nothing to redo. |
| `describe_format` | Describe the project format: widget catalog, dock areas, the rules of widget Names (`names`), a JSON schema and an example project. Use it to write project JSON by hand. |
| `validate_project` | Check project JSON text without opening it. `problems` lists parse errors, duplicate ids, invalid Typed names, Typed names two widgets share, bad sizes, bad parent links and out-of-range properties; `valid` is true when there are none. `warnings` lists ignored unknown fields, a Layout kind that has a tooltip (it has no widget of its own to show it), a widget that lies inside a container's rect without being its child, widgets that overlap, a widget outside the canvas or outside its parent's rect. |

A typical session: `new_project`, `add_widgets` with a tree (or a few `add_widget` calls), `update_widget` to set text or to nest a widget, `align_widgets` or `distribute_widgets` to tidy the layout, `render_png` to look at the result, `generate_code`, and `save_project` to keep the design.

The code returned by `generate_code` is identical to what the GUI's `Generate Code` produces for the same project and options. The integration test `tests/mcp_stdio.rs` spawns the server and checks this, along with the create, add, align, generate and undo/redo flow, and it drives `add_widgets` with a nested tree, `import_project`, compact `get_project`, `validate_project` warnings and `render_png` (of a filled widget too), and Names: setting them, addressing widgets by Name, the `name_auto` round trip through `import_project` and the name problems `validate_project` reports:

```shell
cargo test --test mcp_stdio
```

### Prompt and skill

The tools say what each edit does. The server also serves the Designer skill, `egui-ui-designer`, which tells an agent how to design a screen: the Brief to settle first, then build, `render_png`, critique, fix, and `validate_project`. It also covers egui layout idioms, a critique checklist, and ready Recipes for a settings dialog, a login form, a dashboard and a tool palette with an inspector. The server serves it two ways:

- The `design_ui` prompt (`prompts/list`, `prompts/get`) takes two optional arguments: `brief` (what to design) and `project` (an open project or a project file to continue). It returns the skill text followed by the arguments. Without a `brief`, it tells the model to ask the Brief questions first. In Claude Code, a prompt of a server registered as `egui-rad-builder` is the slash command `/mcp__egui-rad-builder__design_ui`.
- An MCP skill (SEP-2640): `skills/list` and `skills/get` give the `skill://egui-ui-designer/SKILL.md` entry, and `resources/read` of that URI returns the file.

The text is [`plugin/skills/egui-ui-designer/SKILL.md`](plugin/skills/egui-ui-designer/SKILL.md), compiled into the binary. The integration test `tests/designer_recipes.rs` builds every Recipe in it through the server, and checks that `validate_project` reports no problems and no warnings.

## Designer plugin for Claude Code

The repository is also a Claude Code plugin marketplace. Its `egui-ui-designer` plugin ships three things:

- The **`egui-ui-designer` skill**, the same SKILL.md the server serves. Claude loads it when you ask it to design or build an egui UI. It settles the Brief with you, then hands the build to the agent.
- The **`ui-designer` agent** (model `inherit`; tools: the egui-rad-builder MCP tools, Read and Write). It builds the design from the Brief, renders, critiques and fixes it until it looks right, validates it, and reports a summary, the Typed names, its assumptions, and the project and PNG paths. Its renders stay out of the main conversation.
- The **MCP server registration**: `egui-rad-builder`, which runs `egui-rad-builder-mcp` from your `PATH`.

Install the server binary on your `PATH`, then add the marketplace and the plugin:

```shell
cargo install --path . --bin egui-rad-builder-mcp
```

```text
/plugin marketplace add rtonneau/egui-rad-builder
/plugin install egui-ui-designer@egui-rad-builder
```

Then ask for a screen, for example: "Design a settings window for my egui app, with theme, font size and notifications, and save it to `settings.json`." If you have already registered the server with `claude mcp add`, remove that registration (`claude mcp remove egui-rad-builder`), so that only the plugin's server runs; the agent uses the plugin server's tool names.

Clients other than Claude Code get the same guidance through the `design_ui` prompt or the MCP skill, without the agent.

## Shortcuts

| Shortcut | Action |
| --- | --- |
| `Arrow Keys` | Nudge selected widgets by the current grid size |
| `Delete` / `Backspace` | Delete selected widgets |
| `Ctrl+C` | Copy the first selected widget |
| `Ctrl+V` | Paste copied widget |
| `Ctrl+D` | Duplicate selected widgets |
| `Ctrl+G` | Generate code |
| `[` | Send selected widgets backward in z-order |
| `]` | Bring selected widgets forward in z-order |
| `F5` | Toggle Edit/Preview mode |
| Click on a widget | Select it (Edit mode); on a container's background, select the container |
| `Shift` + click on a widget | Add the widget to the selection, or remove it |
| `Ctrl` + click on a widget (`Cmd` on macOS) | Use the widget itself in Edit mode: press a button, tick a checkbox, open a collapsing header, type in a text field |
| Drag a widget | Move it (a container: by its strips); onto a container, nest it |
| Drag on empty canvas | Box selection: the widgets wholly inside the box |
| `Alt` + drag on empty canvas | Box selection: every widget the box touches |
| `Shift` + drag on empty canvas | Add the widgets of the box to the selection |
| Click on empty canvas | Clear the selection (`Shift` keeps it) |

## Known Limitations

- This is still a builder app, not a complete visual programming environment.
- Widgets nest, but Columns and Tab Bar do not hold children yet; use a Grid or the other containers for nested content.
- Generated code is useful boilerplate, but complex apps will still need hand editing for state, events, data binding, and business logic.
- Some generated widgets are placeholders or simple approximations of richer egui behavior.
- No MCP tool changes the canvas size or turns a dock panel on. Start the project with `import_project` and a project header instead, as the Designer skill shows. `render_png` also draws the design aids of the canvas (a frame around each widget, and the outline and caption of Layout kinds), which the generated app does not draw.
- The main application implementation is still concentrated in `src/app.rs` and will likely be split as the project matures.

## Near-Term Ideas

- Add richer event/action modeling for generated apps.
- Expand image, table, plot, modal, tooltip, and context-menu support.
- Refine generated project export and dependency handling.
- Consider a fuller docking/workspace system if the current panel and tab UI becomes limiting.

Issues and PRs are welcome.
