#!/usr/bin/env node
// Generates the skin pack discovery vectors for gc-frames (Rust P1 WP-E).
//
// Each case describes a file tree. The generator builds it in a temporary directory, runs the
// upstream `discoverSkinPacks` on the case's directories and records the result with paths
// relative to the tree root. The Rust test rebuilds the same tree and must produce the same
// result. Output is deterministic and goes to stdout:
//
//   node tests/oracle/p1/gen-skins.mjs > crates/gc-frames/tests/vectors/skins.json
//
// The upstream plugin is read (never written) from GEMINI_CHAN_PLUGIN_DIR or the default
// install location. Not covered here because Rust intentionally differs: a lone surrogate in
// pack.json (Rust reads U+FFFD).

import { execFileSync } from 'node:child_process';
import {
  linkSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, statSync, symlinkSync, truncateSync,
  writeFileSync,
} from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { dirname, join, relative } from 'node:path';
import { pathToFileURL } from 'node:url';

const pluginDir = process.env.GEMINI_CHAN_PLUGIN_DIR || join(homedir(), '.gemini', 'config', 'plugins', 'gemini-chan');
const upstreamVersion = JSON.parse(readFileSync(join(pluginDir, 'package.json'), 'utf8')).version;
const { discoverSkinPacks } = await import(pathToFileURL(join(pluginDir, 'scripts', 'asset-resolver.mjs')).href);

/**
 * @typedef {{ path: string, type: 'dir' | 'file' | 'symlink' | 'hardlink' | 'fifo',
 *   text?: string, hex?: string, size?: number, target?: string }} Entry
 */

const B = 'plugin/assets/skins';
const U = 'data/packs/skins';
const MIB = 1024 * 1024;
const valid = { actions: { idle: { video: 'idle.webm' } } };

/**
 * A pack directory with a pack.json (object or raw text) and placeholder media files.
 * @param {string} base @param {string} id @param {unknown} manifest @param {string[]} [files]
 * @returns {Entry[]}
 */
const pack = (base, id, manifest, files = ['idle.webm']) => [
  { path: `${base}/${id}/pack.json`, type: 'file', text: typeof manifest === 'string' ? manifest : JSON.stringify(manifest) },
  ...files.map(file => /** @type {Entry} */ ({ path: `${base}/${id}/${file}`, type: 'file', text: 'media' })),
];

/**
 * Many packs in one directory, each with its own manifest and the media all of them may use.
 * @param {Record<string, unknown>} manifests
 */
const variants = manifests => Object.entries(manifests)
  .flatMap(([id, manifest]) => pack(U, id, manifest, ['idle.webm', 'idle.png', 'a.png', 'b.png']));

/**
 * The bundled packs of the installed plugin: pack.json copied, media as sparse files of the same
 * size (discovery never reads media contents).
 * @returns {Entry[]}
 */
const bundled = () => {
  const skins = join(pluginDir, 'assets', 'skins');
  return readdirSync(skins, { withFileTypes: true, recursive: true })
    .filter(entry => entry.isFile())
    .map(entry => join(entry.parentPath, entry.name))
    .sort()
    .map(file => {
      const path = `${B}/${relative(skins, file)}`;
      return file.endsWith('/pack.json')
        ? { path, type: 'file', text: readFileSync(file, 'utf8') }
        : { path, type: 'file', size: statSync(file).size };
    });
};

