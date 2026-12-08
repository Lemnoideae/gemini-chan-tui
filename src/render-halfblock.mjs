import { readFileSync } from 'node:fs';
import { decodePng } from './png.mjs';
import { computeSpritePlacement, normalizeScale } from './sprite-geometry.mjs';

const ALPHA_THRESHOLD = 40;
const MAX_PNG_CACHE = 160;
const MAX_FRAME_CACHE = 640;

/**
 * Compute premultiplied-alpha average RGBA over `[x0, x1) x [y0, y1)`.
 * @param {import('./types.d.ts').DecodedPng} png
 * @param {number} x0
 * @param {number} y0
 * @param {number} x1
 * @param {number} y1
 * @returns {{ r: number; g: number; b: number; a: number }}
 */
function sampleBoxPremul(png, x0, y0, x1, y1) {
  const { width, height, data } = png;
  const sx0 = Math.max(0, Math.floor(x0));
  const sy0 = Math.max(0, Math.floor(y0));
  const sx1 = Math.min(width, Math.max(sx0 + 1, Math.ceil(x1)));
  const sy1 = Math.min(height, Math.max(sy0 + 1, Math.ceil(y1)));

  let sumR = 0;
  let sumG = 0;
  let sumB = 0;
  let sumA = 0;
  let count = 0;

  for (let py = sy0; py < sy1; py++) {
    const rowOff = py * width * 4;
    for (let px = sx0; px < sx1; px++) {
      const idx = rowOff + px * 4;
      const a = data[idx + 3];
      sumR += data[idx] * a;
      sumG += data[idx + 1] * a;
      sumB += data[idx + 2] * a;
      sumA += a;
      count++;
    }
  }

  if (!count || !sumA) {
    return { r: 0, g: 0, b: 0, a: 0 };
  }

  return {
    r: Math.min(255, Math.round(sumR / sumA)),
    g: Math.min(255, Math.round(sumG / sumA)),
    b: Math.min(255, Math.round(sumB / sumA)),
    a: Math.round(sumA / count)
  };
}

/**
 * Render an RGBA PNG object into exact `rows` lines of `cols` visible columns
 * using Unicode half-blocks (`▀` / `▄`) and 24-bit Truecolor ANSI escapes.
 * @param {import('./types.d.ts').DecodedPng} png
 * @param {number} cols
 * @param {number} rows
 * @param {import('./types.d.ts').PoseLayout | null} [layout=null]
 * @returns {string[]}
 */
