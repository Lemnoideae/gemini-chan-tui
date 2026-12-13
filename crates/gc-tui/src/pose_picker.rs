//! The pose picker overlay (`src/pose-picker.mjs`).

use gc_engine::{clock::LocalClock, l10n::action_label};

use crate::text::{display_width, pad_right, split_graphemes, truncate_display};

/// What an entry selects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PosePickerKind {
    /// Return to automatic poses.
    Auto,
    /// Pin or play one pose.
    Pose,
}

/// How a one-shot pose is played.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OneShotPlayMode {
    /// Play once.
    #[default]
    Once,
    /// Pin and repeat.
    Loop,
}

/// Modal editing state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PosePickerMode {
    /// Keys navigate.
    #[default]
    Normal,
    /// Keys edit the search query.
    Insert,
}

/// An action offered by the engine.
#[derive(Clone, Copy, Debug)]
pub struct PosePickerActionRef<'a> {
    /// Action id.
    pub id: &'a str,
    /// Icon; `✦` when absent or empty.
    pub icon: Option<&'a str>,
    /// Untranslated label.
    pub label: Option<&'a str>,
    /// Whether the pose can play once.
    pub one_shot: bool,
}

/// One row of the picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PosePickerEntry {
    /// Kind.
    pub kind: PosePickerKind,
    /// Action id, or `auto`.
    pub id: String,
    /// Icon.
    pub icon: String,
    /// Localized label.
    pub label: String,
    /// Whether the pose can play once.
    pub one_shot: bool,
}

/// Picker state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PosePickerState {
    /// Whether the picker is shown.
    pub active: bool,
    /// Editing mode.
    pub mode: PosePickerMode,
    /// Search query.
    pub query: String,
    /// Cursor in the query, in graphemes.
    pub cursor: usize,
    /// Selected index in the filtered list.
    pub selected_index: usize,
    /// First visible index.
    pub scroll_offset: usize,
    /// Play mode applied to one-shot poses.
    pub one_shot_mode: OneShotPlayMode,
}

/// Arrow direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// Up.
    Up,
    /// Down.
    Down,
    /// Left.
    Left,
    /// Right.
    Right,
}

/// Where the query cursor goes on entering insert mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsertPosition {
    /// `i`.
    Before,
    /// `a`.
    After,
    /// `I`.
    Start,
    /// `A` or `/`.
    End,
}

/// An input to [`apply_pose_picker_event`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PosePickerEvent {
    /// Ctrl-C; handled by the caller.
    Quit,
    /// Leave insert mode or close.
    Escape,
    /// Choose the selected entry.
    Confirm,
    /// Select a filtered index, optionally choosing it.
    SelectIndex {
        /// Target index.
        index: i64,
        /// Also choose and close.
        confirm: bool,
    },
    /// Arrow movement.
    Move(Direction),
    /// Move the query cursor left or right.
    Cursor(Direction),
    /// Page up or down.
    Page(Direction),
    /// Jump to the top (`Up`) or bottom (`Down`).
    Jump(Direction),
    /// Start editing the query.
    EnterInsert(InsertPosition),
    /// Switch once and loop.
    ToggleOneShotMode,
    /// Empty the query.
    ClearQuery,
    /// Delete before the cursor.
    Backspace,
    /// Delete at the cursor.
    Delete,
    /// Type text.
    Insert(String),
}

/// A chosen entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PosePickerSelection {
    /// Kind.
    pub kind: PosePickerKind,
    /// Action id, or `auto`.
    pub id: String,
    /// Play mode.
    pub mode: OneShotPlayMode,
}

/// What the caller has to do after an event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PosePickerEventOutcome {
    /// Nothing.
    None,
    /// Close the picker.
    Close,
    /// Apply the selection.
    Confirm(PosePickerSelection),
}

/// The part of the picker under a pointer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PosePickerHitTest {
    /// Not on the picker.
    Outside,
    /// The search line.
    Search,
    /// Border, hint or blank row.
    Chrome,
    /// An entry.
    Item {
        /// Filtered index.
        index: usize,
        /// The entry.
        item: PosePickerEntry,
    },
}

