import test from 'node:test';
import assert from 'node:assert/strict';
import { createAntigravityDetector } from '../src/antigravity-presence.mjs';

test('process detection excludes self and TUI and supports freshness fallback', () => {
  const detect = createAntigravityDetector({checkIntervalMs:0,selfPids:[22],scanProc:()=>[
    {pid:22,comm:'agy',argv:['agy']},
    {pid:23,comm:'node',argv:['node','gemini-chan-tui']},
    {pid:24,comm:'node',argv:['/opt/antigravity-cli']}
  ]});
  assert.equal(detect(100),true);
  const absent = createAntigravityDetector({checkIntervalMs:0,scanProc:()=>null});
  assert.equal(absent(20000,{updatedAt:10000}),true);
  assert.equal(absent(30000,{updatedAt:10000}),false);
});
