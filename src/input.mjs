import { StringDecoder } from 'node:string_decoder';

/** @type {Map<string, import('./types.d.ts').TuiActionName>} */
const SINGLE_KEY_MAP = new Map([
  ['h', 'toggle_visibility'],
  ['H', 'toggle_visibility'],
  ['p', 'pet'],
  ['P', 'pet'],
  [' ', 'pet'],
  ['t', 'poke'],
  ['T', 'poke'],
  ['f', 'feed'],
  ['F', 'feed'],
  ['m', 'open_pose_picker'],
  ['M', 'open_pose_picker'],
  [']', 'pin_next'],
  ['[', 'pin_prev'],
  ['a', 'auto'],
  ['A', 'auto'],
  ['n', 'edit_name'],
  ['N', 'edit_name'],
  ['o', 'cycle_skin'],
  ['O', 'cycle_skin'],
  ['l', 'cycle_language'],
  ['L', 'cycle_language'],
  ['s', 'cycle_scale'],
  ['S', 'cycle_scale'],
  ['x', 'toggle_mouse'],
  ['X', 'toggle_mouse'],
  ['0', 'set_scale_auto'],
  ['1', 'set_scale_1x'],
  ['2', 'set_scale_2x'],
  ['3', 'set_scale_3x'],
  ['4', 'set_scale_4x'],
  ['5', 'set_scale_5x'],
  ['6', 'set_scale_6x'],
  ['b', 'toggle_bubbles'],
  ['B', 'toggle_bubbles'],
  ['u', 'cycle_quota_pool'],
  ['U', 'cycle_quota_pool'],
  ['g', 'refresh_quota'],
  ['G', 'refresh_quota'],
  ['w', 'cycle_toy'],
  ['W', 'cycle_toy'],
  ['e', 'play_toy'],
  ['E', 'play_toy'],
  ['?', 'toggle_help'],
  ['q', 'quit'],
  ['Q', 'quit'],
  ['\x03', 'quit']
]);