/// Terminal position of a pointer over the picker.
#[derive(Clone, Copy, Debug)]
pub struct PosePickerPointer {
    /// Terminal columns.
    pub cols: usize,
    /// Rows available to the picker.
    pub rows: usize,
    /// First terminal row of the picker.
    pub sprite_start_row: i64,
    /// Pointer column.
    pub col: i64,
    /// Pointer row.
    pub row: i64,
}

/// Inputs of [`format_pose_picker_lines`].
#[derive(Clone, Copy)]
pub struct PosePickerFormatOptions<'a> {
    /// Terminal columns.
    pub cols: usize,
    /// Rows available to the picker.
    pub rows: usize,
    /// Currently pinned pose.
    pub active_pinned_id: Option<&'a str>,
    /// Whether automatic poses are active.
    pub auto_mode: bool,
    /// Looks up a `tui.picker.*` string.
    pub translate: &'a dyn Fn(&str) -> String,
}

/// The entries: automatic mode followed by every action.
#[must_use]
pub fn build_pose_picker_items(
    actions: &[PosePickerActionRef<'_>],
    language: &str,
    translate: &dyn Fn(&str) -> String,
    now: f64,
    clock: &LocalClock,
) -> Vec<PosePickerEntry> {
    let auto = PosePickerEntry {
        kind: PosePickerKind::Auto,
        id: "auto".to_owned(),
        icon: "↺".to_owned(),
        label: translate("tui.picker.autoItem"),
        one_shot: false,
    };
    std::iter::once(auto)
        .chain(actions.iter().map(|action| {
            PosePickerEntry {
                kind: PosePickerKind::Pose,
                id: action.id.to_owned(),
                icon: action
                    .icon
                    .filter(|icon| !icon.is_empty())
                    .unwrap_or("✦")
                    .to_owned(),
                label: action_label(language, action.id, action.label, now, clock).to_owned(),
                one_shot: action.one_shot,
            }
        }))
        .collect()
}

/// Entries whose label, id or alias contains the query.
#[must_use]
pub fn filter_pose_picker_items<'a>(
    items: &'a [PosePickerEntry],
    query: &str,
) -> Vec<&'a PosePickerEntry> {
    let query = gc_core::js::trim(query).to_lowercase();
    let aliased = |terms: &[&str]| terms.iter().any(|term| term.contains(&query));
    items
        .iter()
        .filter(|item| {
            query.is_empty()
                || item.label.to_lowercase().contains(&query)
                || item.id.to_lowercase().contains(&query)
                || (item.id == "sleeping" && aliased(&["낮잠", "꾸벅", "꾸벅꾸벅"]))
                || (item.kind == PosePickerKind::Auto && aliased(&["auto", "자동", "自動", "自动"]))
        })
        .collect()
}

/// A closed picker.
#[must_use]
pub fn create_pose_picker_state() -> PosePickerState {
    PosePickerState::default()
}

/// Open with the pinned pose, or automatic mode, selected.
pub fn open_pose_picker(
    state: &mut PosePickerState,
    items: &[PosePickerEntry],
    pinned_id: Option<&str>,
    auto_mode: bool,
) {
    state.active = true;
    state.mode = PosePickerMode::Normal;
    state.query.clear();
    state.cursor = 0;
    state.scroll_offset = 0;
    let index = match pinned_id.filter(|id| !auto_mode && !id.is_empty()) {
        Some(id) => items
            .iter()
            .position(|item| item.kind == PosePickerKind::Pose && item.id == id),
        None => Some(0),
    };
    state.selected_index = index.unwrap_or(0);
    let looping = !auto_mode
        && index
            .and_then(|at| items.get(at))
            .is_some_and(|item| item.one_shot);
    state.one_shot_mode = if looping {
        OneShotPlayMode::Loop
    } else {
        OneShotPlayMode::Once
    };
}

