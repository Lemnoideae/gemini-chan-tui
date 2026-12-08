import { actionLabel } from './i18n-ko.mjs';
import { displayWidth, padRight, splitGraphemes, truncateDisplay } from './text.mjs';

/**
 * @param {import('./types.d.ts').ActionDef[]} actions
 * @param {string} language
 * @param {(key: string) => string} translate
 * @param {number} [now]
 * @returns {import('./types.d.ts').PosePickerEntry[]}
 */
export function buildPosePickerItems(actions, language, translate, now = Date.now()) {
  return [
    { kind: 'auto', id: 'auto', icon: '↺', label: translate('tui.picker.autoItem'), oneShot: false },
    ...actions.map(action => ({ kind: /** @type {const} */ ('pose'), id: action.id, icon: action.icon || '✦', label: actionLabel(language, action, now), oneShot: action.oneShot === true }))
  ];
}

/**
 * @param {import('./types.d.ts').PosePickerEntry[]} items
 * @param {string} query
 * @returns {import('./types.d.ts').PosePickerEntry[]}
 */
export function filterPosePickerItems(items, query) {
  const q = String(query ?? '').trim().toLowerCase();
  if (!q) return items.slice();
  return items.filter(item => item.label.toLowerCase().includes(q) || item.id.toLowerCase().includes(q) ||
    (item.id === 'sleeping' && ['낮잠', '꾸벅', '꾸벅꾸벅'].some(term => term.includes(q))) ||
    (item.kind === 'auto' && ['auto', '자동', '自動', '自动'].some(term => term.includes(q))));
}

/** @returns {import('./types.d.ts').PosePickerState} */
export function createPosePickerState() {
  return { active: false, mode: 'normal', query: '', cursor: 0, selectedIndex: 0, scrollOffset: 0, oneShotMode: 'once' };
}

/**
 * @param {import('./types.d.ts').PosePickerState} state
 * @param {import('./types.d.ts').PosePickerEntry[]} items
 * @param {{ pinnedId?: string | null, autoMode?: boolean }} [options]
 */
export function openPosePicker(state, items, { pinnedId = null, autoMode = true } = {}) {
  state.active = true;
  state.mode = 'normal';
  state.query = '';
  state.cursor = 0;
  state.scrollOffset = 0;
  const index = !autoMode && pinnedId ? items.findIndex(item => item.kind === 'pose' && item.id === pinnedId) : 0;
  state.selectedIndex = Math.max(0, index);
  state.oneShotMode = !autoMode && index >= 0 && items[index]?.oneShot ? 'loop' : 'once';
}

/** @param {import('./types.d.ts').PosePickerState} state */
export function closePosePicker(state) {
  state.active = false;
  state.mode = 'normal';
}

/** @param {number} rows @returns {number} */
export function getPickerListRows(rows) {
  if (rows >= 8) return Math.max(1, rows - 5);
  if (rows >= 5) return Math.max(1, rows - 3);
  return 1;
}

/** @param {import('./types.d.ts').PosePickerState} state @param {number} count @param {number} visibleRows */
function clampSelectionAndScroll(state, count, visibleRows) {
  const rows = Math.max(1, Math.floor(visibleRows));
  state.selectedIndex = Math.max(0, Math.min(state.selectedIndex, count - 1));
  const maxOffset = Math.max(0, count - rows);
  state.scrollOffset = Math.max(0, Math.min(state.scrollOffset, maxOffset));
  if (state.selectedIndex < state.scrollOffset) state.scrollOffset = state.selectedIndex;
  if (state.selectedIndex >= state.scrollOffset + rows) state.scrollOffset = state.selectedIndex - rows + 1;
}

/**
 * @param {import('./types.d.ts').PosePickerState} state
 * @param {import('./types.d.ts').PosePickerEvent} event
 * @param {import('./types.d.ts').PosePickerEntry[]} allItems
 * @param {number} visibleRows
 * @returns {{ result: 'none' | 'close' | 'confirm'; selection?: { kind: 'auto' | 'pose'; id: string; mode: import('./types.d.ts').OneShotPlayMode } }}
 */
