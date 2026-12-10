import { mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir, homedir } from 'node:os';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { execFileSync } from 'node:child_process';
const here = dirname(fileURLToPath(import.meta.url));
const spec = JSON.parse(readFileSync(join(here,'fixture-spec.json'),'utf8'));
const plugin = process.env.GEMINI_CHAN_PLUGIN_DIR || join(homedir(), '.gemini/config/plugins/gemini-chan');
const version = JSON.parse(readFileSync(join(plugin,'package.json'),'utf8')).version;
if (version !== spec.pluginVersion) throw new Error('upstream plugin version drift');
const root = mkdtempSync(join(tmpdir(),'gc-mtime-oracle-'));
const file = join(root,'file');
try {
  writeFileSync(file,'x');
  let seed = 0x12345678;
  /** @returns {number} */
  function next() { seed = (Math.imul(seed,1664525)+1013904223) >>> 0; return seed; }
  const cases = [];
  for (let i=0;i<240;i++) {
    const sec = i < 6 ? [0,1,1796819423,1796819423,1796819423,2147483647][i] : 1500000000 + (next() % 500000000);
    const ns = i < 6 ? [0,1,0,1,999999999,999999999][i] : next() % 1000000000;
    execFileSync('touch',['-m','-d',`@${sec}.${String(ns).padStart(9,'0')}`,file]);
    const nanos = statSync(file,{bigint:true}).mtimeNs;
    const actualSec = Number(nanos / 1000000000n);
    const actualNs = Number(nanos % 1000000000n);
    cases.push({sec:actualSec,nsec:actualNs,mtimeMs:statSync(file).mtimeMs});
  }
  const output = JSON.stringify({pluginVersion:version,cases},null,2)+'\n';
  const dest = process.argv.includes('--output') ? process.argv[process.argv.indexOf('--output')+1] : join(here,'mtime-vectors.json');
  if (process.argv.includes('--check')) { if (readFileSync(dest,'utf8') !== output) throw new Error('mtime vectors differ'); console.log(`mtime vectors OK: ${cases.length}`); }
  else { writeFileSync(dest,output); console.log(`wrote ${cases.length} mtime vectors`); }
} finally { rmSync(root,{recursive:true,force:true}); }