/// Hide the picker.
pub fn close_pose_picker(state: &mut PosePickerState) {
    state.active = false;
    state.mode = PosePickerMode::Normal;
}

/// Number of list rows for a picker `rows` high.
#[must_use]
pub fn get_picker_list_rows(rows: usize) -> usize {
    if rows >= 8 {
        rows - 5
    } else if rows >= 5 {
        rows - 3
    } else {
        1
    }
}

/// The selection and scroll offset that fit `count` entries and `visible_rows` rows.
fn clamped(selected: usize, offset: usize, count: usize, visible_rows: usize) -> (usize, usize) {
    let rows = visible_rows.max(1);
    let selected = selected.min(count.saturating_sub(1));
    let mut offset = offset.min(count.saturating_sub(rows));
    if selected < offset {
        offset = selected;
    }
    if selected >= offset + rows {
        offset = selected + 1 - rows;
    }
    (selected, offset)
}

fn clamp_state(state: &mut PosePickerState, count: usize, visible_rows: usize) {
    (state.selected_index, state.scroll_offset) = clamped(
        state.selected_index,
        state.scroll_offset,
        count,
        visible_rows,
    );
}

fn selection_of(item: &PosePickerEntry, one_shot_mode: OneShotPlayMode) -> PosePickerEventOutcome {
    PosePickerEventOutcome::Confirm(PosePickerSelection {
        kind: item.kind,
        id: item.id.clone(),
        mode: if item.one_shot {
            one_shot_mode
        } else {
            OneShotPlayMode::Loop
        },
    })
}

fn edit_query(state: &mut PosePickerState, event: &PosePickerEvent) -> bool {
    let mut graphemes = split_graphemes(&state.query);
    state.cursor = state.cursor.min(graphemes.len());
    match event {
        PosePickerEvent::Insert(text) => {
            let inserted = split_graphemes(text);
            let count = inserted.len();
            graphemes.splice(state.cursor..state.cursor, inserted);
            state.cursor += count;
        }
        PosePickerEvent::Backspace if state.cursor > 0 => {
            state.cursor -= 1;
            graphemes.remove(state.cursor);
        }
        PosePickerEvent::Delete if state.cursor < graphemes.len() => {
            graphemes.remove(state.cursor);
        }
        PosePickerEvent::ClearQuery => {
            graphemes.clear();
            state.cursor = 0;
        }
        _ => {}
    }
    let query = graphemes.concat();
    let changed = state.query != query;
    if changed {
        state.query = query;
        state.selected_index = 0;
        state.scroll_offset = 0;
    }
    changed
}

fn move_selection(
    state: &mut PosePickerState,
    direction: Direction,
    one_shot: bool,
    count: usize,
    page_step: usize,
) {
    match direction {
        Direction::Up | Direction::Down => {
            if count > 0 {
                let step = if direction == Direction::Up {
                    count - 1
                } else {
                    1
                };
                state.selected_index = (state.selected_index + step) % count;
            }
        }
        Direction::Left if one_shot => state.one_shot_mode = OneShotPlayMode::Once,
        Direction::Right if one_shot => state.one_shot_mode = OneShotPlayMode::Loop,
        Direction::Left => {
            state.selected_index = state.selected_index.saturating_sub(page_step);
        }
        Direction::Right => {
            state.selected_index = state.selected_index.saturating_add(page_step);
        }
    }
}

