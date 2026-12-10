// Per-frame CPU cost of decodePng and renderHalfblock for one action's frames.
// Usage: node bench/probes/decode_bench.mjs [action=idle] [cols=200] [rows=56] [scale=4x]
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { getPaths } from '../../src/paths.mjs';
import { decodePng } from '../../src/png.mjs';
import { renderHalfblock } from '../../src/render-halfblock.mjs';

const action = process.argv[2] || 'idle';
const [cols, rows] = [Number(process.argv[3] || 200), Number(process.argv[4] || 56)];
const scale = process.argv[5] || '4x';
const dir = join(getPaths().frameCacheDir, action);
const files = readdirSync(dir).filter(f => f.endsWith('.png')).sort().map(f => join(dir, f));
if (!files.length) throw new Error(`no frames under ${dir}`);
const bytes = files.map(f => readFileSync(f));
const avgKiB = bytes.reduce((sum, b) => sum + b.length, 0) / bytes.length / 1024;

let t = performance.now();
const pngs = bytes.map(b => decodePng(b));
const decodeMs = (performance.now() - t) / pngs.length;
t = performance.now();
for (const png of pngs) renderHalfblock(png, cols, rows, { scale });
const renderMs = (performance.now() - t) / pngs.length;

console.log(`action=${action} frames=${files.length} avg_png=${avgKiB.toFixed(0)}KiB`);
console.log(`decodePng=${decodeMs.toFixed(2)}ms renderHalfblock(${cols}x${rows},${scale})=${renderMs.toFixed(2)}ms per frame; 24fps budget=41.7ms`);
