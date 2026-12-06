//! The design canvas: draws a project's dock areas with real egui layouts.
//!
//! [`show`](crate::canvas::show) is everything the builder draws of a project, and it needs nothing of the application:
//! an [`egui::Context`], the project, the selection and a few [`CanvasOptions`](crate::canvas::CanvasOptions). The GUI calls it
//! from its update loop; a headless caller (a test, the PNG renderer) calls it from
//! [`egui::Context::run`]. It returns where it drew each widget ([`CanvasOutput`](crate::canvas::CanvasOutput)).
//!
//! The canvas draws what the generated code of [`crate::codegen`] draws, and reads the same
//! helpers for the rules both share (`WidgetKind::content_inset`, `Widget::content_inset`,
//! `grid_rows`, `has_default_size`):
//!
//! * the widgets of a dock area are placed from the content origin of the panel, which is
//!   `ui.min_rect().min` at the top of the panel, exactly as `generated_ui` reads it, and from the
//!   corner of the canvas in the central panel;
//! * a container draws its children inside its own body: an absolute child is placed at its canvas
//!   position relative to the content origin of its container (`origin + pos - container.pos -
//!   inset`), and a flow child is simply added to the layout of the container (`ui.horizontal`,
//!   `egui::Grid`, ...), after the previous one, in list order;
//! * a child in a flow is sized the way the generated code sizes it: only when its size is not the
//!   default of its kind and its kind has a size setting of its own.
//!
//! Where this differs from the generated program, on purpose: an empty Layout kind draws its name,
//! so that it can be seen and selected; a Window placed absolutely is a frame in its rect (a real
//! `egui::Window` floats and would leave the canvas), and its children are placed from where the
//! generated window starts its content, whatever the height of the title row of the frame; an
//! Image is a placeholder box; the frame and the title of a disabled container that has children
//! are not greyed, its children are, one by one, so that they stay selectable (a disabled `Ui`
//! registers no selection strips).
//!
//! A widget with `fill_width` (`fill_height`) is drawn with that axis stretched
//! ([`Widget::filled_size`], the one rule of Fill): placed by x/y, from its x (y) to the far edge
//! of its parent's content (`Widget::content_rect`, of the parent as drawn, so a filled child of
//! a filled container follows it), the Canvas or the room of the dock panel for a root; in a flow,
//! over the room left in the layout. The generated code reads the same room at run time, so it
//! stretches with the window. The resize handles that would change a filled axis are hidden.
//!
//! In edit mode every widget has a selection outline, and the four edge strips around its rect
//! select it (Shift toggles it in the selection). A selected widget placed absolutely, without `lock_size`, also has 8 resize handles
//! (corners and edge middles; the new rect is `resize_rect`: Shift resizes about the centre,
//! `keep_aspect` keeps the ratio, Alt skips the grid). A widget in a flow is selected by the strips
//! around the rect egui gave it, and has no handle: its place is its order in the container.
//!
//! Every widget is dragged by its strips: one placed by x/y follows the pointer (a selected one
//! takes the other selected widgets placed by x/y along, by the same offset; one with
//! `lock_position` does not move), one in a flow stays where it is, and the caller shows where the
//! drag would drop and applies the drop when
//! [`CanvasOutput::drag`](crate::canvas::CanvasOutput::drag) reports the release. The drop target
//! (the deepest container under the pointer, and the slot in a flow) is the pure function
//! [`resolve_drop`](crate::canvas::resolve_drop), and [`paint_drop_target`](crate::canvas::paint_drop_target)
//! draws it.
//!
//! In edit mode the body of a widget selects it as well: a sense over the rect it drew, registered
//! after its content, wins the hit test over the widget itself, which is never activated (a Button
//! is not pressed, a TextEdit not focused, a CollapsingHeader not opened). A click on it selects
//! the widget as a click on a strip does, and a drag on it moves the widget as a drag of a strip
//! does. A drag on a container's body draws a selection box instead, as one on an empty panel
//! does: the body takes the drag itself, so that no widget under the container gets it. A
//! container's body lies behind its children, which win over it: its place in the hit test is
//! taken at the start of `Canvas::draw_children`, after the container's own parts (its header or
//! title) and before the children, and its rect is set once the container is drawn (egui ranks the
//! widgets of a layer by their first registration in the frame). A floating Window (a Window in a
//! flow) is a layer of its own, where its body and title bar take clicks only, so that a drag
//! still moves the window. With Ctrl held (Cmd on macOS, egui's `command`) no body is sensed, and
//! a click reaches the widget.
//!
//! The Canvas edge is drawn, the central panel outside it is dimmed and its size is written in its
//! bottom-right corner; a widget that leaves the Canvas is kept, with a warning outline. In edit
//! mode the strips just outside its right and bottom edges and the handle at its corner resize it.
//!
//! In edit mode a drag that starts on no strip, handle or widget body of a panel (empty Canvas,
//! an empty panel area, the background of a container) draws a selection box: the
//! selection becomes the widgets whose drawn rect lies wholly inside it
//! ([`box_selection`](crate::canvas::box_selection)), or with Alt held every widget it touches,
//! and with Shift held these are added to the selection present when the drag began. A click on
//! empty Canvas or an empty panel area without a drag clears the selection, unless Shift is held
//! (on a container's background it selects the container). The sense of the box is registered
//! first in each panel, so that everything else wins over it.

use crate::codegen::{grid_rows, has_default_height, has_default_size, has_default_width};
use crate::ops;
use crate::project::Project;
use crate::widget::{DockArea, Widget, WidgetId, WidgetKind, snap_pos_with_grid};
use chrono::{Datelike, NaiveDate};
use egui::{
    Color32, CornerRadius, Frame, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder,
    Vec2, pos2, vec2,
};
use egui_extras::DatePickerButton;
use std::collections::{HashMap, HashSet};

/// Width of the selection strips around a widget, in points.
pub const STRIP_WIDTH: f32 = 6.0;

/// The grid lines are not drawn when they would be closer than this, in points.
pub const MIN_GRID_LINE_SPACING: f32 = 4.0;

/// Width of the strips just outside the right and bottom edges of the Canvas that resize it, and
/// side of the handle at its corner, in points. The strips of a widget flush with the edge lie
/// over the inner part of them ([`STRIP_WIDTH`]): the widget keeps its strips, and the outer part
/// of the edge still resizes the Canvas.
pub const CANVAS_STRIP_WIDTH: f32 = 10.0;

/// The smallest Canvas, in points, either way.
pub const MIN_CANVAS_SIZE: f32 = 100.0;

/// The outline of a widget that does not lie wholly inside the Canvas.
pub const OUTSIDE_CANVAS: Color32 = Color32::ORANGE;

/// A widget drag as it started: where the widget was and how far the pointer has gone since. The
/// position is always computed from these two (`snap(start + total)`), never from the previous
/// position, so a drag made of many deltas smaller than the grid still moves the widget.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DragGesture {
    /// The position of the widget when the drag started.
    pub start: Pos2,
    /// The sum of the pointer deltas since then.
    pub total: Vec2,
}

impl DragGesture {
    pub fn new(start: Pos2) -> Self {
        Self {
            start,
            total: Vec2::ZERO,
        }
    }

    /// Adds a frame's pointer delta.
    pub fn add(&mut self, delta: Vec2) {
        self.total += delta;
    }

    /// Where the dragged widget goes: the start plus the total offset, snapped to `grid` when it
    /// is `Some`, then kept inside `[0, max]`.
    pub fn target(&self, grid: Option<f32>, max: Vec2) -> Pos2 {
        let mut p = self.start + self.total;
        if let Some(grid) = grid {
            p = snap_pos_with_grid(p, grid);
        }
        pos2(
            p.x.clamp(0.0, max.x.max(0.0)),
            p.y.clamp(0.0, max.y.max(0.0)),
        )
    }
}

/// The part of the Canvas a canvas resize drags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum CanvasEdge {
    /// The right edge: the width.
    Right,
    /// The bottom edge: the height.
    Bottom,
    /// The handle at the bottom-right corner: both.
    Corner,
}

impl CanvasEdge {
    /// The Canvas size a drag of this edge gives. `gesture` started at the size as a point
    /// (`pos2(width, height)`); the dragged side is the start plus the total offset, snapped to
    /// `grid` when it is `Some`, and no side is under [`MIN_CANVAS_SIZE`].
    pub fn resize(self, gesture: &DragGesture, grid: Option<f32>) -> Vec2 {
        let target = gesture.target(grid, Vec2::splat(f32::INFINITY));
        let start = gesture.start;
        let (x, y) = match self {
            Self::Right => (target.x, start.y),
            Self::Bottom => (start.x, target.y),
            Self::Corner => (target.x, target.y),
        };
        vec2(x.max(MIN_CANVAS_SIZE), y.max(MIN_CANVAS_SIZE))
    }
}

/// The Canvas size that fills `view`, the visible room of the central panel: whole points, and no
/// side under [`MIN_CANVAS_SIZE`]. View → Fit canvas to view sets it.
pub fn fitted_canvas_size(view: Vec2) -> Vec2 {
    vec2(
        view.x.floor().max(MIN_CANVAS_SIZE),
        view.y.floor().max(MIN_CANVAS_SIZE),
    )
}

/// The smallest widget a resize handle makes, in points.
pub const MIN_WIDGET_SIZE: Vec2 = vec2(20.0, 16.0);

/// The outline of a selection box; it is filled with the same colour, translucent.
pub const BOX_SELECT: Color32 = Color32::from_rgb(110, 170, 255);

/// Side of the square drawn for a resize handle, in points.
pub const HANDLE_SIZE: f32 = 8.0;

/// Side of the square in which a resize handle senses the pointer: a point more than the drawn
/// square on each side.
pub const HANDLE_HIT: f32 = HANDLE_SIZE + 2.0;

/// One of the 8 resize handles of a selected widget: the 4 corners and the middles of the 4 edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ResizeHandle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

impl ResizeHandle {
    pub const ALL: [Self; 8] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Right,
        Self::BottomRight,
        Self::Bottom,
        Self::BottomLeft,
        Self::Left,
    ];

    /// The sides the handle drags, per axis: `-1` the left (top) edge, `1` the right (bottom)
    /// edge, `0` none (an edge handle leaves the other axis alone).
    pub fn sides(self) -> (f32, f32) {
        match self {
            Self::TopLeft => (-1.0, -1.0),
            Self::Top => (0.0, -1.0),
            Self::TopRight => (1.0, -1.0),
            Self::Right => (1.0, 0.0),
            Self::BottomRight => (1.0, 1.0),
            Self::Bottom => (0.0, 1.0),
            Self::BottomLeft => (-1.0, 1.0),
            Self::Left => (-1.0, 0.0),
        }
    }

    /// Whether a drag of the handle leaves the top-left corner where it is: the right, bottom and
    /// bottom-right handles, the only ones of a widget with `lock_position`.
    pub fn keeps_origin(self) -> bool {
        let (sx, sy) = self.sides();
        sx >= 0.0 && sy >= 0.0
    }

    /// Whether a drag of the handle changes a filled axis (`fill_width` is `x`, `fill_height`
    /// `y`): such a handle is hidden, the parent sizes that axis.
    pub fn changes_filled_axis(self, x: bool, y: bool) -> bool {
        let (sx, sy) = self.sides();
        (sx != 0.0 && x) || (sy != 0.0 && y)
    }

    /// Where the handle of a widget whose strips lie around `rect` lies: on their middle line.
    pub fn center(self, rect: Rect) -> Pos2 {
        self.center_at(rect, STRIP_WIDTH / 2.0)
    }

    /// Where the handle of a container in a flow lies, whose strips lie around `zone`, the rect
    /// with the strips of its children: far enough out that the whole hit rect of the handle
    /// stays outside `zone`, off the strips of the children.
    pub fn center_outside(self, zone: Rect) -> Pos2 {
        self.center_at(zone, HANDLE_HIT / 2.0)
    }

    /// The handle on `rect` expanded by `gap`.
    fn center_at(self, rect: Rect, gap: f32) -> Pos2 {
        let r = rect.expand(gap);
        let (sx, sy) = self.sides();
        r.center() + vec2(sx * r.width() / 2.0, sy * r.height() / 2.0)
    }

    fn cursor(self) -> egui::CursorIcon {
        use egui::CursorIcon::*;
        match self {
            Self::TopLeft | Self::BottomRight => ResizeNwSe,
            Self::TopRight | Self::BottomLeft => ResizeNeSw,
            Self::Top | Self::Bottom => ResizeVertical,
            Self::Left | Self::Right => ResizeHorizontal,
        }
    }
}

/// How the modifiers held during a resize change it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ResizeModifiers {
    /// Shift: the widget grows or shrinks about its centre, both opposite sides moving.
    pub symmetric: bool,
    /// The grid the size snaps to; `None` when snapping is off or Alt is held.
    pub grid: Option<f32>,
    /// `lock_position`: the top-left corner stays, whatever the handle and Shift.
    pub pinned: bool,
}

/// The rect a drag of `handle` by `offset` (the pointer's distance from the press) gives a widget
/// whose rect was `start` when the drag began, all in the coordinates of its dock area.
///
/// The dragged sides move by the offset (both opposite sides, about the centre, when
/// `modifiers.symmetric`); the other sides stay. The new size is snapped to `modifiers.grid`. With
/// `keep_aspect` the ratio of `start` is kept: a corner follows the axis that changed more, an
/// edge handle adjusts the other axis about the centre. With `modifiers.pinned` the top-left corner
/// stays whatever the handle, Shift and the ratio: only the right and bottom sides move. The rect stays inside `bounds` (a
/// widget that already crossed it is not made to shrink, only kept from growing further across),
/// and no side is under `min`.
pub(crate) fn resize_rect(
    start: Rect,
    handle: ResizeHandle,
    offset: Vec2,
    modifiers: ResizeModifiers,
    keep_aspect: bool,
    min: Vec2,
    bounds: Rect,
) -> Rect {
    let (sx, sy) = handle.sides();
    let symmetric = modifiers.symmetric && !modifiers.pinned;
    let grow = if symmetric { 2.0 } else { 1.0 };
    let snap = |v: f32| match modifiers.grid {
        Some(g) if g > 0.0 => (v / g).round() * g,
        _ => v,
    };
    // A dragged axis: the start plus the offset (twice it about the centre), snapped; at least the
    // minimum, so that the ratio below never divides by nothing.
    let length = |s: f32, now: f32, by: f32, least: f32| -> f32 {
        if s == 0.0 {
            now
        } else {
            snap(now + grow * s * by).max(least)
        }
    };
    let mut w = length(sx, start.width(), offset.x, min.x);
    let mut h = length(sy, start.height(), offset.y, min.y);
    let ratio = start.width() / start.height();
    let aspect = keep_aspect && ratio.is_finite() && ratio > 0.0;
    if aspect {
        let by_width = match (sx != 0.0, sy != 0.0) {
            (true, false) => true,
            (false, true) => false,
            _ => (w / start.width() - 1.0).abs() >= (h / start.height() - 1.0).abs(),
        };
        if by_width {
            h = w / ratio;
        } else {
            w = h * ratio;
        }
    }

    // Each axis is anchored at the side that stays (the low one when pinned), or at the centre
    // when both sides move (Shift) or neither is dragged.
    #[derive(Clone, Copy)]
    enum Anchor {
        Low,
        Centre,
        High,
    }
    let anchor = |s: f32| {
        if modifiers.pinned || s > 0.0 && !symmetric {
            Anchor::Low
        } else if symmetric || s == 0.0 {
            Anchor::Centre
        } else {
            Anchor::High
        }
    };
    let (mx, my) = (anchor(sx), anchor(sy));
    let anchored = |m: Anchor, lo: f32, hi: f32| -> f32 {
        match m {
            Anchor::Low => lo,
            Anchor::Centre => (lo + hi) / 2.0,
            Anchor::High => hi,
        }
    };
    let ax = anchored(mx, start.min.x, start.max.x);
    let ay = anchored(my, start.min.y, start.max.y);
    // The largest size that keeps the rect inside `bounds` from its anchor; a widget that already
    // crosses the bounds may keep its size.
    let room = |m: Anchor, a: f32, lo: f32, hi: f32, now: f32| -> f32 {
        let fits = match m {
            Anchor::Low => hi - a,
            Anchor::Centre => 2.0 * (a - lo).min(hi - a),
            Anchor::High => a - lo,
        };
        fits.max(now)
    };
    let max_w = room(mx, ax, bounds.min.x, bounds.max.x, start.width());
    let max_h = room(my, ay, bounds.min.y, bounds.max.y, start.height());
    if aspect {
        let fit = (max_w / w).min(max_h / h).min(1.0);
        if fit.is_finite() && fit > 0.0 {
            w *= fit;
            h *= fit;
        }
        let grow_to_min = (min.x / w).max(min.y / h).max(1.0);
        if grow_to_min.is_finite() {
            w *= grow_to_min;
            h *= grow_to_min;
        }
    } else {
        w = w.min(max_w).max(min.x);
        h = h.min(max_h).max(min.y);
    }

    let place = |m: Anchor, a: f32, len: f32| -> f32 {
        match m {
            Anchor::Low => a,
            Anchor::Centre => a - len / 2.0,
            Anchor::High => a - len,
        }
    };
    Rect::from_min_size(pos2(place(mx, ax, w), place(my, ay, h)), vec2(w, h))
}

/// A drag of the widgets that move together: the selected widgets placed by x/y, when the grabbed
/// one is selected, or the grabbed one alone.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GroupMove {
    /// The widget whose strips are dragged.
    pub grabbed: WidgetId,
    /// Its drag: where it was and the pointer's offset since the press.
    pub gesture: DragGesture,
    /// Its size and the room of its dock area: it stays inside. A filled axis counts at
    /// [`MIN_WIDGET_SIZE`]: it ends at the far edge wherever the widget lies.
    pub grabbed_size: Vec2,
    pub grabbed_bounds: Vec2,
    /// The widgets that move, none nested in another (the nested ones move with them): each with
    /// its position when the drag began, its size (a filled axis at [`MIN_WIDGET_SIZE`]) and the
    /// room of its dock area.
    pub members: Vec<(WidgetId, Pos2, Vec2, Vec2)>,
}

impl GroupMove {
    /// Whether the grabbed widget moves alone. Only then is the drag a drop that may nest it in a
    /// container or take it out of one ([`CanvasOutput::drag`]); a group, or a widget carried by
    /// a selected container around it, is only moved.
    pub fn alone(&self) -> bool {
        matches!(self.members.as_slice(), [(only, ..)] if *only == self.grabbed)
    }

    /// The offset every member moves by: the one the grabbed widget gets from its drag (snapped to
    /// `grid`, inside its area), then cut so that no member leaves its area further than it was.
    pub fn offset(&self, grid: Option<f32>) -> Vec2 {
        let target = self
            .gesture
            .target(grid, self.grabbed_bounds - self.grabbed_size);
        let mut d = target - self.gesture.start;
        for &(_, start, size, bounds) in &self.members {
            let lo = (-start.to_vec2()).min(Vec2::ZERO);
            let hi = (bounds - size - start.to_vec2()).max(Vec2::ZERO);
            d = d.max(lo).min(hi);
        }
        d
    }
}

/// A drag of a resize handle: the rect of the widget when it began, in the coordinates of its dock
/// area, and the pointer's offset since the press.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ResizeGesture {
    pub start: Rect,
    pub total: Vec2,
}

/// The fill of the resize handles.
pub const RESIZE_HANDLE: Color32 = Color32::from_rgb(100, 160, 255);

/// The index of the surface of `area` in [`Canvas::area_bounds`].
fn surface(area: DockArea) -> usize {
    match area {
        DockArea::Top => 0,
        DockArea::Bottom => 1,
        DockArea::Left => 2,
        DockArea::Right => 3,
        DockArea::Center | DockArea::Free => 4,
    }
}

/// What [`show`] needs besides the project and the selection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanvasOptions {
    /// Grid size in points: a dragged widget snaps to it, and the grid lines are this far apart.
    pub grid_size: f32,
    /// Whether to draw the grid lines.
    pub show_grid: bool,
    /// Whether a dragged widget snaps to the grid (Alt held while dragging skips it).
    pub snap_to_grid: bool,
    /// Edit mode (selection handles, dragging and resizing) rather than preview mode, which draws
    /// the widgets to be used.
    pub edit_mode: bool,
    /// Whether to show the Canvas edge: its border, the central panel dimmed outside it, its
    /// `W × H` label, and a warning outline on the widgets that leave it. The PNG renderer, which
    /// draws the generated app, turns it off.
    pub canvas_edge: bool,
}

impl Default for CanvasOptions {
    fn default() -> Self {
        Self {
            grid_size: 8.0,
            show_grid: false,
            snap_to_grid: true,
            edit_mode: true,
            canvas_edge: true,
        }
    }
}

/// Where a dock area lies on the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AreaGeometry {
    /// The whole panel (or, for the central area, the canvas): where a drop lands in the area.
    pub rect: Rect,
    /// The content origin: where `x = 0, y = 0` of the widgets of the area lies. It is the origin
    /// the generated code places them from.
    pub origin: Pos2,
    /// The content size of the area from `origin`: the room of its filled roots (Fill) and the
    /// content of Fit to parent for a root. The Canvas size for the central area, the room left
    /// in the panel (`ui.available_size()` at its top, as the generated code reads it) for a dock
    /// panel.
    pub room: Vec2,
}

/// Where the dock areas of the last frame lie; an area that is not enabled has none.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CanvasAreas {
    /// The top panel.
    pub top: Option<AreaGeometry>,
    /// The bottom panel.
    pub bottom: Option<AreaGeometry>,
    /// The left panel.
    pub left: Option<AreaGeometry>,
    /// The right panel.
    pub right: Option<AreaGeometry>,
    /// The central panel: the design canvas, which holds the Center and Free areas.
    pub center: Option<AreaGeometry>,
}

impl CanvasAreas {
    /// The geometry of `area`; the Free area lies in the central canvas.
    pub fn geometry(&self, area: DockArea) -> Option<AreaGeometry> {
        match area {
            DockArea::Top => self.top,
            DockArea::Bottom => self.bottom,
            DockArea::Left => self.left,
            DockArea::Right => self.right,
            DockArea::Center | DockArea::Free => self.center,
        }
    }

    /// The area `pos` lies in: the panels first, then the canvas, and Free outside all of them.
    pub fn area_at(&self, pos: Pos2) -> DockArea {
        [
            (DockArea::Top, self.top),
            (DockArea::Bottom, self.bottom),
            (DockArea::Left, self.left),
            (DockArea::Right, self.right),
            (DockArea::Center, self.center),
        ]
        .into_iter()
        .find(|(_, geometry)| geometry.is_some_and(|g| g.rect.contains(pos)))
        .map_or(DockArea::Free, |(area, _)| area)
    }
}

/// What [`show`] reports.
#[derive(Clone, Debug, Default)]
pub struct CanvasOutput {
    /// Where the dock areas lie.
    pub areas: CanvasAreas,
    /// The rect each widget was drawn in, in screen coordinates: its own rect when placed
    /// absolutely, and the rect egui gave it in the layout of its container when placed in a flow.
    /// A widget that was not drawn (a project with a widget in a disabled area) has none.
    pub drawn: HashMap<WidgetId, Rect>,
    /// The widget being dragged by its selection strips, if any: the caller decides where it
    /// lands ([`resolve_drop`]) and applies the drop when `released`. A drag that moves several
    /// widgets (the selection, or a widget with a selected container around it) is no drop, and
    /// neither is a drag of a widget placed by x/y with `lock_position`: they report none.
    pub drag: Option<WidgetDrag>,
    /// The visible room of the central panel, where the Canvas starts: View → Fit canvas to view
    /// sizes the Canvas to it ([`fitted_canvas_size`]).
    pub view: Option<Rect>,
}

/// A widget dragged by the strips around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidgetDrag {
    /// The dragged widget.
    pub id: WidgetId,
    /// The pointer, in screen coordinates.
    pub pointer: Option<Pos2>,
    /// Whether the button was released in this frame: the drop.
    pub released: bool,
    /// The area its strips cover: its rect, or for a container in a flow the rect with the
    /// strips of its children, and the width of a strip around it. While the pointer is in it a
    /// child of a flow stays where it is ([`resolve_drop_in_zone`]).
    pub zone: Rect,
}

/// Draws the dock areas of `project` and returns where it drew them.
///
/// Panels are shown for the enabled areas, then the central panel with the design canvas. In
/// edit mode the user's drags and clicks change `project` (positions, sizes) and `selected`; so do
/// the interactive widgets in either mode (a toggled checkbox, a typed text).
pub fn show(
    ctx: &egui::Context,
    project: &mut Project,
    selected: &mut Vec<WidgetId>,
    options: &CanvasOptions,
) -> CanvasOutput {
    let enabled = [
        project.panel_top_enabled,
        project.panel_bottom_enabled,
        project.panel_left_enabled,
        project.panel_right_enabled,
    ];
    let mut canvas = Canvas::new(project, selected, *options);
    canvas.body_senses = options.edit_mode && !ctx.input(|i| i.modifiers.command);
    let bounds_id = Id::new("rb_area_bounds");
    canvas.area_bounds = ctx
        .data(|d| d.get_temp::<[Option<Vec2>; 5]>(bounds_id))
        .unwrap_or_default();
    canvas.area_bounds[surface(DockArea::Center)] = Some(canvas.project.canvas_size);
    let mut areas = CanvasAreas::default();
    let mut view = None;

    if enabled[0] {
        egui::TopBottomPanel::top("rb_top")
            .resizable(true)
            .show(ctx, |ui| {
                areas.top = Some(canvas.panel(ui, DockArea::Top));
            });
    }
    if enabled[1] {
        egui::TopBottomPanel::bottom("rb_bottom")
            .resizable(true)
            .show(ctx, |ui| {
                areas.bottom = Some(canvas.panel(ui, DockArea::Bottom));
            });
    }
    if enabled[2] {
        egui::SidePanel::left("rb_left")
            .resizable(true)
            .show(ctx, |ui| {
                areas.left = Some(canvas.panel(ui, DockArea::Left));
            });
    }
    if enabled[3] {
        egui::SidePanel::right("rb_right")
            .resizable(true)
            .show(ctx, |ui| {
                areas.right = Some(canvas.panel(ui, DockArea::Right));
            });
    }
    egui::CentralPanel::default().show(ctx, |ui| {
        view = Some(ui.max_rect());
        let origin = ui.min_rect().min;
        // The box selection senses the panel before anything else, so that everything wins.
        canvas.box_sense(ui, surface(DockArea::Center));
        // The edges are registered before the widgets, so that the strips of a widget flush with
        // the edge lie over them (see `CANVAS_STRIP_WIDTH`). A drag of one resizes the Canvas,
        // which this frame already draws at its new size.
        if canvas.options.edit_mode {
            let rect = Rect::from_min_size(origin, canvas.project.canvas_size);
            canvas.canvas_edges(ui, rect);
        }
        // Fixed canvas to mirror the generated app.
        let rect = Rect::from_min_size(origin, canvas.project.canvas_size);
        areas.center = Some(AreaGeometry {
            rect,
            origin: rect.min,
            room: rect.size(),
        });
        if canvas.options.canvas_edge {
            dim_outside(ui, rect);
            canvas.canvas_rect = Some(rect);
        }
        ui.allocate_painter(rect.size(), Sense::hover());
        canvas.bounds = rect.size();
        canvas.area_bounds[surface(DockArea::Center)] = Some(canvas.bounds);
        if canvas.options.show_grid {
            draw_grid(ui, rect, canvas.options.grid_size);
        }
        if canvas.options.canvas_edge {
            ui.painter().rect_stroke(
                rect,
                0.0,
                Stroke::new(1.0_f32, Color32::from_gray(140)),
                StrokeKind::Outside,
            );
        }
        for area in [DockArea::Center, DockArea::Free] {
            canvas.draw_roots(ui, area, rect.min, rect.size());
        }
        canvas.resize_handles(ui);
        if canvas.options.canvas_edge {
            size_label(ui, rect);
        }
    });
    // A panel that is not shown has no room.
    for (shown, i) in enabled.into_iter().zip(0..) {
        if !shown {
            canvas.area_bounds[i] = None;
        }
    }
    let area_bounds = canvas.area_bounds;
    ctx.data_mut(|d| d.insert_temp(bounds_id, area_bounds));
    // Every widget has its drawn rect now: the box selects among all of them.
    canvas.box_select(ctx);
    CanvasOutput {
        areas,
        drawn: canvas.drawn,
        drag: canvas.drag,
        view,
    }
}

