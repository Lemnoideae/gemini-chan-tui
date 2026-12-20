//! Layout, header, bubble, metrics, overlays and mouse routing (`src/tui.mjs`).

use std::fmt::Write as _;

use gc_engine::{
    l10n::{quota_pool_label, t},
    snapshot::Snapshot,
    sources::api_value::format_usd,
};
use serde_json::Value;

use super::js_round;
use crate::{
    input::{MouseButton, MouseEventKind, MouseInputEvent, TuiAction},
    pose_picker::{
        Direction, InsertPosition, PosePickerEntry, PosePickerEvent, PosePickerHitTest,
        PosePickerMode, PosePickerPointer, PosePickerState, hit_test_pose_picker,
    },
    sprite_geometry::{ScaleMode, normalize_scale},
    text::{display_width, pad_right, truncate_display, wrap_text},
};

const RESET: &str = "\x1b[0m";
const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[2m";
const PURPLE: &str = "\x1b[38;5;141m";
const BORDER_SWEEP_PERIOD_MS: f64 = 2800.0;
const BORDER_SWEEP_STEP_MS: f64 = 33.0;
const BORDER_SWEEP_HEAD_MIX: f64 = 0.88;
const BORDER_SWEEP_CURVE: f64 = 1.6;

/// Which parts fit the terminal. Rows are 1-based.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TuiLayout {
    /// Terminal width.
    pub cols: usize,
    /// Terminal height.
    pub rows: usize,
    /// The header is shown.
    pub show_header: bool,
    /// The bubble box is shown.
    pub show_bubble: bool,
    /// Metric lines.
    pub metrics_count: usize,
    /// The footer is shown.
    pub show_footer: bool,
    /// Rows above the sprite.
    pub top_used: usize,
    /// Rows below the sprite.
    pub bottom_used: usize,
    /// Sprite height.
    pub sprite_rows: usize,
    /// First sprite row.
    pub sprite_start_row: usize,
}

/// Lay out a terminal; a size of zero or less means unknown (40 x 24).
#[must_use]
pub fn compute_layout(cols: i32, rows: i32) -> TuiLayout {
    let known = |value: i32, fallback: usize| {
        usize::try_from(value)
            .ok()
            .filter(|v| *v > 0)
            .unwrap_or(fallback)
    };
    let (cols, rows) = (known(cols, 40), known(rows, 24));
    let (show_bubble, metrics_count, show_footer) = match rows {
        20.. => (true, 4, true),
        18.. => (true, 3, true),
        12.. => (false, 3, true),
        8.. => (false, 2, false),
        _ => (false, 0, false),
    };
    let top_used = 1 + if show_bubble { 4 } else { 0 };
    let bottom_used = metrics_count + usize::from(show_footer);
    TuiLayout {
        cols,
        rows,
        show_header: true,
        show_bubble,
        metrics_count,
        show_footer,
        top_used,
        bottom_used,
        sprite_rows: rows.saturating_sub(top_used + bottom_used),
        sprite_start_row: top_used + 1,
    }
}

/// The xterm-256 color of the bubble border.
#[must_use]
pub fn state_border_color_code(pose: &str, style: Option<&str>) -> u8 {
    if pose == "error" {
        return 203;
    }
    if style == Some("love") || pose == "petting" || pose == "pet_nuzzle" {
        return 212;
    }
    match (pose, style) {
        ("low_quota", _) => 214,
        ("quota_half" | "sweat", _) => 221,
        ("done" | "proud" | "spin" | "reset_hype", _) => 114,
        ("magic", _) => 177,
        ("dangling", _) => 215,
        ("pout_turn", _) => 216,
        ("coding" | "holo_desk" | "wrench" | "coding_laptop" | "running_console", _) => 81,
        ("thinking" | "brainstorm" | "thinking_chin", _) | (_, Some("thought")) => 141,
        (_, Some("burst")) => 221,
        _ => 111,
    }
}

/// [`state_border_color_code`] for a character: Claude-chan's resting border is terracotta.
/// Error, affection, quota and completion colors are shared.
#[must_use]
pub fn character_border_color_code(pose: &str, style: Option<&str>, character: &str) -> u8 {
    match state_border_color_code(pose, style) {
        111 if character == "claude" => 173,
        code => code,
    }
}

/// The SGR sequence of the bubble border.
#[must_use]
pub fn state_border_color(pose: &str, style: Option<&str>) -> String {
    format!("\x1b[38;5;{}m", state_border_color_code(pose, style))
}

