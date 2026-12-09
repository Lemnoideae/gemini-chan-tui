import { execFileSync } from 'node:child_process';
import { closeSync, existsSync, mkdirSync, openSync, readSync, readdirSync, rmSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { getPaths, readJson, writeJsonAtomic } from './paths.mjs';

const assetResolver = /** @type {import('./types.d.ts').PluginAssetResolverModule} */ (await import(pathToFileURL(join(getPaths().pluginDir, 'scripts', 'asset-resolver.mjs')).href));

/** @param {{pluginDir: string, skinPacksDir: string}} paths */
export function discoverSkins(paths) {
  return assetResolver.discoverSkinPacks([join(paths.pluginDir, 'assets', 'skins'), paths.skinPacksDir], () => {});
}
export const resolveActiveSkinId = assetResolver.resolveActiveSkinId;

/** @param {string} path */
function pngDimensions(path) {
  let fd;
  try {
    fd = openSync(path, 'r');
    const header = Buffer.alloc(24);
    if (readSync(fd, header, 0, header.length, 0) !== 24 || !header.subarray(0, 8).equals(Buffer.from([137,80,78,71,13,10,26,10]))) return { width: 512, height: 512 };
    const width = header.readUInt32BE(16), height = header.readUInt32BE(20);
    return width && height ? { width, height } : { width: 512, height: 512 };
  } catch { return { width: 512, height: 512 }; }
  finally { if (fd !== undefined) closeSync(fd); }
}
/** @param {unknown} value */
export function isSkinSelection(value) {
  return typeof value === 'string' && /^[a-z0-9][a-z0-9_-]{0,39}$/.test(value) && !/[\r\n]/.test(value);
}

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
 *   skinPacksDir?: string;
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
  skinPacksDir = getPaths().skinPacksDir,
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
  const entries = actions.map(action => ({ id: action.id, webmPath: join(videoDir, `${action.id}.webm`), cache: join(cacheDir, action.id), skin: false }));
  for (const pack of discoverSkins({ pluginDir, skinPacksDir }).values()) {
    for (const [id, override] of Object.entries(pack.actions)) {
      const media = override.video && pack.files.get(override.video);
      if (media) entries.push({ id: `${pack.id}/${id}`, webmPath: media.path, cache: join(cacheDir, '_skins', pack.id, id), skin: true });
    }
  }
  for (let i = 0; i < entries.length; i++) {
    const action = entries[i];
    const webmPath = action.webmPath;
    if (!existsSync(webmPath)) {
      results.push({ id: action.id, status: 'missing-webm', frames: 0 });
      continue;
    }

    const webmStat = statSync(webmPath);
    const actionCacheDir = action.cache;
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
    let standard = true;
    if (action.skin) {
      const probe = execFileSync('ffprobe', ['-v', 'error', '-select_streams', 'v:0', '-show_entries', 'stream=width,height', '-of', 'csv=s=x:p=0', webmPath], { encoding: 'utf8' }).trim();
      if (!/^\d+x\d+$/.test(probe)) throw new Error(`Could not probe ${webmPath}`);
      standard = probe === '640x360';
    }
    const transform = standard ? `crop=560:360:40:0,scale=${width}:${height}:flags=lanczos` : `scale=${width}:${height}:force_original_aspect_ratio=decrease,format=rgba,pad=${width}:${height}:(ow-iw)/2:(oh-ih)/2:color=0x00000000`;
    const vf = `fps=${fps},${transform}`;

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
      ...(standard ? { crop: { x: 40, y: 0, w: 560, h: 360 } } : {}),
      sourceMtimeMs: webmStat.mtimeMs,
      sourceSize: webmStat.size,
      frames
    });

    onProgress?.(i + 1, entries.length, action.id, frames.length);
    results.push({ id: action.id, status: 'extracted', frames: frames.length });
  }

  return results;
}

/**
 * Resolve ordered PNG frame paths and per-frame delay for an action.
 * Prefers extracted WebM frames in cacheDir and falls back to bundled 2-frame PNGs.
 * @param {import('./types.d.ts').ActionDef | undefined} action
 * @param {{ pluginDir: string; cacheDir?: string; frameCacheDir?: string }} paths
 * @param {{skinPack?: import('./types.d.ts').SkinPack}} [options]
 * @returns {import('./types.d.ts').ResolvedActionFrames}
 */
export function resolveActionFrames(action, { pluginDir, cacheDir, frameCacheDir }, { skinPack } = {}) {
  const resolvedCacheDir = cacheDir || frameCacheDir;
  const override = action && skinPack?.actions[action.id];
  if (action && skinPack && override) {
    if (override.video && resolvedCacheDir) {
      const skinRoot = join(resolvedCacheDir, '_skins', skinPack.id);
      const cached = resolveActionFrames(action, { pluginDir, cacheDir: skinRoot });
      if (cached.source === 'webm-cache') return cached;
    }
    const frames = (override.frames || []).flatMap(name => {
      const file = skinPack.files.get(name)?.path;
      return file && existsSync(file) ? [file] : [];
    });
    if (frames.length) {
      const { width, height } = pngDimensions(frames[0]);
      return { paths: frames, frameMs: action.frameMs || 450, source: 'static-png', width, height, cropKind: width > height ? 'wide' : 'square' };
    }
  }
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
