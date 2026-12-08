import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';

import { createTerminalInputParser, parseKeyInput, parseTerminalInput } from '../src/input.mjs';
import { resolveActionFrames } from '../src/frames.mjs';
import { KO_ACTION_COPY, t as translate, wrapPetPokes } from '../src/i18n-ko.mjs';
import { getPaths, writeJsonAtomic } from '../src/paths.mjs';
import { formatPlayerDialogue, hasBatchim, sanitizePlayerName } from '../src/player-name.mjs';
import { decodePng } from '../src/png.mjs';
import { renderHalfblock } from '../src/render-halfblock.mjs';
import { createKittyRenderer, DEFAULT_MAX_IMAGES } from '../src/render-kitty.mjs';
import { createCompanionEngine, getPoseLayout } from '../src/state.mjs';
import { displayWidth, splitGraphemes, wrapText } from '../src/text.mjs';
import { computeLayout, formatBubbleBox } from '../src/tui.mjs';

const PLUGIN_DIR = '/home/lemn5584j/.gemini/config/plugins/gemini-chan';

test('png.mjs decodes bundled 512x512 RGBA sprite with transparent corner and opaque center', () => {
  const buf = readFileSync(join(PLUGIN_DIR, 'assets/states/idle_01.png'));
  const png = decodePng(buf);
  assert.equal(png.width, 512);
  assert.equal(png.height, 512);
  assert.equal(png.data.length, 512 * 512 * 4);
  // Corner (0,0) is transparent
  assert.equal(png.data[3], 0);
  // Center (256, 256) should have non-zero alpha
  const centerIdx = (256 * 512 + 256) * 4;
  assert.ok(png.data[centerIdx + 3] > 0, 'expected center pixel to be opaque');
});

test('renderHalfblock emits exact rows and visible columns with Truecolor escapes', () => {
  const buf = readFileSync(join(PLUGIN_DIR, 'assets/states/idle_01.png'));
  const png = decodePng(buf);
  const lines = renderHalfblock(png, 30, 14);
  assert.equal(lines.length, 14);
  let hasTruecolor = false;
  for (const line of lines) {
    assert.equal(displayWidth(line), 30);
    if (line.includes('\x1b[38;2;')) hasTruecolor = true;
  }
  assert.ok(hasTruecolor, 'expected 24-bit Truecolor ANSI sequence');
});

test('createKittyRenderer uploads chunked PNG once, swaps placement via d=i, and clears/frees properly', () => {
  const fakePng = Buffer.alloc(6000, 0x41);
  const kitty = createKittyRenderer({ readFile: () => fakePng });

  const first = kitty.renderFrame('/tmp/a.png', { row: 6, col: 1, cols: 40, rows: 16 });
  assert.match(first.sequence, /\x1b_Ga=t,f=100,i=1,q=1,m=1;/);
  assert.match(first.sequence, /\x1b_Gm=0;/);
  assert.match(first.sequence, /\x1b_Ga=p,i=1,p=1,c=32,r=16,C=1,q=1\x1b\\/);
  assert.equal(kitty.cachedCount, 1);

  // Re-rendering same frame at same box emits no upload and no placement spam.
  const same = kitty.renderFrame('/tmp/a.png', { row: 6, col: 1, cols: 40, rows: 16 });
  assert.equal(same.sequence, '');

  // forcePlace re-emits placement without re-uploading.
  const forced = kitty.renderFrame('/tmp/a.png', { row: 6, col: 1, cols: 40, rows: 16 }, { forcePlace: true });
  assert.doesNotMatch(forced.sequence, /a=t/);
  assert.match(forced.sequence, /\x1b_Ga=p,i=1,p=1,c=32,r=16,C=1,q=1\x1b\\/);

  // Switching to frame b uploads i=2 and deletes ONLY placement of i=1 (lowercase d=i).
  const second = kitty.renderFrame('/tmp/b.png', { row: 6, col: 1, cols: 40, rows: 16 });
  assert.match(second.sequence, /\x1b_Ga=t,f=100,i=2,q=1,m=1;/);
  assert.match(second.sequence, /\x1b_Ga=p,i=2,p=1,/);
  assert.match(second.sequence, /\x1b_Ga=d,d=i,i=1,p=1,q=2\x1b\\/);
  assert.doesNotMatch(second.sequence, /d=I/);
  assert.equal(kitty.cachedCount, 2);

  // Returning to frame a reuses cached image i=1 without re-uploading a=t.
  const back = kitty.renderFrame('/tmp/a.png', { row: 6, col: 1, cols: 40, rows: 16 });
  assert.doesNotMatch(back.sequence, /a=t/);
  assert.match(back.sequence, /a=p,i=1,p=1,/);
  assert.match(back.sequence, /a=d,d=i,i=2,p=1/);

  // Hide placements keeps cache; resetCache frees all terminal images with uppercase d=A.
  assert.equal(kitty.clearPlacements(), '\x1b_Ga=d,d=a,q=2\x1b\\');
  assert.equal(kitty.clearAll(), '\x1b_Ga=d,d=a,q=2\x1b\\');
  assert.equal(kitty.activeId, null);
  assert.equal(kitty.cachedCount, 2);

  assert.equal(kitty.resetCache(), '\x1b_Ga=d,d=A,q=2\x1b\\');
  assert.equal(kitty.cachedCount, 0);
});

