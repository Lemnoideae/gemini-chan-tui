// Resolve the same plugin location as the application, with an injectable environment for tests.
import {homedir} from 'node:os';
import {join} from 'node:path';

/** @param {NodeJS.ProcessEnv} [env] @param {string} [home] */
export function pluginPath(env = process.env, home = homedir()) {
  return env.GEMINI_CHAN_PLUGIN_DIR || join(home, '.gemini', 'config', 'plugins', 'gemini-chan');
}
