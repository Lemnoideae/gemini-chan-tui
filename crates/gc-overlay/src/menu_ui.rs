//! Compositor-independent popover menu: layout, level state and rasterisation.
//!
//! The Wayland side turns each [`Level`] into an `xdg_popup` and may only attach
//! a buffer once [`MenuState::can_draw`] reports that it was configured.

use serde_json::Value;
use tiny_skia::{PathBuilder, Pixmap};

use crate::menu::{MenuItem, MenuKind};
use crate::render;
use crate::text::{TextRenderer, TextStyle};

/// Height of an entry.
const ROW_H: i32 = 26;
/// Height of a separator.
const SEPARATOR_H: i32 = 9;
/// Padding around the entries.
const PAD: i32 = 6;
/// Space for the check or radio mark.
const MARK_W: i32 = 24;
/// Space for the submenu arrow.
const ARROW_W: i32 = 22;
const MIN_W: i32 = 180;
const MAX_W: i32 = 320;
const FONT_SIZE: f32 = 13.0;

/// Logical geometry of one menu level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// Popup width.
    pub width: i32,
    /// Popup height.
    pub height: i32,
    /// `(y, height)` of every item.
    pub rows: Vec<(i32, i32)>,
}

/// Whether an item reacts to the pointer.
#[must_use]
pub fn enabled(item: &MenuItem) -> bool {
    match item.kind {
        MenuKind::Separator => false,
        MenuKind::Submenu => !item.children.is_empty(),
        MenuKind::Normal | MenuKind::Check | MenuKind::Radio => item.command.is_some(),
    }
}

impl Layout {
    /// Lay out items given a label measurement in logical pixels.
    #[must_use]
    pub fn new(items: &[MenuItem], mut label_width: impl FnMut(&str) -> i32) -> Self {
        let mut rows = Vec::with_capacity(items.len());
        let mut y = PAD;
        let mut widest = 0;
        for item in items {
            let height = if item.kind == MenuKind::Separator {
                SEPARATOR_H
            } else {
                widest = widest.max(label_width(&item.label));
                ROW_H
            };
            rows.push((y, height));
            y += height;
        }
        Self {
            width: (widest + 2 * PAD + MARK_W + ARROW_W).clamp(MIN_W, MAX_W),
            height: y + PAD,
            rows,
        }
    }

    /// Enabled item at a popup-local point.
    #[must_use]
    pub fn hit(&self, items: &[MenuItem], x: f64, y: f64) -> Option<usize> {
        if x < 0.0 || x >= f64::from(self.width) {
            return None;
        }
        self.rows
            .iter()
            .zip(items)
            .position(|(&(top, height), item)| {
                enabled(item) && f64::from(top) <= y && y < f64::from(top + height)
            })
    }

    /// Anchor rectangle, in this popup, for the submenu of `row`.
    #[must_use]
    pub fn submenu_anchor(&self, row: usize) -> (i32, i32, i32, i32) {
        let (y, height) = self.rows.get(row).copied().unwrap_or((0, ROW_H));
        (0, y, self.width, height)
    }
}

/// Which side a popup is anchored to and grows toward.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    /// Anchor at the top right of the anchor rectangle instead of the top left.
    pub anchor_right: bool,
    /// Grow toward the left.
    pub gravity_left: bool,
}

/// Cascade rightward by default; a flipped parent makes its children open leftward.
#[must_use]
pub const fn placement(submenu: bool, leftward: bool) -> Placement {
    Placement {
        anchor_right: submenu && !leftward,
        gravity_left: leftward,
    }
}

/// Top-left of an anchored layer window in output coordinates.
#[must_use]
pub const fn window_origin(
    output: (i32, i32),
    anchor_top: bool,
    anchor_right: bool,
    margins: (i32, i32),
    size: (i32, i32),
) -> (i32, i32) {
    (
        if anchor_right {
            output.0 - margins.0 - size.0
        } else {
            margins.0
        },
        if anchor_top {
            margins.1
        } else {
            output.1 - margins.1 - size.1
        },
    )
}

/// One open popup level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Level {
    /// Submenu row indices leading here from the root.
    pub path: Vec<usize>,
    /// Highlighted row.
    pub hover: Option<usize>,
    /// The first configure was acknowledged.
    pub configured: bool,
    /// Placed left of its parent.
    pub leftward: bool,
}