/// The RGB value of an xterm-256 color.
#[must_use]
pub fn xterm256_to_rgb(code: u8) -> [u8; 3] {
    const ANSI: [[u8; 3]; 16] = [
        [0, 0, 0],
        [128, 0, 0],
        [0, 128, 0],
        [128, 128, 0],
        [0, 0, 128],
        [128, 0, 128],
        [0, 128, 128],
        [192, 192, 192],
        [128, 128, 128],
        [255, 0, 0],
        [0, 255, 0],
        [255, 255, 0],
        [0, 0, 255],
        [255, 0, 255],
        [0, 255, 255],
        [255, 255, 255],
    ];
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    match code {
        0..16 => ANSI[usize::from(code)],
        232.. => [8 + (code - 232) * 10; 3],
        _ => {
            let value = usize::from(code - 16);
            [value / 36, value / 6 % 6, value % 6].map(|level| LEVELS[level])
        }
    }
}

/// The player name being typed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NameEditState {
    /// Editing.
    pub active: bool,
    /// Text so far.
    pub draft: String,
}

/// A clickable header tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderRegionId {
    /// Toy.
    Toy,
    /// Auto or pinned.
    Mode,
    /// Renderer.
    Renderer,
    /// Scale.
    Scale,
    /// Language.
    Language,
}

/// Columns of a header tag, 1-based and inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeaderHitRegion {
    /// Tag.
    pub id: HeaderRegionId,
    /// First column.
    pub start_col: usize,
    /// Last column.
    pub end_col: usize,
}

/// `[FIT]` or `[1X]`..`[6X]`.
#[must_use]
pub fn format_scale_badge(scale: ScaleMode) -> String {
    if scale == ScaleMode::Auto {
        "[FIT]".to_owned()
    } else {
        format!("[{}]", scale.as_str().to_uppercase())
    }
}

fn str_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

/// JavaScript string conversion of a snapshot member.
fn js_text(value: &Value) -> String {
    gc_core::js::to_string(value).unwrap_or_default()
}

fn translate(language: &str, key: &str) -> String {
    t(language, key, &Value::Null).unwrap_or_else(|_| key.to_owned())
}

/// The bubble border color along the perimeter at a moment.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "terminal sizes are small and color channels stay within 0..=255"
)]
fn border_sweep(cols: usize, code: u8, now_ms: f64) -> impl Fn(usize) -> String {
    let perimeter = (2 * cols + 4) as f64;
    let tail = js_round(perimeter * 0.22).max(6.0);
    let quantized = (now_ms / BORDER_SWEEP_STEP_MS).floor() * BORDER_SWEEP_STEP_MS;
    let phase =
        ((quantized % BORDER_SWEEP_PERIOD_MS) + BORDER_SWEEP_PERIOD_MS) % BORDER_SWEEP_PERIOD_MS;
    let head = phase / BORDER_SWEEP_PERIOD_MS * perimeter;
    let base = xterm256_to_rgb(code);
    move |index| {
        let distance = (head - index as f64 + perimeter) % perimeter;
        if distance >= tail {
            return format!("\x1b[38;5;{code}m");
        }
        let mix = (1.0 - distance / tail).powf(BORDER_SWEEP_CURVE) * BORDER_SWEEP_HEAD_MIX;
        let [r, g, b] = base.map(|channel| {
            let channel = f64::from(channel);
            js_round(channel + (255.0 - channel) * mix) as u8
        });
        format!("\x1b[38;2;{r};{g};{b}m")
    }
}

fn sweep_horizontal(
    chars: &str,
    index: impl Fn(usize) -> usize,
    color_at: &impl Fn(usize) -> String,
) -> String {
    let mut line = String::new();
    let mut previous = String::new();
    for (col, ch) in chars.chars().enumerate() {
        let color = color_at(index(col));
        if color != previous {
            line.push_str(&color);
        }
        line.push(ch);
        previous = color;
    }
    line + RESET
}

fn wrapped_narrow(text: &str, cols: usize) -> Vec<String> {
    let mut lines = wrap_text(text, cols.max(1), 4);
    lines.resize(lines.len().max(4), String::new());
    lines
        .iter()
        .map(|line| truncate_display(line, cols))
        .collect()
}

fn fit(line: &str, width: usize) -> String {
    pad_right(&truncate_display(line, width), width)
}

fn framed(color: &str, rows: &[String], inner: usize) -> Vec<String> {
    let rule = "─".repeat(inner + 2);
    let mut lines = vec![format!("{color}╭{rule}╮{RESET}")];
    lines.extend(
        rows.iter()
            .map(|row| format!("{color}│{RESET} {row} {color}│{RESET}")),
    );
    lines.push(format!("{color}╰{rule}╯{RESET}"));
    lines
}

