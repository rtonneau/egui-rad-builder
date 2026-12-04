# Nested children keep absolute canvas coordinates

_ADR 0001, recorded 2026-12-03 (session 2026-12-03__rad-builder-fidelity)._

<!-- Format adapted from mattpocock-skills' domain-modeling (ADR-FORMAT.md): https://github.com/mattpocock/skills.git -->

A widget nested in a container that places children at x/y keeps its `pos` in canvas coordinates, not as an offset from its parent; codegen subtracts the container's content origin. Chosen so align/distribute work across containers and so builds that ignore `parent` (v0.2.2) still draw children in the right place. Consequence: moving a container (GUI drag, MCP x/y change, align, distribute) moves all its descendants by the same delta.
