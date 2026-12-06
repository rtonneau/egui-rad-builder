# Widget names: typed names stored, auto names derived from the parent chain

_ADR 0005, recorded 2026-12-06 (session 2026-12-05__canvas-select-and-ids)._

<!-- Format adapted from mattpocock-skills' domain-modeling (ADR-FORMAT.md): https://github.com/mattpocock/skills.git -->

Every widget has a unique snake_case Name that also names its generated state field; only a Typed name is written to the project file, and a widget without one gets an Auto name recomputed from its parent chain (short container codes `w`/`g`/`ch`/`sb` plus id, Layout kinds skipped, stopping at the nearest ancestor with a Typed name, then today's field base such as `text_7`). Chosen so existing root widgets generate exactly the same code as before and nested names follow moves and container renames. Consequence: generated field names of nested widgets with Auto names change when they are moved or their containers are renamed, and those of nested widgets in existing projects change once with this release.
