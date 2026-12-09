#!/usr/bin/env node
import { homedir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { installUserHook, uninstallUserHook } from '../src/hook-installer.mjs';
import { discoverSkins, extractWebmFrames, isSkinSelection } from '../src/frames.mjs';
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
  --scale <auto|1x–6x>              Set sprite scale for this session (1–6 accepted)
  --lang <ko|en|ja|zh|zh-TW>               Select UI & quote language (default: ko)
  --name <name>                      Set/clear player name ("" to clear)
  --skin <auto|default|id>           Select outfit for this session
  --no-mouse                         Disable mouse reporting for this session
  --mouse                            Enable mouse reporting for this session
  --always-show                      Show character even without Antigravity
  --install-hook                     Install user hook and exit
  --uninstall-hook                   Remove user hook and exit
  --extract-frames                   Extract/refresh 24fps WebM frames and exit
  -h, --help                         Show this help

Keybindings inside TUI:
  Alt+A      Toggle Kitty Graphics / Unicode Truecolor half-block
  s / 0–6    Cycle scale / select fit or 1x–6x (cropped)
  h          Toggle character visibility
  p / Space  Pet Gemini-chan
  t          Poke while working
  f          Feed tokens snack
  w / e      Switch toy / play with toy
  u / g      Cycle Quota pool / refresh Quota
  m          Open pose picker (hjkl move, i/a search)
  ] / [      Pin next / previous pose
  a          Resume Auto mode
  n          Set player name
  l          Cycle language (KO / EN / JA / ZH / ZH-TW)
  o / O      Cycle outfit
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
/** @type {string | undefined} */
let language;
/** @type {string | undefined} */
let playerName;
/** @type {string | undefined} */
let skin;
/** @type {boolean | undefined} */
let mouse;
let extractOnly = false;
let alwaysShow = false;
/** @type {'install' | 'uninstall' | null} */
let hookAction = null;

for (let i = 0; i < args.length; i++) {
  const arg = args[i];
  if (arg === '-h' || arg === '--help') {
    printHelp();
    process.exit(0);
  } else if (arg === '--no-mouse' || arg === '--mouse') {
    mouse = arg === '--mouse';
  } else if (arg === '--always-show') {
    alwaysShow = true;
  } else if (arg === '--install-hook' || arg === '--uninstall-hook') {
    hookAction = arg === '--install-hook' ? 'install' : 'uninstall';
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
    if (!value || !/^(?:auto|[1-6]x?)$/i.test(value.trim())) {
      process.stderr.write(`Invalid value for --scale: ${value ?? ''}\n`);
      process.exit(2);
    }
    scale = normalizeScale(value);
  } else if (arg === '--lang' && args[i + 1]) {
    language = args[++i];
  } else if (arg.startsWith('--lang=')) {
    language = arg.slice('--lang='.length);
  } else if (arg === '--skin' || arg.startsWith('--skin=')) {
    skin = arg === '--skin' ? args[++i] : arg.slice('--skin='.length);
    const paths = getPaths();
    if (!isSkinSelection(skin) || (skin !== 'auto' && skin !== 'default' && !discoverSkins(paths).has(skin))) {
      process.stderr.write(`Invalid value for --skin: ${skin ?? ''}\n`);
      process.exit(2);
    }
  } else if (arg === '--name' && i + 1 < args.length) {
    playerName = args[++i];
  } else if (arg.startsWith('--name=')) {
    playerName = arg.slice('--name='.length);
  } else {
    process.stderr.write(`Unknown option: ${arg}\n`);
    process.exit(2);
  }
}

if (hookAction) {
  const hooksPath = join(homedir(), '.gemini', 'config', 'hooks.json');
  if (hookAction === 'install') installUserHook({ hooksPath, hookScriptPath: resolve(fileURLToPath(new URL('./tui-hook.mjs', import.meta.url))), nodePath: process.execPath });
  else uninstallUserHook({ hooksPath });
  process.stdout.write(`User hook ${hookAction === 'install' ? 'installed' : 'removed'}.\n`);
  process.exit(0);
}

if (extractOnly) {
  const { pluginDir, frameCacheDir, skinPacksDir } = getPaths();
  const res = extractWebmFrames({
    pluginDir,
    cacheDir: frameCacheDir,
    skinPacksDir,
    force: true,
    /** @type {(index: number, total: number, id: string, frames: number) => void} */
    onProgress: (index, total, id, frames) => {
      process.stdout.write(`[${index}/${total}] ${id}: ${frames} frames\n`);
    }
  });
  process.stdout.write(`Extracted ${res.length} actions into ${frameCacheDir}\n`);
  process.exit(0);
}

await runTui({ renderer, scale, language, playerName, skin, mouse, alwaysShow });
