//! Application shell and code-generation configuration.
//!
//! Most builder state is intentionally kept behind the desktop application UI.
//! The public pieces in this module describe generated-code output modes and
//! the [`eframe::App`] implementation used by the binary.

use crate::{
    canvas::{self, CanvasAreas, CanvasOptions, CanvasOutput, DropTarget, WidgetDrag},
    codegen::{self, CodegenOptions},
    highlight::Highlighter,
    history::{History, HistorySnapshot},
    ops::{self, Align, Axis, DropPlacement, MatchSize},
    project::{Project, ProjectError},
    widget::{DockArea, Widget, WidgetId, WidgetKind, snap_pos_with_grid},
};
use egui::{Color32, CornerRadius, Id, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};
use std::collections::HashMap;
use std::path::PathBuf;

/// The colour of the outline of the dock area a dragged widget would land in.
const AREA_HIGHLIGHT: Color32 = Color32::from_rgb(100, 170, 255);

/// Output shape used when generating Rust source from the current project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CodeGenFormat {
    /// Generate one complete `main.rs`-style file.
    #[default]
    SingleFile,
    /// Generate a `Cargo.toml` and a `src/main.rs`, each under a `// FILE:` header in one text.
    SeparateFiles,
    /// Generate only the state and UI function for embedding in an app.
    UiOnly,
}

impl CodeGenFormat {
    /// Returns the label shown in the builder settings UI.
    pub const fn display_name(&self) -> &'static str {
        match self {
            CodeGenFormat::SingleFile => "Single File",
            CodeGenFormat::SeparateFiles => "Separate Files",
            CodeGenFormat::UiOnly => "UI Function Only",
        }
    }
}

/// Interactive `eframe` application that owns the builder workspace.
///
/// The app stores the active project, selection state, preview settings, and
/// generated-code options. Construct it with [`Default`] when launching the
/// desktop builder.
pub struct RadBuilderApp {
    palette_open: bool,
    project: Project,
    /// Currently selected widgets (supports multi-select)
    selected: Vec<WidgetId>,
    next_id: u64,
    // Drag state for spawning from palette
    spawning: Option<WidgetKind>,
    // Cached generated code
    generated: String,
    // Settings
    grid_size: f32,
    show_grid: bool,
    snap_to_grid: bool,
    /// Where the dock areas lay in the last frame of the canvas
    areas: CanvasAreas,
    /// The visible room of the central panel in the last frame: View → Fit canvas to view sizes
    /// the Canvas to it.
    canvas_view: Option<Rect>,
    /// Where the canvas drew each widget in its last frame, for the tests.
    #[cfg(test)]
    last_drawn: HashMap<WidgetId, Rect>,
    /// While a widget is dragged by its strips: where the canvas drew the widgets when the drag
    /// began. The drop is resolved against these rects, which the dragged widget does not change
    /// (a container grows to hold a child dragged out of it, so the pointer would never leave it).
    drag_rects: Option<(WidgetId, HashMap<WidgetId, Rect>)>,
    /// Clipboard for copy/paste: the copied widget and everything nested in it, the widget first
    /// (see [`ops::subtree_widgets`]); empty when nothing was copied.
    clipboard: Vec<Widget>,
    /// Current project file path (for Save)
    current_file: Option<PathBuf>,
    /// Error/status message to display
    status_message: Option<(String, std::time::Instant)>,
    /// Syntax highlighter for code preview
    highlighter: Highlighter,
    /// Whether to show syntax highlighting (can be toggled for performance)
    syntax_highlighting: bool,
    /// Auto-generate code on widget changes
    auto_generate: bool,
    /// Code generation output format
    codegen_format: CodeGenFormat,
    /// Add comments to generated code
    codegen_comments: bool,
    /// Preview mode: interact with widgets without selection handles
    preview_mode: bool,
    /// Active tab in the right panel (0 = Inspector, 1 = Code Output)
    right_panel_tab: usize,
    /// Undo and redo history manager
    history: History,
    /// The text of the Name field of the inspector while it is edited, with the widget it is for.
    /// The name is applied when the edit is committed, not on every keystroke.
    name_buffer: Option<(WidgetId, String)>,
}

impl Default for RadBuilderApp {
    fn default() -> Self {
        Self {
            palette_open: true,
            project: Project::default(),
            selected: Vec::new(),
            next_id: 1,
            spawning: None,
            generated: String::new(),
            grid_size: 8.0,
            show_grid: false,
            snap_to_grid: true,
            areas: CanvasAreas::default(),
            canvas_view: None,
            #[cfg(test)]
            last_drawn: HashMap::new(),
            drag_rects: None,
            clipboard: Vec::new(),
            current_file: None,
            status_message: None,
            highlighter: Highlighter::new(),
            syntax_highlighting: true,
            auto_generate: false,
            codegen_format: CodeGenFormat::default(),
            codegen_comments: true,
            preview_mode: false,
            right_panel_tab: 0,
            history: History::default(),
            name_buffer: None,
        }
    }
}

impl RadBuilderApp {
    fn current_snapshot(&self) -> HistorySnapshot {
        HistorySnapshot::new(self.project.clone(), self.selected.clone(), self.next_id)
    }

    fn apply_snapshot(&mut self, snapshot: HistorySnapshot) {
        self.project = snapshot.project;
        self.selected = snapshot.selected;
        self.next_id = snapshot.next_id;
        self.selected
            .retain(|id| self.project.widgets.iter().any(|w| w.id == *id));
    }

    fn push_undo(&mut self) {
        let snapshot = self.current_snapshot();
        self.history.push(snapshot);
    }

    fn undo(&mut self) {
        let current = self.current_snapshot();
        if let Some(prev) = self.history.undo(current) {
            self.apply_snapshot(prev);
            self.set_status("Undo".into());
        }
    }

    fn redo(&mut self) {
        let current = self.current_snapshot();
        if let Some(next) = self.history.redo(current) {
            self.apply_snapshot(next);
            self.set_status("Redo".into());
        }
    }

    /// Moves the selected widgets by `step` as one undo step, none left of or above the canvas
    /// origin. Everything nested in a moved container moves with it; a selected widget nested in
    /// another selected widget moves with it, once.
    fn nudge_selected(&mut self, step: Vec2) {
        self.push_undo();
        for id in ops::outermost(&self.project, &self.selected) {
            if let Some(w) = self.project.widget(id) {
                let target = pos2((w.pos.x + step.x).max(0.0), (w.pos.y + step.y).max(0.0));
                ops::move_widget_to(&mut self.project, id, target);
            }
        }
    }

    /// Deletes the widget `id` and everything nested in it as one undo step: the Delete button of
    /// the inspector.
    fn delete_widget(&mut self, id: WidgetId) {
        self.push_undo();
        ops::delete_widgets(&mut self.project, &[id]);
        self.selected.clear();
    }

    /// Moves the widget `id`, and everything nested in it, to the dock area `area` as one undo
    /// step: the Area picker of the inspector. The position stays, snapped to the grid.
    fn move_to_area(&mut self, id: WidgetId, area: DockArea) {
        self.push_undo();
        if let Some(w) = self.project.widget(id) {
            let snapped = self.snap_pos(w.pos);
            ops::move_widget_to(&mut self.project, id, snapped);
        }
        ops::set_area(&mut self.project, id, area);
    }

    /// Runs `edit` on the project as one undo step, which is none when it changes nothing.
    fn undoable_edit<R>(&mut self, edit: impl FnOnce(&mut Project) -> R) -> R {
        let before = self.current_snapshot();
        let result = edit(&mut self.project);
        if self.project != before.project {
            self.history.push(before);
        }
        result
    }

    /// View → Fit canvas to view: sets the Canvas to the size of the visible room of the central
    /// panel in the last frame, as one undo step (none when it already has that size).
    fn fit_canvas_to_view(&mut self) {
        let Some(view) = self.canvas_view else {
            self.set_status("The canvas has not been drawn yet".into());
            return;
        };
        let size = canvas::fitted_canvas_size(view.size());
        // No status message: its line above the menu bar would shrink the view just fitted.
        self.undoable_edit(|project| project.canvas_size = size);
    }

    /// Nests the widget `id` in the container `parent`, or makes it a root with `None`, as one undo
    /// step: the Parent picker of the inspector. The widget goes last among its new siblings.
    fn set_parent_of(&mut self, id: WidgetId, parent: Option<WidgetId>) {
        if let Err(error) = self.undoable_edit(|project| ops::set_parent(project, id, parent, None))
        {
            self.set_status(error.to_string());
        }
    }

    /// Gives the widget `id` the Typed name `name`, or an Auto name again with an empty one, as one
    /// undo step: the Name field of the inspector. A refusal is shown in the status bar and
    /// leaves the old name.
    fn rename_widget(&mut self, id: WidgetId, name: String) {
        if let Err(message) =
            self.undoable_edit(|project| ops::rename_widget(project, id, Some(name)))
        {
            self.set_status(message);
        }
    }

    /// Moves the widget `id` by `delta` places among its siblings as one undo step: Move up and
    /// Move down of the inspector. In a flow container this changes the order of the layout.
    fn move_among_siblings(&mut self, id: WidgetId, delta: isize) {
        self.undoable_edit(|project| ops::move_among_siblings(project, id, delta));
    }

    fn delete_selected(&mut self) {
        if !self.selected.is_empty() {
            self.push_undo();
            ops::delete_widgets(&mut self.project, &self.selected);
            self.selected.clear();
        }
    }

    fn duplicate_selected(&mut self) {
        if self.selected.is_empty() {
            return;
        }
        self.push_undo();
        self.selected =
            ops::duplicate_widgets(&mut self.project, &mut self.next_id, &self.selected);
    }

    /// Copies the first selected widget and everything nested in it to the clipboard.
    fn copy_selected(&mut self) {
        if let Some(&id) = self.selected.first() {
            let copied = ops::subtree_widgets(&self.project, id);
            if !copied.is_empty() {
                self.clipboard = copied;
            }
        }
    }

    /// Pastes the clipboard, a container with everything nested in it, as one undo step.
    fn paste(&mut self) {
        if self.clipboard.is_empty() {
            return;
        }
        self.push_undo();
        if let Some(new_id) =
            ops::paste_widgets(&mut self.project, &mut self.next_id, &self.clipboard)
        {
            self.selected = vec![new_id];
        }
    }

    fn normalize_project_widget_ids(&mut self) {
        let normalization = self.project.normalize_widget_ids();
        self.next_id = normalization.next_id;
        self.selected
            .retain(|id| self.project.widgets.iter().any(|w| w.id == *id));
        self.selected.sort();
        self.selected.dedup();

        if normalization.had_duplicates {
            self.set_status("Duplicate widget IDs were normalized".into());
        }
    }

    fn area_at(&self, pos: Pos2) -> DockArea {
        self.areas.area_at(pos)
    }

    /// The content origin of `area` on the screen (Free lies inside the center canvas): where the
    /// widgets of the area are placed from.
    fn origin_for_area(&self, area: DockArea) -> Option<Pos2> {
        self.areas.geometry(area).map(|g| g.origin)
    }

    /// The dock area a widget dropped at `at` lands in, and the content origin of that area: the
    /// area of `target`, the container that takes the drop, else the area under the pointer.
    fn drop_area(&self, at: Pos2, target: Option<&DropTarget>) -> Option<(DockArea, Pos2)> {
        let area = target
            .and_then(|t| self.project.widget(t.container))
            .map_or_else(|| self.area_at(at), |container| container.area);
        Some((area, self.origin_for_area(area)?))
    }

    /// How far the positions of the widgets placed by x/y in `parent` (a container, or with `None`
    /// the dock area `area`) lie from the screen: `pos = screen + shift`. A root is placed from
    /// the content origin of its area. A container draws its children at its own place on the
    /// screen (`drawn`), which is not where its own `pos` says when a flow places it, so a child
    /// lies where its `pos` differs from the container's by the distance from the container's
    /// corner.
    fn frame_shift(
        &self,
        parent: Option<WidgetId>,
        area: DockArea,
        drawn: &HashMap<WidgetId, Rect>,
    ) -> Vec2 {
        match parent.and_then(|id| Some((self.project.widget(id)?, drawn.get(&id)?))) {
            Some((container, rect)) => container.pos.to_vec2() - rect.min.to_vec2(),
            None => self
                .origin_for_area(area)
                .map_or(Vec2::ZERO, |origin| -origin.to_vec2()),
        }
    }

    /// The room of the dock area `area`: its size from the content origin of its widgets.
    fn area_bounds(&self, area: DockArea) -> Vec2 {
        self.areas
            .geometry(area)
            .map_or(Vec2::splat(f32::INFINITY), |g| {
                (g.rect.max - g.origin).max(Vec2::ZERO)
            })
    }

    /// Spawns a widget of `kind`, centred on `at` (screen coordinates), as one undo step: in
    /// `target`, the container that takes the drop, at its slot; else a root of the area under the
    /// pointer. `drawn` is where the canvas drew the widgets.
    fn spawn_widget(
        &mut self,
        kind: WidgetKind,
        at: Pos2,
        target: Option<&DropTarget>,
        drawn: &HashMap<WidgetId, Rect>,
    ) {
        let Some((area, _)) = self.drop_area(at, target) else {
            return;
        };
        self.push_undo();
        let size = kind.default_size();
        let corner = at - size * 0.5;
        let shift = self.frame_shift(target.map(|t| t.container), area, drawn);
        let pos = ops::clamp_pos(
            self.snap_pos(pos2(corner.x + shift.x, corner.y + shift.y)),
            size,
            self.area_bounds(area),
        );
        let id = ops::spawn_widget(&mut self.project, &mut self.next_id, kind, pos, area);
        if let Some(target) = target
            && let Err(error) =
                ops::set_parent(&mut self.project, id, Some(target.container), target.slot)
        {
            self.set_status(error.to_string());
        }
        self.selected = vec![id];
    }

    /// Drops the widget `id`, dragged by its strips and released at `pointer`, as one undo step
    /// (none when nothing changes): into `target`, the container that takes it, or out of its
    /// container. See [`ops::drop_widget`].
    fn drop_widget(
        &mut self,
        id: WidgetId,
        target: Option<&DropTarget>,
        pointer: Pos2,
        drawn: &HashMap<WidgetId, Rect>,
    ) {
        let Some((size, old_area)) = self.project.widget(id).map(|w| (w.size, w.area)) else {
            return;
        };
        let Some((area, _)) = self.drop_area(pointer, target) else {
            return;
        };
        let old_parent = self.project.parent_of(id).map(|p| p.id);
        let new_parent = target.map(|t| t.container);
        let new_frame = self.frame_shift(new_parent, area, drawn);
        let old_frame = self.frame_shift(old_parent, old_area, drawn);
        let corner = pointer - size * 0.5;
        // Whole points: the frames of a container are read from floats on the screen.
        let shift = new_frame - old_frame;
        let placement = DropPlacement {
            area,
            pos: self.snap_pos(pos2(corner.x + new_frame.x, corner.y + new_frame.y)),
            shift: vec2(shift.x.round(), shift.y.round()),
            bounds: self.area_bounds(area),
        };
        let container = target.map(|t| t.container);
        let slot = target.and_then(|t| t.slot);
        // The frame takes the undo step: the drag so far and the drop are one (see `run_frame`).
        match ops::drop_widget(&mut self.project, id, container, slot, placement) {
            Ok(_) => {
                if !self.selected.contains(&id) {
                    self.selected = vec![id];
                }
            }
            Err(error) => self.set_status(error.to_string()),
        }
    }