/// Dims the central panel outside the Canvas `canvas`.
fn dim_outside(ui: &Ui, canvas: Rect) {
    let panel = ui.clip_rect();
    let fill = Color32::from_black_alpha(70);
    // Above and below the Canvas the whole width, beside it its height.
    let pieces = [
        Rect::from_min_max(panel.min, pos2(panel.max.x, canvas.min.y)),
        Rect::from_min_max(pos2(panel.min.x, canvas.max.y), panel.max),
        Rect::from_min_max(
            pos2(panel.min.x, canvas.min.y),
            pos2(canvas.min.x, canvas.max.y),
        ),
        Rect::from_min_max(
            pos2(canvas.max.x, canvas.min.y),
            pos2(panel.max.x, canvas.max.y),
        ),
    ];
    for piece in pieces {
        if piece.is_positive() {
            ui.painter().rect_filled(piece, 0.0, fill);
        }
    }
}

/// The text of the size label of a Canvas of `size`.
fn size_text(size: Vec2) -> String {
    format!("{} × {}", size.x.round(), size.y.round())
}

/// Writes the size of the Canvas `canvas` in its bottom-right corner, over the widgets.
fn size_label(ui: &Ui, canvas: Rect) {
    ui.painter().text(
        canvas.max - vec2(4.0, 2.0),
        egui::Align2::RIGHT_BOTTOM,
        size_text(canvas.size()),
        egui::FontId::proportional(11.0),
        ui.visuals().weak_text_color(),
    );
}

/// Draws the grid lines inside `rect`, `grid` points apart.
fn draw_grid(ui: &Ui, rect: Rect, grid: f32) {
    // Lines closer than this are a haze, not a guide.
    if grid < MIN_GRID_LINE_SPACING {
        return;
    }
    let painter = ui.painter_at(rect);
    let g = grid.max(1.0);
    let cols = (rect.width() / g) as i32;
    let rows = (rect.height() / g) as i32;
    let stroke = Stroke::new(1.0_f32, Color32::from_white_alpha(10));
    for c in 0..=cols {
        let x = rect.left() + c as f32 * g;
        painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], stroke);
    }
    for r in 0..=rows {
        let y = rect.top() + r as f32 * g;
        painter.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], stroke);
    }
}

/// The state of one drawing of the canvas.
struct Canvas<'a> {
    project: &'a mut Project,
    selected: &'a mut Vec<WidgetId>,
    options: CanvasOptions,
    /// For each widget of the list, the indices of its children in list order.
    kids: Vec<Vec<usize>>,
    /// The indices of the widgets that are not nested in a container, by dock area, in list order.
    roots: Vec<(DockArea, Vec<usize>)>,
    /// The size of the area being drawn: a dragged or resized widget stays inside it.
    bounds: Vec2,
    /// The room of each surface (the four panels, then the canvas) as last drawn: the widgets of
    /// a group move stay inside theirs. A panel not drawn yet in this frame has the room of the
    /// previous one.
    area_bounds: [Option<Vec2>; 5],
    /// The Canvas on the screen while the central panel is drawn and its edge is shown: a widget
    /// that does not lie wholly inside it gets the warning outline.
    canvas_rect: Option<Rect>,
    /// Whether a container being drawn is disabled: its children are drawn disabled one by one,
    /// not in one disabled scope, because a disabled `Ui` would not register the selection strips
    /// of the children.
    inherited_disabled: bool,
    drawn: HashMap<WidgetId, Rect>,
    /// For each widget drawn so far, the outer boundary of the area its selection strips cover.
    zones: HashMap<WidgetId, Rect>,
    /// The widget being dragged by its strips.
    drag: Option<WidgetDrag>,
    /// The resize handles to register once every widget of the panel being drawn has its strips.
    pending_handles: Vec<PendingHandles>,
    /// What the pointer did to the box selection sense of the panels in this frame.
    box_events: BoxEvents,
    /// The rect of the box selection sense of the panel being drawn ([`Self::box_sense`]), which
    /// bounds a box: none when the panel has none.
    box_surface: Option<Rect>,
    /// Whether the bodies of the widgets are sensed: in edit mode, without Ctrl (Cmd on macOS)
    /// held, which lets a click reach the widget itself.
    body_senses: bool,
}

/// What the pointer did in this frame to the senses a widget is grabbed by: its strips and its
/// body.
#[derive(Clone, Copy, Debug, Default)]
struct Grab {
    clicked: bool,
    dragged: bool,
    /// The pointer's movement over the senses that are dragged.
    delta: Vec2,
    started: bool,
    stopped: bool,
}

impl Grab {
    fn add(&mut self, resp: &egui::Response) {
        self.clicked |= resp.clicked();
        if resp.dragged() {
            self.dragged = true;
            self.delta += resp.drag_delta();
        }
        self.started |= resp.drag_started();
        self.stopped |= resp.drag_stopped();
    }
}

/// The id of the sense over the body of the widget `id` ([`Canvas::chrome`]).
fn body_sense_id(id: WidgetId) -> Id {
    Id::new(("rb_body", id))
}

/// What the pointer did to the box selection sense of the panels ([`Canvas::box_sense`]).
#[derive(Clone, Copy, Debug, Default)]
struct BoxEvents {
    /// A box began: the rect of the sense of its panel, which bounds the box.
    started: Option<Rect>,
    dragged: bool,
    stopped: bool,
    /// A click without a drag.
    clicked: bool,
}

/// A selection box being dragged, kept from frame to frame.
#[derive(Clone, Debug)]
struct BoxGesture {
    /// Where the button was pressed.
    start: Pos2,
    /// The sense of the panel it started in: the box stays inside it.
    surface: Rect,
    /// The selection when the drag began, which Shift adds to.
    base: Vec<WidgetId>,
}

/// The resize handles of a selected widget, waiting for [`Canvas::resize_handles`].
struct PendingHandles {
    /// The widget.
    index: usize,
    /// The rect the handles lie around: the rect of the widget, or for a container in a flow the
    /// rect with the strips of its children, so that its handles stay off them.
    around: Rect,
    /// Whether `around` holds the strips of children: the handles then lie wholly outside it.
    outside: bool,
    /// The room of its dock area.
    bounds: Vec2,
    /// The clip rect of the `Ui` it was drawn in (a scroll box clips its children).
    clip: Rect,
}

impl<'a> Canvas<'a> {
    fn new(
        project: &'a mut Project,
        selected: &'a mut Vec<WidgetId>,
        options: CanvasOptions,
    ) -> Self {
        // The nesting of the project: a widget is a root or the child of one container.
        let parent = project.parent_indices();
        let mut kids = vec![Vec::new(); project.widgets.len()];
        let mut roots: Vec<(DockArea, Vec<usize>)> = [
            DockArea::Top,
            DockArea::Bottom,
            DockArea::Left,
            DockArea::Right,
            DockArea::Center,
            DockArea::Free,
        ]
        .into_iter()
        .map(|area| (area, Vec::new()))
        .collect();
        for (i, w) in project.widgets.iter().enumerate() {
            match parent[i] {
                Some(container) => kids[container].push(i),
                None => {
                    if let Some((_, indices)) = roots.iter_mut().find(|(area, _)| *area == w.area) {
                        indices.push(i);
                    }
                }
            }
        }
        Self {
            project,
            selected,
            options,
            kids,
            roots,
            bounds: Vec2::ZERO,
            area_bounds: [None; 5],
            canvas_rect: None,
            inherited_disabled: false,
            drawn: HashMap::new(),
            zones: HashMap::new(),
            drag: None,
            pending_handles: Vec::new(),
            box_events: BoxEvents::default(),
            box_surface: None,
            body_senses: false,
        }
    }

    /// Registers the sense of the box selection over the panel in `ui` (`key` tells the panels
    /// apart), in edit mode. It comes before every other sense of the panel, which then wins the
    /// hit test, and it keeps off the resize lines of the dock panels around it.
    fn box_sense(&mut self, ui: &Ui, key: usize) {
        self.box_surface = None;
        if !self.options.edit_mode {
            return;
        }
        let grab = ui.style().interaction.resize_grab_radius_side + 1.0;
        let rect = ui.max_rect().intersect(ui.clip_rect().shrink(grab));
        if !rect.is_positive() {
            return;
        }
        self.box_surface = Some(rect);
        let resp = ui.interact(
            rect,
            Id::new(("rb_box_select", key)),
            Sense::click_and_drag(),
        );
        self.box_drag(&resp, rect);
        self.box_events.clicked |= resp.clicked();
    }

    /// Records a drag of `resp`, a sense that draws a selection box bounded by `surface`: the box
    /// sense of a panel, or the body of a container in it ([`Self::chrome`]).
    fn box_drag(&mut self, resp: &egui::Response, surface: Rect) {
        let events = &mut self.box_events;
        if resp.drag_started() {
            events.started = Some(surface);
        }
        events.dragged |= resp.dragged();
        events.stopped |= resp.drag_stopped();
    }

