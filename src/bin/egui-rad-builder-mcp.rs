//! MCP server for the egui RAD builder, speaking the Model Context Protocol on stdio.
//!
//! Stdout carries the protocol, so diagnostics go to stderr.

#[tokio::main(flavor = "current_thread")]
async fn main() {
    if let Err(error) = egui_rad_builder::mcp::serve_stdio().await {
        eprintln!("egui-rad-builder-mcp: {error}");
        std::process::exit(1);
    }
}
