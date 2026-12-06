//! Headless rendering of a project to a PNG.
//!
//! The design canvas ([`crate::canvas::show`]) runs on a bare [`egui::Context`] in preview mode,
//! the shapes are tessellated, and the triangle meshes are rasterized on the CPU: textured
//! triangles (the font atlas arrives as an image in the textures delta), clip rects and
//! premultiplied alpha blending, all in the gamma space egui blends in. The result is encoded as
//! a PNG. Nothing here needs a window or a GPU.

use crate::canvas::{self, CanvasOptions, CanvasOutput};
use crate::project::Project;
use crate::widget::WidgetId;
use egui::epaint::{ImageData, Primitive, TextureId};
use egui::{
    Color32, Context, Event, FontId, LayerId, Order, Pos2, Rect, Stroke, StrokeKind, TextureFilter,
    Vec2, vec2,
};
use std::collections::HashMap;

/// The largest side of a rendered image, in pixels.
pub const MAX_SIDE: usize = 8192;

/// The most pixels a rendered image may have (4096 x 4096): the framebuffer takes 16 bytes a
/// pixel, so this bounds a render to about 270 MB.
pub const MAX_PIXELS: usize = 4096 * 4096;

/// How to render a project.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderOptions {
    /// Pixels per point (1.0 draws one pixel per canvas pixel).
    pub scale: f32,
    /// Outline every widget and label it with its id.
    pub show_ids: bool,
    /// Crop the image to the rect of this widget.
    pub widget: Option<WidgetId>,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            scale: 1.0,
            show_ids: false,
            widget: None,
        }
    }
}

/// A rendered image.
#[derive(Clone, Debug, PartialEq)]
pub struct Rendered {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// The pixels, row by row, as opaque RGBA bytes.
    pub rgba: Vec<u8>,
}

impl Rendered {
    /// Encodes the image as a PNG.
    pub fn to_png(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, self.width as u32, self.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("cannot encode the PNG: {e}"))?;
        writer
            .write_image_data(&self.rgba)
            .map_err(|e| format!("cannot encode the PNG: {e}"))?;
        writer
            .finish()
            .map_err(|e| format!("cannot encode the PNG: {e}"))?;
        Ok(out)
    }
}

/// A texture the meshes sample.
struct Texture {
    size: [usize; 2],
    /// Premultiplied pixels.
    pixels: Vec<Color32>,
    filter: TextureFilter,
}

/// One pass over the canvas: the output of the last frame and the textures of all frames.
struct Frame {
    primitives: Vec<egui::ClippedPrimitive>,
    textures: HashMap<TextureId, Texture>,
    output: CanvasOutput,
    background: Color32,
    pixels_per_point: f32,
}

/// Runs the canvas on a screen of `screen` points. It runs a few frames, as egui lays out in the
/// first ones, and keeps what the textures received in all of them.
fn run_frames(
    project: &Project,
    scale: f32,
    screen: Vec2,
    show_ids: bool,
) -> Result<Frame, String> {
    let ctx = Context::default();
    ctx.set_pixels_per_point(scale);
    let mut project = project.clone();
    let mut selected = Vec::new();
    let options = CanvasOptions {
        edit_mode: false,
        // The image is the generated app: no Canvas border, size label or warning outlines.
        canvas_edge: false,
        ..CanvasOptions::default()
    };
    let mut textures: HashMap<TextureId, Texture> = HashMap::new();
    let mut last = None;
    for frame in 0..4 {
        let mut raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
            time: Some(frame as f64 * 0.1),
            ..Default::default()
        };
        raw.events.push(Event::WindowFocused(true));
        raw.viewports
            .entry(raw.viewport_id)
            .or_default()
            .native_pixels_per_point = Some(scale);
        let mut output = None;
        let full = ctx.run(raw, |ctx| {
            let out = canvas::show(ctx, &mut project, &mut selected, &options);
            if show_ids {
                paint_ids(ctx, &project, &out);
            }
            output = Some(out);
        });
        for (id, delta) in full.textures_delta.set {
            apply_delta(&mut textures, id, delta)?;
        }
        let primitives = ctx.tessellate(full.shapes, full.pixels_per_point);
        last = Some((primitives, output, full.pixels_per_point));
    }
    let (primitives, output, pixels_per_point) = last.ok_or("no frame was run")?;
    Ok(Frame {
        primitives,
        textures,
        output: output.ok_or("the canvas was not drawn")?,
        background: ctx.style().visuals.panel_fill,
        pixels_per_point,
    })
}

