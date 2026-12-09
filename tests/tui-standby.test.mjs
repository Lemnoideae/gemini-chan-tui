import test from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

test('kitty clears hidden character and redraws after h', {timeout:15000}, async () => {
  const dir = mkdtempSync(join(tmpdir(),'gchan-standby-'));
  try {
    const child = spawn(process.execPath,['bin/gemini-chan-tui.mjs','--renderer','kitty','--lang','en','--always-show'],{env:{...process.env,GEMINI_CHAN_DATA_DIR:dir,GEMINI_CHAN_CACHE_DIR:join(dir,'frames')}});
    let output = '';
    let phase = 0;
    let before = ''; let hidden = ''; let restored = '';
    child.stdout.setEncoding('utf8');
    child.stdout.on('data', chunk => {
      output += chunk;
      if (phase === 0 && output.includes('a=p,')) {
        before = output; output = ''; phase = 1; child.stdin.write('h');
      } else if (phase === 1 && (output.includes('Waiting for Antigravity') || output.includes('Character hidden'))) {
        hidden = output; output = ''; phase = 2; child.stdin.write('h');
      } else if (phase === 2 && output.includes('a=p,')) {
        restored = output; phase = 3; child.stdin.write('q');
      }
    });
    const timer = setTimeout(()=>child.kill(),10000);
    const status = await new Promise(resolve=>child.on('close',resolve));
    clearTimeout(timer);
    assert.equal(phase,3,`status=${status} phase=${phase} tail=${JSON.stringify(output.slice(-2000))}`);
    assert.equal(status,0);
    assert.match(before,/a=p,/);
    assert.match(hidden,/a=d,d=a/);
    assert.match(hidden,/Waiting for Antigravity|Character hidden/);
    assert.match(restored,/a=p,/);
  } finally { rmSync(dir,{recursive:true,force:true}); }
});
