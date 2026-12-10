// Generates crates/gc-core/tests/vectors/js.json: what Node does for the JavaScript semantics that
// gc-core::js ports (P2 plan §6). `--check` compares with the committed file instead of writing it.
// All inputs are synthetic and seeded, so the output only changes when Node's behaviour does.
import {readFileSync, writeFileSync} from 'node:fs';
import {dirname, join, posix} from 'node:path';
import {fileURLToPath} from 'node:url';
const here = dirname(fileURLToPath(import.meta.url));
const repo = join(here, '../../..');
let seed = 0x2b7e1516;
function next() {seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0; return seed;}
/** @template T @param {T[]} a @returns {T} */
function pick(a) {return a[next() % a.length];}
/** @param {number} n */
function int(n) {return next() % n;}
/** f64 bit pattern as 16 hex digits, so NaN, ±Infinity and -0 survive JSON. @param {number} x */
function bits(x) {const v = new DataView(new ArrayBuffer(8)); v.setFloat64(0, x); return v.getBigUint64(0).toString(16).padStart(16, '0');}
/** A random double: random bits, so every exponent and NaN payload class appears. */
function rawDouble() {const v = new DataView(new ArrayBuffer(8)); v.setUint32(0, next()); v.setUint32(4, next()); return v.getFloat64(0);}
/** `String.prototype.toWellFormed`, which the ES2023 typecheck target lacks. @param {string} s */
function wellFormed(s) {return s.replace(/[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/g, '\ufffd');}
/** Node writes a lone surrogate to UTF-8 output as U+FFFD; Rust strings hold the same. @param {unknown} v @returns {unknown} */
function wf(v) {
  if (typeof v === 'string') return wellFormed(v);
  if (Array.isArray(v)) return v.map(wf);
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [wellFormed(k), wf(x)]));
  return v;
}
/** @param {() => unknown} f */
function attempt(f) {try {return f();} catch (e) {if (e instanceof TypeError) return 'TypeError'; throw e;}}

const special = [0, -0, 0.5, -0.5, 1.5, -1.5, 2.5, -2.5, 0.49999999999999994, -0.49999999999999994, 4503599627370495.5, 4503599627370497, -4503599627370497,
  1e21, 9.999999999999999e20, -1e21, 1e-7, 123e-20, 5e-324, -5e-324, Number.MAX_VALUE, -Number.MAX_VALUE, Number.MAX_SAFE_INTEGER, NaN, Infinity, -Infinity,
  0.1, 0.2, 0.3, 1.005, 1.25, 1.35, 1.45, 2.675, 8.345, 9.95, 99.95, 999.95, 0.05, 0.15, 0.25, 0.35, 1234.5678, 1e20, 1.2345678901234568e20];
/** Doubles of every kind: specials, random bits, values with few fraction bits (exact ties) and decimal-looking values. */
function double() {
  switch (int(5)) {
    case 0: return pick(special);
    case 1: return rawDouble();
    case 2: return (int(2) ? -1 : 1) * (int(200000) + 0.5) / 2 ** int(6);
    case 3: return (int(2) ? -1 : 1) * int(10 ** (1 + int(9))) / 10 ** int(6);
    default: return (int(2) ? -1 : 1) * (next() / 2 ** 32) * 10 ** (int(44) - 22);
  }
}

const numberToString = [];
const mathRound = [];
const toFixed = [];
for (let i = 0; i < 500; i++) {
  const x = i < special.length ? special[i] : double();
  numberToString.push({x: bits(x), expected: String(x)});
  mathRound.push({x: bits(x), expected: bits(Math.round(x))});
  const digits = i % 3 === 0 ? int(21) : int(4);
  toFixed.push({x: bits(x), digits, expected: x.toFixed(digits)});
}