    /// Outlines the dock area under `pointer` (the one a widget dropped there lands in).
    fn paint_area_highlight(&self, ctx: &egui::Context, pointer: Pos2) {
        if let Some(panel) = self.areas.geometry(self.area_at(pointer)) {
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                Id::new("rb_area_highlight"),
            ));
            painter.rect_stroke(
                panel.rect,
                CornerRadius::same(6),
                Stroke::new(2.0_f32, AREA_HIGHLIGHT),
                egui::StrokeKind::Outside,
            );
        }
    }

    /// The feedback of a widget being dragged by its strips: the container that would take it (or,
    /// with none, the dock area it would land in), the insertion line in a flow, and a ghost of a
    /// widget in a flow, which does not follow the pointer by itself. On release, the drop.
    fn drag_widget(&mut self, ctx: &egui::Context, output: &CanvasOutput, drag: WidgetDrag) {
        let Some(pointer) = drag.pointer else {
            return;
        };
        let drawn = match self.drag_rects.take() {
            Some((id, rects)) if id == drag.id => rects,
            _ => output.drawn.clone(),
        };
        let target = canvas::resolve_drop_in_zone(
            &self.project,
            &drawn,
            Some(drag.id),
            pointer,
            Some(drag.zone),
        );
        if drag.released {
            self.drop_widget(drag.id, target.as_ref(), pointer, &drawn);
            return;
        }
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        if let Some(target) = &target {
            canvas::paint_drop_target(ctx, target);
        } else {
            self.paint_area_highlight(ctx, pointer);
        }
        let in_flow = self
            .project
            .parent_of(drag.id)
            .is_some_and(Widget::places_children_in_flow);
        if in_flow && let Some(rect) = drawn.get(&drag.id) {
            let ghost = Rect::from_center_size(pointer, rect.size());
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                Id::new("rb_drag_ghost"),
            ));
            painter.rect_filled(
                ghost,
                4.0,
                Color32::from_rgba_unmultiplied(100, 160, 255, 50),
            );
            painter.rect_stroke(
                ghost,
                CornerRadius::same(4),
                Stroke::new(1.0_f32, Color32::LIGHT_BLUE),
                egui::StrokeKind::Outside,
            );
        }
        self.drag_rects = Some((drag.id, drawn));
    }

    /// Returns the first selected widget for editing (inspector uses this)
    fn selected_mut(&mut self) -> Option<&mut Widget> {
        let id = *self.selected.first()?;
        self.project.widgets.iter_mut().find(|w| w.id == id)
    }

    /// Check if a widget is selected
    #[allow(dead_code)]
    fn is_selected(&self, id: WidgetId) -> bool {
        self.selected.contains(&id)
    }

    /// Select a single widget (clears other selections)
    #[allow(dead_code)]
    fn select_single(&mut self, id: WidgetId) {
        self.selected = vec![id];
    }

    /// Toggle selection of a widget (for Shift+click multi-select)
    #[allow(dead_code)]
    fn toggle_selection(&mut self, id: WidgetId) {
        if let Some(pos) = self.selected.iter().position(|&x| x == id) {
            self.selected.remove(pos);
        } else {
            self.selected.push(id);
        }
    }

    /// Add widget to selection (for drag box select)
    #[allow(dead_code)]
    fn add_to_selection(&mut self, id: WidgetId) {
        if !self.selected.contains(&id) {
            self.selected.push(id);
        }
    }

    /// Clear all selections
    #[allow(dead_code)]
    fn clear_selection(&mut self) {
        self.selected.clear();
    }

    /// Save project to file
    fn save_project(&mut self, path: PathBuf) {
        match self.project.save(&path) {
            Ok(()) => {
                self.current_file = Some(path.clone());
                self.set_status(format!("Saved to {}", path.display()));
            }
            Err(ProjectError::Io(e)) => self.set_status(format!("Save failed: {}", e)),
            Err(e) => self.set_status(format!("Serialization failed: {}", e)),
        }
    }

    /// Load project from file
    fn load_project(&mut self, path: PathBuf) {
        match Project::load(&path) {
            Ok(project) => {
                self.project = project;
                self.normalize_project_widget_ids();
                self.selected.clear();
                self.history.clear();
                self.current_file = Some(path.clone());
                self.set_status(format!("Loaded {}", path.display()));
            }
            Err(ProjectError::Io(e)) => self.set_status(format!("Load failed: {}", e)),
            Err(e) => self.set_status(format!("Parse failed: {}", e)),
        }
    }

    /// Set a status message that will auto-clear after a few seconds
    fn set_status(&mut self, msg: String) {
        self.status_message = Some((msg, std::time::Instant::now()));
    }

    /// Draws the panels and the design canvas with [`canvas::show`], then the ghost of a widget
    /// being dragged from the palette and its drop.
    fn preview_panels_ui(&mut self, ctx: &egui::Context) {
        let output = canvas::show(
            ctx,
            &mut self.project,
            &mut self.selected,
            &CanvasOptions {
                grid_size: self.grid_size,
                show_grid: self.show_grid,
                snap_to_grid: self.snap_to_grid,
                edit_mode: !self.preview_mode,
                canvas_edge: true,
            },
        );
        self.areas = output.areas;
        self.canvas_view = output.view;
        #[cfg(test)]
        {
            self.last_drawn = output.drawn.clone();
        }

        // --- A widget dragged by its strips: feedback, and the drop ---
        if let Some(drag) = output.drag {
            self.drag_widget(ctx, &output, drag);
        } else {
            self.drag_rects = None;
        }

        // --- Drag ghost + drop of a palette item ---
        let Some(kind) = self.spawning else {
            return;
        };
        let target = ctx
            .pointer_interact_pos()
            .and_then(|at| canvas::resolve_drop(&self.project, &output.drawn, None, at));
        if let Some(mouse) = ctx.pointer_interact_pos() {
            // Use centralized default_size from WidgetKind
            let ghost_size = kind.default_size();
            let ghost = egui::Rect::from_center_size(mouse, ghost_size);
            let layer = egui::LayerId::new(egui::Order::Tooltip, Id::new("ghost"));
            let painter = ctx.layer_painter(layer);
            painter.rect_filled(ghost, 4.0, Color32::from_gray(40));
            painter.rect_stroke(
                ghost,
                CornerRadius::same(4),
                Stroke::new(1.0_f32, Color32::LIGHT_BLUE),
                egui::StrokeKind::Outside,
            );

            if let Some(target) = &target {
                // The container that takes the widget, and the slot in a flow.
                canvas::paint_drop_target(ctx, target);
            } else {
                // highlight target panel
                self.paint_area_highlight(ctx, mouse);
            }
        }

        if ctx.input(|i| i.pointer.any_released()) {
            if let Some(pos) = ctx.pointer_interact_pos() {
                self.spawn_widget(kind, pos, target.as_ref(), &output.drawn);
            }
            self.spawning = None;
        }
    }

    /// `p` snapped to the grid, or `p` itself when snapping is off.
    fn snap_pos(&self, p: Pos2) -> Pos2 {
        if self.snap_to_grid {
            snap_pos_with_grid(p, self.grid_size)
        } else {
            p
        }
    }

    fn palette_ui(&mut self, ui: &mut egui::Ui) {
        ui.push_id("palette_ui", |ui| {
            ui.heading("Palette");
            ui.separator();
            ui.label("Drag any control onto the canvas");
            ui.add_space(4.0);

            egui::ScrollArea::vertical()
                .id_salt("palette_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::CollapsingHeader::new("Basic")
                        .id_salt("palette_basic")
                        .default_open(true)
                        .show(ui, |ui| {
                            self.palette_item(ui, "Label", WidgetKind::Label);
                            self.palette_item(ui, "Button", WidgetKind::Button);
                            self.palette_item(
                                ui,
                                "Image + Text Button",
                                WidgetKind::ImageTextButton,
                            );
                            self.palette_item(ui, "Checkbox", WidgetKind::Checkbox);
                            self.palette_item(ui, "Link", WidgetKind::Link);
                            self.palette_item(ui, "Hyperlink", WidgetKind::Hyperlink);
                            self.palette_item(ui, "Selectable Label", WidgetKind::SelectableLabel);
                            self.palette_item(ui, "Separator", WidgetKind::Separator);
                        });

                    egui::CollapsingHeader::new("Input")
                        .id_salt("palette_input")
                        .default_open(true)
                        .show(ui, |ui| {
                            self.palette_item(ui, "TextEdit", WidgetKind::TextEdit);
                            self.palette_item(ui, "Text Area", WidgetKind::TextArea);
                            self.palette_item(ui, "Password", WidgetKind::Password);
                            self.palette_item(ui, "Slider", WidgetKind::Slider);
                            self.palette_item(ui, "Drag Value", WidgetKind::DragValue);
                            self.palette_item(ui, "Combo Box", WidgetKind::ComboBox);
                            self.palette_item(ui, "Radio Group", WidgetKind::RadioGroup);
                            self.palette_item(ui, "Date Picker", WidgetKind::DatePicker);
                            self.palette_item(ui, "Angle Selector", WidgetKind::AngleSelector);
                            self.palette_item(ui, "Color Picker", WidgetKind::ColorPicker);
                        });

                    egui::CollapsingHeader::new("Display")
                        .id_salt("palette_display")
                        .default_open(true)
                        .show(ui, |ui| {
                            self.palette_item(ui, "Heading", WidgetKind::Heading);
                            self.palette_item(ui, "Small", WidgetKind::Small);
                            self.palette_item(ui, "Monospace", WidgetKind::Monospace);
                            self.palette_item(ui, "ProgressBar", WidgetKind::ProgressBar);
                            self.palette_item(ui, "Spinner", WidgetKind::Spinner);
                            self.palette_item(ui, "Image", WidgetKind::Image);
                            self.palette_item(ui, "Placeholder", WidgetKind::Placeholder);
                        });

                    egui::CollapsingHeader::new("Containers")
                        .id_salt("palette_containers")
                        .default_open(true)
                        .show(ui, |ui| {
                            self.palette_item(ui, "Group", WidgetKind::Group);
                            self.palette_item(ui, "Scroll Box", WidgetKind::ScrollBox);
                            self.palette_item(ui, "Columns", WidgetKind::Columns);
                            self.palette_item(ui, "Tab Bar", WidgetKind::TabBar);
                            self.palette_item(ui, "Window", WidgetKind::Window);
                            self.palette_item(
                                ui,
                                "Collapsing Header",
                                WidgetKind::CollapsingHeader,
                            );
                        });

                    egui::CollapsingHeader::new("Layout")
                        .id_salt("palette_layout")
                        .default_open(true)
                        .show(ui, |ui| {
                            self.palette_item(ui, "Horizontal", WidgetKind::Horizontal);
                            self.palette_item(ui, "Vertical", WidgetKind::Vertical);
                            self.palette_item(
                                ui,
                                "Horizontal Wrapped",
                                WidgetKind::HorizontalWrapped,
                            );
                            self.palette_item(ui, "Right To Left", WidgetKind::RightToLeft);
                            self.palette_item(ui, "Grid", WidgetKind::Grid);
                        });

                    egui::CollapsingHeader::new("Advanced")
                        .id_salt("palette_advanced")
                        .default_open(false)
                        .show(ui, |ui| {
                            self.palette_item(ui, "Menu Button", WidgetKind::MenuButton);
                            self.palette_item(ui, "Tree", WidgetKind::Tree);
                            self.palette_item(ui, "Code Editor", WidgetKind::Code);
                        });

                    ui.add_space(8.0);
                    ui.separator();
                    egui::CollapsingHeader::new("Shortcuts")
                        .id_salt("palette_shortcuts")
                        .default_open(false)
                        .show(ui, |ui| {
                            ui.small("Ctrl+Z: undo");
                            ui.small("Ctrl+Y: redo");
                            ui.small("Arrows: nudge widget");
                            ui.small("Delete: remove");
                            ui.small("Ctrl+C/V: copy/paste");
                            ui.small("Ctrl+D: duplicate");
                            ui.small("] / [: z-order");
                            ui.small("Ctrl+G: generate");
                            ui.small("F5: toggle preview");
                        });
                });
        });
    }

    fn palette_item(&mut self, ui: &mut egui::Ui, label: &str, kind: WidgetKind) {
        let r = ui.add(egui::Button::new(label).sense(Sense::drag()));
        if r.drag_started() || r.clicked() {
            self.spawning = Some(kind);
        }
    }

    fn inspector_ui(&mut self, ui: &mut egui::Ui) {
        // Where the selected widget stands in the tree, read before `w` borrows the project.
        let hierarchy = self
            .selected
            .first()
            .and_then(|&id| Hierarchy::of(&self.project, id));
        // The Name field: the Typed name (empty for an Auto name) and the name shown as a hint.
        let name_state = self.selected.first().and_then(|&id| {
            let typed = self
                .project
                .widget(id)?
                .name
                .clone()
                .filter(|name| !name.is_empty())
                .unwrap_or_default();
            Some((id, typed, self.project.name_of(id).unwrap_or_default()))
        });
        let mut name_buffer = self.name_buffer.take();
        let mut rename = None;
        ui.push_id("inspector_ui", |ui| {
            ui.heading("Inspector");
            ui.separator();
            if let Some(w) = self.selected_mut() {
                ui.label(format!("ID: {:?}", w.id));
                if let Some((id, typed, shown)) = &name_state {
                    let buffer = match &mut name_buffer {
                        Some((buffer_id, text)) if buffer_id == id => text,
                        other => &mut other.insert((*id, typed.clone())).1,
                    };
                    ui.horizontal(|ui| {
                        ui.label("Name");
                        let hint = if typed.is_empty() {
                            format!("{shown} (auto)")
                        } else {
                            shown.clone()
                        };
                        let response = ui.add(
                            egui::TextEdit::singleline(buffer)
                                .hint_text(hint)
                                .id_salt(("inspector_name", *id)),
                        );
                        if response.lost_focus() {
                            if *buffer != *typed {
                                rename = Some((*id, buffer.clone()));
                            }
                            *buffer = typed.clone();
                        } else if !response.has_focus() {
                            // Follows the project: an undo, or a refused name.
                            *buffer = typed.clone();
                        }
                    });
                }
                ui.add_space(6.0);
                match w.kind {
                    WidgetKind::Label
                    | WidgetKind::Heading
                    | WidgetKind::Small
                    | WidgetKind::Monospace
                    | WidgetKind::Button
                    | WidgetKind::ImageTextButton
                    | WidgetKind::Checkbox
                    | WidgetKind::Slider
                    | WidgetKind::Link
                    | WidgetKind::Hyperlink
                    | WidgetKind::SelectableLabel
                    | WidgetKind::CollapsingHeader
                    | WidgetKind::AngleSelector
                    | WidgetKind::DatePicker
                    | WidgetKind::DragValue
                    | WidgetKind::ColorPicker
                    | WidgetKind::Placeholder
                    | WidgetKind::Group
                    | WidgetKind::Window
                    | WidgetKind::Columns => {
                        ui.label("Text");
                        ui.add(
                            egui::TextEdit::singleline(&mut w.props.text)
                                .id_salt(("inspector_text", w.id)),
                        );
                    }
                    WidgetKind::ProgressBar
                    | WidgetKind::RadioGroup
                    | WidgetKind::ComboBox
                    | WidgetKind::Tree
                    | WidgetKind::Separator
                    | WidgetKind::TabBar
                    | WidgetKind::Horizontal
                    | WidgetKind::Vertical
                    | WidgetKind::HorizontalWrapped
                    | WidgetKind::RightToLeft
                    | WidgetKind::Grid => {}
                    WidgetKind::TextEdit | WidgetKind::Password => {
                        ui.label("Value");
                        ui.add(
                            egui::TextEdit::singleline(&mut w.props.text)
                                .id_salt(("inspector_text", w.id)),
                        );
                    }
                    WidgetKind::Spinner => {
                        ui.label("Label (optional, shown beside the spinner)");
                        ui.add(
                            egui::TextEdit::singleline(&mut w.props.text)
                                .id_salt(("inspector_spinner_text", w.id)),
                        );
                    }
                    WidgetKind::MenuButton => {
                        ui.label("Text");
                        ui.add(
                            egui::TextEdit::singleline(&mut w.props.text)
                                .id_salt(("inspector_menu_text", w.id)),
                        );
                    }
                    WidgetKind::TextArea | WidgetKind::Code | WidgetKind::ScrollBox => {
                        ui.label(if w.kind == WidgetKind::TextArea {
                            "Value"
                        } else {
                            "Content"
                        });
                        ui.add(
                            egui::TextEdit::multiline(&mut w.props.text)
                                .id_salt(("inspector_content", w.id))
                                .desired_rows(6)
                                .desired_width(f32::INFINITY),
                        );
                    }
                    WidgetKind::Image => {
                        ui.label("Filename");
                        ui.add(
                            egui::TextEdit::singleline(&mut w.props.text)
                                .id_salt(("inspector_image_filename", w.id)),
                        );
                        ui.label("URI");
                        ui.add(
                            egui::TextEdit::singleline(&mut w.props.url)
                                .id_salt(("inspector_image_uri", w.id)),
                        );
                    }
                }
                match w.kind {
                    WidgetKind::ImageTextButton => {
                        ui.label("Icon / Emoji");
                        ui.add(
                            egui::TextEdit::singleline(&mut w.props.icon)
                                .id_salt(("inspector_icon", w.id)),
                        );
                    }
                    WidgetKind::Checkbox => {
                        ui.checkbox(&mut w.props.checked, "checked");
                    }
                    WidgetKind::Slider => {
                        ui.add(
                            egui::Slider::new(&mut w.props.value, w.props.min..=w.props.max)
                                .text("value"),
                        );
                        ui.add(
                            egui::Slider::new(&mut w.props.min, -1000.0..=w.props.max).text("min"),
                        );
                        ui.add(
                            egui::Slider::new(&mut w.props.max, w.props.min..=1000.0).text("max"),
                        );
                    }
                    WidgetKind::ProgressBar => {
                        ui.add(egui::Slider::new(&mut w.props.value, 0.0..=1.0).text("progress"));
                    }
                    WidgetKind::Hyperlink => {
                        ui.label("URL");
                        ui.add(
                            egui::TextEdit::singleline(&mut w.props.url)
                                .id_salt(("inspector_hyperlink_url", w.id)),
                        );
                    }
                    WidgetKind::RadioGroup
                    | WidgetKind::ComboBox
                    | WidgetKind::Tree
                    | WidgetKind::MenuButton
                    | WidgetKind::TabBar => {
                        ui.label(match w.kind {
                            WidgetKind::Tree => "Nodes (indent with spaces; 2 spaces per level)",
                            WidgetKind::TabBar => "Tabs (one per line)",
                            _ => "Items (one per line)",
                        });
                        let mut buf = w.props.items.join("\n");
                        if ui
                            .add(
                                egui::TextEdit::multiline(&mut buf)
                                    .id_salt(("inspector_items", w.id))
                                    .desired_rows(8)
                                    .desired_width(f32::INFINITY),
                            )
                            .changed()
                        {
                            w.props.items = buf.lines().map(|s| s.to_string()).collect();
                            if w.props.selected >= w.props.items.len() {
                                w.props.selected = w.props.items.len().saturating_sub(1);
                            }
                        }
                        if !matches!(w.kind, WidgetKind::Tree) && !w.props.items.is_empty() {
                            ui.horizontal(|ui| {
                                ui.label("Selected index");
                                ui.add(
                                    egui::DragValue::new(&mut w.props.selected)
                                        .range(0..=w.props.items.len().saturating_sub(1)),
                                );
                            });
                        }
                    }
                    WidgetKind::CollapsingHeader => {
                        ui.checkbox(&mut w.props.checked, "open by default");
                    }
                    WidgetKind::DatePicker => {
                        ui.horizontal(|ui| {
                            ui.label("Year");
                            ui.add(egui::DragValue::new(&mut w.props.year));
                            ui.label("Month");
                            ui.add(egui::DragValue::new(&mut w.props.month).range(1..=12));
                            ui.label("Day");
                            ui.add(egui::DragValue::new(&mut w.props.day).range(1..=31));
                        });
                    }
                    WidgetKind::AngleSelector => {
                        ui.add(
                            egui::Slider::new(&mut w.props.value, w.props.min..=w.props.max)
                                .text("value (deg)"),
                        );
                        ui.add(
                            egui::Slider::new(&mut w.props.min, -1080.0..=w.props.max)
                                .text("min (deg)"),
                        );
                        ui.add(
                            egui::Slider::new(&mut w.props.max, w.props.min..=1080.0)
                                .text("max (deg)"),
                        );
                    }
                    WidgetKind::DragValue => {
                        ui.add(
                            egui::Slider::new(&mut w.props.value, w.props.min..=w.props.max)
                                .text("value"),
                        );
                        ui.add(
                            egui::Slider::new(&mut w.props.min, -1000.0..=w.props.max).text("min"),
                        );
                        ui.add(
                            egui::Slider::new(&mut w.props.max, w.props.min..=1000.0).text("max"),
                        );
                    }
                    WidgetKind::ColorPicker | WidgetKind::Placeholder => {
                        let mut color = Color32::from_rgba_unmultiplied(
                            w.props.color[0],
                            w.props.color[1],
                            w.props.color[2],
                            w.props.color[3],
                        );
                        ui.horizontal(|ui| {
                            ui.label("Color");
                            egui::color_picker::color_edit_button_srgba(
                                ui,
                                &mut color,
                                egui::color_picker::Alpha::OnlyBlend,
                            );
                        });
                        w.props.color = [color.r(), color.g(), color.b(), color.a()];
                    }
                    WidgetKind::Group => {
                        ui.checkbox(&mut w.props.horizontal, "horizontal layout");
                    }
                    WidgetKind::Columns => {
                        ui.horizontal(|ui| {
                            ui.label("Columns");
                            ui.add(egui::DragValue::new(&mut w.props.columns).range(1..=32));
                        });
                    }
                    WidgetKind::Grid => {
                        ui.horizontal(|ui| {
                            ui.label("Columns");
                            ui.add(egui::DragValue::new(&mut w.props.columns).range(1..=32));
                        });
                        ui.checkbox(&mut w.props.striped, "striped rows");
                    }
                    _ => {}
                }
                if w.kind.has_flow_prop() {
                    ui.checkbox(&mut w.props.flow, "flow (children placed in order)")
                        .on_hover_text(
                            "On: the children are placed one after another by the layout. \
                             Off: each child is placed at its own x/y.",
                        );
                }
                if matches!(
                    w.kind,
                    WidgetKind::TextEdit | WidgetKind::TextArea | WidgetKind::Password
                ) {
                    ui.label("Hint (shown while the value is empty)");
                    ui.add(
                        egui::TextEdit::singleline(&mut w.props.hint)
                            .id_salt(("inspector_hint", w.id)),
                    );
                }
                text_style_ui(ui, w);
                number_format_ui(ui, w);
                let fit = layout_flags_ui(ui, w);
                ui.separator();
                let pos_before = w.pos;
                let mut new_parent = None;
                let mut move_by = None;
                if let Some(hierarchy) = &hierarchy {
                    hierarchy.ui(ui, w.id, &mut new_parent, &mut move_by);
                }
                let mut new_area = None;
                ui.horizontal(|ui| {
                    ui.label("Area");
                    let mut area = w.area;
                    egui::ComboBox::from_id_salt(("area", w.id))
                        .selected_text(format!("{:?}", area))
                        .show_ui(ui, |ui| {
                            for a in [
                                DockArea::Free,
                                DockArea::Top,
                                DockArea::Bottom,
                                DockArea::Left,
                                DockArea::Right,
                                DockArea::Center,
                            ] {
                                ui.selectable_value(&mut area, a, format!("{:?}", a));
                            }
                        });
                    if area != w.area {
                        // The area of the widget and of everything nested in it changes below,
                        // where the project is at hand.
                        new_area = Some(area);
                    }
                });
                ui.label("Position / Size");
                ui.horizontal(|ui| {
                    ui.label("x");
                    ui.add(egui::DragValue::new(&mut w.pos.x));
                    ui.label("y");
                    ui.add(egui::DragValue::new(&mut w.pos.y));
                });
                ui.horizontal(|ui| {
                    ui.label("w");
                    ui.add(egui::DragValue::new(&mut w.size.x).range(16.0..=2000.0));
                    ui.label("h");
                    ui.add(egui::DragValue::new(&mut w.size.y).range(12.0..=2000.0));
                });

                ui.separator();
                ui.checkbox(&mut w.props.enabled, "enabled");
                ui.label("Tooltip (optional)");
                ui.add(
                    egui::TextEdit::singleline(&mut w.props.tooltip)
                        .id_salt(("inspector_tooltip", w.id)),
                );
                ui.label("Tooltip while disabled (optional)");
                ui.add(
                    egui::TextEdit::singleline(&mut w.props.disabled_tooltip)
                        .id_salt(("inspector_disabled_tooltip", w.id)),
                );

                ui.add_space(6.0);
                let id = w.id; // capture
                let moved = w.pos - pos_before;
                if ui.button("Delete").clicked() {
                    self.delete_widget(id);
                } else {
                    // Children keep canvas coordinates: they move and change area with their
                    // container.
                    ops::translate_descendants(&mut self.project, id, moved);
                    if let Some(area) = new_area {
                        self.move_to_area(id, area);
                    }
                    if let Some(parent) = new_parent {
                        self.set_parent_of(id, parent);
                    }
                    if let Some(delta) = move_by {
                        self.move_among_siblings(id, delta);
                    }
                    if fit {
                        self.fit_to_parent(&[id]);
                    }
                    if let Some((id, name)) = rename.take() {
                        self.rename_widget(id, name);
                    }
                }
            } else {
                ui.weak("No selection");
            }
        });
        self.name_buffer = name_buffer;
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.push_id("top_bar", |ui| {
            // Show status message if recent
            if let Some((msg, time)) = &self.status_message {
                if time.elapsed().as_secs() < 3 {
                    ui.horizontal(|ui| {
                        ui.label(msg);
                    });
                } else {
                    self.status_message = None;
                }
            }

            egui::MenuBar::new().ui(ui, |ui| {
            ui.push_id("menu_file", |ui| {
                ui.menu_button("File", |ui| {
                if ui
                    .button("New Project")
                    .on_hover_text("Create a new empty project")
                    .clicked()
                {
                    self.project = Project::default();
                    self.next_id = 1;
                    self.selected.clear();
                    self.history.clear();
                    self.current_file = None;
                    self.set_status("New project created".into());
                    ui.close_kind(egui::UiKind::Menu);
                }
                ui.separator();
                if ui
                    .button("Open...")
                    .on_hover_text("Open a project file (Ctrl+O)")
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("RAD Project", &["json", "rad"])
                        .pick_file()
                    {
                        self.load_project(path);
                    }
                    ui.close_kind(egui::UiKind::Menu);
                }
                if ui
                    .button("Save")
                    .on_hover_text("Save project (Ctrl+S)")
                    .clicked()
                {
                    if let Some(path) = self.current_file.clone() {
                        self.save_project(path);
                    } else if let Some(path) = rfd::FileDialog::new()
                        .add_filter("RAD Project", &["json", "rad"])
                        .set_file_name("project.json")
                        .save_file()
                    {
                        self.save_project(path);
                    }
                    ui.close_kind(egui::UiKind::Menu);
                }
                if ui
                    .button("Save As...")
                    .on_hover_text("Save project to a new file")
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("RAD Project", &["json", "rad"])
                        .set_file_name("project.json")
                        .save_file()
                    {
                        self.save_project(path);
                    }
                    ui.close_kind(egui::UiKind::Menu);
                }
                ui.separator();
                if ui
                    .button("Generate Code")
                    .on_hover_text("Generate Rust code (Ctrl+G)")
                    .clicked()
                {
                    self.show_generated(self.generate_code());
                    ui.close_kind(egui::UiKind::Menu);
                }
                if ui
                    .button("Export JSON")
                    .on_hover_text("Export project as JSON to the editor")
                    .clicked()
                {
                    if let Ok(s) = self.project.to_json() {
                        self.show_generated(s);
                    }
                    ui.close_kind(egui::UiKind::Menu);
                }
                if ui
                    .button("Import JSON")
                    .on_hover_text("Import project from the editor below")
                    .clicked()
                {
                    match Project::from_json(&self.generated) {
                        Ok(p) => {
                            self.project = p;
                            self.normalize_project_widget_ids();
                            self.selected.clear();
                            self.history.clear();
                        }
                        Err(e) => self.set_status(format!("Import failed: {}", e)),
                    }
                    ui.close_kind(egui::UiKind::Menu);
                }
                });
            });

            ui.push_id("menu_edit", |ui| {
                ui.menu_button("Edit", |ui| {
                let can_undo = self.history.can_undo();
                if ui
                    .add_enabled(can_undo, egui::Button::new("Undo"))
                    .on_hover_text("Undo last change (Ctrl+Z)")
                    .clicked()
                {
                    self.undo();
                    ui.close_kind(egui::UiKind::Menu);
                }
                let can_redo = self.history.can_redo();
                if ui
                    .add_enabled(can_redo, egui::Button::new("Redo"))
                    .on_hover_text("Redo last undone change (Ctrl+Y or Ctrl+Shift+Z)")
                    .clicked()
                {
                    self.redo();
                    ui.close_kind(egui::UiKind::Menu);
                }
                ui.separator();
                let has_selection = !self.selected.is_empty();
                let _multi_selected = self.selected.len() > 1;

                ui.add_enabled_ui(has_selection, |ui| {
                    if ui
                        .button("Delete")
                        .on_hover_text("Delete selected (Del)")
                        .clicked()
                    {
                        self.delete_selected();
                        ui.close_kind(egui::UiKind::Menu);
                    }
                    if ui
                        .button("Duplicate")
                        .on_hover_text("Duplicate selected (Ctrl+D)")
                        .clicked()
                    {
                        self.duplicate_selected();
                        ui.close_kind(egui::UiKind::Menu);
                    }
                    if ui
                        .button("Copy")
                        .on_hover_text("Copy selected (Ctrl+C)")
                        .clicked()
                    {
                        self.copy_selected();
                        ui.close_kind(egui::UiKind::Menu);
                    }
                });
                if ui
                    .add_enabled(!self.clipboard.is_empty(), egui::Button::new("Paste"))
                    .on_hover_text("Paste from clipboard (Ctrl+V)")
                    .clicked()
                {
                    self.paste();
                    ui.close_kind(egui::UiKind::Menu);
                }
                ui.separator();
                if ui
                    .button("Select All")
                    .on_hover_text("Select all widgets")
                    .clicked()
                {
                    self.selected = self.project.widgets.iter().map(|w| w.id).collect();
                    ui.close_kind(egui::UiKind::Menu);
                }
                if ui
                    .add_enabled(has_selection, egui::Button::new("Deselect All"))
                    .on_hover_text("Clear selection")
                    .clicked()
                {
                    self.selected.clear();
                    ui.close_kind(egui::UiKind::Menu);
                }
                });
            });

            // Alignment menu (only enabled with multi-select)
            ui.push_id("menu_align", |ui| {
                ui.menu_button("Align", |ui| {
                let multi_selected = self.selected.len() > 1;
                ui.add_enabled_ui(multi_selected, |ui| {
                    ui.label("Horizontal:");
                    if ui
                        .button("⬅ Left")
                        .on_hover_text("Align left edges")
                        .clicked()
                    {
                        self.align_left();
                        ui.close_kind(egui::UiKind::Menu);
                    }
                    if ui
                        .button("⬌ Center")
                        .on_hover_text("Align centers horizontally")
                        .clicked()
                    {
                        self.align_center_h();
                        ui.close_kind(egui::UiKind::Menu);
                    }
                    if ui
                        .button("➡ Right")
                        .on_hover_text("Align right edges")
                        .clicked()
                    {
                        self.align_right();
                        ui.close_kind(egui::UiKind::Menu);
                    }
                    ui.separator();
                    ui.label("Vertical:");
                    if ui
                        .button("⬆ Top")
                        .on_hover_text("Align top edges")
                        .clicked()
                    {
                        self.align_top();
                        ui.close_kind(egui::UiKind::Menu);
                    }
                    if ui
                        .button("⬍ Middle")
                        .on_hover_text("Align centers vertically")
                        .clicked()
                    {
                        self.align_center_v();
                        ui.close_kind(egui::UiKind::Menu);
                    }
                    if ui
                        .button("⬇ Bottom")
                        .on_hover_text("Align bottom edges")
                        .clicked()
                    {
                        self.align_bottom();
                        ui.close_kind(egui::UiKind::Menu);
                    }
                    ui.separator();
                    ui.label("Distribute:");
                    if ui
                        .button("↔ Horizontal")
                        .on_hover_text("Distribute evenly horizontally")
                        .clicked()
                    {
                        self.distribute_horizontal();
                        ui.close_kind(egui::UiKind::Menu);
                    }
                    if ui
                        .button("↕ Vertical")
                        .on_hover_text("Distribute evenly vertically")
                        .clicked()
                    {
                        self.distribute_vertical();
                        ui.close_kind(egui::UiKind::Menu);
                    }
                    ui.separator();
                    ui.label("Size:");
                    if ui
                        .button("Match Width")
                        .on_hover_text("Make all same width")
                        .clicked()
                    {
                        self.match_width();
                        ui.close_kind(egui::UiKind::Menu);
                    }
                    if ui
                        .button("Match Height")
                        .on_hover_text("Make all same height")
                        .clicked()
                    {
                        self.match_height();
                        ui.close_kind(egui::UiKind::Menu);
                    }
                });
                if !multi_selected {
                    ui.label("Select 2+ widgets to align");
                }
                ui.separator();
                if ui
                    .add_enabled(!self.selected.is_empty(), egui::Button::new("Fit to parent"))
                    .on_hover_text(
                        "Place each selected widget at the content origin of its parent and give \
                         it the content size (the canvas for a root)",
                    )
                    .clicked()
                {
                    self.fit_selected_to_parent();
                    ui.close_kind(egui::UiKind::Menu);
                }
            });
            });

            ui.push_id("menu_view", |ui| {
                ui.menu_button("View", |ui| {
                ui.checkbox(&mut self.palette_open, "Show Palette");
                ui.checkbox(&mut self.show_grid, "Show Grid");
                if ui
                    .button("Fit canvas to view")
                    .on_hover_text("Size the canvas to the visible central area")
                    .clicked()
                {
                    self.fit_canvas_to_view();
                    ui.close_kind(egui::UiKind::Menu);
                }
                ui.checkbox(&mut self.syntax_highlighting, "Syntax Highlighting")
                    .on_hover_text("Enable syntax highlighting in code output");
                ui.separator();
                ui.checkbox(&mut self.preview_mode, "Preview Mode (F5)")
                    .on_hover_text("Toggle preview mode: interact with widgets without selection handles");
            });
            });

            ui.push_id("menu_settings", |ui| {
                ui.menu_button("Settings", |ui| {
                ui.horizontal(|ui| {
                    ui.label("Grid Size");
                    ui.add(egui::DragValue::new(&mut self.grid_size).range(1.0..=64.0));
                });
                ui.checkbox(&mut self.snap_to_grid, "Snap to grid")
                    .on_hover_text("Snap dragged and dropped widgets to the grid (hold Alt while dragging to skip)");
                ui.horizontal(|ui| {
                    ui.label("Canvas size");
                    ui.add(egui::DragValue::new(&mut self.project.canvas_size.x));
                    ui.add(egui::DragValue::new(&mut self.project.canvas_size.y));
                });
                ui.separator();
                ui.strong("Panels");
                ui.add_space(4.0);
                ui.checkbox(&mut self.project.panel_top_enabled, "Top");
                ui.checkbox(&mut self.project.panel_bottom_enabled, "Bottom");
                ui.checkbox(&mut self.project.panel_left_enabled, "Left");
                ui.checkbox(&mut self.project.panel_right_enabled, "Right");
                ui.separator();
                ui.strong("Code Generation");
                ui.add_space(4.0);
                ui.checkbox(&mut self.auto_generate, "Auto-generate code")
                    .on_hover_text("Automatically regenerate code when widgets change");
                ui.checkbox(&mut self.codegen_comments, "Include comments")
                    .on_hover_text("Add explanatory comments to generated code");
                ui.separator();
                ui.label(format!(
                    "Output format: {}",
                    self.codegen_format.display_name()
                ));
                ui.selectable_value(
                    &mut self.codegen_format,
                    CodeGenFormat::SingleFile,
                    "Single File",
                );
                ui.selectable_value(
                    &mut self.codegen_format,
                    CodeGenFormat::SeparateFiles,
                    "Separate Files",
                );
                ui.selectable_value(
                    &mut self.codegen_format,
                    CodeGenFormat::UiOnly,
                    "UI Function Only",
                );
                });
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Generate Code").on_hover_text("Ctrl+G").clicked() {
                    self.show_generated(self.generate_code());
                }
                // Preview/Edit mode toggle button
                ui.separator();
                let mode_label = if self.preview_mode { "Preview" } else { "Edit" };
                let mode_color = if self.preview_mode {
                    Color32::from_rgb(100, 180, 100) // Green for preview
                } else {
                    Color32::from_rgb(100, 160, 255) // Blue for edit
                };
                if ui
                    .add(
                        egui::Button::new(egui::RichText::new(mode_label).color(mode_color))
                            .min_size(vec2(60.0, 0.0)),
                    )
                    .on_hover_text("Toggle Preview/Edit mode (F5)")
                    .clicked()
                {
                    self.preview_mode = !self.preview_mode;
                }
                // Show selection count
                if !self.selected.is_empty() {
                    ui.separator();
                    ui.label(format!("{} selected", self.selected.len()));
                }
            });
            });
        });
    }

    // Alignment functions
    /// Refuses a layout operation on children of a flow container: tells the user why.
    fn refuse_flow_children(&mut self, operation: &str) -> bool {
        match ops::flow_child_refusal(&self.project, &self.selected, operation) {
            Some(message) => {
                self.set_status(message);
                true
            }
            None => false,
        }
    }

    fn align(&mut self, how: Align) {
        if self.selected.len() < 2 || self.refuse_flow_children("align") {
            return;
        }
        self.push_undo();
        ops::align_widgets(&mut self.project, &self.selected, how);
    }

    fn align_left(&mut self) {
        self.align(Align::Left);
    }

    fn align_right(&mut self) {
        self.align(Align::Right);
    }

    fn align_center_h(&mut self) {
        self.align(Align::CenterHorizontal);
    }

    fn align_top(&mut self) {
        self.align(Align::Top);
    }

    fn align_bottom(&mut self) {
        self.align(Align::Bottom);
    }

    fn align_center_v(&mut self) {
        self.align(Align::CenterVertical);
    }

    /// Fit to parent ([`ops::fit_to_parent`]) of the widgets `ids` as one undo step: each takes
    /// the content of its parent, a root the Canvas or the room of its dock panel in the last
    /// frame. Refused with a message for a child of a flow container.
    fn fit_to_parent(&mut self, ids: &[WidgetId]) {
        if ids.is_empty() {
            return;
        }
        let areas = self.areas;
        let canvas = self.project.canvas_size;
        let room = move |area: DockArea| match area {
            DockArea::Center | DockArea::Free => Some(canvas),
            _ => areas.geometry(area).map(|g| g.room),
        };
        let before = self.current_snapshot();
        match ops::fit_to_parent(&mut self.project, ids, room) {
            Ok(_) => {
                if self.project != before.project {
                    self.history.push(before);
                }
            }
            Err(message) => self.set_status(message),
        }
    }

    fn fit_selected_to_parent(&mut self) {
        let selected = self.selected.clone();
        self.fit_to_parent(&selected);
    }

    fn distribute(&mut self, axis: Axis) {
        if self.selected.len() < 3 || self.refuse_flow_children("distribute") {
            return;
        }
        self.push_undo();
        ops::distribute_widgets(&mut self.project, &self.selected, axis);
    }

    fn distribute_horizontal(&mut self) {
        self.distribute(Axis::Horizontal);
    }

    fn distribute_vertical(&mut self) {
        self.distribute(Axis::Vertical);
    }

    fn match_size(&mut self, what: MatchSize) {
        if self.selected.len() < 2 || self.refuse_flow_children("match the size of") {
            return;
        }
        self.push_undo();
        // Uses the size of the first selected widget
        ops::match_widget_size(&mut self.project, &self.selected, what);
    }

    fn match_width(&mut self) {
        self.match_size(MatchSize::Width);
    }

    fn match_height(&mut self) {
        self.match_size(MatchSize::Height);
    }

    fn generated_panel(&mut self, ui: &mut egui::Ui) {
        ui.push_id("generated_panel", |ui| {
            ui.horizontal(|ui| {
                ui.heading("Generated Output");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.checkbox(&mut self.syntax_highlighting, "Syntax Highlighting")
                        .on_hover_text(
                            "Toggle syntax highlighting (may affect performance with large code)",
                        );
                });
            });
            ui.label("Rust code (or JSON export) will appear here. Copy-paste into your app.");

            // A scrollable viewport for the generated text:
            egui::ScrollArea::vertical()
                .id_salt("generated_output_scroll")
                .max_height(280.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if self.syntax_highlighting && !self.generated.is_empty() {
                        // Display with syntax highlighting (read-only view)
                        let job = self.highlighter.layout_job(&self.generated);
                        ui.add(egui::Label::new(job).selectable(true));
                    } else {
                        // Plain text editor (editable)
                        let editor = egui::TextEdit::multiline(&mut self.generated)
                            .id_salt("generated_output_editor")
                            .code_editor()
                            .lock_focus(true)
                            .desired_rows(18)
                            .desired_width(f32::INFINITY);
                        ui.add(editor);
                    }
                });
        });
    }

    /// Puts `text` in the output and shows the Code tab, so a generation or an export is seen.
    fn show_generated(&mut self, text: String) {
        self.generated = text;
        self.right_panel_tab = 1;
    }

    fn generate_code(&self) -> String {
        codegen::generate(
            &self.project,
            &CodegenOptions {
                format: self.codegen_format,
                comments: self.codegen_comments,
            },
        )
    }
}