/// Update the state for one event.
pub fn apply_pose_picker_event(
    state: &mut PosePickerState,
    event: &PosePickerEvent,
    all_items: &[PosePickerEntry],
    visible_rows: usize,
) -> PosePickerEventOutcome {
    let mut filtered = filter_pose_picker_items(all_items, &state.query);
    clamp_state(state, filtered.len(), visible_rows);
    let chosen = filtered.get(state.selected_index).copied();
    let page_step = visible_rows.saturating_sub(1).max(1);
    let mut outcome = PosePickerEventOutcome::None;
    match event {
        PosePickerEvent::Quit => {}
        PosePickerEvent::Escape => {
            if state.mode == PosePickerMode::Insert {
                state.mode = PosePickerMode::Normal;
                state.cursor = state.cursor.saturating_sub(1);
            } else {
                outcome = PosePickerEventOutcome::Close;
            }
        }
        PosePickerEvent::Confirm => {
            outcome = chosen.map_or(PosePickerEventOutcome::Close, |item| {
                selection_of(item, state.one_shot_mode)
            });
        }
        PosePickerEvent::SelectIndex { index, confirm } => {
            let target = usize::try_from((*index).max(0)).unwrap_or(usize::MAX);
            let target = target.min(filtered.len().saturating_sub(1));
            if let Some(item) = filtered.get(target) {
                state.selected_index = target;
                if *confirm {
                    outcome = selection_of(item, state.one_shot_mode);
                    close_pose_picker(state);
                }
            }
        }
        PosePickerEvent::Move(direction) => {
            let one_shot = chosen.is_some_and(|item| item.one_shot);
            move_selection(state, *direction, one_shot, filtered.len(), page_step);
        }
        PosePickerEvent::Page(direction) => {
            state.selected_index = if *direction == Direction::Up {
                state.selected_index.saturating_sub(page_step)
            } else {
                state.selected_index.saturating_add(page_step)
            };
        }
        PosePickerEvent::Jump(target) => {
            state.selected_index = if *target == Direction::Up {
                0
            } else {
                filtered.len().saturating_sub(1)
            };
        }
        PosePickerEvent::ToggleOneShotMode => {
            if chosen.is_some_and(|item| item.one_shot) {
                state.one_shot_mode = match state.one_shot_mode {
                    OneShotPlayMode::Once => OneShotPlayMode::Loop,
                    OneShotPlayMode::Loop => OneShotPlayMode::Once,
                };
            }
        }
        PosePickerEvent::EnterInsert(position) => {
            let len = split_graphemes(&state.query).len();
            state.mode = PosePickerMode::Insert;
            state.cursor = state.cursor.min(len);
            match position {
                InsertPosition::Before => {}
                InsertPosition::After => state.cursor = len.min(state.cursor + 1),
                InsertPosition::Start => state.cursor = 0,
                InsertPosition::End => state.cursor = len,
            }
        }
        PosePickerEvent::Cursor(direction) => {
            let len = split_graphemes(&state.query).len();
            state.cursor = if *direction == Direction::Left {
                state.cursor.saturating_sub(1).min(len)
            } else {
                len.min(state.cursor + 1)
            };
        }
        PosePickerEvent::Insert(_)
        | PosePickerEvent::Backspace
        | PosePickerEvent::Delete
        | PosePickerEvent::ClearQuery => {
            if edit_query(state, event) {
                filtered = filter_pose_picker_items(all_items, &state.query);
            }
        }
    }
    clamp_state(state, filtered.len(), visible_rows);
    outcome
}

struct Geometry {
    box_width: usize,
    left_pad: usize,
    list_rows: usize,
}

fn geometry(cols: usize, rows: usize) -> Geometry {
    let box_width = cols.min(54);
    Geometry {
        box_width,
        left_pad: (cols - box_width) / 2,
        list_rows: get_picker_list_rows(rows),
    }
}

