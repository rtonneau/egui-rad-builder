# Format version 2: sparse input, full output, migration from unversioned files

_ADR 0004, recorded 2026-12-03 (session 2026-12-03__rad-builder-fidelity)._

<!-- Format adapted from mattpocock-skills' domain-modeling (ADR-FORMAT.md): https://github.com/mattpocock/skills.git -->

Projects get a top-level `format_version` (missing = 1, the v0.2.2 format; this release writes 2; a newer version is refused with a clear error). On load every widget field except `kind` may be omitted and is filled from the kind's defaults, after a v1-to-v2 migration gives the new props the values that reproduce v0.2.2 output (e.g. no TextEdit hint, no Spinner label). The GUI and save_project still write every prop, so files stay explicit, don't change meaning when a default changes, and v0.2.2 can read files that use no new kinds; only get_project offers `compact: true` to omit props equal to the kind's defaults.
