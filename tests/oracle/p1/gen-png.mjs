#!/usr/bin/env node
// Generates PNG decoding vectors for gc-frames (Rust P1 WP-F): small synthetic PNGs covering
// every color type, filter and chunk case `decodePng` (src/png.mjs) handles, with its RGBA
// output or a rejection. Output is deterministic and goes to stdout:
//
//   node tests/oracle/p1/gen-png.mjs > crates/gc-frames/tests/vectors/png.json

import { crc32, deflateSync } from 'node:zlib';
import { decodePng } from '../../../src/png.mjs';

let state = 0x9e3779b97f4a7c15n;
/** Deterministic xorshift64* byte. @returns {number} */
function nextByte() {
  state ^= state >> 12n;
  state ^= (state << 25n) & 0xffffffffffffffffn;
  state ^= state >> 27n;
  return Number(((state * 0x2545f4914f6cdd1dn) & 0xffffffffffffffffn) >> 56n);
}

/** @param {number} length @returns {Buffer} */
const randomBytes = length => Buffer.from(Array.from({ length }, nextByte));

/**
 * @param {string} type @param {Buffer} data @param {{ badCrc?: boolean }} [options]
 * @returns {Buffer}
 */
function chunk(type, data, options = {}) {
  const head = Buffer.alloc(8);
  head.writeUInt32BE(data.length, 0);
  head.write(type, 4, 'ascii');
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE((crc32(Buffer.concat([head.subarray(4), data])) ^ (options.badCrc ? 1 : 0)) >>> 0, 0);
  return Buffer.concat([head, data, crc]);
}

/**
 * @typedef {{ width: number, height: number, colorType: number, bitDepth?: number,
 *   interlace?: number, filters?: number[], palette?: Buffer, trns?: Buffer, idatParts?: number,
 *   badCrc?: boolean, badAdler?: boolean, signature?: Buffer, samples?: Buffer }} Spec
 */

const channels = /** @type {Record<number, number>} */ ({ 0: 1, 2: 3, 3: 1, 4: 2, 6: 4 });

/** @param {Spec} spec @returns {Buffer} */
function encode(spec) {
  const { width, height, colorType, bitDepth = 8, interlace = 0, filters = [0] } = spec;
  const stride = width * (channels[colorType] ?? 1) * (bitDepth / 8);
  const samples = spec.samples ?? randomBytes(stride * height);
  const rows = [];
  for (let y = 0; y < height; y++) {
    rows.push(Buffer.from([filters[y % filters.length]]), samples.subarray(y * stride, (y + 1) * stride));
  }
  let compressed = deflateSync(Buffer.concat(rows));
  if (spec.badAdler) {
    compressed = Buffer.from(compressed);
    compressed[compressed.length - 1] ^= 1;
  }
  const parts = spec.idatParts ?? 1;
  const size = Math.ceil(compressed.length / parts);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = bitDepth;
  ihdr[9] = colorType;
  ihdr[12] = interlace;
  return Buffer.concat([
    spec.signature ?? Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk('IHDR', ihdr),
    ...(spec.palette ? [chunk('PLTE', spec.palette)] : []),
    ...(spec.trns ? [chunk('tRNS', spec.trns)] : []),
    ...Array.from({ length: parts }, (_, part) =>
      chunk('IDAT', compressed.subarray(part * size, (part + 1) * size), { badCrc: spec.badCrc })),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

/** @type {[string, Spec][]} */
const specs = [];
for (const colorType of [0, 2, 3, 4, 6]) {
  for (const filter of [0, 1, 2, 3, 4]) {
    specs.push([`type ${colorType} filter ${filter}`, {
      width: 7, height: 5, colorType, filters: [filter],
      ...(colorType === 3 ? { palette: randomBytes(16 * 3) } : {}),
    }]);
  }
  specs.push([`type ${colorType} mixed filters`, {
    width: 13, height: 9, colorType, filters: [4, 3, 2, 1, 0, 1, 4],
    ...(colorType === 3 ? { palette: randomBytes(16 * 3) } : {}),
  }]);
}
const indexes = Buffer.from(Array.from({ length: 6 * 4 }, (_, i) => i % 8));
specs.push(
  ['indexed, short palette and short tRNS', { width: 6, height: 4, colorType: 3, samples: indexes, palette: randomBytes(5 * 3), trns: Buffer.from([0, 128]) }],
  ['indexed, tRNS longer than palette', { width: 6, height: 4, colorType: 3, samples: indexes, palette: randomBytes(8 * 3), trns: randomBytes(10) }],
  ['rgb with tRNS (ignored)', { width: 4, height: 3, colorType: 2, trns: Buffer.from([0, 1, 0, 2, 0, 3]), samples: Buffer.alloc(36, 1) }],
  ['gray with tRNS (ignored)', { width: 4, height: 3, colorType: 0, trns: Buffer.from([0, 7]), samples: Buffer.alloc(12, 7) }],
  ['split IDAT', { width: 31, height: 17, colorType: 6, filters: [0, 4, 1], idatParts: 5 }],
  ['one pixel', { width: 1, height: 1, colorType: 6 }],
  ['wide row', { width: 700, height: 2, colorType: 6, filters: [4, 2] }],
  ['bad chunk CRC (not checked)', { width: 4, height: 4, colorType: 6, badCrc: true }],
  ['bad zlib checksum', { width: 4, height: 4, colorType: 6, badAdler: true }],
  ['16-bit', { width: 4, height: 4, colorType: 6, bitDepth: 16 }],
  ['interlaced (valid Adam7: one pixel)', { width: 1, height: 1, colorType: 6, interlace: 1 }],
  ['indexed without PLTE', { width: 4, height: 4, colorType: 3, samples: Buffer.alloc(16) }],
  ['filter type 5', { width: 4, height: 4, colorType: 6, filters: [5] }],
  ['bad signature', { width: 4, height: 4, colorType: 6, signature: Buffer.from([137, 80, 78, 71, 13, 10, 26, 0]) }],
);

const cases = specs.map(([name, spec]) => {
  const png = encode(spec);
  try {
    const { width, height, data } = decodePng(png);
    return { name, png: png.toString('base64'), width, height, rgba: Buffer.from(data).toString('base64') };
  } catch {
    return { name, png: png.toString('base64'), error: true };
  }
});

process.stdout.write(JSON.stringify({ generator: 'tests/oracle/p1/gen-png.mjs', cases }, null, 2) + '\n');
