# Flow layouts are invisible layout kinds plus a flow flag on visible containers

_ADR 0002, recorded 2026-12-03 (session 2026-12-03__rad-builder-fidelity)._

<!-- Format adapted from mattpocock-skills' domain-modeling (ADR-FORMAT.md): https://github.com/mattpocock/skills.git -->

Flow layouts are new invisible container kinds (Horizontal, Vertical, HorizontalWrapped, RightToLeft, Grid with columns and striping) whose children are always placed in order, while the visible containers (Group, CollapsingHeader, Window, ScrollBox) get a `flow` flag choosing between in-order and x/y placement. Chosen over one generic `Layout` kind so agents, the palette and the JSON say `Horizontal` directly, and so a flow CollapsingHeader generates the same code a person would write, without a redundant `ui.vertical`.