test('createKittyRenderer protects pinned preloaded frames and evicts LRU unpinned frames with d=I', () => {
  const fakePng = Buffer.alloc(128, 0x42);
  const kitty = createKittyRenderer({ readFile: () => fakePng, maxImages: 3 });

  const pinSeq = kitty.preloadFrame('/tmp/pin.png', { pin: true });
  assert.match(pinSeq, /\x1b_Ga=t,f=100,i=1,q=1,m=0;/);
  assert.doesNotMatch(pinSeq, /a=p/);
  assert.equal(kitty.isCached('/tmp/pin.png'), true);

  // Preloading again returns empty string.
  assert.equal(kitty.preloadFrame('/tmp/pin.png', { pin: true }), '');

  kitty.renderFrame('/tmp/u1.png', { row: 6, col: 1, cols: 40, rows: 16 });
  kitty.renderFrame('/tmp/u2.png', { row: 6, col: 1, cols: 40, rows: 16 });
  assert.equal(kitty.cachedCount, 3);

  // Adding a 4th frame must evict /tmp/u1.png (i=2) with uppercase d=I, keeping /tmp/pin.png (i=1).
  const fourth = kitty.renderFrame('/tmp/u3.png', { row: 6, col: 1, cols: 40, rows: 16 });
  assert.match(fourth.sequence, /\x1b_Ga=d,d=I,i=2,q=2\x1b\\/);
  assert.equal(kitty.isCached('/tmp/pin.png'), true);
  assert.equal(kitty.isCached('/tmp/u1.png'), false);
  assert.equal(kitty.isCached('/tmp/u2.png'), true);
  assert.equal(kitty.isCached('/tmp/u3.png'), true);
});

test('resolveActionFrames supports native 24fps timing without 60ms ceiling', () => {
  const tempCache = mkdtempSync(join(tmpdir(), 'gchan-frames-'));
  try {
    const actionDir = join(tempCache, 'idle');
    writeJsonAtomic(join(actionDir, '.manifest.json'), {
      version: 1,
      fps: 24,
      size: 256,
      frames: ['001.png', '002.png']
    });
    writeFileSync(join(actionDir, '001.png'), 'a');
    writeFileSync(join(actionDir, '002.png'), 'b');

    const normal = resolveActionFrames({ id: 'idle', playbackRate: 1 }, { pluginDir: PLUGIN_DIR, cacheDir: tempCache });
    assert.equal(normal.source, 'webm-cache');
    assert.ok(normal.frameMs < 43, `expected 24fps frameMs < 43ms, got ${normal.frameMs}`);

    const fast = resolveActionFrames({ id: 'idle', playbackRate: 1.25 }, { pluginDir: PLUGIN_DIR, cacheDir: tempCache });
    assert.ok(fast.frameMs < 34, `expected 1.25x 24fps frameMs < 34ms, got ${fast.frameMs}`);
  } finally {
    rmSync(tempCache, { recursive: true, force: true });
  }
});

test('parseKeyInput maps Alt+A variants to toggle_renderer and leaves bare r/R unbound', () => {
  assert.deepEqual(parseKeyInput('\x1ba'), ['toggle_renderer']);
  assert.deepEqual(parseKeyInput('\x1bA'), ['toggle_renderer']);
  assert.deepEqual(parseKeyInput('\x1b[97;3u'), ['toggle_renderer']);
  assert.deepEqual(parseKeyInput('\x1b[65;3u'), ['toggle_renderer']);
  assert.deepEqual(parseKeyInput('\x1b[97;3;97u'), ['toggle_renderer']);
  assert.deepEqual(parseKeyInput('\x1b[65;11u'), ['toggle_renderer']);

  // Bare r / R must NOT trigger anything
  assert.deepEqual(parseKeyInput('r'), []);
  assert.deepEqual(parseKeyInput('R'), []);

  // Other bindings + Kitty APC ignored
  assert.deepEqual(parseKeyInput('\x1b_Gi=1;OK\x1b\\pfmalq'), [
    'pet', 'feed', 'pin_next', 'auto', 'cycle_language', 'quit'
  ]);
  assert.deepEqual(parseKeyInput('\x03'), ['quit']);
});

