import test from 'node:test';
import assert from 'node:assert/strict';
import { createTerminalInputParser, parseKeyInput } from '../src/input.mjs';

test('visibility shortcuts do not interfere with picker navigation', () => {
  assert.deepEqual(parseKeyInput('hH'), ['toggle_visibility','toggle_visibility']);
  assert.deepEqual(createTerminalInputParser().feedPicker('h').pickerEvents, [{type:'move',dir:'left'}]);
});
