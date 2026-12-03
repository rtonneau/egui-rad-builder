# egui-rad-builder

`egui-rad-builder` is an early-stage RAD GUI builder for Rust [`egui`](https://github.com/emilk/egui) applications. It provides a visual drag-and-drop canvas, widget inspector, JSON project save/load, and Rust code generation for `eframe`/`egui` apps.

Current crate version: `0.2.1`

The generated UIs are intended to compile and run, but the project is still under active development. Expect rough edges in layout fidelity, widget nesting, and generated-code ergonomics.

<img src="doc/egui-rad-builder-screenshot.png" width=45% alt="egui RAD builder screenshot"/> <img src="doc/ui-screenshot.png" width=45% alt="Generated UI"/>

## Current Status

Implemented:

- Drag-and-drop widget palette with categorized widgets.
- Central canvas plus optional top, bottom, left, and right panel areas.
- Inspector for widget text, sizing, position, values, colors, item lists, URLs, tooltips, enabled state, and widget-specific options.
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
- Containers/layout: Group, Scroll Box, Columns, Tab Bar, Window, Collapsing Header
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

Current local result: `20 passed; 0 failed`.

## Basic Workflow

1. Run the builder with `cargo run`.
2. Drag widgets from the palette into the central canvas or enabled panel areas.
3. Select a widget and edit its properties in the Inspector tab.
4. Use the Settings menu to change canvas size, grid size, panel visibility, and code generation options.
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

| Tool | What it does |
| --- | --- |
| `new_project` | Create an empty project under a name. |
| `open_project` | Load a project JSON file (saved by the GUI or `save_project`) under a name. |
| `save_project` | Write a project to a JSON file; without `path`, overwrite the file it was opened from or last saved to. |
| `get_project` | Return the whole project as JSON (the format the GUI saves). |
| `list_projects` | List open projects with widget count, file path and undo/redo availability. |
| `close_project` | Close a project and discard unsaved changes and its history. |
| `list_kinds` | List the widget kinds with category, default size and default properties. |
| `add_widget` | Add a widget of a kind at `x`, `y` in a dock area (`Free`, `Top`, `Bottom`, `Left`, `Right`, `Center`). Returns the widget with its id. |
| `update_widget` | Change a widget's position, size, z-order, dock area and/or properties in one undo step. |
| `delete_widgets` | Delete widgets by id; all ids must exist. |
| `duplicate_widgets` | Duplicate widgets by id; copies are offset by 20 pixels and get new ids. |
| `align_widgets` | Align widgets to `left`, `right`, `top`, `bottom`, or center them (`center_horizontal`, `center_vertical`). Needs 2 or more widgets. |
| `distribute_widgets` | Spread widgets evenly along `horizontal` or `vertical` between the outermost two. Needs 3 or more widgets. |
| `match_widget_size` | Give widgets the `width` or `height` of the first id. Needs 2 or more widgets. |
| `generate_code` | Generate Rust source as text: `single_file` (default), `separate_files` or `ui_only`; `comments` defaults to true. Does not change the project. |
| `undo` | Undo the last change of a project; an error when there is nothing to undo. |
| `redo` | Redo the last undone change; an error when there is nothing to redo. |
| `describe_format` | Describe the project format: widget catalog, dock areas, a JSON schema and an example project. Use it to write project JSON by hand. |
| `validate_project` | Check project JSON text without opening it: parse errors, duplicate ids, bad sizes, out-of-range properties, ignored unknown fields. |

A typical session: `new_project`, a few `add_widget` calls, `update_widget` to set text, `align_widgets` or `distribute_widgets` to tidy the layout, `generate_code`, and `save_project` to keep the design.

The code returned by `generate_code` is identical to what the GUI's `Generate Code` produces for the same project and options. The integration test `tests/mcp_stdio.rs` spawns the server and checks this, along with the create, add, align, generate and undo/redo flow:

```shell
cargo test --test mcp_stdio
```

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

## Known Limitations

- This is still a builder app, not a complete visual programming environment.
- Widget nesting is limited. Container widgets generate representative layout code, but arbitrary child composition is not yet fully modeled.
- Generated code is useful boilerplate, but complex apps will still need hand editing for state, events, data binding, and business logic.
- Some generated widgets are placeholders or simple approximations of richer egui behavior.
- The main application implementation is still concentrated in `src/app.rs` and will likely be split as the project matures.

## Near-Term Ideas

- Improve nested layouts and child widget ownership.
- Add richer event/action modeling for generated apps.
- Expand image, table, plot, modal, tooltip, and context-menu support.
- Refine generated project export and dependency handling.
- Consider a fuller docking/workspace system if the current panel and tab UI becomes limiting.

Issues and PRs are welcome.