test('statusline-bridge.mjs writes cli-telemetry.json and prints single-line ANSI status', () => {
  const tempDir = mkdtempSync(join(tmpdir(), 'gchan-bridge-'));
  try {
    const sample = {
      conversation_id: 'conv-123',
      agent_state: 'working',
      terminal_width: 100,
      model: { id: 'gemini-4', display_name: 'Gemini 4 Neon' },
      context_window: {
        total_input_tokens: 80000,
        total_output_tokens: 20000,
        context_window_size: 500000,
        used_percentage: 20
      },
      quota: {
        'gemini-5h': { remaining_fraction: 0.85, reset_in_seconds: 3600 },
        '3p-weekly': { remaining_fraction: 0.42, reset_in_seconds: 7200 }
      }
    };

    const res = spawnSync('node', ['/home/lemn5584j/.local/share/gemini-chan-tui/bin/statusline-bridge.mjs'], {
      input: JSON.stringify(sample),
      env: { ...process.env, GEMINI_CHAN_DATA_DIR: tempDir },
      encoding: 'utf8'
    });
    assert.equal(res.status, 0);
    const lines = res.stdout.trim().split('\n');
    assert.equal(lines.length, 1);
    assert.match(lines[0], /Gemini-chan/);
    assert.match(lines[0], /CTX 20%/);
    assert.match(lines[0], /Quota 42%/);

    const written = JSON.parse(readFileSync(join(tempDir, 'cli-telemetry.json'), 'utf8'));
    assert.equal(written.conversation_id, 'conv-123');
    assert.equal(written.quota['3p-weekly'].remaining_fraction, 0.42);

    // Malformed / empty stdin must still exit 0
    const bad = spawnSync('node', ['/home/lemn5584j/.local/share/gemini-chan-tui/bin/statusline-bridge.mjs'], {
      input: '{not-json',
      env: { ...process.env, GEMINI_CHAN_DATA_DIR: tempDir },
      encoding: 'utf8'
    });
    assert.equal(bad.status, 0);
  } finally {
    rmSync(tempDir, { recursive: true, force: true });
  }
});

test('createCompanionEngine handles hook poses, Alt+A toggle, pet streak, feed, language, and telemetry', async () => {
  const tempDir = mkdtempSync(join(tmpdir(), 'gchan-state-'));
  try {
    const paths = {
      ...getPaths(),
      pluginDir: PLUGIN_DIR,
      runtimeDir: tempDir,
      hookStatePath: join(tempDir, 'state.json'),
      telemetryPath: join(tempDir, 'cli-telemetry.json'),
      tuiConfigPath: join(tempDir, 'tui-config.json'),
      customQuotesPath: join(tempDir, 'custom-quotes.json')
    };

    const now = Date.now();
    writeFileSync(paths.hookStatePath, JSON.stringify({
      latestConversationId: 'conv-abc',
      sessions: {
        'conv-abc': {
          conversationId: 'conv-abc',
          event: 'PreToolUse',
          state: 'coding',
          tool: 'edit_file',
          updatedAt: now,
          eventId: 'evt-1',
          turnId: 'turn-1',
          turnStartedAt: now,
          turnToolCount: 1,
          turnHadError: false,
          bubbleEvents: []
        }
      }
    }));

    writeFileSync(paths.telemetryPath, JSON.stringify({
      updatedAt: now,
      conversation_id: 'conv-abc',
      model: { id: 'gemini-4', display_name: 'Gemini 4 Neon' },
      context_window: {
        used_percentage: 25,
        context_window_size: 400000,
        current_usage: { input_tokens: 75000, cache_read_input_tokens: 25000, output_tokens: 0 }
      },
      quota: {
        'gemini-5h': { remaining_fraction: 0.72, reset_in_seconds: 1800 }
      }
    }));

    const engine = await createCompanionEngine({ paths, renderer: 'kitty', language: 'en' });
    let snap = engine.tick(now);
    assert.equal(snap.pose, 'coding');
    assert.equal(snap.config.renderer, 'kitty');
    assert.ok(snap.context);
    assert.equal(snap.context.percent, 25);
    assert.equal(snap.context.cacheHitPct, 25);
    assert.ok(snap.quota.selected);
    assert.equal(snap.quota.selected.percent, 72);

    // Toggle renderer via Alt+A action
    engine.handleAction('toggle_renderer', now + 10);
    snap = engine.tick(now + 20);
    assert.equal(snap.config.renderer, 'halfblock');

    // Feed action triggers eat_tokens one-shot
    engine.handleAction('feed', now + 30);
    snap = engine.tick(now + 40);
    assert.equal(snap.pose, 'eat_tokens');

    // Cycle language en -> ja -> zh -> ko
    engine.handleAction('cycle_language', now + 50);
    assert.equal(engine.config.language, 'ja');
    engine.handleAction('cycle_language', now + 60);
    assert.equal(engine.config.language, 'zh');
    engine.handleAction('cycle_language', now + 70);
    assert.equal(engine.config.language, 'ko');

    // Pet streak while idle (clear hook work first)
    writeFileSync(paths.hookStatePath, JSON.stringify({
      latestConversationId: 'conv-abc',
      sessions: {
        'conv-abc': {
          conversationId: 'conv-abc',
          event: 'Stop',
          state: 'idle',
          updatedAt: now + 7000,
          eventId: 'evt-2',
          turnId: null,
          bubbleEvents: []
        }
      }
    }));
    const idleNow = now + 10000;
    engine.tick(idleNow);
    for (let i = 0; i < 5; i++) {
      engine.handleAction('pet', idleNow + i * 100);
    }
    snap = engine.tick(idleNow + 500);
    assert.equal(snap.pose, 'pout_turn');
    assert.equal(snap.config.petCount, 5);
  } finally {
    rmSync(tempDir, { recursive: true, force: true });
  }
});

