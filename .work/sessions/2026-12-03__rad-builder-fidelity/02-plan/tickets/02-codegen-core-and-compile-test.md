# Ticket 02: codegen-core-and-compile-test

**Model:** heavy
**Model (Jev):** opus-5.5 (confidence 0.57)
**Effort:** xhigh

**Acceptance Criteria:**
- [ ] `codegen.rs` is restructured into a per-widget emitter: placement (absolute `scope_builder` rect relative to a given origin), body (kind-specific code), decorations; the state struct and its `Default` come from one per-kind table.
- [ ] State declares and initializes `tab_N: usize` (TabBar, from `selected`) and `window_N_open: bool` (Window, true).
- [ ] `tooltip` generates `.on_hover_text(..)`; `enabled: false` generates `ui.add_enabled(false, ..)` for widget values and `ui.add_enabled_ui(false, |ui| ..)` for compound kinds (ComboBox, MenuButton, RadioGroup, CollapsingHeader, DatePicker, ColorPicker, containers); enabled widgets generate no extra code.
- [ ] TextEdit/TextArea/Password: state holds `text` as the value; `.hint_text(..)` only when `hint` is non-empty.
- [ ] DragValue generates `.prefix/.suffix` from the new props; `text` stays the left label (omitted when empty).
- [ ] `ui_only` output is self-contained: state struct, `impl Default`, and `generated_ui`, with fully qualified `egui_extras::DatePickerButton` and `chrono::NaiveDate`, compiling where `egui` is in scope. `ComboBox::from_id_source` becomes `from_id_salt`.
- [ ] New integration test `tests/codegen_compiles.rs` (runs in default `cargo test`): builds one temporary crate under `CARGO_TARGET_TMPDIR` with one module per case (every-kind fixture with tooltips and disabled widgets, plus the 9 grognon fixtures; times single_file, separate_files split into Cargo.toml + main.rs, ui_only wrapped with `use eframe::egui;`), copies the repo Cargo.lock, runs `cargo check` with its own `CARGO_TARGET_DIR`, and fails with the compiler output on error.
- [ ] Codegen snapshots regenerated and reviewed; MCP `generate_code` tests updated.

**Files to Touch:**
- `src/codegen.rs`
- `src/codegen_snapshots/*.txt`
- `src/mcp/mod.rs`
- `tests/codegen_compiles.rs`
- `tests/support/mod.rs`

**Verification Step:**

Run:
```bash
cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test
```

Expected:
All pass; `codegen_compiles` reports every case checked (first run builds eframe in its own target dir).

**Notes:**

The separate-files output must be split by its `// FILE:` headers; its Cargo.toml dependencies drive the temp crate (use one shared Cargo.toml for the temp crate: eframe 0.33, egui 0.33, egui_extras 0.33 with chrono, chrono 0.4). Each case becomes `mod case_<name> { ... }` so one `cargo check` covers all; `fn main` inside a module is fine (allow dead_code/unused warnings in the wrapper). Do not invoke cargo with the outer target dir (build-lock deadlock). Keep the emitter ready for recursion (ticket 04) and flow placement (ticket 05): placement takes the container's origin expression, and a flow placement emits no rect.
