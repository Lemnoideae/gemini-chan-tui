#!/usr/bin/env node
import { extractWebmFrames } from '../src/frames.mjs';
import { getPaths } from '../src/paths.mjs';
import { runTui } from '../src/tui.mjs';
import { normalizeScale } from '../src/sprite-geometry.mjs';

function printHelp() {
  process.stdout.write(
`gemini-chan-tui — Terminal UI companion for gemini-chan-antigravity-pet

Usage:
  gemini-chan-tui [options]

Options:
  --renderer <auto|kitty|halfblock>  Select sprite renderer (default: auto)
  --scale <auto|1x|2x|3x|4x>       Set sprite scale for this session (1–4 accepted)
  --fixed-scale                     Keep integer scale and crop to pane
  --no-fixed-scale                  Allow integer scale to shrink to fit
  --lang <ko|en|ja|zh>               Select UI & quote language (default: ko)
  --name <name>                      Set/clear player name ("" to clear)
  --no-mouse                         Disable mouse reporting for this session
  --mouse                            Enable mouse reporting for this session
  --extract-frames                   Extract/refresh 24fps WebM frames and exit
  -h, --help                         Show this help

Keybindings inside TUI:
  Alt+A      Toggle Kitty Graphics / Unicode Truecolor half-block
  s / 0–4    Cycle scale / select fit or 1x–4x
  z          Toggle fixed integer scale
  p / Space  Pet Gemini-chan
  t          Poke while working
  f          Feed tokens snack
  m          Open pose picker (hjkl move, i/a search)
  ] / [      Pin next / previous pose
  a          Resume Auto mode
  n          Set player name
  l          Cycle language (KO / EN / JA / ZH)
  b          Toggle speech bubbles
  x          Toggle mouse (drag to copy)
  ?          Toggle help overlay
  q / Ctrl+C Quit
`
  );
}

const args = process.argv.slice(2);
/** @type {string | undefined} */
let renderer;
/** @type {import('../src/types.d.ts').ScaleMode | undefined} */
let scale;
/** @type {boolean | undefined} */
let fixedScale;
/** @type {string | undefined} */
let language;
/** @type {string | undefined} */
let playerName;
/** @type {boolean | undefined} */
let mouse;
let extractOnly = false;

for (let i = 0; i < args.length; i++) {
  const arg = args[i];
  if (arg === '-h' || arg === '--help') {
    printHelp();
    process.exit(0);
  } else if (arg === '--no-mouse' || arg === '--mouse') {
    mouse = arg === '--mouse';
  } else if (arg === '--fixed-scale' || arg === '--no-fixed-scale') {
    fixedScale = arg === '--fixed-scale';
  } else if (arg === '--extract-frames') {
    extractOnly = true;
  } else if (arg === '--renderer' && args[i + 1]) {
    renderer = args[++i];
    if (renderer === 'auto') renderer = undefined;
  } else if (arg.startsWith('--renderer=')) {
    const val = arg.slice('--renderer='.length);
    renderer = val === 'auto' ? undefined : val;
  } else if (arg === '--scale' || arg.startsWith('--scale=')) {
    const value = arg === '--scale' ? args[++i] : arg.slice('--scale='.length);
    if (!value || !/^(?:auto|[1-4]x?)$/i.test(value.trim())) {
      process.stderr.write(`Invalid value for --scale: ${value ?? ''}\n`);
      process.exit(2);
    }
    scale = normalizeScale(value);
  } else if (arg === '--lang' && args[i + 1]) {
    language = args[++i];
  } else if (arg.startsWith('--lang=')) {
    language = arg.slice('--lang='.length);
  } else if (arg === '--name' && i + 1 < args.length) {
    playerName = args[++i];
  } else if (arg.startsWith('--name=')) {
    playerName = arg.slice('--name='.length);
  } else {
    process.stderr.write(`Unknown option: ${arg}\n`);
    process.exit(2);
  }
}

if (extractOnly) {
  const { pluginDir, frameCacheDir } = getPaths();
  const res = extractWebmFrames({
    pluginDir,
    cacheDir: frameCacheDir,
    force: true,
    /** @type {(index: number, total: number, id: string, frames: number) => void} */
    onProgress: (index, total, id, frames) => {
      process.stdout.write(`[${index}/${total}] ${id}: ${frames} frames\n`);
    }
  });
  process.stdout.write(`Extracted ${res.length} actions into ${frameCacheDir}\n`);
  process.exit(0);
}

await runTui({ renderer, scale, fixedScale, language, playerName, mouse });
