import { mkdtempSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import childProcess from 'node:child_process';
import { syncBuiltinESMExports } from 'node:module';
import { mulberry32 } from './prng.mjs';
import { normalize, normalizeFull, normalizeFramePath } from './normalize.mjs';

/** @typedef {{at: number, type: string, value?: any, method?: string, args?: any[]}} Event */
/** @typedef {{transitionMode?: 'immediate'|'loop-end', events: Event[]}} Scenario */
let used = false;

/** Run one scenario per fresh process: upstream modules cache runtime paths at import.
 * @param {Scenario} scenario @param {number} seed @param {boolean} [full] @returns {Promise<string>} */
export async function runTrace(scenario, seed, full = false) {
  if (used) throw new Error('runTrace requires a fresh process per trace');
  used = true;
  if (!Number.isInteger(seed) || seed < 0 || seed > 0xffffffff) throw new Error('seed must be a u32');
  if (!Array.isArray(scenario.events) || !scenario.events.length) throw new Error('events required');
  let previous = -Infinity;
  for (const event of scenario.events) {
    if (!Number.isSafeInteger(event.at) || event.at < previous) throw new Error('event times must be ascending integer epoch milliseconds');
    previous = event.at;
  }
  const plugin = resolve(process.env.GEMINI_CHAN_PLUGIN_DIR || join(homedir(), '.gemini/config/plugins/gemini-chan'));
  const root = mkdtempSync(join(tmpdir(), 'gchan-oracle-'));
  const cache = join(root, 'cache');
  const runtime = join(root, 'runtime');
  const savedEnv = { ...process.env };
  const oldRandom = Math.random, oldNow = Date.now;
  const methods = /** @type {const} */ (['spawn', 'spawnSync', 'exec', 'execSync', 'execFile', 'execFileSync', 'fork']);
  const originals = methods.map(name => childProcess[name]);
  let now = scenario.events[0].at;
  let childAttempts = 0;
  let engine;
  try {
    process.env.HOME = root;
    process.env.XDG_CONFIG_HOME = join(root, 'config');
    process.env.XDG_DATA_HOME = join(root, 'data');
    process.env.XDG_CACHE_HOME = join(root, 'xdg-cache');
    process.env.ANTIGRAVITY_EXECUTABLE_DATA_DIR = join(root, 'antigravity');
    process.env.GEMINI_CHAN_DATA_DIR = runtime;
    process.env.GEMINI_CHAN_CACHE_DIR = cache;
    process.env.GEMINI_CHAN_PLUGIN_DIR = plugin;
    process.env.TZ = 'UTC';
    mkdirSync(runtime, { recursive: true });
    // Fixed five-second clips avoid dependence on a user's extracted cache.
    const actions = JSON.parse(readFileSync(join(plugin, 'sidecars/gemini_chan/actions.json'), 'utf8'));
    for (const action of actions) {
      const dir = join(cache, action.id);
      mkdirSync(dir, { recursive: true });
      const frames = Array.from({ length: 50 }, (_, i) => `${i}.png`);
      writeFileSync(join(dir, '.manifest.json'), JSON.stringify({ version: 1, fps: 10, frames }));
      for (const frame of frames) writeFileSync(join(dir, frame), '');
    }
    // Full-mode skin clips are synthetic too; legacy traces retain their original fixtures.
    if (full) for (const id of ['idle', 'sleeping']) {
      const dir = join(cache, '_skins', 'pajamas', id);
      mkdirSync(dir, { recursive: true });
      const frames = Array.from({ length: 50 }, (_, i) => `${i}.png`);
      writeFileSync(join(dir, '.manifest.json'), JSON.stringify({ version: 1, fps: 10, frames }));
      for (const frame of frames) writeFileSync(join(dir, frame), '');
    }
    const next = mulberry32(seed);
    let randomCalls = 0;
    Math.random = () => { randomCalls++; return next() / 0x100000000; };
    Date.now = () => now;
    for (const name of methods) {
      Object.defineProperty(childProcess, name, { value: () => { childAttempts++; throw new Error('child process forbidden in oracle'); }, configurable: true, writable: true });
    }
    syncBuiltinESMExports();
    const { createCompanionEngine } = await import('../../src/state.mjs');
    engine = await createCompanionEngine({ transitionMode: scenario.transitionMode, language: 'ko', skin: 'default', renderer: 'halfblock', enableQuotaPolling: false, presenceDetector: () => true, backgroundTaskMonitor: () => false });
    /** @param {string} name @param {unknown} value */
    const put = (name, value) => {
      const path = join(runtime, name);
      writeFileSync(`${path}.new`, JSON.stringify(value));
      renameSync(`${path}.new`, path);
    };
    /** @type {string[]} */
    const lines = [];
    if (full) lines.push(JSON.stringify({ at: now, call: 'createCompanionEngine', randomCalls }));
    for (const event of scenario.events) {
      now = event.at;
      const randomBefore = randomCalls;
      switch (event.type) {
        case 'tick': {
          const snapshot = engine.tick(now);
          lines.push(JSON.stringify({ at: now, ...(full ? { randomCalls: randomCalls - randomBefore, ...normalizeFull(snapshot, { plugin, cache }) } : normalize(snapshot, { plugin, cache })) }));
          break;
        }
        case 'call': {
          const args = event.args || [];
          let result;
          switch (event.method) {
            case 'beginGrab': result = engine.beginGrab(now); break;
            case 'endGrab': result = engine.endGrab(now); break;
            case 'refreshGrabBubble': result = engine.refreshGrabBubble(now); break;
            case 'showNotice': result = engine.showNotice(args[0], args[1], now, args[2]); break;
            case 'setPlayerName': result = engine.setPlayerName(args[0], now); break;
            case 'setLanguage': result = engine.setLanguage(args[0], now); break;
            case 'setSkin': result = engine.setSkin(args[0], now); break;
            case 'setQuotaSelection': result = engine.setQuotaSelection(args[0], now); break;
            case 'cycleQuotaPool': result = engine.cycleQuotaPool(args[0], now); break;
            case 'setToy': result = engine.setToy(args[0], now); break;
            case 'setAlwaysShow': result = engine.setAlwaysShow(args[0], now); break;
            case 'setEdgeDocked': result = engine.setEdgeDocked(args[0], now); break;
            case 'popBubble': result = engine.popBubble(now); break;
            case 'getFirstFramePaths': result = engine.getFirstFramePaths().map(path => normalizeFramePath(path, { plugin, cache })); break;
            case 'selectPose': result = engine.selectPose(args[0], args[1], now); break;
            case 'flushPersist': result = engine.flushPersist?.(); break;
            case 'dispose': result = engine.dispose?.(); break;
            default: throw new Error(`Unknown engine method ${event.method}`);
          }
          if (full) lines.push(JSON.stringify({ at: now, call: event.method, result: result ?? null, randomCalls: randomCalls - randomBefore }));
          break;
        }
        case 'action': {
          const result = engine.handleAction(event.value, now);
          if (full) lines.push(JSON.stringify({ at: now, call: 'handleAction', result, randomCalls: randomCalls - randomBefore }));
          break;
        }
        case 'hook': put('state.json', { latestConversationId: 'conv', sessions: { conv: { conversationId: 'conv', bubbleEvents: [], updatedAt: now, ...event.value } } }); break;
        case 'quota': put('quota-snapshot.json', { quotaUpdatedAt: now, quota: event.value }); break;
        case 'telemetry': put('cli-telemetry.json', { updatedAt: now, ...event.value }); break;
        default: throw new Error(`Unknown event type ${event.type}`);
      }
    }
    engine.flushPersist?.();
    if (childAttempts) throw new Error(`Oracle attempted ${childAttempts} child processes`);
    return lines.length ? `${lines.join('\n')}\n` : '';
  } finally {
    engine?.flushPersist?.();
    engine?.dispose?.();
    Math.random = oldRandom;
    Date.now = oldNow;
    methods.forEach((name, index) => {
      Object.defineProperty(childProcess, name, { value: originals[index], configurable: true, writable: true });
    });
    syncBuiltinESMExports();
    for (const key of Object.keys(process.env)) if (!(key in savedEnv)) delete process.env[key];
    Object.assign(process.env, savedEnv);
    rmSync(root, { recursive: true, force: true });
  }
}

/** @param {string[]} args */
async function cli(args) {
  /** @type {Record<string,string>} */
  const flags = {};
  let full = false;
  for (let i = 0; i < args.length; i++) {
    if (args[i] === '--full' && !full) { full = true; continue; }
    if (!['--scenario', '--seed', '--out'].includes(args[i]) || !args[i + 1] || flags[args[i]]) throw new Error('Usage: --scenario PATH --seed U32 [--out PATH] [--full]');
    flags[args[i]] = args[++i];
  }
  if (!flags['--scenario'] || !/^(0|[1-9]\d*)$/.test(flags['--seed'] || '')) throw new Error('Usage: --scenario PATH --seed U32 [--out PATH]');
  const result = await runTrace(JSON.parse(readFileSync(flags['--scenario'], 'utf8')), Number(flags['--seed']), full);
  if (flags['--out']) writeFileSync(flags['--out'], result);
  else process.stdout.write(result);
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  cli(process.argv.slice(2)).catch(error => { console.error(error); process.exitCode = 1; });
}