export function renderHalfblock(png, cols, rows, layout = null) {
  const targetCols = Math.max(1, Math.floor(cols));
  const targetRows = Math.max(1, Math.floor(rows));
  const targetPxW = targetCols;
  const targetPxH = targetRows * 2;

  const clipRightRatio = Math.max(0, Math.min(0.8, Number(layout?.clipRightRatio) || 0));
  const srcWidth = Math.max(1, Number(layout?.srcWidth) || png.width);
  const srcHeight = Math.max(1, Number(layout?.srcHeight) || png.height);
  const placement = computeSpritePlacement({
    row: 0, col: 0, availCols: targetCols, availRows: targetRows,
    srcWidth, srcHeight, clipRightRatio,
    align: layout?.align === 'right' ? 'right' : 'center',
    scale: normalizeScale(layout?.scale), fixedScale: Boolean(layout?.fixedScale), anchor: layout?.anchor ?? null
  });
  const offsetX = placement.leftCol;
  const offsetY = placement.topRow * 2;
  const visibleW = placement.imgCols;
  const visibleH = placement.imgRows * 2;
  if (visibleW <= 0 || visibleH <= 0) return Array(targetRows).fill(' '.repeat(targetCols));
  const sampleX = png.width * placement.srcX / srcWidth;
  const sampleWidth = png.width * placement.srcW / srcWidth;
  const sampleY = png.height * placement.srcY / srcHeight;
  const sampleHeight = png.height * placement.srcH / srcHeight;

  // Sample onto visible sprite region first, then place into targetCols x targetPxH.
  const grid = new Array(targetPxH);
  for (let py = 0; py < targetPxH; py++) {
    const rowArr = new Array(targetPxW);
    for (let px = 0; px < targetPxW; px++) {
      const gx = px - offsetX;
      const gy = py - offsetY;
      if (gx < 0 || gx >= visibleW || gy < 0 || gy >= visibleH) {
        rowArr[px] = { r: 0, g: 0, b: 0, a: 0 };
        continue;
      }
      const x0 = sampleX + (gx / visibleW) * sampleWidth;
      const x1 = sampleX + ((gx + 1) / visibleW) * sampleWidth;
      const y0 = sampleY + (gy / visibleH) * sampleHeight;
      const y1 = sampleY + ((gy + 1) / visibleH) * sampleHeight;
      rowArr[px] = sampleBoxPremul(png, x0, y0, x1, y1);
    }
    grid[py] = rowArr;
  }

  const lines = [];
  for (let row = 0; row < targetRows; row++) {
    const topRow = grid[row * 2];
    const botRow = grid[row * 2 + 1];
    let out = '';
    for (let col = 0; col < targetCols; col++) {
      const top = topRow[col];
      const bot = botRow[col];
      const topOn = top.a >= ALPHA_THRESHOLD;
      const botOn = bot.a >= ALPHA_THRESHOLD;

      if (!topOn && !botOn) {
        out += '\x1b[0m ';
      } else if (topOn && !botOn) {
        out += `\x1b[49m\x1b[38;2;${top.r};${top.g};${top.b}m▀`;
      } else if (!topOn && botOn) {
        out += `\x1b[49m\x1b[38;2;${bot.r};${bot.g};${bot.b}m▄`;
      } else {
        out += `\x1b[38;2;${top.r};${top.g};${top.b};48;2;${bot.r};${bot.g};${bot.b}m▀`;
      }
    }
    out += '\x1b[0m';
    lines.push(out);
  }

  return lines;
}

/**
 * Create a bounded cached renderer for half-block frames read from disk.
 * @returns {import('./types.d.ts').HalfblockRenderer}
 */
export function createHalfblockRenderer() {
  /** @type {Map<string, import('./types.d.ts').DecodedPng>} */
  const pngCache = new Map();
  /** @type {Map<string, string[]>} */
  const frameCache = new Map();

  /**
   * @param {string} framePath
   * @returns {import('./types.d.ts').DecodedPng}
   */
  function getPng(framePath) {
    const cached = pngCache.get(framePath);
    if (cached) {
      pngCache.delete(framePath);
      pngCache.set(framePath, cached);
      return cached;
    }
    const decoded = decodePng(readFileSync(framePath));
    pngCache.set(framePath, decoded);
    if (pngCache.size > MAX_PNG_CACHE) {
      const oldest = pngCache.keys().next().value;
      if (oldest !== undefined) pngCache.delete(oldest);
    }
    return decoded;
  }

  return {
    renderFrame(framePath, cols, rows, layout = null) {
      const align = layout?.align === 'right' ? 'right' : 'center';
      const clipRightRatio = Math.max(0, Math.min(0.8, Number(layout?.clipRightRatio) || 0));
      const anchorKey = layout?.anchor ? `${layout.anchor.col},${layout.anchor.row}` : '';
      const key = `${framePath}:${cols}x${rows}:${align}:${clipRightRatio}:${normalizeScale(layout?.scale)}:${Boolean(layout?.fixedScale)}:${layout?.srcWidth ?? ''}:${layout?.srcHeight ?? ''}:${anchorKey}`;
      const cached = frameCache.get(key);
      if (cached) {
        frameCache.delete(key);
        frameCache.set(key, cached);
        return cached;
      }
      const png = getPng(framePath);
      const lines = renderHalfblock(png, cols, rows, layout);
      frameCache.set(key, lines);
      if (frameCache.size > MAX_FRAME_CACHE) {
        const oldest = frameCache.keys().next().value;
        if (oldest !== undefined) frameCache.delete(oldest);
      }
      return lines;
    },
    clearCache() {
      pngCache.clear();
      frameCache.clear();
    }
  };
}