/// Outlines each drawn widget and writes its id in its top-left corner.
fn paint_ids(ctx: &Context, project: &Project, out: &CanvasOutput) {
    let painter = ctx.layer_painter(LayerId::new(Order::Debug, egui::Id::new("rb_render_ids")));
    let outline = Stroke::new(1.0_f32, Color32::from_rgb(255, 80, 200));
    let font = FontId::monospace(10.0);
    for widget in &project.widgets {
        let Some(rect) = out.drawn.get(&widget.id) else {
            continue;
        };
        painter.rect_stroke(*rect, 0.0, outline, StrokeKind::Inside);
        let galley =
            painter.layout_no_wrap(widget.id.get().to_string(), font.clone(), Color32::BLACK);
        let label = Rect::from_min_size(rect.min, galley.size() + vec2(4.0, 2.0));
        painter.rect_filled(label, 0.0, Color32::from_rgb(255, 80, 200));
        painter.galley(rect.min + vec2(2.0, 1.0), galley, Color32::BLACK);
    }
}

/// Stores a full texture or patches a region of one.
fn apply_delta(
    textures: &mut HashMap<TextureId, Texture>,
    id: TextureId,
    delta: egui::epaint::ImageDelta,
) -> Result<(), String> {
    let ImageData::Color(image) = &delta.image;
    let filter = delta.options.magnification;
    match delta.pos {
        None => {
            textures.insert(
                id,
                Texture {
                    size: image.size,
                    pixels: image.pixels.clone(),
                    filter,
                },
            );
        }
        Some([x0, y0]) => {
            let tex = textures
                .get_mut(&id)
                .ok_or("a texture patch arrived before its texture")?;
            let [w, h] = image.size;
            if x0 + w > tex.size[0] || y0 + h > tex.size[1] {
                return Err("a texture patch lies outside its texture".into());
            }
            for y in 0..h {
                let dst = (y0 + y) * tex.size[0] + x0;
                tex.pixels[dst..dst + w].copy_from_slice(&image.pixels[y * w..(y + 1) * w]);
            }
        }
    }
    Ok(())
}

/// A framebuffer of premultiplied RGBA, each channel a float in 0..=255.
struct Framebuffer {
    width: usize,
    pixels: Vec<[f32; 4]>,
}

impl Framebuffer {
    fn new(width: usize, height: usize, fill: Color32) -> Self {
        let c = to_f32(fill);
        Self {
            width,
            pixels: vec![c; width * height],
        }
    }
}

fn to_f32(c: Color32) -> [f32; 4] {
    let [r, g, b, a] = c.to_array();
    [r as f32, g as f32, b as f32, a as f32]
}

impl Texture {
    /// The texel at `(x, y)`, clamped to the texture.
    fn texel(&self, x: i64, y: i64) -> [f32; 4] {
        let x = x.clamp(0, self.size[0] as i64 - 1) as usize;
        let y = y.clamp(0, self.size[1] as i64 - 1) as usize;
        to_f32(self.pixels[y * self.size[0] + x])
    }

    /// Samples at the normalized `uv`.
    fn sample(&self, uv: [f32; 2]) -> [f32; 4] {
        let fx = uv[0] * self.size[0] as f32;
        let fy = uv[1] * self.size[1] as f32;
        match self.filter {
            TextureFilter::Nearest => self.texel(fx.floor() as i64, fy.floor() as i64),
            TextureFilter::Linear => {
                let gx = fx - 0.5;
                let gy = fy - 0.5;
                let x0 = gx.floor();
                let y0 = gy.floor();
                let tx = gx - x0;
                let ty = gy - y0;
                let (x0, y0) = (x0 as i64, y0 as i64);
                let a = self.texel(x0, y0);
                let b = self.texel(x0 + 1, y0);
                let c = self.texel(x0, y0 + 1);
                let d = self.texel(x0 + 1, y0 + 1);
                let mut out = [0.0; 4];
                for i in 0..4 {
                    let top = a[i] + (b[i] - a[i]) * tx;
                    let bottom = c[i] + (d[i] - c[i]) * tx;
                    out[i] = top + (bottom - top) * ty;
                }
                out
            }
        }
    }
}

