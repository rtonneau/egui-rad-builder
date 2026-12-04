//! Library support for the `egui-rad-builder` application.
//!
//! The crate is primarily a desktop RAD builder for designing [`egui`] user
//! interfaces and generating Rust boilerplate for [`eframe`] applications.
//! This library target exposes the reusable, GUI-free surface: the
//! [`project::Project`] model with JSON load and save, the [`ops`] module
//! (layout operations and an undo-capable [`ops::Editor`]), code generation in
//! [`codegen`], and palette metadata in [`widget`].

#![warn(missing_docs)]
#![deny(rustdoc::broken_intra_doc_links)]
// The WidgetProps schema in `mcp` is one large `json!` literal.
#![recursion_limit = "256"]

/// Builder application state and code-generation settings.
pub mod app;
/// The design canvas: draws a project with real egui layouts.
pub mod canvas;
/// GUI-free code generation from a project.
pub mod codegen;
/// Syntax highlighting helpers used by generated-code previews.
pub mod highlight;
mod history;
/// Model Context Protocol server: named projects and widget tools for AI agents.
#[cfg(feature = "mcp")]
pub mod mcp;
/// GUI-free project operations (layout, duplicate, delete, spawn) and undo/redo.
pub mod ops;
/// The serializable project model with JSON load and save.
pub mod project;
/// Headless rendering of a project to a PNG (CPU rasterizer).
#[cfg(feature = "mcp")]
pub mod render;
/// Widget metadata, defaults, and palette categorization.
pub mod widget;

/// Returns the default design-canvas size used by new projects.
pub fn default_canvas_size() -> egui::Vec2 {
    project::Project::default().canvas_size
}