fn name_box(language: &str, cols: usize, draft: &str) -> Vec<String> {
    if cols < 6 {
        return wrapped_narrow(&format!("> {draft}▏"), cols);
    }
    let inner = cols - 4;
    let full = translate(language, "tui.namePrompt.title");
    let title = if display_width(&full) <= inner {
        full
    } else {
        translate(language, "tui.namePrompt.shortTitle")
    };
    let input = if !draft.is_empty() {
        fit(&format!("> {draft}▏"), inner)
    } else if inner >= 5 {
        let placeholder = truncate_display(
            &translate(language, "tui.namePrompt.placeholder"),
            inner - 3,
        );
        let pad = " ".repeat((inner - 3).saturating_sub(display_width(&placeholder)));
        format!("> ▏{DIM}{placeholder}{RESET}{pad}")
    } else {
        fit("> ▏", inner)
    };
    framed(PURPLE, &[fit(&title, inner), input], inner)
}

/// The four bubble lines.
#[must_use]
pub fn format_bubble_box(
    snap: &Snapshot,
    cols: usize,
    name_edit: Option<&NameEditState>,
    now_ms: Option<f64>,
) -> Vec<String> {
    let language = str_of(&snap.config, "language");
    if let Some(edit) = name_edit.filter(|edit| edit.active) {
        return name_box(language, cols, &edit.draft);
    }
    if !gc_core::js::truthy(&snap.config["showBubble"]) {
        let muted = truncate_display(&translate(language, "tui.bubblesMuted"), cols);
        return vec![
            format!("{DIM}{muted}{RESET}"),
            String::new(),
            String::new(),
            String::new(),
        ];
    }
    let bubble = snap.bubble.as_ref().unwrap_or(&Value::Null);
    let text = match str_of(bubble, "text") {
        "" if language == "ko" => "",
        "" => snap.pose_label.as_str(),
        text => text,
    };
    if cols < 6 {
        return wrapped_narrow(text, cols);
    }
    let inner = cols - 4;
    let mut wrapped = wrap_text(text, inner, 2);
    wrapped.resize(wrapped.len().max(2), String::new());
    let style = bubble["style"].as_str();
    let sweep =
        now_ms.filter(|now| now.is_finite() && snap.is_agent_working && snap.pose != "error");
    let character = str_of(&snap.character, "id");
    let code = character_border_color_code(&snap.pose, style, character);
    let Some(now) = sweep else {
        let color = format!("\x1b[38;5;{code}m");
        let rows: Vec<String> = wrapped.iter().map(|line| fit(line, inner)).collect();
        return framed(&color, &rows, inner);
    };
    let color_at = border_sweep(cols, code, now);
    let rule = "─".repeat(cols - 2);
    let mut lines = vec![sweep_horizontal(&format!("╭{rule}╮"), |col| col, &color_at)];
    for (row, line) in wrapped.iter().enumerate() {
        lines.push(format!(
            "{}│{RESET} {} {}│{RESET}",
            color_at(2 * cols + 3 - row),
            fit(line, inner),
            color_at(cols + row),
        ));
    }
    lines.push(sweep_horizontal(
        &format!("╰{rule}╯"),
        |col| 2 * cols + 1 - col,
        &color_at,
    ));
    lines
}

