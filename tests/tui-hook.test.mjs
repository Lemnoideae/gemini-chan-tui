import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, symlinkSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { buildHint, tasksPathFromTranscript } from '../bin/tui-hook.mjs';

test('hook pure functions handle aliases and task lifetime', () => {
  assert.equal(tasksPathFromTranscript('/workspace/.system_generated/logs/transcript.jsonl'),'/workspace/.system_generated/tasks');
  assert.equal(tasksPathFromTranscript('/private/file.txt'),null);
  const work = buildHint({hook_event_name:'PreToolUse',conversation_id:'abc',tool_name:'bash',tool_input:{command:'rg private-secret'}},null,100);
  assert.ok(work); assert.equal(work.conversations.abc.phase,'searching');
  assert.ok(!JSON.stringify(work).includes('private-secret'));
  const stop = buildHint({hookEventName:'Stop',conversationId:'abc',fullyIdle:false},work,101);
  assert.ok(stop); assert.equal(stop.conversations.abc.backgroundTasksActive,true);
  const next = buildHint({hookEventName:'PreInvocation',conversationId:'abc',invocationNum:0},stop,102);
  assert.ok(next); assert.equal(next.conversations.abc.backgroundTasksActive,false);
});

test('hook CLI aliases respond neutrally and never persist raw arguments', () => {
  const dir = mkdtempSync(join(tmpdir(),'gchan-hook-alias-'));
  try {
    const env = {...process.env,GEMINI_CHAN_DATA_DIR:dir};
    for (const [event, expected] of [['PreToolUse','{"decision":"ask"}\n'],['Stop','{"decision":""}\n'],['SessionStart','{}\n']]) {
      const res = spawnSync(process.execPath,['bin/tui-hook.mjs'], {env,encoding:'utf8',input:JSON.stringify({hook_event_name:event,conversation_id:'abc',tool_name:'write_file',tool_input:{path:'/private/secret.md'}})});
      assert.equal(res.status,0); assert.equal(res.stdout,expected);
    }
    const command = spawnSync(process.execPath,['bin/tui-hook.mjs'], {env,encoding:'utf8',input:JSON.stringify({hook_event_name:'PreToolUse',conversation_id:'abc',tool_name:'bash',tool_input:{command:'rg private-secret'}})});
    assert.equal(command.status,0);
    const persisted = readFileSync(join(dir,'tui-hook-hint.json'),'utf8');
    assert.ok(!persisted.includes('/private/secret.md'));
    assert.ok(!persisted.includes('private-secret'));
  } finally { rmSync(dir,{recursive:true,force:true}); }
});

test('hook CLI runs when invoked via a symlink', () => {
  const dir = mkdtempSync(join(tmpdir(),'gchan-hook-link-'));
  try {
    const linkPath = join(dir, 'tui-hook');
    symlinkSync(resolve('bin/tui-hook.mjs'), linkPath);
    const res = spawnSync(process.execPath, [linkPath], {
      env: { ...process.env, GEMINI_CHAN_DATA_DIR: dir },
      encoding: 'utf8',
      input: JSON.stringify({ hookEventName: 'PreToolUse', conversationId: 'abc', toolName: 'read_file', args: { path: '/tmp/foo.ts' } })
    });
    assert.equal(res.status, 0);
    assert.equal(res.stdout, '{"decision":"ask"}\n');
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