/** @type {{ name: string, scan: string[], entries: Entry[] }[]} */
const cases = [
  { name: 'missing directories', scan: [B, U], entries: [] },
  { name: 'bundled packs of the installed plugin', scan: [B, U], entries: bundled() },
  {
    name: 'order and later directory override',
    scan: [B, U],
    entries: [
      ...pack(B, 'zeta', valid), ...pack(B, 'alpha', valid), ...pack(B, 'shared', { ...valid, name: 'Bundled' }),
      ...pack(U, 'shared', { ...valid, name: 'User' }),
      ...['beta', 'a-b', 'a_b', 'a0', 'ab', 'a', 'a-', 'a--', '1x', '10', '9'].flatMap(id => pack(U, id, valid)),
    ],
  },
  {
    name: 'pack ids that are skipped',
    scan: [U],
    entries: [
      ...['auto', 'default', 'Upper', '-lead', '_lead', 'x'.repeat(41), 'y'.repeat(40), 'a.b', 'ok']
        .flatMap(id => pack(U, id, valid)),
      { path: `${U}/plainfile`, type: 'file', text: 'x' },
    ],
  },
  {
    name: 'symbolic links to pack directories',
    scan: [U],
    entries: [
      ...pack(U, 'real', valid), ...pack('outside', 'away', valid),
      { path: `${U}/link`, type: 'symlink', target: 'real' },
      { path: `${U}/away`, type: 'symlink', target: '../../../outside/away' },
    ],
  },
  {
    name: 'symbolic link as the skins directory',
    scan: [U],
    entries: [...pack('elsewhere', 'p', valid), { path: U, type: 'symlink', target: '../../elsewhere' }],
  },
  {
    name: 'symbolic link as the parent directory',
    scan: [U],
    entries: [...pack('other/packs/skins', 'p', valid), { path: 'data/packs', type: 'symlink', target: '../other/packs' }],
  },
  {
    name: 'pack directory contents',
    scan: [U],
    entries: [
      { path: `${U}/nopack/idle.webm`, type: 'file', text: 'x' },
      ...pack(U, 'subdir', valid), { path: `${U}/subdir/sub`, type: 'dir' },
      ...pack(U, 'macosx', valid), { path: `${U}/macosx/__MACOSX/x`, type: 'file', text: 'x' },
      ...pack(U, 'filelink', valid, ['real.webm']), { path: `${U}/filelink/idle.webm`, type: 'symlink', target: 'real.webm' },
      ...pack(U, 'hardlinked', valid, ['other.png']), { path: `${U}/hardlinked/idle.webm`, type: 'hardlink', target: `${U}/hardlinked/other.png` },
      ...pack(U, 'fifomedia', valid, []), { path: `${U}/fifomedia/idle.webm`, type: 'fifo' },
      ...pack(U, 'fifoother', valid), { path: `${U}/fifoother/notes`, type: 'fifo' },
      ...pack(U, 'bigmedia', valid, []), { path: `${U}/bigmedia/idle.webm`, type: 'file', size: 32 * MIB + 1 },
      ...pack(U, 'maxmedia', valid, []), { path: `${U}/maxmedia/idle.webm`, type: 'file', size: 32 * MIB },
      ...pack(U, 'bigmanifest', JSON.stringify(valid).padEnd(64 * 1024 + 1)),
      ...pack(U, 'maxmanifest', JSON.stringify(valid).padEnd(64 * 1024)),
      { path: `${U}/packdir/pack.json`, type: 'dir' }, { path: `${U}/packdir/idle.webm`, type: 'file', text: 'x' },
      { path: `${U}/packlink/real.json`, type: 'file', text: JSON.stringify(valid) },
      { path: `${U}/packlink/pack.json`, type: 'symlink', target: 'real.json' },
      { path: `${U}/packlink/idle.webm`, type: 'file', text: 'x' },
      ...pack(U, 'otherfiles', valid, ['idle.webm', 'README.md', 'IDLE.webm', 'a.b.png', 'x.gif', '.png', 'ok_1-2.png']),
      ...pack(U, 'bom', '﻿' + JSON.stringify(valid)),
      { path: `${U}/badutf8/pack.json`, type: 'file', hex: Buffer.from('{"name":"a\xffb","actions":{}}', 'latin1').toString('hex') },
      ...pack(U, 'notjson', '{"actions":'),
      ...pack(U, 'dupkeys', '{"name":"First","actions":{},"name":"Second"}'),
    ],
  },
  {
    name: 'names',
    scan: [U],
    entries: variants({
      'n-missing': { actions: {} },
      'n-empty': { name: '', actions: {} },
      'n-blank': { name: ' \t　', actions: {} },
      'n-bom': { name: '﻿', actions: {} },
      'n-nel': { name: '\u0085', actions: {} },
      'n-100': { name: 'x'.repeat(100), actions: {} },
      'n-101': { name: 'x'.repeat(101), actions: {} },
      'n-emoji-50': { name: '😀'.repeat(50), actions: {} },
      'n-emoji-51': { name: '😀'.repeat(51), actions: {} },
      'n-null': { name: null, actions: {} },
      'n-number': { name: 5, actions: {} },
      'n-array': { name: ['a'], actions: {} },
      'n-obj': { name: { en: 'English', ja: '日本語' }, actions: {} },
      'n-obj-no-en': { name: { ja: 'J' }, actions: {} },
      'n-obj-null-en': { name: { en: null, ja: 'J' }, actions: {} },
      'n-obj-empty': { name: {}, actions: {} },
      'n-obj-unknown': { name: { fr: 'F' }, actions: {} },
      'n-obj-blank': { name: { en: 'E', ja: '' }, actions: {} },
      'n-obj-order': { name: { 'zh-TW': 'T', zh: 'Z', en: 'E' }, actions: {} },
      'n-obj-bad-en': { name: { en: 5 }, actions: {} },
    }),
  },
  {
    name: 'priority, period and calendar',
    scan: [U],
    entries: variants({
      'p-fraction': { priority: 1.5, actions: {} },
      'p-string': { priority: '1', actions: {} },
      'p-unsafe': { priority: 2 ** 53, actions: {} },
      'p-max': { priority: 2 ** 53 - 1, actions: {} },
      'p-negative': { priority: -3, actions: {} },
      'p-null': { priority: null, actions: {} },
      'p-exponent': '{"priority":1e3,"actions":{}}',
      'p-float-int': '{"priority":2.0,"actions":{}}',
      'p-neg-zero': '{"priority":-0,"actions":{}}',
      't-morning': { period: 'morning', actions: {} },
      't-late': { period: 'late_night', actions: {} },
      't-noon': { period: 'noon', actions: {} },
      't-null': { period: null, actions: {} },
      'c-ok': { calendar: { start: '12-24', end: '12-26', note: 1 }, actions: {} },
      'c-leap': { calendar: { start: '02-29', end: '03-01' }, actions: {} },
      'c-feb30': { calendar: { start: '02-30', end: '03-01' }, actions: {} },
      'c-month13': { calendar: { start: '13-01', end: '01-02' }, actions: {} },
      'c-short': { calendar: { start: '1-01', end: '01-02' }, actions: {} },
      'c-no-end': { calendar: { start: '01-01' }, actions: {} },
      'c-null': { calendar: null, actions: {} },
      'c-array': { calendar: [], actions: {} },
      'c-arabic': { calendar: { start: '١٢-٢٤', end: '12-26' }, actions: {} },
    }),
  },
  {
    name: 'actions and autoTrigger',
    scan: [U],
    entries: variants({
      'a-missing': {},
      'a-array': { actions: [] },
      'a-null': { actions: null },
      'a-empty': { actions: {} },
      'm-null': 'null',
      'm-array': '[]',
      'm-string': '"text"',
      'm-number': '5',
      'g-null': { autoTrigger: null, actions: {} },
      'g-empty': { autoTrigger: {}, actions: {} },
      'g-array': { autoTrigger: [], actions: {} },
      'g-true': { autoTrigger: true, actions: {} },
      'g-slots': { autoTrigger: { routineSlots: ['morning', 'evening'] }, actions: {} },
      'g-slots-string': { autoTrigger: { routineSlots: 'morning' }, actions: {} },
      'g-slots-bad': { autoTrigger: { routineSlots: ['noon'] }, actions: {} },
      'g-slots-null': { autoTrigger: { routineSlots: null }, actions: {} },
      'g-festivals': { autoTrigger: { festivals: ['new-year', 'x_1'], extra: true }, actions: {} },
      'g-festivals-bad': { autoTrigger: { festivals: ['New'] }, actions: {} },
      'g-festivals-empty': { autoTrigger: { festivals: [] }, actions: {} },
    }),
  },
  {
    name: 'overrides',
    scan: [U],
    entries: variants({
      'o-video': { actions: { idle: { video: 'idle.webm' } } },
      'o-frames': { actions: { idle: { frames: ['a.png', 'b.png', 'a.png'] } } },
      'o-both': { actions: { idle: { video: 'idle.webm', frames: ['a.png'], extra: 1 } } },
      'o-upper-key': { actions: { Idle: { video: 'idle.webm' } } },
      'o-empty-key': { actions: { '': { video: 'idle.webm' } } },
      'o-null': { actions: { idle: null } },
      'o-empty': { actions: { idle: {} } },
      'o-number': { actions: { idle: 5 } },
      'o-array': { actions: { idle: [] } },
      'o-video-null': { actions: { idle: { video: null } } },
      'o-video-missing': { actions: { idle: { video: 'missing.webm' } } },
      'o-video-png': { actions: { idle: { video: 'idle.png' } } },
      'o-frames-empty': { actions: { idle: { frames: [] } } },
      'o-frames-webm': { actions: { idle: { frames: ['idle.webm'] } } },
      'o-frames-string': { actions: { idle: { frames: 'a.png' } } },
      'o-frames-missing': { actions: { idle: { frames: ['a.png', 'c.png'] } } },
      'o-key-order': { actions: { b: { frames: ['b.png'] }, 10: { video: 'idle.webm' }, a: { frames: ['a.png'] }, 2: { frames: ['a.png'] } } },
    }),
  },
];

