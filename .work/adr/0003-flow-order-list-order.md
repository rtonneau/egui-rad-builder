# Flow children are ordered by their position in the widgets list

_ADR 0003, recorded 2026-12-03 (session 2026-12-03__rad-builder-fidelity)._

<!-- Format adapted from mattpocock-skills' domain-modeling (ADR-FORMAT.md): https://github.com/mattpocock/skills.git -->

Children of a flow container are placed in the order they appear in the project's `widgets` list; `z` only orders the drawing of absolutely placed siblings, so the GUI stops sorting the list by `z` in place. Chosen over ordering by x/y because it is the order an agent writes, and grids and rows with equal y have no stable geometric order. A Grid ends a row after every `columns` children.