const numberPieces = ['', ' ', '\t', ' ', '﻿', ' ', '᠎', '​', '+', '-', '0', '1', '9', '.', 'e', 'E', 'x', 'X', 'o', 'b', 'B', 'f', 'a', '_', 'Infinity', 'inf', 'NaN', '0x', '0o', '0b', '00', '7'];
const numberLiterals = ['', '   ', '0', '-0', '+0', '00', '012', '1.', '.5', '.', '+.5', '-.e1', '1e', '1e+', '1e-7', '1E21', '1_000', 'Infinity', '-Infinity', '+Infinity', 'infinity', 'inf', 'NaN',
  '0x', '0x1F', '0XfF', '-0x10', '+0x10', '0x1.8', '0o17', '0O8', '0b101', '0b2', '0x1fffffffffffff', '0x20000000000001', '0x20000000000003', '0x20000000000002', '0x200000000000011',
  '0x' + 'f'.repeat(256), '0x' + 'f'.repeat(257), '0b' + '1'.repeat(54), '0b1' + '0'.repeat(53) + '1', '0o' + '7'.repeat(30), '1' + '0'.repeat(400), '1e400', '-1e400', '1e-400', '2.4703282292062328e-324',
  '9007199254740993', '0.1e1', ' \n12\t', '　-7﻿', '١٢', '12px', '0x 1', '++1', '--1', '1e1.5'];
const stringToNumber = [];
for (let i = 0; i < 400; i++) {
  let s = numberLiterals[i];
  if (s === undefined) {s = ''; for (let n = int(7); n > 0; n--) s += pick(numberPieces);}
  stringToNumber.push({s, expected: bits(Number(s))});
}

const keys = ['0', '1', '2', '10', '01', '-0', '4294967294', '4294967295', 'length', 'toString', 'valueOf', 'constructor', '__proto__', 'hasOwnProperty', 'map', 'join', 'toFixed', 'charAt', 'trim', 'state', 'updatedAt', 'x', ''];
/** A random JSON value, nested up to `depth`. @param {number} depth @returns {unknown} */
function value(depth) {
  switch (int(depth > 0 ? 8 : 5)) {
    case 0: return pick([null, true, false]);
    case 1: return pick([0, -0, 1, -1.5, 0.1, 1e21, 2 ** 53, 120]);
    case 2: return pick(['', '0', ' 12 ', 'abc', '1e3', '0x10', 'true', '😀', 'a\ud83d', '[object Object]', 'Infinity']);
    case 3: return pick(numberLiterals);
    case 4: return pick(['x', 'é😀', 'ab']);
    case 5: case 6: {const a = []; for (let n = int(4); n > 0; n--) a.push(value(depth - 1)); return a;}
    default: {
      // Built as text so `__proto__` becomes an own key, as JSON.parse makes it.
      const members = [];
      for (let n = int(4); n > 0; n--) members.push(`${JSON.stringify(pick(keys))}:${JSON.stringify(value(depth - 1))}`);
      return JSON.parse(`{${members.join(',')}}`);
    }
  }
}
const conversions = [];
for (let i = 0; i < 400; i++) {
  const v = JSON.parse(JSON.stringify(value(3)));
  const n = attempt(() => Number(v));
  conversions.push({v: wf(v), truthy: !!v, string: wf(attempt(() => `${v}`)), number: n === 'TypeError' ? n : bits(/** @type {number} */ (n))});
}

/** `v?.[k]` classified as Rust's Prop sees it. @param {any} v @param {string} k */
function prop(v, k) {
  const r = v?.[k];
  if (r === undefined) return {t: 'undefined'};
  const own = v !== null && typeof v === 'object' && Object.hasOwn(v, k);
  if (typeof r === 'function' || (k === '__proto__' && !own)) return {t: 'builtin'};
  return {t: 'value', v: wf(r), truthy: !!r};
}
const functionNames = new Set([...Object.getOwnPropertyNames(Function.prototype), ...Object.getOwnPropertyNames(Object.prototype), 'length', 'name', 'prototype']);
const gets = [];
for (let i = 0; i < 600; i++) {
  const v = JSON.parse(JSON.stringify(value(2)));
  const k = pick(keys);
  const first = prop(v, k);
  const k2 = pick(['length', '0', 'state', 'updatedAt', 'toFixed', 'x', 'map', 'charAt']);
  const second = first.t === 'builtin' && functionNames.has(k2) ? null : prop(v?.[k], k2);
  gets.push({v: wf(v), key: k, expected: first, key2: k2, expected2: second});
}
const entries = [];
for (let i = 0; i < 200; i++) {
  const v = JSON.parse(JSON.stringify(value(2)));
  if (v === null) continue;
  entries.push({v: wf(v), expected: wf(Object.entries(v))});
}