/// A vertex in pixel coordinates.
#[derive(Clone, Copy)]
struct Vertex {
    pos: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
}

/// Whether the edge direction `(dx, dy)` owns the pixels centered exactly on it: exactly one of
/// the two triangles that share an edge does, so a translucent mesh is not blended twice there.
fn owns_edge(dx: f32, dy: f32) -> bool {
    dy > 0.0 || (dy == 0.0 && dx < 0.0)
}

/// Rasterizes one triangle inside `clip` (pixel bounds, min inclusive, max exclusive).
fn draw_triangle(fb: &mut Framebuffer, clip: [usize; 4], tex: Option<&Texture>, tri: [Vertex; 3]) {
    let [a, mut b, mut c] = tri;
    let area = (b.pos[0] - a.pos[0]) * (c.pos[1] - a.pos[1])
        - (b.pos[1] - a.pos[1]) * (c.pos[0] - a.pos[0]);
    if area == 0.0 || !area.is_finite() {
        return;
    }
    if area < 0.0 {
        std::mem::swap(&mut b, &mut c);
    }
    let area = area.abs();
    let min_x = a.pos[0].min(b.pos[0]).min(c.pos[0]);
    let max_x = a.pos[0].max(b.pos[0]).max(c.pos[0]);
    let min_y = a.pos[1].min(b.pos[1]).min(c.pos[1]);
    let max_y = a.pos[1].max(b.pos[1]).max(c.pos[1]);
    let x_lo = (min_x - 0.5).floor().max(clip[0] as f32) as usize;
    let x_hi = ((max_x + 0.5).ceil().max(0.0) as usize).min(clip[2]);
    let y_lo = (min_y - 0.5).floor().max(clip[1] as f32) as usize;
    let y_hi = ((max_y + 0.5).ceil().max(0.0) as usize).min(clip[3]);
    let edges = [(b, c), (c, a), (a, b)];
    let owned = edges.map(|(p, q)| owns_edge(q.pos[0] - p.pos[0], q.pos[1] - p.pos[1]));
    for y in y_lo..y_hi {
        for x in x_lo..x_hi {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let mut w = [0.0f32; 3];
            let mut inside = true;
            for i in 0..3 {
                let (p, q) = edges[i];
                let e = (q.pos[0] - p.pos[0]) * (py - p.pos[1])
                    - (q.pos[1] - p.pos[1]) * (px - p.pos[0]);
                if e < 0.0 || (e == 0.0 && !owned[i]) {
                    inside = false;
                    break;
                }
                w[i] = e / area;
            }
            if !inside {
                continue;
            }
            let mix = |f: &dyn Fn(&Vertex, usize) -> f32, k: usize| {
                w[0] * f(&a, k) + w[1] * f(&b, k) + w[2] * f(&c, k)
            };
            let mut src = [0.0f32; 4];
            for (k, s) in src.iter_mut().enumerate() {
                *s = mix(&|v, k| v.color[k], k);
            }
            if let Some(tex) = tex {
                let uv = [mix(&|v, k| v.uv[k], 0), mix(&|v, k| v.uv[k], 1)];
                let t = tex.sample(uv);
                for k in 0..4 {
                    src[k] = src[k] * t[k] / 255.0;
                }
            }
            let dst = &mut fb.pixels[y * fb.width + x];
            let inv = 1.0 - src[3] / 255.0;
            for k in 0..4 {
                dst[k] = (src[k] + dst[k] * inv).clamp(0.0, 255.0);
            }
        }
    }
}