    /// Applies what the pointer did to the box selection in this frame, once every widget has its
    /// drawn rect: a click clears the selection (not with Shift), and while a box is dragged the
    /// selection is its [`box_selection`], and the box is painted over everything.
    fn box_select(&mut self, ctx: &egui::Context) {
        let gesture_id = Id::new("rb_box_gesture");
        if !self.options.edit_mode {
            ctx.data_mut(|d| d.remove::<BoxGesture>(gesture_id));
            return;
        }
        let events = self.box_events;
        let (alt, shift) = ctx.input(|i| (i.modifiers.alt, i.modifiers.shift));
        if events.clicked && !shift {
            self.selected.clear();
        }
        if let Some(surface) = events.started {
            let start = ctx
                .input(|i| i.pointer.press_origin().or(i.pointer.interact_pos()))
                .unwrap_or(surface.min);
            let gesture = BoxGesture {
                start,
                surface,
                base: self.selected.clone(),
            };
            ctx.data_mut(|d| d.insert_temp(gesture_id, gesture));
        }
        if !(events.dragged || events.stopped) {
            return;
        }
        let Some(gesture) = ctx.data_mut(|d| d.get_temp::<BoxGesture>(gesture_id)) else {
            return;
        };
        let now = ctx
            .input(|i| i.pointer.interact_pos())
            .unwrap_or(gesture.start);
        let rect = Rect::from_two_pos(gesture.start, now).intersect(gesture.surface);
        *self.selected = box_selection(
            self.project,
            &self.drawn,
            rect,
            alt,
            shift.then_some(gesture.base.as_slice()),
        );
        if events.stopped {
            ctx.data_mut(|d| d.remove::<BoxGesture>(gesture_id));
            return;
        }
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            Id::new("rb_box_select_paint"),
        ));
        let [r, g, b, _] = BOX_SELECT.to_array();
        painter.rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(r, g, b, 40));
        painter.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0_f32, BOX_SELECT),
            StrokeKind::Inside,
        );
    }

    /// The strips just outside the right and bottom edges of the Canvas `rect` and the handle at
    /// its corner: a drag of one resizes the Canvas (`project.canvas_size`) from its size when the
    /// drag began plus the pointer's offset from the press, snapped to the grid unless Alt is held
    /// or snapping is off. The application makes the whole drag one undo step.
    fn canvas_edges(&mut self, ui: &mut Ui, rect: Rect) {
        let w = CANVAS_STRIP_WIDTH;
        let corner = Rect::from_min_size(rect.max, vec2(w, w));
        let edges = [
            (
                CanvasEdge::Right,
                Rect::from_min_max(
                    pos2(rect.max.x, rect.min.y),
                    pos2(rect.max.x + w, rect.max.y),
                ),
                egui::CursorIcon::ResizeHorizontal,
            ),
            (
                CanvasEdge::Bottom,
                Rect::from_min_max(
                    pos2(rect.min.x, rect.max.y),
                    pos2(rect.max.x, rect.max.y + w),
                ),
                egui::CursorIcon::ResizeVertical,
            ),
            (CanvasEdge::Corner, corner, egui::CursorIcon::ResizeNwSe),
        ];
        let gesture_id = Id::new("rb_canvas_resize_gesture");
        // Alt skips the snapping for this drag.
        let alt = ui.ctx().input(|i| i.modifiers.alt);
        let grid = (self.options.snap_to_grid && !alt).then_some(self.options.grid_size);
        // The strips sense clicks too: egui gives a press on a drag-only strip to a clickable
        // widget near it whose rect the strip contains, the strip of a widget flush with the edge.
        let sense = Sense::click_and_drag();
        for (edge, strip, cursor) in edges {
            let resp = ui.interact(strip, Id::new(("rb_canvas_edge", edge)), sense);
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(cursor);
            }
            if resp.drag_started() {
                ui.ctx().data_mut(|d| d.remove::<DragGesture>(gesture_id));
            }
            if resp.dragged() {
                let size = self.project.canvas_size;
                let mut gesture = ui
                    .ctx()
                    .data_mut(|d| d.get_temp::<DragGesture>(gesture_id))
                    .unwrap_or_else(|| DragGesture::new(pos2(size.x, size.y)));
                // As for a widget drag, the offset is the pointer's distance from the press.
                match ui
                    .ctx()
                    .input(|i| (i.pointer.press_origin(), i.pointer.interact_pos()))
                {
                    (Some(origin), Some(now)) => gesture.total = now - origin,
                    _ => gesture.add(resp.drag_delta()),
                }
                self.project.canvas_size = edge.resize(&gesture, grid);
                ui.ctx().data_mut(|d| d.insert_temp(gesture_id, gesture));
            }
            if resp.drag_stopped() {
                ui.ctx().data_mut(|d| d.remove::<DragGesture>(gesture_id));
            }
        }
        ui.painter()
            .rect_filled(corner.shrink(1.0), 2.0, Color32::from_gray(150));
    }

    /// Draws a dock panel: its widgets, placed from the content origin of the panel.
    fn panel(&mut self, ui: &mut Ui, area: DockArea) -> AreaGeometry {
        let rect = ui.clip_rect();
        let origin = ui.min_rect().min;
        // The room of the filled roots, read where the generated code reads it.
        let room = ui.available_size();
        self.box_sense(ui, surface(area));
        // The widgets lie from the content origin, so the room they have ends at the panel's edge.
        self.bounds = (rect.max - origin).max(Vec2::ZERO);
        self.area_bounds[surface(area)] = Some(self.bounds);
        if self.options.show_grid {
            draw_grid(
                ui,
                Rect::from_min_max(origin, rect.max.max(origin)),
                self.options.grid_size,
            );
        }
        self.draw_roots(ui, area, origin, room);
        self.resize_handles(ui);
        AreaGeometry { rect, origin, room }
    }

    /// Draws the widgets of `area` that are not nested, in z order (equal z in list order: the
    /// later is painted over the earlier), placed from `origin`; `room` is the content size of
    /// the area, where a filled root ends.
    fn draw_roots(&mut self, ui: &mut Ui, area: DockArea, origin: Pos2, room: Vec2) {
        let mut roots = self
            .roots
            .iter()
            .find(|(candidate, _)| *candidate == area)
            .map(|(_, roots)| roots.clone())
            .unwrap_or_default();
        roots.sort_by_key(|&i| self.project.widgets[i].z);
        for index in roots {
            self.draw_absolute(ui, index, origin, Vec2::ZERO, room.to_pos2());
        }
    }

    /// Draws the children of the container `container`, the widget at `index`. In a flow they are
    /// added to the layout of `ui` in list order, a Grid ending its rows where the generated code
    /// does. Otherwise they are placed at their canvas positions from `origin`, the content origin
    /// of the container, in z order, a filled child reaching the far edge of the content of
    /// `container` as drawn (its size is the drawn one, Fill included).
    fn draw_children(&mut self, ui: &mut Ui, index: usize, container: &Widget, origin: Pos2) {
        // The body sense of the container lies behind its children and in front of its own parts
        // drawn so far: its place in the layer is taken here, by a registration that senses
        // nothing yet, and `chrome` (or `window_senses`) sets its rect and sense once the
        // container is drawn. egui keeps a widget where it was first registered in the frame.
        if self.body_senses {
            ui.interact(Rect::NOTHING, body_sense_id(container.id), Sense::hover());
        }
        let outer_disabled = self.inherited_disabled;
        self.inherited_disabled |= !container.props.enabled;
        let mut kids = self.kids[index].clone();
        if container.places_children_in_flow() {
            let kinds: Vec<WidgetKind> = kids
                .iter()
                .map(|&child| self.project.widgets[child].kind)
                .collect();
            let rows = grid_rows(container, &kinds);
            for (child, ends_row) in kids.into_iter().zip(rows.end_row_after) {
                self.draw_flow_child(ui, child);
                if ends_row {
                    ui.end_row();
                }
            }
            if rows.end_row_last {
                ui.end_row();
            }
        } else {
            let offset = container.pos.to_vec2() + container.content_inset();
            let far = container.content_rect().max;
            kids.sort_by_key(|&child| self.project.widgets[child].z);
            for child in kids {
                self.draw_absolute(ui, child, origin, offset, far);
            }
        }
        self.inherited_disabled = outer_disabled;
    }

    /// Whether the widget `w` is drawn disabled: it is, or a container around it is.
    fn is_disabled(&self, w: &Widget) -> bool {
        !w.props.enabled || self.inherited_disabled
    }

    /// Draws the widget at `index` at its own x/y: its rect lies at `pos - offset` from `origin`,
    /// the content origin of its container (zero offset in a dock area). `far` is the far edge of
    /// the content of its parent in canvas coordinates, where a filled axis ends
    /// ([`Widget::filled_size`]).
    fn draw_absolute(&mut self, ui: &mut Ui, index: usize, origin: Pos2, offset: Vec2, far: Pos2) {
        let mut w = self.project.widgets[index].clone();
        w.size = w.filled_size(far - w.pos);
        let rect = Rect::from_min_size(origin + (w.pos.to_vec2() - offset), w.size);
        let backdrop = backdrop(ui, &w);
        // A container with children is not disabled as a whole (see `inherited_disabled`).
        let disabled =
            self.is_disabled(&w) && !(w.kind.is_container() && !self.kids[index].is_empty());
        let content = ui
            .push_id(("widget", w.id), |ui| {
                let mut builder = UiBuilder::new().max_rect(rect);
                if disabled {
                    builder = builder.disabled();
                }
                ui.scope_builder(builder, |ui| self.draw_body(ui, index, &mut w, false, rect))
                    .inner
            })
            .inner;
        self.store_props(index, &w);
        // The body of a leaf is all it drew: content that overflows its rect would otherwise win
        // the hit test over a sense that does not hold it.
        let body = if w.kind.is_container() {
            rect
        } else {
            rect.union(content)
        };
        self.chrome(ui, index, rect, true, backdrop, Some(body));
        // After the body sense, which would hide it from the hover.
        disabled_tooltip(ui, &w, rect);
    }

    /// Draws the widget at `index` as the next cell of the layout of `ui`. A filled axis takes
    /// the room left in the layout ([`Widget::filled_size`]), which the generated code reads at
    /// the same point (`ui.available_width()`).
    fn draw_flow_child(&mut self, ui: &mut Ui, index: usize) {
        let mut w = self.project.widgets[index].clone();
        w.size = w.filled_size(ui.available_size());
        let backdrop = backdrop(ui, &w);
        let disabled =
            self.is_disabled(&w) && !(w.kind.is_container() && !self.kids[index].is_empty());
        let rect = if w.kind == WidgetKind::Window {
            self.floating_window(ui, index, &w)
        } else if disabled {
            ui.add_enabled_ui(false, |ui| {
                self.draw_body(ui, index, &mut w, true, Rect::NOTHING)
            })
            .inner
        } else {
            self.draw_body(ui, index, &mut w, true, Rect::NOTHING)
        };
        self.store_props(index, &w);
        // A floating Window senses its body on its own layer (`window_senses`).
        let body = (w.kind != WidgetKind::Window).then_some(rect);
        self.chrome(ui, index, rect, false, backdrop, body);
        // After the body sense, which would hide it from the hover.
        disabled_tooltip(ui, &w, rect);
    }

    /// Keeps the props the drawing of `w` changed (a toggled checkbox, a typed text).
    fn store_props(&mut self, index: usize, w: &Widget) {
        if self.project.widgets[index].props != w.props {
            self.project.widgets[index].props = w.props.clone();
        }
    }

    /// Draws the body of `w` (the widget at `index`) in `ui` and returns the rect it takes.
    /// `in_flow` is whether it is a cell of a flow; otherwise it is placed in `placed`.
    fn draw_body(
        &mut self,
        ui: &mut Ui,
        index: usize,
        w: &mut Widget,
        in_flow: bool,
        placed: Rect,
    ) -> Rect {
        match w.kind {
            WidgetKind::Group => self.group(ui, index, w, in_flow),
            WidgetKind::CollapsingHeader => self.collapsing_header(ui, index, w),
            WidgetKind::ScrollBox => self.scroll_box(ui, index, w, in_flow),
            WidgetKind::Window => self.window_frame(ui, index, w, placed),
            kind if kind.is_layout() => self.layout(ui, index, w),
            _ => leaf(ui, w, in_flow, self.project.widgets[index].size),
        }
    }

    fn group(&mut self, ui: &mut Ui, index: usize, w: &Widget, in_flow: bool) -> Rect {
        let has_children = !self.kids[index].is_empty();
        let inset = w.content_inset();
        let content_size = vec2(
            (w.size.x - 2.0 * inset.x).max(0.0),
            (w.size.y - 2.0 * inset.y).max(0.0),
        );
        let frame = Frame::group(ui.style()).show(ui, |ui| {
            if !has_children {
                // A filled axis takes all the frame has, as in the generated code.
                ui.set_min_size(vec2(
                    if w.props.fill_width {
                        ui.available_width()
                    } else {
                        w.size.x - 12.0
                    },
                    if w.props.fill_height {
                        ui.available_height()
                    } else {
                        w.size.y - 12.0
                    },
                ));
                let contents = |ui: &mut Ui| {
                    group_title(ui, w);
                    ui.label("(group contents)");
                };
                if w.props.horizontal {
                    ui.horizontal(contents);
                } else {
                    ui.vertical(contents);
                }
            } else if w.places_children_in_flow() {
                // Placed by rect the group is as large as its rect; in a flow it is as large as
                // its content unless the size is not the default.
                if !(in_flow && has_default_size(w)) {
                    ui.set_min_size(content_size);
                }
                // The frame takes the layout of the container the group is in, so the content
                // gets a layout of its own: the title and the separator are part of it.
                let contents = |ui: &mut Ui| {
                    group_title(ui, w);
                    self.draw_children(ui, index, w, Pos2::ZERO);
                };
                if w.props.horizontal {
                    ui.horizontal(contents);
                } else {
                    ui.vertical(contents);
                }
            } else {
                // The layout of the group arranges its title and the separator, and nothing
                // else: the children are placed by rect, outside a horizontal layout.
                ui.set_min_size(content_size);
                let origin = ui.min_rect().min;
                if w.props.horizontal {
                    ui.horizontal(|ui| group_title(ui, w));
                } else {
                    group_title(ui, w);
                }
                self.draw_children(ui, index, w, origin);
            }
        });
        frame.response.rect
    }

    fn collapsing_header(&mut self, ui: &mut Ui, index: usize, w: &Widget) -> Rect {
        let has_children = !self.kids[index].is_empty();
        let response = egui::CollapsingHeader::new(w.props.rich_text(&w.props.text))
            .id_salt(("collapsing_header", w.id))
            .default_open(w.props.checked)
            .show(ui, |ui| {
                if !has_children {
                    ui.label("… place your inner content here …");
                } else if w.places_children_in_flow() {
                    self.draw_children(ui, index, w, Pos2::ZERO);
                } else {
                    let origin = ui.min_rect().min;
                    self.draw_children(ui, index, w, origin);
                }
            });
        match response.body_response {
            Some(body) => response.header_response.rect.union(body.rect),
            None => response.header_response.rect,
        }
    }

    fn scroll_box(&mut self, ui: &mut Ui, index: usize, w: &Widget, in_flow: bool) -> Rect {
        let has_children = !self.kids[index].is_empty();
        // In edit mode a drag on the content draws a selection box instead of scrolling.
        let mut area = egui::ScrollArea::both()
            .id_salt(("scroll_box", w.id))
            .auto_shrink([false, false])
            .scroll_source(egui::scroll_area::ScrollSource {
                drag: !self.options.edit_mode,
                ..Default::default()
            });
        // In a flow the scroll area has a maximum size only when its size is not the default.
        if !(in_flow && has_default_size(w)) {
            area = area.max_width(w.size.x - 4.0).max_height(w.size.y - 4.0);
        }
        let extent = self.children_extent(index, w);
        let output = area.show(ui, |ui| {
            if !has_children {
                ui.label(&w.props.text);
            } else if w.places_children_in_flow() {
                self.draw_children(ui, index, w, Pos2::ZERO);
            } else {
                // The scroll area scrolls over what its content allocates: the extent of the
                // children.
                let origin = ui.min_rect().min;
                ui.set_min_size(extent);
                self.draw_children(ui, index, w, origin);
            }
        });
        ui.painter().rect_stroke(
            output.inner_rect,
            CornerRadius::same(4),
            Stroke::new(1.0_f32, Color32::GRAY),
            StrokeKind::Outside,
        );
        output.inner_rect
    }

    /// The bottom-right corner of the union of the absolute children of `container`, from its
    /// content origin and never negative: the size its content needs to reach every child. A
    /// filled axis of a child needs no room of its own: it reaches as far as the content does.
    fn children_extent(&self, index: usize, container: &Widget) -> Vec2 {
        let content_origin = container.pos.to_vec2() + container.content_inset();
        self.kids[index].iter().fold(Vec2::ZERO, |extent, &child| {
            let c = &self.project.widgets[child];
            extent.max(c.pos.to_vec2() - content_origin + c.filled_size(Vec2::ZERO))
        })
    }

    /// A Window placed absolutely: a frame in `placed`, which stays on the canvas. Its children
    /// are placed from the content origin of the window, `placed.min + inset`.
    fn window_frame(&mut self, ui: &mut Ui, index: usize, w: &Widget, placed: Rect) -> Rect {
        let has_children = !self.kids[index].is_empty();
        let frame = Frame::window(ui.style()).show(ui, |ui| {
            ui.set_min_size(w.size - vec2(16.0, 16.0));
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.strong(&w.props.text);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.small("✕");
                    });
                });
                ui.separator();
                if !has_children {
                    ui.label("(window contents)");
                } else if w.places_children_in_flow() {
                    self.draw_children(ui, index, w, Pos2::ZERO);
                } else {
                    self.draw_children(ui, index, w, placed.min + w.content_inset());
                }
            });
        });
        frame.response.rect
    }

    /// A Window that is a child in a flow: like the generated code, a real `egui::Window` that
    /// floats on its own and takes no place in the layout.
    fn floating_window(&mut self, ui: &mut Ui, index: usize, w: &Widget) -> Rect {
        let has_children = !self.kids[index].is_empty();
        let mut window = egui::Window::new(&w.props.text).id(Id::new(("rb_window", w.id)));
        if !has_default_size(w) {
            window = window.default_size(w.size);
        }
        let ctx = ui.ctx().clone();
        // The window is a layer of its own: the handles of the widgets in it are registered and
        // drawn there, after their strips, not on the layer of the panel that the window covers.
        let outer_handles = std::mem::take(&mut self.pending_handles);
        let shown = window.show(&ctx, |ui| {
            // The title bar lies above the content.
            let content_top = ui.max_rect().top();
            if !has_children {
                ui.label("(window contents)");
            } else if w.places_children_in_flow() {
                self.draw_children(ui, index, w, Pos2::ZERO);
            } else {
                let origin = ui.min_rect().min;
                self.draw_children(ui, index, w, origin);
            }
            self.resize_handles(ui);
            content_top
        });
        // A collapsed window draws nothing in it: its handles are dropped.
        self.pending_handles = outer_handles;
        let Some(shown) = shown else {
            return Rect::NOTHING;
        };
        self.window_senses(&ctx, w.id, &shown.response, shown.inner);
        shown.response.rect
    }

    /// The body sense of the floating Window `id`, shown as `window`, whose content starts at
    /// `content_top` (none when it is collapsed): on the layer of the window, which covers the
    /// panel. It takes clicks only, so that a drag on the window still moves it, and covers the
    /// whole window; its children, drawn after the place `draw_children` took for it, win over it.
    /// Nothing under the window can take a drag there: it is a layer above the panel. A second
    /// sense over the title bar, which egui draws after the content, keeps a click there from
    /// collapsing the window: it selects it too.
    fn window_senses(
        &mut self,
        ctx: &egui::Context,
        id: WidgetId,
        window: &egui::Response,
        content_top: Option<f32>,
    ) {
        if !self.body_senses {
            return;
        }
        let rect = window.rect;
        let layer = Ui::new(
            ctx.clone(),
            Id::new(("rb_window_senses", id)),
            UiBuilder::new().layer_id(window.layer_id).max_rect(rect),
        );
        let title = Rect::from_min_max(
            rect.min,
            pos2(
                rect.max.x,
                content_top.unwrap_or(rect.max.y).max(rect.min.y),
            ),
        );
        let body = layer.interact(rect, body_sense_id(id), Sense::click());
        let title = layer.interact(title, Id::new(("rb_window_title", id)), Sense::click());
        if body.clicked() || title.clicked() {
            self.click_select(ctx, id);
        }
    }

    /// A Layout kind: one egui call around its children, which are in its flow. A Layout kind
    /// placed absolutely is drawn in its rect.
    fn layout(&mut self, ui: &mut Ui, index: usize, w: &Widget) -> Rect {
        if self.kids[index].is_empty() {
            // Nothing to lay out: show the name, so that the layout can be seen and selected.
            return ui.weak(w.kind.display_name()).rect;
        }
        let response = match w.kind {
            WidgetKind::Horizontal => {
                ui.horizontal(|ui| self.draw_children(ui, index, w, Pos2::ZERO))
                    .response
            }
            WidgetKind::Vertical => {
                ui.vertical(|ui| self.draw_children(ui, index, w, Pos2::ZERO))
                    .response
            }
            WidgetKind::HorizontalWrapped => {
                ui.horizontal_wrapped(|ui| self.draw_children(ui, index, w, Pos2::ZERO))
                    .response
            }
            WidgetKind::RightToLeft => {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.draw_children(ui, index, w, Pos2::ZERO)
                })
                .response
            }
            _ => {
                egui::Grid::new(format!("grid_{}", w.id))
                    .num_columns(w.props.columns.max(1))
                    .striped(w.props.striped)
                    .show(ui, |ui| self.draw_children(ui, index, w, Pos2::ZERO))
                    .response
            }
        };
        response.rect
    }

    /// The selection chrome of the widget at `index`, drawn where its body was `rect`: the outline,
    /// and in edit mode the sense over `body` (the rect the body sense covers; none for a floating
    /// Window, see [`Self::window_senses`]) and the strips around the rect, which select it and
    /// drag it ([`Self::grabbed`]). The strips of a container lie outside those of its children.
    /// A selected widget placed by x/y also gets resize handles, which [`Self::resize_handles`]
    /// registers after every strip.
    fn chrome(
        &mut self,
        ui: &mut Ui,
        index: usize,
        rect: Rect,
        absolute: bool,
        backdrop: Option<egui::layers::ShapeIdx>,
        body: Option<Rect>,
    ) {
        let id = self.project.widgets[index].id;
        let kind = self.project.widgets[index].kind;
        self.drawn.insert(id, rect);
        if let Some(at) = backdrop {
            ui.painter().set(at, layout_outline(ui, rect, kind));
        }
        let is_selected = self.selected.contains(&id);
        // A widget is kept when the Canvas shrinks past it, with a warning outline.
        let outside = self
            .canvas_rect
            .is_some_and(|canvas| !canvas.expand(0.5).contains_rect(rect));
        let stroke = if is_selected {
            Stroke::new(2.0_f32, Color32::LIGHT_BLUE)
        } else if outside {
            Stroke::new(1.5_f32, OUTSIDE_CANVAS)
        } else {
            Stroke::new(1.0_f32, Color32::from_gray(90))
        };
        ui.painter()
            .rect_stroke(rect, CornerRadius::same(6), stroke, StrokeKind::Outside);
        if is_selected && outside {
            ui.painter().rect_stroke(
                rect.expand(3.0),
                CornerRadius::same(8),
                Stroke::new(1.0_f32, OUTSIDE_CANVAS),
                StrokeKind::Outside,
            );
        }
        if !self.options.edit_mode {
            return;
        }

        // The strips lie around `grab`, which is the rect of the widget, or, for a container that
        // holds its children in a flow, the rect with the strips of the children inside it: a
        // child at the edge of its container (a Layout kind has no margin) would otherwise have
        // its strips under the ones of the container, which is registered after it and wins the
        // hit test, and could not be selected.
        let pad = STRIP_WIDTH;
        let mut grab = rect;
        if self.project.widgets[index].places_children_in_flow() {
            for &child in &self.kids[index] {
                let c = &self.project.widgets[child];
                if c.kind == WidgetKind::Window {
                    continue;
                }
                if let (Some(zone), Some(drawn)) = (self.zones.get(&c.id), self.drawn.get(&c.id))
                    && rect.expand(0.5).contains_rect(*drawn)
                {
                    grab = grab.union(*zone);
                }
            }
        }
        let expanded = grab.expand(pad);
        self.zones.insert(id, expanded);
        let top = Rect::from_min_max(expanded.min, pos2(expanded.max.x, grab.min.y));
        let bottom = Rect::from_min_max(pos2(expanded.min.x, grab.max.y), expanded.max);
        let left = Rect::from_min_max(
            pos2(expanded.min.x, grab.min.y),
            pos2(grab.min.x, grab.max.y),
        );
        let right = Rect::from_min_max(
            pos2(grab.max.x, grab.min.y),
            pos2(expanded.max.x, grab.max.y),
        );
        // Every widget is dragged by its strips and, unless it is a container, by its body: one
        // placed by x/y moves with the drag (with the rest of the selection when it is selected),
        // one in a flow stays and is dropped at the end. A widget placed by x/y with
        // `lock_position` is only selected by them.
        let locked = absolute && self.project.widgets[index].props.lock_position;
        let mut grabbed = Grab::default();
        // The body sense lies over everything the body drew but a container's children, and wins
        // the hit test over the widget, which a click does not reach (see the module docs). With
        // Ctrl held it is not registered, except for a drag of it that is going on.
        let body_id = body_sense_id(id);
        if let Some(body) = body
            && (self.body_senses || ui.ctx().is_being_dragged(body_id))
        {
            if !kind.is_container() {
                grabbed.add(&ui.interact(body, body_id, Sense::click_and_drag()));
            } else if let Some(surface) = self.box_surface {
                // A drag on a container's background draws a selection box, as one on an empty
                // panel does. The body takes the drag itself: left to the box sense of the panel,
                // it would go to a widget that senses drags under the container.
                let resp = ui.interact(body, body_id, Sense::click_and_drag());
                grabbed.clicked |= resp.clicked();
                self.box_drag(&resp, surface);
            } else {
                grabbed.add(&ui.interact(body, body_id, Sense::click()));
            }
        }
        let sense = Sense::click_and_drag();
        for (i, edge) in [top, right, bottom, left].into_iter().enumerate() {
            let resp = ui.interact(edge, Id::new(("rb_edge", id, i as u8)), sense);
            if resp.hovered() && !locked {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
            grabbed.add(&resp);
        }
        self.grabbed(ui.ctx(), index, absolute, expanded, grabbed);
        if !absolute {
            return;
        }

        // The resize handles of a selected widget whose size is not locked are registered after
        // every widget of the panel (`resize_handles`), so that no strip drawn later wins over them.
        let w = &self.project.widgets[index];
        if is_selected && !w.props.lock_size {
            self.pending_handles.push(PendingHandles {
                index,
                around: grab,
                outside: grab != rect,
                bounds: self.bounds,
                clip: ui.clip_rect(),
            });
        }
    }

    /// Applies what the pointer did to the senses the widget at `index` is grabbed by (`grab`: its
    /// strips and its body). A click selects it ([`Self::click_select`]). Unless it is placed by
    /// x/y with `lock_position`, a drag reports it in [`CanvasOutput::drag`] (`zone`: the area
    /// its strips cover), and one placed by x/y follows the pointer, with the rest of the
    /// selection when it is selected ([`GroupMove`]).
    fn grabbed(
        &mut self,
        ctx: &egui::Context,
        index: usize,
        absolute: bool,
        zone: Rect,
        grab: Grab,
    ) {
        let id = self.project.widgets[index].id;
        let locked = absolute && self.project.widgets[index].props.lock_position;
        let gesture_id = Id::new("rb_move_gesture");
        if !locked {
            if grab.dragged {
                self.drag = Some(WidgetDrag {
                    id,
                    pointer: ctx.pointer_interact_pos(),
                    released: false,
                    zone,
                });
            }
            if grab.started {
                ctx.data_mut(|d| d.remove::<GroupMove>(gesture_id));
            }
            if grab.stopped {
                self.drag = Some(WidgetDrag {
                    id,
                    pointer: ctx.pointer_interact_pos(),
                    released: true,
                    zone,
                });
            }
        }
        if grab.clicked {
            self.click_select(ctx, id);
        }
        if !absolute || locked {
            return;
        }

        // Alt skips the snapping for this drag.
        let alt = ctx.input(|i| i.modifiers.alt);
        let grid = (self.options.snap_to_grid && !alt).then_some(self.options.grid_size);
        // The pointer's distance from where it was pressed, which includes the first few points
        // egui swallows before it starts a drag.
        let press_offset =
            ctx.input(|i| Some(i.pointer.interact_pos()? - i.pointer.press_origin()?));
        if grab.dragged {
            let mut group = ctx
                .data_mut(|d| d.get_temp::<GroupMove>(gesture_id))
                .filter(|g| g.grabbed == id)
                .unwrap_or_else(|| self.group_move(index));
            match press_offset {
                Some(total) => group.gesture.total = total,
                None => group.gesture.add(grab.delta),
            }
            let offset = group.offset(grid);
            for &(member, start, _, _) in &group.members {
                let Some(w) = self.project.widget_mut(member) else {
                    continue;
                };
                let before = w.pos;
                w.pos = start + offset;
                // Children keep canvas coordinates: they move with their container.
                let moved = w.pos - before;
                ops::translate_descendants(self.project, member, moved);
            }
            if !group.alone() {
                self.drag = None;
            }
            ctx.data_mut(|d| d.insert_temp(gesture_id, group));
        }
        if grab.stopped {
            let group = ctx.data_mut(|d| {
                let group = d.get_temp::<GroupMove>(gesture_id);
                d.remove::<GroupMove>(gesture_id);
                group
            });
            if group.is_some_and(|g| g.grabbed == id && !g.alone()) {
                self.drag = None;
            }
        }
    }

    /// Selects the widget `id` after a click on its strips or its body: Shift toggles it in the
    /// selection; otherwise it becomes the selection.
    fn click_select(&mut self, ctx: &egui::Context, id: WidgetId) {
        if ctx.input(|i| i.modifiers.shift) {
            if let Some(at) = self.selected.iter().position(|&x| x == id) {
                self.selected.remove(at);
            } else {
                self.selected.push(id);
            }
        } else {
            self.selected.clear();
            self.selected.push(id);
        }
    }

    /// Registers and draws the resize handles collected by [`Self::chrome`] while the panel in `ui`
    /// was drawn, on top of every strip: the outer widgets first, so that the handles of a widget
    /// nested in a container win over the container's, and siblings in draw order.
    ///
    /// A drag of a handle resizes the widget from its rect when the drag began plus the pointer's
    /// offset from the press ([`resize_rect`]): snapped to the grid unless Alt is held or snapping
    /// is off, about the centre with Shift. A widget with `lock_position` keeps its top-left
    /// corner: it has only the right, bottom and bottom-right handles, and Shift does nothing.
    fn resize_handles(&mut self, ui: &mut Ui) {
        let mut pending = std::mem::take(&mut self.pending_handles);
        if pending.is_empty() {
            return;
        }
        let parent = self.project.parent_indices();
        let depth = |mut i: usize| {
            let mut d = 0;
            while let Some(p) = parent[i] {
                d += 1;
                i = p;
                if d > parent.len() {
                    break;
                }
            }
            d
        };
        pending.sort_by_key(|p| depth(p.index));
        let (alt, shift) = ui.ctx().input(|i| (i.modifiers.alt, i.modifiers.shift));
        let grid = (self.options.snap_to_grid && !alt).then_some(self.options.grid_size);
        let press_offset = ui
            .ctx()
            .input(|i| Some(i.pointer.interact_pos()? - i.pointer.press_origin()?));
        for PendingHandles {
            index,
            around,
            outside,
            bounds,
            clip,
        } in pending
        {
            let w = &self.project.widgets[index];
            let id = w.id;
            // A filled axis is sized by its parent: no handle changes it, and the ratio cannot be
            // kept against it.
            let (fill_x, fill_y) = (w.props.fill_width, w.props.fill_height);
            let keep_aspect = w.props.keep_aspect && !fill_x && !fill_y;
            let pinned = w.props.lock_position;
            let modifiers = ResizeModifiers {
                symmetric: shift && !pinned,
                grid,
                pinned,
            };
            let bounds = Rect::from_min_size(Pos2::ZERO, bounds);
            let resize_id = Id::new(("rb_resize_gesture", id));
            let painter = ui.painter().with_clip_rect(clip);
            for handle in ResizeHandle::ALL {
                if (pinned && !handle.keeps_origin()) || handle.changes_filled_axis(fill_x, fill_y)
                {
                    continue;
                }
                let center = if outside {
                    handle.center_outside(around)
                } else {
                    handle.center(around)
                };
                let hit = Rect::from_center_size(center, Vec2::splat(HANDLE_HIT)).intersect(clip);
                if !hit.is_positive() {
                    continue;
                }
                let resp = ui.interact(
                    hit,
                    Id::new(("rb_resize", id, handle)),
                    Sense::click_and_drag(),
                );
                if resp.hovered() || resp.dragged() {
                    ui.ctx().set_cursor_icon(handle.cursor());
                }
                if resp.drag_started() {
                    ui.ctx().data_mut(|d| d.remove::<ResizeGesture>(resize_id));
                }
                if resp.dragged() {
                    let w = &mut self.project.widgets[index];
                    let mut gesture = ui
                        .ctx()
                        .data_mut(|d| d.get_temp::<ResizeGesture>(resize_id))
                        .unwrap_or(ResizeGesture {
                            start: Rect::from_min_size(w.pos, w.size),
                            total: Vec2::ZERO,
                        });
                    match press_offset {
                        Some(total) => gesture.total = total,
                        None => gesture.total += resp.drag_delta(),
                    }
                    // A resize moves no child: they keep their canvas coordinates.
                    let new = resize_rect(
                        gesture.start,
                        handle,
                        gesture.total,
                        modifiers,
                        keep_aspect,
                        MIN_WIDGET_SIZE,
                        bounds,
                    );
                    w.pos = new.min;
                    w.size = new.size();
                    ui.ctx().data_mut(|d| d.insert_temp(resize_id, gesture));
                }
                if resp.drag_stopped() {
                    ui.ctx().data_mut(|d| d.remove::<ResizeGesture>(resize_id));
                }
                painter.rect(
                    Rect::from_center_size(center, Vec2::splat(HANDLE_SIZE)),
                    1.0,
                    RESIZE_HANDLE,
                    Stroke::new(1.0_f32, Color32::WHITE),
                    StrokeKind::Inside,
                );
            }
        }
    }

    /// The [`GroupMove`] of a drag of the strips of the widget at `index`, placed by x/y and not
    /// locked: the selected widgets placed by x/y without `lock_position` when it is selected, else
    /// itself; of a selected widget nested in another selected one, only the outer one (the inner
    /// one moves with it).
    fn group_move(&self, index: usize) -> GroupMove {
        let project = &*self.project;
        let grabbed = &project.widgets[index];
        let ids: Vec<WidgetId> = if self.selected.contains(&grabbed.id) {
            self.selected
                .iter()
                .copied()
                .filter(|&s| {
                    project.widget(s).is_some_and(|w| !w.props.lock_position)
                        && !project
                            .parent_of(s)
                            .is_some_and(Widget::places_children_in_flow)
                })
                .collect()
        } else {
            vec![grabbed.id]
        };
        let bounds_of =
            |area: DockArea| self.area_bounds[surface(area)].unwrap_or(Vec2::splat(f32::INFINITY));
        let members = ops::outermost(project, &ids)
            .into_iter()
            .filter_map(|m| project.widget(m))
            .map(|w| {
                (
                    w.id,
                    w.pos,
                    w.filled_size(MIN_WIDGET_SIZE),
                    bounds_of(w.area),
                )
            })
            .collect();
        GroupMove {
            grabbed: grabbed.id,
            gesture: DragGesture::new(grabbed.pos),
            grabbed_size: grabbed.filled_size(MIN_WIDGET_SIZE),
            grabbed_bounds: self.bounds,
            members,
        }
    }
}

/// Where a dragged widget (or a widget dragged from the palette) would be dropped.
#[derive(Clone, Debug, PartialEq)]
pub struct DropTarget {
    /// The container that would take the widget.
    pub container: WidgetId,
    /// Where the container was drawn, in screen coordinates: the highlight.
    pub rect: Rect,
    /// In a container that places its children in a flow: the position the widget takes among the
    /// children, counted without the dragged widget, in list order (what [`crate::ops::set_parent`]
    /// calls `index`). `None` in a container that places its children by x/y.
    pub slot: Option<usize>,
    /// In a flow: the insertion line, in screen coordinates, between the children the widget
    /// would go between. `None` when the widget stays where it is, or has no neighbour to show.
    pub line: Option<[Pos2; 2]>,
}

/// The direction a flow container places its children in, which decides the insertion slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FlowAxis {
    /// Left to right, then down (a row, a wrapped row, a Grid, a horizontal Group).
    Horizontal,
    /// Top to bottom.
    Vertical,
    /// Right to left.
    Reversed,
}

fn flow_axis(container: &Widget) -> FlowAxis {
    match container.kind {
        WidgetKind::Vertical => FlowAxis::Vertical,
        WidgetKind::RightToLeft => FlowAxis::Reversed,
        WidgetKind::Horizontal | WidgetKind::HorizontalWrapped | WidgetKind::Grid => {
            FlowAxis::Horizontal
        }
        WidgetKind::Group if container.props.horizontal => FlowAxis::Horizontal,
        // The body of a CollapsingHeader, ScrollBox or Window, and a vertical Group, is a column.
        _ => FlowAxis::Vertical,
    }
}

/// The selection a box `rect` (screen coordinates) makes: the widgets whose rect in `drawn`
/// ([`CanvasOutput::drawn`]) lies wholly inside it, or with `touching` every widget whose rect
/// meets it, in list order. With `base` (Shift held: the selection when the box began) they are
/// added to it, after its own widgets. A widget that was not drawn is never in the box.
pub fn box_selection(
    project: &Project,
    drawn: &HashMap<WidgetId, Rect>,
    rect: Rect,
    touching: bool,
    base: Option<&[WidgetId]>,
) -> Vec<WidgetId> {
    let mut selection = base.map(<[WidgetId]>::to_vec).unwrap_or_default();
    for w in &project.widgets {
        let Some(r) = drawn.get(&w.id).filter(|r| r.is_finite()) else {
            continue;
        };
        let hit = if touching {
            rect.intersects(*r)
        } else {
            rect.contains_rect(*r)
        };
        if hit && !selection.contains(&w.id) {
            selection.push(w.id);
        }
    }
    selection
}

/// Which container takes a widget dropped at `pointer`, and where in it.
///
/// `drawn` is where the widgets were drawn ([`CanvasOutput::drawn`]); `dragged` is the widget being
/// dragged, `None` for a widget that does not exist yet (dragged from the palette). The container
/// is the deepest one under the pointer: the one the canvas paints last of those whose rect holds
/// the pointer (a container is painted before its children, so a nested one wins over the one
/// around it, and of two overlapping ones the one on top wins). The dragged widget and everything
/// nested in it are not candidates. `None` means that no container is under the pointer: the drop
/// takes the widget out of its container.
///
/// In a container that places its children in a flow the target has the slot nearest the pointer:
/// the child nearest to the pointer, and whether the pointer is before or after the middle of it
/// along the direction of the flow. A dragged child of a flow that has not left its own strips
/// (its rect and the width of a strip around it) stays in its container at the slot it has.
pub fn resolve_drop(
    project: &Project,
    drawn: &HashMap<WidgetId, Rect>,
    dragged: Option<WidgetId>,
    pointer: Pos2,
) -> Option<DropTarget> {
    resolve_drop_in_zone(project, drawn, dragged, pointer, None)
}

/// [`resolve_drop`] for a widget grabbed by strips that cover `zone` ([`WidgetDrag::zone`]): a
/// child of a flow released in it stays where it is. With `None` the zone is the drawn rect of
/// the widget and the width of a strip around it, which is right for every widget but a
/// container in a flow, whose strips lie around the ones of its children.
pub fn resolve_drop_in_zone(
    project: &Project,
    drawn: &HashMap<WidgetId, Rect>,
    dragged: Option<WidgetId>,
    pointer: Pos2,
    zone: Option<Rect>,
) -> Option<DropTarget> {
    // A child in a flow does not follow the pointer, and the strips it is grabbed by lie outside
    // its rect, maybe outside its container (a Layout kind hugs its children): while the pointer
    // is on them the drop leaves it where it is.
    if let Some(id) = dragged
        && let Some(parent) = project.parent_of(id)
        && parent.places_children_in_flow()
        && let Some(own) = drawn.get(&id)
        && zone
            .unwrap_or_else(|| own.expand(STRIP_WIDTH))
            .contains(pointer)
    {
        let at = project
            .children(parent.id)
            .iter()
            .position(|w| w.id == id)
            .unwrap_or(0);
        return Some(DropTarget {
            container: parent.id,
            rect: drawn.get(&parent.id).copied().unwrap_or(*own),
            slot: Some(at),
            line: None,
        });
    }
    let mut excluded: HashSet<WidgetId> = HashSet::new();
    if let Some(id) = dragged {
        excluded.insert(id);
        excluded.extend(project.descendants(id));
    }
    let container = project
        .draw_order()
        .into_iter()
        .map(|i| &project.widgets[i])
        .filter(|w| w.kind.is_container() && !excluded.contains(&w.id))
        .rfind(|w| drawn.get(&w.id).is_some_and(|rect| rect.contains(pointer)))?;
    let rect = drawn[&container.id];
    if !container.places_children_in_flow() {
        return Some(DropTarget {
            container: container.id,
            rect,
            slot: None,
            line: None,
        });
    }
    let (slot, line) = flow_slot(project, drawn, container, dragged, pointer);
    Some(DropTarget {
        container: container.id,
        rect,
        slot: Some(slot),
        line,
    })
}

/// The slot a widget dropped at `pointer` takes among the children of the flow container
/// `container`, and the line that shows it; see [`resolve_drop`].
fn flow_slot(
    project: &Project,
    drawn: &HashMap<WidgetId, Rect>,
    container: &Widget,
    dragged: Option<WidgetId>,
    pointer: Pos2,
) -> (usize, Option<[Pos2; 2]>) {
    let rect = drawn[&container.id];
    let siblings = project.children(container.id);
    let others: Vec<&Widget> = siblings
        .into_iter()
        .filter(|w| Some(w.id) != dragged)
        .collect();
    // A Window floats: it takes no place in the flow, so it cannot be gone by, but it counts in
    // the order of the list.
    let placed: Vec<(usize, Rect)> = others
        .iter()
        .enumerate()
        .filter(|(_, w)| w.kind != WidgetKind::Window)
        .filter_map(|(i, w)| drawn.get(&w.id).map(|rect| (i, *rect)))
        .filter(|(_, rect)| rect.is_finite())
        .collect();
    let axis = flow_axis(container);
    // In a row (or a grid of rows) the pointer goes by the children of its own row, when it has
    // any; otherwise by the nearest child.
    let in_row: Vec<(usize, Rect)> = placed
        .iter()
        .copied()
        .filter(|(_, rect)| {
            axis != FlowAxis::Vertical && (rect.min.y..=rect.max.y).contains(&pointer.y)
        })
        .collect();
    let nearest = if in_row.is_empty() { &placed } else { &in_row }
        .iter()
        .copied()
        .min_by(|(_, a), (_, b)| {
            a.distance_to_pos(pointer)
                .total_cmp(&b.distance_to_pos(pointer))
        });
    let Some((at, near)) = nearest else {
        // Nothing to go by: the start of an empty container, the end otherwise.
        if !others.is_empty() {
            return (others.len(), None);
        }
        let line = match axis {
            FlowAxis::Vertical => {
                let y = rect.min.y + 2.0;
                [pos2(rect.min.x, y), pos2(rect.max.x, y)]
            }
            FlowAxis::Horizontal | FlowAxis::Reversed => {
                let x = if axis == FlowAxis::Reversed {
                    rect.max.x - 2.0
                } else {
                    rect.min.x + 2.0
                };
                [pos2(x, rect.min.y), pos2(x, rect.max.y)]
            }
        };
        return (0, Some(line));
    };
    let center = near.center();
    let after = match axis {
        FlowAxis::Vertical => pointer.y > center.y,
        // A row is left to right, and the rows are one under the other: above a child is before
        // it, below it is after it.
        FlowAxis::Horizontal => {
            if pointer.y < near.min.y {
                false
            } else if pointer.y > near.max.y {
                true
            } else {
                pointer.x > center.x
            }
        }
        FlowAxis::Reversed => pointer.x < center.x,
    };
    let gap = 2.0;
    let line = if axis == FlowAxis::Vertical {
        let y = if after {
            near.max.y + gap
        } else {
            near.min.y - gap
        };
        [pos2(near.min.x, y), pos2(near.max.x, y)]
    } else {
        // The next place of a reversed row is on the left.
        let right = (axis == FlowAxis::Horizontal) == after;
        let x = if right {
            near.max.x + gap
        } else {
            near.min.x - gap
        };
        [pos2(x, near.min.y), pos2(x, near.max.y)]
    };
    (at + usize::from(after), Some(line))
}