fn header_layout(
    snap: &Snapshot,
    cols: usize,
    mouse_enabled: bool,
) -> (String, Vec<HeaderHitRegion>) {
    let icon = snap
        .action
        .as_ref()
        .and_then(|action| action["icon"].as_str())
        .filter(|icon| !icon.is_empty())
        .unwrap_or("✦");
    let auto = gc_core::js::truthy(&snap.config["autoMode"]);
    let kitty = snap.config["renderer"] == "kitty";
    let mode_tag = if auto { "[AUTO]" } else { "[PIN]" };
    let renderer_tag = if kitty { "[KITTY]" } else { "[HALF]" };
    let language_tag = str_of(&snap.config, "language").to_uppercase();
    let scale_tag = format_scale_badge(normalize_scale(str_of(&snap.config, "scale")));
    let toy_tag = match snap.toy["kind"].as_str() {
        Some("feather") => "[WAND]",
        Some("yarn") => "[YARN]",
        _ => "",
    };
    let fits = |right: &str, tag: &str| cols > display_width(right) + display_width(tag) + 3;
    let base = format!("{mode_tag} {renderer_tag} {language_tag}");
    let show_scale = fits(&base, &scale_tag);
    let with_scale = if show_scale {
        format!("{mode_tag} {renderer_tag} {scale_tag} {language_tag}")
    } else {
        base
    };
    let show_toy = !toy_tag.is_empty() && fits(&with_scale, toy_tag);
    let right_base = if show_toy {
        format!("{toy_tag} {with_scale}")
    } else {
        with_scale
    };
    let show_mouse_off = !mouse_enabled && fits(&right_base, "[M:OFF]");
    let right_width = display_width(&right_base) + if show_mouse_off { 8 } else { 0 };

    if cols <= right_width + 2 {
        let plain = truncate_display(&format!("{icon} {}", snap.pose_label), cols);
        return (format!("{BOLD}{PURPLE}{plain}{RESET}"), Vec::new());
    }
    let outfit = if snap.active_skin_id.is_empty() || snap.active_skin_id == "default" {
        ""
    } else {
        "☾ "
    };
    let name = Some(str_of(&snap.character, "name"))
        .filter(|name| !name.is_empty())
        .unwrap_or("Gemini-chan");
    let room = (cols - right_width - 1).max(1);
    // A second character must stay recognizable: in a narrow header she is just `Claude`.
    let prefix = if str_of(&snap.character, "id") == "claude"
        && display_width(&format!("{outfit}{icon} {name}")) > room
    {
        format!("{icon} Claude")
    } else {
        format!("{outfit}{icon} {name}")
    };
    let left = truncate_display(&format!("{prefix} · {}", snap.pose_label), room);
    let gap = cols
        .saturating_sub(display_width(&left) + right_width)
        .max(1);
    let mut col = display_width(&left) + gap + 1 + if show_mouse_off { 8 } else { 0 };
    let mut regions = Vec::new();
    for (id, tag, shown) in [
        (HeaderRegionId::Toy, toy_tag, show_toy),
        (HeaderRegionId::Mode, mode_tag, true),
        (HeaderRegionId::Renderer, renderer_tag, true),
        (HeaderRegionId::Scale, scale_tag.as_str(), show_scale),
        (HeaderRegionId::Language, language_tag.as_str(), true),
    ] {
        if !shown {
            continue;
        }
        let width = display_width(tag);
        regions.push(HeaderHitRegion {
            id,
            start_col: col,
            end_col: (col + width).saturating_sub(1),
        });
        col += width + 1;
    }
    let mode_color = if auto {
        "\x1b[38;5;114m"
    } else {
        "\x1b[38;5;221m"
    };
    let renderer_color = if kitty { PURPLE } else { "\x1b[38;5;81m" };
    let mut text = format!("{BOLD}{PURPLE}{left}{RESET}{}", " ".repeat(gap));
    if show_mouse_off {
        let _ = write!(text, "{DIM}[M:OFF]{RESET} ");
    }
    if show_toy {
        let _ = write!(text, "\x1b[38;5;212m{toy_tag}{RESET} ");
    }
    let _ = write!(
        text,
        "{mode_color}{mode_tag}{RESET} {renderer_color}{renderer_tag}{RESET}"
    );
    if show_scale {
        let _ = write!(text, " {DIM}{scale_tag}{RESET}");
    }
    let _ = write!(text, " {DIM}{language_tag}{RESET}");
    (text, regions)
}

/// The title line. `_scale_clamped` does not change it, as in JavaScript.
#[must_use]
pub fn format_header(
    snap: &Snapshot,
    cols: usize,
    _scale_clamped: bool,
    mouse_enabled: bool,
) -> String {
    header_layout(snap, cols, mouse_enabled).0
}

/// The clickable tags of [`format_header`].
#[must_use]
pub fn compute_header_hit_regions(
    snap: &Snapshot,
    cols: usize,
    _scale_clamped: bool,
    mouse_enabled: bool,
) -> Vec<HeaderHitRegion> {
    header_layout(snap, cols, mouse_enabled).1
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "bar widths are at most 16 and the values are clamped"
)]
fn progress_bar(percent: f64, width: usize, color: &str) -> String {
    let filled = js_round(percent.clamp(0.0, 100.0) / 100.0 * width as f64) as usize;
    let filled = filled.min(width);
    format!(
        "{color}{}\x1b[38;5;238m{}{RESET}",
        "█".repeat(filled),
        "░".repeat(width - filled)
    )
}

/// A quota bar with a gap after each segment and a mark at today's floor.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "bar widths are at most 16 and the values are clamped"
)]
fn segmented_bar(
    percent: f64,
    width: usize,
    color: &str,
    segments: usize,
    expected: Option<f64>,
) -> String {
    let filled = js_round(percent.clamp(0.0, 100.0) / 100.0 * width as f64) as usize;
    let mark = expected
        .filter(|e| *e > 0.0 && *e < 1.0)
        .map(|e| ((e * width as f64) as usize).min(width.saturating_sub(1)));
    let mut bar = String::new();
    for cell in 0..width {
        // A segment ends inside this cell when the segment index changes at its right edge.
        let boundary = cell + 1 < width && (cell + 1) * segments / width != cell * segments / width;
        if mark == Some(cell) {
            bar.push_str("\x1b[38;5;231m▏");
        } else {
            bar.push_str(if cell < filled {
                color
            } else {
                "\x1b[38;5;238m"
            });
            bar.push(if boundary { '▉' } else { '█' });
        }
    }
    bar.push_str(RESET);
    bar
}

