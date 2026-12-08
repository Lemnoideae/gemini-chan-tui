import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { readJson, writeJsonAtomic } from './paths.mjs';

const MANIFEST_VERSION = 1;
export const DEFAULT_FPS = 24;
export const DEFAULT_SIZE = 256;

/**
 * Load actions.json from the installed gemini-chan plugin.
 * @param {string} pluginDir
 * @returns {import('./types.d.ts').ActionDef[]}
 */
export function loadActions(pluginDir) {
  const actionsPath = join(pluginDir, 'sidecars', 'gemini_chan', 'actions.json');
  const actions = readJson(actionsPath);
  if (!Array.isArray(actions)) {
    throw new Error(`Could not read actions.json at ${actionsPath}`);
  }
  return /** @type {import('./types.d.ts').ActionDef[]} */ (actions);
}

/**
 * Extract transparent PNG frames from each bundled VP9 WebM clip using ffmpeg.
 * Must pass `-c:v libvpx-vp9` before `-i` so VP9 alpha_mode=1 is preserved.
 * @param {{
 *   pluginDir: string;
 *   cacheDir: string;
 *   fps?: number;
 *   size?: number;
 *   force?: boolean;
 *   onProgress?: (index: number, total: number, id: string, frames: number) => void;
 * }} options
 * @returns {import('./types.d.ts').ExtractFrameResult[]}
 */
export function extractWebmFrames({
  pluginDir,
  cacheDir,
  fps = DEFAULT_FPS,
  size = DEFAULT_SIZE,
  force = false,
  onProgress
}) {
  const actions = loadActions(pluginDir);
  const videoDir = join(pluginDir, 'assets', 'videos');
  mkdirSync(cacheDir, { recursive: true, mode: 0o755 });

  /** @type {import('./types.d.ts').ExtractFrameResult[]} */
  const results = [];
  for (let i = 0; i < actions.length; i++) {
    const action = actions[i];
    const webmPath = join(videoDir, `${action.id}.webm`);
    if (!existsSync(webmPath)) {
      results.push({ id: action.id, status: 'missing-webm', frames: 0 });
      continue;
    }

    const actionCacheDir = join(cacheDir, action.id);
    const manifestPath = join(actionCacheDir, '.manifest.json');
    const existing = /** @type {import('./types.d.ts').FrameManifest | null} */ (readJson(manifestPath));

    if (
      !force &&
      existing?.version === MANIFEST_VERSION &&
      existing?.fps === fps &&
      existing?.size === size &&
      Array.isArray(existing.frames) &&
      existing.frames.length > 0 &&
      existing.frames.every(f => existsSync(join(actionCacheDir, f)))
    ) {
      results.push({ id: action.id, status: 'cached', frames: existing.frames.length });
      continue;
    }

    if (existsSync(actionCacheDir)) {
      rmSync(actionCacheDir, { recursive: true, force: true });
    }
    mkdirSync(actionCacheDir, { recursive: true, mode: 0o755 });

    const outPattern = join(actionCacheDir, '%03d.png');
    const vf = `fps=${fps},crop=400:360:120:0,pad=400:400:0:20:color=0x00000000,scale=${size}:${size}:flags=lanczos`;

    execFileSync(
      'ffmpeg',
      [
        '-v', 'error',
        '-y',
        '-c:v', 'libvpx-vp9',
        '-i', webmPath,
        '-vf', vf,
        '-pix_fmt', 'rgba',
        outPattern
      ],
      { stdio: ['ignore', 'ignore', 'pipe'] }
    );

    const frames = readdirSync(actionCacheDir)
      .filter(name => /^\d+\.png$/.test(name))
      .sort();

    if (!frames.length) {
      throw new Error(`ffmpeg produced 0 frames for ${action.id}`);
    }

    writeJsonAtomic(manifestPath, {
      version: MANIFEST_VERSION,
      fps,
      size,
      frames
    });

    onProgress?.(i + 1, actions.length, action.id, frames.length);
    results.push({ id: action.id, status: 'extracted', frames: frames.length });
  }

  return results;
}

/**
 * Resolve ordered PNG frame paths and per-frame delay for an action.
 * Prefers extracted WebM frames in cacheDir and falls back to bundled 2-frame PNGs.
 * @param {import('./types.d.ts').ActionDef | undefined} action
 * @param {{ pluginDir: string; cacheDir?: string; frameCacheDir?: string }} paths
 * @returns {import('./types.d.ts').ResolvedActionFrames}
 */
export function resolveActionFrames(action, { pluginDir, cacheDir, frameCacheDir }) {
  const resolvedCacheDir = cacheDir || frameCacheDir;
  if (resolvedCacheDir && action) {
    const actionCacheDir = join(resolvedCacheDir, action.id);
    const manifest = /** @type {import('./types.d.ts').FrameManifest | null} */ (readJson(join(actionCacheDir, '.manifest.json')));
    if (manifest?.version === MANIFEST_VERSION && Array.isArray(manifest.frames) && manifest.frames.length > 0) {
      const paths = manifest.frames
        .map(name => join(actionCacheDir, name))
        .filter(filePath => existsSync(filePath));
      if (paths.length > 0) {
        const rate = action.playbackRate !== undefined && Number.isFinite(action.playbackRate) && action.playbackRate > 0 ? action.playbackRate : 1;
        const frameMs = Math.max(16, 1000 / ((manifest.fps || DEFAULT_FPS) * rate));
        return { paths, frameMs, source: 'webm-cache' };
      }
    }
  }

  const statesDir = join(pluginDir, 'assets', 'states');
  const fallback = (action?.frames || ['idle_01.png', 'idle_02.png'])
    .map(name => join(statesDir, name))
    .filter(filePath => existsSync(filePath));

  return {
    paths: fallback,
    frameMs: action?.frameMs || 450,
    source: 'static-png'
  };
}