/// Paints the feedback of a drag: the container that would take the widget and, in a flow, the
/// insertion line. Drawn over everything.
pub fn paint_drop_target(ctx: &egui::Context, target: &DropTarget) {
    let layer = egui::LayerId::new(egui::Order::Tooltip, Id::new("rb_drop_target"));
    let painter = ctx.layer_painter(layer);
    painter.rect_stroke(
        target.rect.expand(1.0),
        CornerRadius::same(6),
        Stroke::new(2.0_f32, Color32::from_rgb(120, 220, 120)),
        StrokeKind::Outside,
    );
    if let Some(line) = target.line {
        painter.line_segment(line, Stroke::new(3.0_f32, Color32::from_rgb(255, 200, 60)));
    }
}

/// Reserves a place behind everything the widget draws for the outline of a Layout kind, which
/// has nothing visible of its own (see [`layout_outline`]).
fn backdrop(ui: &Ui, w: &Widget) -> Option<egui::layers::ShapeIdx> {
    w.kind.is_layout().then(|| ui.painter().add(Shape::Noop))
}

/// The dashed outline of a Layout kind with its name, drawn in `rect`.
fn layout_outline(ui: &Ui, rect: Rect, kind: WidgetKind) -> Shape {
    let color = Color32::from_gray(150);
    let mut shapes = Shape::dashed_line(
        &[
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
            rect.left_top(),
        ],
        Stroke::new(1.0_f32, color),
        6.0,
        4.0,
    );
    let name = ui.painter().layout_no_wrap(
        kind.display_name().to_owned(),
        egui::FontId::proportional(11.0),
        color,
    );
    shapes.push(Shape::galley(rect.left_top() + vec2(4.0, 2.0), name, color));
    Shape::Vec(shapes)
}

/// The group title: the text in bold, then a separator; nothing without text.
fn group_title(ui: &mut Ui, w: &Widget) {
    if !w.props.text.is_empty() {
        ui.strong(w.props.rich_text(&w.props.text));
        ui.separator();
    }
}

/// A disabled widget shows its disabled tooltip. egui shows `on_hover_text` only on an enabled
/// response, and this hover-only area is registered outside the disabled scope.
fn disabled_tooltip(ui: &Ui, w: &Widget, rect: Rect) {
    if !w.props.enabled && !w.props.disabled_tooltip.is_empty() {
        ui.interact(rect, Id::new(("rb_disabled_tooltip", w.id)), Sense::hover())
            .on_hover_text(&w.props.disabled_tooltip);
    }
}

/// One node of the items of a Tree: a label and the nodes indented under it.
#[derive(Clone)]
struct TreeNode {
    label: String,
    children: Vec<TreeNode>,
}

/// Parses the items of a Tree (two leading spaces per level) into nodes.
fn parse_tree(lines: &[String]) -> Vec<TreeNode> {
    // (indent, label)
    let mut items: Vec<(usize, String)> = lines
        .iter()
        .map(|s| {
            let indent = s.chars().take_while(|c| *c == ' ').count() / 2;
            (indent, s.trim().to_string())
        })
        .collect();
    items.retain(|(_, s)| !s.is_empty());

    fn build<I: Iterator<Item = (usize, String)>>(
        iter: &mut std::iter::Peekable<I>,
        level: usize,
    ) -> Vec<TreeNode> {
        let mut out = Vec::new();
        while let Some((ind, _)) = iter.peek().cloned() {
            if ind != level {
                // Shallower: the caller's; deeper: a child of the previous node, taken below.
                break;
            }
            let (_, label) = iter.next().unwrap();
            let children = build(iter, level + 1);
            out.push(TreeNode { label, children });
        }
        out
    }

    let mut it = items.into_iter().peekable();
    build(&mut it, 0)
}

fn show_tree(ui: &mut Ui, nodes: &[TreeNode], path: &mut Vec<usize>) {
    for (idx, n) in nodes.iter().enumerate() {
        if n.children.is_empty() {
            ui.label(&n.label);
        } else {
            path.push(idx);
            egui::CollapsingHeader::new(&n.label)
                .id_salt(("tree_node", path.clone()))
                .show(ui, |ui| show_tree(ui, &n.children, path));
            path.pop();
        }
    }
}

/// Adds `widget` sized to the widget's size when `sized`, plain otherwise.
fn add_sized_if(ui: &mut Ui, sized: bool, w: &Widget, widget: impl egui::Widget) -> egui::Response {
    if sized {
        ui.add_sized(w.size, widget)
    } else {
        ui.add(widget)
    }
}

