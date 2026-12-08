import { mkdirSync, watch } from 'node:fs';
import { createTerminalInputParser } from './input.mjs';
import { applyPosePickerEvent, buildPosePickerItems, closePosePicker, createPosePickerState, formatPosePickerLines, getPickerListRows, openPosePicker } from './pose-picker.mjs';
import { quotaPoolLabel, t } from './i18n-ko.mjs';
import { createHalfblockRenderer } from './render-halfblock.mjs';
import { createKittyRenderer } from './render-kitty.mjs';
import { createCompanionEngine } from './state.mjs';
import { sanitizePlayerName } from './player-name.mjs';
import { computeSpritePlacement, normalizeScale } from './sprite-geometry.mjs';
import { displayWidth, padRight, splitGraphemes, truncateDisplay, wrapText } from './text.mjs';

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
  ['low_quota', 214],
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
  if (style === 'love' || pose === 'petting') return 212;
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

/** @param {import('./types.d.ts').ScaleMode} scale @param {boolean} clamped @returns {string} */
export function formatScaleBadge(scale, clamped) {
  const mode = normalizeScale(scale);
  if (mode === 'auto') return '[FIT]';
  return `[${mode.toUpperCase()}${clamped ? '↓' : ''}]`;
}

/**
 * @param {import('./types.d.ts').CompanionSnapshot} snap
 * @param {number} cols
 * @param {boolean} [scaleClamped]
 * @returns {string}
 */