/// The kinds whose text the text styling props (colour, size, weak, strong, italics) apply to.
const fn uses_text_style(kind: WidgetKind) -> bool {
    matches!(
        kind,
        WidgetKind::Label
            | WidgetKind::Heading
            | WidgetKind::Small
            | WidgetKind::Monospace
            | WidgetKind::Button
            | WidgetKind::ImageTextButton
            | WidgetKind::Checkbox
            | WidgetKind::SelectableLabel
            | WidgetKind::Link
            | WidgetKind::CollapsingHeader
            | WidgetKind::Group
    )
}

/// An optional value edited with a checkbox that turns it on (starting at `default`) and `edit`
/// for the value while it is on.
fn optional_ui<T: Copy>(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut Option<T>,
    default: T,
    edit: impl FnOnce(&mut egui::Ui, &mut T),
) {
    ui.horizontal(|ui| {
        let mut on = value.is_some();
        if ui.checkbox(&mut on, label).changed() {
            *value = on.then_some(default);
        }
        if let Some(v) = value {
            edit(ui, v);
        }
    });
}

/// The text styling props of the text kinds.
fn text_style_ui(ui: &mut egui::Ui, w: &mut Widget) {
    if !uses_text_style(w.kind) {
        return;
    }
    let p = &mut w.props;
    ui.add_space(4.0);
    ui.label("Text style");
    optional_ui(
        ui,
        "color",
        &mut p.text_color,
        [255, 255, 255, 255],
        |ui, c| {
            let mut color = Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]);
            egui::color_picker::color_edit_button_srgba(
                ui,
                &mut color,
                egui::color_picker::Alpha::OnlyBlend,
            );
            *c = [color.r(), color.g(), color.b(), color.a()];
        },
    );
    optional_ui(ui, "size", &mut p.text_size, 14.0, |ui, size| {
        ui.add(egui::DragValue::new(size).range(1.0..=200.0).speed(0.25));
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut p.weak, "weak");
        ui.checkbox(&mut p.strong, "strong");
        ui.checkbox(&mut p.italics, "italics");
    });
}