/// Draws a widget that is not a container and returns the rect it takes.
///
/// Placed by rect (`flow` false) the widget is sized to its rect where egui has a size setting for
/// it. A cell of a flow is sized the way the generated code does it: only when the size is not the
/// default of the kind (see the module docs of [`crate::codegen`]). The size of `w` is the drawn
/// one, Fill included; `stored_size` is the size in the project, which decides what the generated
/// code decides with it (the direction of a Separator: Fill does not turn it).
fn leaf(ui: &mut Ui, w: &mut Widget, flow: bool, stored_size: Vec2) -> Rect {
    // Sized by the widget's rect when placed by rect, in a flow only when the size is not the
    // default.
    let sized = !flow || !has_default_size(w);
    match w.kind {
        WidgetKind::MenuButton => {
            let items = if w.props.items.is_empty() {
                vec!["Item".into()]
            } else {
                w.props.items.clone()
            };
            let mut sel = w.props.selected.min(items.len() - 1);
            let shown = ui.push_id(("menu_button", w.id), |ui| {
                ui.menu_button(&w.props.text, |ui| {
                    for (i, it) in items.iter().enumerate() {
                        if ui.button(it).clicked() {
                            sel = i;
                            ui.close_kind(egui::UiKind::Menu);
                        }
                    }
                });
            });
            w.props.selected = sel;
            shown.response.rect
        }
        WidgetKind::Label => {
            if flow {
                ui.label(w.props.rich_text(&w.props.text)).rect
            } else {
                ui.vertical_centered(|ui| {
                    ui.label(w.props.rich_text(&w.props.text));
                })
                .response
                .rect
            }
        }
        WidgetKind::Button => {
            let mut button = egui::Button::new(w.props.rich_text(&w.props.text));
            if flow && !has_default_size(w) {
                button = button.min_size(w.size);
            }
            add_sized_if(ui, !flow, w, button).rect
        }
        WidgetKind::ImageTextButton => {
            // We keep it simple: icon + text as the button label.
            // Users can change `icon` to any emoji / short string.
            let label = format!("{}  {}", w.props.icon, w.props.text);
            let mut button = egui::Button::new(w.props.rich_text(label));
            if flow && !has_default_size(w) {
                button = button.min_size(w.size);
            }
            add_sized_if(ui, !flow, w, button).rect
        }
        WidgetKind::Checkbox => {
            let mut checked = w.props.checked;
            let rect = add_sized_if(
                ui,
                !flow,
                w,
                egui::Checkbox::new(&mut checked, w.props.rich_text(&w.props.text)),
            )
            .rect;
            w.props.checked = checked;
            rect
        }
        WidgetKind::TextEdit | WidgetKind::Password => {
            let password = w.kind == WidgetKind::Password;
            let mut buf = w.props.text.clone();
            let mut edit = egui::TextEdit::singleline(&mut buf)
                .id_salt((
                    if password {
                        "password_edit"
                    } else {
                        "text_edit"
                    },
                    w.id,
                ))
                .password(password)
                .hint_text(&w.props.hint);
            if flow && !has_default_width(w) {
                edit = edit.desired_width(w.size.x);
            }
            let rect = add_sized_if(ui, !flow, w, edit).rect;
            w.props.text = buf;
            rect
        }
        WidgetKind::Slider => {
            let mut v = w.props.value;
            let slider = w.props.format_slider(
                egui::Slider::new(&mut v, w.props.min..=w.props.max).text(&w.props.text),
            );
            let rect = add_sized_if(ui, sized, w, slider).rect;
            w.props.value = v;
            rect
        }
        WidgetKind::ProgressBar => {
            let mut bar = egui::ProgressBar::new(w.props.value.clamp(0.0, 1.0)).show_percentage();
            if flow && !has_default_width(w) {
                bar = bar.desired_width(w.size.x);
            }
            if flow && !has_default_height(w) {
                bar = bar.desired_height(w.size.y);
            }
            add_sized_if(ui, !flow, w, bar).rect
        }
        WidgetKind::RadioGroup => {
            let mut sel = w.props.selected.min(w.props.items.len().saturating_sub(1));
            let shown = ui.vertical(|ui| {
                for (i, it) in w.props.items.iter().enumerate() {
                    if ui.add(egui::RadioButton::new(sel == i, it)).clicked() {
                        sel = i;
                    }
                }
            });
            w.props.selected = sel;
            shown.response.rect
        }
        WidgetKind::Link => ui.link(w.props.rich_text(&w.props.text)).rect,
        WidgetKind::Hyperlink => ui.hyperlink_to(&w.props.text, &w.props.url).rect,
        WidgetKind::SelectableLabel => {
            let mut on = w.props.checked;
            let response = ui.add(egui::Button::selectable(
                on,
                w.props.rich_text(&w.props.text),
            ));
            if response.clicked() {
                on = !on;
            }
            w.props.checked = on;
            response.rect
        }
        WidgetKind::ComboBox => {
            let items = if w.props.items.is_empty() {
                vec!["Item".into()]
            } else {
                w.props.items.clone()
            };
            let mut sel = w.props.selected.min(items.len() - 1);
            let mut combo = egui::ComboBox::from_id_salt(w.id).selected_text(items[sel].clone());
            if !(flow && has_default_width(w)) {
                combo = combo.width(w.size.x);
            }
            let shown = combo.show_ui(ui, |ui| {
                for (i, it) in items.iter().enumerate() {
                    ui.selectable_value(&mut sel, i, it.clone());
                }
            });
            w.props.selected = sel;
            shown.response.rect
        }
        WidgetKind::Separator => {
            // Taller than wide: a vertical line, as in the generated code, which decides on the
            // stored size (Fill does not turn it). In a flow egui draws it across the layout.
            if stored_size.y > stored_size.x && !flow {
                ui.add(egui::Separator::default().vertical()).rect
            } else {
                ui.separator().rect
            }
        }
        WidgetKind::DatePicker => {
            let mut date = NaiveDate::from_ymd_opt(
                w.props.year,
                w.props.month.clamp(1, 12),
                w.props.day.clamp(1, 28), // simple clamp
            )
            .unwrap_or_else(|| NaiveDate::from_ymd_opt(2025, 1, 1).unwrap());
            let shown = ui.horizontal(|ui| {
                ui.label(&w.props.text);
                let date_picker_id = format!("date_picker_{}", w.id);
                ui.add(DatePickerButton::new(&mut date).id_salt(&date_picker_id));
            });
            w.props.year = date.year();
            w.props.month = date.month();
            w.props.day = date.day();
            shown.response.rect
        }
        WidgetKind::AngleSelector => {
            // Angle editor as slider in degrees
            let mut v = w.props.value.clamp(w.props.min, w.props.max);
            let slider = egui::Slider::new(&mut v, w.props.min..=w.props.max)
                .suffix("°")
                .text(&w.props.text);
            let rect = add_sized_if(ui, sized, w, slider).rect;
            w.props.value = v;
            rect
        }
        WidgetKind::Tree => {
            let lines = if w.props.items.is_empty() {
                vec!["Root".into(), "  Child".into()]
            } else {
                w.props.items.clone()
            };
            let nodes = parse_tree(&lines);
            // Constrain content to the widget rect: in a flow, a width or height that is not the
            // default is a maximum.
            let shown = Frame::NONE.show(ui, |ui| {
                let mut area = egui::ScrollArea::vertical()
                    .id_salt(("tree_scroll", w.id))
                    .auto_shrink([false, false]);
                if flow && !has_default_width(w) {
                    area = area.max_width(w.size.x);
                }
                if flow && !has_default_size(w) {
                    area = area.max_height(w.size.y);
                }
                area.show(ui, |ui| {
                    let mut path = Vec::new();
                    show_tree(ui, &nodes, &mut path);
                });
            });
            shown.response.rect
        }
        WidgetKind::TextArea => {
            let mut buf = w.props.text.clone();
            let mut edit = egui::TextEdit::multiline(&mut buf)
                .id_salt(("text_area", w.id))
                .desired_rows(5)
                .hint_text(&w.props.hint);
            if !flow || !has_default_width(w) {
                edit = edit.desired_width(w.size.x);
            }
            let rect = add_sized_if(ui, !flow, w, edit).rect;
            w.props.text = buf;
            rect
        }
        WidgetKind::DragValue => {
            let mut v = w.props.value;
            let drag = w
                .props
                .format_drag_value(egui::DragValue::new(&mut v).range(w.props.min..=w.props.max));
            let rect = if flow && w.props.text.is_empty() {
                ui.add(drag).rect
            } else {
                ui.horizontal(|ui| {
                    ui.label(&w.props.text);
                    ui.add(drag);
                })
                .response
                .rect
            };
            w.props.value = v;
            rect
        }
        WidgetKind::Spinner => {
            if w.props.text.is_empty() {
                ui.add(egui::Spinner::new()).rect
            } else {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new());
                    ui.label(&w.props.text);
                })
                .response
                .rect
            }
        }
        WidgetKind::ColorPicker => {
            let mut color = Color32::from_rgba_unmultiplied(
                w.props.color[0],
                w.props.color[1],
                w.props.color[2],
                w.props.color[3],
            );
            let shown = ui.horizontal(|ui| {
                ui.label(&w.props.text);
                egui::color_picker::color_edit_button_srgba(
                    ui,
                    &mut color,
                    egui::color_picker::Alpha::OnlyBlend,
                );
            });
            w.props.color = [color.r(), color.g(), color.b(), color.a()];
            shown.response.rect
        }
        WidgetKind::Code => {
            let mut buf = w.props.text.clone();
            let mut area = egui::ScrollArea::vertical()
                .id_salt(("code_scroll", w.id))
                .auto_shrink([false, false]);
            if flow && !has_default_size(w) {
                area = area.max_height(w.size.y);
            }
            let output = area.show(ui, |ui| {
                let mut edit = egui::TextEdit::multiline(&mut buf)
                    .id_salt(("code_editor", w.id))
                    .code_editor()
                    .desired_rows(8);
                if !flow || !has_default_width(w) {
                    edit = edit.desired_width(w.size.x);
                }
                ui.add(edit);
            });
            w.props.text = buf;
            output.inner_rect
        }
        WidgetKind::Heading => ui.heading(w.props.rich_text(&w.props.text)).rect,
        WidgetKind::Small => ui.small(w.props.rich_text(&w.props.text)).rect,
        WidgetKind::Monospace => ui.monospace(w.props.rich_text(&w.props.text)).rect,
        WidgetKind::Image => {
            // Show placeholder with image info
            let color = Color32::from_rgba_unmultiplied(80, 80, 80, 200);
            let shown = Frame::NONE
                .fill(color)
                .stroke(Stroke::new(1.0_f32, Color32::GRAY))
                .show(ui, |ui| {
                    ui.set_min_size(w.size);
                    ui.centered_and_justified(|ui| {
                        ui.label(format!(
                            "🖼 {}\n{}x{}",
                            w.props.text, w.size.x as i32, w.size.y as i32
                        ));
                    });
                });
            shown.response.rect
        }
        WidgetKind::Placeholder => {
            let color = Color32::from_rgba_unmultiplied(
                w.props.color[0],
                w.props.color[1],
                w.props.color[2],
                w.props.color[3],
            );
            let shown = Frame::NONE
                .fill(color)
                .stroke(Stroke::new(1.0_f32, Color32::GRAY))
                .corner_radius(4.0)
                .show(ui, |ui| {
                    ui.set_min_size(w.size);
                    ui.centered_and_justified(|ui| {
                        ui.label(&w.props.text);
                    });
                });
            shown.response.rect
        }
        WidgetKind::TabBar => {
            let shown = ui.horizontal(|ui| {
                for (i, item) in w.props.items.iter().enumerate() {
                    let selected = i == w.props.selected;
                    if ui.selectable_label(selected, item).clicked() {
                        w.props.selected = i;
                    }
                }
            });
            shown.response.rect
        }
        WidgetKind::Columns => {
            let cols = w.props.columns.max(1);
            let shown = Frame::NONE
                .stroke(Stroke::new(1.0_f32, Color32::GRAY))
                .corner_radius(4.0)
                .show(ui, |ui| {
                    ui.columns(cols, |columns| {
                        for (i, col) in columns.iter_mut().enumerate() {
                            col.label(format!("Col {}", i + 1));
                            col.label(&w.props.text);
                        }
                    });
                });
            shown.response.rect
        }
        // The containers are drawn by `Canvas::draw_body`.
        WidgetKind::Group
        | WidgetKind::CollapsingHeader
        | WidgetKind::ScrollBox
        | WidgetKind::Window
        | WidgetKind::Horizontal
        | WidgetKind::Vertical
        | WidgetKind::HorizontalWrapped
        | WidgetKind::RightToLeft
        | WidgetKind::Grid => Rect::from_min_size(ui.next_widget_position(), Vec2::ZERO),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton};

    /// A widget of `kind` with `text`, placed by its x/y in the Free area. The children of
    /// containers are placed by x/y too, as in the layout probe of `tests/codegen_layout.rs`; a
    /// test that wants a flow sets it.
    fn widget(
        id: u64,
        kind: WidgetKind,
        text: &str,
        pos: (f32, f32),
        size: (f32, f32),
        parent: Option<u64>,
    ) -> Widget {
        let mut props = kind.default_props();
        props.text = text.to_owned();
        props.flow = false;
        Widget {
            id: WidgetId::new(id),
            kind,
            pos: pos2(pos.0, pos.1),
            size: vec2(size.0, size.1),
            z: id as i32,
            area: DockArea::Free,
            props,
            parent: parent.map(WidgetId::new),
            name: None,
        }
    }

    /// A project under construction: widgets with consecutive ids.
    struct Builder {
        widgets: Vec<Widget>,
        area: DockArea,
    }

    impl Builder {
        fn new(area: DockArea) -> Self {
            Self {
                widgets: Vec::new(),
                area,
            }
        }

        fn add(
            &mut self,
            kind: WidgetKind,
            text: &str,
            pos: (f32, f32),
            size: (f32, f32),
            parent: Option<u64>,
        ) -> u64 {
            let id = self.widgets.len() as u64 + 1;
            let mut w = widget(id, kind, text, pos, size, parent);
            w.area = self.area;
            self.widgets.push(w);
            id
        }

        fn get(&mut self, id: u64) -> &mut Widget {
            &mut self.widgets[id as usize - 1]
        }

        fn project(self) -> Project {
            Project {
                widgets: self.widgets,
                canvas_size: vec2(900.0, 1100.0),
                ..Project::default()
            }
        }
    }

    /// The text painted by a frame, with where it starts.
    fn painted_text(output: &egui::FullOutput) -> Vec<(String, Pos2)> {
        fn walk(shape: &Shape, out: &mut Vec<(String, Pos2)>) {
            match shape {
                Shape::Text(text) => out.push((text.galley.text().to_owned(), text.pos)),
                Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        for clipped in &output.shapes {
            walk(&clipped.shape, &mut out);
        }
        out
    }

    /// A headless run of the canvas: frames at 0.1 s steps, the events going into the frame after
    /// the one they are queued for.
    struct Run {
        ctx: egui::Context,
        time: f64,
        options: CanvasOptions,
        modifiers: egui::Modifiers,
    }

    /// What the last frame of a [`Run`] did.
    struct Frame {
        output: CanvasOutput,
        texts: Vec<(String, Pos2)>,
        shapes: Vec<egui::epaint::ClippedShape>,
    }

    impl Frame {
        /// Where the text `text` was painted; panics when it was not.
        fn at(&self, text: &str) -> Pos2 {
            self.texts
                .iter()
                .find(|(t, _)| t == text)
                .map(|(_, at)| *at)
                .unwrap_or_else(|| panic!("no text {text:?} was painted: {:?}", self.texts))
        }

        fn rect(&self, id: u64) -> Rect {
            self.output.drawn[&WidgetId::new(id)]
        }

        fn origin(&self) -> Pos2 {
            self.output.areas.center.expect("the central panel").origin
        }

        /// The Canvas on the screen.
        fn canvas(&self) -> Rect {
            self.output.areas.center.expect("the central panel").rect
        }

        /// The rects painted with a stroke of `color`, or filled with `color` when `filled`.
        fn rects_of(&self, color: Color32, filled: bool) -> Vec<Rect> {
            fn walk(shape: &Shape, color: Color32, filled: bool, out: &mut Vec<Rect>) {
                match shape {
                    Shape::Rect(r) if filled && r.fill == color => out.push(r.rect),
                    Shape::Rect(r) if !filled && r.stroke.color == color => out.push(r.rect),
                    Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, color, filled, out)),
                    _ => {}
                }
            }
            let mut out = Vec::new();
            for clipped in &self.shapes {
                walk(&clipped.shape, color, filled, &mut out);
            }
            out
        }
    }

    impl Run {
        fn new() -> Self {
            Self {
                ctx: egui::Context::default(),
                time: 0.0,
                options: CanvasOptions::default(),
                modifiers: Default::default(),
            }
        }

        /// Presses at `from` and moves to `to` in steps of `step` per frame, then releases.
        fn slow_drag(
            &mut self,
            project: &mut Project,
            selected: &mut Vec<WidgetId>,
            from: Pos2,
            to: Pos2,
            step: Vec2,
        ) {
            let button = |pressed, at| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            self.frame(project, selected, vec![Event::PointerMoved(from)]);
            self.frame(project, selected, vec![button(true, from)]);
            let mut at = from;
            while (to - at).length() > step.length() {
                at += step;
                self.frame(project, selected, vec![Event::PointerMoved(at)]);
            }
            self.frame(project, selected, vec![Event::PointerMoved(to)]);
            self.frame(project, selected, vec![button(false, to)]);
            self.frame(project, selected, Vec::new());
        }

        fn frame(
            &mut self,
            project: &mut Project,
            selected: &mut Vec<WidgetId>,
            events: Vec<Event>,
        ) -> Frame {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 1500.0))),
                time: Some(self.time),
                predicted_dt: 0.1,
                modifiers: self.modifiers,
                events,
                ..Default::default()
            };
            self.time += 0.1;
            let mut shown = None;
            let output = self.ctx.run(input, |ctx| {
                shown = Some(show(ctx, project, selected, &self.options));
            });
            Frame {
                output: shown.expect("the canvas was shown"),
                texts: painted_text(&output),
                shapes: output.shapes,
            }
        }

        /// A few frames without input, so that egui has settled (the first frame of a layout is a
        /// sizing pass).
        fn settle(&mut self, project: &mut Project, selected: &mut Vec<WidgetId>) -> Frame {
            let mut last = None;
            for _ in 0..4 {
                last = Some(self.frame(project, selected, Vec::new()));
            }
            last.unwrap()
        }

        /// Presses at `from`, drags to `to` and releases.
        fn drag(
            &mut self,
            project: &mut Project,
            selected: &mut Vec<WidgetId>,
            from: Pos2,
            to: Pos2,
        ) {
            let button = |pressed, at| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            self.frame(project, selected, vec![Event::PointerMoved(from)]);
            self.frame(project, selected, vec![button(true, from)]);
            self.frame(project, selected, vec![Event::PointerMoved(to)]);
            self.frame(project, selected, vec![button(false, to)]);
            self.frame(project, selected, Vec::new());
        }
    }

    /// Every container kind with absolute children, and containers in containers. The same
    /// layout as the `nested` probe of `tests/codegen_layout.rs`, which checks that the generated
    /// code puts the text of each child at the origin of its dock area plus its canvas position;
    /// Headings stand for the Labels, as the canvas draws a Label centred in its rect.
    fn nested_project(area: DockArea) -> Project {
        use WidgetKind::*;
        let mut b = Builder::new(area);
        let group = b.add(Group, "Grp", (50.0, 60.0), (300.0, 200.0), None);
        b.add(Heading, "AAA", (60.0, 100.0), (100.0, 24.0), Some(group));
        let header = b.add(
            CollapsingHeader,
            "Hdr",
            (60.0, 140.0),
            (250.0, 100.0),
            Some(group),
        );
        b.add(Heading, "BBB", (90.0, 180.0), (100.0, 24.0), Some(header));
        let window = b.add(Window, "Win", (400.0, 50.0), (280.0, 200.0), None);
        b.add(Heading, "CCC", (420.0, 110.0), (100.0, 24.0), Some(window));
        let inner = b.add(Group, "Inn", (420.0, 150.0), (200.0, 80.0), Some(window));
        b.add(Heading, "EEE", (440.0, 190.0), (100.0, 24.0), Some(inner));
        let scroll = b.add(ScrollBox, "Scr", (50.0, 300.0), (250.0, 100.0), None);
        b.add(Heading, "DDD", (60.0, 310.0), (100.0, 24.0), Some(scroll));
        b.project()
    }

    #[test]
    fn absolute_children_lie_where_the_generated_code_puts_them() {
        let mut project = nested_project(DockArea::Free);
        assert_eq!(project.parent_problems(), vec![]);
        let mut selected = Vec::new();
        let frame = Run::new().settle(&mut project, &mut selected);
        // The central panel of the generated code starts at `ui.min_rect().min`.
        let ctx = egui::Context::default();
        let mut generated_origin = Pos2::ZERO;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 1500.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| generated_origin = ui.min_rect().min);
            },
        );
        assert_eq!(frame.origin(), generated_origin);
        for w in project
            .widgets
            .iter()
            .filter(|w| w.kind == WidgetKind::Heading)
        {
            let at = frame.at(&w.props.text);
            let expected = generated_origin + w.pos.to_vec2();
            assert!(
                (at - expected).abs().max_elem() <= 0.1,
                "{}: painted at {at:?}, the canvas has it at {expected:?}",
                w.props.text
            );
            // The drawn rect is the rect of the widget in the canvas.
            assert_eq!(
                frame.rect(w.id.get()),
                Rect::from_min_size(expected, w.size),
                "{}",
                w.props.text
            );
        }
        // The containers are drawn in their own rects.
        assert_eq!(
            frame.rect(1),
            Rect::from_min_size(generated_origin + vec2(50.0, 60.0), vec2(300.0, 200.0))
        );
    }

    #[test]
    fn children_of_containers_in_a_dock_panel_lie_from_the_content_origin_of_the_panel() {
        // The widgets of a dock panel are placed from `ui.min_rect().min` at the top of the
        // panel, as the generated code does, not from the outer corner of the panel (the inner
        // margin of the panel lies between).
        let mut project = nested_project(DockArea::Left);
        project.panel_left_enabled = true;
        let mut selected = Vec::new();
        let frame = Run::new().settle(&mut project, &mut selected);
        let left = frame.output.areas.left.expect("the left panel");
        let ctx = egui::Context::default();
        let mut generated_origin = Pos2::ZERO;
        let mut outer = Rect::NOTHING;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 1500.0))),
                ..Default::default()
            },
            |ctx| {
                egui::SidePanel::left("rb_left")
                    .resizable(true)
                    .show(ctx, |ui| {
                        generated_origin = ui.min_rect().min;
                        outer = ui.clip_rect();
                    });
            },
        );
        assert_eq!(left.origin, generated_origin);
        assert!(
            left.origin.x > left.rect.min.x && left.origin.y > left.rect.min.y,
            "the content origin lies inside the margin of the panel: {left:?}"
        );
        for w in project
            .widgets
            .iter()
            .filter(|w| w.kind == WidgetKind::Heading)
        {
            let expected = left.origin + w.pos.to_vec2();
            let at = frame.at(&w.props.text);
            assert!(
                (at - expected).abs().max_elem() <= 0.1,
                "{}: painted at {at:?}, expected {expected:?}",
                w.props.text
            );
        }
        // A drop on the panel lands in it, and the center canvas is the rest.
        assert_eq!(
            frame.output.areas.area_at(left.rect.center()),
            DockArea::Left
        );
        let center = frame.output.areas.center.unwrap();
        assert_eq!(
            frame.output.areas.area_at(center.rect.center()),
            DockArea::Center
        );
        assert_eq!(frame.output.areas.area_at(pos2(-5.0, -5.0)), DockArea::Free);
        assert_eq!(frame.output.areas.geometry(DockArea::Free), Some(center));
    }

    /// Every Layout kind and the visible containers with `flow` on, each placed by rect on the
    /// canvas and holding labels with texts of their own: the project of the `flow` probe of
    /// `tests/codegen_layout.rs`.
    fn flow_project() -> Project {
        use WidgetKind::*;
        let mut b = Builder::new(DockArea::Free);
        let nowhere = (999.0, 999.0);
        let small = (100.0, 24.0);
        let labels = |b: &mut Builder, parent: u64, texts: &[&str]| {
            for text in texts {
                b.add(Label, text, nowhere, small, Some(parent));
            }
        };
        let row = b.add(Horizontal, "row", (50.0, 100.0), (400.0, 40.0), None);
        labels(&mut b, row, &["H1", "H2", "H3"]);
        let column = b.add(Vertical, "column", (50.0, 200.0), (200.0, 100.0), None);
        labels(&mut b, column, &["V1", "V2", "V3"]);
        let reversed = b.add(RightToLeft, "reversed", (50.0, 320.0), (400.0, 40.0), None);
        labels(&mut b, reversed, &["R1", "R2"]);
        let grid = b.add(Grid, "grid", (50.0, 400.0), (300.0, 150.0), None);
        b.get(grid).props.columns = 2;
        labels(&mut b, grid, &["G1", "G2", "G3", "G4", "G5"]);
        let wrapped = b.add(
            HorizontalWrapped,
            "wrapped",
            (50.0, 600.0),
            (130.0, 150.0),
            None,
        );
        for text in ["WWWWWWWWWW", "XXXXXXXXXX", "YYYYYYYYYY"] {
            b.add(Button, text, nowhere, small, Some(wrapped));
        }
        let header = b.add(
            CollapsingHeader,
            "Hdr",
            (500.0, 100.0),
            (250.0, 100.0),
            None,
        );
        b.get(header).props.flow = true;
        labels(&mut b, header, &["C1", "C2"]);
        let group = b.add(Group, "Grp", (500.0, 300.0), (200.0, 100.0), None);
        b.get(group).props.flow = true;
        labels(&mut b, group, &["P1", "P2"]);
        let scroll = b.add(ScrollBox, "Scr", (500.0, 450.0), (200.0, 100.0), None);
        b.get(scroll).props.flow = true;
        labels(&mut b, scroll, &["S1", "S2"]);
        // Layouts in layouts: a row of two columns.
        let outer = b.add(Horizontal, "outer", (500.0, 600.0), (300.0, 100.0), None);
        let left = b.add(Vertical, "left", nowhere, small, Some(outer));
        labels(&mut b, left, &["L1", "L2"]);
        let right = b.add(Vertical, "right", nowhere, small, Some(outer));
        labels(&mut b, right, &["M1", "M2"]);
        // A radio group is one cell of a grid, however many radio buttons it has; a Window is none.
        let cells = b.add(Grid, "cells", (50.0, 800.0), (400.0, 200.0), None);
        b.get(cells).props.columns = 2;
        let radio = b.add(RadioGroup, "radio", nowhere, small, Some(cells));
        b.get(radio).props.items = vec!["RA".to_owned(), "RB".to_owned(), "RC".to_owned()];
        labels(&mut b, cells, &["RL1", "RL2", "RL3"]);
        b.add(Window, "Win", nowhere, small, Some(cells));
        b.project()
    }

    #[test]
    fn flow_children_are_laid_out_by_egui_in_list_order() {
        // The expectations of `check_flow` in `tests/codegen_layout.rs`, which runs the generated
        // code of this project: the canvas puts the children where the generated code does.
        let mut project = flow_project();
        assert_eq!(project.parent_problems(), vec![]);
        let mut selected = Vec::new();
        let frame = Run::new().settle(&mut project, &mut selected);
        let origin = frame.origin();
        let at = |text: &str| {
            let p = frame.at(text);
            (p.x, p.y)
        };
        let same_y = |a: &str, b: &str| {
            assert!(
                (at(a).1 - at(b).1).abs() < 1.0,
                "{a} and {b} are not on one line"
            );
        };
        let same_x = |a: &str, b: &str| {
            assert!(
                (at(a).0 - at(b).0).abs() < 1.0,
                "{a} and {b} are not in one column"
            );
        };
        let right_of =
            |a: &str, b: &str| assert!(at(a).0 > at(b).0 + 1.0, "{a} is not right of {b}");
        let below = |a: &str, b: &str| assert!(at(a).1 > at(b).1 + 1.0, "{a} is not below {b}");

        right_of("H2", "H1");
        right_of("H3", "H2");
        same_y("H1", "H2");
        same_y("H2", "H3");
        assert!(
            (at("H1").0 - (origin.x + 50.0)).abs() < 1.0,
            "{:?}",
            at("H1")
        );
        assert!(at("H1").1 >= origin.y + 100.0 - 1.0 && at("H1").1 < origin.y + 140.0);
        below("V2", "V1");
        below("V3", "V2");
        same_x("V1", "V3");
        assert!(
            (at("V1").0 - (origin.x + 50.0)).abs() < 1.0
                && (at("V1").1 - (origin.y + 200.0)).abs() < 1.0
        );
        right_of("R1", "R2");
        same_y("R1", "R2");
        right_of("G2", "G1");
        same_y("G1", "G2");
        below("G3", "G1");
        same_x("G3", "G1");
        same_x("G4", "G2");
        same_y("G3", "G4");
        below("G5", "G3");
        same_x("G5", "G1");
        below("XXXXXXXXXX", "WWWWWWWWWW");
        below("YYYYYYYYYY", "XXXXXXXXXX");
        for (a, b) in [("C1", "C2"), ("P1", "P2"), ("S1", "S2")] {
            below(b, a);
            same_x(a, b);
        }
        assert!(
            at("C1").0 > origin.x + 500.0 + 10.0,
            "the body of a header is indented: {:?}",
            at("C1")
        );
        below("P1", "Grp");
        below("RB", "RA");
        below("RC", "RB");
        same_x("RA", "RC");
        right_of("RL1", "RA");
        below("RL2", "RC");
        right_of("RL3", "RL2");
        same_y("RL2", "RL3");
        right_of("M1", "L1");
        same_y("L1", "M1");
        below("L2", "L1");
        below("M2", "M1");
        same_x("L1", "L2");
        same_x("M1", "M2");
    }

    #[test]
    fn every_flow_child_reports_the_rect_egui_gave_it() {
        let mut project = flow_project();
        let mut selected = Vec::new();
        let frame = Run::new().settle(&mut project, &mut selected);
        // Every widget has a rect, the Window included, which floats.
        for w in &project.widgets {
            let rect = frame.output.drawn.get(&w.id).unwrap_or_else(|| {
                panic!("widget {} ({:?}) reports no rect", w.id, w.kind);
            });
            assert!(rect.is_finite(), "widget {}: {rect:?}", w.id);
        }
        // The label of the first row is a rect of its own, in the row, left to right; the rect
        // is not the x/y of the widget (999, 999), which a flow ignores.
        let id = |text: &str| frame_id(&project, text);
        let (h1, h2, h3) = (
            frame.rect(id("H1")),
            frame.rect(id("H2")),
            frame.rect(id("H3")),
        );
        assert!(
            h1.max.x <= h2.min.x && h2.max.x <= h3.min.x,
            "{h1:?} {h2:?} {h3:?}"
        );
        assert!(h1.width() > 5.0 && h1.height() > 5.0);
        assert!(h1.min.x < 400.0 && h1.min.y < 400.0, "{h1:?}");
        // The rect of the row holds its children.
        let row = frame.rect(id("row"));
        assert!(row.contains_rect(h1) && row.contains_rect(h3), "{row:?}");
        // A Layout kind in a layout is drawn in the rect egui gave it as well.
        assert!(frame.rect(id("left")).contains_rect(frame.rect(id("L1"))));
    }

    /// The id of the widget with the text `text`.
    fn frame_id(project: &Project, text: &str) -> u64 {
        project
            .widgets
            .iter()
            .find(|w| w.props.text == text)
            .unwrap_or_else(|| panic!("no widget with text {text:?}"))
            .id
            .get()
    }

    #[test]
    fn a_flow_child_is_selected_by_the_strips_around_its_rect_and_has_no_handles() {
        let mut project = flow_project();
        let mut selected = Vec::new();
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        let h2 = frame_id(&project, "H2");
        let rect = frame.rect(h2);
        let before = project.clone();

        // A click on the strip left of the label selects it.
        let at = pos2(rect.min.x - 3.0, rect.center().y);
        run.drag(&mut project, &mut selected, at, at);
        assert_eq!(selected, vec![WidgetId::new(h2)]);
        // A drag on a strip and one on the resize corner change nothing: the place of a flow
        // child is its order, and its size is egui's.
        run.drag(&mut project, &mut selected, at, at + vec2(40.0, 30.0));
        let corner = rect.max + vec2(3.0, 3.0);
        run.drag(
            &mut project,
            &mut selected,
            corner,
            corner + vec2(40.0, 30.0),
        );
        assert_eq!(project, before);
        // The label inside its rect is not covered: the text is still painted there.
        let frame = run.frame(&mut project, &mut selected, Vec::new());
        assert_eq!(frame.rect(h2), rect);
    }

    /// Clicks at `at` (press and release) and returns the selection.
    fn click_at(
        run: &mut Run,
        project: &mut Project,
        selected: &mut Vec<WidgetId>,
        at: Pos2,
    ) -> Vec<WidgetId> {
        selected.clear();
        run.drag(project, selected, at, at);
        selected.clone()
    }

    #[test]
    fn a_child_at_the_edge_of_its_layout_is_selected_before_the_layout() {
        use WidgetKind::*;
        // A Horizontal (placed by rect) > Vertical > a lone Label: the three rects start at the
        // same corner and the Vertical is the Label's rect, so strips of the same width would lie
        // exactly on each other.
        let mut b = Builder::new(DockArea::Free);
        let row = b.add(Horizontal, "row", (50.0, 100.0), (400.0, 40.0), None);
        let column = b.add(Vertical, "column", (999.0, 999.0), (50.0, 20.0), Some(row));
        let label = b.add(Label, "ONLY", (999.0, 999.0), (50.0, 20.0), Some(column));
        let mut project = b.project();
        let mut selected = Vec::new();
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        let (r, c, l) = (frame.rect(row), frame.rect(column), frame.rect(label));
        assert!(
            c.contains_rect(l.shrink(0.5)) && r.contains_rect(c),
            "{r:?} {c:?} {l:?}"
        );
        assert!(
            (r.min.x - l.min.x).abs() < 0.5,
            "the three start at one corner: {r:?} {l:?}"
        );

        let y = l.center().y;
        let id = |n: u64| vec![WidgetId::new(n)];
        // The strip next to the Label selects the Label (a), the first child of a flowed layout (b).
        assert_eq!(
            click_at(
                &mut run,
                &mut project,
                &mut selected,
                pos2(l.min.x - 3.0, y)
            ),
            id(label)
        );
        assert_eq!(
            click_at(
                &mut run,
                &mut project,
                &mut selected,
                pos2(l.center().x, l.min.y - 3.0)
            ),
            id(label)
        );
        // The layouts stay selectable (c): the Vertical by a strip just outside the one of the
        // Label, the Horizontal outside that, and the Horizontal also on its free right side.
        assert_eq!(
            click_at(
                &mut run,
                &mut project,
                &mut selected,
                pos2(l.min.x - 9.0, y)
            ),
            id(column)
        );
        assert_eq!(
            click_at(
                &mut run,
                &mut project,
                &mut selected,
                pos2(l.min.x - 15.0, y)
            ),
            id(row)
        );
        assert_eq!(
            click_at(
                &mut run,
                &mut project,
                &mut selected,
                pos2(r.max.x + 3.0, r.center().y)
            ),
            id(row)
        );
    }

    #[test]
    fn the_first_child_of_a_flowed_layout_is_selectable() {
        let mut project = flow_project();
        let mut selected = Vec::new();
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        // H1 is the first child of the row: its left edge is the one of the row.
        let h1 = frame.rect(frame_id(&project, "H1"));
        let row = frame.rect(frame_id(&project, "row"));
        assert!((h1.min.x - row.min.x).abs() < 0.5);
        let at = pos2(h1.min.x - 3.0, h1.center().y);
        assert_eq!(
            click_at(&mut run, &mut project, &mut selected, at),
            vec![WidgetId::new(frame_id(&project, "H1"))]
        );
    }

    #[test]
    fn a_dragged_widget_stays_inside_its_dock_panel() {
        let mut project = Project {
            widgets: vec![widget(
                1,
                WidgetKind::Button,
                "Go",
                (10.0, 10.0),
                (80.0, 30.0),
                None,
            )],
            panel_left_enabled: true,
            ..Project::default()
        };
        project.widgets[0].area = DockArea::Left;
        let mut selected = Vec::new();
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        let left = frame.output.areas.left.unwrap();
        let rect = frame.rect(1);
        let top = pos2(rect.center().x, rect.min.y - 3.0);
        run.drag(&mut project, &mut selected, top, top + vec2(900.0, 900.0));
        // The widget lies from the content origin, so it may go as far as the panel's edge.
        let frame = run.frame(&mut project, &mut selected, Vec::new());
        let rect = frame.rect(1);
        assert!(
            rect.max.x <= left.rect.max.x + 0.01,
            "{rect:?} in {:?}",
            left.rect
        );
        assert!(
            rect.max.x > left.rect.max.x - 1.0,
            "dragged to the edge: {rect:?}"
        );
    }

    #[test]
    fn an_absolute_widget_is_dragged_by_its_strips_and_resized_by_its_handle() {
        let mut project = Project {
            widgets: vec![widget(
                1,
                WidgetKind::Button,
                "Go",
                (100.0, 100.0),
                (120.0, 30.0),
                None,
            )],
            ..Project::default()
        };
        let mut selected = Vec::new();
        let mut run = Run::new();
        run.options.grid_size = 1.0;
        let frame = run.settle(&mut project, &mut selected);
        let rect = frame.rect(1);
        assert_eq!(
            rect,
            Rect::from_min_size(frame.origin() + vec2(100.0, 100.0), vec2(120.0, 30.0))
        );
        // Dragging the top strip moves the widget by the drag.
        let top = pos2(rect.center().x, rect.min.y - 3.0);
        run.drag(&mut project, &mut selected, top, top + vec2(25.0, 15.0));
        assert_eq!(project.widgets[0].pos, pos2(125.0, 115.0));
        assert_eq!(selected, Vec::<WidgetId>::new(), "a drag is not a click");
        // Unselected, it has no handle: a drag at its corner moves it by the strips.
        let frame = run.frame(&mut project, &mut selected, Vec::new());
        assert!(frame.rects_of(RESIZE_HANDLE, true).is_empty());
        // Selected, the handle at the bottom-right corner resizes it.
        selected.push(WidgetId::new(1));
        let frame = run.frame(&mut project, &mut selected, Vec::new());
        assert_eq!(frame.rects_of(RESIZE_HANDLE, true).len(), 8, "8 handles");
        let handle = ResizeHandle::BottomRight.center(frame.rect(1));
        run.drag(
            &mut project,
            &mut selected,
            handle,
            handle + vec2(30.0, 10.0),
        );
        assert_eq!(project.widgets[0].size, vec2(150.0, 40.0));
        assert_eq!(project.widgets[0].pos, pos2(125.0, 115.0));
    }

    /// A point on the top strip of a widget drawn in `rect`, away from the handles.
    fn strip_point(rect: Rect) -> Pos2 {
        pos2(rect.min.x + 20.0, rect.min.y - 3.0)
    }

    /// A selected Button at (96, 96), 120 × 40, on a grid of 8, its handle `handle` dragged by
    /// `by` with `modifiers` held: its rect after the drag.
    fn handle_drag(
        handle: ResizeHandle,
        by: Vec2,
        modifiers: egui::Modifiers,
        keep_aspect: bool,
    ) -> Rect {
        let mut w = widget(
            1,
            WidgetKind::Button,
            "Go",
            (96.0, 96.0),
            (120.0, 40.0),
            None,
        );
        w.props.keep_aspect = keep_aspect;
        let mut project = Project {
            widgets: vec![w],
            ..Project::default()
        };
        let mut selected = vec![WidgetId::new(1)];
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        let at = handle.center(frame.rect(1));
        run.modifiers = modifiers;
        run.drag(&mut project, &mut selected, at, at + by);
        let w = &project.widgets[0];
        Rect::from_min_size(w.pos, w.size)
    }

    #[test]
    fn an_edge_handle_changes_one_axis_and_the_size_snaps_to_the_grid() {
        let none = egui::Modifiers::default();
        // The right edge: the width only, 120 + 29 snapped to 152 on a grid of 8.
        assert_eq!(
            handle_drag(ResizeHandle::Right, vec2(29.0, 17.0), none, false),
            Rect::from_min_size(pos2(96.0, 96.0), vec2(152.0, 40.0))
        );
        // The top edge: the height only, the bottom edge stays.
        assert_eq!(
            handle_drag(ResizeHandle::Top, vec2(11.0, -15.0), none, false),
            Rect::from_min_max(pos2(96.0, 80.0), pos2(216.0, 136.0))
        );
        // The left edge, Alt held: no snapping, the right edge stays.
        let alt = egui::Modifiers {
            alt: true,
            ..Default::default()
        };
        assert_eq!(
            handle_drag(ResizeHandle::Left, vec2(-13.0, 5.0), alt, false),
            Rect::from_min_max(pos2(83.0, 96.0), pos2(216.0, 136.0))
        );
    }

    #[test]
    fn shift_resizes_about_the_centre_and_keep_aspect_keeps_the_ratio() {
        let shift = egui::Modifiers {
            shift: true,
            ..Default::default()
        };
        // Shift: the right handle moved by 16 grows both sides by 16, the centre stays.
        let r = handle_drag(ResizeHandle::Right, vec2(16.0, 0.0), shift, false);
        assert_eq!(r, Rect::from_min_max(pos2(80.0, 96.0), pos2(232.0, 136.0)));
        // Keep aspect (3 : 1): the bottom-right corner follows the axis that changed more.
        let none = egui::Modifiers::default();
        let r = handle_drag(ResizeHandle::BottomRight, vec2(60.0, 4.0), none, true);
        assert_eq!(
            r,
            Rect::from_min_size(pos2(96.0, 96.0), vec2(184.0, 184.0 / 3.0))
        );
        // An edge handle adjusts the other axis too, about its centre.
        let r = handle_drag(ResizeHandle::Bottom, vec2(0.0, 40.0), none, true);
        assert_eq!(r.size(), vec2(240.0, 80.0));
        assert_eq!(r.center().x, 156.0);
        assert_eq!(r.min.y, 96.0);
    }

    #[test]
    fn a_resize_keeps_the_minimum_and_stays_inside_the_area() {
        let start = Rect::from_min_size(pos2(100.0, 100.0), vec2(120.0, 40.0));
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(300.0, 200.0));
        let plain = ResizeModifiers::default();
        let resize = |handle, offset, modifiers, aspect| {
            resize_rect(
                start,
                handle,
                offset,
                modifiers,
                aspect,
                MIN_WIDGET_SIZE,
                bounds,
            )
        };
        // Shrunk past nothing, it keeps the minimum, its right edge staying.
        assert_eq!(
            resize(ResizeHandle::Left, vec2(500.0, 0.0), plain, false),
            Rect::from_min_max(pos2(200.0, 100.0), pos2(220.0, 140.0))
        );
        // Grown past the area, it stops at its edge.
        assert_eq!(
            resize(ResizeHandle::BottomRight, vec2(500.0, 500.0), plain, false),
            Rect::from_min_max(pos2(100.0, 100.0), pos2(300.0, 200.0))
        );
        // About the centre it stops when the nearer side reaches the edge.
        let shift = ResizeModifiers {
            symmetric: true,
            ..Default::default()
        };
        assert_eq!(
            resize(ResizeHandle::Right, vec2(500.0, 0.0), shift, false),
            Rect::from_min_max(pos2(20.0, 100.0), pos2(300.0, 140.0))
        );
        // With the ratio kept, both sides stop together.
        let r = resize(ResizeHandle::BottomRight, vec2(500.0, 0.0), plain, true);
        let expected = Rect::from_min_max(pos2(100.0, 100.0), pos2(300.0, 100.0 + 200.0 / 3.0));
        assert!(
            (r.min - expected.min).length() < 1e-3 && (r.max - expected.max).length() < 1e-3,
            "{r:?}"
        );
        // The grid snaps the size.
        let grid = ResizeModifiers {
            grid: Some(8.0),
            ..Default::default()
        };
        assert_eq!(
            resize(ResizeHandle::Bottom, vec2(0.0, 13.0), grid, false).size(),
            vec2(120.0, 56.0)
        );
        // Pinned (`lock_position`): the top-left corner stays, whatever the handle, Shift and the
        // ratio.
        let pinned = ResizeModifiers {
            symmetric: true,
            pinned: true,
            ..Default::default()
        };
        assert_eq!(
            resize(ResizeHandle::Right, vec2(16.0, 0.0), pinned, false),
            Rect::from_min_size(pos2(100.0, 100.0), vec2(136.0, 40.0))
        );
        assert_eq!(
            resize(ResizeHandle::Right, vec2(30.0, 0.0), pinned, true),
            Rect::from_min_size(pos2(100.0, 100.0), vec2(150.0, 50.0))
        );
    }

    /// The screen rect of the widget `id` after a frame without input.
    fn rect_now(
        run: &mut Run,
        project: &mut Project,
        selected: &mut Vec<WidgetId>,
        id: u64,
    ) -> Rect {
        run.frame(project, selected, Vec::new()).rect(id)
    }

    #[test]
    fn the_handles_of_a_selected_widget_win_over_the_strips_drawn_after_it() {
        use WidgetKind::*;
        // Two buttons 8 points apart: the right handle of A lies over the left strip of B, which
        // has the higher z and is drawn later.
        let mut b = Builder::new(DockArea::Free);
        let a = b.add(Button, "A", (96.0, 96.0), (120.0, 40.0), None);
        let next = b.add(Button, "B", (224.0, 96.0), (120.0, 40.0), None);
        let mut project = b.project();
        let mut selected = vec![WidgetId::new(a)];
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        let at = ResizeHandle::Right.center(frame.rect(a));
        assert!(
            frame.rect(next).expand(STRIP_WIDTH).contains(at),
            "on B's strip"
        );
        run.drag(&mut project, &mut selected, at, at + vec2(16.0, 0.0));
        let w = |id: u64| project.widget(WidgetId::new(id)).unwrap().clone();
        assert_eq!(w(a).size, vec2(136.0, 40.0), "A is resized");
        assert_eq!(w(a).pos, pos2(96.0, 96.0));
        assert_eq!(w(next).pos, pos2(224.0, 96.0), "B does not move");

        // A selected child flush with the right edge of its container: its handle lies over the
        // strip of the container, which is drawn after it.
        let mut b = Builder::new(DockArea::Free);
        let group = b.add(Group, "G", (96.0, 96.0), (300.0, 200.0), None);
        let child = b.add(Button, "C", (274.0, 160.0), (120.0, 40.0), Some(group));
        let mut project = b.project();
        let mut selected = vec![WidgetId::new(child)];
        let mut run = Run::new();
        run.settle(&mut project, &mut selected);
        let rect = rect_now(&mut run, &mut project, &mut selected, child);
        let container = rect_now(&mut run, &mut project, &mut selected, group);
        let at = ResizeHandle::Right.center(rect);
        assert!(
            container.max.x - rect.max.x < STRIP_WIDTH
                && container.expand(STRIP_WIDTH).contains(at),
            "near the edge: {rect:?} in {container:?}"
        );
        run.drag(&mut project, &mut selected, at, at + vec2(-16.0, 0.0));
        let w = |id: u64| project.widget(WidgetId::new(id)).unwrap().clone();
        assert_eq!(w(child).size, vec2(104.0, 40.0), "the child is resized");
        assert_eq!(w(child).pos, pos2(274.0, 160.0));
        assert_eq!(
            w(group).pos,
            pos2(96.0, 96.0),
            "the container does not move"
        );
        assert_eq!(w(group).size, vec2(300.0, 200.0));
    }

    #[test]
    fn the_handles_of_a_flow_container_stay_off_its_children() {
        use WidgetKind::*;
        // A row as high as its labels: its left handle, at mid-height, would lie on the left strip
        // of the first label if it were placed around the row's own rect.
        let mut b = Builder::new(DockArea::Free);
        let row = b.add(Horizontal, "row", (48.0, 96.0), (400.0, 16.0), None);
        let h1 = b.add(Label, "H1", (999.0, 999.0), (100.0, 24.0), Some(row));
        b.add(Label, "H2", (999.0, 999.0), (100.0, 24.0), Some(row));
        let mut project = b.project();
        let mut selected = vec![WidgetId::new(row)];
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        assert_eq!(frame.rects_of(RESIZE_HANDLE, true).len(), 8);
        let child = frame.rect(h1);
        let body = frame.rect(row);
        assert!(
            (child.min.x - body.min.x).abs() < 0.5
                && (child.center().y - body.center().y).abs() < 2.0,
            "the label starts the row at its mid-height: {child:?} in {body:?}"
        );
        // The strips of the first child, out to 5 points from it: the left one at mid-height,
        // and the top and bottom ones at their left ends, by the corners of the row. Each click
        // selects the child and resizes nothing.
        let before = project.clone();
        for at in [
            pos2(child.min.x - 5.0, child.center().y),
            pos2(child.min.x - 5.0, child.min.y - 5.0),
            pos2(child.min.x - 5.0, child.max.y + 5.0),
        ] {
            selected.clear();
            selected.push(WidgetId::new(row));
            run.frame(&mut project, &mut selected, Vec::new());
            run.drag(&mut project, &mut selected, at, at);
            assert_eq!(selected, vec![WidgetId::new(h1)], "at {at:?}");
            assert_eq!(project, before, "at {at:?}");
        }
        // The handles lie wholly outside the zone of the children, and still resize the row.
        selected.clear();
        selected.push(WidgetId::new(row));
        let frame = run.settle(&mut project, &mut selected);
        let zone = child.expand(STRIP_WIDTH);
        let handles = frame.rects_of(RESIZE_HANDLE, true);
        for handle in &handles {
            let hit = Rect::from_center_size(handle.center(), Vec2::splat(HANDLE_HIT));
            assert!(!hit.intersects(zone.shrink(0.01)), "{hit:?} on {zone:?}");
        }
        let right = handles
            .iter()
            .max_by(|a, b| {
                (a.center().x, -(a.center().y - body.center().y).abs())
                    .partial_cmp(&(b.center().x, -(b.center().y - body.center().y).abs()))
                    .unwrap()
            })
            .unwrap()
            .center();
        run.drag(&mut project, &mut selected, right, right + vec2(16.0, 0.0));
        let w = project.widget(WidgetId::new(row)).unwrap();
        assert_eq!((w.pos, w.size), (pos2(48.0, 96.0), vec2(416.0, 16.0)));
    }

    #[test]
    fn the_handles_of_a_child_of_a_floating_window_resize_it() {
        use WidgetKind::*;
        // A Window in a flow is a real, floating egui::Window: a layer of its own over the panel.
        let mut b = Builder::new(DockArea::Free);
        let column = b.add(Vertical, "column", (48.0, 48.0), (400.0, 300.0), None);
        // Its x/y children lie from its content origin less its own x/y: (0, 0) here.
        let window = b.add(Window, "Win", (0.0, 0.0), (300.0, 200.0), Some(column));
        let child = b.add(Button, "C", (64.0, 96.0), (120.0, 40.0), Some(window));
        let mut project = b.project();
        assert!(!project.widgets[window as usize - 1].props.flow);
        let mut selected = vec![WidgetId::new(child)];
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        assert_eq!(frame.rects_of(RESIZE_HANDLE, true).len(), 8, "drawn");
        let at = ResizeHandle::Right.center(frame.rect(child));
        run.drag(&mut project, &mut selected, at, at + vec2(16.0, 0.0));
        let w = project.widget(WidgetId::new(child)).unwrap();
        assert_eq!((w.pos, w.size), (pos2(64.0, 96.0), vec2(136.0, 40.0)));
    }

    #[test]
    fn lock_position_keeps_the_corner_of_a_resized_widget() {
        let mut w = widget(
            1,
            WidgetKind::Button,
            "Go",
            (96.0, 96.0),
            (120.0, 40.0),
            None,
        );
        w.props.lock_position = true;
        w.props.keep_aspect = true;
        let mut project = Project {
            widgets: vec![w],
            ..Project::default()
        };
        let mut selected = vec![WidgetId::new(1)];
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        // Only the right, bottom and bottom-right handles.
        let rect = frame.rect(1);
        let mut handles = frame.rects_of(RESIZE_HANDLE, true);
        handles.sort_by(|a, b| a.center().x.total_cmp(&b.center().x));
        let centres: Vec<Pos2> = handles.iter().map(|h| h.center()).collect();
        let mut expected: Vec<Pos2> = [
            ResizeHandle::Bottom,
            ResizeHandle::Right,
            ResizeHandle::BottomRight,
        ]
        .into_iter()
        .map(|h| h.center(rect))
        .collect();
        expected.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
        let mut centres_sorted = centres.clone();
        centres_sorted.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
        assert_eq!(centres_sorted, expected);
        // Shift does not centre the resize, and the ratio grows down, not about the centre.
        run.modifiers.shift = true;
        let at = ResizeHandle::Right.center(rect);
        run.drag(&mut project, &mut selected, at, at + vec2(24.0, 0.0));
        run.modifiers.shift = false;
        assert_eq!(project.widgets[0].pos, pos2(96.0, 96.0));
        assert_eq!(project.widgets[0].size, vec2(144.0, 48.0));
    }

    #[test]
    fn lock_size_hides_the_handles_and_a_flow_child_has_none() {
        let mut w = widget(
            1,
            WidgetKind::Button,
            "Go",
            (96.0, 96.0),
            (120.0, 40.0),
            None,
        );
        w.props.lock_size = true;
        let mut project = Project {
            widgets: vec![w],
            ..Project::default()
        };
        let mut selected = vec![WidgetId::new(1)];
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        assert!(frame.rects_of(RESIZE_HANDLE, true).is_empty());
        // A drag where the corner handle would be moves the widget by its strips instead.
        let at = ResizeHandle::BottomRight.center(frame.rect(1));
        run.drag(&mut project, &mut selected, at, at + vec2(16.0, 16.0));
        assert_eq!(project.widgets[0].size, vec2(120.0, 40.0));
        assert_eq!(project.widgets[0].pos, pos2(112.0, 112.0));

        let mut project = flow_project();
        let mut selected = vec![WidgetId::new(frame_id(&project, "H2"))];
        let frame = run.settle(&mut project, &mut selected);
        assert!(frame.rects_of(RESIZE_HANDLE, true).is_empty());
    }

    #[test]
    fn lock_position_keeps_a_widget_selectable_but_not_dragged() {
        let mut w = widget(
            1,
            WidgetKind::Button,
            "Go",
            (96.0, 96.0),
            (120.0, 40.0),
            None,
        );
        w.props.lock_position = true;
        let mut project = Project {
            widgets: vec![w],
            ..Project::default()
        };
        let mut selected = Vec::new();
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        // On the top strip, away from the handle in its middle.
        let top = strip_point(frame.rect(1));
        run.drag(&mut project, &mut selected, top, top);
        assert_eq!(selected, vec![WidgetId::new(1)], "a click selects it");
        let before = project.clone();
        let mut drags = Vec::new();
        let button = |pressed, at| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        for events in [
            vec![Event::PointerMoved(top)],
            vec![button(true, top)],
            vec![Event::PointerMoved(top + vec2(40.0, 40.0))],
            vec![button(false, top + vec2(40.0, 40.0))],
        ] {
            drags.push(run.frame(&mut project, &mut selected, events).output.drag);
        }
        assert_eq!(project, before, "a drag does nothing");
        assert!(drags.iter().all(Option::is_none), "and drops nothing");
        // Its size is not locked: the handles still resize it.
        let frame = run.frame(&mut project, &mut selected, Vec::new());
        let at = ResizeHandle::Right.center(frame.rect(1));
        run.drag(&mut project, &mut selected, at, at + vec2(16.0, 0.0));
        assert_eq!(project.widgets[0].size, vec2(136.0, 40.0));

        // A flow child with lock_position is still dropped (its place is its order).
        let mut project = flow_project();
        let h2 = frame_id(&project, "H2");
        project
            .widget_mut(WidgetId::new(h2))
            .unwrap()
            .props
            .lock_position = true;
        let mut selected = Vec::new();
        let frame = run.settle(&mut project, &mut selected);
        let rect = frame.rect(h2);
        let at = pos2(rect.min.x - 3.0, rect.center().y);
        let mut released = false;
        for events in [
            vec![Event::PointerMoved(at)],
            vec![button(true, at)],
            vec![Event::PointerMoved(at + vec2(0.0, 200.0))],
            vec![button(false, at + vec2(0.0, 200.0))],
        ] {
            let drag = run.frame(&mut project, &mut selected, events).output.drag;
            released |= drag.is_some_and(|d| d.released && d.id == WidgetId::new(h2));
        }
        assert!(released, "the drop is reported");
    }

    #[test]
    fn dragging_a_selected_widget_moves_the_selection_by_one_snapped_offset() {
        use WidgetKind::*;
        let mut b = Builder::new(DockArea::Free);
        let a = b.add(Button, "A", (100.0, 100.0), (80.0, 30.0), None);
        let group = b.add(Group, "G", (300.0, 100.0), (200.0, 150.0), None);
        let child = b.add(Button, "C", (320.0, 140.0), (80.0, 30.0), Some(group));
        let locked = b.add(Button, "L", (100.0, 300.0), (80.0, 30.0), None);
        b.get(locked).props.lock_position = true;
        let unselected = b.add(Button, "U", (600.0, 100.0), (80.0, 30.0), None);
        let mut project = b.project();
        // The Group and its child are both selected: the child moves once, with the Group.
        let mut selected: Vec<WidgetId> = [a, group, child, locked]
            .into_iter()
            .map(WidgetId::new)
            .collect();
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        let top = strip_point(frame.rect(a));
        // 21 × 13 on a grid of 8: A goes to (120, 112). Several widgets move: it is no drop.
        let button = |pressed, at| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let to = top + vec2(21.0, 13.0);
        for events in [
            vec![Event::PointerMoved(top)],
            vec![button(true, top)],
            vec![Event::PointerMoved(to)],
            vec![button(false, to)],
        ] {
            let drag = run.frame(&mut project, &mut selected, events).output.drag;
            assert_eq!(drag, None);
        }
        let pos = |id: u64| project.widget(WidgetId::new(id)).unwrap().pos;
        assert_eq!(pos(a), pos2(120.0, 112.0));
        assert_eq!(pos(group), pos2(320.0, 112.0));
        assert_eq!(pos(child), pos2(340.0, 152.0), "moved once");
        assert_eq!(pos(locked), pos2(100.0, 300.0), "locked");
        assert_eq!(pos(unselected), pos2(600.0, 100.0), "not selected");

        // The group stops where one of its widgets would leave the canvas.
        let frame = run.frame(&mut project, &mut selected, Vec::new());
        let top = strip_point(frame.rect(group));
        run.drag(&mut project, &mut selected, top, top + vec2(-500.0, 0.0));
        let pos = |id: u64| project.widget(WidgetId::new(id)).unwrap().pos;
        assert_eq!(pos(a), pos2(0.0, 112.0));
        assert_eq!(pos(group), pos2(200.0, 112.0));
        assert_eq!(pos(child), pos2(220.0, 152.0));

        // Dragging a widget that is not selected moves it alone.
        let frame = run.frame(&mut project, &mut selected, Vec::new());
        let top = strip_point(frame.rect(unselected));
        run.drag(&mut project, &mut selected, top, top + vec2(16.0, 4.0));
        let pos = |id: u64| project.widget(WidgetId::new(id)).unwrap().pos;
        assert_eq!(pos(unselected), pos2(616.0, 104.0));
        assert_eq!(pos(a), pos2(0.0, 112.0));
    }

    #[test]
    fn a_slow_drag_of_one_point_per_frame_moves_a_widget_on_a_grid_of_ten() {
        let drag_by = |snap: bool, alt: bool| {
            let mut project = Project {
                widgets: vec![widget(
                    1,
                    WidgetKind::Button,
                    "Go",
                    (100.0, 100.0),
                    (120.0, 30.0),
                    None,
                )],
                ..Project::default()
            };
            let mut selected = Vec::new();
            let mut run = Run::new();
            run.options.grid_size = 10.0;
            run.options.snap_to_grid = snap;
            let frame = run.settle(&mut project, &mut selected);
            let rect = frame.rect(1);
            let top = pos2(rect.center().x, rect.min.y - 3.0);
            run.modifiers.alt = alt;
            run.slow_drag(
                &mut project,
                &mut selected,
                top,
                top + vec2(24.0, 0.0),
                vec2(1.0, 0.0),
            );
            project.widgets[0].pos
        };
        // 24 points in steps of 1: 124 snaps to 120. Each step alone (1 < 5) would never have
        // moved it.
        assert_eq!(drag_by(true, false), pos2(120.0, 100.0));
        // Alt, or snapping off, keeps the exact position.
        assert_eq!(drag_by(true, true), pos2(124.0, 100.0));
        assert_eq!(drag_by(false, false), pos2(124.0, 100.0));
    }

    #[test]
    fn a_drag_gesture_snaps_the_start_plus_the_total_and_stays_inside_the_area() {
        let mut g = DragGesture::new(pos2(100.0, 100.0));
        for _ in 0..7 {
            g.add(vec2(1.0, -1.0));
        }
        let max = vec2(500.0, 500.0);
        assert_eq!(g.target(Some(10.0), max), pos2(110.0, 90.0));
        assert_eq!(g.target(None, max), pos2(107.0, 93.0));
        g.add(vec2(1000.0, -1000.0));
        assert_eq!(g.target(Some(10.0), max), pos2(500.0, 0.0));
    }

    #[test]
    fn a_canvas_edge_resize_snaps_the_dragged_side_and_keeps_the_minimum() {
        let g = |total: Vec2| {
            let mut g = DragGesture::new(pos2(700.0, 600.0));
            g.add(total);
            g
        };
        let grid = Some(8.0);
        assert_eq!(
            CanvasEdge::Right.resize(&g(vec2(45.0, 33.0)), grid),
            vec2(744.0, 600.0)
        );
        assert_eq!(
            CanvasEdge::Bottom.resize(&g(vec2(45.0, -23.0)), grid),
            vec2(700.0, 576.0)
        );
        assert_eq!(
            CanvasEdge::Corner.resize(&g(vec2(45.0, -23.0)), None),
            vec2(745.0, 577.0)
        );
        assert_eq!(
            CanvasEdge::Corner.resize(&g(vec2(-1000.0, -550.0)), grid),
            vec2(MIN_CANVAS_SIZE, MIN_CANVAS_SIZE)
        );
        assert_eq!(fitted_canvas_size(vec2(812.7, 640.2)), vec2(812.0, 640.0));
        assert_eq!(fitted_canvas_size(vec2(40.0, 900.0)), vec2(100.0, 900.0));
    }

    #[test]
    fn dragging_the_canvas_edges_and_corner_resizes_the_canvas() {
        let mut project = Project::default();
        let mut selected = Vec::new();
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        let canvas = frame.canvas();
        assert_eq!(canvas.size(), vec2(700.0, 600.0));
        // The strips lie just outside the Canvas.
        let right = pos2(canvas.max.x + 5.0, canvas.center().y);
        run.drag(&mut project, &mut selected, right, right + vec2(45.0, 30.0));
        assert_eq!(
            project.canvas_size,
            vec2(744.0, 600.0),
            "right edge, snapped"
        );
        let canvas = run.frame(&mut project, &mut selected, Vec::new()).canvas();
        assert_eq!(canvas.size(), vec2(744.0, 600.0), "drawn at its new size");
        let bottom = pos2(canvas.center().x, canvas.max.y + 5.0);
        run.drag(
            &mut project,
            &mut selected,
            bottom,
            bottom + vec2(30.0, -23.0),
        );
        assert_eq!(
            project.canvas_size,
            vec2(744.0, 576.0),
            "bottom edge, snapped"
        );
        // Alt skips the snapping.
        let canvas = run.frame(&mut project, &mut selected, Vec::new()).canvas();
        let corner = canvas.max + vec2(5.0, 5.0);
        run.modifiers.alt = true;
        run.drag(
            &mut project,
            &mut selected,
            corner,
            corner + vec2(13.0, 7.0),
        );
        run.modifiers.alt = false;
        assert_eq!(project.canvas_size, vec2(757.0, 583.0), "corner, Alt held");
        // Snapping off keeps the exact size too, and the Canvas is never under the minimum.
        run.options.snap_to_grid = false;
        let canvas = run.frame(&mut project, &mut selected, Vec::new()).canvas();
        let corner = canvas.max + vec2(5.0, 5.0);
        run.drag(&mut project, &mut selected, corner, pos2(1.0, 1.0));
        assert_eq!(project.canvas_size, vec2(MIN_CANVAS_SIZE, MIN_CANVAS_SIZE));
        // In preview mode the edges do nothing.
        run.options.edit_mode = false;
        let canvas = run.frame(&mut project, &mut selected, Vec::new()).canvas();
        let right = pos2(canvas.max.x + 5.0, canvas.center().y);
        run.drag(&mut project, &mut selected, right, right + vec2(200.0, 0.0));
        assert_eq!(project.canvas_size, vec2(MIN_CANVAS_SIZE, MIN_CANVAS_SIZE));
    }

    #[test]
    fn a_widget_flush_with_the_canvas_edge_keeps_its_strips_over_the_edge() {
        let mut project = Project {
            widgets: vec![widget(
                1,
                WidgetKind::Button,
                "Go",
                (600.0, 100.0),
                (100.0, 30.0),
                None,
            )],
            ..Project::default()
        };
        let mut selected = Vec::new();
        let mut run = Run::new();
        run.options.snap_to_grid = false;
        let frame = run.settle(&mut project, &mut selected);
        let rect = frame.rect(1);
        assert_eq!(
            rect.max.x,
            frame.canvas().max.x,
            "flush with the right edge"
        );
        // Inside the strip of the widget, the widget is dragged.
        let strip = pos2(rect.max.x + 3.0, rect.center().y);
        run.drag(&mut project, &mut selected, strip, strip + vec2(0.0, 20.0));
        assert_eq!(project.widgets[0].pos, pos2(600.0, 120.0));
        assert_eq!(project.canvas_size, vec2(700.0, 600.0));
        // Past it, the Canvas edge is resized.
        let rect = run.frame(&mut project, &mut selected, Vec::new()).rect(1);
        let edge = pos2(rect.max.x + 8.0, rect.center().y);
        run.drag(&mut project, &mut selected, edge, edge + vec2(50.0, 0.0));
        assert_eq!(project.canvas_size, vec2(750.0, 600.0));
        assert_eq!(project.widgets[0].pos, pos2(600.0, 120.0));
    }

    #[test]
    fn the_canvas_edge_is_drawn_with_its_size_and_widgets_outside_it_are_outlined() {
        let mut project = Project {
            widgets: vec![
                widget(
                    1,
                    WidgetKind::Button,
                    "In",
                    (100.0, 100.0),
                    (80.0, 30.0),
                    None,
                ),
                widget(
                    2,
                    WidgetKind::Button,
                    "Out",
                    (650.0, 100.0),
                    (80.0, 30.0),
                    None,
                ),
            ],
            ..Project::default()
        };
        let mut selected = Vec::new();
        let mut run = Run::new();
        for edit_mode in [true, false] {
            run.options.edit_mode = edit_mode;
            let frame = run.settle(&mut project, &mut selected);
            let canvas = frame.canvas();
            // The size label lies in the bottom-right corner.
            let label = frame.at("700 × 600");
            assert!(canvas.contains(label), "{label:?} in {canvas:?}");
            assert!(label.x > canvas.center().x && label.y > canvas.center().y);
            // The border, and the central panel dimmed around the Canvas.
            assert!(
                frame
                    .rects_of(Color32::from_gray(140), false)
                    .contains(&canvas)
            );
            let dimmed = frame.rects_of(Color32::from_black_alpha(70), true);
            assert!(!dimmed.is_empty(), "edit mode {edit_mode}");
            assert!(
                dimmed
                    .iter()
                    .all(|piece| !piece.intersects(canvas.shrink(0.5)))
            );
            // The widget that leaves the Canvas is kept, with the warning outline.
            let warned = frame.rects_of(OUTSIDE_CANVAS, false);
            assert_eq!(warned, vec![frame.rect(2)], "edit mode {edit_mode}");
        }
        assert_eq!(project.widgets.len(), 2);
        // Selected, it keeps the selection outline and gets the warning around it.
        run.options.edit_mode = true;
        selected.push(WidgetId::new(2));
        let frame = run.settle(&mut project, &mut selected);
        assert_eq!(
            frame.rects_of(OUTSIDE_CANVAS, false),
            vec![frame.rect(2).expand(3.0)]
        );
        // The PNG renderer turns the Canvas edge off.
        run.options.canvas_edge = false;
        let frame = run.settle(&mut project, &mut selected);
        assert!(frame.texts.iter().all(|(text, _)| text != "700 × 600"));
        assert!(frame.rects_of(OUTSIDE_CANVAS, false).is_empty());
        assert!(
            frame
                .rects_of(Color32::from_black_alpha(70), true)
                .is_empty()
        );
    }

    #[test]
    fn preview_mode_draws_the_same_rects_without_selection_handles() {
        let mut project = nested_project(DockArea::Free);
        let mut selected = Vec::new();
        let mut run = Run::new();
        let edit = run.settle(&mut project, &mut selected);
        run.options.edit_mode = false;
        let preview = run.settle(&mut project, &mut selected);
        assert_eq!(edit.output.drawn, preview.output.drawn);
        // The strips and handles are not there: a drag on the top strip moves nothing.
        let before = project.clone();
        let rect = preview.rect(1);
        let top = pos2(rect.center().x, rect.min.y - 3.0);
        run.drag(&mut project, &mut selected, top, top + vec2(25.0, 15.0));
        assert_eq!(project, before);
    }

    #[test]
    fn the_children_of_a_disabled_container_can_still_be_selected() {
        let mut project = nested_project(DockArea::Free);
        project.widgets[0].props.enabled = false;
        let mut selected = Vec::new();
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        let child = frame.rect(2);
        let at = pos2(child.min.x - 3.0, child.center().y);
        run.drag(&mut project, &mut selected, at, at);
        assert_eq!(selected, vec![WidgetId::new(2)]);
    }

    #[test]
    fn a_nested_container_draws_its_children_in_the_flow_or_by_rect_as_its_flow_prop_says() {
        use WidgetKind::*;
        let mut b = Builder::new(DockArea::Free);
        let group = b.add(Group, "", (100.0, 100.0), (300.0, 200.0), None);
        b.add(Heading, "ONE", (150.0, 200.0), (100.0, 24.0), Some(group));
        b.add(Heading, "TWO", (150.0, 260.0), (100.0, 24.0), Some(group));
        let mut project = b.project();
        let mut selected = Vec::new();
        let mut run = Run::new();
        // By rect: at their own x/y.
        let by_rect = run.settle(&mut project, &mut selected);
        let origin = by_rect.origin();
        assert_eq!(by_rect.at("ONE"), origin + vec2(150.0, 200.0));
        assert_eq!(by_rect.at("TWO"), origin + vec2(150.0, 260.0));
        // In a flow: one under the other at the top of the frame, whatever the x/y.
        project.widgets[0].props.flow = true;
        let flowing = run.settle(&mut project, &mut selected);
        assert!(
            flowing.at("ONE").y < origin.y + 100.0 + 30.0,
            "{:?}",
            flowing.at("ONE")
        );
        assert!(flowing.at("TWO").y > flowing.at("ONE").y);
        assert_eq!(flowing.at("TWO").x, flowing.at("ONE").x);
        // The widgets did not change.
        assert_eq!(project.widgets[1].pos, pos2(150.0, 200.0));
    }

    /// The grognon fixtures are flat: every widget is placed by rect from the corner of the
    /// canvas, as the canvas always did.
    #[test]
    fn the_grognon_fixtures_keep_their_flat_layout() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/grognon");
        let mut checked = 0;
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let mut project = Project::load(&path).unwrap();
            assert!(
                project.widgets.iter().all(|w| w.parent.is_none()),
                "{path:?}"
            );
            let widgets = project.widgets.clone();
            let mut selected = Vec::new();
            let frame = Run::new().settle(&mut project, &mut selected);
            let origin = frame.origin();
            // Drawing changes nothing in a project, not even its props.
            assert_eq!(project.widgets, widgets, "{path:?}");
            assert_eq!(frame.output.drawn.len(), widgets.len(), "{path:?}");
            for w in &widgets {
                assert_eq!(
                    frame.rect(w.id.get()),
                    Rect::from_min_size(origin + w.pos.to_vec2(), w.size),
                    "{path:?}: widget {} ({:?})",
                    w.id,
                    w.kind
                );
                checked += 1;
            }
        }
        assert!(checked > 400, "the fixtures were read: {checked} widgets");
    }

    /// A project and the rects it would be drawn in, for the pure drop resolution:
    /// 1 Group by x/y (0, 0)-(400, 300) > [2 Horizontal (20, 40)-(220, 80) > [3, 4, 5 Labels, 60
    /// wide, 10 apart], 6 Vertical (240, 40)-(340, 110) > [7, 8 Buttons, 30 high, 10 apart],
    /// 9 Group by x/y (20, 100)-(200, 250) > 10 Label]; 11 Label (500, 50); 12 Grid (0, 400)-
    /// (130, 500) > [13, 14, 15 Labels in two columns].
    fn drop_project() -> (Project, HashMap<WidgetId, Rect>) {
        let mut b = Builder::new(DockArea::Free);
        let mut rects: Vec<(u64, Rect)> = Vec::new();
        let mut add = |kind: WidgetKind, parent: Option<u64>, rect: Rect| {
            let id = b.widgets.len() as u64 + 1;
            let mut w = widget(
                id,
                kind,
                "",
                (rect.min.x, rect.min.y),
                (rect.width(), rect.height()),
                parent,
            );
            w.props.flow = false;
            b.widgets.push(w);
            rects.push((id, rect));
        };
        let r = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
        add(WidgetKind::Group, None, r(0.0, 0.0, 400.0, 300.0));
        add(WidgetKind::Horizontal, Some(1), r(20.0, 40.0, 220.0, 80.0));
        add(WidgetKind::Label, Some(2), r(20.0, 40.0, 80.0, 80.0));
        add(WidgetKind::Label, Some(2), r(90.0, 40.0, 150.0, 80.0));
        add(WidgetKind::Label, Some(2), r(160.0, 40.0, 220.0, 80.0));
        add(WidgetKind::Vertical, Some(1), r(240.0, 40.0, 340.0, 110.0));
        add(WidgetKind::Button, Some(6), r(240.0, 40.0, 340.0, 70.0));
        add(WidgetKind::Button, Some(6), r(240.0, 80.0, 340.0, 110.0));
        add(WidgetKind::Group, Some(1), r(20.0, 100.0, 200.0, 250.0));
        add(WidgetKind::Label, Some(9), r(30.0, 120.0, 90.0, 140.0));
        add(WidgetKind::Label, None, r(500.0, 50.0, 560.0, 70.0));
        add(WidgetKind::Grid, None, r(0.0, 400.0, 130.0, 500.0));
        add(WidgetKind::Label, Some(12), r(0.0, 400.0, 60.0, 430.0));
        add(WidgetKind::Label, Some(12), r(70.0, 400.0, 130.0, 430.0));
        add(WidgetKind::Label, Some(12), r(0.0, 440.0, 60.0, 470.0));
        let drawn = rects
            .into_iter()
            .map(|(id, rect)| (WidgetId::new(id), rect))
            .collect();
        (
            Project {
                widgets: b.widgets,
                ..Project::default()
            },
            drawn,
        )
    }

    fn resolve(dragged: Option<u64>, at: (f32, f32)) -> Option<DropTarget> {
        let (project, drawn) = drop_project();
        resolve_drop(
            &project,
            &drawn,
            dragged.map(WidgetId::new),
            pos2(at.0, at.1),
        )
    }

    fn container_and_slot(dragged: Option<u64>, at: (f32, f32)) -> Option<(u64, Option<usize>)> {
        resolve(dragged, at).map(|t| (t.container.get(), t.slot))
    }

    #[test]
    fn the_deepest_container_under_the_pointer_takes_the_drop() {
        // Over the Group 1 only, over its nested Group 9, over the Horizontal 2 inside it.
        assert_eq!(container_and_slot(None, (300.0, 200.0)), Some((1, None)));
        assert_eq!(container_and_slot(None, (150.0, 200.0)), Some((9, None)));
        assert!(matches!(
            container_and_slot(None, (100.0, 60.0)),
            Some((2, Some(_)))
        ));
        // A leaf is no container: over the Label 10 the Group 9 takes it.
        assert_eq!(container_and_slot(None, (50.0, 130.0)), Some((9, None)));
        // Outside every container: none (the Label 11 is no container either).
        assert_eq!(container_and_slot(None, (520.0, 60.0)), None);
        assert_eq!(container_and_slot(None, (700.0, 700.0)), None);
        // The rect of a container is closed on neither a miss nor the highlight: it is the rect.
        assert_eq!(
            resolve(None, (300.0, 200.0)).unwrap().rect,
            drop_project().1[&WidgetId::new(1)]
        );
    }

    #[test]
    fn the_dragged_widget_and_everything_nested_in_it_are_not_targets() {
        // Dragging the Group 9: over itself the Group 1 takes the drop, not the Group 9 or the
        // Label in it.
        assert_eq!(container_and_slot(Some(9), (150.0, 200.0)), Some((1, None)));
        // Dragging the Group 1 (the whole tree): nothing is a target but the Grid, which it
        // does not hold.
        assert_eq!(container_and_slot(Some(1), (150.0, 200.0)), None);
        assert_eq!(container_and_slot(Some(1), (100.0, 60.0)), None);
        assert!(matches!(
            container_and_slot(Some(1), (60.0, 410.0)),
            Some((12, Some(_)))
        ));
        // A widget dropped on its own container keeps that container as the target.
        assert_eq!(
            container_and_slot(Some(10), (150.0, 200.0)),
            Some((9, None))
        );
    }

    #[test]
    fn a_flow_container_gives_the_slot_nearest_the_pointer_and_a_line_there() {
        // The Horizontal 2 holds the Labels 3, 4, 5 at x 20-80, 90-150 and 160-220, y 40-80. A new
        // widget (from the palette) goes where the pointer is: before the middle of a Label is
        // before it, after the middle is after it.
        let slots = |xs: &[f32], y: f32| -> Vec<usize> {
            xs.iter()
                .map(|&x| resolve(None, (x, y)).unwrap().slot.unwrap())
                .collect()
        };
        assert_eq!(
            slots(&[25.0, 70.0, 95.0, 140.0, 165.0, 215.0], 60.0),
            vec![0, 1, 1, 2, 2, 3]
        );
        // Above and below the row: still the nearest Label, and the side by the row: above is
        // before, below is after.
        assert_eq!(slots(&[70.0], 45.0), vec![1]);
        let target = resolve(None, (95.0, 60.0)).unwrap();
        assert_eq!(target.container.get(), 2);
        // The line is vertical, in the gap before the Label 4, the height of the Label.
        let line = target.line.unwrap();
        assert_eq!(line, [pos2(88.0, 40.0), pos2(88.0, 80.0)]);
        let after_last = resolve(None, (215.0, 60.0)).unwrap();
        assert_eq!(
            after_last.line.unwrap(),
            [pos2(222.0, 40.0), pos2(222.0, 80.0)]
        );
        // The slot is as far as the Horizontal reaches: beyond its right edge is the Group 1.
        assert_eq!(container_and_slot(None, (230.0, 60.0)), Some((1, None)));

        // A Vertical goes by the height.
        let target = resolve(None, (300.0, 100.0)).unwrap();
        assert_eq!((target.container.get(), target.slot), (6, Some(2)));
        assert_eq!(
            target.line.unwrap(),
            [pos2(240.0, 112.0), pos2(340.0, 112.0)]
        );
        assert_eq!(container_and_slot(None, (300.0, 45.0)), Some((6, Some(0))));
        assert_eq!(
            resolve(None, (300.0, 45.0)).unwrap().line.unwrap(),
            [pos2(240.0, 38.0), pos2(340.0, 38.0)]
        );
    }

    #[test]
    fn the_slot_does_not_count_the_dragged_widget_and_over_itself_it_stays() {
        // Dragging the Label 3 (the first of the Horizontal) over the right half of the Label 4:
        // without itself the children are [4, 5], so "after 4" is slot 1.
        assert_eq!(
            container_and_slot(Some(3), (140.0, 60.0)),
            Some((2, Some(1)))
        );
        // Over the left half of the Label 4: slot 0, which is where it is, still shown.
        assert_eq!(
            container_and_slot(Some(3), (95.0, 60.0)),
            Some((2, Some(0)))
        );
        // Over its own rect it keeps its place, with no line: the Label 4 is child number 1.
        let target = resolve(Some(4), (120.0, 60.0)).unwrap();
        assert_eq!(
            (target.container.get(), target.slot, target.line),
            (2, Some(1), None)
        );
        // A widget of another container goes between the children; the Button 7 dragged into the
        // Horizontal, right of the last Label.
        assert_eq!(
            container_and_slot(Some(7), (215.0, 60.0)),
            Some((2, Some(3)))
        );
        // The only child of a flow, dragged over empty room of the container, goes first.
        let (mut project, drawn) = drop_project();
        project
            .widgets
            .retain(|w| w.id.get() != 14 && w.id.get() != 15);
        let target = resolve_drop(
            &project,
            &drawn,
            Some(WidgetId::new(13)),
            pos2(120.0, 480.0),
        );
        assert_eq!(
            target.map(|t| (t.container.get(), t.slot)),
            Some((12, Some(0)))
        );
    }

    #[test]
    fn an_empty_flow_container_takes_the_widget_at_its_start() {
        let (mut project, drawn) = drop_project();
        project
            .widgets
            .retain(|w| w.parent != Some(WidgetId::new(12)));
        let target = resolve_drop(&project, &drawn, None, pos2(60.0, 450.0)).unwrap();
        assert_eq!((target.container.get(), target.slot), (12, Some(0)));
        // A line at the left edge of a row, the height of the container.
        assert_eq!(target.line.unwrap(), [pos2(2.0, 400.0), pos2(2.0, 500.0)]);
    }

    #[test]
    fn a_grid_goes_by_rows_and_then_by_the_middle_of_the_cell() {
        // The Grid 12: Labels 13, 14 in the first row, 15 in the second.
        let slot = |at: (f32, f32)| container_and_slot(None, at).unwrap().1.unwrap();
        assert_eq!(slot((10.0, 415.0)), 0);
        assert_eq!(slot((50.0, 415.0)), 1);
        assert_eq!(slot((120.0, 415.0)), 2);
        // Between the rows, near the first: below the Label 13 is after it, above the Label 15
        // is before it.
        assert_eq!(slot((30.0, 433.0)), 1);
        assert_eq!(slot((20.0, 438.0)), 2);
        // Right of the Label 15: after it.
        assert_eq!(slot((100.0, 455.0)), 3);
    }

    #[test]
    fn a_reversed_row_and_a_horizontal_group_in_a_flow_read_in_their_own_direction() {
        let (mut project, drawn) = drop_project();
        // The Horizontal 2 as a right-to-left row: the list order runs right to left, so before
        // the Label 3 is on its right.
        project.widgets[1].kind = WidgetKind::RightToLeft;
        let go = |project: &Project, at: (f32, f32)| {
            resolve_drop(project, &drawn, None, pos2(at.0, at.1)).unwrap()
        };
        assert_eq!(go(&project, (25.0, 60.0)).slot, Some(1));
        assert_eq!(go(&project, (75.0, 60.0)).slot, Some(0));
        assert_eq!(go(&project, (25.0, 60.0)).line.unwrap()[0].x, 18.0);
        // A Group with `flow` is a column, a horizontal one a row.
        let mut group = project.widgets[8].clone();
        group.props.flow = true;
        assert_eq!(flow_axis(&group), FlowAxis::Vertical);
        group.props.horizontal = true;
        assert_eq!(flow_axis(&group), FlowAxis::Horizontal);
        group.kind = WidgetKind::ScrollBox;
        assert_eq!(flow_axis(&group), FlowAxis::Vertical);
    }

    #[test]
    fn a_floating_window_in_a_flow_counts_in_the_order_but_is_not_a_neighbour() {
        let (mut project, mut drawn) = drop_project();
        // The Label 4 becomes a Window, which floats away from the row.
        project.widgets[3].kind = WidgetKind::Window;
        drawn.insert(
            WidgetId::new(4),
            Rect::from_min_max(pos2(500.0, 500.0), pos2(600.0, 600.0)),
        );
        // Nearest to the pointer over the gap are Labels 3 and 5; the slot counts the Window.
        let target = resolve_drop(&project, &drawn, None, pos2(120.0, 60.0)).unwrap();
        assert!(matches!(target.slot, Some(1 | 2)), "{target:?}");
        let target = resolve_drop(&project, &drawn, None, pos2(215.0, 60.0)).unwrap();
        assert_eq!(target.slot, Some(3));
    }

    #[test]
    fn a_flow_child_on_its_own_strips_stays_in_its_container_at_its_slot() {
        // The Label 3 is the first child of the root Horizontal 2, whose rect hugs the Labels:
        // the strip above it (y 34 to 40) and the one below it lie outside the Horizontal. A
        // drop there leaves it where it is: container 2, slot 0, no line.
        for at in [(50.0, 37.0), (50.0, 34.5), (50.0, 85.0), (17.0, 60.0)] {
            let target = resolve(Some(3), at).unwrap_or_else(|| panic!("no target at {at:?}"));
            assert_eq!(
                (target.container.get(), target.slot),
                (2, Some(0)),
                "{at:?}"
            );
            assert_eq!(target.line, None, "{at:?}");
            assert_eq!(target.rect, drop_project().1[&WidgetId::new(2)]);
        }
        // The slot is its own: the Labels 5 and 4 on their strips are slots 2 and 1.
        assert_eq!(
            container_and_slot(Some(5), (190.0, 37.0)),
            Some((2, Some(2)))
        );
        assert_eq!(
            container_and_slot(Some(4), (95.0, 37.0)),
            Some((2, Some(1)))
        );
        // Past the strip the pointer is just somewhere: over the Group 1, which is no flow.
        assert_eq!(container_and_slot(Some(3), (50.0, 33.0)), Some((1, None)));
        // A widget that is not a child in a flow has no strips of this kind: the Group 9 (placed
        // by x/y) follows the pointer, and the Label 10 in it is no flow child either.
        assert_eq!(container_and_slot(Some(10), (60.0, 117.0)), Some((9, None)));
    }

    #[test]
    fn a_child_of_a_horizontal_group_in_a_flow_is_not_swapped_by_its_own_strip() {
        let (mut project, mut drawn) = drop_project();
        // The Group 9 holds its children in a row: the Labels 10 and 16.
        project.widgets[8].props.flow = true;
        project.widgets[8].props.horizontal = true;
        let mut label = widget(
            16,
            WidgetKind::Label,
            "",
            (100.0, 120.0),
            (60.0, 20.0),
            Some(9),
        );
        label.props.flow = false;
        project.widgets.push(label);
        drawn.insert(
            WidgetId::new(16),
            Rect::from_min_max(pos2(100.0, 120.0), pos2(160.0, 140.0)),
        );
        // On the strip above the Label 16 the pointer is above the row: without the rule it
        // would be "before the Label 10".
        let at = pos2(130.0, 117.0);
        let target = resolve_drop(&project, &drawn, Some(WidgetId::new(16)), at).unwrap();
        assert_eq!((target.container.get(), target.slot), (9, Some(1)));
        let target = resolve_drop(&project, &drawn, Some(WidgetId::new(10)), pos2(60.0, 117.0));
        assert_eq!(
            target.map(|t| (t.container.get(), t.slot)),
            Some((9, Some(0)))
        );
        // Away from its strips the pointer decides: above the row, before the Label 10.
        let target = resolve_drop(
            &project,
            &drawn,
            Some(WidgetId::new(16)),
            pos2(130.0, 108.0),
        );
        assert_eq!(
            target.map(|t| (t.container.get(), t.slot)),
            Some((9, Some(0)))
        );
    }

    #[test]
    fn a_container_in_a_flow_released_in_its_grab_zone_stays_put() {
        let (mut project, drawn) = drop_project();
        project.widgets[8].props.flow = true;
        let id = WidgetId::new(10);
        let own = drawn[&id];
        // Outside its rect and a strip around it, but inside the zone its strips cover.
        let at = pos2(own.center().x, own.min.y - STRIP_WIDTH - 3.0);
        let zone = own.expand(2.0 * STRIP_WIDTH);
        let target = resolve_drop_in_zone(&project, &drawn, Some(id), at, Some(zone)).unwrap();
        assert_eq!((target.container.get(), target.slot), (9, Some(0)));
    }

    /// Two Buttons side by side and a Group holding two Buttons, for the box selection:
    /// 1 at (100, 100) and 2 at (300, 100), 120 × 40; the Group 3 at (100, 300), 400 × 200, with
    /// 4 at (150, 360) and 5 at (300, 360), 100 × 30.
    fn box_project() -> Project {
        use WidgetKind::*;
        let mut b = Builder::new(DockArea::Free);
        b.add(Button, "One", (100.0, 100.0), (120.0, 40.0), None);
        b.add(Button, "Two", (300.0, 100.0), (120.0, 40.0), None);
        let group = b.add(Group, "Grp", (100.0, 300.0), (400.0, 200.0), None);
        b.add(Button, "Four", (150.0, 360.0), (100.0, 30.0), Some(group));
        b.add(Button, "Five", (300.0, 360.0), (100.0, 30.0), Some(group));
        b.project()
    }

    /// The ids of `selected`, for the assertions.
    fn ids(selected: &[WidgetId]) -> Vec<u64> {
        selected.iter().map(|id| id.get()).collect()
    }

    /// Drags a box on the canvas of `box_project` from `from` to `to` (canvas coordinates) with
    /// `modifiers` held, the selection starting as `selected`: the selection after the release.
    fn box_drag(
        from: (f32, f32),
        to: (f32, f32),
        modifiers: egui::Modifiers,
        selected: &[u64],
    ) -> Vec<u64> {
        let mut project = box_project();
        let mut selected: Vec<WidgetId> = selected.iter().map(|&id| WidgetId::new(id)).collect();
        let mut run = Run::new();
        let origin = run.settle(&mut project, &mut selected).origin();
        run.modifiers = modifiers;
        run.drag(
            &mut project,
            &mut selected,
            origin + vec2(from.0, from.1),
            origin + vec2(to.0, to.1),
        );
        ids(&selected)
    }

    #[test]
    fn box_selection_takes_the_widgets_wholly_inside_or_with_touching_every_one_it_meets() {
        let project = box_project();
        let drawn: HashMap<WidgetId, Rect> = project
            .widgets
            .iter()
            .map(|w| (w.id, Rect::from_min_size(w.pos, w.size)))
            .collect();
        let rect = Rect::from_min_max(pos2(80.0, 80.0), pos2(320.0, 400.0));
        // Inside: 1 and the child 4; 2, the Group and 5 stick out.
        assert_eq!(
            ids(&box_selection(&project, &drawn, rect, false, None)),
            vec![1, 4]
        );
        // Touching: every widget the box meets, in list order.
        assert_eq!(
            ids(&box_selection(&project, &drawn, rect, true, None)),
            vec![1, 2, 3, 4, 5]
        );
        // Added to a base, which keeps its order and is not repeated.
        let base = [WidgetId::new(5), WidgetId::new(1)];
        assert_eq!(
            ids(&box_selection(&project, &drawn, rect, false, Some(&base))),
            vec![5, 1, 4]
        );
        // A widget that was not drawn is never in the box.
        let mut partial = drawn.clone();
        partial.remove(&WidgetId::new(1));
        partial.insert(WidgetId::new(4), Rect::NOTHING);
        assert_eq!(
            ids(&box_selection(&project, &partial, rect, true, None)),
            vec![2, 3, 5]
        );
    }

    #[test]
    fn a_box_dragged_on_empty_canvas_selects_the_widgets_inside_it() {
        let none = egui::Modifiers::default();
        // Around the first Button, from either corner.
        assert_eq!(box_drag((80.0, 80.0), (240.0, 160.0), none, &[2]), vec![1]);
        assert_eq!(box_drag((240.0, 160.0), (80.0, 80.0), none, &[]), vec![1]);
        // Over both Buttons but cutting them: none is wholly inside.
        assert_eq!(
            box_drag((80.0, 80.0), (440.0, 120.0), none, &[1]),
            Vec::<u64>::new()
        );
        // From the background of the Group: its children, not the Group.
        assert_eq!(
            box_drag((480.0, 340.0), (130.0, 410.0), none, &[]),
            vec![4, 5]
        );
    }

    #[test]
    fn with_alt_the_box_selects_every_widget_it_touches() {
        let alt = egui::Modifiers {
            alt: true,
            ..Default::default()
        };
        assert_eq!(box_drag((80.0, 80.0), (320.0, 120.0), alt, &[]), vec![1, 2]);
        // Into the Group: the Group and the child it reaches.
        assert_eq!(
            box_drag((80.0, 250.0), (200.0, 370.0), alt, &[]),
            vec![3, 4]
        );
    }

    #[test]
    fn with_shift_the_box_adds_to_the_selection_present_at_the_start() {
        let shift = egui::Modifiers {
            shift: true,
            ..Default::default()
        };
        assert_eq!(
            box_drag((80.0, 80.0), (240.0, 160.0), shift, &[5, 2]),
            vec![5, 2, 1]
        );
        // Without Shift the box replaces it.
        let none = egui::Modifiers::default();
        assert_eq!(
            box_drag((80.0, 80.0), (240.0, 160.0), none, &[5, 2]),
            vec![1]
        );
    }

    #[test]
    fn the_box_is_painted_and_selects_live_during_the_drag() {
        let mut project = box_project();
        let mut selected = Vec::new();
        let mut run = Run::new();
        let origin = run.settle(&mut project, &mut selected).origin();
        let (from, to) = (origin + vec2(80.0, 80.0), origin + vec2(240.0, 160.0));
        let button = |pressed, at| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run.frame(&mut project, &mut selected, vec![Event::PointerMoved(from)]);
        run.frame(&mut project, &mut selected, vec![button(true, from)]);
        let frame = run.frame(&mut project, &mut selected, vec![Event::PointerMoved(to)]);
        assert_eq!(ids(&selected), vec![1], "live");
        assert_eq!(
            frame.rects_of(BOX_SELECT, false),
            vec![Rect::from_two_pos(from, to)],
            "the outline of the box"
        );
        let frame = run.frame(&mut project, &mut selected, vec![button(false, to)]);
        assert_eq!(ids(&selected), vec![1]);
        assert!(
            frame.rects_of(BOX_SELECT, false).is_empty(),
            "gone on release"
        );
        // Nothing moved.
        assert_eq!(project.widgets[0].pos, pos2(100.0, 100.0));
    }

    #[test]
    fn a_click_on_empty_canvas_clears_the_selection_unless_shift_is_held() {
        let click = |modifiers| {
            let mut project = box_project();
            let mut selected = vec![WidgetId::new(1), WidgetId::new(4)];
            let mut run = Run::new();
            let origin = run.settle(&mut project, &mut selected).origin();
            run.modifiers = modifiers;
            let at = origin + vec2(600.0, 50.0);
            run.drag(&mut project, &mut selected, at, at);
            ids(&selected)
        };
        assert_eq!(click(egui::Modifiers::default()), Vec::<u64>::new());
        let shift = egui::Modifiers {
            shift: true,
            ..Default::default()
        };
        assert_eq!(click(shift), vec![1, 4]);
    }

    #[test]
    fn a_drag_on_a_strip_moves_the_widget_and_draws_no_box() {
        let mut project = box_project();
        let mut selected = Vec::new();
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        let at = strip_point(frame.rect(2));
        run.drag(&mut project, &mut selected, at, at + vec2(-200.0, 100.0));
        assert_ne!(project.widgets[1].pos, pos2(300.0, 100.0), "moved");
        assert_eq!(
            ids(&selected),
            Vec::<u64>::new(),
            "no box selected anything"
        );
    }

    #[test]
    fn a_box_in_a_dock_panel_selects_its_widgets() {
        use WidgetKind::*;
        let mut b = Builder::new(DockArea::Left);
        b.add(Button, "L", (20.0, 40.0), (80.0, 30.0), None);
        let mut project = b.project();
        project.panel_left_enabled = true;
        let mut selected = Vec::new();
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        let origin = frame.output.areas.left.expect("the left panel").origin;
        run.drag(
            &mut project,
            &mut selected,
            origin + vec2(10.0, 20.0),
            origin + vec2(110.0, 90.0),
        );
        assert_eq!(ids(&selected), vec![1]);
    }

    #[test]
    fn preview_mode_has_no_box_selection() {
        let mut project = box_project();
        let mut selected = vec![WidgetId::new(2)];
        let mut run = Run::new();
        run.options.edit_mode = false;
        let origin = run.settle(&mut project, &mut selected).origin();
        run.drag(
            &mut project,
            &mut selected,
            origin + vec2(80.0, 80.0),
            origin + vec2(240.0, 160.0),
        );
        assert_eq!(ids(&selected), vec![2], "a drag selects nothing");
        let at = origin + vec2(600.0, 50.0);
        run.drag(&mut project, &mut selected, at, at);
        assert_eq!(ids(&selected), vec![2], "a click clears nothing");
    }

    /// Filled widgets (Placeholders) as roots and in every container kind that places its
    /// children by x/y, a filled Group holding a filled child among them. Ids: 1 a root filling
    /// the width, 2 one filling the height, 3 a Group with 4, 5 a filled Group with 6, 7 a
    /// CollapsingHeader with 8, 9 a ScrollBox with 10, 11 a Window with 12, 13 a root filling both.
    fn fill_project() -> Project {
        use WidgetKind::*;
        let mut b = Builder::new(DockArea::Free);
        let filled = |b: &mut Builder, pos, parent, width: bool, height: bool| {
            let id = b.add(Placeholder, "F", pos, (50.0, 20.0), parent);
            b.get(id).props.fill_width = width;
            b.get(id).props.fill_height = height;
            id
        };
        filled(&mut b, (50.0, 40.0), None, true, false);
        filled(&mut b, (20.0, 900.0), None, false, true);
        let group = b.add(Group, "Grp", (100.0, 100.0), (300.0, 200.0), None);
        filled(&mut b, (120.0, 130.0), Some(group), true, false);
        let wide = b.add(Group, "Wide", (100.0, 400.0), (300.0, 200.0), None);
        b.get(wide).props.fill_width = true;
        filled(&mut b, (120.0, 430.0), Some(wide), true, true);
        let header = b.add(
            CollapsingHeader,
            "Hdr",
            (450.0, 100.0),
            (250.0, 150.0),
            None,
        );
        b.get(header).props.checked = true;
        filled(&mut b, (480.0, 140.0), Some(header), true, false);
        let scroll = b.add(ScrollBox, "Scr", (450.0, 300.0), (250.0, 100.0), None);
        filled(&mut b, (460.0, 310.0), Some(scroll), true, false);
        let window = b.add(Window, "Win", (450.0, 650.0), (280.0, 200.0), None);
        filled(&mut b, (470.0, 710.0), Some(window), true, false);
        filled(&mut b, (800.0, 1000.0), None, true, true);
        b.project()
    }

    #[test]
    fn a_filled_widget_reaches_the_far_edge_of_the_content_of_its_parent() {
        let mut project = fill_project();
        assert_eq!(project.parent_problems(), vec![]);
        let mut selected = Vec::new();
        let frame = Run::new().settle(&mut project, &mut selected);
        let origin = frame.origin();
        let canvas = project.canvas_size;
        // From its own x/y to the right edge or the bottom of the Canvas.
        assert_eq!(
            frame.rect(1),
            Rect::from_min_size(origin + vec2(50.0, 40.0), vec2(canvas.x - 50.0, 20.0))
        );
        assert_eq!(
            frame.rect(2),
            Rect::from_min_size(origin + vec2(20.0, 900.0), vec2(50.0, canvas.y - 900.0))
        );
        assert_eq!(frame.rect(13).max, origin + canvas);
        // To the inner edge of the frame of a Group: 7 points of margin and stroke.
        assert_eq!(frame.rect(4).max.x, origin.x + 100.0 + 300.0 - 7.0);
        // A filled Group stretches, and its filled child follows it, both ways.
        assert_eq!(frame.rect(5).max.x, origin.x + canvas.x);
        assert_eq!(
            frame.rect(6).max,
            origin + vec2(canvas.x - 7.0, 400.0 + 200.0 - 7.0)
        );
        // The body of a header reaches its edge; a scroll box keeps its 4 points of slack.
        assert_eq!(frame.rect(8).max.x, origin.x + 450.0 + 250.0);
        assert_eq!(frame.rect(10).max.x, origin.x + 450.0 + 250.0 - 4.0);
        assert_eq!(frame.rect(12).max.x, origin.x + 450.0 + 280.0 - 7.0);
        // The canvas draws every widget where the project says (the layout warnings and Fit to
        // parent read the same rects).
        let rects = project.effective_rects(|area| project.canvas_room(area));
        for (w, rect) in project.widgets.iter().zip(rects) {
            assert_eq!(
                frame.rect(w.id.get()),
                rect.translate(origin.to_vec2()),
                "{}",
                w.id
            );
        }
        // The stored sizes are kept: Fill only changes how the widget is drawn.
        assert_eq!(project.widgets[0].size, vec2(50.0, 20.0));
    }

    #[test]
    fn a_filled_root_of_a_dock_panel_reaches_the_edge_of_the_panel() {
        let mut b = Builder::new(DockArea::Left);
        let id = b.add(
            WidgetKind::Placeholder,
            "F",
            (10.0, 30.0),
            (50.0, 20.0),
            None,
        );
        b.get(id).props.fill_width = true;
        b.get(id).props.fill_height = true;
        let mut project = b.project();
        project.panel_left_enabled = true;
        let mut selected = Vec::new();
        let frame = Run::new().settle(&mut project, &mut selected);
        let left = frame.output.areas.left.expect("the left panel");
        assert!(left.room.x > 50.0 && left.room.y > 500.0, "{left:?}");
        assert_eq!(
            frame.rect(id),
            Rect::from_min_max(left.origin + vec2(10.0, 30.0), left.origin + left.room)
        );
        assert!(left.rect.contains_rect(frame.rect(id)), "{left:?}");
    }

    #[test]
    fn a_filled_widget_in_a_flow_takes_the_room_left() {
        use WidgetKind::*;
        let mut b = Builder::new(DockArea::Free);
        let column = b.add(Vertical, "column", (50.0, 50.0), (300.0, 200.0), None);
        let wide = b.add(Button, "wide", (0.0, 0.0), (80.0, 30.0), Some(column));
        b.get(wide).props.fill_width = true;
        let row = b.add(Horizontal, "row", (50.0, 300.0), (400.0, 40.0), None);
        let first = b.add(Label, "first", (0.0, 0.0), (100.0, 24.0), Some(row));
        let rest = b.add(Button, "rest", (0.0, 0.0), (80.0, 30.0), Some(row));
        b.get(rest).props.fill_width = true;
        let mut project = b.project();
        let mut selected = Vec::new();
        let frame = Run::new().settle(&mut project, &mut selected);
        let origin = frame.origin();
        // The whole width of the column, at the height of the widget.
        let wide = frame.rect(wide);
        assert_eq!(wide.min.x, origin.x + 50.0);
        assert_eq!(wide.width(), 300.0);
        assert_eq!(wide.height(), 30.0);
        // What the row has left after the label, to its right edge.
        let (first, rest) = (frame.rect(first), frame.rect(rest));
        assert!(rest.min.x > first.max.x, "{first:?} {rest:?}");
        assert!((rest.max.x - (origin.x + 450.0)).abs() < 0.5, "{rest:?}");
    }

    #[test]
    fn the_resize_handles_of_a_filled_axis_are_hidden() {
        let button = |fill_width: bool, fill_height: bool| {
            let mut w = widget(
                1,
                WidgetKind::Button,
                "Go",
                (96.0, 96.0),
                (120.0, 40.0),
                None,
            );
            w.props.fill_width = fill_width;
            w.props.fill_height = fill_height;
            w.props.keep_aspect = true;
            Project {
                widgets: vec![w],
                ..Project::default()
            }
        };
        let mut selected = vec![WidgetId::new(1)];
        let mut run = Run::new();
        // The handles drawn around the widget, and how many handles were drawn.
        let handles = |run: &mut Run, project: &mut Project, selected: &mut Vec<WidgetId>| {
            let frame = run.settle(project, selected);
            let drawn = frame.rects_of(RESIZE_HANDLE, true);
            let found: Vec<ResizeHandle> = ResizeHandle::ALL
                .into_iter()
                .filter(|h| drawn.iter().any(|r| r.contains(h.center(frame.rect(1)))))
                .collect();
            (found, drawn.len())
        };
        let mut project = button(false, false);
        assert_eq!(handles(&mut run, &mut project, &mut selected).1, 8);
        let mut project = button(true, false);
        assert_eq!(
            handles(&mut run, &mut project, &mut selected),
            (vec![ResizeHandle::Top, ResizeHandle::Bottom], 2)
        );
        let mut project = button(false, true);
        assert_eq!(
            handles(&mut run, &mut project, &mut selected),
            (vec![ResizeHandle::Right, ResizeHandle::Left], 2)
        );
        let mut project = button(true, true);
        assert_eq!(handles(&mut run, &mut project, &mut selected).1, 0);
        // The bottom handle of a widget filling the width changes the height alone, even with
        // keep_aspect: the ratio cannot be kept against the parent.
        let mut project = button(true, false);
        let frame = run.settle(&mut project, &mut selected);
        let at = ResizeHandle::Bottom.center(frame.rect(1));
        run.drag(&mut project, &mut selected, at, at + vec2(0.0, 24.0));
        assert_eq!(project.widgets[0].pos, pos2(96.0, 96.0));
        assert_eq!(project.widgets[0].size, vec2(120.0, 64.0));
    }

    /// Two right-to-left rows holding one label each: "HI" in a row that fills the width from
    /// x = 50, "IH" in a row 100 wide at the same x. A label in a right-to-left row ends at the
    /// right edge of the row, and both texts are as wide, so the distance between them is how
    /// much wider the filled row is: the room of the area less 150. The `fill` probe of
    /// `tests/codegen_layout.rs` runs the generated code of the same rows on a window wider than
    /// the Canvas.
    fn filled_rows() -> Project {
        use WidgetKind::*;
        let mut b = Builder::new(DockArea::Free);
        let filled = b.add(RightToLeft, "filled", (50.0, 100.0), (100.0, 30.0), None);
        b.get(filled).props.fill_width = true;
        b.add(Label, "HI", (0.0, 0.0), (40.0, 24.0), Some(filled));
        let fixed = b.add(RightToLeft, "fixed", (50.0, 200.0), (100.0, 30.0), None);
        b.add(Label, "IH", (0.0, 0.0), (40.0, 24.0), Some(fixed));
        b.project()
    }

    #[test]
    fn a_filled_row_ends_at_the_canvas_edge_as_the_generated_one_ends_at_the_window() {
        let mut project = filled_rows();
        let mut selected = Vec::new();
        let frame = Run::new().settle(&mut project, &mut selected);
        let gap = frame.at("HI").x - frame.at("IH").x;
        assert!(
            (gap - (project.canvas_size.x - 150.0)).abs() <= 1.0,
            "the filled row ends {gap} points right of the fixed one"
        );
    }

    #[test]
    fn a_filled_widget_is_kept_inside_by_its_drawn_size_when_it_is_moved() {
        // Filling the width from x = 648 on a 700 wide canvas, the Button is drawn 52 wide; with
        // its stored width of 120 a vertical drag would push it back to x = 580. (On the grid of
        // 8, so that snapping changes nothing.)
        let mut w = widget(
            1,
            WidgetKind::Button,
            "Go",
            (648.0, 96.0),
            (120.0, 30.0),
            None,
        );
        w.props.fill_width = true;
        let mut project = Project {
            widgets: vec![w],
            ..Project::default()
        };
        let mut selected = Vec::new();
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        let rect = frame.rect(1);
        assert_eq!(rect.width(), project.canvas_size.x - 648.0);
        let top = pos2(rect.center().x, rect.min.y - 3.0);
        run.drag(&mut project, &mut selected, top, top + vec2(0.0, 48.0));
        assert_eq!(project.widgets[0].pos, pos2(648.0, 144.0));
        assert_eq!(project.widgets[0].size, vec2(120.0, 30.0));
    }

    /// A filled right-to-left row with the label "FG", placed by x/y in a Group 300 wide that is
    /// itself the child of a Vertical 600 wide, and the fixed row "IH" of [`filled_rows`]. The
    /// filled row ends at the content edge of the Group as drawn (50 + 300 - 7), not at the edge
    /// of the Vertical. The `fill` probe of `tests/codegen_layout.rs` runs the same case.
    fn filled_row_in_a_group_in_a_flow() -> Project {
        use WidgetKind::*;
        let mut b = Builder::new(DockArea::Free);
        let fixed = b.add(RightToLeft, "fixed", (50.0, 200.0), (100.0, 30.0), None);
        b.add(Label, "IH", (0.0, 0.0), (40.0, 24.0), Some(fixed));
        let column = b.add(Vertical, "column", (50.0, 300.0), (600.0, 200.0), None);
        let group = b.add(Group, "Grp", (0.0, 0.0), (300.0, 120.0), Some(column));
        b.get(group).props.flow = false;
        let row = b.add(RightToLeft, "row", (10.0, 50.0), (100.0, 30.0), Some(group));
        b.get(row).props.fill_width = true;
        b.add(Label, "FG", (0.0, 0.0), (40.0, 24.0), Some(row));
        b.project()
    }

    #[test]
    fn a_filled_child_of_a_container_in_a_flow_ends_at_the_content_edge_of_the_container() {
        let mut project = filled_row_in_a_group_in_a_flow();
        assert_eq!(project.parent_problems(), vec![]);
        let mut selected = Vec::new();
        let frame = Run::new().settle(&mut project, &mut selected);
        let gap = frame.at("FG").x - frame.at("IH").x;
        assert!(
            (gap - (343.0 - 150.0)).abs() <= 1.0,
            "the filled row ends {gap} points right of the fixed one"
        );
    }

    /// Ctrl held: egui's `command` (Cmd on macOS).
    fn ctrl() -> egui::Modifiers {
        egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        }
    }

    fn shift() -> egui::Modifiers {
        egui::Modifiers {
            shift: true,
            ..Default::default()
        }
    }

    /// Leaves whose own reaction to a click shows: 1 a Checkbox at (100, 100), 160 × 28; 2 a
    /// Button at (300, 100), 120 × 40; 3 a TextEdit at (100, 200), 160 × 24; 4 a Button with
    /// `lock_position` at (300, 200), 120 × 40.
    fn body_project() -> Project {
        use WidgetKind::*;
        let mut b = Builder::new(DockArea::Free);
        b.add(Checkbox, "Check", (100.0, 100.0), (160.0, 28.0), None);
        b.add(Button, "Go", (300.0, 100.0), (120.0, 40.0), None);
        b.add(TextEdit, "typed", (100.0, 200.0), (160.0, 24.0), None);
        let locked = b.add(Button, "Locked", (300.0, 200.0), (120.0, 40.0), None);
        b.get(locked).props.lock_position = true;
        b.project()
    }

    #[test]
    fn a_click_on_the_body_of_a_widget_selects_it_and_does_not_reach_the_widget() {
        let mut project = body_project();
        let mut selected = Vec::new();
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        let centre = |id: u64| frame.rect(id).center();
        let before = project.clone();
        // The Checkbox is selected, not toggled; the TextEdit is selected, not focused.
        let picked = click_at(&mut run, &mut project, &mut selected, centre(1));
        assert_eq!(ids(&picked), vec![1]);
        let picked = click_at(&mut run, &mut project, &mut selected, centre(3));
        assert_eq!(ids(&picked), vec![3]);
        assert!(!run.ctx.wants_keyboard_input(), "the TextEdit has no focus");
        assert_eq!(project, before, "no widget reacted");
        // Shift toggles the widget in the selection.
        run.modifiers = shift();
        run.drag(&mut project, &mut selected, centre(2), centre(2));
        assert_eq!(ids(&selected), vec![3, 2]);
        run.drag(&mut project, &mut selected, centre(3), centre(3));
        assert_eq!(ids(&selected), vec![2]);
        run.modifiers = Default::default();
        // A widget with `lock_position` is selected by its body too.
        let picked = click_at(&mut run, &mut project, &mut selected, centre(4));
        assert_eq!(ids(&picked), vec![4]);
        assert_eq!(project, before);
    }

    #[test]
    fn with_ctrl_held_a_click_on_the_body_reaches_the_widget() {
        let mut project = body_project();
        let mut selected = vec![WidgetId::new(2)];
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        let (check, edit) = (frame.rect(1), frame.rect(3));
        run.modifiers = ctrl();
        // The Checkbox is toggled and the TextEdit takes the focus; the selection stays.
        run.drag(&mut project, &mut selected, check.center(), check.center());
        assert!(project.widgets[0].props.checked, "toggled");
        run.drag(&mut project, &mut selected, edit.center(), edit.center());
        assert!(run.ctx.wants_keyboard_input(), "the TextEdit has the focus");
        assert_eq!(ids(&selected), vec![2]);
        // The strips still select.
        let strip = strip_point(check);
        run.drag(&mut project, &mut selected, strip, strip);
        assert_eq!(ids(&selected), vec![1]);
        // Without Ctrl the body selects again, and the Checkbox keeps its state.
        run.modifiers = Default::default();
        let picked = click_at(&mut run, &mut project, &mut selected, edit.center());
        assert_eq!(ids(&picked), vec![3]);
        let picked = click_at(&mut run, &mut project, &mut selected, check.center());
        assert_eq!(ids(&picked), vec![1]);
        assert!(project.widgets[0].props.checked);
    }

    #[test]
    fn a_drag_on_the_body_of_a_widget_moves_it_as_a_drag_of_its_strips_does() {
        let mut project = body_project();
        let mut selected = Vec::new();
        let mut run = Run::new();
        run.options.grid_size = 1.0;
        let frame = run.settle(&mut project, &mut selected);
        let at = frame.rect(2).center();
        run.drag(&mut project, &mut selected, at, at + vec2(25.0, 15.0));
        assert_eq!(project.widgets[1].pos, pos2(325.0, 115.0));
        assert_eq!(selected, Vec::<WidgetId>::new(), "a drag is not a click");

        // Snapped to the grid from the start plus the whole drag, Alt keeping the exact position.
        let drag_by = |alt: bool| {
            let mut project = body_project();
            let mut selected = Vec::new();
            let mut run = Run::new();
            run.options.grid_size = 10.0;
            let frame = run.settle(&mut project, &mut selected);
            let at = frame.rect(2).center();
            run.modifiers.alt = alt;
            run.slow_drag(
                &mut project,
                &mut selected,
                at,
                at + vec2(24.0, 0.0),
                vec2(1.0, 0.0),
            );
            project.widgets[1].pos
        };
        assert_eq!(drag_by(false), pos2(320.0, 100.0));
        assert_eq!(drag_by(true), pos2(324.0, 100.0));
    }

    #[test]
    fn a_drag_on_the_body_of_a_selected_widget_moves_the_selection() {
        use WidgetKind::*;
        let mut b = Builder::new(DockArea::Free);
        let a = b.add(Button, "A", (100.0, 100.0), (80.0, 30.0), None);
        let group = b.add(Group, "G", (300.0, 100.0), (200.0, 150.0), None);
        let child = b.add(Button, "C", (320.0, 140.0), (80.0, 30.0), Some(group));
        let locked = b.add(Button, "L", (100.0, 300.0), (80.0, 30.0), None);
        b.get(locked).props.lock_position = true;
        let unselected = b.add(Button, "U", (600.0, 100.0), (80.0, 30.0), None);
        let mut project = b.project();
        let mut selected: Vec<WidgetId> = [a, group, child, locked]
            .into_iter()
            .map(WidgetId::new)
            .collect();
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        let from = frame.rect(a).center();
        let to = from + vec2(21.0, 13.0);
        let button = |pressed, at| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        // 21 × 13 on a grid of 8: A goes to (120, 112), the rest by the same offset. Several
        // widgets move: it is no drop.
        for events in [
            vec![Event::PointerMoved(from)],
            vec![button(true, from)],
            vec![Event::PointerMoved(to)],
            vec![button(false, to)],
        ] {
            let drag = run.frame(&mut project, &mut selected, events).output.drag;
            assert_eq!(drag, None);
        }
        let pos = |id: u64| project.widget(WidgetId::new(id)).unwrap().pos;
        assert_eq!(pos(a), pos2(120.0, 112.0));
        assert_eq!(pos(group), pos2(320.0, 112.0));
        assert_eq!(pos(child), pos2(340.0, 152.0), "moved once");
        assert_eq!(pos(locked), pos2(100.0, 300.0), "locked");
        assert_eq!(pos(unselected), pos2(600.0, 100.0), "not selected");
        assert_eq!(selected.len(), 4, "the selection stays");
    }

    #[test]
    fn a_body_drag_leaves_a_locked_widget_and_reports_the_drop_of_a_flow_child() {
        let mut project = body_project();
        let mut selected = Vec::new();
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        let before = project.clone();
        let button = |pressed, at| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        // The Button 4 has `lock_position`: a drag of its body does nothing and drops nothing.
        let at = frame.rect(4).center();
        let to = at + vec2(40.0, 40.0);
        for events in [
            vec![Event::PointerMoved(at)],
            vec![button(true, at)],
            vec![Event::PointerMoved(to)],
            vec![button(false, to)],
        ] {
            let drag = run.frame(&mut project, &mut selected, events).output.drag;
            assert_eq!(drag, None);
        }
        assert_eq!(project, before);

        // A flow child dragged by its body stays where it is and is reported, then dropped on
        // release, as by its strips; the press lies in the zone where the drop keeps its place.
        let mut project = flow_project();
        let h2 = WidgetId::new(frame_id(&project, "H2"));
        let mut selected = Vec::new();
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        let rect = frame.output.drawn[&h2];
        let before = project.clone();
        let at = rect.center();
        let to = at + vec2(0.0, 200.0);
        let mut drags = Vec::new();
        for events in [
            vec![Event::PointerMoved(at)],
            vec![button(true, at)],
            vec![Event::PointerMoved(to)],
            vec![button(false, to)],
        ] {
            drags.push(run.frame(&mut project, &mut selected, events).output.drag);
        }
        let dragged = drags
            .iter()
            .flatten()
            .find(|d| !d.released)
            .expect("the drag is reported");
        assert_eq!(dragged.id, h2);
        assert!(dragged.zone.contains(at), "{:?}", dragged.zone);
        assert!(
            drags
                .iter()
                .flatten()
                .any(|d| d.released && d.id == h2 && d.pointer == Some(to)),
            "the drop is reported: {drags:?}"
        );
        assert_eq!(project, before, "the canvas does not move a flow child");
    }

    #[test]
    fn a_click_on_the_background_of_a_container_selects_it_and_a_drag_there_draws_a_box() {
        let mut project = box_project();
        let mut selected = Vec::new();
        let mut run = Run::new();
        let origin = run.settle(&mut project, &mut selected).origin();
        let at = |x: f32, y: f32| origin + vec2(x, y);
        // The Group 3 lies at (100, 300), 400 × 200; its child 4 at (150, 360), 100 × 30.
        let picked = click_at(&mut run, &mut project, &mut selected, at(480.0, 340.0));
        assert_eq!(ids(&picked), vec![3]);
        let picked = click_at(&mut run, &mut project, &mut selected, at(200.0, 375.0));
        assert_eq!(ids(&picked), vec![4], "a child wins over its container");
        // A drag from the background is a box over the children, and moves nothing.
        let before = project.clone();
        run.drag(
            &mut project,
            &mut selected,
            at(480.0, 340.0),
            at(130.0, 410.0),
        );
        assert_eq!(ids(&selected), vec![4, 5]);
        assert_eq!(project, before);
        // Shift adds the container to the selection.
        run.modifiers = shift();
        run.drag(
            &mut project,
            &mut selected,
            at(480.0, 340.0),
            at(480.0, 340.0),
        );
        assert_eq!(ids(&selected), vec![4, 5, 3]);
    }

    #[test]
    fn a_drag_on_the_background_of_a_container_over_another_widget_draws_a_box() {
        use WidgetKind::*;
        for kind in [Group, Window] {
            // The container 1 at (50, 50), 400 × 300, lies above the widgets 2 and 3, which are
            // not its children: z 5 against their 2 and 3.
            let mut b = Builder::new(DockArea::Free);
            let container = b.add(kind, "Top", (50.0, 50.0), (400.0, 300.0), None);
            b.get(container).z = 5;
            b.add(Label, "Under", (120.0, 120.0), (140.0, 24.0), None);
            b.add(Button, "Below", (300.0, 250.0), (60.0, 30.0), None);
            let mut project = b.project();
            let mut selected = Vec::new();
            let mut run = Run::new();
            let origin = run.settle(&mut project, &mut selected).origin();
            let at = |x: f32, y: f32| origin + vec2(x, y);
            let picked = click_at(&mut run, &mut project, &mut selected, at(125.0, 130.0));
            assert_eq!(ids(&picked), vec![1], "{kind:?}: the container is on top");
            // A drag from there is a box, which takes the Button wholly inside it and moves
            // nothing: not the Label it started over.
            let before = project.clone();
            run.drag(
                &mut project,
                &mut selected,
                at(125.0, 130.0),
                at(420.0, 330.0),
            );
            assert_eq!(ids(&selected), vec![3], "{kind:?}");
            assert_eq!(project, before, "{kind:?}");
            // With Alt the box takes every widget it meets.
            run.modifiers = egui::Modifiers::ALT;
            run.drag(
                &mut project,
                &mut selected,
                at(125.0, 130.0),
                at(420.0, 330.0),
            );
            assert_eq!(ids(&selected), vec![1, 2, 3], "{kind:?}");
            assert_eq!(project, before, "{kind:?}");
        }
    }

    #[test]
    fn the_title_or_header_of_a_container_selects_it_and_its_children_win_over_it() {
        // 1 Group "Grp" > [2 "AAA", 3 CollapsingHeader "Hdr" > 4 "BBB"]; 5 Window "Win" placed by
        // x/y > [6 "CCC", 7 Group "Inn" > 8 "EEE"]; 9 ScrollBox > 10 "DDD".
        let mut project = nested_project(DockArea::Free);
        let mut selected = Vec::new();
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        let on = |text: &str| frame.at(text) + vec2(4.0, 4.0);
        for (text, id) in [
            ("Grp", 1),
            ("AAA", 2),
            ("Hdr", 3),
            ("BBB", 4),
            ("Win", 5),
            ("CCC", 6),
            ("Inn", 7),
            ("EEE", 8),
            ("DDD", 10),
        ] {
            let picked = click_at(&mut run, &mut project, &mut selected, on(text));
            assert_eq!(ids(&picked), vec![id], "on {text}");
        }
        let scroll = frame.rect(9);
        let picked = click_at(
            &mut run,
            &mut project,
            &mut selected,
            scroll.max - vec2(12.0, 12.0),
        );
        assert_eq!(ids(&picked), vec![9], "the background of the ScrollBox");
        // The header was clicked but not closed: its child is still drawn. With Ctrl the click
        // closes it.
        let painted = |frame: &Frame| frame.texts.iter().any(|(text, _)| text == "BBB");
        assert!(painted(&run.settle(&mut project, &mut selected)), "open");
        run.modifiers = ctrl();
        run.drag(&mut project, &mut selected, on("Hdr"), on("Hdr"));
        run.modifiers = Default::default();
        assert!(!painted(&run.settle(&mut project, &mut selected)), "closed");
        assert_eq!(ids(&selected), vec![9], "Ctrl+click selects nothing");
    }

    #[test]
    fn the_body_and_title_of_a_floating_window_select_it_and_its_children_win_over_it() {
        use WidgetKind::*;
        // A Window in a flow is a real, floating egui::Window: a layer of its own over the panel.
        let mut b = Builder::new(DockArea::Free);
        let column = b.add(Vertical, "column", (48.0, 48.0), (400.0, 300.0), None);
        let window = b.add(Window, "Floating", (0.0, 0.0), (300.0, 200.0), Some(column));
        let child = b.add(Button, "C", (64.0, 96.0), (120.0, 40.0), Some(window));
        let mut project = b.project();
        let mut selected = Vec::new();
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        let shown = frame.rect(window);
        let button = frame.rect(child);
        let title = frame.at("Floating") + vec2(4.0, 4.0);
        let picked = click_at(&mut run, &mut project, &mut selected, title);
        assert_eq!(ids(&picked), vec![window], "the title bar");
        // Left of the child, away from its strips.
        let background = pos2(button.min.x - 20.0, button.center().y);
        assert!(shown.contains(background), "{background:?} in {shown:?}");
        let picked = click_at(&mut run, &mut project, &mut selected, background);
        assert_eq!(ids(&picked), vec![window], "the background");
        let picked = click_at(
            &mut run,
            &mut project,
            &mut selected,
            frame.rect(child).center(),
        );
        assert_eq!(ids(&picked), vec![child]);
        // The window was clicked, not collapsed.
        assert_eq!(
            rect_now(&mut run, &mut project, &mut selected, window),
            shown
        );

        // Without children, what the window shows is its body too.
        let mut project = flow_project();
        let window = frame_id(&project, "Win");
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        let picked = click_at(
            &mut run,
            &mut project,
            &mut selected,
            frame.at("(window contents)") + vec2(4.0, 4.0),
        );
        assert_eq!(ids(&picked), vec![window]);
    }

    #[test]
    fn a_resize_handle_over_the_body_still_resizes_and_the_body_moves() {
        let mut project = body_project();
        let mut selected = vec![WidgetId::new(2)];
        let mut run = Run::new();
        run.options.grid_size = 1.0;
        let frame = run.settle(&mut project, &mut selected);
        let rect = frame.rect(2);
        // Inside the rect, on the hit area of the bottom-right handle.
        let at = ResizeHandle::BottomRight.center(rect) - vec2(4.0, 4.0);
        assert!(rect.contains(at), "{at:?} in {rect:?}");
        run.drag(&mut project, &mut selected, at, at + vec2(30.0, 10.0));
        assert_eq!(project.widgets[1].size, vec2(150.0, 50.0));
        assert_eq!(project.widgets[1].pos, pos2(300.0, 100.0));
        // Away from the handles the body moves it.
        let at = rect_now(&mut run, &mut project, &mut selected, 2).center();
        run.drag(&mut project, &mut selected, at, at + vec2(10.0, 5.0));
        assert_eq!(project.widgets[1].pos, pos2(310.0, 105.0));
        assert_eq!(project.widgets[1].size, vec2(150.0, 50.0));
    }

    #[test]
    fn preview_mode_lets_the_body_react_and_selects_nothing() {
        let mut project = body_project();
        let mut selected = Vec::new();
        let mut run = Run::new();
        run.options.edit_mode = false;
        let frame = run.settle(&mut project, &mut selected);
        let check = frame.rect(1).center();
        run.drag(&mut project, &mut selected, check, check);
        assert!(project.widgets[0].props.checked, "toggled");
        let at = frame.rect(2).center();
        run.drag(&mut project, &mut selected, at, at + vec2(40.0, 20.0));
        assert_eq!(project.widgets[1].pos, pos2(300.0, 100.0), "not moved");
        assert!(selected.is_empty());
    }

    #[test]
    fn a_disabled_widget_shows_its_tooltip_over_its_body_in_edit_mode() {
        let mut project = body_project();
        project.widgets[1].props.enabled = false;
        project.widgets[1].props.disabled_tooltip = "Not now".to_owned();
        let mut selected = Vec::new();
        let mut run = Run::new();
        let frame = run.settle(&mut project, &mut selected);
        let at = frame.rect(2).center();
        run.frame(&mut project, &mut selected, vec![Event::PointerMoved(at)]);
        let mut shown = false;
        for _ in 0..15 {
            let frame = run.frame(&mut project, &mut selected, Vec::new());
            shown |= frame.texts.iter().any(|(text, _)| text == "Not now");
        }
        assert!(shown, "the tooltip is shown");
        // And the body still selects it.
        let picked = click_at(&mut run, &mut project, &mut selected, at);
        assert_eq!(ids(&picked), vec![2]);
    }
}