/// Red below 20%, then the provider color; pools without a provider keep the traffic light.
fn quota_color(percent: f64, provider: &str) -> &'static str {
    match provider {
        _ if percent < 20.0 => "\x1b[38;5;203m",
        "gemini" => "\x1b[38;5;105m",
        "claude" => "\x1b[38;5;173m",
        _ if percent < 50.0 => "\x1b[38;5;221m",
        _ => "\x1b[38;5;114m",
    }
}

/// The quota line's text: percentage and countdown outlast the pace, then the pool name.
fn quota_detail(snap: &Snapshot, cols: usize, width: usize) -> String {
    let language = str_of(&snap.config, "language");
    let selected = &snap.quota["selected"];
    let percent = format!("{}%", js_text(&selected["percent"]));
    let label = quota_pool_label(language, str_of(selected, "id"));
    let countdown = str_of(selected, "countdown");
    let status = str_of(&selected["meter"], "status");
    let stale = if !gc_core::js::truthy(&snap.quota["stale"]) {
        String::new()
    } else if cols >= 54 {
        format!(" ({})", translate(language, "tui.quota.stale"))
    } else {
        "~".to_owned()
    };
    let weekly = !status.is_empty() || selected["meter"]["segments"].as_u64() >= Some(2);
    if !weekly {
        let mut detail = format!("{percent} {label}");
        if !countdown.is_empty() && cols >= 46 {
            let _ = write!(detail, " · {countdown}");
        }
        detail.push_str(&stale);
        return truncate_display(&detail, width);
    }
    let join = |name: bool, pace: bool| {
        let mut detail = percent.clone();
        if name {
            let _ = write!(detail, " {label}");
        }
        for part in [countdown, if pace { status } else { "" }] {
            if !part.is_empty() {
                let _ = write!(detail, " · {part}");
            }
        }
        detail + &stale
    };
    let detail = [(true, true), (false, true), (true, false), (false, false)]
        .into_iter()
        .map(|(name, pace)| join(name, pace))
        .find(|detail| display_width(detail) <= width)
        .unwrap_or_else(|| join(false, false));
    truncate_display(&detail, width)
}

/// Context, quota and model lines.
#[must_use]
pub fn format_metrics(snap: &Snapshot, cols: usize) -> [String; 3] {
    let language = str_of(&snap.config, "language");
    // floor(cols * 0.28), limited to 4..=16.
    let bar_width = (cols.saturating_mul(28) / 100).clamp(4, 16);
    let detail_width = cols.saturating_sub(7 + bar_width).max(1);
    let waiting = |key: &str| {
        let text = truncate_display(&translate(language, key), cols);
        format!("{DIM}{text}{RESET}")
    };

    let context = snap.context.as_ref().unwrap_or(&Value::Null);
    let context_line = if gc_core::js::truthy(&context["available"]) {
        let percent = context["percent"].as_f64().unwrap_or(0.0);
        let color = if percent >= 85.0 {
            "\x1b[38;5;203m"
        } else if percent >= 65.0 {
            "\x1b[38;5;221m"
        } else {
            "\x1b[38;5;81m"
        };
        let mut detail = format!(
            "{}% ({}/{})",
            js_text(&context["percent"]),
            js_text(&context["usedText"]),
            js_text(&context["limitText"])
        );
        if !context["cacheHitPct"].is_null() && cols >= 44 {
            let _ = write!(detail, " c:{}%", js_text(&context["cacheHitPct"]));
        }
        format!(
            "CTX   {} {}",
            progress_bar(percent, bar_width, color),
            truncate_display(&detail, detail_width)
        )
    } else {
        waiting("tui.ctxWaiting")
    };

    let selected = &snap.quota["selected"];
    let quota_line =
        if gc_core::js::truthy(&snap.quota["available"]) && gc_core::js::truthy(selected) {
            let percent = selected["percent"].as_f64().unwrap_or(0.0);
            // The unrounded fraction decides the low-quota color, as upstream does.
            let exact = selected["fraction"].as_f64().map_or(percent, |f| f * 100.0);
            let color = quota_color(exact, str_of(selected, "provider"));
            let segments = selected["meter"]["segments"]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .filter(|n| *n >= 2);
            let bar = segments.map_or_else(
                || progress_bar(percent, bar_width, color),
                |segments| {
                    let expected = selected["meter"]["expected"].as_f64();
                    segmented_bar(percent, bar_width, color, segments, expected)
                },
            );
            format!("Quota {bar} {}", quota_detail(snap, cols, detail_width))
        } else {
            waiting("tui.quotaWaiting")
        };

    let tool = snap
        .tool
        .as_deref()
        .filter(|tool| !tool.is_empty())
        .map_or_else(String::new, |tool| format!(" · {tool}"));
    let info = info_line(snap, cols, &tool, None);
    [context_line, quota_line, info]
}

