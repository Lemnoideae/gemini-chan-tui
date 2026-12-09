import { mkdirSync, readFileSync, renameSync, unlinkSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';

/**
 * Resolve runtime, plugin, and cache paths using environment overrides when set.
 * @returns {import('./types.d.ts').CompanionPaths}
 */
export function getPaths() {
  const home = homedir();
  const pluginDir = process.env.GEMINI_CHAN_PLUGIN_DIR || join(home, '.gemini', 'config', 'plugins', 'gemini-chan');
  const runtimeDir = process.env.GEMINI_CHAN_DATA_DIR || join(home, '.antigravity-gemini-chan');
  const frameCacheDir = process.env.GEMINI_CHAN_CACHE_DIR || join(home, '.cache', 'gemini-chan-tui', 'frames');

  return {
    pluginDir,
    runtimeDir,
    skinPacksDir: join(runtimeDir, 'packs', 'skins'),
    hookStatePath: join(runtimeDir, 'state.json'),
    hookHintPath: join(runtimeDir, 'tui-hook-hint.json'),
    overlayConfigPath: join(runtimeDir, 'overlay-config.json'),
    overlayPidPath: join(runtimeDir, 'overlay.pid'),
    quotaSnapshotPath: join(runtimeDir, 'quota-snapshot.json'),
    routineGreetingsPath: join(runtimeDir, 'routine-greetings.json'),
    telemetryPath: join(runtimeDir, 'cli-telemetry.json'),
    tuiConfigPath: join(runtimeDir, 'tui-config.json'),
    customQuotesPath: join(runtimeDir, 'custom-quotes.json'),
    frameCacheDir
  };
}

/**
 * Safely parse a JSON file, returning null when missing or invalid.
 * @template [T=unknown]
 * @param {string} filePath
 * @returns {T | null}
 */
export function readJson(filePath) {
  try {
    return JSON.parse(readFileSync(filePath, 'utf8'));
  } catch {
    return null;
  }
}

/**
 * Atomically write JSON to disk with restrictive permissions.
 * @param {string} filePath
 * @param {unknown} value
 * @returns {void}
 */
export function writeJsonAtomic(filePath, value) {
  const dir = dirname(filePath);
  mkdirSync(dir, { recursive: true, mode: 0o700 });
  const tmpPath = `${filePath}.${process.pid}.${Math.random().toString(36).slice(2)}.tmp`;
  try {
    writeFileSync(tmpPath, JSON.stringify(value) + '\n', { mode: 0o600 });
    renameSync(tmpPath, filePath);
  } catch (err) {
    try {
      unlinkSync(tmpPath);
    } catch {}
    throw err;
  }
}