test('createCompanionEngine switches work poses with 0ms dwell and preempts previous-turn one-shots', async () => {
  const tempDir = mkdtempSync(join(tmpdir(), 'gchan-fast-'));
  try {
    const paths = {
      ...getPaths(),
      pluginDir: PLUGIN_DIR,
      runtimeDir: tempDir,
      hookStatePath: join(tempDir, 'state.json'),
      telemetryPath: join(tempDir, 'cli-telemetry.json'),
      tuiConfigPath: join(tempDir, 'tui-config.json'),
      customQuotesPath: join(tempDir, 'custom-quotes.json')
    };

    /** @param {Partial<import('../src/types.d.ts').HookSessionState>} state */
    const writeHook = state => writeJsonAtomic(paths.hookStatePath, {
      latestConversationId: 'conv-fast',
      sessions: {
        'conv-fast': {
          conversationId: 'conv-fast',
          bubbleEvents: [],
          ...state
        }
      }
    });

    const t = Date.now();
    writeHook({
      event: 'PreToolUse',
      state: 'reading',
      tool: 'read_file',
      updatedAt: t,
      eventId: 'evt-1',
      turnId: 'turn-1'
    });

    const engine = await createCompanionEngine({ paths, renderer: 'kitty', language: 'en' });
    assert.ok(engine.getFirstFramePaths().length >= 20);
    assert.equal(engine.tick(t).pose, 'reading');

    // Immediate switch to coding at t + 10 (must NOT wait 2800ms minPoseDwellMs).
    writeHook({
      event: 'PreToolUse',
      state: 'coding',
      tool: 'edit_file',
      updatedAt: t + 10,
      eventId: 'evt-2',
      turnId: 'turn-1'
    });
    assert.equal(engine.tick(t + 10).pose, 'coding');

    // Turn stops with 'done' one-shot.
    writeHook({
      event: 'Stop',
      state: 'done',
      updatedAt: t + 20,
      until: t + 6020,
      eventId: 'evt-3',
      turnId: null
    });
    assert.equal(engine.tick(t + 20).pose, 'done');

    // New turn starts immediately at t + 50 and preempts 'done' without waiting 5s.
    writeHook({
      event: 'PreToolUse',
      state: 'wrench',
      tool: 'run_command',
      updatedAt: t + 50,
      eventId: 'evt-4',
      turnId: 'turn-2'
    });
    assert.equal(engine.tick(t + 50).pose, 'wrench');

    // Second turn's Stop still plays 'done' cleanly (clips.active was cancelled on preemption).
    writeHook({
      event: 'Stop',
      state: 'done',
      updatedAt: t + 100,
      until: t + 6100,
      eventId: 'evt-5',
      turnId: null
    });
    assert.equal(engine.tick(t + 100).pose, 'done');
  } finally {
    rmSync(tempDir, { recursive: true, force: true });
  }
});

