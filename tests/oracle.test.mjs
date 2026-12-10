import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { mulberry32 } from './oracle/prng.mjs';

const cli = fileURLToPath(new URL('./oracle/trace.mjs', import.meta.url));
const dir = fileURLToPath(new URL('./oracle/scenarios/', import.meta.url));
const plugin = process.env.GEMINI_CHAN_PLUGIN_DIR || join(homedir(), '.gemini/config/plugins/gemini-chan');
const runtime = process.env.GEMINI_CHAN_DATA_DIR || join(homedir(), '.antigravity-gemini-chan');

/** @param {string} name @param {number} seed @param {string[]} [flags] @param {NodeJS.ProcessEnv} [env] */
function trace(name, seed, flags = [], env = process.env) {
  const result = spawnSync(process.execPath, [...flags, cli, '--scenario', join(dir, name), '--seed', String(seed)], { encoding: 'utf8', env: { ...env, GEMINI_CHAN_PLUGIN_DIR: plugin } });
  assert.equal(result.status, 0, result.stderr);
  return result.stdout;
}
/** @param {string} data */
const rows = data => data.trim().split('\n').map(line => JSON.parse(line));

test('mulberry32 u32 test vectors', () => {
  for (const [seed, expected] of /** @type {[number,number[]][]} */ ([
    [0, [1144304738,1416247,958946056,627933444,2007157716,2340967985,2642484575,2787370982]],
    [1, [2693262067,11749833,2265367787,4213581821,4159151403,1207330352,2632122864,3095568220]],
    [0xdeadbeef, [4043151706,1147597007,3315858022,1538288752,2042435954,3600176436,484360372,1362401224]]
  ])) {
    const next = mulberry32(seed);
    assert.deepEqual(Array.from({ length: 8 }, next), expected);
  }
});

test('all traces are byte-identical across three processes and seeds matter', () => {
  const files = readdirSync(dir).filter(name => name.endsWith('.json')).sort();
  assert.ok(files.length >= 5);
  for (const file of files) {
    const first = trace(file, 1);
    assert.ok(first.endsWith('\n'));
    assert.equal(trace(file, 1), first, file);
    assert.equal(trace(file, 1), first, file);
  }
  assert.notEqual(trace('interactions.json', 1), trace('interactions.json', 2));
});

test('scenarios exercise the intended state machine paths', () => {
  const work = rows(trace('work.json', 1));
  assert.equal(work[0].pose, 'coding');
  assert.notEqual(work[1].pose, 'coding');
  assert.equal(work[2].pose, 'reading');
  assert.equal(work[3].pose, 'done');
  const interactions = rows(trace('interactions.json', 1)).map(x => x.pose);
  for (const pose of ['petting', 'pout_turn', 'sweat', 'eat_tokens']) assert.ok(interactions.includes(pose), pose);
  const quota = rows(trace('quota.json', 1));
  assert.equal(quota[0].quota.lowQuota, true);
  assert.equal(quota[1].quota.resetTriggered, true);
  assert.equal(quota[1].pose, 'reset_hype');
  const routineRows = rows(trace('routine.json', 1));
  const routine = routineRows.map(x => x.pose);
  for (const pose of ['bedtime_blanket', 'sleeping', 'morning_stretch']) assert.ok(routine.includes(pose), pose);
  assert.equal(routineRows.find(x => x.context)?.context.percent, 25);
  const loop = rows(trace('transition-loop.json', 1));
  const immediate = rows(trace('transition-immediate.json', 1));
  assert.equal(loop[1].pose, 'idle');
  assert.equal(loop[1].pendingPose, 'coding');
  assert.equal(loop[3].pose, 'coding');
  assert.equal(immediate[1].pose, 'coding');
});

test('CLI output file matches stdout and rejects invalid seeds', () => {
  const temp = mkdtempSync(join(tmpdir(), 'oracle-output-test-'));
  try {
    const out = join(temp, 'trace.ndjson');
    const result = spawnSync(process.execPath, [cli, '--scenario', join(dir, 'quota.json'), '--seed', '1', '--out', out], { encoding: 'utf8', env: { ...process.env, GEMINI_CHAN_PLUGIN_DIR: plugin } });
    assert.equal(result.status, 0, result.stderr);
    assert.equal(result.stdout, '');
    assert.equal(readFileSync(out, 'utf8'), trace('quota.json', 1));
    const bad = spawnSync(process.execPath, [cli, '--scenario', join(dir, 'quota.json'), '--seed', '4294967296'], { encoding: 'utf8' });
    assert.notEqual(bad.status, 0);
  } finally { rmSync(temp, { recursive: true, force: true }); }
});

test('trace runs without child permission or writes outside temporary root', () => {
  const temp = mkdtempSync(join(tmpdir(), 'oracle-permission-test-'));
  const before = existsSync(runtime) ? statSync(runtime).mtimeMs : null;
  try {
    // Node's permission model denies child processes and writes except under temp.
    // The trace also rejects child-process attempts even if callers catch errors.
    for (const file of readdirSync(dir).filter(name => name.endsWith('.json'))) {
      trace(file, 1, ['--permission', '--allow-fs-read=*', `--allow-fs-write=${temp}/*`], { ...process.env, TMPDIR: temp });
    }
    assert.equal(existsSync(runtime) ? statSync(runtime).mtimeMs : null, before);
  } finally {
    rmSync(temp, { recursive: true, force: true });
  }
});