/** @param {string} root @param {Entry} entry */
function create(root, entry) {
  const path = join(root, entry.path);
  mkdirSync(dirname(path), { recursive: true });
  switch (entry.type) {
    case 'dir': mkdirSync(path, { recursive: true }); break;
    case 'symlink': symlinkSync(/** @type {string} */ (entry.target), path); break;
    case 'hardlink': linkSync(join(root, /** @type {string} */ (entry.target)), path); break;
    case 'fifo': execFileSync('mkfifo', [path]); break;
    case 'file':
      writeFileSync(path, entry.hex !== undefined ? Buffer.from(entry.hex, 'hex') : entry.text ?? '');
      if (entry.size !== undefined) truncateSync(path, entry.size);
      break;
  }
}

/** @param {Map<string, any>} packs @param {string} root */
const serialize = (packs, root) => [...packs.values()].map(pack => ({
  id: pack.id,
  name: pack.name,
  names: pack.names ? Object.entries(pack.names) : null,
  actions: Object.entries(pack.actions).map(([id, override]) => [id, { video: override.video ?? null, frames: override.frames ?? null }]),
  autoTrigger: pack.autoTrigger ?? null,
  calendar: pack.calendar ?? null,
  period: pack.period ?? null,
  priority: pack.priority,
  files: [...pack.files.entries()]
    .map(([name, file]) => [name, relative(root, file.path)])
    .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)),
}));

const output = [];
for (const testCase of cases) {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'gc-skins-')));
  try {
    for (const entry of testCase.entries) create(root, entry);
    const packs = discoverSkinPacks(testCase.scan.map(dir => join(root, dir)), () => {});
    output.push({ ...testCase, expected: serialize(packs, root) });
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

process.stdout.write(JSON.stringify({ generator: 'tests/oracle/p1/gen-skins.mjs', upstreamVersion, cases: output }, null, 2) + '\n');