/// Model and tool on the left; an optional estimate and the pet count on the right.
fn info_line(snap: &Snapshot, cols: usize, tool: &str, estimate: Option<&str>) -> String {
    let pets = format!("♥ {}", js_text(&snap.config["petCount"]));
    let name = format!("{}{tool}", snap.model_name);
    // The estimate is shown only when it does not shorten the model and tool.
    let estimate = estimate.filter(|estimate| {
        display_width(&name) + display_width(estimate) + display_width(&pets) + 3 <= cols
    });
    let estimate_width = estimate.map_or(0, |estimate| display_width(estimate) + 2);
    let model = truncate_display(&name, cols.saturating_sub(display_width(&pets) + 3).max(1));
    let gap = cols
        .saturating_sub(display_width(&model) + display_width(&pets) + estimate_width)
        .max(1);
    let estimate = estimate.map_or_else(String::new, |e| format!("{DIM}{e}{RESET}  "));
    format!(
        "{DIM}{model}{RESET}{}{estimate}\x1b[38;5;212m{pets}{RESET}",
        " ".repeat(gap)
    )
}

/// `$1.23 (-$0.45)`, or `—` without a price.
fn cost_and_saving(estimate: &Value) -> String {
    let cost = estimate["costUsd"].as_f64();
    let saved = estimate["savingsUsd"].as_f64();
    match saved {
        Some(_) if cost.is_some() => {
            format!("{} (-{})", format_usd(cost), format_usd(saved))
        }
        _ => format_usd(cost),
    }
}

fn unpriced(estimate: &Value) -> bool {
    estimate["unpricedCalls"].as_u64().unwrap_or(0) > 0
}

/// The API estimate of the conversation and of the selected cycle.
#[must_use]
pub fn format_api_line(snap: &Snapshot, cols: usize) -> String {
    let api = &snap.api_value;
    let (chat, cycle) = (&api["conversation"], &api["cycle"]);
    let period = if api["period"] == "5h" { "5h" } else { "7d" };
    let provider = api["provider"].as_str().unwrap_or("auto");
    let mark = |estimate: &Value| if unpriced(estimate) { "*" } else { "" };
    let full = format!(
        "API[{period}/{provider}] Chat {}{} | {period} {}{}",
        cost_and_saving(chat),
        mark(chat),
        cost_and_saving(cycle),
        mark(cycle),
    );
    let line = if display_width(&full) <= cols {
        full
    } else {
        let any = if unpriced(chat) || unpriced(cycle) {
            "*"
        } else {
            ""
        };
        format!(
            "API {} / {period} {}{any}",
            format_usd(chat["costUsd"].as_f64()),
            format_usd(cycle["costUsd"].as_f64()),
        )
    };
    format!("{DIM}{}{RESET}", truncate_display(&line, cols))
}

/// The metric lines of a layout with `count` of them.
#[must_use]
pub fn format_metric_lines(snap: &Snapshot, cols: usize, count: usize) -> Vec<String> {
    let [context, quota, info] = format_metrics(snap, cols);
    let mut lines = match count {
        4.. => vec![context, quota, format_api_line(snap, cols), info],
        // Without a line of its own the conversation estimate joins the model line.
        3 => {
            let chat = &snap.api_value["conversation"];
            let info = if chat["costUsd"].is_number() {
                let mark = if unpriced(chat) { "*" } else { "" };
                let estimate = format!("{}{mark}", cost_and_saving(chat));
                let tool = snap
                    .tool
                    .as_deref()
                    .filter(|tool| !tool.is_empty())
                    .map_or_else(String::new, |tool| format!(" · {tool}"));
                info_line(snap, cols, &tool, Some(&estimate))
            } else {
                info
            };
            vec![context, quota, info]
        }
        _ => vec![context, quota, info],
    };
    lines.truncate(count);
    lines
}

