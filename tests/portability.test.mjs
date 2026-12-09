import test from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { extname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = fileURLToPath(new URL('..', import.meta.url));
const CODE_DIRS = ['bin', 'src', 'tests', 'overlay', 'scripts', '.github/workflows'];
const CODE_EXTS = new Set(['.mjs', '.js', '.ts', '.json', '.py', '.sh', '.yml', '.yaml']);
const HOME_PATH = /\/home\/[A-Za-z0-9._-]+\//;

test('code and tests contain no machine-local home directory paths', () => {
  /** @type {string[]} */
  const offenders = [];
  for (const dir of CODE_DIRS) {
    const abs = join(ROOT, dir);
    if (!existsSync(abs)) continue;
    for (const name of readdirSync(abs)) {
      if (!CODE_EXTS.has(extname(name))) continue;
      const file = join(abs, name);
      readFileSync(file, 'utf8').split('\n').forEach((line, i) => {
        if (HOME_PATH.test(line)) offenders.push(`${relative(ROOT, file)}:${i + 1}`);
      });
    }
  }
  assert.deepEqual(offenders, [], 'Derive paths at runtime instead: getPaths() / os.homedir() for user data, new URL(\'../bin/x.mjs\', import.meta.url) for repository files.');
});
