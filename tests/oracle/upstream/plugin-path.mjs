// Resolve the same plugin location as the application, with an injectable environment for tests.
import {mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {homedir, tmpdir} from 'node:os';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';

/** The plugin release the vectors are recorded from. */
export const pluginVersion = '2.0.0';

/** @param {string} plugin */
export function expectPluginVersion(plugin) {
  if (JSON.parse(readFileSync(join(plugin, 'package.json'), 'utf8')).version !== pluginVersion) {
    throw new Error('expected plugin ' + pluginVersion);
  }
}

/**
 * Import non-exported functions of a plugin script from a temporary copy.
 * Relative imports are pointed back at the installed plugin.
 * @param {string} plugin @param {string[]} names
 */
export async function importInternal(plugin, names, script = 'context-engine.mjs') {
  const source = readFileSync(join(plugin, 'scripts', script), 'utf8')
    .replace(/(from\s+['"])\.\/([\w-]+\.mjs)/g, (_, head, file) => head + pathToFileURL(join(plugin, 'scripts', file)).href);
  const hidden = names.filter(name => !new RegExp('^export (?:async )?(?:function|const|class) ' + name + '\\b', 'm').test(source));
  const dir = mkdtempSync(join(tmpdir(), 'gc-oracle-'));
  try {
    const file = join(dir, 'internal.mjs');
    writeFileSync(file, source + '\nexport { ' + hidden.join(', ') + ' };\n');
    return await import(pathToFileURL(file).href);
  } finally {
    rmSync(dir, {recursive: true, force: true});
  }
}

/** @param {NodeJS.ProcessEnv} [env] @param {string} [home] */
export function pluginPath(env = process.env, home = homedir()) {
  return env.GEMINI_CHAN_PLUGIN_DIR || join(home, '.gemini', 'config', 'plugins', 'gemini-chan');
}