/// The help panel filling `rows`.
#[must_use]
pub fn format_help_lines(cols: usize, rows: usize, language: &str) -> Vec<String> {
    let box_width = cols.clamp(4, 46);
    let inner = box_width.saturating_sub(4).max(1);
    let shortcuts: Vec<String> = [
        "renderer",
        "scale",
        "visibility",
        "pet",
        "poke",
        "feed",
        "pin",
        "auto",
        "name",
        "lang",
        "skin",
        "bubbles",
        "quota",
        "toy",
        "mouse",
        "help",
        "quit",
    ]
    .iter()
    .map(|key| translate(language, &format!("tui.help.{key}")))
    .collect();
    let mut items = vec![translate(language, "tui.help.title")];
    if rows >= shortcuts.len() + 4 {
        items.push("───────────────────────────".to_owned());
        items.extend(shortcuts);
    } else if rows >= shortcuts.len() + 3 {
        items.extend(shortcuts);
    } else {
        // Keep quota, toy and quit visible on short terminals.
        let toggle_help = shortcuts.len() - 2;
        items.extend(
            shortcuts
                .into_iter()
                .enumerate()
                .filter(|(index, _)| ![2, 4, 6, toggle_help].contains(index))
                .map(|(_, item)| item),
        );
    }
    let top = rows.saturating_sub(items.len() + 2) / 2;
    let pad = " ".repeat(cols.saturating_sub(box_width) / 2);
    let rule = "─".repeat(inner + 2);
    let mut lines = vec![String::new(); top];
    lines.push(format!("{pad}{PURPLE}╭{rule}╮{RESET}"));
    for item in items {
        if lines.len() + 1 >= rows {
            break;
        }
        lines.push(format!(
            "{pad}{PURPLE}│{RESET} {} {PURPLE}│{RESET}",
            fit(&item, inner)
        ));
    }
    if lines.len() < rows {
        lines.push(format!("{pad}{PURPLE}╰{rule}╯{RESET}"));
    }
    lines.resize(rows, String::new());
    lines
}

/// The sprite area while the character is hidden.
#[must_use]
pub fn format_standby_lines(
    cols: usize,
    rows: usize,
    antigravity_running: bool,
    language: &str,
) -> Vec<String> {
    let title_key = if antigravity_running {
        "tui.standby.hidden"
    } else {
        "tui.standby.title"
    };
    let center = rows.saturating_sub(2) / 2;
    (0..rows)
        .map(|row| {
            let text = if row == center {
                translate(language, title_key)
            } else if row == center + 1 {
                translate(language, "tui.standby.hint")
            } else {
                String::new()
            };
            let line = truncate_display(&text, cols);
            let pad = cols.saturating_sub(display_width(&line)) / 2;
            format!("{}{line}", " ".repeat(pad))
        })
        .collect()
}

/// The sprite area when the sprite does not fit.
#[must_use]
pub fn format_too_small_lines(cols: usize, rows: usize, language: &str) -> Vec<String> {
    (0..rows)
        .map(|row| {
            if row == rows / 2 {
                let text = truncate_display(&translate(language, "tui.tooSmall"), cols);
                format!("{DIM}{text}{RESET}")
            } else {
                String::new()
            }
        })
        .collect()
}

/// The key hint line, or the name draft when there is no bubble box to hold it.
#[must_use]
pub fn format_footer(
    cols: usize,
    language: &str,
    name_edit: Option<&NameEditState>,
    show_bubble: bool,
    pose_picker: Option<&PosePickerState>,
) -> String {
    let editing = name_edit.filter(|edit| edit.active);
    if let Some(edit) = editing.filter(|_| !show_bubble) {
        let text = truncate_display(&format!("> {}▏ (Enter/Esc)", edit.draft), cols);
        return format!("{PURPLE}{text}{RESET}");
    }
    let width = if cols >= 54 { "wide" } else { "narrow" };
    let key = match pose_picker.filter(|picker| picker.active && editing.is_none()) {
        Some(picker) if picker.mode == PosePickerMode::Insert => {
            format!("tui.picker.hintInsert.{width}")
        }
        Some(_) => format!("tui.picker.hintNormal.{width}"),
        None => format!("tui.hint.{width}"),
    };
    let text = truncate_display(&translate(language, &key), cols);
    format!("{DIM}{text}{RESET}")
}

/// What a mouse event does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolvedMouseAction {
    /// A command.
    Action(TuiAction),
    /// A picker event.
    Picker(PosePickerEvent),
    /// Right click on a picker entry.
    PickerItemToggle {
        /// Filtered index.
        index: usize,
        /// The entry.
        item: PosePickerEntry,
    },
}