/// Find what is under the pointer.
#[must_use]
pub fn hit_test_pose_picker(
    state: &PosePickerState,
    all_items: &[PosePickerEntry],
    pointer: PosePickerPointer,
) -> PosePickerHitTest {
    let PosePickerPointer {
        cols,
        rows,
        sprite_start_row,
        col,
        row,
    } = pointer;
    let Geometry {
        box_width,
        left_pad,
        list_rows,
    } = geometry(cols, rows);
    let (Ok(relative), Ok(col)) = (
        usize::try_from(row.saturating_sub(sprite_start_row)),
        usize::try_from(col),
    ) else {
        return PosePickerHitTest::Outside;
    };
    if relative >= rows || col < left_pad + 1 || col > left_pad + box_width {
        return PosePickerHitTest::Outside;
    }
    let filtered = filter_pose_picker_items(all_items, &state.query);
    let (selected, offset) = clamped(
        state.selected_index,
        state.scroll_offset,
        filtered.len(),
        list_rows,
    );
    let entry = |index: usize| {
        filtered
            .get(index)
            .map_or(PosePickerHitTest::Chrome, |&item| PosePickerHitTest::Item {
                index,
                item: item.clone(),
            })
    };
    if rows < 4 || cols < 4 {
        return match relative {
            0 => PosePickerHitTest::Search,
            1 => entry(selected),
            _ => PosePickerHitTest::Chrome,
        };
    }
    if col == left_pad + 1 || col == left_pad + box_width {
        return PosePickerHitTest::Chrome;
    }
    if relative == 1 {
        return PosePickerHitTest::Search;
    }
    match relative.checked_sub(if rows >= 8 { 3 } else { 2 }) {
        Some(item_row) if item_row < list_rows => entry(offset + item_row),
        _ => PosePickerHitTest::Chrome,
    }
}

struct View<'a> {
    state: &'a PosePickerState,
    selected: usize,
    options: PosePickerFormatOptions<'a>,
}

impl View<'_> {
    fn item_text(&self, item: &PosePickerEntry, index: usize, budget: usize) -> String {
        let translate = self.options.translate;
        let active = match item.kind {
            PosePickerKind::Auto => self.options.auto_mode,
            PosePickerKind::Pose => {
                !self.options.auto_mode && self.options.active_pinned_id == Some(item.id.as_str())
            }
        };
        let prefix = format!(
            "{} {} {} ",
            if index == self.selected { '▸' } else { ' ' },
            if active { '✓' } else { ' ' },
            item.icon
        );
        let prefix_width = display_width(&prefix);
        let mut badge = String::new();
        if item.one_shot {
            let once = translate("tui.picker.once");
            let repeat = translate("tui.picker.loop");
            let looping = self.state.one_shot_mode == OneShotPlayMode::Loop;
            let long = format!(
                "[{}{once}|{}{repeat}]",
                if looping { "" } else { "●" },
                if looping { "●" } else { "" }
            );
            badge = if prefix_width + display_width(&long) + 4 <= budget {
                long
            } else {
                format!("[{}]", if looping { repeat } else { once })
            };
            if prefix_width + display_width(&badge) + 1 > budget {
                badge.clear();
            }
        }
        let badge_width = if badge.is_empty() {
            0
        } else {
            display_width(&badge) + 1
        };
        let label_width = budget.saturating_sub(prefix_width + badge_width);
        let suffix = (item.kind == PosePickerKind::Pose
            && item.label.to_lowercase() != item.id.to_lowercase())
        .then(|| format!(" ({})", item.id));
        let label = match suffix {
            Some(suffix) if display_width(&item.label) + display_width(&suffix) <= label_width => {
                format!("{}{suffix}", item.label)
            }
            _ => truncate_display(&item.label, label_width),
        };
        if badge.is_empty() {
            format!("{prefix}{label}")
        } else {
            format!("{prefix}{label} {badge}")
        }
    }

    fn search(&self) -> String {
        let graphemes = split_graphemes(&self.state.query);
        let cursor = self.state.cursor.min(graphemes.len());
        let query = if self.state.mode == PosePickerMode::Insert {
            format!(
                "{}▏{}",
                graphemes[..cursor].concat(),
                graphemes[cursor..].concat()
            )
        } else if self.state.query.is_empty() {
            (self.options.translate)("tui.picker.searchPlaceholder")
        } else {
            self.state.query.clone()
        };
        format!("/ {query}")
    }
}