/// The "Layout" block: the Fill, Lock and aspect flags, and the Fit to parent button. Returns
/// whether Fit to parent was clicked: the caller fits the widget once the inspector lets go of it.
fn layout_flags_ui(ui: &mut egui::Ui, w: &mut Widget) -> bool {
    let p = &mut w.props;
    ui.add_space(4.0);
    ui.label("Layout");
    ui.checkbox(&mut p.fill_width, "Fill width").on_hover_text(
        "Stretch from x to the right edge of the parent's content (the canvas for a root); \
         in a flow, take the width left. The generated code follows the window.",
    );
    ui.checkbox(&mut p.fill_height, "Fill height")
        .on_hover_text(
            "Stretch from y to the bottom of the parent's content (the canvas for a root); \
         in a flow, take the height left. The generated code follows the window.",
        );
    ui.checkbox(&mut p.lock_position, "Lock position");
    ui.checkbox(&mut p.lock_size, "Lock size");
    ui.checkbox(&mut p.keep_aspect, "Keep aspect ratio");
    ui.button("Fit to parent")
        .on_hover_text("Place at the content origin of the parent and take its content size, once")
        .clicked()
}

/// The number format props of the Slider and the DragValue.
fn number_format_ui(ui: &mut egui::Ui, w: &mut Widget) {
    let is_slider = w.kind == WidgetKind::Slider;
    if !is_slider && w.kind != WidgetKind::DragValue {
        return;
    }
    let p = &mut w.props;
    ui.add_space(4.0);
    ui.label("Number format");
    ui.horizontal(|ui| {
        ui.label("prefix");
        ui.add(
            egui::TextEdit::singleline(&mut p.prefix)
                .id_salt(("inspector_prefix", w.id))
                .desired_width(60.0),
        );
        ui.label("suffix");
        ui.add(
            egui::TextEdit::singleline(&mut p.suffix)
                .id_salt(("inspector_suffix", w.id))
                .desired_width(60.0),
        );
    });
    optional_ui(ui, "decimals", &mut p.decimals, 2, |ui, decimals| {
        ui.add(egui::DragValue::new(decimals).range(0..=15));
    });
    if is_slider {
        optional_ui(ui, "step", &mut p.step, 1.0, |ui, step| {
            ui.add(
                egui::DragValue::new(step)
                    .range(0.000_001..=1_000_000.0)
                    .speed(0.01),
            );
        });
        ui.checkbox(&mut p.logarithmic, "logarithmic");
    } else {
        ui.horizontal(|ui| {
            ui.label("drag speed");
            ui.add(
                egui::DragValue::new(&mut p.speed)
                    .range(0.000_001..=1_000_000.0)
                    .speed(0.01),
            );
        });
    }
}

/// Where a widget stands in the tree of the project: what the parent picker and the Move up and
/// Move down buttons of the inspector show.
struct Hierarchy {
    /// The container the widget is nested in.
    parent: Option<WidgetId>,
    /// The containers it can be nested in, with the label of each.
    candidates: Vec<(WidgetId, String)>,
    /// Its place among its siblings, and how many there are.
    index: usize,
    count: usize,
}

impl Hierarchy {
    fn of(project: &Project, id: WidgetId) -> Option<Self> {
        let (index, count) = ops::sibling_position(project, id)?;
        let names = project.names();
        let label = |id: WidgetId| {
            let at = project.widgets.iter().position(|w| w.id == id);
            match at {
                Some(at) => format!(
                    "{} ({})",
                    names[at],
                    project.widgets[at].kind.display_name()
                ),
                None => id.to_string(),
            }
        };
        Some(Self {
            parent: project.parent_of(id).map(|p| p.id),
            candidates: ops::parent_candidates(project, id)
                .into_iter()
                .map(|candidate| (candidate, label(candidate)))
                .collect(),
            index,
            count,
        })
    }

    /// Shows the Parent picker and the Move up and Move down buttons. A choice is stored in
    /// `new_parent` (the outer `Option` is whether the user chose, the inner one is the choice:
    /// `None` makes the widget a root) or `move_by`, for the caller to apply.
    fn ui(
        &self,
        ui: &mut egui::Ui,
        id: WidgetId,
        new_parent: &mut Option<Option<WidgetId>>,
        move_by: &mut Option<isize>,
    ) {
        let current = self
            .parent
            .and_then(|parent| self.candidates.iter().find(|(c, _)| *c == parent))
            .map_or("None", |(_, label)| label.as_str());
        ui.horizontal(|ui| {
            ui.label("Parent");
            egui::ComboBox::from_id_salt(("parent", id))
                .selected_text(current)
                .show_ui(ui, |ui| {
                    if ui.selectable_label(self.parent.is_none(), "None").clicked()
                        && self.parent.is_some()
                    {
                        *new_parent = Some(None);
                    }
                    for (candidate, label) in &self.candidates {
                        let is_current = self.parent == Some(*candidate);
                        if ui.selectable_label(is_current, label).clicked() && !is_current {
                            *new_parent = Some(Some(*candidate));
                        }
                    }
                });
        });
        ui.horizontal(|ui| {
            ui.label(format!("Order {} of {}", self.index + 1, self.count));
            if ui
                .add_enabled(self.index > 0, egui::Button::new("Move up"))
                .on_hover_text("Earlier among the siblings (the order of a flow)")
                .clicked()
            {
                *move_by = Some(-1);
            }
            if ui
                .add_enabled(self.index + 1 < self.count, egui::Button::new("Move down"))
                .on_hover_text("Later among the siblings (the order of a flow)")
                .clicked()
            {
                *move_by = Some(1);
            }
        });
    }
}

impl eframe::App for RadBuilderApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.run_frame(ctx);
    }
}

impl RadBuilderApp {
    /// One frame of the application: shortcuts, panels, canvas and the undo history. It needs no
    /// `eframe::Frame`, so tests run it in a headless [`egui::Context`].
    fn run_frame(&mut self, ctx: &egui::Context) {
        let snapshot_before_frame = self.current_snapshot();
        let history_before_frame = self.history.revision();

        // Keyboard shortcuts - check input first, then apply changes
        let wants_kb = ctx.wants_keyboard_input();
        let (
            undo_pressed,
            redo_pressed,
            delete_pressed,
            duplicate_pressed,
            generate_pressed,
            copy_pressed,
            paste_pressed,
            arrow_up,
            arrow_down,
            arrow_left,
            arrow_right,
            bring_front,
            send_back,
            toggle_preview,
        ) = ctx.input(|i| {
            let undo = !wants_kb
                && i.modifiers.command
                && !i.modifiers.shift
                && i.key_pressed(egui::Key::Z);
            let redo = !wants_kb
                && ((i.modifiers.command && i.key_pressed(egui::Key::Y))
                    || (i.modifiers.command && i.modifiers.shift && i.key_pressed(egui::Key::Z)));
            let del = !wants_kb
                && (i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace));
            let dup = !wants_kb && i.modifiers.command && i.key_pressed(egui::Key::D);
            let gencode = !wants_kb && i.modifiers.command && i.key_pressed(egui::Key::G);
            let copy = !wants_kb && i.modifiers.command && i.key_pressed(egui::Key::C);
            let paste = !wants_kb && i.modifiers.command && i.key_pressed(egui::Key::V);
            // Arrow keys for nudging
            let up = !wants_kb && i.key_pressed(egui::Key::ArrowUp);
            let down = !wants_kb && i.key_pressed(egui::Key::ArrowDown);
            let left = !wants_kb && i.key_pressed(egui::Key::ArrowLeft);
            let right = !wants_kb && i.key_pressed(egui::Key::ArrowRight);
            // Z-order: ] = bring to front, [ = send to back
            let front = !wants_kb && i.key_pressed(egui::Key::CloseBracket);
            let back = !wants_kb && i.key_pressed(egui::Key::OpenBracket);
            // F5: Toggle preview mode
            let preview = i.key_pressed(egui::Key::F5);
            (
                undo, redo, del, dup, gencode, copy, paste, up, down, left, right, front, back,
                preview,
            )
        });

        // Undo / Redo
        if undo_pressed {
            self.undo();
        }
        if redo_pressed {
            self.redo();
        }

        // F5: Toggle preview mode
        if toggle_preview {
            self.preview_mode = !self.preview_mode;
        }

        // Delete selected widgets
        if delete_pressed && !self.selected.is_empty() {
            self.delete_selected();
        }

        // Arrow keys: Nudge all selected widgets
        if !self.selected.is_empty() && (arrow_up || arrow_down || arrow_left || arrow_right) {
            let nudge = if self.snap_to_grid {
                self.grid_size.max(1.0)
            } else {
                1.0
            };
            let step = vec2(
                if arrow_right { nudge } else { 0.0 } - if arrow_left { nudge } else { 0.0 },
                if arrow_down { nudge } else { 0.0 } - if arrow_up { nudge } else { 0.0 },
            );
            self.nudge_selected(step);
        }