/// What the Wayland side must do after a state change.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Repaint a level.
    Redraw(usize),
    /// Destroy this level and all levels above it.
    CloseFrom(usize),
    /// Create a popup for the last level of [`MenuState::levels`].
    Open,
    /// Close the menu and run this command.
    Run(Value),
}

/// Keyboard focus of a menu that has no outside-click catcher.
#[derive(Debug, Default, Clone, Copy)]
pub struct FocusTracker {
    seen: bool,
    lost: bool,
}

impl FocusTracker {
    /// The menu gained keyboard focus.
    pub fn enter(&mut self) {
        self.seen = true;
        self.lost = false;
    }
    /// The menu lost keyboard focus; it closes only if it had focus before.
    pub fn leave(&mut self) {
        self.lost = self.seen;
    }
    /// Whether the menu should close.
    #[must_use]
    pub const fn lost(self) -> bool {
        self.lost
    }
}

/// Items and open levels of one menu.
#[derive(Debug, Clone, PartialEq)]
pub struct MenuState {
    items: Vec<MenuItem>,
    levels: Vec<Level>,
}

impl MenuState {
    /// A menu with only its root level open.
    #[must_use]
    pub fn new(items: Vec<MenuItem>) -> Self {
        Self {
            items,
            levels: vec![Level {
                path: Vec::new(),
                hover: None,
                configured: false,
                leftward: false,
            }],
        }
    }

    /// Open levels, root first.
    #[must_use]
    pub fn levels(&self) -> &[Level] {
        &self.levels
    }

    /// Entries shown by a level.
    #[must_use]
    pub fn items(&self, level: usize) -> &[MenuItem] {
        let mut items = self.items.as_slice();
        let Some(level) = self.levels.get(level) else {
            return &[];
        };
        for &row in &level.path {
            items = items.get(row).map_or(&[], |item| &item.children);
        }
        items
    }

    /// Record a configure; `x` is the popup position relative to its parent.
    pub fn configure(&mut self, level: usize, x: i32) {
        if let Some(open) = self.levels.get_mut(level) {
            open.configured = true;
            if level > 0 {
                open.leftward = x < 0;
            }
        }
    }

    /// Whether a buffer may be attached to this level.
    #[must_use]
    pub fn can_draw(&self, level: usize) -> bool {
        self.levels.get(level).is_some_and(|open| open.configured)
    }

    /// Escape closes the newest level. Returns the number of levels to keep,
    /// or `None` when the whole menu closes. `popups` is the number on screen.
    pub fn escape(&mut self, popups: usize) -> Option<usize> {
        let top = popups.saturating_sub(1);
        if top == 0 {
            return None;
        }
        self.truncate(top);
        Some(top)
    }

    /// Forget closed levels.
    pub fn truncate(&mut self, level: usize) {
        self.levels.truncate(level);
    }

    /// Highlight a row and open or close the submenu chain to match.
    pub fn hover(&mut self, level: usize, row: Option<usize>) -> Vec<Change> {
        let mut changes = Vec::new();
        // Leaving a popup toward its open submenu keeps the parent row lit.
        if row.is_none() && self.levels.len() > level + 1 {
            return changes;
        }
        let Some(open) = self.levels.get_mut(level) else {
            return changes;
        };
        if open.hover != row {
            open.hover = row;
            changes.push(Change::Redraw(level));
        }
        let Some(row) = row else {
            return changes;
        };
        if self
            .levels
            .get(level + 1)
            .is_some_and(|child| child.path.last() == Some(&row))
        {
            return changes;
        }
        if self.levels.len() > level + 1 {
            self.truncate(level + 1);
            changes.push(Change::CloseFrom(level + 1));
        }
        let submenu = self
            .items(level)
            .get(row)
            .is_some_and(|item| item.kind == MenuKind::Submenu && enabled(item));
        if submenu && let Some(parent) = self.levels.get(level) {
            let mut path = parent.path.clone();
            path.push(row);
            let leftward = parent.leftward;
            self.levels.push(Level {
                path,
                hover: None,
                configured: false,
                leftward,
            });
            changes.push(Change::Open);
        }
        changes
    }

