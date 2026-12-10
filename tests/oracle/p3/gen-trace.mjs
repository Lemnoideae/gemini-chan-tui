// Regenerate pinned full-mode traces in fresh processes, one scenario and seed at a time.
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
const repo = join(dirname(fileURLToPath(import.meta.url)), '../../..');
const scenarioDir = join(repo, 'tests/oracle/scenarios');
const plugin = process.env.GEMINI_CHAN_PLUGIN_DIR || join(homedir(), '.gemini', 'config', 'plugins', 'gemini-chan');
const version = JSON.parse(readFileSync(join(plugin, 'package.json'), 'utf8')).version;
if (version !== '1.2.0') throw new Error(`expected plugin 1.2.0, got ${version}`);
const seeds = [1, 42, 0xdeadbeef];
/** @type {{scenario:string,seed:number,ndjson:string}[]} */
const traces = [];
for (const name of readdirSync(scenarioDir).filter(name => name.endsWith('.json')).sort()) {
  for (const seed of seeds) {
    const child = spawnSync(process.execPath, [join(repo, 'tests/oracle/trace.mjs'), '--scenario', join(scenarioDir, name), '--seed', String(seed), '--full'], {encoding:'utf8', env:{...process.env, GEMINI_CHAN_PLUGIN_DIR:plugin}});
    if (child.error || child.status !== 0) throw new Error(`${name}/${seed}: ${child.error ?? child.stderr}`);
    if (!child.stdout.endsWith('\n')) throw new Error(`${name}/${seed}: missing newline`);
    traces.push({scenario:name,seed,ndjson:child.stdout});
  }
}
const output = JSON.stringify({pluginVersion:version,seeds,traces},null,1) + '\n';
const dest = process.argv.includes('--output') ? process.argv[process.argv.indexOf('--output') + 1] : join(repo, 'crates/gc-engine/tests/vectors/trace.json');
if (process.argv.includes('--check')) {
  if (readFileSync(dest,'utf8') !== output) throw new Error('full trace vectors differ');
  console.log(`full trace vectors OK: ${traces.length}`);
} else {
  writeFileSync(dest,output);
  console.log(`wrote ${traces.length} full traces`);
}
