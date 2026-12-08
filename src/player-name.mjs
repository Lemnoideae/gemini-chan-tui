import { graphemeWidth, splitGraphemes, stripAnsi } from './text.mjs';

export const MAX_PLAYER_NAME_WIDTH = 16;

const CONTROL_CHARS_RE = /[\x00-\x1f\x7f-\x9f]/g;
/** @type {Record<string, [string, string]>} */
const JOSA_PAIRS = {
  '아/야': ['아', '야'],
  '은/는': ['은', '는'],
  '이/가': ['이', '가'],
  '을/를': ['을', '를'],
  '과/와': ['과', '와'],
  '이랑/랑': ['이랑', '랑'],
  '이야/야': ['이야', '야'],
  '이는/는': ['이는', '는'],
  '이가/가': ['이가', '가'],
  '이를/를': ['이를', '를']
};

/**
 * Strip escapes/control characters and bound a player name to bubble-safe width.
 * @param {unknown} raw
 * @param {{ trim?: boolean }} [options]
 * @returns {string}
 */
export function sanitizePlayerName(raw, { trim = true } = {}) {
  const plain = stripAnsi(String(raw ?? ''))
    .replace(CONTROL_CHARS_RE, '')
    .replace(/\s+/g, ' ');
  const normalized = trim ? plain.trim() : plain.replace(/^\s+/, '');
  if (!normalized) return '';

  let out = '';
  let width = 0;
  for (const grapheme of splitGraphemes(normalized)) {
    const w = graphemeWidth(grapheme);
    if (width + w > MAX_PLAYER_NAME_WIDTH) break;
    out += grapheme;
    width += w;
  }
  return trim ? out.trim() : out;
}

/**
 * Determine whether a Korean/Latin/numeric name ends with a final consonant sound (받침).
 * @param {unknown} word
 * @returns {boolean}
 */
export function hasBatchim(word) {
  const chars = Array.from(String(word ?? '').trim());
  for (let i = chars.length - 1; i >= 0; i--) {
    const ch = chars[i];
    const cp = ch.codePointAt(0);
    if (cp === undefined) continue;
    if (cp >= 0xac00 && cp <= 0xd7a3) {
      return (cp - 0xac00) % 28 !== 0;
    }
    if (ch >= '0' && ch <= '9') {
      // Korean readings: 0(영),1(일),3(삼),6(육),7(칠),8(팔) have batchim; 2,4,5,9 do not.
      return '013678'.includes(ch);
    }
    if ((ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z')) {
      return 'lmn'.includes(ch.toLowerCase());
    }
  }
  return false;
}

/**
 * Append the phonologically matching Korean particle pair (`with/without`) to `name`.
 * @param {string} name
 * @param {string} spec
 * @returns {string}
 */
export function resolveKoreanJosa(name, spec) {
  if (!name) return '';
  let pair = JOSA_PAIRS[spec];
  if (!pair && typeof spec === 'string' && spec.includes('/')) {
    const [withB = '', withoutB = ''] = spec.split('/');
    pair = [withB, withoutB];
  }
  if (!pair) return name;
  return `${name}${hasBatchim(name) ? pair[0] : pair[1]}`;
}

/**
 * Resolve `{?name:...|...}` conditional template blocks.
 * @param {string} text
 * @param {boolean} hasName
 * @returns {string}
 */
function resolveConditionalNameBlocks(text, hasName) {
  const marker = '{?name:';
  let current = text;

  for (let pass = 0; pass < 5; pass++) {
    if (!current.includes(marker)) break;
    let out = '';
    let i = 0;
    let changed = false;

    while (i < current.length) {
      const start = current.indexOf(marker, i);
      if (start === -1) {
        out += current.slice(i);
        break;
      }
      out += current.slice(i, start);
      let pos = start + marker.length;
      let depth = 0;
      let pipeIdx = -1;
      let endIdx = -1;

      while (pos < current.length) {
        const ch = current[pos];
        if (ch === '{') {
          depth++;
        } else if (ch === '}') {
          if (depth === 0) {
            endIdx = pos;
            break;
          }
          depth--;
        } else if (ch === '|' && depth === 0 && pipeIdx === -1) {
          pipeIdx = pos;
        }
        pos++;
      }

      if (endIdx === -1) {
        out += current.slice(start);
        break;
      }

      const bodyStart = start + marker.length;
      const namedPart = pipeIdx === -1 ? current.slice(bodyStart, endIdx) : current.slice(bodyStart, pipeIdx);
      const unnamedPart = pipeIdx === -1 ? '' : current.slice(pipeIdx + 1, endIdx);
      out += hasName ? namedPart : unnamedPart;
      i = endIdx + 1;
      changed = true;
    }

    current = out;
    if (!changed) break;
  }

  return current;
}

/**
 * Interpolate `{?name:...|...}` and `{name[:josa]}` placeholders into natural Korean text.
 * @param {unknown} template
 * @param {unknown} [rawPlayerName='']
 * @returns {string}
 */
export function formatPlayerDialogue(template, rawPlayerName = '') {
  const rawText = String(template ?? '');
  if (!rawText) return '';

  const name = sanitizePlayerName(rawPlayerName);
  const resolvedConditionals = resolveConditionalNameBlocks(rawText, Boolean(name));
  const resolvedNames = resolvedConditionals.replace(/\{name(?::([^}]+))?\}/g, (_match, spec) => {
    if (!name) return '';
    return spec ? resolveKoreanJosa(name, spec) : name;
  });

  return resolvedNames.replace(/ {2,}/g, ' ').trim();
}