const pathPieces = ['/', '/', '.', '..', 'a', 'b', 'é', '😀', '.js', 'x.y', ' ', '\\', '.system_generated', 'logs', 'transcript.jsonl'];
const pathLiterals = ['', '/', '//', '.', '..', './', '../', '/..', '/../..', 'a/..', 'a/../..', '../a/..', '/a/./b/../c//d/', 'a//b', '.env', 'a.', 'a..', '.a.b', '...', 'a/.b', '/a/b.c/', 'é/../..', '😀/..', '/x/.system_generated/logs/transcript-1.jsonl'];
const paths = [];
for (let i = 0; i < 400; i++) {
  let p = pathLiterals[i];
  if (p === undefined) {p = ''; for (let n = int(8); n > 0; n--) p += pick(pathPieces);}
  paths.push({p, normalize: posix.normalize(p), basename: posix.basename(p), extname: posix.extname(p)});
}

const textPieces = [' ', '\t', '\n', ' ', ' ', '᠎', '​', ' ', ' ', '　', '﻿', 'a', 'Z', 'É', 'Σ', 'ς', 'İ', '😀', '𐐀', 'ß', '-', '_', ':'];
const texts = [];
for (let i = 0; i < 400; i++) {
  let s = ''; for (let n = int(9); n > 0; n--) s += pick(textPieces);
  const start = int(s.length + 2), end = int(s.length + 2);
  texts.push({s, trim: s.trim(), lower: s.toLowerCase(), len: s.length, start, end, slice: wellFormed(s.slice(Math.min(start, s.length), Math.min(end, s.length)))});
}

/** Code points matching a pattern, as inclusive ranges. @param {RegExp} re */
function ranges(re) {
  /** @type {[number, number][]} */ const out = [];
  for (let c = 0; c <= 0x10ffff; c++) {
    if (c >= 0xd800 && c <= 0xdfff) continue;
    if (re.test(String.fromCodePoint(c))) {const last = out.at(-1); if (last && last[1] === c - 1) last[1] = c; else out.push([c, c]);}
  }
  return out;
}
/** @type {[number, string][]} */ const lowerCase = [];
for (let c = 0; c <= 0x10ffff; c++) {
  if (c >= 0xd800 && c <= 0xdfff) continue;
  const s = String.fromCodePoint(c); const l = s.toLowerCase();
  if (l !== s) lowerCase.push([c, l]);
}

const output = JSON.stringify({
  prototypes: {Object: Object.getOwnPropertyNames(Object.prototype), Array: Object.getOwnPropertyNames(Array.prototype), String: Object.getOwnPropertyNames(String.prototype), Number: Object.getOwnPropertyNames(Number.prototype), Boolean: Object.getOwnPropertyNames(Boolean.prototype)},
  whitespace: ranges(/^\s$/u), lineTerminators: ranges(/^(?!.)[^]$/u), lowerCase,
  numberToString, mathRound, toFixed, stringToNumber, conversions, gets, entries, paths, texts,
}, null, 1) + '\n';
const dest = process.argv.includes('--output') ? process.argv[process.argv.indexOf('--output') + 1] : join(repo, 'crates/gc-core/tests/vectors/js.json');
if (process.argv.includes('--check')) {if (readFileSync(dest, 'utf8') !== output) throw new Error('js vectors differ'); console.log('js vectors OK');} else {writeFileSync(dest, output); console.log('wrote js vectors');}
