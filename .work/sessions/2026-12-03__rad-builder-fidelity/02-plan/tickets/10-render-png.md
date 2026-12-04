# Ticket 10: render-png

**Model:** heavy
**Model (Jev):** opus-5.5 (confidence 0.54)
**Effort:** high

**Acceptance Criteria:**
- [ ] A render module (built with the `mcp` feature) runs egui headless on the canvas drawing function from ticket 06 in preview mode with enabled dock panels, tessellates, rasterizes the meshes on the CPU (textured triangles, clip rects, premultiplied alpha blending, font atlas from the textures delta) and encodes a PNG.
- [ ] Options: `scale` (pixels per point, default 1), `show_ids` (outline and id label per widget), `widget` (crop to one widget's rect).
- [ ] MCP tool `render_png(project, path?, scale?, show_ids?, widget?)` returns the PNG as image content (plus a short text with size and path) and writes it to `path` when given.
- [ ] Tests: rendering stage.json gives a PNG of the expected size with non-background pixels; crop size matches the widget; show_ids changes pixels; bad widget id is a tool error.

**Files to Touch:**
- `src/render.rs`
- `src/lib.rs`
- `src/mcp/mod.rs`
- `Cargo.toml`

**Verification Step:**

Run:
```bash
cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test
```

Expected:
All pass; a sample PNG of stage.json written under .scratch/tests/2026-12-03__rad-builder-fidelity/ looks right when opened.

**Notes:**

egui 0.33 `ImageData` is `Color` only, so the font atlas arrives as an RGBA image in `TexturesDelta`; apply partial updates (`pos`). Add `png` (and `base64` if rmcp does not re-export one) as optional deps under the `mcp` feature.
