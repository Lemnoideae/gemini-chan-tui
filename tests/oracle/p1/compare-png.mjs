#!/usr/bin/env node
// Compares Rust PNG decoding with `decodePng` (src/png.mjs) on real files (Rust P1 WP-F oracle).
//
//   node tests/oracle/p1/compare-png.mjs <list.json>
//
// The list holds `{ png, width, height, rgba }` (Rust output, `rgba` is a path to the raw bytes)
// or `{ png, error: true }`. Prints `{ compared, mismatches }` as JSON; mismatches name the PNGs.

import { readFileSync } from 'node:fs';
import { decodePng } from '../../../src/png.mjs';

/** @type {{ png: string, width?: number, height?: number, rgba?: string, error?: boolean }[]} */
const list = JSON.parse(readFileSync(process.argv[2] ?? '', 'utf8'));
const mismatches = [];
for (const item of list) {
  let expected;
  try {
    expected = decodePng(readFileSync(item.png));
  } catch {
    expected = undefined;
  }
  const same = expected === undefined
    ? item.error === true
    : !item.error && item.width === expected.width && item.height === expected.height &&
      Buffer.from(expected.data).equals(readFileSync(item.rgba ?? ''));
  if (!same) mismatches.push(item.png);
}
process.stdout.write(JSON.stringify({ compared: list.length, mismatches }) + '\n');
