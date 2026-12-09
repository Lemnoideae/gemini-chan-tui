import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, rmSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { readJson, writeJsonAtomic } from './paths.mjs';

const MANIFEST_VERSION = 2;
export const DEFAULT_FPS = 24;
export const DEFAULT_WIDTH = 392;
export const DEFAULT_HEIGHT = 252;
// The legacy --size option specifies output width; preserve the wide aspect ratio.
export const DEFAULT_SIZE = DEFAULT_WIDTH;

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
 *   width?: number;
 *   height?: number;
 *   force?: boolean;
 *   onProgress?: (index: number, total: number, id: string, frames: number) => void;
 * }} options
 * @returns {import('./types.d.ts').ExtractFrameResult[]}
 */
export function extractWebmFrames({
  pluginDir,
  cacheDir,
  fps = DEFAULT_FPS,
  size,
  width = size ?? DEFAULT_WIDTH,
  height = Math.max(1, Math.round(width * DEFAULT_HEIGHT / DEFAULT_WIDTH)),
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

    const webmStat = statSync(webmPath);
    const actionCacheDir = join(cacheDir, action.id);
    const manifestPath = join(actionCacheDir, '.manifest.json');
    const existing = /** @type {import('./types.d.ts').FrameManifest | null} */ (readJson(manifestPath));

    if (
      !force &&
      existing?.version === MANIFEST_VERSION &&
      existing?.fps === fps &&
      existing?.width === width &&
      existing?.height === height &&
      (existing.sourceSize === undefined || existing.sourceSize === webmStat.size) &&
      (existing.sourceMtimeMs === undefined || existing.sourceMtimeMs === webmStat.mtimeMs) &&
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
    const vf = `fps=${fps},crop=560:360:40:0,scale=${width}:${height}:flags=lanczos`;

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
      width,
      height,
      crop: { x: 40, y: 0, w: 560, h: 360 },
      sourceMtimeMs: webmStat.mtimeMs,
      sourceSize: webmStat.size,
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
    if ((manifest?.version === 1 || manifest?.version === 2) && Array.isArray(manifest.frames) && manifest.frames.length > 0) {
      const paths = manifest.frames
        .map(name => join(actionCacheDir, name))
        .filter(filePath => existsSync(filePath));
      if (paths.length > 0) {
        const rate = action.playbackRate !== undefined && Number.isFinite(action.playbackRate) && action.playbackRate > 0 ? action.playbackRate : 1;
        const frameMs = Math.max(16, 1000 / ((manifest.fps || DEFAULT_FPS) * rate));
        const wide = manifest.version === 2;
        return { paths, frameMs, source: 'webm-cache', width: manifest.width || (wide ? DEFAULT_WIDTH : 256), height: manifest.height || (wide ? DEFAULT_HEIGHT : 256), cropKind: wide ? 'wide' : 'square' };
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
    source: 'static-png',
    width: 512,
    height: 512,
    cropKind: 'square'
  };
}