// Matches Kitty CSI-u Alt+A sequences:
// e.g. \x1b[97;3u, \x1b[65;3u, \x1b[97;3;97u, \x1b[65;3;65u, \x1b[97;11u, \x1b[65;11u
const KITTY_ALT_A_RE = /^\x1b\[(?:97|65);(?:3|11)(?:;(?:97|65))?u/;

// Kitty APC responses (\x1b_Gi=...,p=1;...\x1b\\), OSC (\x1b]...\x07 or \x1b\\), CSI (\x1b[...final), SS3 (\x1bO...)
const KITTY_APC_STATUS_RE = /^\x1b_G([^;\x1b\x07]*);([^\x1b\x07]*)(?:\x1b\\|\x07)/;
const KITTY_IMAGE_ID_RE = /(?:^|,)i=(\d+)(?:,|$)/;
const APC_RE = /^\x1b_[\s\S]*?(?:\x1b\\|\x07)/;
const OSC_RE = /^\x1b\][\s\S]*?(?:\x1b\\|\x07)/;
const CSI_RE = /^\x1b\[[0-9:;<=>?]*[\x20-\x2f]*[\x40-\x7e]/;
const INCOMPLETE_CSI_RE = /^\x1b\[[0-9:;<=>?\x20-\x2f]*$/;
const SS3_RE = /^\x1bO[\x40-\x7e]/;
const MAX_PENDING_BYTES = 4096;

/** @param {string} rest @returns {{ consumed: number; event: import('./types.d.ts').MouseInputEvent | null } | null} */
function parseSgrMouse(rest) {
  const m = rest.match(/^\x1b\[<(\d+);(\d+);(\d+)([Mm])/);
  if (!m) return null;
  const code = Number(m[1]);
  const buttonCode = code & 3;
  /** @type {import('./types.d.ts').MouseButton | null} */
  let button = null;
  /** @type {import('./types.d.ts').MouseEventKind} */
  let kind = m[4] === 'M' ? 'press' : 'release';
  if (code & 32) {
    if (m[4] === 'M' && !(code & 64) && buttonCode < 3) {
      button = /** @type {const} */ (['left', 'middle', 'right'])[buttonCode];
      kind = 'drag';
    }
  } else {
    if (code & 64) {
      if (m[4] === 'M' && buttonCode < 2) {
        button = buttonCode === 0 ? 'wheel_up' : 'wheel_down';
        kind = 'wheel';
      }
    } else {
      button = /** @type {const} */ (['left', 'middle', 'right'])[buttonCode] || null;
    }
  }
  return { consumed: m[0].length, event: button ? {
    type: 'mouse', button, kind, col: Number(m[2]), row: Number(m[3]),
    shift: Boolean(code & 4), alt: Boolean(code & 8), ctrl: Boolean(code & 16)
  } : null };
}

/**
 * Consume APC/OSC/CSI/SS3 escape sequences while extracting Kitty APC errors.
 * Returns null if `rest` is not a recognized structured escape prefix.
 * @param {string} rest
 * @param {{ allowPending: boolean; kittyErrors: import('./types.d.ts').KittyErrorEvent[]; mouseEvents?: import('./types.d.ts').MouseInputEvent[] }} options
 * @returns {{ consumed: number; pending: string } | null}
 */
function consumeStructuredEscape(rest, { allowPending, kittyErrors, mouseEvents }) {
  if (rest.startsWith('\x1b_')) {
    const kittyStatus = rest.match(KITTY_APC_STATUS_RE);
    if (kittyStatus) {
      const meta = kittyStatus[1] || '';
      const idMatch = meta.match(KITTY_IMAGE_ID_RE);
      const imageId = idMatch ? Number(idMatch[1]) : null;
      const message = kittyStatus[2] || '';
      if (message && message !== 'OK') {
        kittyErrors.push({ imageId, message });
      }
      return { consumed: kittyStatus[0].length, pending: '' };
    }
    const apc = rest.match(APC_RE);
    if (apc) {
      return { consumed: apc[0].length, pending: '' };
    }
    if (allowPending && rest.length < MAX_PENDING_BYTES) {
      return { consumed: 0, pending: rest };
    }
    return { consumed: rest.length, pending: '' };
  }

  if (rest.startsWith('\x1b]')) {
    const osc = rest.match(OSC_RE);
    if (osc) {
      return { consumed: osc[0].length, pending: '' };
    }
    if (allowPending && rest.length < MAX_PENDING_BYTES) {
      return { consumed: 0, pending: rest };
    }
    return { consumed: rest.length, pending: '' };
  }

  if (rest.startsWith('\x1b[')) {
    const mouse = parseSgrMouse(rest);
    if (mouse) {
      if (mouse.event) mouseEvents?.push(mouse.event);
      return { consumed: mouse.consumed, pending: '' };
    }
    const csi = rest.match(CSI_RE);
    if (csi) {
      return { consumed: csi[0].length, pending: '' };
    }
    if (allowPending && INCOMPLETE_CSI_RE.test(rest) && rest.length < 256) {
      return { consumed: 0, pending: rest };
    }
    return { consumed: 2, pending: '' };
  }

  if (rest.startsWith('\x1bO')) {
    const ss3 = rest.match(SS3_RE);
    if (ss3) {
      return { consumed: ss3[0].length, pending: '' };
    }
    if (allowPending && rest.length === 2) {
      return { consumed: 0, pending: rest };
    }
    return { consumed: 2, pending: '' };
  }

  return null;
}

/**
 * @param {string} input
 * @param {{ allowPending?: boolean }} [options]
 * @returns {{ actions: import('./types.d.ts').TuiActionName[]; mouseEvents: import('./types.d.ts').MouseInputEvent[]; kittyErrors: import('./types.d.ts').KittyErrorEvent[]; pending: string }}
 */
function parseInputBuffer(input, { allowPending = false } = {}) {
  /** @type {import('./types.d.ts').TuiActionName[]} */
  const actions = [];
  /** @type {import('./types.d.ts').MouseInputEvent[]} */
  const mouseEvents = [];
  /** @type {import('./types.d.ts').KittyErrorEvent[]} */
  const kittyErrors = [];
  let pending = '';
  let i = 0;

  while (i < input.length) {
    const rest = input.slice(i);

    if (rest.startsWith('\x1ba') || rest.startsWith('\x1bA')) {
      actions.push('toggle_renderer');
      i += 2;
      continue;
    }

    const kittyAltA = rest.match(KITTY_ALT_A_RE);
    if (kittyAltA) {
      actions.push('toggle_renderer');
      i += kittyAltA[0].length;
      continue;
    }

    const structured = consumeStructuredEscape(rest, { allowPending, kittyErrors, mouseEvents });
    if (structured) {
      if (structured.pending) {
        pending = structured.pending;
        break;
      }
      i += structured.consumed;
      continue;
    }

    if (rest[0] === '\x1b') {
      if (allowPending && rest.length === 1) {
        pending = rest;
        break;
      }
      // Bare Escape or unknown 2-byte ESC sequence: consume safely.
      i += rest.length >= 2 && rest[1] !== '\x1b' ? 2 : 1;
      continue;
    }

    const mapped = SINGLE_KEY_MAP.get(rest[0]);
    if (mapped) {
      actions.push(mapped);
    }
    i += 1;
  }

  return { actions, mouseEvents, kittyErrors, pending };
}

/**
 * @param {string} input
 * @param {{ allowPending?: boolean }} [options]
 * @returns {{ textEvents: import('./types.d.ts').TextEditEvent[]; kittyErrors: import('./types.d.ts').KittyErrorEvent[]; pending: string }}
 */
function parseTextBuffer(input, { allowPending = false } = {}) {
  /** @type {import('./types.d.ts').TextEditEvent[]} */
  const textEvents = [];
  /** @type {import('./types.d.ts').KittyErrorEvent[]} */
  const kittyErrors = [];
  let pending = '';
  let i = 0;

  while (i < input.length) {
    const rest = input.slice(i);

    if (rest[0] === '\x1b') {
      const structured = consumeStructuredEscape(rest, { allowPending, kittyErrors });
      if (structured) {
        if (structured.pending) {
          pending = structured.pending;
          break;
        }
        i += structured.consumed;
        continue;
      }
      textEvents.push({ type: 'cancel' });
      i += 1;
      continue;
    }

    const ch = rest[0];
    if (ch === '\x03') {
      textEvents.push({ type: 'quit' });
      i += 1;
      continue;
    }
    if (ch === '\r' || ch === '\n') {
      textEvents.push({ type: 'confirm' });
      i += ch === '\r' && rest[1] === '\n' ? 2 : 1;
      continue;
    }
    if (ch === '\x7f' || ch === '\x08') {
      textEvents.push({ type: 'backspace' });
      i += 1;
      continue;
    }
    if (ch === '\x15') {
      textEvents.push({ type: 'clear' });
      i += 1;
      continue;
    }

    const code = ch.charCodeAt(0);
    if (code < 0x20) {
      i += 1;
      continue;
    }

    let end = i + 1;
    while (end < input.length) {
      const nextCode = input.charCodeAt(end);
      if (nextCode < 0x20 || nextCode === 0x7f) break;
      end++;
    }
    textEvents.push({ type: 'insert', text: input.slice(i, end) });
    i = end;
  }

  return { textEvents, kittyErrors, pending };
}

/** @type {Record<string, import('./types.d.ts').PosePickerEvent>} */
const PICKER_NORMAL_KEYS = {
  h: { type: 'move', dir: 'left' }, j: { type: 'move', dir: 'down' },
  k: { type: 'move', dir: 'up' }, l: { type: 'move', dir: 'right' },
  i: { type: 'enter_insert', position: 'before' }, a: { type: 'enter_insert', position: 'after' },
  I: { type: 'enter_insert', position: 'start' }, A: { type: 'enter_insert', position: 'end' },
  '/': { type: 'enter_insert', position: 'end' },
  g: { type: 'jump', target: 'top' }, G: { type: 'jump', target: 'bottom' },
  ' ': { type: 'toggle_oneshot_mode' }, q: { type: 'escape' },
  m: { type: 'escape' }, M: { type: 'escape' }
};

/** @type {Record<string, 'up' | 'down' | 'left' | 'right'>} */
const PICKER_DIRECTIONS = { A: 'up', B: 'down', C: 'right', D: 'left' };

/**
 * @param {string} input
 * @param {import('./types.d.ts').PosePickerMode} [mode]
 * @param {{ allowPending?: boolean }} [options]
 * @returns {{ pickerEvents: import('./types.d.ts').PosePickerEvent[]; mouseEvents: import('./types.d.ts').MouseInputEvent[]; kittyErrors: import('./types.d.ts').KittyErrorEvent[]; pending: string }}
 */
function parsePickerBuffer(input, mode = 'normal', { allowPending = false } = {}) {
  /** @type {import('./types.d.ts').PosePickerEvent[]} */
  const pickerEvents = [];
  /** @type {import('./types.d.ts').MouseInputEvent[]} */
  const mouseEvents = [];
  /** @type {import('./types.d.ts').KittyErrorEvent[]} */
  const kittyErrors = [];
  let pending = '';
  let i = 0;
  while (i < input.length) {
    const rest = input.slice(i);
    if (rest[0] === '\x1b') {
      const arrow = rest.match(/^\x1b(?:\[(?:1;[0-9:]+)?|O)([A-D])/);
      if (arrow) {
        const dir = PICKER_DIRECTIONS[arrow[1]];
        if (mode === 'insert' && (dir === 'left' || dir === 'right')) pickerEvents.push({ type: 'cursor', dir });
        else pickerEvents.push({ type: 'move', dir });
        i += arrow[0].length;
        continue;
      }
      const nav = rest.match(/^\x1b(?:\[([HF])|O([HF])|\[([13456])~)/);
      if (nav) {
        const key = nav[1] || nav[2] || nav[3];
        if (key === '3') pickerEvents.push({ type: 'delete' });
        else if (key === '5' || key === '6') pickerEvents.push({ type: 'page', dir: key === '5' ? 'up' : 'down' });
        else if (mode === 'normal') pickerEvents.push({ type: 'jump', target: key === 'H' || key === '1' ? 'top' : 'bottom' });
        i += nav[0].length;
        continue;
      }
      const csiU = rest.match(/^\x1b\[(27|13|127|9)(?:;[0-9:]+)?u/);
      if (csiU) {
        if (csiU[1] === '27') pickerEvents.push({ type: 'escape' });
        else if (csiU[1] === '13') pickerEvents.push({ type: 'confirm' });
        else if (csiU[1] === '9') pickerEvents.push({ type: 'toggle_oneshot_mode' });
        else pickerEvents.push({ type: mode === 'normal' ? 'clear_query' : 'backspace' });
        i += csiU[0].length;
        continue;
      }
      if (rest.startsWith('\x1ba') || rest.startsWith('\x1bA')) {
        i += 2;
        continue;
      }
      const structured = consumeStructuredEscape(rest, { allowPending, kittyErrors, mouseEvents });
      if (structured) {
        if (structured.pending) { pending = structured.pending; break; }
        i += structured.consumed;
        continue;
      }
      pickerEvents.push({ type: 'escape' });
      i++;
      continue;
    }
    const ch = rest[0];
    if (ch === '\x03') pickerEvents.push({ type: 'quit' });
    else if (ch === '\r' || ch === '\n') {
      pickerEvents.push({ type: 'confirm' });
      if (ch === '\r' && rest[1] === '\n') i++;
    } else if (ch === '\t') pickerEvents.push({ type: 'toggle_oneshot_mode' });
    else if (ch === '\x15') pickerEvents.push({ type: 'clear_query' });
    else if (ch === '\x7f' || ch === '\x08') pickerEvents.push({ type: mode === 'normal' ? 'clear_query' : 'backspace' });
    else if (mode === 'normal') {
      const event = PICKER_NORMAL_KEYS[ch];
      if (event) pickerEvents.push(event);
    } else if (ch.charCodeAt(0) >= 0x20) {
      let end = i + 1;
      while (end < input.length && input.charCodeAt(end) >= 0x20 && input.charCodeAt(end) !== 0x7f) end++;
      pickerEvents.push({ type: 'insert', text: input.slice(i, end) });
      i = end;
      continue;
    }
    i++;
  }
  return { pickerEvents, mouseEvents, kittyErrors, pending };
}

/**
 * Parse a complete picker input chunk without retaining a pending buffer.
 * @param {Buffer | string} chunk
 * @param {import('./types.d.ts').PosePickerMode} [mode]
 * @returns {{ pickerEvents: import('./types.d.ts').PosePickerEvent[]; mouseEvents: import('./types.d.ts').MouseInputEvent[]; kittyErrors: import('./types.d.ts').KittyErrorEvent[] }}
 */
export function parsePickerInput(chunk, mode = 'normal') {
  const input = Buffer.isBuffer(chunk) ? chunk.toString('utf8') : String(chunk ?? '');
  const { pickerEvents, mouseEvents, kittyErrors } = parsePickerBuffer(input, mode);
  return { pickerEvents, mouseEvents, kittyErrors };
}

/**
 * Stateful terminal input parser that buffers split UTF-8 bytes and ESC/APC/CSI sequences across stdin chunks.
 * @returns {import('./types.d.ts').TerminalInputParser}
 */
export function createTerminalInputParser() {
  const decoder = new StringDecoder('utf8');
  let pendingBuffer = '';

  /**
   * @param {Buffer | string} chunk
   * @returns {string}
   */
  function decodeChunk(chunk) {
    return Buffer.isBuffer(chunk) ? decoder.write(chunk) : String(chunk ?? '');
  }

  return {
    feed(chunk) {
      const combined = pendingBuffer + decodeChunk(chunk);
      const { actions, mouseEvents, kittyErrors, pending } = parseInputBuffer(combined, { allowPending: true });
      pendingBuffer = pending;
      return { actions, mouseEvents, kittyErrors };
    },

    feedText(chunk) {
      const combined = pendingBuffer + decodeChunk(chunk);
      const { textEvents, kittyErrors, pending } = parseTextBuffer(combined, { allowPending: true });
      pendingBuffer = pending;
      return { textEvents, kittyErrors };
    },

    feedPicker(chunk, mode = 'normal') {
      const combined = pendingBuffer + decodeChunk(chunk);
      const { pickerEvents, mouseEvents, kittyErrors, pending } = parsePickerBuffer(combined, mode, { allowPending: true });
      pendingBuffer = pending;
      return { pickerEvents, mouseEvents, kittyErrors };
    },

    get pendingLength() {
      return pendingBuffer.length;
    }
  };
}

/**
 * Parse raw stdin terminal bytes/string into semantic actions and Kitty graphics error events.
 * Note: Bare 'r' / 'R' is intentionally unbound to avoid key collisions;
 * renderer toggling uses Alt+A only.
 * @param {Buffer | string} chunk
 * @returns {{ actions: import('./types.d.ts').TuiActionName[]; mouseEvents: import('./types.d.ts').MouseInputEvent[]; kittyErrors: import('./types.d.ts').KittyErrorEvent[] }}
 */
export function parseTerminalInput(chunk) {
  const input = Buffer.isBuffer(chunk) ? chunk.toString('utf8') : String(chunk ?? '');
  const { actions, mouseEvents, kittyErrors } = parseInputBuffer(input, { allowPending: false });
  return { actions, mouseEvents, kittyErrors };
}

/**
 * Parse raw stdin terminal bytes/string into semantic TUI action names.
 * @param {Buffer | string} chunk
 * @returns {import('./types.d.ts').TuiActionName[]}
 */
export function parseKeyInput(chunk) {
  return parseTerminalInput(chunk).actions;
}