        // Z-order controls (apply to all selected)
        if bring_front && !self.selected.is_empty() {
            self.push_undo();
            let max_z = self.project.widgets.iter().map(|w| w.z).max().unwrap_or(0);
            let selected_ids: Vec<_> = self.selected.clone();
            for (i, sel_id) in selected_ids.iter().enumerate() {
                if let Some(w) = self.project.widgets.iter_mut().find(|w| w.id == *sel_id) {
                    w.z = max_z + 1 + i as i32;
                }
            }
        }
        if send_back && !self.selected.is_empty() {
            self.push_undo();
            let min_z = self.project.widgets.iter().map(|w| w.z).min().unwrap_or(0);
            let selected_ids: Vec<_> = self.selected.clone();
            for (i, sel_id) in selected_ids.iter().enumerate() {
                if let Some(w) = self.project.widgets.iter_mut().find(|w| w.id == *sel_id) {
                    w.z = min_z - 1 - i as i32;
                }
            }
        }

        // Ctrl+C: Copy first selected widget, with everything nested in it
        if copy_pressed {
            self.copy_selected();
        }

        // Ctrl+V: Paste widget from clipboard
        if paste_pressed && !self.clipboard.is_empty() {
            self.paste();
        }

        // Ctrl+D: Duplicate all selected widgets
        if duplicate_pressed && !self.selected.is_empty() {
            self.duplicate_selected();
        }

        // Ctrl+G: Generate code
        if generate_pressed {
            self.show_generated(self.generate_code());
        }

        egui::TopBottomPanel::top("menubar").show(ctx, |ui| self.top_bar(ui));
        if self.palette_open {
            egui::SidePanel::left("palette")
                .resizable(true)
                .show(ctx, |ui| {
                    self.palette_ui(ui);
                });
        }
        egui::SidePanel::right("inspector")
            .default_width(260.0)
            .show(ctx, |ui| {
                // Tab bar for right panel
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(self.right_panel_tab == 0, "Inspector")
                        .clicked()
                    {
                        self.right_panel_tab = 0;
                    }
                    if ui
                        .selectable_label(self.right_panel_tab == 1, "Code")
                        .clicked()
                    {
                        self.right_panel_tab = 1;
                    }
                });
                ui.separator();

