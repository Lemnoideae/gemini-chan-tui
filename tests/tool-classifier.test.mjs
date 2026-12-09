import test from 'node:test';
import assert from 'node:assert/strict';
import { classifyToolCall, normalizeToolName, WORK_POOLS } from '../src/tool-classifier.mjs';

test('classifies tools without returning paths or commands', () => {
  assert.equal(normalizeToolName('mcp:foo:WRITE_FILE'), 'write_file');
  assert.equal(normalizeToolName(null), '');
  for (const [path, phase, category] of [['/private/README.md','notes','write-doc'],['/private/build.json','wrench','write-config'],['/private/main.rs','coding','write-code'],['/private/unknown','coding','write-code']]) {
    assert.deepEqual(classifyToolCall({toolName:'write_file', args:{path}}), {tool:'write_file',phase,category});
  }
  for (const [command, phase, category] of [['env X=y timeout 5 rg secret','searching','cmd-search'],['git status','reading','cmd-read'],['npm test','running','cmd-run'],['sudo npm install','wrench','cmd-wrench'],['ast-grep run --update-all','wrench','cmd-wrench'],['bash -c "git log"','searching','cmd-search']]) {
    const actual = classifyToolCall({toolName:'run_command',args:{command}});
    assert.deepEqual(actual, {tool:'run_command',phase,category});
    assert.ok(!JSON.stringify(actual).includes(command));
  }
  assert.deepEqual(WORK_POOLS.running, ['running','holo_panels','thinking']);
});