/// Draws the tessellated primitives into a new framebuffer of `width` x `height` pixels.
fn rasterize(frame: &Frame, width: usize, height: usize) -> Framebuffer {
    let mut fb = Framebuffer::new(width, height, frame.background);
    let ppp = frame.pixels_per_point;
    for prim in &frame.primitives {
        let Primitive::Mesh(mesh) = &prim.primitive else {
            continue;
        };
        let clip = [
            (prim.clip_rect.min.x * ppp)
                .round()
                .clamp(0.0, width as f32) as usize,
            (prim.clip_rect.min.y * ppp)
                .round()
                .clamp(0.0, height as f32) as usize,
            (prim.clip_rect.max.x * ppp)
                .round()
                .clamp(0.0, width as f32) as usize,
            (prim.clip_rect.max.y * ppp)
                .round()
                .clamp(0.0, height as f32) as usize,
        ];
        let tex = frame.textures.get(&mesh.texture_id);
        let vertex = |i: u32| {
            let v = &mesh.vertices[i as usize];
            Vertex {
                pos: [v.pos.x * ppp, v.pos.y * ppp],
                uv: [v.uv.x, v.uv.y],
                color: to_f32(v.color),
            }
        };
        for t in mesh.indices.as_chunks::<3>().0 {
            draw_triangle(
                &mut fb,
                clip,
                tex,
                [vertex(t[0]), vertex(t[1]), vertex(t[2])],
            );
        }
    }
    fb
}

