import test from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = fileURLToPath(new URL('..', import.meta.url));

/** @returns {string[]} public Markdown files published with the repository */
function publicMarkdownFiles() {
  const files = [join(ROOT, 'README.md')];
  for (const dir of ['docs', 'wiki']) {
    const abs = join(ROOT, dir);
    if (!existsSync(abs)) continue;
    for (const name of readdirSync(abs)) if (name.endsWith('.md')) files.push(join(abs, name));
  }
  return files;
}

test('public docs contain no machine-local absolute paths', () => {
  /** @type {string[]} */
  const offenders = [];
  for (const file of publicMarkdownFiles()) {
    readFileSync(file, 'utf8').split('\n').forEach((line, i) => {
      if (/file:\/\/|\/home\/[^/\s]+\//.test(line)) offenders.push(`${relative(ROOT, file)}:${i + 1}`);
    });
  }
  assert.deepEqual(offenders, [], 'Replace file:/// or /home/<user>/ paths with repository-relative links (e.g. ../src/state.mjs#L10) or ~/ paths.');
});

test('relative Markdown links in public docs resolve to existing files', () => {
  /** @type {string[]} */
  const broken = [];
  for (const file of publicMarkdownFiles()) {
    for (const match of readFileSync(file, 'utf8').matchAll(/\]\(([^)\s]+)\)/g)) {
      const target = match[1];
      if (/^(https?:|mailto:|#)/.test(target)) continue;
      const path = decodeURIComponent(target.split('#')[0]);
      if (!existsSync(join(dirname(file), path))) broken.push(`${relative(ROOT, file)} -> ${target}`);
    }
  }
  assert.deepEqual(broken, [], 'Fix or remove links whose target file does not exist relative to the linking document.');
});
