const ANSI_RE = /\x1b(?:\[[0-9;?]*[ -/]*[@-~]|_[\s\S]*?\x1b\\|\][\s\S]*?(?:\x07|\x1b\\))/g;
const EMOJI_PRESENTATION_RE = /^\p{Emoji_Presentation}$/u;
const EMOJI_RE = /\p{Emoji}/u;
const REGIONAL_PAIR_RE = /^[\u{1F1E6}-\u{1F1FF}]{2}$/u;
const KEYCAP_RE = /^[0-9#*]\uFE0F?\u20E3$/u;
const GRAPHEME_SEGMENTER = new Intl.Segmenter('en', { granularity: 'grapheme' });

/**
 * Strip ANSI CSI, APC, and OSC escape sequences from a string.
 * @param {unknown} str
 * @returns {string}
 */
export function stripAnsi(str) {
  return String(str ?? '').replace(ANSI_RE, '');
}

/**
 * Split a string into user-perceived grapheme clusters.
 * @param {unknown} str
 * @returns {string[]}
 */
export function splitGraphemes(str) {
  return Array.from(GRAPHEME_SEGMENTER.segment(String(str ?? '')), s => s.segment);
}

/**
 * Return true if a code point occupies two terminal columns.
 * @param {number} cp
 * @returns {boolean}
 */
function isWideCodePoint(cp) {
  return (
    cp >= 0x1100 && (
      cp <= 0x115f ||
      cp === 0x2329 || cp === 0x232a ||
      (cp >= 0x2e80 && cp <= 0x303e) ||
      (cp >= 0x3040 && cp <= 0x3247) ||
      (cp >= 0x3250 && cp <= 0x4dbf) ||
      (cp >= 0x4e00 && cp <= 0xa4cf) ||
      (cp >= 0xa960 && cp <= 0xa97f) ||
      (cp >= 0xac00 && cp <= 0xd7a3) ||
      (cp >= 0xf900 && cp <= 0xfaff) ||
      (cp >= 0xfe10 && cp <= 0xfe19) ||
      (cp >= 0xfe30 && cp <= 0xfe6f) ||
      (cp >= 0xff01 && cp <= 0xff60) ||
      (cp >= 0xffe0 && cp <= 0xffe6) ||
      (cp >= 0x1f300 && cp <= 0x1faff) ||
      (cp >= 0x20000 && cp <= 0x3fffd)
    )
  );
}

/**
 * Return terminal display width of a single Unicode code point.
 * @param {string} ch
 * @returns {number}
 */
export function charWidth(ch) {
  if (!ch) return 0;
  const cp = ch.codePointAt(0);
  if (cp === undefined || cp < 32 || (cp >= 0x7f && cp < 0xa0)) return 0;
  if (cp === 0xfe0f || cp === 0xfe0e || cp === 0x200d) return 0;
  if ((cp >= 0x0300 && cp <= 0x036f) || (cp >= 0x1ab0 && cp <= 0x1aff) || (cp >= 0x20d0 && cp <= 0x20ff)) {
    return 0;
  }
  return (isWideCodePoint(cp) || EMOJI_PRESENTATION_RE.test(ch)) ? 2 : 1;
}

/**
 * Return terminal display width of a single grapheme cluster.
 * @param {string} segment
 * @returns {number}
 */
export function graphemeWidth(segment) {
  if (!segment) return 0;
  const codePoints = Array.from(segment);
  if (codePoints.length === 1) {
    return charWidth(codePoints[0]);
  }
  if ((segment.includes('\uFE0F') || segment.includes('\u200D')) && EMOJI_RE.test(segment)) {
    return 2;
  }
  if (REGIONAL_PAIR_RE.test(segment) || KEYCAP_RE.test(segment)) {
    return 2;
  }
  let width = 0;
  for (const ch of codePoints) {
    width += charWidth(ch);
  }
  return EMOJI_RE.test(segment) ? Math.min(2, width) : width;
}

/**
 * Compute visible terminal column width ignoring ANSI escapes.
 * @param {unknown} str
 * @returns {number}
 */
export function displayWidth(str) {
  const clean = stripAnsi(str);
  let width = 0;
  for (const ch of splitGraphemes(clean)) {
    width += graphemeWidth(ch);
  }
  return width;
}

/**
 * Truncate plain text to at most `maxWidth` visible columns.
 * @param {unknown} str
 * @param {number} maxWidth
 * @returns {string}
 */
export function truncateDisplay(str, maxWidth) {
  if (maxWidth <= 0) return '';
  const clean = stripAnsi(str);
  if (displayWidth(clean) <= maxWidth) return clean;
  if (maxWidth === 1) return '…';

  let out = '';
  let width = 0;
  for (const ch of splitGraphemes(clean)) {
    const w = graphemeWidth(ch);
    if (width + w > maxWidth - 1) break;
    out += ch;
    width += w;
  }
  return out + '…';
}

/**
 * Pad plain or ANSI-styled text on the right to exact `targetWidth` visible columns.
 * @param {string} str
 * @param {number} targetWidth
 * @returns {string}
 */
export function padRight(str, targetWidth) {
  const w = displayWidth(str);
  if (w >= targetWidth) return str;
  return str + ' '.repeat(targetWidth - w);
}

/**
 * Wrap text into up to `maxLines` lines constrained to `maxWidth` visible columns.
 * @param {unknown} str
 * @param {number} maxWidth
 * @param {number} [maxLines=3]
 * @returns {string[]}
 */
export function wrapText(str, maxWidth, maxLines = 3) {
  const width = Math.max(4, Math.floor(maxWidth));
  const clean = String(str ?? '').replace(/\s+/g, ' ').trim();
  if (!clean) return [''];

  const lines = [];
  let current = '';
  let currentW = 0;

  // Tokenize by spaces while still splitting long CJK/no-space segments cleanly.
  const tokens = clean.split(/(\s+)/);
  for (const token of tokens) {
    if (!token) continue;
    if (/^\s+$/.test(token)) {
      if (current && currentW + 1 <= width) {
        current += ' ';
        currentW += 1;
      }
      continue;
    }

    const tokenW = displayWidth(token);
    if (currentW + tokenW <= width) {
      current += token;
      currentW += tokenW;
      continue;
    }

    if (tokenW <= width) {
      if (current.trimEnd()) {
        lines.push(current.trimEnd());
        if (lines.length >= maxLines) {
          current = '';
          currentW = 0;
          break;
        }
      }
      current = token;
      currentW = tokenW;
      continue;
    }

    // Long word / CJK sentence: break grapheme by grapheme.
    for (const ch of splitGraphemes(token)) {
      const cw = graphemeWidth(ch);
      if (currentW + cw > width && current) {
        lines.push(current.trimEnd());
        if (lines.length >= maxLines) {
          current = '';
          currentW = 0;
          break;
        }
        current = '';
        currentW = 0;
      }
      current += ch;
      currentW += cw;
    }
    if (lines.length >= maxLines) break;
  }

  if (lines.length < maxLines && current.trimEnd()) {
    lines.push(current.trimEnd());
  }

  if (lines.length > maxLines) {
    lines.length = maxLines;
  }

  // If truncated before consuming everything, mark the final line with an ellipsis.
  const consumedCompact = splitGraphemes(lines.join('').replace(/\s+/g, '')).length;
  const totalCompact = splitGraphemes(clean.replace(/\s+/g, '')).length;
  if (lines.length === maxLines && consumedCompact < totalCompact && !lines[maxLines - 1].endsWith('…')) {
    lines[maxLines - 1] = truncateDisplay(`${lines[maxLines - 1]}…`, width);
  }

  return lines.length ? lines : [''];
}