                match self.right_panel_tab {
                    0 => self.inspector_ui(ui),
                    1 => self.generated_panel(ui),
                    _ => {}
                }
            });

        self.preview_panels_ui(ctx);

        // Auto-generate code if enabled and widgets exist
        if self.auto_generate && !self.project.widgets.is_empty() {
            self.generated = self.generate_code();
        }

        if self.spawning.is_some() {
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        }

        // Interactive history commit (canvas dragging, resize handles, inspector edits)
        let pointer_down = ctx.input(|i| i.pointer.any_down());
        let kb_active = ctx.wants_keyboard_input();
        if pointer_down || kb_active {
            if self.project != snapshot_before_frame.project {
                self.history.set_pending_if_none(snapshot_before_frame);
            }
        } else {
            let was_pending = self.history.has_pending();
            self.history.commit_pending_if_changed(&self.project);
            // A click changes the project in the frame the button is released, when no button is
            // down any more: a toggled checkbox, a chosen entry of a list. That is a step of its
            // own, unless the frame already took one (an operation, an undo) or ended a drag.
            if !was_pending
                && self.history.revision() == history_before_frame
                && self.project != snapshot_before_frame.project
            {
                self.history.push(snapshot_before_frame);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AREA_HIGHLIGHT, CodeGenFormat, RadBuilderApp};
    use crate::project::Project;
    use crate::widget::{DockArea, Widget, WidgetId, WidgetKind};
    use egui::{Color32, Event, PointerButton, Pos2, Rect, pos2, vec2};

    /// A widget of `kind` in the Free area, nested in `parent`. A container places its children
    /// by their x/y, unless a test sets `flow`.
    fn widget(id: u64, kind: WidgetKind, pos: Pos2, parent: Option<u64>) -> Widget {
        let mut props = kind.default_props();
        props.flow = false;
        Widget {
            id: WidgetId::new(id),
            kind,
            pos,
            size: kind.default_size(),
            z: id as i32,
            area: DockArea::Free,
            props,
            parent: parent.map(WidgetId::new),
            name: None,
        }
    }

    /// 1 Group (100, 100) > [2 Label (120, 140), 3 CollapsingHeader (120, 180) > 4 Button
    /// (150, 230)]; 5 Label (600, 100). The Group has the highest z.
    fn nested_app() -> RadBuilderApp {
        let mut group = widget(1, WidgetKind::Group, pos2(100.0, 100.0), None);
        group.z = 90;
        let mut app = RadBuilderApp {
            project: Project {
                widgets: vec![
                    group,
                    widget(2, WidgetKind::Label, pos2(120.0, 140.0), Some(1)),
                    widget(3, WidgetKind::CollapsingHeader, pos2(120.0, 180.0), Some(1)),
                    widget(4, WidgetKind::Button, pos2(150.0, 230.0), Some(3)),
                    widget(5, WidgetKind::Label, pos2(600.0, 100.0), None),
                ],
                ..Project::default()
            },
            grid_size: 1.0,
            snap_to_grid: false,
            ..RadBuilderApp::default()
        };
        app.next_id = 6;
        app
    }

    /// The text painted by a frame, with where it starts.
    fn painted_text(output: &egui::FullOutput) -> Vec<(String, Pos2)> {
        fn walk(shape: &egui::Shape, out: &mut Vec<(String, Pos2)>) {
            match shape {
                egui::Shape::Text(text) => out.push((text.galley.text().to_owned(), text.pos)),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        for clipped in &output.shapes {
            walk(&clipped.shape, &mut out);
        }
        out
    }

    /// A frame of headless input of `size` at `time`, with `events`.
    fn input(size: egui::Vec2, time: f64, events: Vec<Event>) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(time),
            predicted_dt: 0.1,
            events,
            ..Default::default()
        }
    }

    /// Runs one headless frame of the canvas with `events`; returns the text it painted.
    fn canvas_frame(
        app: &mut RadBuilderApp,
        ctx: &egui::Context,
        time: f64,
        events: Vec<Event>,
    ) -> Vec<(String, Pos2)> {
        let output = ctx.run(input(vec2(1000.0, 800.0), time, events), |ctx| {
            app.preview_panels_ui(ctx);
        });
        painted_text(&output)
    }

    /// Runs one headless frame of the inspector with `events`; returns the text it painted.
    fn inspector_frame(
        app: &mut RadBuilderApp,
        ctx: &egui::Context,
        time: f64,
        events: Vec<Event>,
    ) -> Vec<(String, Pos2)> {
        // Tall enough for the whole inspector of a container.
        let output = ctx.run(input(vec2(600.0, 3000.0), time, events), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.inspector_ui(ui));
        });
        painted_text(&output)
    }

    fn button(pressed: bool, at: Pos2) -> Event {
        Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }

    /// Clicks the text `label` of the inspector (a button, or the entry of a list), and runs a
    /// frame after the click.
    fn click_text(app: &mut RadBuilderApp, ctx: &egui::Context, time: &mut f64, label: &str) {
        let texts = inspector_frame(app, ctx, *time, Vec::new());
        *time += 0.1;
        let (_, at) = texts
            .iter()
            .rev()
            .find(|(text, _)| text == label)
            .unwrap_or_else(|| panic!("the inspector shows no {label:?}: {texts:?}"));
        let at = *at + vec2(4.0, 4.0);
        for events in [
            vec![Event::PointerMoved(at)],
            vec![button(true, at)],
            vec![button(false, at)],
            Vec::new(),
        ] {
            inspector_frame(app, ctx, *time, events);
            *time += 0.1;
        }
    }

    /// Runs one headless frame of the whole application (`run_frame`: panels, canvas, undo
    /// history) with `events`; returns the text it painted.
    fn app_frame(
        app: &mut RadBuilderApp,
        ctx: &egui::Context,
        time: f64,
        events: Vec<Event>,
    ) -> Vec<(String, Pos2)> {
        let output = ctx.run(input(vec2(1600.0, 1200.0), time, events), |ctx| {
            app.run_frame(ctx)
        });
        painted_text(&output)
    }

    /// Where the text `label` of the application lies after a few frames without input (the last
    /// one painted, as the inspector comes after the menus).
    fn app_text(app: &mut RadBuilderApp, ctx: &egui::Context, time: &mut f64, label: &str) -> Pos2 {
        let mut texts = Vec::new();
        for _ in 0..3 {
            texts = app_frame(app, ctx, *time, Vec::new());
            *time += 0.1;
        }
        texts
            .iter()
            .rev()
            .find(|(text, _)| text == label)
            .map(|(_, at)| *at)
            .unwrap_or_else(|| panic!("the application shows no {label:?}: {texts:?}"))
    }

    /// Presses on the text `label` of the application, moves the pointer by `by` in two steps and
    /// releases; a plain click when `by` is zero.
    fn app_press_drag(
        app: &mut RadBuilderApp,
        ctx: &egui::Context,
        time: &mut f64,
        label: &str,
        by: egui::Vec2,
    ) {
        let from = app_text(app, ctx, time, label) + vec2(4.0, 4.0);
        let mut frames = vec![vec![Event::PointerMoved(from)], vec![button(true, from)]];
        if by != vec2(0.0, 0.0) {
            frames.push(vec![Event::PointerMoved(from + by * 0.5)]);
            frames.push(vec![Event::PointerMoved(from + by)]);
        }
        frames.push(vec![button(false, from + by)]);
        frames.push(Vec::new());
        for events in frames {
            app_frame(app, ctx, *time, events);
            *time += 0.1;
        }
    }

    fn pos_of(app: &RadBuilderApp, id: u64) -> Pos2 {
        app.project.widget(WidgetId::new(id)).unwrap().pos
    }

    #[test]
    fn generate_code_shows_the_code_tab_with_the_generated_code() {
        let mut app = nested_app();
        let ctx = egui::Context::default();
        let mut time = 0.0;
        assert_eq!(app.right_panel_tab, 0);
        let at = app_text(&mut app, &ctx, &mut time, "Generate Code") + vec2(4.0, 4.0);
        for events in [
            vec![Event::PointerMoved(at)],
            vec![button(true, at)],
            vec![button(false, at)],
            Vec::new(),
        ] {
            app_frame(&mut app, &ctx, time, events);
            time += 0.1;
        }
        assert_eq!(app.right_panel_tab, 1, "the Code tab is shown");
        assert!(app.generated.contains("fn main"), "{}", app.generated);
        let texts = app_frame(&mut app, &ctx, time, Vec::new());
        assert!(
            texts.iter().any(|(text, _)| text == "Generated Output"),
            "the Code tab is drawn: {texts:?}"
        );
    }

    /// Presses at `from`, moves the pointer to `to` in a few frames and releases there.
    fn app_drag_points(
        app: &mut RadBuilderApp,
        ctx: &egui::Context,
        time: &mut f64,
        from: Pos2,
        to: Pos2,
    ) {
        let mut frames = vec![vec![Event::PointerMoved(from)], vec![button(true, from)]];
        for step in 1..=4 {
            frames.push(vec![Event::PointerMoved(
                from + (to - from) * step as f32 / 4.0,
            )]);
        }
        frames.push(vec![button(false, to)]);
        frames.push(Vec::new());
        for events in frames {
            app_frame(app, ctx, *time, events);
            *time += 0.1;
        }
    }

    #[test]
    fn dragging_the_canvas_corner_resizes_it_snapped_in_one_undo_step() {
        let mut app = RadBuilderApp::default();
        let ctx = egui::Context::default();
        let mut time = 0.0;
        app_text(&mut app, &ctx, &mut time, "700 × 600");
        let canvas = app.areas.center.unwrap().rect;
        let corner = canvas.max + vec2(5.0, 5.0);
        app_drag_points(
            &mut app,
            &ctx,
            &mut time,
            corner,
            corner + vec2(61.0, -45.0),
        );
        // 761 x 555 on the default grid of 8.
        assert_eq!(app.project.canvas_size, vec2(760.0, 552.0));
        app_text(&mut app, &ctx, &mut time, "760 × 552");
        assert!(app.history.can_undo());
        undo_quietly(&mut app);
        assert_eq!(app.project.canvas_size, vec2(700.0, 600.0));
        assert!(!app.history.can_undo(), "one step for the whole drag");
    }

    #[test]
    fn a_group_move_and_a_handle_resize_are_one_undo_step_each() {
        let mut app = nested_app();
        // Wide enough for the Label 5 to lie inside: a group move keeps its widgets in.
        app.project.canvas_size = vec2(900.0, 600.0);
        let before = app.project.clone();
        // The Group (with its three descendants) and the Label 5 are selected.
        app.selected = vec![WidgetId::new(1), WidgetId::new(5)];
        let ctx = egui::Context::default();
        let mut time = 0.0;
        app_text(&mut app, &ctx, &mut time, "Generate Code");
        let origin = app.areas.center.unwrap().origin;
        // The top strip of the Label, away from the handle in its middle.
        let from = origin + pos_of(&app, 5).to_vec2() + vec2(10.0, -3.0);
        app_drag_points(&mut app, &ctx, &mut time, from, from + vec2(30.0, 20.0));
        let delta = vec2(30.0, 20.0);
        for (id, was) in before.widgets.iter().map(|w| (w.id.get(), w.pos)) {
            assert_eq!(pos_of(&app, id), was + delta, "widget {id} moved once");
        }
        assert!(app.project.parent_problems().is_empty());
        undo_quietly(&mut app);
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo(), "one step for the group move");

        // The right handle of the selected Label widens it, in one step.
        app.selected = vec![WidgetId::new(5)];
        app_frame(&mut app, &ctx, time, Vec::new());
        time += 0.1;
        let rect = app.last_drawn[&WidgetId::new(5)];
        let from = crate::canvas::ResizeHandle::Right.center(rect);
        app_drag_points(&mut app, &ctx, &mut time, from, from + vec2(40.0, 9.0));
        let label = app.project.widget(WidgetId::new(5)).unwrap();
        let was = before.widget(WidgetId::new(5)).unwrap();
        assert_eq!(label.size, was.size + vec2(40.0, 0.0));
        assert_eq!(label.pos, was.pos);
        undo_quietly(&mut app);
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo(), "one step for the resize");
    }

    #[test]
    fn fit_canvas_to_view_sizes_the_canvas_to_the_central_panel_in_one_undo_step() {
        let mut app = RadBuilderApp::default();
        let ctx = egui::Context::default();
        let mut time = 0.0;
        app_press_drag(&mut app, &ctx, &mut time, "View", vec2(0.0, 0.0));
        app_press_drag(
            &mut app,
            &ctx,
            &mut time,
            "Fit canvas to view",
            vec2(0.0, 0.0),
        );
        let view = app.canvas_view.expect("the central panel was drawn");
        assert!(view.width() > 700.0 && view.height() > 600.0, "{view:?}");
        assert_eq!(app.project.canvas_size, view.size().floor());
        // The Canvas now fills the visible central area.
        app_frame(&mut app, &ctx, time, Vec::new());
        let canvas = app.areas.center.unwrap().rect;
        assert_eq!(canvas.min, view.min);
        assert!(
            (view.max - canvas.max).length() < 1.0,
            "{canvas:?} in {view:?}"
        );
        assert!(app.history.can_undo());
        undo_quietly(&mut app);
        assert_eq!(app.project.canvas_size, vec2(700.0, 600.0));
        assert!(!app.history.can_undo(), "one step");
    }

    #[test]
    fn the_canvas_keeps_the_widget_list_in_order() {
        let mut app = nested_app();
        let before: Vec<u64> = app.project.widgets.iter().map(|w| w.id.get()).collect();
        let ctx = egui::Context::default();
        for frame in 0..3 {
            canvas_frame(&mut app, &ctx, f64::from(frame) * 0.1, Vec::new());
        }
        // The Group has the highest z but the list is not sorted by z: the draw order is.
        let after: Vec<u64> = app.project.widgets.iter().map(|w| w.id.get()).collect();
        assert_eq!(after, before);
        // Root 5 (z 5) first, then root 1 (z 90) before its children.
        assert_eq!(app.project.draw_order(), vec![4, 0, 1, 2, 3]);
    }

    #[test]
    fn dragging_a_container_moves_its_descendants_by_the_same_delta() {
        let mut app = nested_app();
        let ctx = egui::Context::default();
        // The canvas starts at (8, 8); the strip above the Group's top edge is 6 points high.
        let press = pos2(8.0 + 200.0, 8.0 + 97.0);
        let moved = press + vec2(30.0, 20.0);
        canvas_frame(&mut app, &ctx, 0.0, Vec::new());
        canvas_frame(&mut app, &ctx, 0.1, vec![Event::PointerMoved(press)]);
        canvas_frame(&mut app, &ctx, 0.2, vec![button(true, press)]);
        canvas_frame(&mut app, &ctx, 0.3, vec![Event::PointerMoved(moved)]);
        canvas_frame(&mut app, &ctx, 0.4, vec![button(false, moved)]);
        canvas_frame(&mut app, &ctx, 0.5, Vec::new());

        let group = pos_of(&app, 1);
        let delta = group - pos2(100.0, 100.0);
        assert_eq!(delta, vec2(30.0, 20.0), "the Group follows the drag");
        // Everything nested in it moved by the same delta, whatever the depth ...
        assert_eq!(pos_of(&app, 2), pos2(120.0, 140.0) + delta);
        assert_eq!(pos_of(&app, 3), pos2(120.0, 180.0) + delta);
        assert_eq!(pos_of(&app, 4), pos2(150.0, 230.0) + delta);
        // ... and nothing else.
        assert_eq!(pos_of(&app, 5), pos2(600.0, 100.0));
    }

    #[test]
    fn deleting_and_duplicating_a_container_take_its_subtree_in_one_undo_step() {
        let mut app = nested_app();
        let before = app.project.clone();
        app.selected = vec![WidgetId::new(1)];
        app.duplicate_selected();
        // The copy of the Group and of its three descendants; the copy is what is selected.
        assert_eq!(app.project.widgets.len(), 5 + 4);
        assert_eq!(app.selected, vec![WidgetId::new(6)]);
        assert_eq!(app.project.descendants(WidgetId::new(6)).len(), 3);
        assert!(app.project.parent_problems().is_empty());
        app.undo();
        assert_eq!(app.project, before);

        app.selected = vec![WidgetId::new(3)];
        app.delete_selected();
        let left: Vec<u64> = app.project.widgets.iter().map(|w| w.id.get()).collect();
        assert_eq!(left, vec![1, 2, 5]);
        assert!(app.selected.is_empty());
        app.undo();
        assert_eq!(app.project, before);
    }

    #[test]
    fn the_delete_button_of_the_inspector_is_one_undo_step() {
        let mut app = nested_app();
        let before = app.project.clone();
        app.selected = vec![WidgetId::new(3)];
        let ctx = egui::Context::default();
        let mut time = 0.0;
        click_text(&mut app, &ctx, &mut time, "Delete");
        // The header and the Button inside it are gone; nothing else is.
        let left: Vec<u64> = app.project.widgets.iter().map(|w| w.id.get()).collect();
        assert_eq!(left, vec![1, 2, 5]);
        assert!(app.selected.is_empty());
        assert!(app.history.can_undo());
        app.undo();
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());
    }

    #[test]
    fn fit_to_parent_of_the_inspector_is_one_undo_step_and_refused_in_a_flow() {
        let mut app = nested_app();
        let before = app.project.clone();
        app.selected = vec![WidgetId::new(3)];
        let ctx = egui::Context::default();
        let mut time = 0.0;
        click_text(&mut app, &ctx, &mut time, "Fit to parent");
        // The header takes the content of the Group (inside its frame margin of 7), and the
        // Button in it moves along.
        let group = before.widget(WidgetId::new(1)).unwrap();
        assert_eq!(pos_of(&app, 3), group.pos + vec2(7.0, 7.0));
        assert_eq!(
            app.project.widget(WidgetId::new(3)).unwrap().size,
            group.size - vec2(14.0, 14.0)
        );
        assert_eq!(
            pos_of(&app, 4),
            pos2(150.0, 230.0) + (pos_of(&app, 3) - pos2(120.0, 180.0))
        );
        app.undo();
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());

        // A root takes the Canvas: the Align menu runs the same command on the selection.
        app.selected = vec![WidgetId::new(5)];
        app.fit_selected_to_parent();
        assert_eq!(pos_of(&app, 5), pos2(0.0, 0.0));
        assert_eq!(
            app.project.widget(WidgetId::new(5)).unwrap().size,
            app.project.canvas_size
        );
        app.undo();
        assert_eq!(app.project, before);

        // A child of a flow container is refused, with a message, and nothing changes.
        app.project.widgets[0].props.flow = true;
        let flowing = app.project.clone();
        app.selected = vec![WidgetId::new(2)];
        app.fit_selected_to_parent();
        assert_eq!(app.project, flowing);
        let message = &app.status_message.as_ref().expect("a message").0;
        assert!(message.contains("cannot fit to parent"), "{message}");
        assert!(!app.history.can_undo());
    }

    #[test]
    fn the_area_picker_of_the_inspector_is_one_undo_step() {
        let mut app = nested_app();
        app.grid_size = 10.0;
        app.snap_to_grid = true;
        app.project.widgets[0].pos = pos2(103.0, 107.0); // the Group, off the grid
        app.project.widgets[1].pos = pos2(123.0, 147.0); // its Label
        let before = app.project.clone();
        app.selected = vec![WidgetId::new(1)];
        let ctx = egui::Context::default();
        let mut time = 0.0;
        // Open the picker and choose Top.
        click_text(&mut app, &ctx, &mut time, "Free");
        click_text(&mut app, &ctx, &mut time, "Top");
        let area =
            |app: &RadBuilderApp, id: u64| app.project.widget(WidgetId::new(id)).unwrap().area;
        // The Group and everything nested in it lie in the new area, and the Group is snapped
        // to the grid with its children following.
        for id in [1, 2, 3, 4] {
            assert_eq!(area(&app, id), DockArea::Top, "widget {id}");
        }
        assert_eq!(area(&app, 5), DockArea::Free);
        assert_eq!(pos_of(&app, 1), pos2(100.0, 110.0));
        assert_eq!(pos_of(&app, 2), pos2(120.0, 150.0));
        assert!(app.project.parent_problems().is_empty());
        // One step back restores the area and the exact positions.
        app.undo();
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());
    }

    #[test]
    fn a_horizontal_group_does_not_change_how_the_canvas_draws_its_children() {
        // The canvas draws the children of a container as widgets of their own, at their canvas
        // positions, never inside the layout of the group: a horizontal group must not centre
        // them in their rects, as it would a scope inside its layout.
        let painted = |horizontal: bool, label_width: f32| {
            let mut app = nested_app();
            app.project.widgets[0].props.horizontal = horizontal;
            // The Label, much taller than its text.
            app.project.widgets[1].size = vec2(label_width, 60.0);
            app.project.widgets[1].props.text = "CHILD".to_owned();
            let ctx = egui::Context::default();
            let mut texts = Vec::new();
            for frame in 0..3 {
                texts = canvas_frame(&mut app, &ctx, f64::from(frame) * 0.1, Vec::new());
            }
            texts
        };
        let label = |texts: &[(String, Pos2)]| {
            texts
                .iter()
                .find(|(text, _)| text == "CHILD")
                .map(|(_, at)| *at)
                .expect("the label is painted")
        };
        assert_eq!(label(&painted(true, 100.0)), label(&painted(false, 100.0)));
        // The text of a label does follow the rect it is drawn in (the canvas centres it), so the
        // comparison above sees a change of layout.
        assert_ne!(label(&painted(false, 100.0)), label(&painted(false, 200.0)));
    }

    #[test]
    fn nudging_a_container_moves_its_descendants_once() {
        let mut app = nested_app();
        // The Group and the Button inside it are both selected: the Button moves with the Group,
        // not on its own as well.
        app.selected = vec![WidgetId::new(4), WidgetId::new(1)];
        app.nudge_selected(vec2(10.0, 0.0));
        assert_eq!(pos_of(&app, 1), pos2(110.0, 100.0));
        assert_eq!(pos_of(&app, 2), pos2(130.0, 140.0));
        assert_eq!(pos_of(&app, 4), pos2(160.0, 230.0));
        assert_eq!(pos_of(&app, 5), pos2(600.0, 100.0));
        // A widget does not leave the canvas through the top left corner.
        app.selected = vec![WidgetId::new(5)];
        app.nudge_selected(vec2(-1000.0, -1000.0));
        assert_eq!(pos_of(&app, 5), pos2(0.0, 0.0));
        // One step to undo each nudge.
        app.undo();
        assert_eq!(pos_of(&app, 5), pos2(600.0, 100.0));
        app.undo();
        assert_eq!(pos_of(&app, 1), pos2(100.0, 100.0));
        assert_eq!(pos_of(&app, 4), pos2(150.0, 230.0));
    }

    /// A Layout kind of `kind` at (200, 100) with a Label "FIRST" and a Label "SECOND" nested in
    /// it, at positions of their own.
    fn layout_app(kind: WidgetKind) -> RadBuilderApp {
        let mut layout = widget(1, kind, pos2(200.0, 100.0), None);
        layout.size = vec2(300.0, 120.0);
        let mut first = widget(2, WidgetKind::Label, pos2(210.0, 110.0), Some(1));
        first.props.text = "FIRST".to_owned();
        let mut second = widget(3, WidgetKind::Label, pos2(210.0, 150.0), Some(1));
        second.props.text = "SECOND".to_owned();
        let mut app = RadBuilderApp {
            project: Project {
                widgets: vec![layout, first, second],
                ..Project::default()
            },
            grid_size: 1.0,
            snap_to_grid: false,
            ..RadBuilderApp::default()
        };
        app.next_id = 4;
        app
    }

    #[test]
    fn every_layout_kind_renders_its_name_and_lays_out_its_children_on_the_canvas() {
        for kind in WidgetKind::all().iter().filter(|k| k.is_layout()) {
            let mut app = layout_app(*kind);
            let ctx = egui::Context::default();
            let mut texts = Vec::new();
            for frame in 0..3 {
                texts = canvas_frame(&mut app, &ctx, f64::from(frame) * 0.1, Vec::new());
            }
            let painted = |text: &str| texts.iter().find(|(t, _)| t == text).map(|(_, at)| *at);
            let name = painted(kind.display_name())
                .unwrap_or_else(|| panic!("{kind:?} paints no name: {texts:?}"));
            // The name sits in the outline of the layout, which starts at its own position
            // (the canvas starts at (8, 8)).
            assert_eq!(name, pos2(8.0 + 200.0 + 4.0, 8.0 + 100.0 + 2.0), "{kind:?}");
            // The children are laid out by the layout, whatever their own x/y: the first starts
            // at the corner of the layout (the Grid and the reversed row aside, which begin
            // elsewhere on the line), and they do not lie where their x/y put them.
            let first = painted("FIRST").expect("the first child is painted");
            let second = painted("SECOND").expect("the second child is painted");
            assert_ne!(
                first,
                pos2(8.0 + 210.0, 8.0 + 110.0),
                "{kind:?}: the x/y of a flow child"
            );
            match kind {
                WidgetKind::Vertical => assert!(second.y > first.y && second.x == first.x),
                WidgetKind::RightToLeft => assert!(second.x < first.x && second.y == first.y),
                WidgetKind::Grid => assert!(second.x > first.x && second.y == first.y),
                // A label in a wrapped row paints its text from the start of the row (egui
                // indents the first line inside the galley); the rects are checked in the tests
                // of the canvas.
                WidgetKind::HorizontalWrapped => {}
                _ => assert!(second.x > first.x && second.y == first.y, "{kind:?}"),
            }
            // The widget list is not reordered by drawing.
            let ids: Vec<u64> = app.project.widgets.iter().map(|w| w.id.get()).collect();
            assert_eq!(ids, vec![1, 2, 3], "{kind:?}");
        }
    }

    #[test]
    fn the_inspector_of_a_layout_kind_and_of_a_container_shows_the_flow_props() {
        let ctx = egui::Context::default();
        let mut time = 0.0;
        let mut shown = |kind: WidgetKind| {
            let mut app = layout_app(kind);
            app.selected = vec![WidgetId::new(1)];
            let mut texts = Vec::new();
            for _ in 0..2 {
                texts = inspector_frame(&mut app, &ctx, time, Vec::new());
                time += 0.1;
            }
            texts.into_iter().map(|(text, _)| text).collect::<Vec<_>>()
        };
        let has = |texts: &[String], needle: &str| texts.iter().any(|t| t.contains(needle));
        let grid = shown(WidgetKind::Grid);
        assert!(
            has(&grid, "Columns") && has(&grid, "striped rows"),
            "{grid:?}"
        );
        assert!(
            !has(&grid, "flow ("),
            "a layout kind has no flow prop: {grid:?}"
        );
        for kind in [
            WidgetKind::Horizontal,
            WidgetKind::Vertical,
            WidgetKind::HorizontalWrapped,
            WidgetKind::RightToLeft,
        ] {
            let texts = shown(kind);
            assert!(
                !has(&texts, "striped") && !has(&texts, "flow ("),
                "{kind:?}"
            );
        }
        for kind in [
            WidgetKind::Group,
            WidgetKind::CollapsingHeader,
            WidgetKind::Window,
            WidgetKind::ScrollBox,
        ] {
            let texts = shown(kind);
            assert!(has(&texts, "flow (children placed in order)"), "{kind:?}");
        }
    }

    #[test]
    fn layout_operations_on_flow_children_are_refused_with_a_message() {
        let mut app = layout_app(WidgetKind::Horizontal);
        let before = app.project.clone();
        app.selected = vec![WidgetId::new(2), WidgetId::new(3)];
        app.align_left();
        app.match_width();
        assert_eq!(app.project, before);
        assert!(
            !app.history.can_undo(),
            "a refused operation is no undo step"
        );
        let (message, _) = app.status_message.clone().expect("the user is told why");
        assert!(
            message.contains("widget 2 is a child of Horizontal 1"),
            "{message}"
        );
        // With `flow` off the Group's children are aligned as before.
        let mut app = layout_app(WidgetKind::Group);
        app.project.widgets[0].props.flow = false;
        app.project.widgets[2].pos.x = 260.0;
        app.selected = vec![WidgetId::new(2), WidgetId::new(3)];
        app.align_left();
        assert_eq!(pos_of(&app, 3).x, 210.0);
        assert!(app.history.can_undo());
    }

    #[test]
    fn the_parent_picker_offers_the_containers_that_are_no_descendants_and_is_one_undo_step() {
        let mut app = nested_app();
        app.project
            .widgets
            .push(widget(6, WidgetKind::Window, pos2(400.0, 300.0), None));
        let before = app.project.clone();
        let ctx = egui::Context::default();
        let mut time = 0.0;

        // The Group 1 holds the header 3 and, through it, the Button 4: it is offered neither
        // itself nor them, only the Window.
        let label_of = |app: &RadBuilderApp, id: u64, kind: &str| {
            format!(
                "{} ({kind})",
                app.project.name_of(WidgetId::new(id)).unwrap()
            )
        };
        let header_label = label_of(&app, 3, "Collapsing Header");
        app.selected = vec![WidgetId::new(1)];
        click_text(&mut app, &ctx, &mut time, "None");
        let texts: Vec<String> = inspector_frame(&mut app, &ctx, time, Vec::new())
            .into_iter()
            .map(|(text, _)| text)
            .collect();
        assert!(texts.contains(&"window_6 (Window)".to_owned()), "{texts:?}");
        for hidden in ["group_1 (Group)", &header_label] {
            assert!(!texts.contains(&hidden.to_owned()), "{hidden}: {texts:?}");
        }
        assert_eq!(
            crate::ops::parent_candidates(&app.project, WidgetId::new(1)),
            vec![WidgetId::new(6)]
        );

        // Nest the Label 5 in the header 3: it goes last among its children, and the area stays.
        let mut app = nested_app();
        let before_label = app.project.clone();
        app.selected = vec![WidgetId::new(5)];
        click_text(&mut app, &ctx, &mut time, "None");
        click_text(&mut app, &ctx, &mut time, &header_label);
        assert_eq!(
            app.project.widget(WidgetId::new(5)).unwrap().parent,
            Some(WidgetId::new(3))
        );
        let children: Vec<u64> = app
            .project
            .children(WidgetId::new(3))
            .iter()
            .map(|w| w.id.get())
            .collect();
        assert_eq!(children, vec![4, 5]);
        assert!(app.project.parent_problems().is_empty());
        // One step back un-nests it; there is no second step.
        app.undo();
        assert_eq!(app.project, before_label);
        assert!(!app.history.can_undo());

        // Choosing None makes a child a root, as one step again.
        app.selected = vec![WidgetId::new(2)];
        click_text(&mut app, &ctx, &mut time, "group_1 (Group)");
        click_text(&mut app, &ctx, &mut time, "None");
        assert_eq!(app.project.widget(WidgetId::new(2)).unwrap().parent, None);
        app.undo();
        assert_eq!(app.project, before_label);
        assert!(!app.history.can_undo());
        let _ = before;
    }

    #[test]
    fn renaming_a_widget_is_one_undo_step_and_a_refusal_keeps_the_name() {
        let mut app = nested_app();
        let before = app.project.clone();
        app.rename_widget(WidgetId::new(1), "settings".into());
        assert_eq!(
            app.project.name_of(WidgetId::new(1)).as_deref(),
            Some("settings")
        );
        assert_eq!(
            app.project
                .widget(WidgetId::new(1))
                .unwrap()
                .name
                .as_deref(),
            Some("settings")
        );
        app.undo();
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());
        app.redo();
        assert_eq!(
            app.project
                .widget(WidgetId::new(1))
                .unwrap()
                .name
                .as_deref(),
            Some("settings")
        );

        // A name another widget has is refused: the old name stays and the user is told.
        app.status_message = None;
        let named = app.project.clone();
        app.rename_widget(WidgetId::new(5), "settings".into());
        assert_eq!(app.project, named);
        let (message, _) = app.status_message.clone().expect("the user is told why");
        assert!(message.contains("already used"), "{message}");
        app.status_message = None;
        app.rename_widget(WidgetId::new(5), "not valid".into());
        assert_eq!(app.project, named);
        assert!(app.status_message.is_some());

        // Clearing the name reverts to an Auto name.
        app.rename_widget(WidgetId::new(1), String::new());
        assert_eq!(app.project.widget(WidgetId::new(1)).unwrap().name, None);
        app.undo();
        assert_eq!(app.project, named);
    }

    #[test]
    fn the_name_field_applies_on_commit_not_on_every_keystroke() {
        let mut app = nested_app();
        let ctx = egui::Context::default();
        let mut time = 0.0;
        app.selected = vec![WidgetId::new(5)];
        let auto = app.project.name_of(WidgetId::new(5)).unwrap();
        let texts = inspector_frame(&mut app, &ctx, time, Vec::new());
        let hint = format!("{auto} (auto)");
        assert!(texts.iter().any(|(t, _)| *t == hint), "{hint}: {texts:?}");

        click_text(&mut app, &ctx, &mut time, &hint);
        time += 0.1;
        // Typing alone changes nothing yet, a partial name would be refused.
        inspector_frame(&mut app, &ctx, time, vec![Event::Text("1st".into())]);
        time += 0.1;
        assert_eq!(app.project.widget(WidgetId::new(5)).unwrap().name, None);
        assert!(app.status_message.is_none());
        // Enter commits: the invalid name is refused, the old (Auto) name stays.
        let enter = Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        inspector_frame(&mut app, &ctx, time, vec![enter.clone()]);
        time += 0.1;
        inspector_frame(&mut app, &ctx, time, Vec::new());
        assert_eq!(app.project.widget(WidgetId::new(5)).unwrap().name, None);
        assert!(app.status_message.is_some());
    }

    #[test]
    fn the_parent_picker_lists_candidates_by_name_and_kind() {
        let mut app = nested_app();
        app.project
            .widgets
            .push(widget(6, WidgetKind::Window, pos2(400.0, 300.0), None));
        app.rename_widget(WidgetId::new(6), "settings".into());
        app.selected = vec![WidgetId::new(5)];
        let ctx = egui::Context::default();
        let mut time = 0.0;
        click_text(&mut app, &ctx, &mut time, "None");
        let texts: Vec<String> = inspector_frame(&mut app, &ctx, time, Vec::new())
            .into_iter()
            .map(|(text, _)| text)
            .collect();
        assert!(texts.contains(&"settings (Window)".to_owned()), "{texts:?}");
    }

    #[test]
    fn move_up_and_move_down_reorder_the_siblings_one_undo_step_each() {
        let mut app = layout_app(WidgetKind::Horizontal);
        let before = app.project.clone();
        let ctx = egui::Context::default();
        let mut time = 0.0;
        let order = |app: &RadBuilderApp| -> Vec<u64> {
            app.project.widgets.iter().map(|w| w.id.get()).collect()
        };

        app.selected = vec![WidgetId::new(3)];
        click_text(&mut app, &ctx, &mut time, "Move up");
        assert_eq!(order(&app), vec![1, 3, 2]);
        app.undo();
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());

        // The first child cannot move up, and a refused click is no undo step.
        app.selected = vec![WidgetId::new(2)];
        click_text(&mut app, &ctx, &mut time, "Move up");
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());
        click_text(&mut app, &ctx, &mut time, "Move down");
        assert_eq!(order(&app), vec![1, 3, 2]);
        assert!(app.history.can_undo());
        app.undo();
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());
    }

    #[test]
    fn the_flow_toggle_striped_and_columns_edits_are_one_undo_step_each() {
        let ctx = egui::Context::default();

        // `flow` of a Group: a click, which changes the project in the frame the button is
        // released.
        let mut app = layout_app(WidgetKind::Group);
        let before = app.project.clone();
        app.selected = vec![WidgetId::new(1)];
        let mut time = 0.0;
        app_press_drag(
            &mut app,
            &ctx,
            &mut time,
            "flow (children placed in order)",
            vec2(0.0, 0.0),
        );
        assert!(app.project.widgets[0].props.flow);
        assert!(app.history.can_undo());
        app.undo();
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo(), "one step for one toggle");

        // `striped` of a Grid.
        let mut app = layout_app(WidgetKind::Grid);
        let before = app.project.clone();
        app.selected = vec![WidgetId::new(1)];
        let striped = app.project.widgets[0].props.striped;
        app_press_drag(&mut app, &ctx, &mut time, "striped rows", vec2(0.0, 0.0));
        assert_eq!(app.project.widgets[0].props.striped, !striped);
        app.undo();
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());

        // The Layout block flags: one undo step per toggle.
        type Flag = fn(&crate::widget::WidgetProps) -> bool;
        let flags: [(&str, Flag); 5] = [
            ("Fill width", |p| p.fill_width),
            ("Fill height", |p| p.fill_height),
            ("Lock position", |p| p.lock_position),
            ("Lock size", |p| p.lock_size),
            ("Keep aspect ratio", |p| p.keep_aspect),
        ];
        for (label, get) in flags {
            let mut app = layout_app(WidgetKind::Group);
            let before = app.project.clone();
            app.selected = vec![WidgetId::new(1)];
            app_press_drag(&mut app, &ctx, &mut time, label, vec2(0.0, 0.0));
            assert!(get(&app.project.widgets[0].props), "{label}");
            app.undo();
            assert_eq!(app.project, before, "{label}");
            assert!(!app.history.can_undo(), "{label}: one step for one toggle");
        }

        // `columns` of a Grid, dragged over many frames: still one step.
        let columns = app.project.widgets[0].props.columns;
        let label = app_text(&mut app, &ctx, &mut time, "Columns");
        let value = app_text(&mut app, &ctx, &mut time, &columns.to_string());
        assert!(value.x > label.x, "the value is right of its label");
        // The value starts where the drag does: press on it.
        let from = value + vec2(3.0, 4.0);
        let button_at = |pressed, at| button(pressed, at);
        for events in [
            vec![Event::PointerMoved(from)],
            vec![button_at(true, from)],
            vec![Event::PointerMoved(from + vec2(10.0, 0.0))],
            vec![Event::PointerMoved(from + vec2(20.0, 0.0))],
            vec![Event::PointerMoved(from + vec2(30.0, 0.0))],
            vec![button_at(false, from + vec2(30.0, 0.0))],
            Vec::new(),
        ] {
            app_frame(&mut app, &ctx, time, events);
            time += 0.1;
        }
        assert_ne!(
            app.project.widgets[0].props.columns, columns,
            "the drag changed it"
        );
        app.undo();
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo(), "one step for one drag");
    }

    #[test]
    fn the_palette_has_a_layout_section_with_the_five_layout_kinds() {
        let mut app = RadBuilderApp::default();
        let ctx = egui::Context::default();
        let mut texts = Vec::new();
        for frame in 0..3 {
            let output = ctx.run(
                input(vec2(600.0, 3000.0), f64::from(frame) * 0.1, Vec::new()),
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.palette_ui(ui));
                },
            );
            texts = painted_text(&output)
                .into_iter()
                .map(|(text, _)| text)
                .collect();
        }
        for name in [
            "Layout",
            "Horizontal",
            "Vertical",
            "Horizontal Wrapped",
            "Right To Left",
            "Grid",
        ] {
            assert!(texts.contains(&name.to_owned()), "{name}: {texts:?}");
        }
    }

    /// The pointer of a drag: press at `from`, move to `to` in steps, hold there for a frame,
    /// release. Returns how many highlight rects and insertion lines the drag feedback painted in
    /// the last frame before the release.
    fn app_drag(
        app: &mut RadBuilderApp,
        ctx: &egui::Context,
        time: &mut f64,
        from: Pos2,
        to: Pos2,
    ) -> (usize, usize) {
        drop_feedback(&app_drag_frame(app, ctx, time, from, to))
    }

    /// Like [`app_drag`]; returns the last frame before the release.
    fn app_drag_frame(
        app: &mut RadBuilderApp,
        ctx: &egui::Context,
        time: &mut f64,
        from: Pos2,
        to: Pos2,
    ) -> egui::FullOutput {
        let mid = from + (to - from) * 0.5;
        let mut last = None;
        let frames = [
            vec![Event::PointerMoved(from)],
            vec![button(true, from)],
            vec![Event::PointerMoved(mid)],
            vec![Event::PointerMoved(to)],
            Vec::new(),
            vec![button(false, to)],
            Vec::new(),
            Vec::new(),
        ];
        for (n, events) in frames.into_iter().enumerate() {
            let output = ctx.run(input(vec2(1600.0, 1200.0), *time, events), |ctx| {
                app.run_frame(ctx)
            });
            *time += 0.1;
            if n == 4 {
                last = Some(output);
            }
        }
        last.expect("the frames ran")
    }

    /// The drop highlights (green rect strokes) and insertion lines (amber segments) of a frame.
    fn drop_feedback(output: &egui::FullOutput) -> (usize, usize) {
        fn walk(shape: &egui::Shape, rects: &mut usize, lines: &mut usize) {
            match shape {
                egui::Shape::Rect(rect)
                    if rect.stroke.color == Color32::from_rgb(120, 220, 120) =>
                {
                    *rects += 1;
                }
                egui::Shape::LineSegment { stroke, .. }
                    if stroke.color == Color32::from_rgb(255, 200, 60) =>
                {
                    *lines += 1;
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, rects, lines)),
                _ => {}
            }
        }
        let (mut rects, mut lines) = (0, 0);
        for clipped in &output.shapes {
            walk(&clipped.shape, &mut rects, &mut lines);
        }
        (rects, lines)
    }

    /// Undoes one step without the "Undo" message, which would push the canvas down a line.
    fn undo_quietly(app: &mut RadBuilderApp) {
        app.undo();
        app.status_message = None;
    }

    fn label_text(id: u64, text: &str, pos: Pos2, parent: Option<u64>) -> Widget {
        let mut w = widget(id, WidgetKind::Label, pos, parent);
        w.props.text = text.to_owned();
        w
    }

    /// 1 Group (50, 50), 300 x 200, by x/y > 6 Label "CHILD" (80, 100); 2 Horizontal (50, 300) >
    /// [3 Label "FIRST", 4 Label "SECOND"]; 5 Label "DRAG" (500, 60).
    fn drop_app() -> RadBuilderApp {
        let mut group = widget(1, WidgetKind::Group, pos2(50.0, 50.0), None);
        group.size = vec2(300.0, 200.0);
        let mut app = RadBuilderApp {
            project: Project {
                widgets: vec![
                    group,
                    widget(2, WidgetKind::Horizontal, pos2(50.0, 300.0), None),
                    label_text(3, "FIRST", pos2(0.0, 0.0), Some(2)),
                    label_text(4, "SECOND", pos2(0.0, 0.0), Some(2)),
                    label_text(5, "DRAG", pos2(500.0, 60.0), None),
                    label_text(6, "CHILD", pos2(80.0, 100.0), Some(1)),
                ],
                ..Project::default()
            },
            grid_size: 1.0,
            snap_to_grid: false,
            ..RadBuilderApp::default()
        };
        app.next_id = 7;
        app
    }

    /// Runs a few frames so that the layout has settled; returns the origin of the canvas.
    fn settle(app: &mut RadBuilderApp, ctx: &egui::Context, time: &mut f64) -> Pos2 {
        app_text(app, ctx, time, "FIRST");
        app.areas.center.expect("the canvas was shown").origin
    }

    /// The point on the strip above a widget of the Free area placed by x/y: where a drag of it
    /// starts.
    fn strip_above(app: &RadBuilderApp, origin: Pos2, id: u64) -> Pos2 {
        let w = app.project.widget(WidgetId::new(id)).unwrap();
        origin + w.pos.to_vec2() + vec2(w.size.x * 0.5, -3.0)
    }

    /// The point on the strip above a label in a flow, which starts at `text`.
    fn strip_above_text(text: Pos2) -> Pos2 {
        text + vec2(6.0, -3.0)
    }

    fn children_ids(app: &RadBuilderApp, id: u64) -> Vec<u64> {
        app.project
            .children(WidgetId::new(id))
            .iter()
            .map(|w| w.id.get())
            .collect()
    }

    fn parent_id(app: &RadBuilderApp, id: u64) -> Option<u64> {
        app.project
            .widget(WidgetId::new(id))
            .unwrap()
            .parent
            .map(|p| p.get())
    }

    #[test]
    fn dragging_a_widget_onto_a_container_by_xy_nests_it_where_it_lies_in_one_undo_step() {
        let mut app = drop_app();
        let before = app.project.clone();
        let ctx = egui::Context::default();
        let mut time = 0.0;
        let origin = settle(&mut app, &ctx, &mut time);

        // The Label 5 dragged into the empty part of the Group 1: its highlight is shown, and
        // no insertion line, as the Group places its children by x/y.
        let from = strip_above(&app, origin, 5);
        let to = origin + vec2(250.0, 200.0);
        let feedback = app_drag(&mut app, &ctx, &mut time, from, to);
        assert_eq!(feedback, (1, 0));
        assert_eq!(parent_id(&app, 5), Some(1));
        assert_eq!(children_ids(&app, 1), vec![6, 5]);
        // It kept the position of the drag: it followed the pointer by the distance dragged.
        let moved = pos_of(&app, 5) - (pos2(500.0, 60.0) + (to - from));
        assert!(moved.length() < 2.0, "{moved:?}");
        assert!(app.project.parent_problems().is_empty());
        assert_eq!(app.selected, vec![WidgetId::new(5)]);

        // The drag and the drop are one step.
        assert!(app.history.can_undo());
        undo_quietly(&mut app);
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo(), "one step for the whole drop");
    }

    #[test]
    fn dragging_a_child_out_of_every_container_un_nests_it_in_one_undo_step() {
        let mut app = drop_app();
        let before = app.project.clone();
        let ctx = egui::Context::default();
        let mut time = 0.0;
        let origin = settle(&mut app, &ctx, &mut time);

        // The Label 6 of the Group 1, dragged to the empty right of the canvas.
        let from = strip_above(&app, origin, 6);
        let to = origin + vec2(450.0, 400.0);
        let feedback = app_drag(&mut app, &ctx, &mut time, from, to);
        assert_eq!(feedback, (0, 0), "no container is under the pointer");
        assert_eq!(parent_id(&app, 6), None);
        assert_eq!(
            app.project.widget(WidgetId::new(6)).unwrap().area,
            DockArea::Free
        );
        let moved = pos_of(&app, 6) - (pos2(80.0, 100.0) + (to - from));
        assert!(moved.length() < 2.0, "{moved:?}");
        assert!(app.project.parent_problems().is_empty());

        undo_quietly(&mut app);
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());
    }

    #[test]
    fn dragging_onto_a_flow_container_shows_the_slot_and_inserts_there() {
        let mut app = drop_app();
        let before = app.project.clone();
        let ctx = egui::Context::default();
        let mut time = 0.0;
        let origin = settle(&mut app, &ctx, &mut time);
        let first = app_text(&mut app, &ctx, &mut time, "FIRST");
        let second = app_text(&mut app, &ctx, &mut time, "SECOND");
        assert!(second.x > first.x);

        // Between the two labels, on the row: the slot is 1, and a line shows it.
        let gap = pos2((first.x + second.x) * 0.5 + 12.0, first.y + 6.0);
        let from = strip_above(&app, origin, 5);
        let feedback = app_drag(&mut app, &ctx, &mut time, from, gap);
        assert_eq!(
            feedback,
            (1, 1),
            "the Horizontal is highlighted and a line is shown"
        );
        assert_eq!(parent_id(&app, 5), Some(2));
        assert_eq!(children_ids(&app, 2), vec![3, 5, 4]);
        undo_quietly(&mut app);
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());

        // Before the first label: slot 0.
        let feedback = app_drag(&mut app, &ctx, &mut time, from, first + vec2(1.0, 6.0));
        assert_eq!(feedback, (1, 1));
        assert_eq!(children_ids(&app, 2), vec![5, 3, 4]);
        undo_quietly(&mut app);
        assert_eq!(app.project, before);
        // After the last: the end.
        app_drag(&mut app, &ctx, &mut time, from, second + vec2(40.0, 6.0));
        assert_eq!(children_ids(&app, 2), vec![3, 4, 5]);
        undo_quietly(&mut app);
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());
    }

    #[test]
    fn a_flow_child_is_reordered_by_dragging_and_an_unchanged_drop_is_no_step() {
        let mut app = drop_app();
        let before = app.project.clone();
        let ctx = egui::Context::default();
        let mut time = 0.0;
        settle(&mut app, &ctx, &mut time);
        let first = app_text(&mut app, &ctx, &mut time, "FIRST");
        let second = app_text(&mut app, &ctx, &mut time, "SECOND");

        // SECOND, grabbed by the strip above it, dropped on the left of FIRST.
        app_drag(
            &mut app,
            &ctx,
            &mut time,
            strip_above_text(second),
            first + vec2(1.0, 6.0),
        );
        assert_eq!(children_ids(&app, 2), vec![4, 3]);
        assert_eq!(parent_id(&app, 4), Some(2), "it stays in the Horizontal");
        // The list order is the flow order: the labels were swapped, the others stay.
        let order: Vec<u64> = app.project.widgets.iter().map(|w| w.id.get()).collect();
        assert_eq!(order, vec![1, 2, 4, 3, 5, 6]);
        assert!(app.history.can_undo());
        undo_quietly(&mut app);
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());

        // Dragged and dropped on itself: nothing changes, so there is nothing to undo.
        app_drag(
            &mut app,
            &ctx,
            &mut time,
            strip_above_text(second),
            second + vec2(8.0, 6.0),
        );
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo(), "an unchanged drop adds no step");

        // Dropped after FIRST, where it already is: nothing either.
        app_drag(
            &mut app,
            &ctx,
            &mut time,
            strip_above_text(second),
            first + vec2(30.0, 6.0),
        );
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());
    }

    #[test]
    fn a_flow_child_dragged_out_of_its_container_is_placed_where_it_is_dropped() {
        let mut app = drop_app();
        let before = app.project.clone();
        let ctx = egui::Context::default();
        let mut time = 0.0;
        let origin = settle(&mut app, &ctx, &mut time);
        let second = app_text(&mut app, &ctx, &mut time, "SECOND");

        // To the empty canvas: a root again, its corner at the pointer less half its size.
        let to = origin + vec2(450.0, 450.0);
        app_drag(&mut app, &ctx, &mut time, strip_above_text(second), to);
        assert_eq!(parent_id(&app, 4), None);
        let size = app.project.widget(WidgetId::new(4)).unwrap().size;
        assert_eq!(pos_of(&app, 4), pos2(450.0, 450.0) - size * 0.5);
        assert_eq!(children_ids(&app, 2), vec![3]);
        undo_quietly(&mut app);
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());

        // Into the Group, which places by x/y: nested there, placed at the drop.
        let to = origin + vec2(250.0, 210.0);
        app_drag(&mut app, &ctx, &mut time, strip_above_text(second), to);
        assert_eq!(parent_id(&app, 4), Some(1));
        assert_eq!(pos_of(&app, 4), pos2(250.0, 210.0) - size * 0.5);
        assert!(app.project.parent_problems().is_empty());
        undo_quietly(&mut app);
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());
    }

    #[test]
    fn a_dragged_container_is_no_target_for_itself_and_carries_its_subtree_into_another() {
        let mut app = nested_app();
        // A second root container, away from the Group 1.
        app.project
            .widgets
            .push(widget(6, WidgetKind::Window, pos2(450.0, 300.0), None));
        app.next_id = 7;
        let before = app.project.clone();
        let ctx = egui::Context::default();
        let mut time = 0.0;
        app_text(&mut app, &ctx, &mut time, "Group");
        let origin = app.areas.center.unwrap().origin;

        // Over its own header and Button: no target, so the drag only moves it.
        let from = origin + vec2(100.0 + 125.0, 100.0 - 3.0);
        app_drag(&mut app, &ctx, &mut time, from, from + vec2(40.0, 200.0));
        assert_eq!(parent_id(&app, 1), None);
        assert_eq!(parent_id(&app, 3), Some(1));
        assert_eq!(parent_id(&app, 4), Some(3));
        assert_eq!(pos_of(&app, 1), pos2(140.0, 300.0));
        assert_eq!(pos_of(&app, 4), pos2(190.0, 430.0));
        undo_quietly(&mut app);
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());

        // Over the Window 6: the Group is nested there with all it holds, nothing left behind.
        let to = origin + vec2(500.0, 340.0);
        app_drag(&mut app, &ctx, &mut time, from, to);
        assert_eq!(parent_id(&app, 1), Some(6));
        assert_eq!(parent_id(&app, 3), Some(1));
        assert_eq!(parent_id(&app, 4), Some(3));
        assert!(app.project.parent_problems().is_empty());
        let delta = pos_of(&app, 1) - pos2(100.0, 100.0);
        assert_eq!(pos_of(&app, 2), pos2(120.0, 140.0) + delta);
        assert_eq!(pos_of(&app, 4), pos2(150.0, 230.0) + delta);
        undo_quietly(&mut app);
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());
    }

    /// Drops the palette item `kind` at `at`: the pointer moves there, then the button is
    /// released. Returns the drop feedback of the last frame before the release.
    fn palette_drop(
        app: &mut RadBuilderApp,
        ctx: &egui::Context,
        time: &mut f64,
        kind: WidgetKind,
        at: Pos2,
    ) -> (usize, usize) {
        app.spawning = Some(kind);
        let mut feedback = (0, 0);
        for (n, events) in [
            vec![Event::PointerMoved(at)],
            Vec::new(),
            vec![button(false, at)],
            Vec::new(),
        ]
        .into_iter()
        .enumerate()
        {
            let output = ctx.run(input(vec2(1600.0, 1200.0), *time, events), |ctx| {
                app.run_frame(ctx)
            });
            *time += 0.1;
            if n == 1 {
                feedback = drop_feedback(&output);
            }
        }
        feedback
    }

    #[test]
    fn a_palette_item_is_dropped_into_the_container_under_the_pointer_in_one_undo_step() {
        let mut app = drop_app();
        let before = app.project.clone();
        let ctx = egui::Context::default();
        let mut time = 0.0;
        let origin = settle(&mut app, &ctx, &mut time);
        let first = app_text(&mut app, &ctx, &mut time, "FIRST");

        // Into the Group, which places by x/y: centred on the pointer.
        let at = origin + vec2(250.0, 200.0);
        let feedback = palette_drop(&mut app, &ctx, &mut time, WidgetKind::Button, at);
        assert_eq!(feedback, (1, 0));
        assert!(app.spawning.is_none());
        assert_eq!(parent_id(&app, 7), Some(1));
        let size = WidgetKind::Button.default_size();
        assert_eq!(pos_of(&app, 7), pos2(250.0, 200.0) - size * 0.5);
        assert_eq!(app.selected, vec![WidgetId::new(7)]);
        undo_quietly(&mut app);
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());

        // Into the Horizontal, before the first label.
        app.next_id = 7;
        let feedback = palette_drop(
            &mut app,
            &ctx,
            &mut time,
            WidgetKind::Button,
            first + vec2(1.0, 6.0),
        );
        assert_eq!(feedback, (1, 1));
        assert_eq!(children_ids(&app, 2), vec![7, 3, 4]);
        undo_quietly(&mut app);
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());

        // Outside every container: a root of the area, as before.
        app.next_id = 7;
        let feedback = palette_drop(
            &mut app,
            &ctx,
            &mut time,
            WidgetKind::Button,
            origin + vec2(450.0, 450.0),
        );
        assert_eq!(feedback, (0, 0));
        assert_eq!(parent_id(&app, 7), None);
        undo_quietly(&mut app);
        assert_eq!(app.project, before);
    }

    #[test]
    fn copying_a_container_pastes_it_with_everything_nested_in_one_undo_step() {
        let mut app = nested_app();
        let before = app.project.clone();
        app.selected = vec![WidgetId::new(1)];
        app.copy_selected();
        assert_eq!(app.clipboard.len(), 4, "the Group, 2, 3 and 4");
        // Pasting does not need the original any more.
        app.paste();
        assert_eq!(app.project.widgets.len(), 5 + 4);
        let copy = app.selected[0];
        assert_eq!(app.project.descendants(copy).len(), 3);
        assert!(app.project.parent_problems().is_empty());
        // A second paste is a second copy.
        app.paste();
        assert_eq!(app.project.widgets.len(), 5 + 8);
        undo_quietly(&mut app);
        assert_eq!(app.project.widgets.len(), 5 + 4);
        undo_quietly(&mut app);
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());
        // Copying a child pastes the child with what it holds, back into its container.
        app.selected = vec![WidgetId::new(3)];
        app.copy_selected();
        app.paste();
        let copy = app.selected[0];
        assert_eq!(
            app.project.widget(copy).unwrap().parent,
            Some(WidgetId::new(1))
        );
        assert_eq!(app.project.descendants(copy).len(), 1);
    }

    /// How many dock-area outlines (the drop feedback of a drag outside every container) a frame
    /// painted around `rect`.
    fn area_outlines(output: &egui::FullOutput, rect: Rect) -> usize {
        fn walk(shape: &egui::Shape, rect: Rect, count: &mut usize) {
            match shape {
                egui::Shape::Rect(r) if r.stroke.color == AREA_HIGHLIGHT && r.rect == rect => {
                    *count += 1;
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, rect, count)),
                _ => {}
            }
        }
        let mut count = 0;
        for clipped in &output.shapes {
            walk(&clipped.shape, rect, &mut count);
        }
        count
    }

    fn drawn_rect(app: &RadBuilderApp, id: u64) -> Rect {
        app.last_drawn[&WidgetId::new(id)]
    }

    /// 1 Horizontal (50, 300) > [2 Label "FIRST", 3 Group by x/y at (200, 150), 260 x 140 > 4 Label
    /// "INSIDE" at (220, 180)]; 5 Label "DRAG" (500, 60). The Group is placed by the flow of the
    /// Horizontal, so it is drawn nowhere near its own (200, 150), and its children are drawn from
    /// where it is.
    fn flowed_group_app() -> RadBuilderApp {
        let mut group = widget(3, WidgetKind::Group, pos2(200.0, 150.0), Some(1));
        group.size = vec2(260.0, 140.0);
        let mut app = RadBuilderApp {
            project: Project {
                widgets: vec![
                    widget(1, WidgetKind::Horizontal, pos2(50.0, 300.0), None),
                    label_text(2, "FIRST", pos2(0.0, 0.0), Some(1)),
                    group,
                    label_text(4, "INSIDE", pos2(220.0, 180.0), Some(3)),
                    label_text(5, "DRAG", pos2(500.0, 60.0), None),
                ],
                ..Project::default()
            },
            grid_size: 1.0,
            snap_to_grid: false,
            ..RadBuilderApp::default()
        };
        app.next_id = 6;
        app
    }

    /// Asserts that the rect of widget `id` lies where `expected` says, within a point and a half
    /// (the drag is snapped to the grid).
    fn assert_drawn_at(app: &RadBuilderApp, id: u64, expected: Rect) {
        let drawn = drawn_rect(app, id);
        assert!(
            (drawn.min - expected.min).length() < 1.5
                && (drawn.size() - expected.size()).length() < 0.5,
            "widget {id} is drawn at {drawn:?}, expected {expected:?}"
        );
    }

    #[test]
    fn a_widget_dropped_into_an_x_y_container_that_a_flow_places_is_drawn_under_the_drop() {
        let mut app = flowed_group_app();
        let ctx = egui::Context::default();
        let mut time = 0.0;
        let origin = settle(&mut app, &ctx, &mut time);
        let group = drawn_rect(&app, 3);
        // The children of the Group lie from where it is drawn, not from its own x/y.
        let inside = drawn_rect(&app, 4);
        assert!((inside.min - (group.min + vec2(20.0, 30.0))).length() < 1.5);
        assert!((group.min - (origin + vec2(200.0, 150.0))).length() > 50.0);
        let before = app.project.clone();

        // The Label 5 dragged in, its strip first: it is drawn where the drag left it.
        let start = drawn_rect(&app, 5);
        let from = start.center_top() + vec2(0.0, -3.0);
        let to = group.min + vec2(200.0, 100.0);
        let output = app_drag_frame(&mut app, &ctx, &mut time, from, to);
        assert_eq!(drop_feedback(&output), (1, 0));
        assert_eq!(parent_id(&app, 5), Some(3));
        assert_drawn_at(&app, 5, start.translate(to - from));
        assert!(app.project.parent_problems().is_empty());
        undo_quietly(&mut app);
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());
        app_text(&mut app, &ctx, &mut time, "FIRST");

        // The Label 4 dragged out of it onto the empty canvas: drawn where the drag left it,
        // and a root, whose x/y are from the canvas.
        let start = drawn_rect(&app, 4);
        let from = start.center_top() + vec2(0.0, -3.0);
        let to = origin + vec2(400.0, 500.0);
        app_drag(&mut app, &ctx, &mut time, from, to);
        assert_eq!(parent_id(&app, 4), None);
        assert_drawn_at(&app, 4, start.translate(to - from));
        assert!(app.history.can_undo());
        undo_quietly(&mut app);
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());
    }

    #[test]
    fn a_palette_item_dropped_into_an_x_y_container_that_a_flow_places_is_centred_on_the_drop() {
        let mut app = flowed_group_app();
        let before = app.project.clone();
        let ctx = egui::Context::default();
        let mut time = 0.0;
        settle(&mut app, &ctx, &mut time);
        let group = drawn_rect(&app, 3);
        let at = group.min + vec2(200.0, 100.0);
        let feedback = palette_drop(&mut app, &ctx, &mut time, WidgetKind::Button, at);
        assert_eq!(feedback, (1, 0));
        assert_eq!(parent_id(&app, 6), Some(3));
        let size = WidgetKind::Button.default_size();
        assert_drawn_at(&app, 6, Rect::from_center_size(at, size));
        undo_quietly(&mut app);
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());
    }

    #[test]
    fn a_drop_stays_inside_the_canvas_and_a_drag_outlines_the_area_it_would_land_in() {
        let mut app = drop_app();
        let before = app.project.clone();
        let ctx = egui::Context::default();
        let mut time = 0.0;
        let origin = settle(&mut app, &ctx, &mut time);
        let second = app_text(&mut app, &ctx, &mut time, "SECOND");
        let canvas = app.areas.center.unwrap().rect;

        // A child of the Horizontal dropped far right of the canvas (700 x 600): a root, at the
        // edge of it, not beyond.
        let to = origin + vec2(900.0, 100.0);
        let output = app_drag_frame(&mut app, &ctx, &mut time, strip_above_text(second), to);
        assert_eq!(area_outlines(&output, canvas), 1, "no container: the area");
        let size = app.project.widget(WidgetId::new(4)).unwrap().size;
        assert_eq!(parent_id(&app, 4), None);
        assert_eq!(pos_of(&app, 4).x, 700.0 - size.x);
        assert!(pos_of(&app, 4).y >= 0.0);
        undo_quietly(&mut app);
        assert_eq!(app.project, before);

        // Over a container the container is outlined instead, and the area is not.
        let origin = settle(&mut app, &ctx, &mut time);
        let from = strip_above(&app, origin, 5);
        let output = app_drag_frame(&mut app, &ctx, &mut time, from, origin + vec2(250.0, 200.0));
        assert_eq!(area_outlines(&output, canvas), 0);
        assert_eq!(drop_feedback(&output).0, 1);
    }

    #[test]
    fn a_child_held_on_its_own_strip_and_released_there_is_not_moved() {
        let mut app = drop_app();
        let before = app.project.clone();
        let ctx = egui::Context::default();
        let mut time = 0.0;
        settle(&mut app, &ctx, &mut time);
        let second = app_text(&mut app, &ctx, &mut time, "SECOND");
        // The strip above a label of a root Horizontal lies outside the Horizontal, which hugs
        // its children: a drag that does not leave it keeps the label where it is.
        let from = strip_above_text(second);
        let output = app_drag_frame(&mut app, &ctx, &mut time, from, from + vec2(12.0, 0.5));
        assert_eq!(
            drop_feedback(&output),
            (1, 0),
            "the container shows it stays"
        );
        assert_eq!(app.project, before);
        assert!(!app.history.can_undo());
    }

    #[test]
    fn a_layout_in_a_flow_released_on_its_own_strips_stays_in_its_parent() {
        // 1 Vertical > 2 Horizontal > [3 "FIRST", 4 "SECOND"]; 5 "DRAG" outside.
        let mut app = drop_app();
        app.project.widgets[0].kind = WidgetKind::Vertical;
        app.project.widgets[1].parent = Some(WidgetId::new(1));
        app.project.widgets.retain(|w| w.id.get() != 6);
        let before = app.project.clone();
        let ctx = egui::Context::default();
        let mut time = 0.0;
        settle(&mut app, &ctx, &mut time);
        let first = app_text(&mut app, &ctx, &mut time, "FIRST");
        // The strips of the Horizontal lie around the ones of its labels: the strip above it is
        // a strip width above the strip of FIRST, outside the rect of the Horizontal and a strip
        // around it.
        let row = app.last_drawn[&WidgetId::new(2)];
        let from = pos2(first.x + 6.0, row.min.y - crate::canvas::STRIP_WIDTH - 3.0);
        assert!(!row.expand(crate::canvas::STRIP_WIDTH).contains(from));
        app_drag(&mut app, &ctx, &mut time, from, from + vec2(10.0, 0.5));
        assert_eq!(app.project, before, "the Horizontal stays in the Vertical");
        assert!(!app.history.can_undo(), "an unchanged drop adds no step");
    }

    #[test]
    fn test_codegen_format_display_names() {
        assert_eq!(CodeGenFormat::SingleFile.display_name(), "Single File");
        assert_eq!(
            CodeGenFormat::SeparateFiles.display_name(),
            "Separate Files"
        );
        assert_eq!(CodeGenFormat::UiOnly.display_name(), "UI Function Only");
    }

    #[test]
    fn test_codegen_format_default_is_single_file() {
        assert_eq!(CodeGenFormat::default(), CodeGenFormat::SingleFile);
    }
}
