//! Shared vector rendering helpers.

use tiny_skia::{
    Color, FillRule, LineCap, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, Transform,
};

use crate::text::{TextRenderer, TextStyle};

pub(crate) fn color(rgb: [f32; 3], alpha: f32) -> Color {
    Color::from_rgba(rgb[0], rgb[1], rgb[2], alpha).unwrap_or(Color::TRANSPARENT)
}

pub(crate) fn fill(pixmap: &mut Pixmap, path: &Path, color: Color, scale: f32) {
    let mut paint = Paint::default();
    paint.set_color(color);
    pixmap.fill_path(
        path,
        &paint,
        FillRule::Winding,
        Transform::from_scale(scale, scale),
        None,
    );
}

pub(crate) fn stroke(
    pixmap: &mut Pixmap,
    path: &Path,
    color: Color,
    width: f32,
    round: bool,
    scale: f32,
) {
    let mut paint = Paint::default();
    paint.set_color(color);
    let stroke = Stroke {
        width,
        line_cap: if round { LineCap::Round } else { LineCap::Butt },
        ..Stroke::default()
    };
    pixmap.stroke_path(
        path,
        &paint,
        &stroke,
        Transform::from_scale(scale, scale),
        None,
    );
}

pub(crate) fn rect(x: f32, y: f32, width: f32, height: f32) -> Option<Path> {
    Some(PathBuilder::from_rect(Rect::from_xywh(
        x, y, width, height,
    )?))
}

pub(crate) fn circle(x: f32, y: f32, radius: f32) -> Option<Path> {
    PathBuilder::from_circle(x, y, radius)
}

pub(crate) fn rounded(x: f32, y: f32, width: f32, height: f32, radius: f32) -> Option<Path> {
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let radius = radius.max(0.0).min(width / 2.0).min(height / 2.0);
    let control = radius * 0.552_284_8;
    let mut p = PathBuilder::new();
    p.move_to(x + radius, y);
    p.line_to(x + width - radius, y);
    p.cubic_to(
        x + width - radius + control,
        y,
        x + width,
        y + radius - control,
        x + width,
        y + radius,
    );
    p.line_to(x + width, y + height - radius);
    p.cubic_to(
        x + width,
        y + height - radius + control,
        x + width - radius + control,
        y + height,
        x + width - radius,
        y + height,
    );
    p.line_to(x + radius, y + height);
    p.cubic_to(
        x + radius - control,
        y + height,
        x,
        y + height - radius + control,
        x,
        y + height - radius,
    );
    p.line_to(x, y + radius);
    p.cubic_to(
        x,
        y + radius - control,
        x + radius - control,
        y,
        x + radius,
        y,
    );
    p.close();
    p.finish()
}

pub(crate) fn arc(cx: f32, cy: f32, radius: f32, percent: f32) -> Option<Path> {
    let mut path = PathBuilder::new();
    let end = percent.clamp(0.0, 100.0) / 100.0 * std::f32::consts::TAU;
    for index in 0_u16..=120 {
        let angle = -std::f32::consts::FRAC_PI_2 + end * f32::from(index) / 120.0;
        let x = cx + radius * angle.cos();
        let y = cy + radius * angle.sin();
        if index == 0 {
            path.move_to(x, y);
        } else {
            path.line_to(x, y);
        }
    }
    path.finish()
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "validated finite positive device dimensions are bounded by u32"
)]
pub(crate) fn pixmap(width: i32, height: i32, scale: f32) -> Option<Pixmap> {
    if width <= 0 || height <= 0 || !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let w = (f64::from(width) * f64::from(scale)).round_ties_even();
    let h = (f64::from(height) * f64::from(scale)).round_ties_even();
    if w > f64::from(u32::MAX) || h > f64::from(u32::MAX) {
        return None;
    }
    Pixmap::new((w.max(1.0)) as u32, (h.max(1.0)) as u32)
}

pub(crate) fn text(
    renderer: &mut TextRenderer,
    pixmap: &mut Pixmap,
    value: &str,
    xy: (f32, f32),
    style: TextStyle,
    rgba: [u8; 4],
) {
    let scale = style.scale;
    let mut layout = renderer.layout(value, style);
    renderer.draw(&mut layout, pixmap, xy.0 * scale, xy.1 * scale, rgba);
}
