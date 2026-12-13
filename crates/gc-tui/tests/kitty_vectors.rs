//! `render-kitty.mjs` parity.
mod common;

use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

use common::{int, list, string};
use gc_engine::snapshot::Snapshot;
use gc_tui::render::kitty::{
    KittyBox, KittyRenderOptions, KittyRenderer, PoseLayout, preload_pose_lookahead,
};
use serde_json::{Value, json};

/// The virtual file of the generator.
fn content(path: &str, size: usize) -> Vec<u8> {
    let last = path.bytes().last().map_or(0, usize::from);
    (0..size)
        .map(|i| u8::try_from((i * 31 + path.len() * 7 + last) % 256).unwrap_or_default())
        .collect()
}

fn renderer(max_images: usize, sizes: Arc<Value>) -> KittyRenderer {
    KittyRenderer::with_options(max_images, move |path: &Path| {
        let path = path.to_string_lossy();
        let size = sizes[path.as_ref()]
            .as_u64()
            .and_then(|size| usize::try_from(size).ok())
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        Ok(content(&path, size))
    })
}

fn vectors() -> anyhow::Result<Value> {
    Ok(serde_json::from_str(include_str!("vectors/kitty.json"))?)
}

#[test]
fn scripts_should_match_node() -> anyhow::Result<()> {
    let vectors = vectors()?;
    let sizes = Arc::new(vectors["sizes"].clone());
    for script in list(&vectors, "scripts")? {
        let mut kitty = renderer(int(&script["maxImages"])?, Arc::clone(&sizes));
        for (index, step) in list(script, "steps")?.iter().enumerate() {
            let op = &step["op"];
            let path = PathBuf::from(op["path"].as_str().unwrap_or_default());
            let out = match string(&op["op"])? {
                "preload" => json!(kitty.preload_frame(&path, op["pin"] == true)?),
                "render" => {
                    let area = &op["box"];
                    let options = &op["options"];
                    let layout = (!options["layout"].is_null())
                        .then(|| PoseLayout::from_value(&options["layout"]));
                    let result = kitty.render_frame(
                        &path,
                        KittyBox {
                            row: int(&area["row"])?,
                            col: int(&area["col"])?,
                            cols: int(&area["cols"])?,
                            rows: int(&area["rows"])?,
                        },
                        KittyRenderOptions {
                            force_place: options["forcePlace"] == true,
                            layout: layout.as_ref(),
                        },
                    )?;
                    json!({
                        "sequence": result.sequence, "imgCols": result.img_cols,
                        "imgRows": result.img_rows, "topRow": result.top_row,
                        "leftCol": result.left_col,
                    })
                }
                "clear" => json!(kitty.clear_placements()),
                "reset" => json!(kitty.reset_cache()),
                "invalidate" => json!(kitty.invalidate_image_id(int(&op["id"])?)),
                _ => json!(kitty.shrink_budget()),
            };
            assert_eq!(out, step["out"], "step {index} {op}");
            assert_eq!(json!(kitty.active_id()), step["activeId"], "step {index}");
            assert_eq!(kitty.cached_count(), int::<usize>(&step["count"])?);
            assert_eq!(kitty.max_images(), int::<usize>(&step["max"])?);
            if !step["cached"].is_null() {
                assert_eq!(json!(kitty.is_cached(&path)), step["cached"]);
            }
        }
    }
    Ok(())
}

fn paths(value: &Value) -> Arc<[PathBuf]> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(PathBuf::from)
        .collect()
}

#[test]
fn lookahead_should_match_node() -> anyhow::Result<()> {
    let vectors = vectors()?;
    let sizes = Arc::new(vectors["sizes"].clone());
    for case in list(&vectors, "lookahead")? {
        let input = &case["snap"];
        let snap = Snapshot {
            active_skin_id: String::new(),
            available_skins: Vec::new(),
            antigravity_running: true,
            visibility_override: String::new(),
            character_visible: true,
            background_tasks_active: false,
            active_work_category: None,
            is_agent_working: false,
            pose: String::new(),
            pending_pose: input["pendingPose"].as_str().map(str::to_owned),
            pending_frame_paths: paths(&input["pendingFramePaths"]),
            pose_layout: Value::Null,
            action: None,
            pose_label: String::new(),
            frame_path: None,
            frame_paths: paths(&input["framePaths"]),
            frame_index: int(&input["frameIndex"])?,
            frame_count: 0,
            bubble: None,
            context: None,
            quota: Value::Null,
            toy: Value::Null,
            model_name: String::new(),
            tool: None,
            config: Value::Null,
            show_help: false,
        };
        let mut kitty = renderer(128, Arc::clone(&sizes));
        for expected in list(case, "outs")? {
            assert_eq!(
                preload_pose_lookahead(&snap, &mut kitty)?,
                string(expected)?,
                "{input}"
            );
        }
    }
    Ok(())
}