export function applyPosePickerEvent(state, event, allItems, visibleRows) {
  let filtered = filterPosePickerItems(allItems, state.query);
  clampSelectionAndScroll(state, filtered.length, visibleRows);
  const chosen = filtered[state.selectedIndex];
  const pageStep = Math.max(1, Math.floor(visibleRows) - 1);
  /** @type {{ result: 'none' | 'close' | 'confirm'; selection?: { kind: 'auto' | 'pose'; id: string; mode: import('./types.d.ts').OneShotPlayMode } }} */
  let result = { result: 'none' };
  switch (event.type) {
    case 'escape':
      if (state.mode === 'insert') { state.mode = 'normal'; state.cursor = Math.max(0, state.cursor - 1); }
      else result = { result: 'close' };
      break;
    case 'confirm':
      if (chosen) result = { result: 'confirm', selection: { kind: chosen.kind, id: chosen.id, mode: chosen.oneShot ? state.oneShotMode : 'loop' } };
      else result = { result: 'close' };
      break;
    case 'select_index': {
      if (!filtered.length || !Number.isFinite(event.index)) break;
      state.selectedIndex = Math.max(0, Math.min(filtered.length - 1, Math.floor(event.index)));
      const item = filtered[state.selectedIndex];
      if (event.confirm) {
        result = { result: 'confirm', selection: { kind: item.kind, id: item.id, mode: item.oneShot ? state.oneShotMode : 'loop' } };
        closePosePicker(state);
      }
      break;
    }
    case 'move':
      if ((event.dir === 'up' || event.dir === 'down') && filtered.length) {
        state.selectedIndex = (state.selectedIndex + (event.dir === 'up' ? -1 : 1) + filtered.length) % filtered.length;
      } else if (event.dir === 'left' || event.dir === 'right') {
        if (chosen?.oneShot) state.oneShotMode = event.dir === 'left' ? 'once' : 'loop';
        else state.selectedIndex += event.dir === 'left' ? -pageStep : pageStep;
      }
      break;
    case 'page': state.selectedIndex += event.dir === 'up' ? -pageStep : pageStep; break;
    case 'jump': state.selectedIndex = event.target === 'top' ? 0 : filtered.length - 1; break;
    case 'toggle_oneshot_mode':
      if (chosen?.oneShot) state.oneShotMode = state.oneShotMode === 'once' ? 'loop' : 'once';
      break;
    case 'enter_insert': {
      const len = splitGraphemes(state.query).length;
      state.mode = 'insert';
      state.cursor = Math.max(0, Math.min(len, state.cursor));
      if (event.position === 'after') state.cursor = Math.min(len, state.cursor + 1);
      else if (event.position === 'start') state.cursor = 0;
      else if (event.position === 'end') state.cursor = len;
      break;
    }
    case 'cursor':
      state.cursor = Math.max(0, Math.min(splitGraphemes(state.query).length, state.cursor + (event.dir === 'left' ? -1 : 1)));
      break;
    case 'insert':
    case 'backspace':
    case 'delete':
    case 'clear_query': {
      const graphemes = splitGraphemes(state.query);
      state.cursor = Math.max(0, Math.min(graphemes.length, state.cursor));
      if (event.type === 'insert') {
        const inserted = splitGraphemes(event.text);
        graphemes.splice(state.cursor, 0, ...inserted);
        state.cursor += inserted.length;
      } else if (event.type === 'backspace' && state.cursor > 0) {
        graphemes.splice(--state.cursor, 1);
      } else if (event.type === 'delete' && state.cursor < graphemes.length) {
        graphemes.splice(state.cursor, 1);
      } else if (event.type === 'clear_query') {
        graphemes.length = 0;
        state.cursor = 0;
      }
      const query = graphemes.join('');
      if (state.query !== query) {
        state.query = query;
        state.selectedIndex = 0;
        state.scrollOffset = 0;
        filtered = filterPosePickerItems(allItems, query);
      }
      break;
    }
  }
  clampSelectionAndScroll(state, filtered.length, visibleRows);
  return result;
}

/** @param {number} cols @param {number} rows */
function pickerGeometry(cols, rows) {
  const width = Math.max(0, Math.floor(cols));
  const height = Math.max(0, Math.floor(rows));
  const boxW = Math.min(width, 54);
  return { width, height, boxW, leftPad: Math.floor((width - boxW) / 2), listRows: getPickerListRows(height) };
}

/**
 * @param {import('./types.d.ts').PosePickerState} state
 * @param {import('./types.d.ts').PosePickerEntry[]} allItems
 * @param {{ cols: number, rows: number, spriteStartRow: number, col: number, row: number }} options
 * @returns {{ region: 'outside' | 'search' | 'chrome' } | { region: 'item'; index: number; item: import('./types.d.ts').PosePickerEntry }}
 */
export function hitTestPosePicker(state, allItems, { cols, rows, spriteStartRow, col, row }) {
  const { width, height, boxW, leftPad, listRows } = pickerGeometry(cols, rows);
  const relativeRow = row - spriteStartRow;
  if (!Number.isInteger(col) || !Number.isInteger(row) || relativeRow < 0 || relativeRow >= height || col < leftPad + 1 || col > leftPad + boxW) return { region: 'outside' };
  const filtered = filterPosePickerItems(allItems, state.query);
  const view = { ...state };
  clampSelectionAndScroll(view, filtered.length, listRows);
  if (height < 4 || width < 4) {
    if (relativeRow === 0) return { region: 'search' };
    if (relativeRow === 1 && filtered[view.selectedIndex]) return { region: 'item', index: view.selectedIndex, item: filtered[view.selectedIndex] };
    return { region: 'chrome' };
  }
  if (col === leftPad + 1 || col === leftPad + boxW) return { region: 'chrome' };
  if (relativeRow === 1) return { region: 'search' };
  const itemRow = relativeRow - (height >= 8 ? 3 : 2);
  if (itemRow >= 0 && itemRow < listRows) {
    const index = view.scrollOffset + itemRow;
    if (filtered[index]) return { region: 'item', index, item: filtered[index] };
  }
  return { region: 'chrome' };
}

