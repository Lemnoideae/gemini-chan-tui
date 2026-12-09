import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = fileURLToPath(new URL('..', import.meta.url));
const WIKI_DIR = join(ROOT, 'wiki');
const REPO_URL = 'https://github.com/Lemnoideae/gemini-chan-tui';
const WIKI_URL = `${REPO_URL}/wiki`;
const BRANCH_FILE_RE = new RegExp(`^${REPO_URL.replace(/[.]/g, '\\.')}/(?:blob|tree)/dev/([^#?]+)`);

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

/** @param {string} file @returns {string[]} Markdown link targets */
function linkTargets(file) {
  return [...readFileSync(file, 'utf8').matchAll(/\]\(([^)\s]+)\)/g)].map(match => match[1]);
}

/** @param {string} page wiki page file name without extension */
function wikiPage(page) {
  return readFileSync(join(WIKI_DIR, `${page}.md`), 'utf8');
}

/** @param {string} script @returns {string} */
function helpOutput(script) {
  const result = spawnSync(process.execPath, [join(ROOT, 'bin', script), '--help'], { encoding: 'utf8', env: { ...process.env, WAYLAND_DISPLAY: '' } });
  assert.equal(result.status, 0, result.stderr);
  return result.stdout;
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
    for (const target of linkTargets(file)) {
      if (/^(https?:|mailto:|#)/.test(target)) continue;
      const path = decodeURIComponent(target.split('#')[0]);
      if (!existsSync(join(dirname(file), path))) broken.push(`${relative(ROOT, file)} -> ${target}`);
    }
  }
  assert.deepEqual(broken, [], 'Fix or remove links whose target file does not exist relative to the linking document.');
});

test('wiki pages use absolute URLs because relative links break on GitHub Wiki', () => {
  /** @type {string[]} */
  const relativeLinks = [];
  for (const name of readdirSync(WIKI_DIR).filter(n => n.endsWith('.md'))) {
    for (const target of linkTargets(join(WIKI_DIR, name))) {
      if (!/^(https?:|mailto:|#)/.test(target)) relativeLinks.push(`wiki/${name} -> ${target}`);
    }
  }
  assert.deepEqual(relativeLinks, [], `Link wiki pages as ${WIKI_URL}/<Page> and repository files as ${REPO_URL}/blob/dev/<path>.`);
});

test('wiki page and dev-branch file URLs point at pages and files that exist', () => {
  /** @type {string[]} */
  const broken = [];
  for (const file of publicMarkdownFiles()) {
    for (const target of linkTargets(file)) {
      const url = target.split('#')[0];
      if (url.startsWith(`${WIKI_URL}/`)) {
        const page = decodeURIComponent(url.slice(WIKI_URL.length + 1));
        if (!existsSync(join(WIKI_DIR, `${page}.md`))) broken.push(`${relative(ROOT, file)} -> ${target}`);
        continue;
      }
      const branchFile = url.match(BRANCH_FILE_RE);
      if (branchFile && !existsSync(join(ROOT, decodeURIComponent(branchFile[1])))) broken.push(`${relative(ROOT, file)} -> ${target}`);
    }
  }
  assert.deepEqual(broken, [], 'Add the missing wiki/<Page>.md or repository file, or fix the URL.');
});

test('every CLI option in --help is documented in the wiki', () => {
  for (const [script, page] of [['gemini-chan-tui.mjs', 'TUI-Guide'], ['gemini-chan-overlay.mjs', 'Wayland-Overlay']]) {
    const options = new Set(helpOutput(script).match(/--[a-z][a-z-]*/g));
    const doc = wikiPage(page);
    const missing = [...options].filter(option => !doc.includes(`\`${option}`));
    assert.deepEqual(missing, [], `Document these ${script} options in wiki/${page}.md (as \`--option\`).`);
  }
});

test('every TUI keybinding in --help is documented in the wiki', () => {
  const help = helpOutput('gemini-chan-tui.mjs');
  const section = help.slice(help.indexOf('Keybindings inside TUI:')).split('\n').slice(1).filter(line => line.startsWith('  '));
  assert.ok(section.length > 10, 'Could not parse the keybinding section of --help');
  const keys = section.flatMap(line => line.slice(2, 13).trim().split(' / ').flatMap(key => key.split('–')));
  const doc = wikiPage('TUI-Guide');
  const missing = keys.filter(key => !doc.includes(`\`${key}\``));
  assert.deepEqual(missing, [], 'Document these keys in wiki/TUI-Guide.md (as `key`).');
});