test('createKittyRenderer supports invalidateImageId recovery and edge_peek right-edge crop', () => {
  const fakePng = Buffer.alloc(128, 0x43);
  const kitty = createKittyRenderer({ readFile: () => fakePng });

  const initial = kitty.renderFrame('/tmp/peek.png', { row: 6, col: 1, cols: 40, rows: 16 });
  assert.equal(kitty.cachedCount, 1);
  assert.equal(kitty.invalidateImageId(1), true);
  assert.equal(kitty.isCached('/tmp/peek.png'), false);

  // Next render must re-upload with a fresh image ID.
  const reuploaded = kitty.renderFrame('/tmp/peek.png', { row: 6, col: 1, cols: 40, rows: 16 });
  assert.match(reuploaded.sequence, /\x1b_Ga=t,f=100,i=2,/);

  // edge_peek alignment pushes placement flush to right column with source crop.
  const peekLayout = getPoseLayout('edge_peek');
  const peeked = kitty.renderFrame('/tmp/peek.png', { row: 6, col: 1, cols: 40, rows: 16 }, { layout: peekLayout });
  assert.equal(peeked.leftCol + peeked.imgCols - 1, 40);
  assert.match(peeked.sequence, /x=0,y=0,w=169,h=256,c=21,r=16,C=1,q=1/);
});

