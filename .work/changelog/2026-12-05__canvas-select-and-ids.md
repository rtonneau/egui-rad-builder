---
bump: minor
floor: minor
---
- In Edit mode, clicking a widget selects it and dragging it moves it, instead of pressing the button or focusing the field; Shift+click adds to the selection and Ctrl+click (Cmd on macOS) uses the widget. Clicking a container's empty background selects the container, and dragging there still draws a selection box.
- Every widget has a unique Name, used for its generated state field. Set it in the inspector's Name field (lowercase snake_case); leave it empty for an automatic name such as `text_7`, or `w2_g5_text_7` inside containers. Copies of a named widget get a free suffix (`ok_button_2`).
- Generated code of widgets nested in containers now uses the container prefix in their state field names (e.g. `g1_open_3` instead of `open_3`); widgets at the top level keep the same names.
- The parent picker lists widgets by Name.
- MCP: `add_widget`, `add_widgets`, `update_widget` and `import_project` accept `name`; `get_project` returns every widget's `name` (with `name_auto: true` for automatic names); `validate_project` reports invalid or duplicate names; every tool argument that takes a widget id also accepts its Name.
