// Fill the halfblock renderer caches with distinct frames and report memory per stage.
// Usage: node --expose-gc bench/probes/halfblock_probe.mjs [cols=200] [rows=56] [scale=4x] [frames=640]
// Frames come from getPaths().frameCacheDir (GEMINI_CHAN_CACHE_DIR override), skins excluded.
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { getPaths } from '../../src/paths.mjs';
import { createHalfblockRenderer } from '../../src/render-halfblock.mjs';
import { decodePng } from '../../src/png.mjs';

const [cols, rows] = [Number(process.argv[2] || 200), Number(process.argv[3] || 56)];
const scale = process.argv[4] || '4x';
const limit = Number(process.argv[5] || 640);
const dir = getPaths().frameCacheDir;
const frames = readdirSync(dir, { recursive: true })
  .map(String)
  .filter(p => p.endsWith('.png') && !p.startsWith('_skins'))
  .sort()
  .map(p => join(dir, p));
if (!frames.length) throw new Error(`no frames under ${dir}; run gemini-chan-tui --extract-frames first`);

const mib = (/** @type {number} */ n) => (n / 1048576).toFixed(1);
const report = (/** @type {string} */ label) => {
  globalThis.gc?.();
  const m = process.memoryUsage();
  console.log(`${label.padEnd(20)} rss=${mib(m.rss)} heapUsed=${mib(m.heapUsed)} external=${mib(m.external)} arrayBuffers=${mib(m.arrayBuffers)} MiB`);
};

if (!globalThis.gc) console.warn('warning: run with --expose-gc for stable numbers');
report('baseline');
const sample = decodePng(readFileSync(frames[0]));
console.log(`decoded png: ${sample.width}x${sample.height}, pixel buffer ${mib(sample.data.byteLength)} MiB`);
const renderer = createHalfblockRenderer();
const checkpoints = new Set([160, 320, 640].filter(n => n <= limit));
let chars = 0;
for (let i = 0; i < limit && i < frames.length; i++) {
  const lines = renderer.renderFrame(frames[i], cols, rows, { scale });
  if (i < 20) chars += lines.reduce((sum, line) => sum + line.length, 0);
  if (i === 19) console.log(`avg frame string: ${(chars / 20 / 1024).toFixed(0)} K chars (${rows} lines)`);
  if (checkpoints.has(i + 1)) report(`after ${i + 1} frames`);
}