export function formatHeader(snap, cols, scaleClamped = false) {
  const icon = snap.action?.icon || '✦';
  const modeTag = snap.config.autoMode ? '[AUTO]' : '[PIN]';
  const renTag = snap.config.renderer === 'kitty' ? '[KITTY]' : '[HALF]';
  const langTag = snap.config.language.toUpperCase();
  const scaleTag = formatScaleBadge(snap.config.scale, scaleClamped);
  const toyTag = snap.toy?.kind === 'feather' ? '[WAND]' : snap.toy?.kind === 'yarn' ? '[YARN]' : '';
  const baseRight = `${modeTag} ${renTag} ${langTag}`;
  const showScale = cols > displayWidth(baseRight) + displayWidth(scaleTag) + 3;
  const rightWithScale = showScale ? `${modeTag} ${renTag} ${scaleTag} ${langTag}` : baseRight;
  const showToy = Boolean(toyTag) && cols > displayWidth(rightWithScale) + displayWidth(toyTag) + 3;
  const right = showToy ? `${toyTag} ${rightWithScale}` : rightWithScale;
  const rightW = displayWidth(right);
  const renColor = snap.config.renderer === 'kitty' ? '\x1b[38;5;141m' : '\x1b[38;5;81m';
  const modeColor = snap.config.autoMode ? '\x1b[38;5;114m' : '\x1b[38;5;221m';

  if (cols <= rightW + 2) {
    const plain = truncateDisplay(`${icon} ${snap.poseLabel}`, cols);
    return `${BOLD}\x1b[38;5;141m${plain}${RESET}`;
  }

  const leftBudget = Math.max(1, cols - rightW - 1);
  const leftPlain = truncateDisplay(`${icon} Gemini-chan · ${snap.poseLabel}`, leftBudget);
  const gap = Math.max(1, cols - displayWidth(leftPlain) - rightW);
  return `${BOLD}\x1b[38;5;141m${leftPlain}${RESET}${' '.repeat(gap)}${showToy ? `\x1b[38;5;212m${toyTag}${RESET} ` : ''}${modeColor}${modeTag}${RESET} ${renColor}${renTag}${RESET}${showScale ? ` ${DIM}${scaleTag}${RESET}` : ''} ${DIM}${langTag}${RESET}`;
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
    translate('tui.help.pet'),
    translate('tui.help.poke'),
    translate('tui.help.feed'),
    translate('tui.help.pin'),
    translate('tui.help.auto'),
    translate('tui.help.name'),
    translate('tui.help.lang'),
    translate('tui.help.bubbles'),
    translate('tui.help.quota'),
    translate('tui.help.toy'),
    translate('tui.help.help'),
    translate('tui.help.quit')
  ];
  const fullItems = [translate('tui.help.title'), '───────────────────────────', ...shortcuts];
  const compactItems = [
    translate('tui.help.title'),
    ...shortcuts.slice(0, -2),
    translate('tui.help.quit')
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
 * @param {import('./types.d.ts').CompanionEngineOptions} [options]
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
  /** @type {import('./types.d.ts').NameEditState} */
  const nameEdit = { active: false, draft: '' };

  const pinnedQueue = engine.getFirstFramePaths();
  let pinnedCursor = 0;

  function cleanup() {
    if (cleanedUp) return;
    cleanedUp = true;
    engine.dispose?.();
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
    try {
      stdout.write(kitty.resetCache() + '\x1b[?25h\x1b[?1049l\x1b[0m');
    } catch {}
  }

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

    let preOut = '';
    if (cols !== lastCols || rows !== lastRows) {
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

    const { align, clipRightRatio, srcWidth = 256, srcHeight = 256 } = snap.poseLayout;
    const scaleClamped = computeSpritePlacement({
      row: spriteStartRow, col: 1, availCols: cols, availRows: Math.max(1, spriteRows),
      srcWidth, srcHeight, align, clipRightRatio, scale: snap.config.scale
    }).clamped;
    const geometrySig = `${snap.config.scale}|${scaleClamped}|${align}|${clipRightRatio}|${srcWidth}|${srcHeight}`;
    const header = (nameEdit.active && !showBubble && !showFooter)
      ? `${BOLD}\x1b[38;5;141m${truncateDisplay(`> ${nameEdit.draft}▏ (Enter/Esc)`, cols)}${RESET}`
      : formatHeader(snap, cols, scaleClamped);
    const bubbleLines = showBubble ? formatBubbleBox(snap, cols, nameEdit, now) : [];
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
    const chromeSig = `${cols}x${rows}|${snap.config.renderer}|${snap.config.language}|${geometrySig}|${snap.showHelp}|${pickerSig}|${nameEdit.active ? `edit:${nameEdit.draft}` : ''}|${header}\n${bubbleLines.join('\n')}\n${metricLines.join('\n')}\n${footer}`;
    const spriteSig = `${cols}x${rows}|${snap.config.renderer}|${geometrySig}|${snap.showHelp}|${pickerSig}|${snap.pose}|${snap.framePath || ''}`;
    const chromeDirty = chromeSig !== lastChromeSig;
    const spriteDirty = spriteSig !== lastSpriteSig || clearSpriteTextRows || forceKittyPlace;

    let frameOut = preOut;
    if (chromeDirty) {
      frameOut += writeLineAt(1, header);
      for (let i = 0; i < bubbleLines.length; i++) {
        frameOut += writeLineAt(2 + i, bubbleLines[i]);
      }
      const bottomStart = spriteStartRow + spriteRows;
      for (let i = 0; i < metricLines.length; i++) {
        frameOut += writeLineAt(bottomStart + i, metricLines[i]);
      }
      if (showFooter) {
        frameOut += writeLineAt(bottomStart + metricLines.length, footer);
      }
      lastChromeSig = chromeSig;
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
          layout: snap.poseLayout
        });
        frameOut += k.sequence;
        forceKittyPlace = false;
      } else if (snap.framePath) {
        const spriteLines = halfblock.renderFrame(snap.framePath, cols, spriteRows, snap.poseLayout);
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

    const preloadSeq = nextPreloadSequence(snap);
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
  stdout.write('\x1b[?1049h\x1b[?25l\x1b[2J');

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

  stdin.on('data', chunk => {
    // Dispatch incrementally so mode-changing keys affect subsequent bytes in the same read.
    const bytes = Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk);
    for (let i = 0; i < bytes.length; i++) {
      let end = i + 1;
      if (bytes[i] === 0x1b && !inputParser.pendingLength && i + 1 < bytes.length && [0x5b, 0x4f, 0x5f, 0x5d, 0x61, 0x41].includes(bytes[i + 1])) end++;
      const part = bytes.subarray(i, end);
      i = end - 1;
      dispatchInput(part);
    }
  });

  /** @param {Buffer} chunk */
  function dispatchInput(chunk) {
    if (nameEdit.active) {
      const { textEvents, kittyErrors } = inputParser.feedText(chunk);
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
      const { pickerEvents, kittyErrors } = inputParser.feedPicker(chunk, posePicker.mode);
      handleKittyErrors(kittyErrors);
      for (const event of pickerEvents) {
        if (event.type === 'quit') { cleanup(); process.exit(0); }
        const rows = computeLayout(stdout.columns || 40, stdout.rows || 24).spriteRows;
        const result = applyPosePickerEvent(posePicker, event, getPickerItems(), getPickerListRows(rows));
        if (result.result === 'confirm' && result.selection) {
          engine.selectPose(result.selection.kind === 'auto' ? null : result.selection.id, { mode: result.selection.mode }, Date.now());
        }
        if (result.result !== 'none') closePosePicker(posePicker);
      }
      if (pickerEvents.length || kittyErrors.length) render();
      return;
    }

    const { actions, kittyErrors } = inputParser.feed(chunk);
    handleKittyErrors(kittyErrors);
    for (const action of actions) {
      if (action === 'quit') {
        cleanup();
        process.exit(0);
      }
      if (action === 'open_pose_picker') {
        if (engine.tick().showHelp) engine.handleAction('toggle_help', Date.now());
        const config = engine.config;
        openPosePicker(posePicker, getPickerItems(), { pinnedId: config.pinned, autoMode: config.autoMode });
        continue;
      }
      if (action === 'edit_name') {
        if (lastHelp) {
          engine.handleAction('toggle_help', Date.now());
        }
        nameEdit.active = true;
        nameEdit.draft = engine.config.playerName || '';
        continue;
      }
      engine.handleAction(action, Date.now());
    }
    if (actions.length || kittyErrors.length) {
      renderFn = render;
  render();
    }
  }

  stdout.on('resize', () => {
    clearSpriteTextRows = true;
    forceKittyPlace = true;
    lastSpriteSig = '';
    scheduleResizeSettle();
    renderFn = render;
  render();
  });

  process.on('SIGINT', () => {
    cleanup();
    process.exit(0);
  });
  process.on('SIGTERM', () => {
    cleanup();
    process.exit(0);
  });
  process.on('exit', cleanup);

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
