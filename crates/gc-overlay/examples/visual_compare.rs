//! Render offscreen fixtures for `tests/oracle/p5/visual_compare.py`.

use gc_overlay::{
    hud::HudRenderer,
    rings::{RingKind, RingRenderer},
    shadow::{self, SHADOW_COLOR, ShadowMap},
};
use serde_json::{Value, json};
use std::{
    error::Error,
    path::{Path, PathBuf},
};
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

const KOREAN: &str = "안녕하세요. 오늘 하루도 즐겁게 보내세요. 함께 코드를 작성하고 문제를 해결해 봅시다. 이 문장은 세 줄을 넘어가므로 말줄임표로 끝나야 합니다.";

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn snapshot() -> Value {
    json!({"overlayConfig":{"size":220,"anchor":"bottom-right","shadow":"medium","ctxReadout":"percent","showCharacter":true,"showBubble":true},"bubble":{"text":"Hello there!","style":"love"},"toy":{"kind":"yarn"},"context":{"available":true,"percent":37,"usedText":"37k","limitText":"100k","cacheHitPct":28},"quota":{"selected":{"id":"pro","percent":37},"lowQuota":false,"pools":[{"id":"pro","percent":37,"countdown":"1h"}]},"modelName":"Gemini Pro","labels":{"ctxCardTitle":"Context","quotaCardTitle":"Quota","cacheHit":"Cache","noData":"No data"}})
}

fn save(pixmap: &Pixmap, output: &Path, name: &str) -> Result<()> {
    pixmap.save_png(output.join(format!("rust-{name}.png")))?;
    Ok(())
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "fixture dimensions and opacity are finite and bounded"
)]
fn shadows(output: &Path, frame: &Path) -> Result<()> {
    let source = Pixmap::load_png(frame)?;
    let mut sprite = Pixmap::new(220, 220).ok_or("sprite allocation")?;
    let paint = PixmapPaint {
        quality: FilterQuality::Bilinear,
        ..PixmapPaint::default()
    };
    sprite.draw_pixmap(
        0,
        0,
        source.as_ref(),
        &paint,
        Transform::from_scale(
            220.0 / source.width() as f32,
            220.0 / source.height() as f32,
        ),
        None,
    );
    for name in ["off", "soft", "medium", "strong"] {
        let mut canvas = Pixmap::new(280, 280).ok_or("canvas allocation")?;
        if let Some(preset) = shadow::preset(name) {
            let pad = shadow::sprite_shadow_pad(preset, 1.0, 1.0).ok_or("padding")?;
            let map = ShadowMap::build(sprite.data(), 220, 220, (pad.x, pad.y), preset)
                .ok_or("shadow map")?;
            let mut mask = Pixmap::new(map.width, map.height).ok_or("mask allocation")?;
            for (pixel, alpha) in mask
                .data_mut()
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(map.alpha)
            {
                let a = (f64::from(alpha) * preset.alpha).round() as u8;
                for channel in 0..3 {
                    pixel[channel] =
                        ((u16::from(SHADOW_COLOR[channel]) * u16::from(a) + 127) / 255) as u8;
                }
                pixel[3] = a;
            }
            let full = 220 + 2 * pad.x;
            let transform = Transform::from_scale(
                full as f32 / map.width as f32,
                full as f32 / map.height as f32,
            )
            .post_translate(
                30.0 - pad.x as f32,
                30.0 - pad.y as f32 + preset.offset_y as f32,
            );
            canvas.draw_pixmap(0, 0, mask.as_ref(), &paint, transform, None);
        }
        canvas.draw_pixmap(30, 30, sprite.as_ref(), &paint, Transform::identity(), None);
        save(&canvas, output, &format!("shadow-{name}"))?;
    }
    Ok(())
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let output = PathBuf::from(args.next().ok_or("expected output directory")?);
    let frame = PathBuf::from(args.next().ok_or("expected sprite PNG path")?);
    std::fs::create_dir_all(&output)?;
    shadows(&output, &frame)?;
    let mut snap = snapshot();
    let mut hud = HudRenderer::new()?;
    for (name, text) in [("bubble-short", "Hello there!"), ("bubble-korean", KOREAN)] {
        snap["bubble"]["text"] = json!(text);
        save(
            hud.render(&snap, 284, 330, 1.0).ok_or("HUD allocation")?,
            &output,
            name,
        )?;
    }
    let mut rings = RingRenderer::new()?;
    for (kind, name) in [(RingKind::Context, "ctx"), (RingKind::Quota, "quota")] {
        for percent in [0, 37, 100] {
            snap["context"]["percent"] = json!(percent);
            snap["quota"]["selected"]["percent"] = json!(percent);
            save(
                rings
                    .render(&snap, kind, false, 1.0)
                    .ok_or("ring allocation")?,
                &output,
                &format!("{name}-{percent}"),
            )?;
        }
    }
    snap["context"]["percent"] = json!(37);
    save(
        rings
            .render(&snap, RingKind::Context, true, 1.0)
            .ok_or("card allocation")?,
        &output,
        "ctx-card",
    )?;
    Ok(())
}
