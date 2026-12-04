# Ticket 10: render-png

**Status:** ✅ Done

## Local Test Result

Ran `cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test`, plus `cargo clippy --no-default-features --all-targets -- -D warnings`. All pass (251 lib tests including 5 render tests and 1 MCP render test, mcp_stdio 2, format_v2 17, codegen 6). Output in `.scratch/tests/2026-12-03__rad-builder-fidelity/evidence/10-verification.txt`. Sample renders of stage.json (536x1916): `10-stage.png` and `10-stage-ids.png` in the same scratch dir; text, button frames, group frames and ids labels look right.

## Review Notes

Parent (before implementation): base `cfe3c0c1060812f41b7e52fee65be42f2da91e28`; pre-existing changes: none outside gps session state. Mode: delegate (general-purpose, opus, effort high); recovery passes used: 0.

Implementer: `src/render.rs` (mcp feature) runs `canvas::show` in preview mode on a headless egui Context (4 frames, a probe pass sizes the screen from the dock areas), tessellates, and rasterizes on the CPU (bilinear/nearest texture sampling, vertex colour interpolation, clip rects, premultiplied blending in gamma space, top-left fill rule), then PNG-encodes via `png`. Options scale (0.1..8), show_ids (magenta outline + id label painted in a Debug-order layer), widget (crop to the drawn rect, rounded outward). MCP tool `render_png` returns image content plus a text line and writes `path` when given; errors (unknown widget, bad scale, unknown project) are tool errors. Tests cover size, non-background pixels, PNG round-trip, scale, crop size, show_ids, bad widget id, and the stdio image content. Added optional deps `png` 0.18 and `base64` 0.22 under `mcp`. Unlike rmcp's silent re-export, base64 is a direct dep. Image widgets show nothing (no image loaders installed).

Parent review and acceptance: independent reviewer (fresh general-purpose, opus; base cfe3c0c, full diff plus untracked src/render.rs and the sample PNGs) reported one P2: `src/render.rs` checked only each side (MAX_SIDE 8192), so a ~1024 pt canvas at scale 8 would allocate over 1.3 GiB (16-byte framebuffer pixels) and hold the workspace lock for a long render. Everything else (premultiplied blending, atlas partial updates, clip/scale, crop, show_ids, path and MCP errors, feature gating) checked out. Gaps: clippy -D warnings not clearly in the evidence; no limit test.
Correction pass (1 of 1, inline by the parent): added `MAX_PIXELS = 4096 * 4096`, checked before drawing, and the test `a_big_canvas_at_a_high_scale_is_refused_before_it_is_drawn` (1000 x 1000 canvas at scale 7). Parent ran fmt --check, clippy -D warnings (default and --no-default-features) and cargo test: exit 0, lib 252 plus every integration suite (`.scratch/tests/2026-12-03__rad-builder-fidelity/10-parent-verify.txt`); both gaps closed. No re-review: the correction is one bound check plus its test, assessed directly. Parent opened 10-stage.png: text, frames, windows and widget states render correctly. Accepted: every Acceptance Criterion met. Requested/actual model: opus.

## Blockers / Challenges

None. Clippy (`chunks_exact_to_as_chunks`) and fmt needed one fix pass.

## Commits

- d0ce843 feat: render_png MCP tool with a headless CPU rasterizer (ticket 10)

## Time Spent

7m (ticket-start.js to ticket-complete.js)
