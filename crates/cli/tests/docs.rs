//! Every JSON composition in `docs/3d.md` passes `lumen check`, with no warnings either.

use lumen_engine::{
    json::check_value,
    media::{AssetKind, AssetSources, MediaStore},
    render::{LocalMediaStore, RenderConfig},
};
use serde_json::{Value, json};

fn json_blocks(markdown: &str) -> Vec<Value> {
    let mut blocks = Vec::new();
    let mut current: Option<String> = None;
    for line in markdown.lines() {
        match (&mut current, line) {
            (None, "```json") => current = Some(String::new()),
            (Some(block), "```") => {
                blocks.push(serde_json::from_str(block).expect("a JSON block parses"));
                current = None;
            }
            (Some(block), line) => {
                block.push_str(line);
                block.push('\n');
            }
            (None, _) => {}
        }
    }
    blocks
}

#[test]
fn the_3d_guides_compositions_pass_check() {
    let docs = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/3d.md");
    let blocks = json_blocks(&std::fs::read_to_string(docs).expect("docs/3d.md"));
    assert!(!blocks.is_empty(), "the guide has JSON blocks");

    let dir = tempfile::tempdir().expect("temp dir");
    let store = LocalMediaStore::new(dir.path().to_path_buf(), &RenderConfig::default());
    let known_font = |family: &str| store.resolve(family, AssetKind::Font).is_ok();
    for (index, mut block) in blocks.into_iter().enumerate() {
        // The guide shows `nodes` and `connections`; the rest is the same for every example.
        block["timeline"] = json!({ "duration_frames": 30 });
        block["render_settings"] = json!({ "width": 64, "height": 36 });
        let diagnostics = check_value(
            &block,
            Some(&known_font),
            Some(&AssetSources(store.assets())),
        );
        assert!(
            diagnostics.is_empty(),
            "JSON block {index} of docs/3d.md:\n{block:#}\n{diagnostics:?}"
        );
    }
}