    /// Activate a row by click.
    pub fn activate(&mut self, level: usize, row: usize) -> Vec<Change> {
        match self.items(level).get(row) {
            Some(item) if !enabled(item) => Vec::new(),
            Some(item) if item.kind == MenuKind::Submenu => self.hover(level, Some(row)),
            Some(MenuItem {
                command: Some(command),
                ..
            }) => vec![Change::Run(command.clone())],
            _ => Vec::new(),
        }
    }
}

fn style(width: f32, scale: f32) -> TextStyle {
    TextStyle {
        width,
        size: FONT_SIZE,
        weight: 500,
        lines: 1,
        center: false,
        scale,
    }
}

/// Logical width of a label.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "label widths are limited by the layout width"
)]
pub fn measure(text: &mut TextRenderer, label: &str) -> i32 {
    text.layout(label, style(1000.0, 1.0)).width().ceil() as i32
}

fn line(points: &[(f32, f32)], close: bool) -> Option<tiny_skia::Path> {
    let mut path = PathBuilder::new();
    let (first, rest) = points.split_first()?;
    path.move_to(first.0, first.1);
    for point in rest {
        path.line_to(point.0, point.1);
    }
    if close {
        path.close();
    }
    path.finish()
}

/// Rasterise a level at `scale` device pixels per logical pixel.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "menu dimensions are small integers"
)]
pub fn paint(
    text: &mut TextRenderer,
    items: &[MenuItem],
    layout: &Layout,
    hover: Option<usize>,
    scale: f32,
) -> Option<Pixmap> {
    let mut pixmap = render::pixmap(layout.width, layout.height, scale)?;
    let (width, height) = (layout.width as f32, layout.height as f32);
    let accent = render::color([0.49, 0.62, 0.96], 1.0);
    if let Some(path) = render::rounded(0.0, 0.0, width, height, 10.0) {
        render::fill(
            &mut pixmap,
            &path,
            render::color([0.11, 0.125, 0.17], 0.98),
            scale,
        );
    }
    if let Some(path) = render::rounded(0.5, 0.5, width - 1.0, height - 1.0, 10.0) {
        render::stroke(
            &mut pixmap,
            &path,
            render::color([1.0, 1.0, 1.0], 0.14),
            1.0,
            false,
            scale,
        );
    }
    for (index, (item, &(y, h))) in items.iter().zip(&layout.rows).enumerate() {
        let (y, h) = (y as f32, h as f32);
        if item.kind == MenuKind::Separator {
            if let Some(path) = render::rect(10.0, y + h / 2.0, width - 20.0, 1.0) {
                render::fill(
                    &mut pixmap,
                    &path,
                    render::color([1.0, 1.0, 1.0], 0.12),
                    scale,
                );
            }
            continue;
        }
        if hover == Some(index)
            && let Some(path) = render::rounded(4.0, y, width - 8.0, h, 6.0)
        {
            render::fill(
                &mut pixmap,
                &path,
                render::color([0.49, 0.62, 0.96], 0.28),
                scale,
            );
        }
        let (cx, cy) = (PAD as f32 + MARK_W as f32 / 2.0, y + h / 2.0);
        if item.checked && item.kind == MenuKind::Radio {
            if let Some(path) = render::circle(cx, cy, 3.5) {
                render::fill(&mut pixmap, &path, accent, scale);
            }
        } else if item.checked
            && let Some(path) = line(
                &[(cx - 5.0, cy), (cx - 1.5, cy + 3.5), (cx + 5.0, cy - 4.0)],
                false,
            )
        {
            render::stroke(&mut pixmap, &path, accent, 2.0, true, scale);
        }
        let alpha = if enabled(item) { 255 } else { 110 };
        let left = (PAD + MARK_W) as f32;
        render::text(
            text,
            &mut pixmap,
            &item.label,
            (left, y + 4.0),
            style(width - left - ARROW_W as f32, scale),
            [235, 238, 247, alpha],
        );
        if item.kind == MenuKind::Submenu {
            let x = width - ARROW_W as f32 + 4.0;
            if let Some(path) = line(&[(x, cy - 4.0), (x + 5.0, cy), (x, cy + 4.0)], true) {
                render::fill(
                    &mut pixmap,
                    &path,
                    render::color([0.92, 0.93, 0.97], f32::from(alpha) / 255.0),
                    scale,
                );
            }
        }
    }
    Some(pixmap)
}
