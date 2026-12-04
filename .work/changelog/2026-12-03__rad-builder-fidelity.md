---
bump: minor
floor: minor
---
- Generated code now compiles for every widget kind in every format (single file, separate files, UI only): TabBar and Window state is declared, tooltips and the enabled flag are kept, TextEdit has separate `text` and `hint`, and DragValue gets prefix/suffix.
- Project format version 2: `format_version`, optional props filled from kind defaults, and a `parent` field for nesting. v0.2.2 files still open and are migrated.
- Widgets can be nested in containers, and new layout kinds (Horizontal, Vertical, HorizontalWrapped, RightToLeft, Grid) place their children in a flow.
- New format props: disabled tooltip, text colour, weak/strong/italics, text size, logarithmic Slider/DragValue, decimals, prefix/suffix, step, speed, vertical Separator and Spinner label.
- The GUI supports drag and drop into containers (auto-nest on drop), reordering in flows, a parent picker in the inspector, and copy/paste of whole subtrees.
- New MCP tools: `add_widgets` (a nested tree in one undo step), `import_project` and `render_png` (a PNG of the design, with optional ids and crop). `get_project` takes `compact`, `update_widget` takes `parent` and `index`, and `validate_project` reports nesting problems and layout warnings.