/**
 * @param {import('./types.d.ts').PosePickerState} state
 * @param {import('./types.d.ts').PosePickerEntry[]} allItems
 * @param {{ cols: number, rows: number, activePinnedId?: string | null, autoMode?: boolean, translate: (key: string) => string }} options
 * @returns {string[]}
 */
export function formatPosePickerLines(state, allItems, { cols, rows, activePinnedId = null, autoMode = true, translate }) {
  const { width, height, boxW, leftPad, listRows } = pickerGeometry(cols, rows);
  if (!height) return [];
  if (!width) return Array(height).fill('');
  const filtered = filterPosePickerItems(allItems, state.query);
  const view = { ...state };
  clampSelectionAndScroll(view, filtered.length, listRows);
  const graphemes = splitGraphemes(view.query);
  const cursor = Math.max(0, Math.min(graphemes.length, view.cursor));
  let query = view.query || translate('tui.picker.searchPlaceholder');
  if (view.mode === 'insert') query = `${graphemes.slice(0, cursor).join('')}▏${graphemes.slice(cursor).join('')}`;
  const search = `/ ${query}`;
  const count = `${filtered.length}/${allItems.length}`;
  /** @param {import('./types.d.ts').PosePickerEntry} item @param {number} index @param {number} budget @returns {string} */
  function itemText(item, index, budget) {
    const selected = index === view.selectedIndex;
    const active = item.kind === 'auto' ? autoMode : !autoMode && item.id === activePinnedId;
    const prefix = `${selected ? '▸' : ' '} ${active ? '✓' : ' '} ${item.icon} `;
    let badge = '';
    if (item.oneShot) {
      const once = translate('tui.picker.once');
      const loop = translate('tui.picker.loop');
      const long = `[${view.oneShotMode === 'once' ? '●' : ''}${once}|${view.oneShotMode === 'loop' ? '●' : ''}${loop}]`;
      const short = `[${translate(view.oneShotMode === 'once' ? 'tui.picker.once' : 'tui.picker.loop')}]`;
      badge = displayWidth(prefix) + displayWidth(long) + 4 <= budget ? long : short;
      if (displayWidth(prefix) + displayWidth(badge) + 1 > budget) badge = '';
    }
    const labelWidth = Math.max(0, budget - displayWidth(prefix) - (badge ? displayWidth(badge) + 1 : 0));
    const idSuffix = item.kind === 'pose' && item.label.toLowerCase() !== item.id.toLowerCase() ? ` (${item.id})` : '';
    const rawLabel = idSuffix && displayWidth(item.label) + displayWidth(idSuffix) <= labelWidth
      ? `${item.label}${idSuffix}`
      : truncateDisplay(item.label, labelWidth);
    return `${prefix}${rawLabel}${badge ? ` ${badge}` : ''}`;
  }
  if (height < 4 || width < 4) {
    const lines = [truncateDisplay(search, width)];
    const chosen = filtered[view.selectedIndex];
    if (height > 1) lines.push(truncateDisplay(chosen ? itemText(chosen, view.selectedIndex, width) : translate('tui.picker.empty'), width));
    while (lines.length < height) lines.push('');
    return lines;
  }
  const innerW = boxW - 4;
  const left = ' '.repeat(leftPad);
  const color = view.mode === 'insert' ? '\x1b[38;5;84m' : '\x1b[38;5;141m';
  const reset = '\x1b[0m';
  /** @param {string} content @param {boolean} [selected] @returns {string} */
  const row = (content, selected = false) => `${left}${color}│${reset} ${selected ? '\x1b[1m' : ''}${padRight(truncateDisplay(content, innerW), innerW)}${selected ? reset : ''} ${color}│${reset}`;
  const title = `─ ${translate('tui.picker.title')} [${view.mode.toUpperCase()}] `;
  const top = truncateDisplay(title, boxW - 2);
  const lines = [`${left}${color}╭${top}${'─'.repeat(Math.max(0, boxW - 2 - displayWidth(top)))}╮${reset}`];
  const searchBudget = innerW - displayWidth(count) - 1;
  lines.push(row(searchBudget >= 2 ? `${padRight(truncateDisplay(search, searchBudget), searchBudget)} ${count}` : search));
  if (height >= 8) lines.push(`${left}${color}├${'─'.repeat(boxW - 2)}┤${reset}`);
  for (let i = 0; i < listRows; i++) {
    const index = view.scrollOffset + i;
    const item = filtered[index];
    let content = '';
    if (item) content = itemText(item, index, innerW);
    else if (!filtered.length && i === 0) content = translate('tui.picker.empty');
    lines.push(row(content, Boolean(item) && index === view.selectedIndex));
  }
  if (height >= 8) {
    const variant = width >= 54 ? 'wide' : 'narrow';
    const mode = view.mode === 'insert' ? 'hintInsert' : 'hintNormal';
    lines.push(row(translate(`tui.picker.${mode}.${variant}`)));
  }
  lines.push(`${left}${color}╰${'─'.repeat(boxW - 2)}╯${reset}`);
  return lines.slice(0, height);
}