/// The screen state a mouse event is resolved against.
#[derive(Clone, Copy)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent screen flags, as in the JS options object"
)]
pub struct MouseContext<'a> {
    /// Layout.
    pub layout: &'a TuiLayout,
    /// Snapshot.
    pub snap: &'a Snapshot,
    /// Passed to the header.
    pub scale_clamped: bool,
    /// Picker state.
    pub picker: Option<&'a PosePickerState>,
    /// Picker entries.
    pub picker_items: &'a [PosePickerEntry],
    /// The help panel is open.
    pub show_help: bool,
    /// The name is being edited.
    pub name_edit_active: bool,
    /// Mouse capture is on.
    pub mouse_enabled: bool,
}

fn picker_action(
    event: &MouseInputEvent,
    context: &MouseContext<'_>,
    state: &PosePickerState,
) -> Option<ResolvedMouseAction> {
    use ResolvedMouseAction::{Picker, PickerItemToggle};
    if event.kind == MouseEventKind::Wheel {
        let direction = if event.button == MouseButton::WheelUp {
            Direction::Up
        } else {
            Direction::Down
        };
        return Some(Picker(PosePickerEvent::Move(direction)));
    }
    let left = event.kind == MouseEventKind::Press && event.button == MouseButton::Left;
    let signed = |value: usize| i64::try_from(value).unwrap_or(i64::MAX);
    let hit = hit_test_pose_picker(
        state,
        context.picker_items,
        PosePickerPointer {
            cols: context.layout.cols,
            rows: context.layout.sprite_rows,
            sprite_start_row: signed(context.layout.sprite_start_row),
            col: signed(event.col),
            row: signed(event.row),
        },
    );
    match hit {
        PosePickerHitTest::Outside if left => Some(Picker(PosePickerEvent::Escape)),
        PosePickerHitTest::Search if left => {
            Some(Picker(PosePickerEvent::EnterInsert(InsertPosition::End)))
        }
        PosePickerHitTest::Item { index, .. } if left => {
            Some(Picker(PosePickerEvent::SelectIndex {
                index: signed(index),
                confirm: true,
            }))
        }
        PosePickerHitTest::Item { index, item } if event.button == MouseButton::Right => {
            Some(PickerItemToggle { index, item })
        }
        _ => None,
    }
}

/// Route a press or wheel step to a command.
#[must_use]
pub fn resolve_mouse_action(
    event: &MouseInputEvent,
    context: &MouseContext<'_>,
) -> Option<ResolvedMouseAction> {
    use ResolvedMouseAction::Action;
    if matches!(event.kind, MouseEventKind::Release | MouseEventKind::Drag)
        || context.name_edit_active
    {
        return None;
    }
    let press = event.kind == MouseEventKind::Press;
    let left = press && event.button == MouseButton::Left;
    if context.show_help {
        return left.then_some(Action(TuiAction::ToggleHelp));
    }
    if let Some(state) = context.picker.filter(|state| state.active) {
        return picker_action(event, context, state);
    }
    let layout = context.layout;
    if event.row == 1 && (left || (press && event.button == MouseButton::Right)) {
        let regions = compute_header_hit_regions(
            context.snap,
            layout.cols,
            context.scale_clamped,
            context.mouse_enabled,
        );
        let hit = regions
            .iter()
            .find(|r| event.col >= r.start_col && event.col <= r.end_col)
            .filter(|_| left)?;
        return Some(Action(match hit.id {
            HeaderRegionId::Toy => TuiAction::CycleToy,
            HeaderRegionId::Mode if gc_core::js::truthy(&context.snap.config["autoMode"]) => {
                TuiAction::OpenPosePicker
            }
            HeaderRegionId::Mode => TuiAction::Auto,
            HeaderRegionId::Renderer => TuiAction::ToggleRenderer,
            HeaderRegionId::Scale => TuiAction::CycleScale,
            HeaderRegionId::Language => TuiAction::CycleLanguage,
        }));
    }
    if layout.show_bubble && (2..=5).contains(&event.row) && left {
        return Some(Action(TuiAction::ToggleBubbles));
    }
    let sprite_end = layout.sprite_start_row + layout.sprite_rows;
    if event.row >= layout.sprite_start_row && event.row < sprite_end {
        return Some(Action(match event.button {
            MouseButton::Left => TuiAction::Pet,
            MouseButton::Right => TuiAction::PlayToy,
            MouseButton::Middle => TuiAction::Feed,
            MouseButton::WheelUp => TuiAction::ScaleUp,
            MouseButton::WheelDown => TuiAction::ScaleDown,
        }));
    }
    if layout.metrics_count >= 2 && event.row == sprite_end + 1 {
        if event.button == MouseButton::Right {
            return Some(Action(TuiAction::RefreshQuota));
        }
        if left || event.kind == MouseEventKind::Wheel {
            return Some(Action(TuiAction::CycleQuotaPool));
        }
    }
    None
}