/// Renders `project` in preview mode, with its enabled dock panels, and applies the options.
pub fn render(project: &Project, options: &RenderOptions) -> Result<Rendered, String> {
    let scale = options.scale;
    if !scale.is_finite() || !(0.1..=8.0).contains(&scale) {
        return Err(format!("scale must be between 0.1 and 8, got {scale}"));
    }
    if let Some(id) = options.widget
        && !project.widgets.iter().any(|w| w.id == id)
    {
        return Err(format!("widget {} does not exist", id.get()));
    }
    // A first pass on a roomy screen tells where the panels and the canvas lie; the screen is then
    // sized to hold exactly them.
    let canvas = project.canvas_size;
    let roomy = canvas + vec2(1200.0, 1200.0);
    let probe = run_frames(project, scale, roomy, false)?;
    let center = probe
        .output
        .areas
        .center
        .ok_or("the canvas was not drawn")?
        .rect;
    let right = probe.output.areas.right.map_or(0.0, |a| a.rect.width());
    let bottom = probe.output.areas.bottom.map_or(0.0, |a| a.rect.height());
    let left_edge = probe.output.areas.left.map_or(0.0, |a| a.rect.right());
    let top_edge = probe.output.areas.top.map_or(0.0, |a| a.rect.bottom());
    let margin = vec2(center.min.x - left_edge, center.min.y - top_edge);
    let screen = vec2(
        center.max.x + margin.x + right,
        center.max.y + margin.y + bottom,
    );
    let (w, h) = (
        (screen.x * scale).ceil() as usize,
        (screen.y * scale).ceil() as usize,
    );
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return Err(format!(
            "the image would be {w} x {h} pixels; each side must be between 1 and {MAX_SIDE}"
        ));
    }
    if w * h > MAX_PIXELS {
        return Err(format!(
            "the image would be {w} x {h} pixels, more than {MAX_PIXELS}; use a smaller scale"
        ));
    }
    let frame = run_frames(project, scale, screen, options.show_ids)?;
    let fb = rasterize(&frame, w, h);
    let (x0, y0, x1, y1) = match options.widget {
        None => (0, 0, w, h),
        Some(id) => {
            let rect = frame.output.drawn.get(&id).ok_or_else(|| {
                format!(
                    "widget {} is not drawn (is its dock area enabled?)",
                    id.get()
                )
            })?;
            let ppp = frame.pixels_per_point;
            let x0 = (rect.min.x * ppp).floor().max(0.0) as usize;
            let y0 = (rect.min.y * ppp).floor().max(0.0) as usize;
            let x1 = ((rect.max.x * ppp).ceil().max(0.0) as usize).min(w);
            let y1 = ((rect.max.y * ppp).ceil().max(0.0) as usize).min(h);
            if x1 <= x0 || y1 <= y0 {
                return Err(format!("widget {} lies outside the image", id.get()));
            }
            (x0, y0, x1, y1)
        }
    };
    let mut rgba = Vec::with_capacity((x1 - x0) * (y1 - y0) * 4);
    for y in y0..y1 {
        for p in &fb.pixels[y * w + x0..y * w + x1] {
            // The background is opaque, so every pixel is.
            rgba.extend_from_slice(&[p[0] as u8, p[1] as u8, p[2] as u8, 255]);
        }
    }
    Ok(Rendered {
        width: x1 - x0,
        height: y1 - y0,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stage() -> Project {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/grognon/stage.json");
        Project::load(&path).unwrap()
    }

    fn differs(a: &Rendered, b: &Rendered) -> bool {
        a.width != b.width || a.height != b.height || a.rgba != b.rgba
    }

    #[test]
    fn renders_stage_with_content_and_png() {
        let project = stage();
        let r = render(&project, &RenderOptions::default()).unwrap();
        assert!(r.width as f32 >= project.canvas_size.x);
        assert!(r.height as f32 >= project.canvas_size.y);
        let bg = &r.rgba[0..4];
        let content = r
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p.as_slice() != bg)
            .count();
        assert!(content > 1000, "only {content} non-background pixels");
        let png = r.to_png().unwrap();
        assert_eq!(&png[1..4], b"PNG");
        let mut reader = png::Decoder::new(std::io::Cursor::new(&png))
            .read_info()
            .unwrap();
        assert_eq!(reader.info().width as usize, r.width);
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut buf).unwrap();
        assert_eq!(buf, r.rgba);
    }

    #[test]
    fn scale_multiplies_the_size() {
        let project = stage();
        let one = render(&project, &RenderOptions::default()).unwrap();
        let two = render(
            &project,
            &RenderOptions {
                scale: 2.0,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            two.width.abs_diff(one.width * 2) <= 2,
            "{} {}",
            two.width,
            one.width
        );
        assert!(two.height.abs_diff(one.height * 2) <= 2);
    }

    #[test]
    fn crop_matches_the_widget_rect() {
        let project = stage();
        let full = render(&project, &RenderOptions::default()).unwrap();
        let w = project
            .widgets
            .iter()
            .find(|w| w.size.x >= 20.0 && w.size.y >= 10.0 && w.parent.is_none())
            .unwrap();
        let r = render(
            &project,
            &RenderOptions {
                widget: Some(w.id),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(r.width < full.width && r.height < full.height);
        assert!(
            r.width.abs_diff(w.size.x.ceil() as usize) <= 2,
            "{} vs {}",
            r.width,
            w.size.x
        );
        assert!(
            r.height.abs_diff(w.size.y.ceil() as usize) <= 2,
            "{} vs {}",
            r.height,
            w.size.y
        );
    }

    #[test]
    fn show_ids_changes_pixels() {
        let project = stage();
        let plain = render(&project, &RenderOptions::default()).unwrap();
        let ids = render(
            &project,
            &RenderOptions {
                show_ids: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(differs(&plain, &ids));
    }

    #[test]
    fn bad_widget_and_scale_are_errors() {
        let project = stage();
        let err = render(
            &project,
            &RenderOptions {
                widget: Some(WidgetId::new(99_999)),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(err.contains("99999"), "{err}");
        let err = render(
            &project,
            &RenderOptions {
                scale: 0.0,
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(err.contains("scale"), "{err}");
    }

    #[test]
    fn a_big_canvas_at_a_high_scale_is_refused_before_it_is_drawn() {
        // About 7000 x 7000 pixels: each side is allowed, the total is not.
        let project = Project {
            canvas_size: vec2(1000.0, 1000.0),
            ..Project::default()
        };
        let err = render(
            &project,
            &RenderOptions {
                scale: 7.0,
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(err.contains("smaller scale"), "{err}");
    }

    #[test]
    fn a_filled_widget_is_cropped_to_the_rect_the_canvas_gives_it() {
        use crate::widget::{DockArea, Widget, WidgetKind};
        let kind = WidgetKind::Placeholder;
        let mut props = kind.default_props();
        props.fill_width = true;
        let mut project = Project::default();
        project.widgets.push(Widget {
            id: WidgetId::new(1),
            kind,
            pos: egui::pos2(100.0, 50.0),
            size: vec2(60.0, 40.0),
            z: 1,
            area: DockArea::Free,
            props,
            parent: None,
            name: None,
        });
        let rect = project.effective_rects(|area| project.canvas_room(area))[0];
        assert_eq!(rect.width(), project.canvas_size.x - 100.0);
        let r = render(
            &project,
            &RenderOptions {
                widget: Some(WidgetId::new(1)),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(r.width.abs_diff(rect.width() as usize) <= 2, "{}", r.width);
        assert!(r.height.abs_diff(40) <= 2, "{}", r.height);
    }
}
