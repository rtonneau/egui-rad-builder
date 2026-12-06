//! The Recipes of the Designer skill (`plugin/skills/egui-ui-designer/SKILL.md`) build valid
//! projects.
//!
//! Each Recipe is a fenced code block with the info string `json recipe`: an `add_widgets`
//! entries array. A `json recipe-project` block before it is the project header it starts from
//! with `import_project`. Without one, the Recipe starts from `new_project`. Every Recipe is
//! sent through the server binary, and `validate_project` on the resulting `get_project` text
//! must report no problems and no warnings.

#![cfg(feature = "mcp")]

mod mcp_client;

use mcp_client::Client;
use serde_json::{Value, json};

/// The Designer skill, as it ships in the plugin.
const SKILL: &str = include_str!("../plugin/skills/egui-ui-designer/SKILL.md");

/// One Recipe: its section title, optional project header and widget tree.
struct Recipe {
    title: String,
    header: Option<Value>,
    widgets: Value,
}

/// Reads the Recipes out of the SKILL.md text, in order.
fn recipes(markdown: &str) -> Vec<Recipe> {
    let mut found = Vec::new();
    let mut title = String::new();
    let mut header = None;
    let mut lines = markdown.lines();
    while let Some(line) = lines.next() {
        if let Some(heading) = line.strip_prefix("### ") {
            title = heading.trim().to_owned();
            continue;
        }
        let Some(info) = line.strip_prefix("```json ") else {
            continue;
        };
        let body: Vec<&str> = lines
            .by_ref()
            .take_while(|l| !l.starts_with("```"))
            .collect();
        let value: Value = serde_json::from_str(&body.join("\n"))
            .unwrap_or_else(|e| panic!("{title}: `json {info}` block is not JSON: {e}"));
        match info.trim() {
            "recipe-project" => header = Some(value),
            "recipe" => found.push(Recipe {
                title: title.clone(),
                header: header.take(),
                widgets: value,
            }),
            other => panic!("{title}: unknown block `json {other}`"),
        }
    }
    found
}

#[test]
fn the_skill_has_the_four_recipes() {
    let titles: Vec<String> = recipes(SKILL).into_iter().map(|r| r.title).collect();
    assert_eq!(
        titles,
        [
            "Settings dialog",
            "Login form",
            "Dashboard",
            "Tool palette with an inspector"
        ]
    );
}

#[test]
fn every_recipe_builds_a_valid_project() {
    let mut c = Client::start();
    c.handshake();
    for (i, recipe) in recipes(SKILL).iter().enumerate() {
        let project = format!("recipe_{i}");
        match &recipe.header {
            Some(header) => c.call(
                "import_project",
                json!({"project": project, "json": header.to_string()}),
            ),
            None => c.call("new_project", json!({"project": project})),
        }
        .json();

        let added = c.call(
            "add_widgets",
            json!({"project": project, "widgets": recipe.widgets}),
        );
        assert!(
            !added.is_error,
            "{}: add_widgets failed: {}",
            recipe.title, added.text
        );

        let text = c
            .call("get_project", json!({"project": project}))
            .ok()
            .to_owned();
        let report = c.call("validate_project", json!({"json": text})).json();
        assert_eq!(report["problems"], json!([]), "{}: {report}", recipe.title);
        assert_eq!(report["warnings"], json!([]), "{}: {report}", recipe.title);
        assert_eq!(report["valid"], true, "{}: {report}", recipe.title);

        let rendered = c.call("render_png", json!({"project": project}));
        assert!(
            !rendered.is_error,
            "{}: render_png failed: {}",
            recipe.title, rendered.text
        );
    }
    c.shutdown();
}
