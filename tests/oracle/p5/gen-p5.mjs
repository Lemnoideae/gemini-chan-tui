// Generate deterministic reference cases using the existing Python overlay.
import {execFileSync} from 'node:child_process';
import {mkdirSync, readFileSync, writeFileSync} from 'node:fs';
import {dirname, join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {validateOverlayPatch} from '../../../src/overlay-bridge.mjs';
import {realCases} from './real-snapshots.mjs';

const root = join(dirname(fileURLToPath(import.meta.url)), '../../..');
const output = execFileSync('python3', ['-B', join(root, 'tests/oracle/p5/reference.py')], {encoding:'utf8', maxBuffer: 8 * 1024 * 1024});
const path = join(root, 'crates/gc-overlay/tests/vectors/reference.json');
let seed = 0x505057;
/** @param {number} n */
function random(n) { seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0; return seed % n; }
/** @type {unknown[]} */
const values = [null, true, false, 0, 119.5, 220, 481, -700.5, 10001, 'always', 'click', 'hidden', 'bad', [], {}, {marginX:-12.5, marginY:33.5}, {marginX:'3', marginY:0}];
const fields = ['size','marginX','marginY','anchor','layer','shadow','ctxReadout','ctxPos','quotaPos','showCharacter','showBubble','alwaysShow','ctxRingDisplay','quotaRingDisplay','showCtx','showQuota','futureSetting'];
const configCases = Array.from({length:600}, () => {
  /** @type {Record<string, unknown>} */
  const raw = {};
  for (let i = 0; i < 7; i++) raw[fields[random(fields.length)]] = values[random(values.length)];
  /** @type {import('../../../src/types.d.ts').OverlayConfig} */
  const current = {ctxRingDisplay: random(2) ? 'click' : 'always', quotaRingDisplay: random(2) ? 'click' : 'hidden'};
  return {raw, current, expected:validateOverlayPatch(raw, current)};
});
const configPath = join(root, 'crates/gc-overlay/tests/vectors/config.json');
const configOutput = JSON.stringify(configCases) + '\n';
const realPath = join(root, 'crates/gc-overlay/tests/vectors/real.json');
const realOutput = JSON.stringify(await realCases()) + '\n';
const textPath = join(root, 'crates/gc-overlay/tests/vectors/text.json');
const textOutput = execFileSync('python3', ['-B', join(root, 'tests/oracle/p5/text-reference.py')], {encoding:'utf8', maxBuffer: 8 * 1024 * 1024});
if (process.argv.includes('--check')) {
  if (readFileSync(path, 'utf8') !== output || readFileSync(configPath, 'utf8') !== configOutput || readFileSync(realPath, 'utf8') !== realOutput || readFileSync(textPath, 'utf8') !== textOutput) throw new Error('P5 vectors differ');
  console.log('P5 reference vectors OK');
} else {
  mkdirSync(dirname(path), {recursive:true});
  writeFileSync(path, output);
  writeFileSync(configPath, configOutput);
  writeFileSync(realPath, realOutput);
  writeFileSync(textPath, textOutput);
  console.log('wrote P5 reference vectors');
}
