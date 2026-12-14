import assert from 'node:assert/strict';
import {test} from 'node:test';
import {join} from 'node:path';
import {pluginPath} from './plugin-path.mjs';

test('pluginPath uses the default for absent and empty overrides', () => {
  const home = '/synthetic-home';
  const expected = join(home, '.gemini', 'config', 'plugins', 'gemini-chan');
  assert.equal(pluginPath({}, home), expected);
  assert.equal(pluginPath({GEMINI_CHAN_PLUGIN_DIR: ''}, home), expected);
});

test('pluginPath preserves an explicit override', () => {
  assert.equal(pluginPath({GEMINI_CHAN_PLUGIN_DIR: '/explicit/plugin'}, '/synthetic-home'), '/explicit/plugin');
});
