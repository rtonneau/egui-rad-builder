# Ticket 05: click-selects

**Model:** heavy
**Effort:** xhigh

**Acceptance Criteria:**
- [ ] In Edit mode a click on a widget's body selects it (Shift toggles), a drag on the body moves it like a strip drag (group move, snapping, Alt, lock_position, flow drop), and the widget itself is not activated.
- [ ] With Ctrl (egui `modifiers.command`) held, the body sense is not registered and the click reaches the widget.
- [ ] A click on a container's empty background selects the container; a drag there still starts a Box selection; a click on a child inside selects the child, not the container.
- [ ] Strips, resize handles, empty Canvas click/drag, Canvas edge resize and Preview mode behave as before.
- [ ] Canvas harness tests for each criterion above; README/CLAUDE.md shortcuts mention click-to-select and Ctrl+click.

**Files to Touch:**
- `src/canvas.rs`
- `README.md`
- `CLAUDE.md`

**Verification Step:**

Run:
```bash
cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --check
```

Expected:
All tests pass, including the new canvas click tests; no clippy warnings; fmt clean.

**Notes:**

Refactor the strip click/drag handling in `chrome()` into a helper that both the strips and the body sense feed. For containers, the body sense must sense clicks only (Sense::click) so drags fall through to the box selection sense. Check the existing canvas harness (`run.modifiers`, click helpers) before writing new helpers. Run the app once (`cargo run`) to confirm by hand if a display is available.
