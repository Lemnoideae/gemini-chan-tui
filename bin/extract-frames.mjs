#!/usr/bin/env node
import { DEFAULT_FPS, DEFAULT_SIZE, extractWebmFrames } from '../src/frames.mjs';
import { getPaths } from '../src/paths.mjs';

const rawArgs = process.argv.slice(2);
let force = false;
let fps = DEFAULT_FPS;
let size = DEFAULT_SIZE;

/**
 * @param {string} val
 * @param {string} flag
 * @returns {number}
 */
function parsePositiveInt(val, flag) {
  const num = Number.parseInt(val, 10);
  if (!Number.isFinite(num) || num <= 0) {
    process.stderr.write(`Invalid value for ${flag}: ${val}\n`);
    process.exit(2);
  }
  return num;
}

for (let i = 0; i < rawArgs.length; i++) {
  const arg = rawArgs[i];
  if (arg === '--force') {
    force = true;
  } else if (arg === '--fps' && rawArgs[i + 1]) {
    fps = parsePositiveInt(rawArgs[++i], '--fps');
  } else if (arg.startsWith('--fps=')) {
    fps = parsePositiveInt(arg.slice('--fps='.length), '--fps');
  } else if (arg === '--size' && rawArgs[i + 1]) {
    size = parsePositiveInt(rawArgs[++i], '--size');
  } else if (arg.startsWith('--size=')) {
    size = parsePositiveInt(arg.slice('--size='.length), '--size');
  } else {
    process.stderr.write(`Unknown option: ${arg}\n`);
    process.exit(2);
  }
}

const { pluginDir, frameCacheDir, skinPacksDir } = getPaths();

const results = extractWebmFrames({
  pluginDir,
  cacheDir: frameCacheDir,
  skinPacksDir,
  fps,
  size,
  force,
  /** @type {(index: number, total: number, id: string, frames: number) => void} */
  onProgress: (index, total, id, frames) => {
    process.stdout.write(`[${index}/${total}] ${id}: ${frames} frames (${fps}fps)\n`);
  }
});

const extracted = results.filter(r => r.status === 'extracted').length;
const cached = results.filter(r => r.status === 'cached').length;
const missing = results.filter(r => r.status === 'missing-webm').length;

process.stdout.write(
  `Done. fps=${fps}, size=${size}, extracted=${extracted}, cached=${cached}, missing=${missing}, dir=${frameCacheDir}\n`
);