/// Render the picker as `rows` terminal lines.
#[must_use]
pub fn format_pose_picker_lines(
    state: &PosePickerState,
    all_items: &[PosePickerEntry],
    options: PosePickerFormatOptions<'_>,
) -> Vec<String> {
    let PosePickerFormatOptions {
        cols,
        rows,
        translate,
        ..
    } = options;
    if rows == 0 {
        return Vec::new();
    }
    if cols == 0 {
        return vec![String::new(); rows];
    }
    let filtered = filter_pose_picker_items(all_items, &state.query);
    let (selected, offset) = clamped(
        state.selected_index,
        state.scroll_offset,
        filtered.len(),
        get_picker_list_rows(rows),
    );
    let view = View {
        state,
        selected,
        options,
    };
    if rows < 4 || cols < 4 {
        let mut lines = vec![truncate_display(&view.search(), cols)];
        if rows > 1 {
            let line = filtered.get(selected).map_or_else(
                || translate("tui.picker.empty"),
                |item| view.item_text(item, selected, cols),
            );
            lines.push(truncate_display(&line, cols));
        }
        lines.resize(rows, String::new());
        return lines;
    }
    Frame {
        view: &view,
        geometry: geometry(cols, rows),
    }
    .lines(&filtered, offset, all_items.len())
}

/// The boxed layout used when there is room for a border.
struct Frame<'a, 'b> {
    view: &'a View<'b>,
    geometry: Geometry,
}

impl Frame<'_, '_> {
    fn color(&self) -> &'static str {
        if self.view.state.mode == PosePickerMode::Insert {
            "\x1b[38;5;84m"
        } else {
            "\x1b[38;5;141m"
        }
    }

    fn boxed(&self, content: &str, highlighted: bool) -> String {
        let left = " ".repeat(self.geometry.left_pad);
        let color = self.color();
        let reset = "\x1b[0m";
        let (bold, unbold) = if highlighted {
            ("\x1b[1m", reset)
        } else {
            ("", "")
        };
        let inner = self.geometry.box_width - 4;
        let body = pad_right(&truncate_display(content, inner), inner);
        format!("{left}{color}│{reset} {bold}{body}{unbold} {color}│{reset}")
    }

    fn edge(&self, start: char, label: &str, end: char) -> String {
        let left = " ".repeat(self.geometry.left_pad);
        let color = self.color();
        let width = self.geometry.box_width - 2;
        let fill = "─".repeat(width.saturating_sub(display_width(label)));
        format!("{left}{color}{start}{label}{fill}{end}\x1b[0m")
    }

    fn lines(&self, filtered: &[&PosePickerEntry], offset: usize, total: usize) -> Vec<String> {
        let PosePickerFormatOptions {
            cols,
            rows,
            translate,
            ..
        } = self.view.options;
        let inner = self.geometry.box_width - 4;
        let normal = self.view.state.mode == PosePickerMode::Normal;
        let mode_name = if normal { "NORMAL" } else { "INSERT" };
        let title = format!("─ {} [{mode_name}] ", translate("tui.picker.title"));
        let top = truncate_display(&title, self.geometry.box_width - 2);
        let mut lines = vec![self.edge('╭', &top, '╮')];
        let search = self.view.search();
        let count = format!("{}/{total}", filtered.len());
        let search_line = match inner.checked_sub(display_width(&count) + 1) {
            Some(budget) if budget >= 2 => format!(
                "{} {count}",
                pad_right(&truncate_display(&search, budget), budget)
            ),
            _ => search,
        };
        lines.push(self.boxed(&search_line, false));
        if rows >= 8 {
            lines.push(self.edge('├', "", '┤'));
        }
        for row in 0..self.geometry.list_rows {
            let index = offset + row;
            let item = filtered.get(index);
            let content = match item {
                Some(item) => self.view.item_text(item, index, inner),
                None if filtered.is_empty() && row == 0 => translate("tui.picker.empty"),
                None => String::new(),
            };
            lines.push(self.boxed(&content, item.is_some() && index == self.view.selected));
        }
        if rows >= 8 {
            let variant = if cols >= 54 { "wide" } else { "narrow" };
            let hint = if normal { "hintNormal" } else { "hintInsert" };
            let key = format!("tui.picker.{hint}.{variant}");
            lines.push(self.boxed(&translate(&key), false));
        }
        lines.push(self.edge('╰', "", '╯'));
        lines.truncate(rows);
        lines
    }
}