test('renderHalfblock clips right edge and hugs rightmost column for edge_peek', () => {
  const opaquePng = {
    width: 16,
    height: 16,
    data: Buffer.alloc(16 * 16 * 4, 255)
  };
  const lines = renderHalfblock(opaquePng, 40, 12, getPoseLayout('edge_peek'));
  assert.equal(lines.length, 12);
  for (const line of lines) {
    assert.equal(displayWidth(line), 40);
  }
  const midPlain = lines[6].replace(/\x1b\[[0-9;]*m/g, '');
  // Centered square is 24 cols; clipped to 66% -> 16 cols on the right => first 24 chars empty, last 16 filled.
  assert.equal(midPlain.slice(0, 24), ' '.repeat(24));
  assert.ok(!midPlain.slice(24).includes(' '), `expected rightmost 16 columns filled, got: ${JSON.stringify(midPlain)}`);
});

test('parseTerminalInput extracts Kitty ENOENT/ENOMEM errors with placement metadata and ignores OK', () => {
  const parsed = parseTerminalInput(
    '\x1b_Gi=7;ENOENT: image missing\x1b\\' +
    '\x1b_Gi=47,p=1;ENOENT: image not found\x1b\\' +
    '\x1b_Gp=1,i=12;ENOMEM: out of memory\x1b\\' +
    '\x1b_Gi=1,p=1;OK\x1b\\' +
    'p'
  );
  assert.deepEqual(parsed.actions, ['pet']);
  assert.deepEqual(parsed.kittyErrors, [
    { imageId: 7, message: 'ENOENT: image missing' },
    { imageId: 47, message: 'ENOENT: image not found' },
    { imageId: 12, message: 'ENOMEM: out of memory' }
  ]);
  assert.deepEqual(parseKeyInput('\x1b_Gi=47,p=1;ENOENT: image not found\x1b\\l'), ['cycle_language']);
});

test('createTerminalInputParser reassembles chunk-split Kitty APC and CSI-u sequences', () => {
  const parser = createTerminalInputParser();
  const r1 = parser.feed('p\x1b_Gi=47,p=1;');
  assert.deepEqual(r1, { actions: ['pet'], kittyErrors: [] });
  assert.ok(parser.pendingLength > 0);

  const r2 = parser.feed('ENOENT: image not found\x1b\\\x1b[97;');
  assert.deepEqual(r2, {
    actions: [],
    kittyErrors: [{ imageId: 47, message: 'ENOENT: image not found' }]
  });
  assert.ok(parser.pendingLength > 0);

  const r3 = parser.feed('3u');
  assert.deepEqual(r3, { actions: ['toggle_renderer'], kittyErrors: [] });
  assert.equal(parser.pendingLength, 0);
});

test('createKittyRenderer defaults to safe memory cap and shrinkBudget frees cached images', () => {
  const fakePng = Buffer.alloc(128, 0x44);
  const kitty = createKittyRenderer({ readFile: () => fakePng });
  assert.equal(DEFAULT_MAX_IMAGES, 192);
  assert.equal(kitty.maxImages, 192);

  for (let i = 0; i < 80; i++) {
    kitty.renderFrame(`/tmp/f-${i}.png`, { row: 6, col: 1, cols: 40, rows: 16 });
  }
  assert.equal(kitty.cachedCount, 80);

  const custom = createKittyRenderer({ readFile: () => fakePng, maxImages: 80 });
  for (let i = 0; i < 70; i++) {
    custom.renderFrame(`/tmp/c-${i}.png`, { row: 6, col: 1, cols: 40, rows: 16 });
  }
  assert.equal(custom.cachedCount, 70);
  const freedSeq = custom.shrinkBudget();
  assert.equal(custom.maxImages, 60);
  assert.ok(custom.cachedCount < 60, `expected cachedCount < 60 after shrinkBudget, got ${custom.cachedCount}`);
  assert.match(freedSeq, /\x1b_Ga=d,d=I,i=1,q=2\x1b\\/);
});

test('computeLayout never exceeds terminal height across tiny and full panes', () => {
  for (const rows of [2, 3, 4, 7, 8, 11, 12, 17, 18, 24, 40]) {
    const layout = computeLayout(22, rows);
    assert.equal(layout.cols, 22);
    assert.equal(layout.rows, rows);
    assert.equal(layout.topUsed + layout.spriteRows + layout.bottomUsed, rows);
    assert.ok(layout.spriteRows >= 0);
  }
});

test('Korean localization has 10+ unique quotes per action, rejects terse labels, and migrates legacy en config', async () => {
  const actionsJson = JSON.parse(readFileSync(join(PLUGIN_DIR, 'sidecars/gemini_chan/actions.json'), 'utf8'));
  const koQuotes = JSON.parse(readFileSync(new URL('../src/quotes-ko.json', import.meta.url), 'utf8'));
  const terseLabels = new Set(Object.values(KO_ACTION_COPY));

  assert.ok(Array.isArray(koQuotes.ambient) && new Set(koQuotes.ambient).size >= 12);
  assert.ok(Array.isArray(koQuotes.pout?.work) && new Set(koQuotes.pout.work).size >= 6);
  assert.ok(Array.isArray(koQuotes.pout?.idle) && new Set(koQuotes.pout.idle).size >= 6);
  assert.ok(Array.isArray(koQuotes.workPoke?.default) && koQuotes.workPoke.default.length >= 4);
  assert.ok(Array.isArray(koQuotes.system?.autoResume) && koQuotes.system.autoResume.length >= 4);
  assert.ok(Array.isArray(koQuotes.system?.nameSet) && koQuotes.system.nameSet.length >= 4);
  assert.ok(Array.isArray(koQuotes.system?.nameCleared) && koQuotes.system.nameCleared.length >= 3);

  const innerW = 36;
  /**
   * @param {string} ctx
   * @param {string[]} pool
   * @param {string[]} [names]
   */
  const checkWrappedPool = (ctx, pool, names = ['', '지훈', '알렉스']) => {
    for (const raw of pool) {
      for (const name of names) {
        const formatted = formatPlayerDialogue(raw, name);
        assert.ok(formatted.length > 0, `empty formatted line in ${ctx}`);
        assert.ok(!formatted.includes('{') && !formatted.includes('}'), `unresolved placeholder in ${ctx}: ${formatted}`);
        assert.ok(!terseLabels.has(formatted), `terse label leaked in ${ctx}: ${formatted}`);
        const wrapped = wrapText(formatted, innerW, 2);
        assert.ok(wrapped.length <= 2, `too many lines in ${ctx}`);
        const totalCompact = splitGraphemes(formatted.replace(/\s+/g, '')).length;
        const consumedCompact = splitGraphemes(wrapped.join('').replace(/\s+/g, '')).length;
        assert.equal(consumedCompact, totalCompact, `unexpected truncation in ${ctx} (name=${name}): ${formatted}`);
        for (const wrappedLine of wrapped) {
          assert.ok(displayWidth(wrappedLine) <= innerW, `wrapped line overflow for ${ctx}: ${wrappedLine}`);
        }
      }
    }
  };

  for (const action of actionsJson) {
    assert.equal(typeof KO_ACTION_COPY[action.id], 'string', `missing KO label for ${action.id}`);
    const list = koQuotes.states[action.id];
    assert.ok(Array.isArray(list) && new Set(list).size >= 10, `expected >= 10 unique KO quotes for ${action.id}, got ${list?.length}`);
    checkWrappedPool(`states.${action.id}`, list);
  }
  checkWrappedPool('ambient', koQuotes.ambient);
  checkWrappedPool('pout.work', koQuotes.pout.work);
  checkWrappedPool('pout.idle', koQuotes.pout.idle);
  for (const [key, list] of Object.entries(koQuotes.workPoke)) {
    checkWrappedPool(`workPoke.${key}`, list);
  }
  checkWrappedPool('system.autoResume', koQuotes.system.autoResume);
  checkWrappedPool('system.nameCleared', koQuotes.system.nameCleared);
  checkWrappedPool('system.nameSet', koQuotes.system.nameSet, ['지훈', '알렉스']);

  const tempDir = mkdtempSync(join(tmpdir(), 'gchan-ko-'));
  try {
    const paths = {
      ...getPaths(),
      pluginDir: PLUGIN_DIR,
      runtimeDir: tempDir,
      hookStatePath: join(tempDir, 'state.json'),
      telemetryPath: join(tempDir, 'cli-telemetry.json'),
      tuiConfigPath: join(tempDir, 'tui-config.json'),
      customQuotesPath: join(tempDir, 'custom-quotes.json')
    };

    // Legacy config without configVersion promotes default 'en' -> 'ko' once.
    writeJsonAtomic(paths.tuiConfigPath, { renderer: 'kitty', language: 'en', petCount: 0 });
    const migrated = await createCompanionEngine({ paths });
    assert.equal(migrated.config.language, 'ko');
    assert.equal(migrated.config.configVersion, 2);
    assert.equal(migrated.tick(Date.now()).poseLabel, '대기 중');

    // Cycling once to 'en' persists configVersion: 2 and must remain 'en' on reload.
    migrated.handleAction('cycle_language', Date.now());
    assert.equal(migrated.config.language, 'en');
    const reloaded = await createCompanionEngine({ paths });
    assert.equal(reloaded.config.language, 'en');
    assert.equal(reloaded.config.configVersion, 2);
  } finally {
    rmSync(tempDir, { recursive: true, force: true });
  }
});

test('player-name.mjs handles sanitization, batchim josa rules, and conditional templates', () => {
  assert.equal(sanitizePlayerName('\x1b[31m  지훈  \x1b[0m'), '지훈');
  assert.equal(sanitizePlayerName('a\x00b\x07c'), 'abc');
  assert.equal(sanitizePlayerName('김제미니파트너입니다요'), '김제미니파트너입'); // 16-col cap (8 Hangul chars)
  assert.equal(sanitizePlayerName('   '), '');
  assert.equal(sanitizePlayerName('김 ', { trim: false }), '김 ');

  assert.equal(hasBatchim('지훈'), true);
  assert.equal(hasBatchim('민수'), false);
  assert.equal(hasBatchim('Kevin'), true);
  assert.equal(hasBatchim('Alex'), false);
  assert.equal(hasBatchim('007'), true);
  assert.equal(hasBatchim('42'), false);

  const tpl = '{?name:{name:아/야}, }{?name:{name:은/는} |너는 }{?name:{name:이랑/랑} |같이 }코드 보자 ✨';
  assert.equal(formatPlayerDialogue(tpl, '지훈'), '지훈아, 지훈은 지훈이랑 코드 보자 ✨');
  assert.equal(formatPlayerDialogue(tpl, '민수'), '민수야, 민수는 민수랑 코드 보자 ✨');
  assert.equal(formatPlayerDialogue(tpl, '알렉스'), '알렉스야, 알렉스는 알렉스랑 코드 보자 ✨');
  assert.equal(formatPlayerDialogue(tpl, 'Kevin'), 'Kevin아, Kevin은 Kevin이랑 코드 보자 ✨');
  assert.equal(formatPlayerDialogue(tpl, ''), '너는 같이 코드 보자 ✨');
});

test('displayWidth handles single, VS16, ZWJ emojis and narrow hints fit 40 cols', () => {
  assert.equal(displayWidth('⚡'), 2);
  assert.equal(displayWidth('☕'), 2);
  assert.equal(displayWidth('✨'), 2);
  assert.equal(displayWidth('🐾'), 2);
  assert.equal(displayWidth('❤️'), 2);
  assert.equal(displayWidth('☀️'), 2);
  assert.equal(displayWidth('🛠️'), 2);
  assert.equal(displayWidth('👩‍💻'), 2);
  assert.equal(displayWidth('✦'), 1);
  assert.equal(displayWidth('♪'), 1);
  assert.equal(displayWidth('♡'), 1);
  assert.equal(displayWidth('지훈아 ✨'), 9);
  assert.deepEqual(splitGraphemes('가❤️나'), ['가', '❤️', '나']);
  for (const lang of ['ko', 'en', 'ja', 'zh']) {
    const hint = translate(lang, 'tui.hint.narrow');
    assert.ok(displayWidth(hint) <= 40, `narrow hint exceeds 40 cols for ${lang}: ${hint} (${displayWidth(hint)})`);
  }
});

test('KO engine keeps pose bubbles alive past event expiry, rotates periodically, and persists playerName', async () => {
  const tempDir = mkdtempSync(join(tmpdir(), 'gchan-ko-name-'));
  try {
    const paths = {
      ...getPaths(),
      pluginDir: PLUGIN_DIR,
      runtimeDir: tempDir,
      hookStatePath: join(tempDir, 'state.json'),
      telemetryPath: join(tempDir, 'cli-telemetry.json'),
      tuiConfigPath: join(tempDir, 'tui-config.json'),
      customQuotesPath: join(tempDir, 'custom-quotes.json')
    };

    const t0 = 1_700_000_000_000;
    const engine = await createCompanionEngine({
      paths,
      language: 'ko',
      playerName: '지훈',
      poseBubbleRefreshMs: 5000
    });

    const firstSnap = engine.tick(t0);
    assert.ok(firstSnap.bubble?.text, 'expected initial KO pose bubble');
    assert.notEqual(firstSnap.bubble.text, firstSnap.poseLabel);
    assert.equal(firstSnap.config.playerName, '지훈');

    // Pin 'proud' -> shows pose quote (never "으쓱으쓱"), and remains expressive well past 6.2s expiry.
    engine.handleAction('pin_next', t0 + 10);
    const snapPinned = engine.tick(t0 + 20);
    assert.notEqual(snapPinned.bubble?.text, snapPinned.poseLabel);

    const afterExpiry = engine.tick(t0 + 8000);
    assert.ok(afterExpiry.bubble?.text, 'expected KO pose bubble after manual bubble expires');
    assert.notEqual(afterExpiry.bubble.text, afterExpiry.poseLabel);

    // Trigger periodic refresh on same pose.
    const refreshed = engine.tick(t0 + 14_000);
    assert.ok(refreshed.bubble?.text);
    assert.notEqual(refreshed.bubble.text, refreshed.poseLabel);

    // Resume Auto mode in KO should show persona line instead of '자동 · 에이전트 연동'.
    engine.handleAction('auto', t0 + 14_100);
    const autoSnap = engine.tick(t0 + 14_150);
    assert.notEqual(autoSnap.bubble?.text, '자동 · 에이전트 연동');

    // setPlayerName updates bubble, persists across restart, and clears on empty string.
    const setRes = engine.setPlayerName('민수', t0 + 14_200);
    assert.equal(setRes.playerName, '민수');
    const namedSnap = engine.tick(t0 + 14_250);
    assert.match(namedSnap.bubble?.text || '', /민수/);

    const reloaded = await createCompanionEngine({ paths });
    assert.equal(reloaded.config.playerName, '민수');

    const clearedEngine = await createCompanionEngine({ paths, playerName: '' });
    assert.equal(clearedEngine.config.playerName, '');

    // formatBubbleBox shows inline prompt when nameEdit is active, without changing sprite rows.
    const box = formatBubbleBox(namedSnap, 44, { active: true, draft: '지훈' });
    assert.equal(box.length, 4);
    assert.match(box[2], /> 지훈▏/);
  } finally {
    rmSync(tempDir, { recursive: true, force: true });
  }
});

test('input parser maps n to edit_name and feedText handles split Korean UTF-8 and Kitty APC', () => {
  assert.deepEqual(parseKeyInput('n'), ['edit_name']);
  assert.deepEqual(parseKeyInput('N'), ['edit_name']);

  const parser = createTerminalInputParser();
  const utf8 = Buffer.from('지훈'); // 6 bytes
  const part1 = parser.feedText(utf8.subarray(0, 2)); // incomplete 1st char
  assert.deepEqual(part1, { textEvents: [], kittyErrors: [] });

  const part2 = parser.feedText(Buffer.concat([
    utf8.subarray(2),
    Buffer.from('\x1b_Gi=12,p=1;ENOENT: image missing\x1b\\\x7f!\r')
  ]));
  assert.deepEqual(part2.kittyErrors, [{ imageId: 12, message: 'ENOENT: image missing' }]);
  assert.deepEqual(part2.textEvents, [
    { type: 'insert', text: '지훈' },
    { type: 'backspace' },
    { type: 'insert', text: '!' },
    { type: 'confirm' }
  ]);

  // Bare Escape immediately cancels in text mode.
  const esc = parser.feedText('\x1b');
  assert.deepEqual(esc, { textEvents: [{ type: 'cancel' }], kittyErrors: [] });

  // wrapPetPokes alternates multi-line KO pout & workPoke with player name formatting.
  let callCount = 0;
  const wrapped = wrapPetPokes(
    {
      resolve: () => undefined,
      reset: () => {},
      react: () => ({ id: 'pout_turn', reason: 'work' }),
      finish: () => false
    },
    {
      pout: {
        work: ['{?name:{name:아/야}, }라인 A', '{?name:{name:아/야}, }라인 B'],
        idle: ['대기 C']
      },
      workPoke: { coding: ['코딩 D'], default: ['기본 E'] }
    },
    () => '지훈',
    () => ((callCount++ % 2) * 0.1)
  );
  const firstRes = wrapped.react('coding', 1000, 'ko');
  const secondRes = wrapped.react('coding', 2000, 'ko');
  assert.ok(firstRes && typeof firstRes.text === 'string');
  assert.ok(secondRes && typeof secondRes.text === 'string');
  const first = firstRes.text;
  const second = secondRes.text;
  assert.notEqual(first, second);
  assert.match(first, /^지훈아, 라인 [AB]$/);
  assert.match(second, /^지훈아, 라인 [AB]$/);
});
