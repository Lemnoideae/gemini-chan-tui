import { spawn } from 'node:child_process';
import { graphemeWidth, splitGraphemes } from './text.mjs';

/** @param {number} value */
function column(value) { return Math.max(1, Math.trunc(Number(value) || 1)); }

/** @param {number} startCol @param {number} startRow @param {number} endCol @param {number} endRow @returns {import('./types.d.ts').SelectionRange} */
export function normalizeSelection(startCol, startRow, endCol, endRow) {
  startCol = column(startCol); startRow = column(startRow);
  endCol = column(endCol); endRow = column(endRow);
  if (startRow > endRow || (startRow === endRow && startCol > endCol)) {
    [startCol, endCol] = [endCol, startCol];
    [startRow, endRow] = [endRow, startRow];
  }
  return { startCol, startRow, endCol, endRow };
}

/** @param {string} text */
function graphemeColumns(text) {
  let col = 1;
  return splitGraphemes(text).map(grapheme => {
    const width = graphemeWidth(grapheme);
    const start = width > 0 ? col : Math.max(1, col - 1);
    const end = width > 0 ? col + width - 1 : start;
    col += width;
    return { grapheme, start, end };
  });
}

/** @param {Map<number, string>} rowTextMap @param {import('./types.d.ts').SelectionRange} selection @returns {string} */
export function extractSelectedText(rowTextMap, selection) {
  const range = normalizeSelection(selection.startCol, selection.startRow, selection.endCol, selection.endRow);
  /** @type {string[]} */
  const lines = [];
  // Iterate recorded rows only: gaps can be very large and never contribute text.
  const rows = [...rowTextMap.keys()].filter(row => row >= range.startRow && row <= range.endRow).sort((a, b) => a - b);
  for (const row of rows) {
    const start = row === range.startRow ? range.startCol : 1;
    const end = row === range.endRow ? range.endCol : Infinity;
    const line = graphemeColumns(rowTextMap.get(row) ?? '').filter(g => g.end >= start && g.start <= end).map(g => g.grapheme).join('');
    lines.push(line.replace(/[ \t]+$/, ''));
  }
  return lines.join('\n');
}

/** @param {string} plainText @param {number} startCol @param {number} endCol @returns {string} */
export function highlightRowLine(plainText, startCol, endCol) {
  startCol = column(startCol); endCol = column(endCol);
  if (startCol > endCol) [startCol, endCol] = [endCol, startCol];
  let before = ''; let selected = ''; let after = '';
  for (const g of graphemeColumns(plainText)) {
    if (g.end < startCol) before += g.grapheme;
    else if (g.start > endCol) after += g.grapheme;
    else selected += g.grapheme;
  }
  return selected ? `${before}\x1b[7m${selected}\x1b[27m${after}` : plainText;
}

/** @param {string | null | undefined} text @param {number} [maxBytes] @returns {string} */
export function buildOsc52Sequence(text, maxBytes = 8192) {
  const buf = Buffer.from(String(text ?? ''), 'utf8');
  let cut = Math.min(buf.length, Math.max(0, Math.trunc(maxBytes) || 0));
  while (cut > 0 && cut < buf.length && (buf[cut] & 0xc0) === 0x80) cut--;
  return `\x1b]52;c;${buf.subarray(0, cut).toString('base64')}\x07`;
}

/** @param {string} text @param {{ stdout?: Pick<NodeJS.WriteStream, 'write'>; env?: NodeJS.ProcessEnv; spawnImpl?: typeof spawn }} [options] @returns {boolean} */
export function copyToClipboard(text, { stdout = process.stdout, env = process.env, spawnImpl = spawn } = {}) {
  if (typeof text !== 'string' || text.length === 0) return false;
  try { stdout?.write?.(buildOsc52Sequence(text)); } catch {}
  if (env?.WAYLAND_DISPLAY) {
    try {
      const child = spawnImpl('wl-copy', [], { stdio: ['pipe', 'ignore', 'ignore'] });
      const timer = setTimeout(() => { try { child.kill?.(); } catch {} }, 1000);
      timer.unref?.();
      const clear = () => clearTimeout(timer);
      child.on('error', clear);
      child.on('exit', clear);
      child.on('close', clear);
      child.stdin?.on('error', () => {});
      child.stdin?.end(text);
    } catch {}
  }
  return true;
}
