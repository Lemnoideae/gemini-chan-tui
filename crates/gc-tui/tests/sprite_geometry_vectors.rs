//! `sprite-geometry.mjs` parity.
mod common;

use anyhow::Context;
use common::{int, list, string};
use gc_tui::sprite_geometry::{
    SpriteAlign, SpriteAnchor, SpritePlacementRequest, compute_sprite_placement, normalize_scale,
};
use serde_json::{Value, json};

#[test]
fn geometry_should_match_node() -> anyhow::Result<()> {
    let vectors: Value = serde_json::from_str(include_str!("vectors/sprite-geometry.json"))?;
    for row in list(&vectors, "scales")? {
        let mode = normalize_scale(string(&row[0])?);
        assert_eq!(mode.as_str(), string(&row[1])?, "{row}");
    }
    for case in list(&vectors, "placements")? {
        let input = &case["request"];
        let anchor = if input["anchor"].is_null() {
            None
        } else {
            Some(SpriteAnchor {
                row: input["anchor"]["row"].as_f64().context("anchor row")?,
                col: input["anchor"]["col"].as_f64().context("anchor col")?,
            })
        };
        let out = compute_sprite_placement(&SpritePlacementRequest {
            row: int(&input["row"])?,
            col: int(&input["col"])?,
            avail_cols: int(&input["availCols"])?,
            avail_rows: int(&input["availRows"])?,
            src_width: int(&input["srcWidth"])?,
            src_height: int(&input["srcHeight"])?,
            clip_right_ratio: input["clipRightRatio"].as_f64().context("ratio")?,
            align: if input["align"] == "right" {
                SpriteAlign::Right
            } else {
                SpriteAlign::Center
            },
            scale: normalize_scale(string(&input["scale"])?),
            anchor,
        });
        let mut actual = json!({
            "srcCropW": out.src_crop_w, "srcX": out.src_x, "srcY": out.src_y,
            "srcW": out.src_w, "srcH": out.src_h, "imgRows": out.img_rows,
            "imgCols": out.img_cols, "topRow": out.top_row, "leftCol": out.left_col,
            "clamped": out.clamped,
        });
        actual["clipped"] = json!(out.clipped);
        assert_eq!(actual, case["out"], "{input}");
    }
    Ok(())
}
