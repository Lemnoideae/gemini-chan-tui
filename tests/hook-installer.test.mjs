import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { installUserHook, uninstallUserHook } from '../src/hook-installer.mjs';

test('installer merges only its own key and refuses corrupt JSON', () => {
  const dir = mkdtempSync(join(tmpdir(),'gchan-hooks-'));
  try {
    const path = join(dir,'hooks.json');
    writeFileSync(path, JSON.stringify({herdr:{example:1}, 'orca-status':[1,2]}));
    const opts = {hooksPath:path,hookScriptPath:"/tmp/quoted'path/hook.mjs",nodePath:process.execPath};
    installUserHook(opts);
    const first = readFileSync(path,'utf8');
    installUserHook(opts);
    assert.equal(readFileSync(path,'utf8'),first);
    const obj = JSON.parse(first);
    assert.deepEqual(obj.herdr,{example:1});
    assert.deepEqual(obj['orca-status'],[1,2]);
    for (const event of ['PreToolUse','PostToolUse']) {
      assert.equal(obj['gemini-chan-tui'][event][0].matcher,'*');
      assert.equal(obj['gemini-chan-tui'][event][0].hooks[0].timeout,5);
    }
    for (const event of ['SessionStart','PreInvocation','PostInvocation','Stop']) {
      assert.equal(obj['gemini-chan-tui'][event][0].timeout,5);
      assert.equal(obj['gemini-chan-tui'][event][0].hooks,undefined);
    }
    uninstallUserHook({hooksPath:path});
    assert.deepEqual(JSON.parse(readFileSync(path,'utf8')), {herdr:{example:1},'orca-status':[1,2]});
    writeFileSync(path,'invalid');
    assert.throws(() => installUserHook(opts));
    assert.equal(readFileSync(path,'utf8'),'invalid');
  } finally { rmSync(dir,{recursive:true,force:true}); }
});

test('hook responds neutrally and stores only classified data in isolated directory', () => {
  const dir = mkdtempSync(join(tmpdir(),'gchan-hook-'));
  try {
    const env = {...process.env,GEMINI_CHAN_DATA_DIR:dir};
    const call = (/** @type {unknown} */ data) => spawnSync(process.execPath,['bin/tui-hook.mjs'],{input:JSON.stringify(data),encoding:'utf8',env});
    const res = call({hookEventName:'PreToolUse',conversationId:'abc',toolCall:{name:'write_file',args:{path:'/private/secret.md'}}});
    assert.equal(res.status,0); assert.equal(res.stdout,'{"decision":"ask"}\n');
    const path = join(dir,'tui-hook-hint.json');
    const text = readFileSync(path,'utf8');
    assert.ok(!text.includes('/private/secret.md'));
    assert.equal(JSON.parse(text).conversations.abc.phase,'notes');
    assert.equal(statSync(path).mode & 0o777,0o600);
    assert.equal(call({hookEventName:'Stop',conversationId:'abc',fullyIdle:false}).stdout,'{"decision":""}\n');
    assert.equal(JSON.parse(readFileSync(path,'utf8')).conversations.abc.backgroundTasksActive,true);
    const broken = spawnSync(process.execPath,['bin/tui-hook.mjs'],{input:'not-json',encoding:'utf8',env});
    assert.equal(broken.status,0); assert.equal(broken.stdout,'{}\n');
  } finally { rmSync(dir,{recursive:true,force:true}); }
});
