import { appendFileSync, mkdirSync, statSync, watch, writeSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { createTerminalInputParser } from './input.mjs';
import { applyPosePickerEvent, buildPosePickerItems, closePosePicker, createPosePickerState, formatPosePickerLines, getPickerListRows, hitTestPosePicker, openPosePicker } from './pose-picker.mjs';
import { quotaPoolLabel, t } from './i18n-ko.mjs';
import { createHalfblockRenderer } from './render-halfblock.mjs';
import { createKittyRenderer } from './render-kitty.mjs';
import { createCompanionEngine } from './state.mjs';
import { sanitizePlayerName } from './player-name.mjs';
import { computeSpritePlacement, normalizeScale } from './sprite-geometry.mjs';
import { normalizeSelection, extractSelectedText, highlightRowLine, copyToClipboard } from './selection.mjs';
import { displayWidth, padRight, splitGraphemes, stripAnsi, truncateDisplay, wrapText } from './text.mjs';

export const MOUSE_ENABLE_SEQ = '\x1b[?1000h\x1b[?1002h\x1b[?1006h';
export const MOUSE_DISABLE_SEQ = '\x1b[?1006l\x1b[?1002l\x1b[?1000l';
export const TERMINAL_RESTORE_SEQ = `${MOUSE_DISABLE_SEQ}\x1b[?25h\x1b[?1049l\x1b[0m`;

/** @param {NodeJS.WriteStream & { fd?: number }} stream @param {string} data */
function writeSyncBestEffort(stream, data) {
  if (typeof stream.fd === 'number') {
    try { writeSync(stream.fd, data); return; } catch {}
  }
  try { stream.write(data); } catch {}
}

/** @param {number} row @param {import('./types.d.ts').TuiLayout} layout @returns {import('./types.d.ts').MouseZone} */
export function resolveMouseZone(row, layout) {
  if (row === 1) return 'header';
  if (layout.showBubble && row >= 2 && row <= 5) return 'bubble';
  const bottom = layout.spriteStartRow + layout.spriteRows;
  if (row >= layout.spriteStartRow && row < bottom) return 'sprite';
  if (layout.metricsCount >= 1 && row >= bottom && row < bottom + layout.metricsCount) return 'metrics';
  if (layout.showFooter && row === bottom + layout.metricsCount) return 'footer';
  return 'none';
}

/** @returns {{ handleEvent: (ev: import('./types.d.ts').MouseInputEvent, layout: import('./types.d.ts').TuiLayout) => import('./types.d.ts').MouseGestureOutput[], reset: () => import('./types.d.ts').MouseGestureOutput[], getState: () => import('./types.d.ts').MouseGestureState }} */
export function createMouseGestureController() {
  /** @type {import('./types.d.ts').MouseGestureState} */
  let state = { phase: 'idle' };
  /** @returns {import('./types.d.ts').MouseGestureOutput[]} */
  function reset() {
    /** @type {import('./types.d.ts').MouseGestureOutput[]} */
    const outputs = [];
    if (state.phase === 'grabbing') outputs.push({ type: 'grab_end' });
    else if (state.phase === 'selecting') outputs.push({ type: 'select_cancel' });
    state = { phase: 'idle' };
    return outputs;
  }
  return {
    reset,
    getState() { return state.phase === 'grabbing' ? { ...state, anchor: { ...state.anchor } } : { ...state }; },
    handleEvent(ev, layout) {
      if (ev.kind === 'press' && ev.button === 'left') {
        const outputs = reset();
        state = { phase: 'pending', zone: resolveMouseZone(ev.row, layout), startCol: ev.col, startRow: ev.row };
        return outputs;
      }
      if (ev.kind === 'drag' && ev.button === 'left') {
        if (state.phase === 'pending') {
          if (state.startCol === ev.col && state.startRow === ev.row) return [];
          if (state.zone === 'sprite') {
            state = { phase: 'grabbing', anchor: { col: ev.col, row: ev.row } };
            return [{ type: 'grab_start', col: ev.col, row: ev.row }];
          }
          if (state.zone !== 'none') {
            state = { phase: 'selecting', startCol: state.startCol, startRow: state.startRow, endCol: ev.col, endRow: ev.row };
            return [{ type: 'select_start', startCol: state.startCol, startRow: state.startRow, endCol: ev.col, endRow: ev.row }];
          }
          state = { phase: 'idle' };
        } else if (state.phase === 'grabbing') {
          state = { phase: 'grabbing', anchor: { col: ev.col, row: ev.row } };
          return [{ type: 'grab_move', col: ev.col, row: ev.row }];
        } else if (state.phase === 'selecting') {
          state = { ...state, endCol: ev.col, endRow: ev.row };
          return [{ type: 'select_move', startCol: state.startCol, startRow: state.startRow, endCol: ev.col, endRow: ev.row }];
        }
        return [];
      }
      if (ev.kind === 'release' && ev.button === 'left') {
        const previous = state;
        state = { phase: 'idle' };
        if (previous.phase === 'pending') return [{ type: 'click', event: { ...ev, kind: 'press' } }];
        if (previous.phase === 'grabbing') return [{ type: 'grab_end', col: ev.col, row: ev.row }];
        if (previous.phase === 'selecting') return [{ type: 'select_end', startCol: previous.startCol, startRow: previous.startRow, endCol: previous.endCol, endRow: previous.endRow }];
        return [];
      }
      if (ev.kind === 'wheel' || (ev.kind === 'press' && (ev.button === 'right' || ev.button === 'middle'))) return [{ type: 'passthrough', event: ev }];
      return [];
    }
  };
}

/** @param {{ quietMs?: number }} [options] */
export function createWheelGate({ quietMs = 150 } = {}) {
  /** @type {string | null} */
  let lastTarget = null;
  /** @type {string | null} */
  let lastButton = null;
  let lastAt = -Infinity;
  return {
    /** @param {string} targetKey @param {string} button @param {number} [now] */
    accept(targetKey, button, now = Date.now()) {
      const suppressed = targetKey === lastTarget && button === lastButton && now - lastAt < quietMs;
      lastTarget = targetKey;
      lastButton = button;
      lastAt = now;
      return !suppressed;
    }
  };
}

/** @param {{ filePath: string; enabled?: boolean; maxBytes?: number }} options */
function createCappedJsonlWriter({ filePath, enabled = false, maxBytes = 1024 * 1024 }) {
  let initialized = false;
  let bytesWritten = 0;
  /** @param {object} entry */
  return entry => {
    if (!enabled || bytesWritten >= maxBytes) return;
    try {
      if (!initialized) {
        mkdirSync(dirname(filePath), { recursive: true });
        try { bytesWritten = statSync(filePath).size; } catch {}
        initialized = true;
      }
      if (bytesWritten >= maxBytes) return;
      const line = JSON.stringify(entry) + '\n';
      appendFileSync(filePath, line);
      bytesWritten += Buffer.byteLength(line);
    } catch {
      // Logging is best effort and must not interrupt terminal UI or input.
    }
  };
}

/** @param {{ filePath: string; enabled?: boolean; maxBytes?: number }} options */
export function createInputDebugLogger({ filePath, enabled = false, maxBytes = 1024 * 1024 }) {
  const write = createCappedJsonlWriter({ filePath, enabled, maxBytes });
  return {
    /** @param {string} raw @param {object} events */
    log(raw, events) {
      if (!enabled) return;
      const escapedRaw = raw.replace(/[\x00-\x1f\x7f]/g, ch => `\\x${ch.charCodeAt(0).toString(16).padStart(2, '0')}`);
      write({ t: Date.now(), raw: escapedRaw, events });
    }
  };
}

/** @param {{ filePath: string; enabled?: boolean; maxBytes?: number }} options */
export function createBubbleDebugLogger({ filePath, enabled = false, maxBytes = 1024 * 1024 }) {
  const write = createCappedJsonlWriter({ filePath, enabled, maxBytes });
  let lastSig = '';
  return {
    /** @param {import('./types.d.ts').CompanionSnapshot} snap */
    log(snap) {
      if (!enabled) return;
      const bubbleExpiresAt = snap.bubble && 'expiresAt' in snap.bubble ? snap.bubble.expiresAt : null;
      const bubbleNextRefreshAt = snap.bubble && 'nextRefreshAt' in snap.bubble ? snap.bubble.nextRefreshAt : null;
      const sig = JSON.stringify([
        snap.pose,
        snap.bubble?.id ?? null,
        snap.bubble?.text ?? null,
        bubbleExpiresAt,
        bubbleNextRefreshAt,
        snap.quota?.selected?.id ?? null,
        snap.quota?.selected?.percent ?? null,
        Boolean(snap.quota?.lowQuota),
        Boolean(snap.quota?.resetTriggered),
        Boolean(snap.isAgentWorking),
        Boolean(snap.config?.autoMode)
      ]);
      if (sig === lastSig) return;
      lastSig = sig;
      write({
        t: Date.now(),
        pose: snap.pose,
        bubbleId: snap.bubble?.id ?? null,
        bubbleText: snap.bubble?.text ?? null,
        bubbleStyle: snap.bubble?.style ?? null,
        bubbleExpiresAt,
        bubbleNextRefreshAt,
        quotaSelected: snap.quota?.selected?.id ?? null,
        quotaPercent: snap.quota?.selected?.percent ?? null,
        lowQuota: Boolean(snap.quota?.lowQuota),
        resetTriggered: Boolean(snap.quota?.resetTriggered),
        isAgentWorking: Boolean(snap.isAgentWorking),
        autoMode: Boolean(snap.config?.autoMode)
      });
    }
  };
}

const RESET = '\x1b[0m';
const BOLD = '\x1b[1m';
const DIM = '\x1b[2m';
const BORDER_SWEEP_PERIOD_MS = 2800;
const BORDER_SWEEP_STEP_MS = 33;
const BORDER_SWEEP_HEAD_MIX = 0.88;
const BORDER_SWEEP_CURVE = 1.6;

/**
 * @param {number} cols
 * @param {number} rows
 * @returns {import('./types.d.ts').TuiLayout}
 */
export function computeLayout(cols, rows) {
  const safeCols = Math.max(1, Math.floor(cols || 40));
  const safeRows = Math.max(1, Math.floor(rows || 24));
  let showBubble = false;
  let metricsCount = 0;
  let showFooter = false;

  if (safeRows >= 18) {
    showBubble = true;
    metricsCount = 3;
    showFooter = true;
  } else if (safeRows >= 12) {
    metricsCount = 3;
    showFooter = true;
  } else if (safeRows >= 8) {
    metricsCount = 2;
  }

  const topUsed = 1 + (showBubble ? 4 : 0);
  const bottomUsed = metricsCount + (showFooter ? 1 : 0);
  const spriteRows = Math.max(0, safeRows - topUsed - bottomUsed);

  return {
    cols: safeCols,
    rows: safeRows,
    showHeader: true,
    showBubble,
    metricsCount,
    showFooter,
    topUsed,
    bottomUsed,
    spriteRows,
    spriteStartRow: topUsed + 1
  };
}

const POSE_BORDER_COLORS = new Map([
  ['low_quota', 214], ['quota_half', 221],
  ['done', 114], ['proud', 114], ['spin', 114], ['reset_hype', 114],
  ['magic', 177], ['sweat', 221], ['dangling', 215], ['pout_turn', 216],
  ['coding', 81], ['holo_desk', 81], ['wrench', 81],
  ['thinking', 141], ['brainstorm', 141]
]);

/**
 * @param {string} pose
 * @param {string | undefined} style
 * @returns {number}
 */
function stateBorderColorCode(pose, style) {
  if (pose === 'error') return 203;
  if (style === 'love' || pose === 'petting' || pose === 'pet_nuzzle') return 212;
  const color = POSE_BORDER_COLORS.get(pose);
  if (color !== undefined) return color;
  if (style === 'thought') return 141;
  if (style === 'burst') return 221;
  return 111;
}

/** @param {string} pose @param {string | undefined} style @returns {string} */
export function stateBorderColor(pose, style) {
  return `\x1b[38;5;${stateBorderColorCode(pose, style)}m`;
}

/** @param {number} code @returns {[number, number, number]} */
export function xterm256ToRgb(code) {
  const ansi = [
    [0, 0, 0], [128, 0, 0], [0, 128, 0], [128, 128, 0],
    [0, 0, 128], [128, 0, 128], [0, 128, 128], [192, 192, 192],
    [128, 128, 128], [255, 0, 0], [0, 255, 0], [255, 255, 0],
    [0, 0, 255], [255, 0, 255], [0, 255, 255], [255, 255, 255]
  ];
  if (code < 16) return /** @type {[number, number, number]} */ (ansi[code]);
  if (code >= 232) {
    const gray = 8 + (code - 232) * 10;
    return [gray, gray, gray];
  }
  const levels = [0, 95, 135, 175, 215, 255];
  const value = code - 16;
  return [levels[Math.floor(value / 36)], levels[Math.floor(value / 6) % 6], levels[value % 6]];
}

/** @param {number} cols @param {number} code @param {number} nowMs @returns {(index: number) => string} */
function createBorderSweep(cols, code, nowMs) {
  const perimeter = 2 * cols + 4;
  const tailLen = Math.max(6, Math.round(perimeter * 0.22));
  const quantized = Math.floor(nowMs / BORDER_SWEEP_STEP_MS) * BORDER_SWEEP_STEP_MS;
  const phase = ((quantized % BORDER_SWEEP_PERIOD_MS) + BORDER_SWEEP_PERIOD_MS) % BORDER_SWEEP_PERIOD_MS;
  const head = phase / BORDER_SWEEP_PERIOD_MS * perimeter;
  const base = xterm256ToRgb(code);
  const baseColor = `\x1b[38;5;${code}m`;
  return index => {
    const distance = (head - index + perimeter) % perimeter;
    if (distance >= tailLen) return baseColor;
    const mix = Math.pow(1 - distance / tailLen, BORDER_SWEEP_CURVE) * BORDER_SWEEP_HEAD_MIX;
    const rgb = base.map(channel => Math.round(channel + (255 - channel) * mix));
    return `\x1b[38;2;${rgb[0]};${rgb[1]};${rgb[2]}m`;
  };
}

/** @param {string} chars @param {(col: number) => number} index @param {(idx: number) => string} colorAt @returns {string} */
function sweepHorizontal(chars, index, colorAt) {
  let line = '';
  let previous = '';
  for (let col = 0; col < chars.length; col++) {
    const color = colorAt(index(col));
    if (color !== previous) line += color;
    line += chars[col];
    previous = color;
  }
  return line + RESET;
}

/**
 * @param {number} percent
 * @param {number} width
 * @param {string} colorCode
 * @returns {string}
 */
function progressBar(percent, width, colorCode) {
  const w = Math.max(4, width);
  const clamped = Math.max(0, Math.min(100, percent));
  const filled = Math.round((clamped / 100) * w);
  const empty = w - filled;
  return `${colorCode}${'█'.repeat(filled)}\x1b[38;5;238m${'░'.repeat(empty)}${RESET}`;
}

/**
 * @param {number} percent
 * @returns {string}
 */
function quotaColor(percent) {
  if (percent < 25) return '\x1b[38;5;203m';
  if (percent < 50) return '\x1b[38;5;221m';
  return '\x1b[38;5;114m';
}

/**
 * @param {number} percent
 * @returns {string}
 */
function ctxColor(percent) {
  if (percent >= 85) return '\x1b[38;5;203m';
  if (percent >= 65) return '\x1b[38;5;221m';
  return '\x1b[38;5;81m';
}

/**
 * @param {import('./types.d.ts').CompanionSnapshot} snap
 * @param {number} cols
 * @param {import('./types.d.ts').NameEditState | null} [nameEdit]
 * @param {number | null} [nowMs]
 * @returns {string[]}
 */
export function formatBubbleBox(snap, cols, nameEdit = null, nowMs = null) {
  if (nameEdit?.active) {
    const color = '\x1b[38;5;141m';
    if (cols < 6) {
      const text = `> ${nameEdit.draft || ''}▏`;
      const wrapped = wrapText(text, Math.max(1, cols), 4);
      while (wrapped.length < 4) wrapped.push('');
      return wrapped.map(line => truncateDisplay(line, cols));
    }

    const innerWidth = Math.max(1, cols - 4);
    const fullTitle = snap.t('tui.namePrompt.title');
    const title = displayWidth(fullTitle) <= innerWidth ? fullTitle : snap.t('tui.namePrompt.shortTitle');
    const row1 = padRight(truncateDisplay(title, innerWidth), innerWidth);

    let row2;
    if (nameEdit.draft) {
      row2 = padRight(truncateDisplay(`> ${nameEdit.draft}▏`, innerWidth), innerWidth);
    } else if (innerWidth >= 5) {
      const placeholder = truncateDisplay(snap.t('tui.namePrompt.placeholder'), Math.max(1, innerWidth - 3));
      const pad = ' '.repeat(Math.max(0, innerWidth - 3 - displayWidth(placeholder)));
      row2 = `> ▏${DIM}${placeholder}${RESET}${pad}`;
    } else {
      row2 = padRight(truncateDisplay('> ▏', innerWidth), innerWidth);
    }

    const top = `${color}╭${'─'.repeat(innerWidth + 2)}╮${RESET}`;
    const bot = `${color}╰${'─'.repeat(innerWidth + 2)}╯${RESET}`;
    return [
      top,
      `${color}│${RESET} ${row1} ${color}│${RESET}`,
      `${color}│${RESET} ${row2} ${color}│${RESET}`,
      bot
    ];
  }

  const color = stateBorderColor(snap.pose, snap.bubble?.style);
  if (!snap.config.showBubble) {
    return [
      `${DIM}${truncateDisplay(snap.t('tui.bubblesMuted'), cols)}${RESET}`,
      '',
      '',
      ''
    ];
  }

  const text = snap.bubble?.text || (snap.config.language === 'ko' ? '' : snap.poseLabel);
  if (cols < 6) {
    const wrapped = wrapText(text, Math.max(1, cols), 4);
    while (wrapped.length < 4) wrapped.push('');
    return wrapped.map(line => truncateDisplay(line, cols));
  }

  const innerWidth = Math.max(1, cols - 4);
  const wrapped = wrapText(text, innerWidth, 2);
  while (wrapped.length < 2) wrapped.push('');

  const sweep = typeof nowMs === 'number' && Number.isFinite(nowMs) && snap.isAgentWorking && snap.pose !== 'error';
  if (!sweep) {
    const top = `${color}╭${'─'.repeat(innerWidth + 2)}╮${RESET}`;
    const mid = wrapped.map(line => {
      const padded = padRight(truncateDisplay(line, innerWidth), innerWidth);
      return `${color}│${RESET} ${padded} ${color}│${RESET}`;
    });
    const bot = `${color}╰${'─'.repeat(innerWidth + 2)}╯${RESET}`;
    return [top, ...mid, bot];
  }
  const colorAt = createBorderSweep(cols, stateBorderColorCode(snap.pose, snap.bubble?.style), nowMs);
  const top = sweepHorizontal(`╭${'─'.repeat(cols - 2)}╮`, col => col, colorAt);
  const mid = wrapped.map((line, row) => {
    const padded = padRight(truncateDisplay(line, innerWidth), innerWidth);
    return `${colorAt(2 * cols + 3 - row)}│${RESET} ${padded} ${colorAt(cols + row)}│${RESET}`;
  });
  const bot = sweepHorizontal(`╰${'─'.repeat(cols - 2)}╯`, col => 2 * cols + 1 - col, colorAt);
  return [top, ...mid, bot];
}

/** @param {import('./types.d.ts').ScaleMode} scale @returns {string} */
export function formatScaleBadge(scale) {
  const mode = normalizeScale(scale);
  return mode === 'auto' ? '[FIT]' : `[${mode.toUpperCase()}]`;
}

/**
 * @param {import('./types.d.ts').CompanionSnapshot} snap
 * @param {number} cols
 * @param {boolean} _scaleClamped
 * @param {boolean} mouseEnabled
 * @returns {{ text: string; regions: import('./types.d.ts').HeaderHitRegion[] }}
 */
function buildHeaderLayout(snap, cols, _scaleClamped, mouseEnabled) {
  const icon = snap.action?.icon || '✦';
  const modeTag = snap.config.autoMode ? '[AUTO]' : '[PIN]';
  const renTag = snap.config.renderer === 'kitty' ? '[KITTY]' : '[HALF]';
  const langTag = snap.config.language.toUpperCase();
  const scaleTag = formatScaleBadge(snap.config.scale);
  const toyTag = snap.toy?.kind === 'feather' ? '[WAND]' : snap.toy?.kind === 'yarn' ? '[YARN]' : '';
  const baseRight = `${modeTag} ${renTag} ${langTag}`;
  const showScale = cols > displayWidth(baseRight) + displayWidth(scaleTag) + 3;
  const rightWithScale = showScale ? `${modeTag} ${renTag} ${scaleTag} ${langTag}` : baseRight;
  const showToy = Boolean(toyTag) && cols > displayWidth(rightWithScale) + displayWidth(toyTag) + 3;
  const rightBase = showToy ? `${toyTag} ${rightWithScale}` : rightWithScale;
  const showMouseOff = !mouseEnabled && cols > displayWidth(rightBase) + displayWidth('[M:OFF]') + 3;
  const right = showMouseOff ? `[M:OFF] ${rightBase}` : rightBase;
  const rightW = displayWidth(right);
  const renColor = snap.config.renderer === 'kitty' ? '\x1b[38;5;141m' : '\x1b[38;5;81m';
  const modeColor = snap.config.autoMode ? '\x1b[38;5;114m' : '\x1b[38;5;221m';

  if (cols <= rightW + 2) {
    const plain = truncateDisplay(`${icon} ${snap.poseLabel}`, cols);
    return { text: `${BOLD}\x1b[38;5;141m${plain}${RESET}`, regions: [] };
  }

  const leftBudget = Math.max(1, cols - rightW - 1);
  const outfit = snap.activeSkinId && snap.activeSkinId !== 'default' ? '☾ ' : '';
  const leftPlain = truncateDisplay(`${outfit}${icon} Gemini-chan · ${snap.poseLabel}`, leftBudget);
  const gap = Math.max(1, cols - displayWidth(leftPlain) - rightW);
  /** @type {import('./types.d.ts').HeaderHitRegion[]} */
  const regions = [];
  let col = displayWidth(leftPlain) + gap + 1;
  if (showMouseOff) col += displayWidth('[M:OFF]') + 1;
  /** @param {import('./types.d.ts').HeaderHitRegion['id']} id @param {string} tag */
  function add(id, tag) {
    const width = displayWidth(tag);
    regions.push({ id, startCol: col, endCol: col + width - 1 });
    col += width + 1;
  }
  if (showToy) add('toy', toyTag);
  add('mode', modeTag);
  add('renderer', renTag);
  if (showScale) add('scale', scaleTag);
  add('language', langTag);
  const text = `${BOLD}\x1b[38;5;141m${leftPlain}${RESET}${' '.repeat(gap)}${showMouseOff ? `${DIM}[M:OFF]${RESET} ` : ''}${showToy ? `\x1b[38;5;212m${toyTag}${RESET} ` : ''}${modeColor}${modeTag}${RESET} ${renColor}${renTag}${RESET}${showScale ? ` ${DIM}${scaleTag}${RESET}` : ''} ${DIM}${langTag}${RESET}`;
  return { text, regions };
}

/** @param {import('./types.d.ts').CompanionSnapshot} snap @param {number} cols @param {boolean} [scaleClamped] @param {boolean} [mouseEnabled] */
export function formatHeader(snap, cols, scaleClamped = false, mouseEnabled = true) {
  return buildHeaderLayout(snap, cols, scaleClamped, mouseEnabled).text;
}

/** @param {import('./types.d.ts').CompanionSnapshot} snap @param {number} cols @param {boolean} [scaleClamped] @param {boolean} [mouseEnabled] @returns {import('./types.d.ts').HeaderHitRegion[]} */
export function computeHeaderHitRegions(snap, cols, scaleClamped = false, mouseEnabled = true) {
  return buildHeaderLayout(snap, cols, scaleClamped, mouseEnabled).regions;
}

/**
 * @param {import('./types.d.ts').CompanionSnapshot} snap
 * @param {number} cols
 * @returns {string[]}
 */
export function formatMetrics(snap, cols) {
  const barWidth = Math.max(4, Math.min(16, Math.floor(cols * 0.28)));

  let ctxLine;
  if (snap.context?.available) {
    const pct = snap.context.percent;
    const bar = progressBar(pct, barWidth, ctxColor(pct));
    const detail = `${pct}% (${snap.context.usedText}/${snap.context.limitText})`;
    const cache = snap.context.cacheHitPct !== null && cols >= 44 ? ` c:${snap.context.cacheHitPct}%` : '';
    ctxLine = `CTX   ${bar} ${truncateDisplay(detail + cache, Math.max(1, cols - 7 - barWidth))}`;
  } else {
    ctxLine = `${DIM}${truncateDisplay(snap.t('tui.ctxWaiting'), cols)}${RESET}`;
  }

  let quotaLine;
  if (snap.quota?.available && snap.quota.selected) {
    const q = snap.quota.selected;
    const bar = progressBar(q.percent, barWidth, quotaColor(q.percent));
    const label = quotaPoolLabel(snap.config.language, q.id);
    const cd = q.countdown && cols >= 46 ? ` · ${q.countdown}` : '';
    const staleTag = snap.quota.stale ? (cols >= 54 ? ` (${snap.t('tui.quota.stale')})` : '~') : '';
    const detail = `${q.percent}% ${label}${cd}${staleTag}`;
    quotaLine = `Quota ${bar} ${truncateDisplay(detail, Math.max(1, cols - 7 - barWidth))}`;
  } else {
    quotaLine = `${DIM}${truncateDisplay(snap.t('tui.quotaWaiting'), cols)}${RESET}`;
  }

  const toolStr = snap.tool ? ` · ${snap.tool}` : '';
  const petStr = `♥ ${snap.config.petCount}`;
  const modelBudget = Math.max(1, cols - displayWidth(petStr) - 3);
  const modelText = truncateDisplay(`${snap.modelName}${toolStr}`, modelBudget);
  const gap = Math.max(1, cols - displayWidth(modelText) - displayWidth(petStr));
  const infoLine = `${DIM}${modelText}${RESET}${' '.repeat(gap)}\x1b[38;5;212m${petStr}${RESET}`;

  return [ctxLine, quotaLine, infoLine];
}

/**
 * @param {number} cols
 * @param {number} rows
 * @param {(key: string, values?: Record<string, string | number>) => string} translate
 * @returns {string[]}
 */
export function formatHelpLines(cols, rows, translate) {
  const boxW = Math.max(4, Math.min(cols, 46));
  const innerW = Math.max(1, boxW - 4);
  const shortcuts = [
    translate('tui.help.renderer'),
    translate('tui.help.scale'),
    translate('tui.help.visibility'),
    translate('tui.help.pet'),
    translate('tui.help.poke'),
    translate('tui.help.feed'),
    translate('tui.help.pin'),
    translate('tui.help.auto'),
    translate('tui.help.name'),
    translate('tui.help.lang'),
    translate('tui.help.skin'),
    translate('tui.help.bubbles'),
    translate('tui.help.quota'),
    translate('tui.help.toy'),
    translate('tui.help.mouse'),
    translate('tui.help.help'),
    translate('tui.help.quit')
  ];
  const fullItems = [translate('tui.help.title'), '───────────────────────────', ...shortcuts];
  const compactItems = [
    translate('tui.help.title'),
    ...shortcuts.filter((_item, index) => index !== 2 && index !== 4 && index !== 6 && index !== shortcuts.length - 2),
  ];
  // Omit the title divider (and toggle-help row on <= 16 rows) so Quota, Toy, and Quit stay visible at 24x40.
  const items = rows >= fullItems.length + 2
    ? fullItems
    : rows >= shortcuts.length + 3
      ? [translate('tui.help.title'), ...shortcuts]
      : compactItems;

  const lines = [];
  const topPad = Math.max(0, Math.floor((rows - (items.length + 2)) / 2));
  for (let i = 0; i < topPad; i++) lines.push('');

  const leftPad = ' '.repeat(Math.max(0, Math.floor((cols - boxW) / 2)));
  lines.push(`${leftPad}\x1b[38;5;141m╭${'─'.repeat(innerW + 2)}╮${RESET}`);
  for (const row of items) {
    if (lines.length >= rows - 1) break;
    const text = padRight(truncateDisplay(row, innerW), innerW);
    lines.push(`${leftPad}\x1b[38;5;141m│${RESET} ${text} \x1b[38;5;141m│${RESET}`);
  }
  if (lines.length < rows) {
    lines.push(`${leftPad}\x1b[38;5;141m╰${'─'.repeat(innerW + 2)}╯${RESET}`);
  }
  while (lines.length < rows) lines.push('');
  return lines.slice(0, rows);
}

/**
 * @param {{ mouseEvent: import('./types.d.ts').MouseInputEvent | null, layout: import('./types.d.ts').TuiLayout, snap: import('./types.d.ts').CompanionSnapshot, scaleClamped?: boolean, posePickerState?: import('./types.d.ts').PosePickerState | null, posePickerItems?: import('./types.d.ts').PosePickerEntry[], showHelp?: boolean, nameEditActive?: boolean, mouseEnabled?: boolean }} options
 * @returns {{ type: 'action'; action: import('./types.d.ts').TuiActionName } | { type: 'picker'; event: import('./types.d.ts').PosePickerEvent } | { type: 'picker_item_toggle'; index: number; item: import('./types.d.ts').PosePickerEntry } | null}
 */
export function resolveMouseAction({ mouseEvent: ev, layout, snap, scaleClamped = false, posePickerState = null, posePickerItems = [], showHelp = false, nameEditActive = false, mouseEnabled = true }) {
  if (!ev || ev.kind === 'release' || ev.kind === 'drag' || nameEditActive) return null;
  const left = ev.kind === 'press' && ev.button === 'left';
  if (showHelp) return left ? { type: 'action', action: 'toggle_help' } : null;
  if (posePickerState?.active) {
    if (ev.kind === 'wheel') return { type: 'picker', event: { type: 'move', dir: ev.button === 'wheel_up' ? 'up' : 'down' } };
    const hit = hitTestPosePicker(posePickerState, posePickerItems, { cols: layout.cols, rows: layout.spriteRows, spriteStartRow: layout.spriteStartRow, col: ev.col, row: ev.row });
    if (hit.region === 'outside' && left) return { type: 'picker', event: { type: 'escape' } };
    if (hit.region === 'search' && left) return { type: 'picker', event: { type: 'enter_insert', position: 'end' } };
    if (hit.region === 'item' && left) return { type: 'picker', event: { type: 'select_index', index: hit.index, confirm: true } };
    if (hit.region === 'item' && ev.button === 'right') return { type: 'picker_item_toggle', index: hit.index, item: hit.item };
    return null;
  }
  if (ev.row === 1 && (left || (ev.kind === 'press' && ev.button === 'right'))) {
    const hit = computeHeaderHitRegions(snap, layout.cols, scaleClamped, mouseEnabled).find(region => ev.col >= region.startCol && ev.col <= region.endCol);
    if (!hit) return null;
    if (!left) return null;
    /** @type {Record<import('./types.d.ts').HeaderHitRegion['id'], import('./types.d.ts').TuiActionName>} */
    const actions = { toy: 'cycle_toy', mode: snap.config.autoMode ? 'open_pose_picker' : 'auto', renderer: 'toggle_renderer', scale: 'cycle_scale', language: 'cycle_language' };
    return { type: 'action', action: actions[hit.id] };
  }
  if (layout.showBubble && ev.row >= 2 && ev.row <= 5 && left) return { type: 'action', action: 'toggle_bubbles' };
  if (ev.row >= layout.spriteStartRow && ev.row < layout.spriteStartRow + layout.spriteRows) {
    /** @type {Record<import('./types.d.ts').MouseButton, import('./types.d.ts').TuiActionName>} */
    const actions = { left: 'pet', right: 'play_toy', middle: 'feed', wheel_up: 'scale_up', wheel_down: 'scale_down' };
    return { type: 'action', action: actions[ev.button] };
  }
  if (layout.metricsCount >= 2 && ev.row === layout.spriteStartRow + layout.spriteRows + 1) {
    if (ev.button === 'right') return { type: 'action', action: 'refresh_quota' };
    if (left || ev.kind === 'wheel') return { type: 'action', action: 'cycle_quota_pool' };
  }
  return null;
}

/**
 * Preload one current-clip lookahead frame, or a pending pose frame near the boundary.
 * @param {import('./types.d.ts').CompanionSnapshot} snap
 * @param {import('./types.d.ts').KittyRenderer} kitty
 * @returns {string}
 */
export function preloadPoseLookahead(snap, kitty) {
  const frames = Array.isArray(snap.framePaths) ? snap.framePaths : [];
  const len = frames.length;
  for (let offset = 1; offset <= Math.min(6, len - 1); offset++) {
    const path = frames[(snap.frameIndex + offset) % len];
    if (!kitty.isCached(path)) return kitty.preloadFrame(path);
  }
  if (snap.pendingPose && Array.isArray(snap.pendingFramePaths) && (len <= 1 || len - 1 - snap.frameIndex < 10)) {
    for (const path of snap.pendingFramePaths.slice(0, 6)) {
      if (!kitty.isCached(path)) return kitty.preloadFrame(path);
    }
  }
  return '';
}

/**
 * Launch the interactive Gemini-chan TUI loop.
 *
 * @param {import('./types.d.ts').RunTuiOptions} [options]
 * @returns {Promise<void>}
 */
export async function runTui(options = {}) {
  const userOnQuotaUpdate = options.onQuotaUpdate;
  let cleanedUp = false;
  /** @type {() => void} */
  let renderFn = () => {};
  const engine = await createCompanionEngine({
    enableQuotaPolling: true,
    ...options,
    onQuotaUpdate: () => {
      userOnQuotaUpdate?.();
      if (!cleanedUp) renderFn();
    }
  });
  const halfblock = createHalfblockRenderer();
  const kitty = createKittyRenderer();

  const stdout = process.stdout;
  const stdin = process.stdin;
  let mouseEnabled = options.mouse !== false && Boolean(stdin.isTTY && stdout.isTTY);
  /** @type {ReturnType<typeof setTimeout> | null} */
  let escapeTimer = null;
  let pendingEscape = false;
  /** @type {ReturnType<typeof setInterval> | null} */
  let timer = null;
  /** @type {import('node:fs').FSWatcher | null} */
  let watcher = null;
  /** @type {ReturnType<typeof setTimeout> | null} */
  let watchDebounce = null;
  let lastRenderer = engine.config.renderer;
  let lastScale = engine.config.scale;
  let lastHelp = false;
  let lastPickerActive = false;
  let wasStandby = false;
  const posePicker = createPosePickerState();
  const getPickerItems = () => buildPosePickerItems(engine.actions, engine.config.language, key => t(engine.config.language, key));
  let lastCols = stdout.columns || 40;
  let lastRows = stdout.rows || 24;
  let clearSpriteTextRows = true;
  let forceKittyPlace = true;
  /** @type {ReturnType<typeof setTimeout> | null} */
  let resizeSettleTimer = null;
  let lastChromeSig = '';
  let lastSpriteSig = '';
  const inputParser = createTerminalInputParser();
  const wheelGate = createWheelGate();
  const gesture = createMouseGestureController();
  /** @type {import('./types.d.ts').SpriteAnchor | null} */
  let grabAnchor = null;
  /** @type {Map<number, string>} */
  const textRows = new Map();
  /** @type {Map<number, string>} */
  const chromeStyledRows = new Map();
  /** @type {import('./types.d.ts').SelectionRange | null} */
  let selectionRange = null;
  let lastSelectionSig = '';

  /** @param {import('./types.d.ts').MouseGestureOutput[]} effects */
  function handleGestureEffects(effects) {
    const now = Date.now();
    for (const effect of effects) {
      if (effect.type === 'grab_start') {
        grabAnchor = { col: effect.col, row: effect.row };
        engine.beginGrab(now);
      } else if (effect.type === 'grab_move') {
        grabAnchor = { col: effect.col, row: effect.row };
        engine.refreshGrabBubble(now);
      } else if (effect.type === 'grab_end') {
        grabAnchor = null;
        engine.endGrab(now);
      } else if (effect.type === 'select_start' || effect.type === 'select_move') {
        selectionRange = normalizeSelection(effect.startCol, effect.startRow, effect.endCol, effect.endRow);
      } else if (effect.type === 'select_end' || effect.type === 'select_cancel') {
        const selected = effect.type === 'select_end' ? extractSelectedText(textRows, effect) : '';
        selectionRange = null;
        lastSelectionSig = '';
        lastChromeSig = '';
        if (selected.length > 0) {
          copyToClipboard(selected, { stdout });
          engine.showNotice(engine.tick(now).t('tui.copy.done', { n: splitGraphemes(selected).length }), 'speech', now, 2000);
        }
      }
    }
  }
  const inputDebugEnabled = process.env.GEMINI_CHAN_DEBUG_INPUT === '1';
  const inputDebugLogger = createInputDebugLogger({ filePath: join(engine.paths.runtimeDir, 'input-debug.log'), enabled: inputDebugEnabled });
  const bubbleDebugLogger = createBubbleDebugLogger({
    filePath: join(engine.paths.runtimeDir, 'bubble-debug.log'),
    enabled: process.env.GEMINI_CHAN_DEBUG_BUBBLE === '1'
  });
  let debugRaw = Buffer.alloc(0);

  /** @param {object} events @param {boolean} hasEvents */
  function logInput(events, hasEvents) {
    if (!inputDebugEnabled || (!hasEvents && inputParser.pendingLength)) return;
    inputDebugLogger.log(debugRaw.toString('utf8'), events);
    debugRaw = Buffer.alloc(0);
  }
  /** @type {import('./types.d.ts').NameEditState} */
  const nameEdit = { active: false, draft: '' };

  const pinnedQueue = engine.getFirstFramePaths();
  let pinnedCursor = 0;

  function cleanup() {
    if (cleanedUp) return;
    cleanedUp = true;
    handleGestureEffects(gesture.reset());
    engine.flushPersist?.();
    engine.dispose?.();
    process.removeListener('SIGINT', onSignal);
    process.removeListener('SIGTERM', onSignal);
    process.removeListener('SIGHUP', onSignal);
    process.removeListener('uncaughtException', onUncaughtException);
    process.removeListener('unhandledRejection', onUnhandledRejection);
    process.removeListener('exit', cleanup);
    stdin.removeListener('data', onData);
    stdout.removeListener('resize', onResize);
    if (escapeTimer) clearTimeout(escapeTimer);
    if (resizeSettleTimer) {
      clearTimeout(resizeSettleTimer);
      resizeSettleTimer = null;
    }
    if (watchDebounce) {
      clearTimeout(watchDebounce);
      watchDebounce = null;
    }
    if (watcher) {
      try {
        watcher.close();
      } catch {}
      watcher = null;
    }
    if (timer) {
      clearInterval(timer);
      timer = null;
    }
    try {
      if (stdin.isTTY && typeof stdin.setRawMode === 'function') {
        stdin.setRawMode(false);
      }
      stdin.pause();
    } catch {}
    let reset = '';
    try { reset = kitty.resetCache(); } catch {}
    writeSyncBestEffort(stdout, reset + TERMINAL_RESTORE_SEQ);
  }

  function onSignal() { cleanup(); process.exit(0); }
  /** @param {Error} error */
  function onUncaughtException(error) { cleanup(); process.stderr.write(`${error?.stack || error}\n`); process.exit(1); }
  /** @param {unknown} reason */
  function onUnhandledRejection(reason) { cleanup(); process.stderr.write(`${reason instanceof Error ? reason.stack || reason.message : String(reason)}\n`); process.exit(1); }
  process.on('SIGINT', onSignal);
  process.on('SIGTERM', onSignal);
  process.on('SIGHUP', onSignal);
  process.on('uncaughtException', onUncaughtException);
  process.on('unhandledRejection', onUnhandledRejection);
  process.on('exit', cleanup);

  /**
   * @param {number} row1Based
   * @param {string} text
   * @returns {string}
   */
  function writeLineAt(row1Based, text) {
    return `\x1b[${row1Based};1H\x1b[2K${text}`;
  }

  /**
   * @param {import('./types.d.ts').CompanionSnapshot} snap
   * @returns {string}
   */
  function nextPreloadSequence(snap) {
    if (snap.config.renderer !== 'kitty' || snap.showHelp || nameEdit.active || posePicker.active) return '';
    let seq = '';
    let uploaded = 0;

    while (pinnedCursor < pinnedQueue.length && uploaded < 2) {
      const p = pinnedQueue[pinnedCursor++];
      const wasCached = kitty.isCached(p);
      seq += kitty.preloadFrame(p, { pin: true });
      if (!wasCached) uploaded++;
    }

    if (uploaded === 0) seq += preloadPoseLookahead(snap, kitty);

    return seq;
  }

  function scheduleResizeSettle() {
    if (resizeSettleTimer) clearTimeout(resizeSettleTimer);
    resizeSettleTimer = setTimeout(() => {
      resizeSettleTimer = null;
      if (cleanedUp) return;
      let settleOut = '\x1b[2J';
      if (engine.config.renderer === 'kitty') {
        settleOut += kitty.resetCache();
        pinnedCursor = 0;
      }
      stdout.write(settleOut);
      clearSpriteTextRows = true;
      forceKittyPlace = true;
      lastChromeSig = '';
      lastSpriteSig = '';
      renderFn = render;
  render();
    }, 120);
  }

  function render() {
    if (cleanedUp) return;
    const layout = computeLayout(stdout.columns || 40, stdout.rows || 24);
    const { cols, rows, showBubble, metricsCount, showFooter, spriteRows, spriteStartRow } = layout;
    const now = Date.now();
    const snap = engine.tick(now);
    bubbleDebugLogger.log(snap);

    let preOut = '';
    if (cols !== lastCols || rows !== lastRows) {
      if (selectionRange || grabAnchor) handleGestureEffects(gesture.reset());
      lastCols = cols;
      lastRows = rows;
      clearSpriteTextRows = true;
      forceKittyPlace = true;
      lastChromeSig = '';
      lastSpriteSig = '';
      if (snap.config.renderer === 'kitty') {
        // Keep uploaded PNGs cached across resize; only clear placements.
        preOut += kitty.clearPlacements();
      }
      scheduleResizeSettle();
    }

    if (snap.config.renderer !== lastRenderer) {
      if (lastRenderer === 'kitty') {
        preOut += kitty.clearPlacements();
      } else {
        clearSpriteTextRows = true;
      }
      lastChromeSig = '';
      lastSpriteSig = '';
      lastRenderer = snap.config.renderer;
    }

    if (snap.config.scale !== lastScale) {
      if (snap.config.renderer === 'kitty') {
        preOut += kitty.clearPlacements();
      }
      clearSpriteTextRows = true;
      forceKittyPlace = true;
      lastScale = snap.config.scale;
    }

    if (snap.showHelp !== lastHelp) {
      if (snap.showHelp && snap.config.renderer === 'kitty') {
        preOut += kitty.clearPlacements();
      }
      clearSpriteTextRows = true;
      lastChromeSig = '';
      lastSpriteSig = '';
      lastHelp = snap.showHelp;
    }

    if (posePicker.active !== lastPickerActive) {
      if (snap.config.renderer === 'kitty') preOut += kitty.clearPlacements();
      clearSpriteTextRows = true;
      forceKittyPlace = true;
      lastChromeSig = '';
      lastSpriteSig = '';
      lastPickerActive = posePicker.active;
    }

    const standby = !snap.characterVisible && !snap.showHelp && !posePicker.active && !nameEdit.active;
    if (standby !== wasStandby) {
      if (snap.config.renderer === 'kitty') preOut += kitty.clearPlacements();
      clearSpriteTextRows = true;
      forceKittyPlace = true;
      lastChromeSig = '';
      lastSpriteSig = '';
      wasStandby = standby;
    }
    const { align, clipRightRatio, srcWidth = 256, srcHeight = 256 } = snap.poseLayout;
    const scaleClamped = computeSpritePlacement({
      row: spriteStartRow, col: 1, availCols: cols, availRows: Math.max(1, spriteRows),
      srcWidth, srcHeight, align, clipRightRatio, scale: snap.config.scale
    }).clamped;
    const geometrySig = `${snap.config.scale}|${scaleClamped}|${align}|${clipRightRatio}|${srcWidth}|${srcHeight}`;
    const header = (nameEdit.active && !showBubble && !showFooter)
      ? `${BOLD}\x1b[38;5;141m${truncateDisplay(`> ${nameEdit.draft}▏ (Enter/Esc)`, cols)}${RESET}`
      : formatHeader(snap, cols, scaleClamped, mouseEnabled);
    let bubbleLines = showBubble ? formatBubbleBox(snap, cols, nameEdit, now) : [];
    if (standby) bubbleLines = bubbleLines.map(() => '');
    const metricLines = formatMetrics(snap, cols).slice(0, metricsCount);
    let footerPlain = cols >= 54 ? snap.t('tui.hint.wide') : snap.t('tui.hint.narrow');
    if (posePicker.active && !nameEdit.active) {
      const hintMode = posePicker.mode === 'insert' ? 'hintInsert' : 'hintNormal';
      const hintWidth = cols >= 54 ? 'wide' : 'narrow';
      footerPlain = snap.t(`tui.picker.${hintMode}.${hintWidth}`);
    }
    let footer = '';
    if (showFooter) {
      footer = nameEdit.active && !showBubble
        ? `\x1b[38;5;141m${truncateDisplay(`> ${nameEdit.draft}▏ (Enter/Esc)`, cols)}${RESET}`
        : `${DIM}${truncateDisplay(footerPlain, cols)}${RESET}`;
    }

    const pickerSig = posePicker.active ? JSON.stringify(posePicker) : '';
    const chromeSig = `${cols}x${rows}|${mouseEnabled}|${snap.config.renderer}|${snap.config.language}|${geometrySig}|${snap.showHelp}|${pickerSig}|${nameEdit.active ? `edit:${nameEdit.draft}` : ''}|${header}\n${bubbleLines.join('\n')}\n${metricLines.join('\n')}\n${footer}`;
    const spriteSig = `${cols}x${rows}|${snap.config.renderer}|${standby}|${geometrySig}|${snap.showHelp}|${pickerSig}|${snap.pose}|${snap.framePath || ''}|${grabAnchor ? `${grabAnchor.col},${grabAnchor.row}` : ''}`;
    const chromeDirty = chromeSig !== lastChromeSig;
    const spriteDirty = spriteSig !== lastSpriteSig || clearSpriteTextRows || forceKittyPlace;

    let frameOut = preOut;
    if (!selectionRange && chromeDirty) {
      textRows.clear();
      chromeStyledRows.clear();
      /** @param {number} row @param {string} line */
      const record = (row, line) => {
        chromeStyledRows.set(row, line);
        textRows.set(row, stripAnsi(line));
        frameOut += writeLineAt(row, line);
      };
      record(1, header);
      for (let i = 0; i < bubbleLines.length; i++) record(2 + i, bubbleLines[i]);
      const bottomStart = spriteStartRow + spriteRows;
      for (let i = 0; i < metricLines.length; i++) record(bottomStart + i, metricLines[i]);
      if (showFooter) record(bottomStart + metricLines.length, footer);
      lastChromeSig = chromeSig;
    }
    const selectionSig = selectionRange ? `${selectionRange.startCol},${selectionRange.startRow},${selectionRange.endCol},${selectionRange.endRow}` : '';
    if (selectionRange && selectionSig !== lastSelectionSig) {
      for (const [row, plain] of textRows) {
        if (row >= selectionRange.startRow && row <= selectionRange.endRow) {
          const start = row === selectionRange.startRow ? selectionRange.startCol : 1;
          const end = row === selectionRange.endRow ? selectionRange.endCol : Infinity;
          frameOut += writeLineAt(row, highlightRowLine(plain, start, end));
        } else frameOut += writeLineAt(row, chromeStyledRows.get(row) ?? plain);
      }
      lastSelectionSig = selectionSig;
    }

    if (spriteDirty) {
      if (posePicker.active) {
        const lines = formatPosePickerLines(posePicker, getPickerItems(), {
          cols, rows: spriteRows, activePinnedId: snap.config.pinned, autoMode: snap.config.autoMode, translate: snap.t
        });
        for (let i = 0; i < spriteRows; i++) frameOut += writeLineAt(spriteStartRow + i, lines[i] || '');
        clearSpriteTextRows = false;
        forceKittyPlace = false;
      } else if (snap.showHelp && spriteRows > 0) {
        const helpLines = formatHelpLines(cols, spriteRows, snap.t);
        for (let i = 0; i < spriteRows; i++) {
          frameOut += writeLineAt(spriteStartRow + i, helpLines[i] || '');
        }
        clearSpriteTextRows = false;
        forceKittyPlace = false;
      } else if (standby) {
        const title = snap.t(snap.antigravityRunning ? 'tui.standby.hidden' : 'tui.standby.title');
        const hint = snap.t('tui.standby.hint');
        const center = Math.max(0, Math.floor((spriteRows - 2) / 2));
        for (let i = 0; i < spriteRows; i++) {
          const text = i === center ? title : i === center + 1 ? hint : '';
          const line = truncateDisplay(text, cols);
          frameOut += writeLineAt(spriteStartRow + i, `${' '.repeat(Math.max(0, Math.floor((cols - displayWidth(line)) / 2)))}${line}`);
        }
        clearSpriteTextRows = false;
        forceKittyPlace = false;
      } else if (spriteRows < 2 || cols < 4) {
        for (let i = 0; i < spriteRows; i++) {
          const msg = i === Math.floor(spriteRows / 2) ? `${DIM}${truncateDisplay(snap.t('tui.tooSmall'), cols)}${RESET}` : '';
          frameOut += writeLineAt(spriteStartRow + i, msg);
        }
        clearSpriteTextRows = false;
        forceKittyPlace = false;
      } else if (snap.config.renderer === 'kitty' && snap.framePath) {
        const shouldForcePlace = forceKittyPlace || clearSpriteTextRows;
        if (clearSpriteTextRows) {
          for (let i = 0; i < spriteRows; i++) {
            frameOut += writeLineAt(spriteStartRow + i, '');
          }
          clearSpriteTextRows = false;
        }
        const k = kitty.renderFrame(snap.framePath, {
          row: spriteStartRow,
          col: 1,
          cols,
          rows: spriteRows
        }, {
          forcePlace: shouldForcePlace,
          layout: grabAnchor ? { ...snap.poseLayout, anchor: grabAnchor } : snap.poseLayout
        });
        frameOut += k.sequence;
        forceKittyPlace = false;
      } else if (snap.framePath) {
        const halfblockLayout = grabAnchor ? { ...snap.poseLayout, anchor: { col: grabAnchor.col - 1, row: grabAnchor.row - spriteStartRow } } : snap.poseLayout;
        const spriteLines = halfblock.renderFrame(snap.framePath, cols, spriteRows, halfblockLayout);
        for (let i = 0; i < spriteRows; i++) {
          frameOut += writeLineAt(spriteStartRow + i, spriteLines[i] || '');
        }
        clearSpriteTextRows = false;
        forceKittyPlace = false;
      } else {
        for (let i = 0; i < spriteRows; i++) {
          frameOut += writeLineAt(spriteStartRow + i, i === Math.floor(spriteRows / 2) ? '  (missing frame asset)' : '');
        }
        clearSpriteTextRows = false;
        forceKittyPlace = false;
      }
      lastSpriteSig = spriteSig;
    }

    const preloadSeq = standby ? '' : nextPreloadSequence(snap);
    if (frameOut.length > 0 || preloadSeq.length > 0) {
      let out = '';
      if (frameOut.length > 0) {
        out += `\x1b[?2026h${frameOut}\x1b[?2026l`;
      }
      if (preloadSeq.length > 0) {
        out += preloadSeq;
      }
      stdout.write(out);
    }
  }

  // Enter alternate screen & hide cursor
  stdout.write('\x1b[?1049h\x1b[?25l\x1b[2J' + (mouseEnabled ? MOUSE_ENABLE_SEQ : ''));

  if (stdin.isTTY && typeof stdin.setRawMode === 'function') {
    stdin.setRawMode(true);
  }
  stdin.resume();

  /**
   * @param {import('./types.d.ts').KittyErrorEvent[]} kittyErrors
   * @returns {boolean}
   */
  function handleKittyErrors(kittyErrors) {
    if (!kittyErrors.length || engine.config.renderer !== 'kitty') return false;
    let invalidated = false;
    for (const err of kittyErrors) {
      if (err.imageId !== null && kitty.invalidateImageId(err.imageId)) {
        invalidated = true;
      }
    }
    const hasEnomem = kittyErrors.some(e => e.message.includes('ENOMEM'));
    if (hasEnomem) {
      const freeSeq = kitty.shrinkBudget();
      if (freeSeq) {
        stdout.write(freeSeq);
      }
    }
    if (invalidated || hasEnomem || kittyErrors.some(e => e.message.includes('ENOENT'))) {
      forceKittyPlace = true;
      lastSpriteSig = '';
    }
    return true;
  }

  /** @param {Buffer | string} chunk */
  function onData(chunk) {
    // Hold a lone ESC briefly, including across reads, so split CSI prefixes reach modal parsers together.
    const bytes = Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk);
    for (const byte of bytes) {
      if (pendingEscape) {
        pendingEscape = false;
        if (escapeTimer) clearTimeout(escapeTimer);
        escapeTimer = null;
        if ([0x5b, 0x4f, 0x5f, 0x5d, 0x61, 0x41].includes(byte)) {
          dispatchInput(Buffer.from([0x1b, byte]));
          continue;
        }
        dispatchInput(Buffer.from([0x1b]));
      }
      if (byte === 0x1b && !inputParser.pendingLength) {
        pendingEscape = true;
        escapeTimer = setTimeout(() => {
          escapeTimer = null;
          pendingEscape = false;
          dispatchInput(Buffer.from([0x1b]));
        }, 30);
      } else dispatchInput(Buffer.from([byte]));
    }
  }
  stdin.on('data', onData);

  /** @param {import('./types.d.ts').TuiActionName} action @param {number} now */
  function executeAction(action, now) {
    if (action === 'quit') { cleanup(); process.exit(0); }
    if (action === 'toggle_mouse') {
      if (mouseEnabled) handleGestureEffects(gesture.reset());
      mouseEnabled = !mouseEnabled;
      stdout.write(mouseEnabled ? MOUSE_ENABLE_SEQ : MOUSE_DISABLE_SEQ);
      engine.showNotice(engine.tick(now).t(mouseEnabled ? 'tui.mouse.enabled' : 'tui.mouse.disabled'), 'speech', now, 3000);
      lastChromeSig = '';
      return;
    }
    if (action === 'open_pose_picker') {
      handleGestureEffects(gesture.reset());
      if (engine.tick(now).showHelp) engine.handleAction('toggle_help', now);
      const config = engine.config;
      openPosePicker(posePicker, getPickerItems(), { pinnedId: config.pinned, autoMode: config.autoMode });
      return;
    }
    if (action === 'edit_name') {
      handleGestureEffects(gesture.reset());
      if (lastHelp) engine.handleAction('toggle_help', now);
      nameEdit.active = true;
      nameEdit.draft = engine.config.playerName || '';
      return;
    }
    if (action === 'toggle_help') handleGestureEffects(gesture.reset());
    engine.handleAction(action, now);
  }

  /** @param {import('./types.d.ts').PosePickerEvent} event @param {number} now */
  function executePickerEvent(event, now) {
    if (event.type === 'quit') { cleanup(); process.exit(0); }
    const rows = computeLayout(stdout.columns || 40, stdout.rows || 24).spriteRows;
    const result = applyPosePickerEvent(posePicker, event, getPickerItems(), getPickerListRows(rows));
    if (result.result === 'confirm' && result.selection) engine.selectPose(result.selection.kind === 'auto' ? null : result.selection.id, { mode: result.selection.mode }, now);
    if (result.result !== 'none') closePosePicker(posePicker);
  }

  /** @param {import('./types.d.ts').MouseInputEvent[]} events */
  function executeMouseEvents(events) {
    for (const mouseEvent of events) {
      if (!mouseEnabled) continue;
      const now = Date.now();
      const layout = computeLayout(stdout.columns || 40, stdout.rows || 24);
      const snap = engine.tick(now);
      const { align, clipRightRatio, srcWidth = 256, srcHeight = 256 } = snap.poseLayout;
      const scaleClamped = computeSpritePlacement({ row: layout.spriteStartRow, col: 1, availCols: layout.cols, availRows: Math.max(1, layout.spriteRows), srcWidth, srcHeight, align, clipRightRatio, scale: snap.config.scale }).clamped;
      const modal = posePicker.active || snap.showHelp || nameEdit.active;
      /** @type {import('./types.d.ts').MouseGestureOutput[]} */
      let effects;
      if (modal) {
        handleGestureEffects(gesture.reset());
        effects = [{ type: 'passthrough', event: mouseEvent }];
      } else effects = gesture.handleEvent(mouseEvent, layout);
      for (const effect of effects) {
        if (effect.type !== 'click' && effect.type !== 'passthrough') {
          handleGestureEffects([effect]);
          continue;
        }
        const event = effect.event;
        const result = resolveMouseAction({ mouseEvent: event, layout, snap, scaleClamped, posePickerState: posePicker, posePickerItems: getPickerItems(), showHelp: snap.showHelp, nameEditActive: nameEdit.active, mouseEnabled });
        if (result?.type === 'action') {
          let target = null;
          if (result.action === 'scale_up' || result.action === 'scale_down') target = 'scale';
          else if (result.action === 'cycle_quota_pool') target = 'quota';
          if (event.kind === 'wheel' && target && !wheelGate.accept(target, event.button, now)) continue;
          executeAction(result.action, now);
        } else if (result?.type === 'picker') {
          if (result.event.type === 'escape') closePosePicker(posePicker);
          else executePickerEvent(result.event, now);
        } else if (result?.type === 'picker_item_toggle') {
          executePickerEvent({ type: 'select_index', index: result.index }, now);
          if (result.item.oneShot) executePickerEvent({ type: 'toggle_oneshot_mode' }, now);
        }
      }
    }
  }

  /** @param {Buffer} chunk */
  function dispatchInput(chunk) {
    if (inputDebugEnabled) debugRaw = Buffer.concat([debugRaw, chunk]).subarray(-8192);
    if (nameEdit.active) {
      const { textEvents, kittyErrors } = inputParser.feedText(chunk);
      logInput({ textEvents, kittyErrors }, Boolean(textEvents.length || kittyErrors.length));
      handleKittyErrors(kittyErrors);
      for (const ev of textEvents) {
        if (ev.type === 'quit') {
          cleanup();
          process.exit(0);
        }
        if (ev.type === 'cancel') {
          nameEdit.active = false;
          nameEdit.draft = '';
          break;
        }
        if (ev.type === 'confirm') {
          engine.setPlayerName(nameEdit.draft, Date.now());
          nameEdit.active = false;
          nameEdit.draft = '';
          break;
        }
        if (ev.type === 'clear') {
          nameEdit.draft = '';
        } else if (ev.type === 'backspace') {
          const graphemes = splitGraphemes(nameEdit.draft);
          if (graphemes.length > 0) {
            graphemes.pop();
            nameEdit.draft = graphemes.join('');
          }
        } else if (ev.type === 'insert') {
          nameEdit.draft = sanitizePlayerName(nameEdit.draft + (ev.text ?? ''), { trim: false });
        }
      }
      if (textEvents.length || kittyErrors.length) {
        renderFn = render;
  render();
      }
      return;
    }

    if (posePicker.active) {
      const { pickerEvents, mouseEvents, kittyErrors } = inputParser.feedPicker(chunk, posePicker.mode);
      logInput({ pickerEvents, mouseEvents, kittyErrors }, Boolean(pickerEvents.length || mouseEvents.length || kittyErrors.length));
      handleKittyErrors(kittyErrors);
      for (const event of pickerEvents) executePickerEvent(event, Date.now());
      executeMouseEvents(mouseEvents);
      if (pickerEvents.length || mouseEvents.length || kittyErrors.length) render();
      return;
    }

    const { actions, mouseEvents, kittyErrors } = inputParser.feed(chunk);
    logInput({ actions, mouseEvents, kittyErrors }, Boolean(actions.length || mouseEvents.length || kittyErrors.length));
    handleKittyErrors(kittyErrors);
    for (const action of actions) executeAction(action, Date.now());
    executeMouseEvents(mouseEvents);
    if (actions.length || mouseEvents.length || kittyErrors.length) {
      renderFn = render;
  render();
    }
  }

  function onResize() {
    handleGestureEffects(gesture.reset());
    clearSpriteTextRows = true;
    forceKittyPlace = true;
    lastSpriteSig = '';
    scheduleResizeSettle();
    renderFn = render;
    render();
  }
  stdout.on('resize', onResize);

  const watchedNames = new Set([
    'state.json',
    'quota-snapshot.json',
    'cli-telemetry.json',
    'active-conversation.json',
    'custom-quotes.json'
  ]);
  try {
    mkdirSync(engine.paths.runtimeDir, { recursive: true, mode: 0o755 });
    watcher = watch(engine.paths.runtimeDir, { persistent: false }, (_eventType, filename) => {
      if (cleanedUp) return;
      if (filename && !watchedNames.has(String(filename))) return;
      if (watchDebounce) return;
      watchDebounce = setTimeout(() => {
        watchDebounce = null;
        renderFn = render;
  render();
      }, 5);
    });
  } catch {
    // Fallback to 60Hz polling if fs.watch is unavailable on this filesystem.
  }

  renderFn = render;
  render();
  timer = setInterval(render, 16);
}
