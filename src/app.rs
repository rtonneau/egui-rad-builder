//! Application shell and code-generation configuration.
//!
//! Most builder state is intentionally kept behind the desktop application UI.
//! The public pieces in this module describe generated-code output modes and
//! the [`eframe::App`] implementation used by the binary.

use crate::{
    codegen::{self, CodegenOptions},
    highlight::Highlighter,
    history::{History, HistorySnapshot},
    ops::{self, Align, Axis, MatchSize},
    project::{Project, ProjectError},
    widget::{DockArea, Widget, WidgetId, WidgetKind, snap_pos_with_grid},
};
use chrono::{Datelike, NaiveDate};
use egui::{Color32, CornerRadius, Id, Pos2, Rect, Sense, Stroke, UiBuilder, Vec2, pos2, vec2};
use egui_extras::DatePickerButton;
use std::path::PathBuf;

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
    live_top: Option<Rect>,
    live_bottom: Option<Rect>,
    live_left: Option<Rect>,
    live_right: Option<Rect>,
    live_center: Option<Rect>,
    // Clipboard for copy/paste
    clipboard: Option<Widget>,
    /// Current project file path (for Save)
    current_file: Option<PathBuf>,
    /// Error/status message to display
    status_message: Option<(String, std::time::Instant)>,
    /// Drag selection box (start position when dragging to select)
    #[allow(dead_code)]
    drag_select_start: Option<Pos2>,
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
            grid_size: 1.0,
            show_grid: false,
            live_top: None,
            live_bottom: None,
            live_left: None,
            live_right: None,
            live_center: None,
            clipboard: None,
            current_file: None,
            status_message: None,
            drag_select_start: None,
            highlighter: Highlighter::new(),
            syntax_highlighting: true,
            auto_generate: false,
            codegen_format: CodeGenFormat::default(),
            codegen_comments: true,
            preview_mode: false,
            right_panel_tab: 0,
            history: History::default(),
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
            let snapped = snap_pos_with_grid(w.pos, self.grid_size);
            ops::move_widget_to(&mut self.project, id, snapped);
        }
        ops::set_area(&mut self.project, id, area);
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

    fn paste(&mut self) {
        if let Some(w) = self.clipboard.clone() {
            self.push_undo();
            let new_id = ops::insert_copy(&mut self.project, &mut self.next_id, &w);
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
        if let Some(r) = self.live_top
            && r.contains(pos)
        {
            return DockArea::Top;
        }
        if let Some(r) = self.live_bottom
            && r.contains(pos)
        {
            return DockArea::Bottom;
        }
        if let Some(r) = self.live_left
            && r.contains(pos)
        {
            return DockArea::Left;
        }
        if let Some(r) = self.live_right
            && r.contains(pos)
        {
            return DockArea::Right;
        }
        if let Some(r) = self.live_center
            && r.contains(pos)
        {
            return DockArea::Center;
        }
        DockArea::Free
    }

    fn origin_for_area(&self, area: DockArea) -> Option<Pos2> {
        match area {
            DockArea::Top => self.live_top.map(|r| r.min),
            DockArea::Bottom => self.live_bottom.map(|r| r.min),
            DockArea::Left => self.live_left.map(|r| r.min),
            DockArea::Right => self.live_right.map(|r| r.min),
            DockArea::Center => self.live_center.map(|r| r.min),
            DockArea::Free => self.live_center.map(|r| r.min), // place Free inside center canvas
        }
    }

    fn spawn_widget(
        &mut self,
        kind: WidgetKind,
        at_global: Pos2,
        area: DockArea,
        area_origin: Pos2,
    ) {
        self.push_undo();
        let size = kind.default_size();
        let vecpos = at_global - area_origin - size * 0.5; // local to area
        let pos = self.snap_pos(pos2(vecpos.x, vecpos.y));
        let id = ops::spawn_widget(&mut self.project, &mut self.next_id, kind, pos, area);
        self.selected = vec![id];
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

    /// Get widgets in selection rect (for drag-box selection)
    #[allow(dead_code)]
    fn widgets_in_rect(&self, rect: Rect, area_origin: Pos2) -> Vec<WidgetId> {
        self.project
            .widgets
            .iter()
            .filter(|w| {
                let widget_rect = Rect::from_min_size(area_origin + w.pos.to_vec2(), w.size);
                rect.intersects(widget_rect)
            })
            .map(|w| w.id)
            .collect()
    }

    fn preview_panels_ui(&mut self, ctx: &egui::Context) {
        use DockArea::*;

        // Reset live rects each frame
        self.live_top = None;
        self.live_bottom = None;
        self.live_left = None;
        self.live_right = None;
        self.live_center = None;

        // -------- 1) Bucket INDICES (not &mut) by area in a read-only pass --------
        // The list keeps its order (the order of the children of a container); only the draw
        // order is sorted: a container before its children, siblings by z.
        let mut top_idx = Vec::new();
        let mut bottom_idx = Vec::new();
        let mut left_idx = Vec::new();
        let mut right_idx = Vec::new();
        let mut center_idx = Vec::new();
        let mut free_idx = Vec::new();

        for i in self.project.draw_order() {
            match self.project.widgets[i].area {
                Top => top_idx.push(i),
                Bottom => bottom_idx.push(i),
                Left => left_idx.push(i),
                Right => right_idx.push(i),
                Center => center_idx.push(i),
                Free => free_idx.push(i),
            }
        }

        // Top
        if self.project.panel_top_enabled {
            egui::TopBottomPanel::top("rb_top")
                .resizable(true)
                .show(ctx, |ui| {
                    let panel_rect = ui.clip_rect();
                    self.live_top = Some(panel_rect);
                    if self.show_grid {
                        self.draw_grid(ui, panel_rect);
                    }
                    for &i in &top_idx {
                        self.draw_at(ui, panel_rect, i);
                    }
                });
        }

        // Bottom
        if self.project.panel_bottom_enabled {
            egui::TopBottomPanel::bottom("rb_bottom")
                .resizable(true)
                .show(ctx, |ui| {
                    let panel_rect = ui.clip_rect();
                    self.live_bottom = Some(panel_rect);
                    if self.show_grid {
                        self.draw_grid(ui, panel_rect);
                    }
                    for &i in &bottom_idx {
                        self.draw_at(ui, panel_rect, i);
                    }
                });
        }

        // Left
        if self.project.panel_left_enabled {
            egui::SidePanel::left("rb_left")
                .resizable(true)
                .show(ctx, |ui| {
                    let panel_rect = ui.clip_rect();
                    self.live_left = Some(panel_rect);
                    if self.show_grid {
                        self.draw_grid(ui, panel_rect);
                    }
                    for &i in &left_idx {
                        self.draw_at(ui, panel_rect, i);
                    }
                });
        }

        // Right
        if self.project.panel_right_enabled {
            egui::SidePanel::right("rb_right")
                .resizable(true)
                .show(ctx, |ui| {
                    let panel_rect = ui.clip_rect();
                    self.live_right = Some(panel_rect);
                    if self.show_grid {
                        self.draw_grid(ui, panel_rect);
                    }
                    for &i in &right_idx {
                        self.draw_at(ui, panel_rect, i);
                    }
                });
        }

        // Center (design canvas)
        egui::CentralPanel::default().show(ctx, |ui| {
            // Fixed canvas to mirror generated app
            let canvas = egui::Rect::from_min_size(ui.min_rect().min, self.project.canvas_size);
            self.live_center = Some(canvas);

            let (resp, _) = ui.allocate_painter(canvas.size(), egui::Sense::hover());
            let painter_rect = egui::Rect::from_min_size(canvas.min, canvas.size());

            if self.show_grid {
                self.draw_grid(ui, painter_rect);
            }

            // Draw Center + Free widgets inside the center canvas
            for &i in &center_idx {
                self.draw_at(ui, painter_rect, i);
            }
            for &i in &free_idx {
                self.draw_at(ui, painter_rect, i);
            }

            // --- Drag ghost + drop ---
            if let Some(kind) = self.spawning {
                if let Some(mouse) = ui.ctx().pointer_interact_pos() {
                    // Use centralized default_size from WidgetKind
                    let ghost_size = kind.default_size();
                    let ghost = egui::Rect::from_center_size(mouse, ghost_size);
                    let layer = egui::LayerId::new(egui::Order::Tooltip, Id::new("ghost"));
                    let painter = ui.ctx().layer_painter(layer);
                    painter.rect_filled(ghost, 4.0, Color32::from_gray(40));
                    painter.rect_stroke(
                        ghost,
                        CornerRadius::same(4),
                        Stroke::new(1.0_f32, Color32::LIGHT_BLUE),
                        egui::StrokeKind::Outside,
                    );

                    // highlight target panel
                    let area = self.area_at(mouse);
                    if let Some(hilite) = match area {
                        DockArea::Top => self.live_top,
                        DockArea::Bottom => self.live_bottom,
                        DockArea::Left => self.live_left,
                        DockArea::Right => self.live_right,
                        DockArea::Center | DockArea::Free => self.live_center,
                    } {
                        painter.rect_stroke(
                            hilite,
                            CornerRadius::same(6),
                            Stroke::new(2.0_f32, Color32::LIGHT_BLUE),
                            egui::StrokeKind::Outside,
                        );
                    }
                }

                if ui.input(|i| i.pointer.any_released()) {
                    if let Some(pos) = ui.ctx().pointer_interact_pos() {
                        let area = self.area_at(pos);
                        if let Some(origin) = self.origin_for_area(area) {
                            self.spawn_widget(kind, pos, area, origin);
                        }
                    }
                    self.spawning = None;
                }
            }

            if resp.clicked() {
                self.selected.clear();
            }
        });
    }

    fn draw_grid(&self, ui: &mut egui::Ui, rect: Rect) {
        let painter = ui.painter_at(rect);
        let g = self.grid_size;
        let cols = (rect.width() / g) as i32;
        let rows = (rect.height() / g) as i32;
        for c in 0..=cols {
            let x = rect.left() + c as f32 * g;
            painter.line_segment(
                [pos2(x, rect.top()), pos2(x, rect.bottom())],
                Stroke::new(1.0_f32, Color32::from_gray(40)),
            );
        }
        for r in 0..=rows {
            let y = rect.top() + r as f32 * g;
            painter.line_segment(
                [pos2(rect.left(), y), pos2(rect.right(), y)],
                Stroke::new(1.0_f32, Color32::from_gray(40)),
            );
        }
    }

    /// Draws the widget at `index` of the widget list. When the user moved it, everything nested
    /// in it moves by the same delta: children keep canvas coordinates (ADR 0001).
    fn draw_at(&mut self, ui: &mut egui::Ui, canvas_rect: Rect, index: usize) {
        let w = &mut self.project.widgets[index];
        let id = w.id;
        let moved = Self::draw_widget(ui, canvas_rect, self.grid_size, &mut self.selected, w);
        ops::translate_descendants(&mut self.project, id, moved);
    }

    /// Draws one widget with its selection chrome and handles dragging and resizing it. Returns
    /// how far the widget moved.
    fn draw_widget(
        ui: &mut egui::Ui,
        canvas_rect: Rect,
        grid: f32,
        selected: &mut Vec<WidgetId>,
        w: &mut Widget,
    ) -> Vec2 {
        let pos_before = w.pos;
        let rect = Rect::from_min_size(canvas_rect.min + w.pos.to_vec2(), w.size);
        ui.push_id(("widget", w.id), |ui| {
            let mut builder = UiBuilder::new().max_rect(rect);
            if !w.props.enabled {
                builder = builder.disabled();
            }
            ui.scope_builder(builder, |ui| {
                match w.kind {
                    WidgetKind::MenuButton => {
                        let items = if w.props.items.is_empty() {
                            vec!["Item".into()]
                        } else {
                            w.props.items.clone()
                        };
                        let mut sel = w.props.selected.min(items.len() - 1);
                        ui.push_id(("menu_button", w.id), |ui| {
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
                    }
                    WidgetKind::Label => {
                        ui.vertical_centered(|ui| {
                            ui.label(w.props.rich_text(&w.props.text));
                        });
                    }
                    WidgetKind::Button => {
                        ui.add_sized(w.size, egui::Button::new(w.props.rich_text(&w.props.text)));
                    }
                    WidgetKind::ImageTextButton => {
                        // We keep it simple: icon + text as the button label.
                        // Users can change `icon` to any emoji / short string.
                        let label = format!("{}  {}", w.props.icon, w.props.text);
                        ui.add_sized(w.size, egui::Button::new(w.props.rich_text(label)));
                    }
                    WidgetKind::Checkbox => {
                        let mut checked = w.props.checked;
                        ui.add_sized(
                            w.size,
                            egui::Checkbox::new(&mut checked, w.props.rich_text(&w.props.text)),
                        );
                        w.props.checked = checked;
                    }
                    WidgetKind::TextEdit => {
                        let mut buf = w.props.text.clone();
                        let resp = egui::TextEdit::singleline(&mut buf)
                            .id_salt(("text_edit", w.id))
                            .hint_text(&w.props.hint);
                        ui.add_sized(w.size, resp);
                        w.props.text = buf;
                    }
                    WidgetKind::Slider => {
                        let mut v = w.props.value;
                        let slider = w.props.format_slider(
                            egui::Slider::new(&mut v, w.props.min..=w.props.max)
                                .text(&w.props.text),
                        );
                        ui.add_sized(w.size, slider);
                        w.props.value = v;
                    }
                    WidgetKind::ProgressBar => {
                        let bar =
                            egui::ProgressBar::new(w.props.value.clamp(0.0, 1.0)).show_percentage();
                        ui.add_sized(w.size, bar);
                    }
                    WidgetKind::RadioGroup => {
                        let mut sel = w.props.selected.min(w.props.items.len().saturating_sub(1));
                        ui.vertical(|ui| {
                            for (i, it) in w.props.items.iter().enumerate() {
                                if ui.add(egui::RadioButton::new(sel == i, it)).clicked() {
                                    sel = i;
                                }
                            }
                        });
                        w.props.selected = sel;
                    }
                    WidgetKind::Link => {
                        let _ = ui.link(w.props.rich_text(&w.props.text));
                    }
                    WidgetKind::Hyperlink => {
                        ui.hyperlink_to(&w.props.text, &w.props.url);
                    }
                    WidgetKind::SelectableLabel => {
                        let mut on = w.props.checked;
                        if ui
                            .add(egui::Button::selectable(
                                on,
                                w.props.rich_text(&w.props.text),
                            ))
                            .clicked()
                        {
                            on = !on;
                        }
                        w.props.checked = on;
                    }
                    WidgetKind::ComboBox => {
                        let items = if w.props.items.is_empty() {
                            vec!["Item".into()]
                        } else {
                            w.props.items.clone()
                        };
                        let mut sel = w.props.selected.min(items.len() - 1);
                        egui::ComboBox::from_id_salt(w.id)
                            .width(w.size.x)
                            .selected_text(items[sel].clone())
                            .show_ui(ui, |ui| {
                                for (i, it) in items.iter().enumerate() {
                                    ui.selectable_value(&mut sel, i, it.clone());
                                }
                            });
                        w.props.selected = sel;
                    }
                    WidgetKind::Separator => {
                        // Taller than wide: a vertical line, as in the generated code.
                        if w.size.y > w.size.x {
                            ui.add(egui::Separator::default().vertical());
                        } else {
                            ui.separator();
                        }
                    }
                    WidgetKind::CollapsingHeader => {
                        egui::CollapsingHeader::new(w.props.rich_text(&w.props.text))
                            .id_salt(("collapsing_header", w.id))
                            .default_open(w.props.checked)
                            .show(ui, |ui| {
                                ui.label("… place your inner content here …");
                            });
                    }
                    WidgetKind::DatePicker => {
                        let mut date = NaiveDate::from_ymd_opt(
                            w.props.year,
                            w.props.month.clamp(1, 12),
                            w.props.day.clamp(1, 28), // simple clamp
                        )
                        .unwrap_or_else(|| NaiveDate::from_ymd_opt(2025, 1, 1).unwrap());
                        ui.horizontal(|ui| {
                            ui.label(&w.props.text);
                            let date_picker_id = format!("date_picker_{}", w.id);
                            ui.add(DatePickerButton::new(&mut date).id_salt(&date_picker_id));
                        });
                        w.props.year = date.year();
                        w.props.month = date.month();
                        w.props.day = date.day();
                    }
                    WidgetKind::AngleSelector => {
                        // Angle editor as slider in degrees
                        let mut v = w.props.value.clamp(w.props.min, w.props.max);
                        let slider = egui::Slider::new(&mut v, w.props.min..=w.props.max)
                            .suffix("°")
                            .text(&w.props.text);
                        ui.add_sized(w.size, slider);
                        w.props.value = v;
                    }
                    WidgetKind::Password => {
                        let mut buf = w.props.text.clone();
                        let resp = egui::TextEdit::singleline(&mut buf)
                            .id_salt(("password_edit", w.id))
                            .password(true)
                            .hint_text(&w.props.hint);
                        ui.add_sized(w.size, resp);
                        w.props.text = buf;
                    }
                    WidgetKind::Tree => {
                        // Parse items (two leading spaces per level) into nodes:
                        #[derive(Clone)]
                        struct Node {
                            label: String,
                            children: Vec<Node>,
                        }

                        fn parse_nodes(lines: &[String]) -> Vec<Node> {
                            // (indent, label)
                            let mut items: Vec<(usize, String)> = lines
                                .iter()
                                .map(|s| {
                                    let indent = s.chars().take_while(|c| *c == ' ').count() / 2;
                                    (indent, s.trim().to_string())
                                })
                                .collect();
                            // Remove empties
                            items.retain(|(_, s)| !s.is_empty());

                            fn build<I: Iterator<Item = (usize, String)>>(
                                iter: &mut std::iter::Peekable<I>,
                                level: usize,
                            ) -> Vec<Node> {
                                let mut out = Vec::new();
                                while let Some((ind, _)) = iter.peek().cloned() {
                                    if ind < level {
                                        break;
                                    }
                                    if ind > level {
                                        // child of previous; let outer loop handle
                                        break;
                                    }
                                    // ind == level
                                    let (_, label) = iter.next().unwrap();
                                    // gather children (ind + 1)
                                    let children = build(iter, level + 1);
                                    out.push(Node { label, children });
                                }
                                out
                            }

                            let mut it = items.into_iter().peekable();
                            build(&mut it, 0)
                        }

                        fn show_nodes(ui: &mut egui::Ui, nodes: &[Node], path: &mut Vec<usize>) {
                            for (idx, n) in nodes.iter().enumerate() {
                                if n.children.is_empty() {
                                    ui.label(&n.label);
                                } else {
                                    path.push(idx);
                                    egui::CollapsingHeader::new(&n.label)
                                        .id_salt(("tree_node", path.clone()))
                                        .show(ui, |ui| {
                                            show_nodes(ui, &n.children, path);
                                        });
                                    path.pop();
                                }
                            }
                        }

                        let lines = if w.props.items.is_empty() {
                            vec!["Root".into(), "  Child".into()]
                        } else {
                            w.props.items.clone()
                        };
                        let nodes = parse_nodes(&lines);

                        // Constrain content to the widget rect:
                        egui::Frame::NONE.show(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt(("tree_scroll", w.id))
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    let mut path = Vec::new();
                                    show_nodes(ui, &nodes, &mut path);
                                });
                        });
                    }
                    WidgetKind::TextArea => {
                        let mut buf = w.props.text.clone();
                        let resp = egui::TextEdit::multiline(&mut buf)
                            .id_salt(("text_area", w.id))
                            .desired_width(w.size.x)
                            .desired_rows(5)
                            .hint_text(&w.props.hint);
                        ui.add_sized(w.size, resp);
                        w.props.text = buf;
                    }
                    WidgetKind::DragValue => {
                        let mut v = w.props.value;
                        ui.horizontal(|ui| {
                            ui.label(&w.props.text);
                            ui.add(w.props.format_drag_value(
                                egui::DragValue::new(&mut v).range(w.props.min..=w.props.max),
                            ));
                        });
                        w.props.value = v;
                    }
                    WidgetKind::Spinner => {
                        if w.props.text.is_empty() {
                            ui.add(egui::Spinner::new());
                        } else {
                            ui.horizontal(|ui| {
                                ui.add(egui::Spinner::new());
                                ui.label(&w.props.text);
                            });
                        }
                    }
                    WidgetKind::ColorPicker => {
                        let mut color = Color32::from_rgba_unmultiplied(
                            w.props.color[0],
                            w.props.color[1],
                            w.props.color[2],
                            w.props.color[3],
                        );
                        ui.horizontal(|ui| {
                            ui.label(&w.props.text);
                            egui::color_picker::color_edit_button_srgba(
                                ui,
                                &mut color,
                                egui::color_picker::Alpha::OnlyBlend,
                            );
                        });
                        w.props.color = [color.r(), color.g(), color.b(), color.a()];
                    }
                    WidgetKind::Code => {
                        let mut buf = w.props.text.clone();
                        egui::ScrollArea::vertical()
                            .id_salt(("code_scroll", w.id))
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.add(
                                    egui::TextEdit::multiline(&mut buf)
                                        .id_salt(("code_editor", w.id))
                                        .code_editor()
                                        .desired_width(w.size.x)
                                        .desired_rows(8),
                                );
                            });
                        w.props.text = buf;
                    }
                    WidgetKind::Heading => {
                        ui.heading(w.props.rich_text(&w.props.text));
                    }
                    WidgetKind::Small => {
                        ui.small(w.props.rich_text(&w.props.text));
                    }
                    WidgetKind::Monospace => {
                        ui.monospace(w.props.rich_text(&w.props.text));
                    }
                    WidgetKind::Image => {
                        // Show placeholder with image info
                        let color = Color32::from_rgba_unmultiplied(80, 80, 80, 200);
                        egui::Frame::NONE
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
                    }
                    WidgetKind::Placeholder => {
                        let color = Color32::from_rgba_unmultiplied(
                            w.props.color[0],
                            w.props.color[1],
                            w.props.color[2],
                            w.props.color[3],
                        );
                        egui::Frame::NONE
                            .fill(color)
                            .stroke(Stroke::new(1.0_f32, Color32::GRAY))
                            .corner_radius(4.0)
                            .show(ui, |ui| {
                                ui.set_min_size(w.size);
                                ui.centered_and_justified(|ui| {
                                    ui.label(&w.props.text);
                                });
                            });
                    }
                    WidgetKind::Group => {
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            ui.set_min_size(w.size - vec2(12.0, 12.0));
                            let add_contents = |ui: &mut egui::Ui| {
                                if !w.props.text.is_empty() {
                                    ui.strong(w.props.rich_text(&w.props.text));
                                    ui.separator();
                                }
                                ui.label("(group contents)");
                            };
                            if w.props.horizontal {
                                ui.horizontal(add_contents);
                            } else {
                                ui.vertical(add_contents);
                            }
                        });
                    }
                    WidgetKind::ScrollBox => {
                        egui::Frame::NONE
                            .stroke(Stroke::new(1.0_f32, Color32::GRAY))
                            .corner_radius(4.0)
                            .show(ui, |ui| {
                                egui::ScrollArea::both()
                                    .id_salt(("scroll_box", w.id))
                                    .max_width(w.size.x - 4.0)
                                    .max_height(w.size.y - 4.0)
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        ui.label(&w.props.text);
                                    });
                            });
                    }
                    WidgetKind::TabBar => {
                        ui.horizontal(|ui| {
                            for (i, item) in w.props.items.iter().enumerate() {
                                let selected = i == w.props.selected;
                                if ui.selectable_label(selected, item).clicked() {
                                    w.props.selected = i;
                                }
                            }
                        });
                    }
                    WidgetKind::Columns => {
                        let cols = w.props.columns.max(1);
                        egui::Frame::NONE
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
                    }
                    WidgetKind::Window => {
                        egui::Frame::window(ui.style()).show(ui, |ui| {
                            ui.set_min_size(w.size - vec2(16.0, 16.0));
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.strong(&w.props.text);
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.small("✕");
                                        },
                                    );
                                });
                                ui.separator();
                                ui.label("(window contents)");
                            });
                        });
                    }
                    // A Layout kind is invisible: the canvas shows a dashed outline with its
                    // name. Its children are widgets of their own at their canvas positions.
                    WidgetKind::Horizontal
                    | WidgetKind::Vertical
                    | WidgetKind::HorizontalWrapped
                    | WidgetKind::RightToLeft
                    | WidgetKind::Grid => {
                        let outline = Rect::from_min_size(ui.max_rect().min, w.size);
                        ui.painter().add(egui::Shape::dashed_line(
                            &[
                                outline.left_top(),
                                outline.right_top(),
                                outline.right_bottom(),
                                outline.left_bottom(),
                                outline.left_top(),
                            ],
                            Stroke::new(1.0_f32, Color32::from_gray(150)),
                            6.0,
                            4.0,
                        ));
                        ui.painter().text(
                            outline.left_top() + vec2(4.0, 2.0),
                            egui::Align2::LEFT_TOP,
                            w.kind.display_name(),
                            egui::FontId::proportional(11.0),
                            Color32::from_gray(150),
                        );
                    }
                }
            });
            // A disabled widget shows its disabled tooltip. egui shows `on_hover_text` only on
            // an enabled response, and this hover-only area is registered outside the disabled
            // scope.
            if !w.props.enabled && !w.props.disabled_tooltip.is_empty() {
                let id = ui.make_persistent_id(("disabled_tooltip", w.id));
                ui.interact(rect, id, Sense::hover())
                    .on_hover_text(&w.props.disabled_tooltip);
            }
        });
        let is_edit_mode = ui
            .ctx()
            .data(|d| d.get_temp::<bool>(Id::new("edit_mode")))
            .unwrap_or(true);
        let painter = ui.painter();
        let is_selected = selected.contains(&w.id);
        let stroke = if is_selected {
            Stroke::new(2.0_f32, Color32::LIGHT_BLUE)
        } else {
            Stroke::new(1.0_f32, Color32::from_gray(90))
        };
        painter.rect_stroke(
            rect,
            CornerRadius::same(6),
            stroke,
            egui::StrokeKind::Outside,
        );
        if is_edit_mode {
            let pad = 6.0;
            let expanded = rect.expand(pad);
            let top = Rect::from_min_max(expanded.min, pos2(expanded.max.x, rect.min.y));
            let bottom = Rect::from_min_max(pos2(expanded.min.x, rect.max.y), expanded.max);
            let left = Rect::from_min_max(
                pos2(expanded.min.x, rect.min.y),
                pos2(rect.min.x, rect.max.y),
            );
            let right = Rect::from_min_max(
                pos2(rect.max.x, rect.min.y),
                pos2(expanded.max.x, rect.max.y),
            );

            let mut any_clicked = false;
            let mut drag_delta = egui::Vec2::ZERO;
            for (i, edge) in [top, right, bottom, left].into_iter().enumerate() {
                let id = ui.make_persistent_id(("edge", w.id, i as u8));
                let resp = ui.interact(edge, id, Sense::click_and_drag());
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
                if resp.clicked() {
                    any_clicked = true;
                }
                if resp.dragged() {
                    drag_delta += resp.drag_delta();
                }
            }
            if any_clicked {
                // Check if Shift is held for multi-select
                let shift_held = ui.ctx().input(|i| i.modifiers.shift);
                if shift_held {
                    // Toggle selection
                    if let Some(pos) = selected.iter().position(|&x| x == w.id) {
                        selected.remove(pos);
                    } else {
                        selected.push(w.id);
                    }
                } else {
                    // Single select
                    selected.clear();
                    selected.push(w.id);
                }
            }
            if drag_delta != egui::Vec2::ZERO {
                w.pos += drag_delta;
                w.pos = snap_pos_with_grid(w.pos, grid);
                let maxx = (canvas_rect.width() - w.size.x).max(0.0);
                let maxy = (canvas_rect.height() - w.size.y).max(0.0);
                w.pos.x = w.pos.x.clamp(0.0, maxx);
                w.pos.y = w.pos.y.clamp(0.0, maxy);
            }

            // resize handle unchanged, plus clamp
            let handle = {
                let hs = 12.0;
                Rect::from_min_size(expanded.max - vec2(hs, hs), vec2(hs, hs))
            };
            let rid = ui.make_persistent_id(("resize", w.id));
            let rresp = ui.interact(handle, rid, Sense::click_and_drag());
            if rresp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
            }
            if rresp.dragged() {
                let delta = rresp.drag_delta();
                w.size += delta;
                w.size.x = w.size.x.max(20.0).min(canvas_rect.width());
                w.size.y = w.size.y.max(16.0).min(canvas_rect.height());
            }
            ui.painter()
                .rect_filled(handle, 2.0, Color32::from_rgb(100, 160, 255));
        }
        w.pos - pos_before
    }

    fn snap_pos(&self, p: Pos2) -> Pos2 {
        pos2(
            (p.x / self.grid_size).round() * self.grid_size,
            (p.y / self.grid_size).round() * self.grid_size,
        )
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
        ui.push_id("inspector_ui", |ui| {
            ui.heading("Inspector");
            ui.separator();
            if let Some(w) = self.selected_mut() {
                ui.label(format!("ID: {:?}", w.id));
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
                ui.separator();
                let pos_before = w.pos;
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
                }
            } else {
                ui.weak("No selection");
            }
        });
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
                    self.generated = self.generate_code();
                    ui.close_kind(egui::UiKind::Menu);
                }
                if ui
                    .button("Export JSON")
                    .on_hover_text("Export project as JSON to the editor")
                    .clicked()
                {
                    if let Ok(s) = self.project.to_json() {
                        self.generated = s;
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
                        if let Some(&sel_id) = self.selected.first()
                            && let Some(w) = self.project.widgets.iter().find(|w| w.id == sel_id)
                        {
                            self.clipboard = Some(w.clone());
                        }
                        ui.close_kind(egui::UiKind::Menu);
                    }
                });
                if ui
                    .add_enabled(self.clipboard.is_some(), egui::Button::new("Paste"))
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
            });
            });

            ui.push_id("menu_view", |ui| {
                ui.menu_button("View", |ui| {
                ui.checkbox(&mut self.palette_open, "Show Palette");
                ui.checkbox(&mut self.show_grid, "Show Grid");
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
                    self.generated = self.generate_code();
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

impl eframe::App for RadBuilderApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let snapshot_before_frame = self.current_snapshot();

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
            let nudge = self.grid_size.max(1.0);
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

        // Ctrl+C: Copy first selected widget
        if copy_pressed
            && let Some(&sel_id) = self.selected.first()
            && let Some(w) = self.project.widgets.iter().find(|w| w.id == sel_id)
        {
            self.clipboard = Some(w.clone());
        }

        // Ctrl+V: Paste widget from clipboard
        if paste_pressed && self.clipboard.is_some() {
            self.paste();
        }

        // Ctrl+D: Duplicate all selected widgets
        if duplicate_pressed && !self.selected.is_empty() {
            self.duplicate_selected();
        }

        // Ctrl+G: Generate code
        if generate_pressed {
            self.generated = self.generate_code();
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

        // Set edit mode for widget rendering (inverse of preview mode)
        ctx.data_mut(|d| d.insert_temp(Id::new("edit_mode"), !self.preview_mode));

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
            self.history.commit_pending_if_changed(&self.project);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CodeGenFormat, RadBuilderApp};
    use crate::project::Project;
    use crate::widget::{DockArea, Widget, WidgetId, WidgetKind};
    use egui::{Event, Id, PointerButton, Pos2, Rect, pos2, vec2};

    /// A widget of `kind` in the Free area, nested in `parent`.
    fn widget(id: u64, kind: WidgetKind, pos: Pos2, parent: Option<u64>) -> Widget {
        Widget {
            id: WidgetId::new(id),
            kind,
            pos,
            size: kind.default_size(),
            z: id as i32,
            area: DockArea::Free,
            props: kind.default_props(),
            parent: parent.map(WidgetId::new),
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
            ctx.data_mut(|d| d.insert_temp(Id::new("edit_mode"), true));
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

    fn pos_of(app: &RadBuilderApp, id: u64) -> Pos2 {
        app.project.widget(WidgetId::new(id)).unwrap().pos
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
    fn the_area_picker_of_the_inspector_is_one_undo_step() {
        let mut app = nested_app();
        app.grid_size = 10.0;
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
            ..RadBuilderApp::default()
        };
        app.next_id = 4;
        app
    }

    #[test]
    fn every_layout_kind_renders_its_name_and_its_children_on_the_canvas() {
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
            // The name sits in the outline of the layout, which starts at its own position, and
            // the children are drawn where they lie (the canvas does not lay them out yet).
            let first = painted("FIRST").expect("the first child is painted");
            let second = painted("SECOND").expect("the second child is painted");
            assert!(name.x < first.x + 100.0 && first.y < second.y, "{kind:?}");
            assert!(second.y > name.y, "{kind:?}");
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
