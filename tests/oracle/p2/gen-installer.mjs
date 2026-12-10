// Generates crates/gc-core/tests/vectors/installer.json: what `installUserHook` and
// `uninstallUserHook` (src/hook-installer.mjs) do to a hooks file, replayed by gc-core::installer
// (P2 plan §3.4, §6, WP-E). Every case runs in a fresh temporary directory; nothing outside it is
// read or written. `--check` compares with the committed file instead of writing it.
//
// Cases with `divergence` hit a documented difference of the P1 parser (crates/gc-core/src/json.rs):
// they keep the Node outcome and add `rust`, the outcome Rust must have instead.
import {existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {dirname, join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {installUserHook, uninstallUserHook} from '../../../src/hook-installer.mjs';
const repo = join(dirname(fileURLToPath(import.meta.url)), '../../..');
let seed = 0x3c6ef372;
function next() {seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0; return seed;}
/** @template T @param {T[]} a @returns {T} */
function pick(a) {return a[next() % a.length];}

/** @typedef {'file' | 'dir' | 'missing' | 'no-parent' | 'dangling'} Setup */
/** @typedef {{name: string, setup: Setup, before?: string, node: string, script: string, divergence?: string, rustBefore?: string}} Case */
/** @type {Case[]} */
const cases = [];
const nodes = ['/usr/bin/node', "/opt/it's here/node", '/a b/"q"/node', '/유니코드/𝒳/node', "/''/node"];
const scripts = ['/opt/gemini-chan-tui/bin/tui-hook.mjs', "/x/it's.mjs"];
/** @param {string} name @param {Setup} setup @param {Buffer} [bytes] */
function add(name, setup, bytes) {
  cases.push({name, setup, before: bytes?.toString('hex'), node: nodes[cases.length % nodes.length], script: scripts[cases.length % scripts.length]});
}
/** @param {string} name @param {string} text */
function text(name, text) {add(name, 'file', Buffer.from(text, 'utf8'));}

add('missing file', 'missing');
add('missing config directory', 'no-parent');
add('directory at the hooks path', 'dir');
add('dangling symlink at the hooks path', 'dangling');
text('empty object', '{}');
text('empty object with whitespace', ' \n\t{ }\r\n');
text('other keys', '{"other":1,"z":[true,null]}');
text('own key in the middle', '{"a":1,"gemini-chan-tui":{"Stop":[]},"z":2}');
text('own key only', '{"gemini-chan-tui":0}');
text('own key null', '{"gemini-chan-tui":null,"b":"x"}');
text('integer keys', '{"b":1,"2":2,"1":1,"01":3,"4294967295":4,"4294967294":5,"-1":6}');
text('own __proto__ key', '{"__proto__":{"x":1},"k":2}');
text('duplicate keys', '{"a":1,"gemini-chan-tui":true,"a":2,"gemini-chan-tui":false}');
text('number forms', '{"n":[1.0,1E2,-0,0.1,1e-7,123456789012345678901,5e-324,1.7976931348623157e308]}');
text('string escapes', '{"s":"\\u0000\\b\\f\\n\\r\\t\\"\\\\\\/\\u007f\\u2028\\u2029</script>","é":"𝒳"}');
text('paired surrogate escape', '{"s":"\\ud83d\\ude00"}');
text('nested other hooks', '{"other-tool":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"x","timeout":3}]}]}}');
text('invalid JSON', '{');
text('empty file', '');
text('whitespace only', ' \n');
text('trailing comma', '{"a":1,}');
text('byte order mark', '﻿{}');
text('array', '[]');
text('array with object', '[{"gemini-chan-tui":1}]');
text('null', 'null');
text('string', '"hooks"');
text('zero', '0');
text('one', '1');
text('false', 'false');
text('true', 'true');
add('invalid UTF-8 in a string', 'file', Buffer.concat([Buffer.from('{"a":"'), Buffer.from([0xff, 0xc3, 0x28, 0xed, 0xa0, 0x80]), Buffer.from('","b":1}')]));
add('invalid UTF-8 outside a string', 'file', Buffer.from([0x7b, 0xff, 0x7d]));
add('relative node path', 'file', Buffer.from('{"a":1}'));
cases[cases.length - 1].node = 'node';
add('relative node path, missing file', 'missing');
cases[cases.length - 1].node = './bin/node';

// P1 parser differences. Rust rejects what it cannot represent, leaving the file unchanged.
const rejected = 'P1 parser: rejects numbers outside the f64 range and nesting deeper than 128; the file is left unchanged';
text('number overflow', '{"n":1e400,"m":-1e400}');
cases[cases.length - 1].divergence = rejected;
text('deep nesting', `{"d":${'['.repeat(200)}${']'.repeat(200)}}`);
cases[cases.length - 1].divergence = rejected;
text('lone surrogate escape', '{"s":"a\\ud800b","t":"\\udfff"}');
Object.assign(cases[cases.length - 1], {divergence: 'P1 parser: a lone surrogate escape becomes U+FFFD (Node keeps the escape)', rustBefore: Buffer.from('{"s":"a\\ufffdb","t":"\\ufffd"}').toString('hex')});

// Seeded objects for key order, duplicates and value formatting.
const keys = ['a', 'b', 'gemini-chan-tui', '__proto__', '0', '1', '10', '01', '-1', '4294967294', '4294967295', 'é', '𝒳', 'toString', '', 'Stop'];
const scalars = ['1', '-0', '1.5e300', '1e-7', '123456789012345680000', '0.30000000000000004', '"x"', '"\\u00e9"', 'null', 'true', 'false', '[]', '{}'];
/** @param {number} depth @returns {string} */
function value(depth) {
  const r = next() % 10;
  if (depth > 0 && r < 2) return `[${Array.from({length: next() % 4}, () => value(depth - 1)).join(',')}]`;
  if (depth > 0 && r < 4) return object(depth - 1);
  return pick(scalars);
}
/** @param {number} depth @returns {string} */
function object(depth) {
  return `{${Array.from({length: next() % 7}, () => `${JSON.stringify(pick(keys))}:${value(depth)}`).join(',')}}`;
}
for (let i = 0; i < 80; i++) text(`seeded object ${i}`, object(2));

/** @param {string} path @returns {{after: string | null, kind: 'file' | 'dir' | 'symlink' | null, mode: number | null}} */
function snapshot(path) {
  let stat;
  try {stat = lstatSync(path);} catch {return {after: null, kind: null, mode: null};}
  if (stat.isSymbolicLink()) return {after: null, kind: 'symlink', mode: null};
  if (stat.isDirectory()) return {after: null, kind: 'dir', mode: null};
  return {after: readFileSync(path).toString('hex'), kind: 'file', mode: stat.mode & 0o777};
}
/** @param {Case} c @param {(hooksPath: string) => void} action */
function replay(c, action) {
  const home = mkdtempSync(join(tmpdir(), 'gc-installer-'));
  try {
    const config = join(home, '.gemini', 'config');
    const hooksPath = join(config, 'hooks.json');
    if (c.setup !== 'no-parent') mkdirSync(config, {recursive: true});
    if (c.setup === 'file') writeFileSync(hooksPath, Buffer.from(c.before ?? '', 'hex'));
    if (c.setup === 'dir') mkdirSync(hooksPath);
    if (c.setup === 'dangling') symlinkSync('missing-target.json', hooksPath);
    /** @type {string | null} */
    let error = null;
    try {action(hooksPath);} catch (e) {error = e instanceof Error ? e.message : String(e);}
    const configMode = existsSync(config) ? lstatSync(config).mode & 0o777 : null;
    return {error, ...snapshot(hooksPath), configMode: c.setup === 'no-parent' ? configMode : null};
  } finally {
    rmSync(home, {recursive: true, force: true});
  }
}
/** @param {Case} c */
function outcomes(c) {
  return {
    install: replay(c, hooksPath => installUserHook({hooksPath, hookScriptPath: c.script, nodePath: c.node})),
    uninstall: replay(c, hooksPath => uninstallUserHook({hooksPath})),
  };
}
/** @param {Case} c */
function rustOutcomes(c) {
  if (c.rustBefore) {
    // Rust reads the file as if it held `rustBefore`; a file it does not rewrite keeps its bytes.
    const {install, uninstall} = outcomes({...c, before: c.rustBefore});
    /** @param {ReturnType<typeof replay>} o */
    const untouched = o => o.after === c.rustBefore ? {...o, after: c.before ?? null} : o;
    return {install: untouched(install), uninstall: untouched(uninstall)};
  }
  const reject = () => {throw new Error('Cannot read valid hooks JSON');};
  return {install: replay(c, reject), uninstall: replay(c, reject)};
}
const vectors = cases.map(c => {
  const {rustBefore, ...recorded} = c;
  const vector = {...recorded, ...outcomes(c)};
  return c.divergence ? {...vector, rust: rustOutcomes(c)} : vector;
});

const output = JSON.stringify({cases: vectors}, null, 1) + '\n';
const dest = process.argv.includes('--output') ? process.argv[process.argv.indexOf('--output') + 1] : join(repo, 'crates/gc-core/tests/vectors/installer.json');
if (process.argv.includes('--check')) {if (readFileSync(dest, 'utf8') !== output) throw new Error('installer vectors differ'); console.log('installer vectors OK');} else {writeFileSync(dest, output); console.log(`wrote ${vectors.length} installer vectors`);}
