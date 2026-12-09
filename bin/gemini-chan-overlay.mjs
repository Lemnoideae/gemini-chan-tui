#!/usr/bin/env node
import { spawn, spawnSync } from 'node:child_process';
import { linkSync, mkdirSync, readFileSync, realpathSync, unlinkSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { getPaths, readJson, writeJsonAtomic } from '../src/paths.mjs';
import { createOverlayBridge } from '../src/overlay-bridge.mjs';
import { discoverSkins, isSkinSelection } from '../src/frames.mjs';

/** @param {number} pid */
export function isPidAlive(pid) {
  if (!Number.isSafeInteger(pid) || pid <= 1) return false;
  try { process.kill(pid, 0); return true; } catch (error) { return /** @type {NodeJS.ErrnoException} */ (error).code === 'EPERM'; }
}
/** @param {string} path */
export function readOverlayPid(path) {
  try { const text = readFileSync(path,'utf8').trim(); return /^\d+$/.test(text) ? Number(text) : 0; } catch { return 0; }
}
/** @param {string} path @param {number} expected */
function removeOwnedPid(path, expected) { if (readOverlayPid(path) === expected) { try { unlinkSync(path); } catch {} } }
function printHelp() {
  console.log(`gemini-chan-overlay — Wayland floating companion

Usage: gemini-chan-overlay [options]
  --size <120..480>          Sprite size in pixels
  --anchor <bottom-right|bottom-left|top-right|top-left>
  --margin-x <px> --margin-y <px>  Distance from anchored edges
  --layer <top|overlay>      Wayland layer
  --shadow <off|soft|medium|strong>  Drop shadow strength (default: medium)
  --no-bubble --no-ctx --no-quota  Hide overlay components
  --ctx-ring <always|click|hidden>  Context ring display mode
  --quota-ring <always|click|hidden>  Quota ring display mode
  --always-show              Show even when Antigravity is absent
  --lang <ko|en|ja|zh|zh-TW> --name <name>
  --skin <auto|default|id>  Select outfit for this session
  --toggle | --show | --hide | --quit  Control the running overlay
  -h, --help                 Show this help

Tray: click to show/hide; right-click for the full settings menu.
Mouse: left-click character to pet, CTX/Quota to toggle details, bubble to pop.
Drag character or rings independently. Middle-click: feed character, toggle
bubble or CTX readout, refresh Quota. Scroll: resize character or cycle Quota.
Right-click character or rings for the menu.
Tip: bind gemini-chan-overlay --toggle to a COSMIC global shortcut.`);
}

/** @param {string[]} args */
async function main(args) {
  /** @type {import('../src/types.d.ts').OverlayConfig & {language?: string, playerName?: string}} */
  const options = {};
  /** @type {string | null} */
  let remote = null;
  /** @type {string | undefined} */
  let skin;
  for (let i=0;i<args.length;i++) {
    const arg = args[i];
    if (arg === '--help' || arg === '-h') { printHelp(); return; }
    if (['--toggle','--show','--hide','--quit'].includes(arg)) { if (remote) throw new Error('Choose one remote command'); remote = arg; continue; }
    if (arg === '--always-show') { options.alwaysShow = true; continue; }
    if (arg === '--no-bubble') { options.showBubble = false; continue; }
    if (arg === '--no-ctx') { options.showCtx = false; options.ctxRingDisplay = 'hidden'; continue; }
    if (arg === '--no-quota') { options.showQuota = false; options.quotaRingDisplay = 'hidden'; continue; }
    if (!['--size','--anchor','--margin-x','--margin-y','--layer','--shadow','--lang','--name','--skin','--ctx-ring','--quota-ring'].includes(arg) || i+1 >= args.length) throw new Error(`Invalid option: ${arg}`);
    const value = args[++i];
    if (arg === '--size' || arg === '--margin-x' || arg === '--margin-y') {
      if (!(arg === '--size' ? /^\d+$/ : /^-?\d+$/).test(value)) throw new Error(`Invalid value for ${arg}`);
      const n = Number(value);
      if (!Number.isSafeInteger(n) || (arg === '--size' && (n < 120 || n > 480))) throw new Error(`Invalid value for ${arg}`);
      if (arg === '--size') options.size = n; else if (arg === '--margin-x') options.marginX = n; else options.marginY = n;
    } else if (arg === '--anchor') {
      if (!['bottom-right','bottom-left','top-right','top-left'].includes(value)) throw new Error('Invalid anchor');
      options.anchor = /** @type {import('../src/types.d.ts').OverlayConfig['anchor']} */ (value);
    } else if (arg === '--layer') {
      if (value !== 'top' && value !== 'overlay') throw new Error('Invalid layer'); options.layer = value;
    } else if (arg === '--shadow') {
      if (!['off','soft','medium','strong'].includes(value)) throw new Error('Invalid shadow'); options.shadow = /** @type {import('../src/types.d.ts').OverlayShadow} */ (value);
    } else if (arg === '--ctx-ring' || arg === '--quota-ring') {
      if (value !== 'always' && value !== 'click' && value !== 'hidden') throw new Error('Invalid option: ' + arg);
      if (arg === '--ctx-ring') { options.ctxRingDisplay = value; options.showCtx = value !== 'hidden'; }
      else { options.quotaRingDisplay = value; options.showQuota = value !== 'hidden'; }
    } else if (arg === '--lang') {
      if (!['ko','en','ja','zh','zh-TW'].includes(value)) throw new Error('Invalid language'); options.language = value;
    } else if (arg === '--skin') {
      const paths = getPaths();
      if (!isSkinSelection(value) || (value !== 'auto' && value !== 'default' && !discoverSkins(paths).has(value))) throw new Error('Invalid skin');
      skin = value;
    } else options.playerName = value;
  }
  const paths = getPaths();
  const signalPath = join(paths.runtimeDir,'overlay-signal.json');
  const pid = readOverlayPid(paths.overlayPidPath);
  if (remote) {
    if (!isPidAlive(pid)) { removeOwnedPid(paths.overlayPidPath,pid); throw new Error('Overlay is not running'); }
    if (remote === '--show' || remote === '--hide') writeJsonAtomic(signalPath,{mode:remote.slice(2),ts:Date.now()});
    let signal = /** @type {NodeJS.Signals} */ ('SIGUSR2');
    if (remote === '--toggle') signal = 'SIGUSR1';
    else if (remote === '--quit') signal = 'SIGTERM';
    process.kill(pid, signal);
    if (remote === '--quit') {
      for (let i=0;i<20 && isPidAlive(pid);i++) await new Promise(r=>setTimeout(r,50));
      if (!isPidAlive(pid)) removeOwnedPid(paths.overlayPidPath,pid);
    }
    console.log(`Overlay ${remote.slice(2)} requested.`); return;
  }
  if (!process.env.WAYLAND_DISPLAY) throw new Error('WAYLAND_DISPLAY is not set; a Wayland session is required');
  const overlayEnv = { ...process.env, GSK_RENDERER: process.env.GSK_RENDERER || 'cairo' };
  const probe = spawnSync('python3',['-c',"from ctypes import CDLL; CDLL('libgtk4-layer-shell.so.0'); import gi; gi.require_version('Gtk','4.0'); gi.require_version('Gtk4LayerShell','1.0'); gi.require_foreign('cairo'); import cairo; from gi.repository import Gtk, Gtk4LayerShell; Gtk.init(); assert Gtk4LayerShell.is_supported()"],{encoding:'utf8',env:overlayEnv});
  if (probe.status !== 0) throw new Error('GTK4 layer shell unavailable. Install gtk4, gtk4-layer-shell, python3-gobject and python3-cairo; use a compatible Wayland compositor.');
  if (isPidAlive(pid)) throw new Error(`Overlay already running (PID ${pid})`);
  removeOwnedPid(paths.overlayPidPath,pid);
  mkdirSync(dirname(paths.overlayPidPath),{recursive:true,mode:0o700});
  const tempPid = `${paths.overlayPidPath}.${process.pid}.${Math.random().toString(36).slice(2)}.tmp`;
  try {
    writeFileSync(tempPid, `${process.pid}\n`, {mode:0o600,flag:'wx'});
    linkSync(tempPid, paths.overlayPidPath);
  } finally {
    try { unlinkSync(tempPid); } catch {}
  }
  /** @type {import('node:child_process').ChildProcessWithoutNullStreams | null} */
  let child = null;
  /** @type {Awaited<ReturnType<typeof createOverlayBridge>> | null} */
  let bridge = null;
  let closing = false;
  function shutdown() {
    if (closing) return; closing = true;
    bridge?.stop(); child?.kill('SIGTERM'); removeOwnedPid(paths.overlayPidPath,process.pid);
  }
  process.once('exit',shutdown);
  try {
    child = spawn('python3',['-B',fileURLToPath(new URL('../overlay/wayland_overlay.py',import.meta.url))],{stdio:['pipe','pipe','pipe'],env:overlayEnv});
    child.stderr.pipe(process.stderr);
    child.stdin.on('error', error => { if (!closing) { console.error(error.message); process.exitCode = 1; shutdown(); } });
    child.once('error', error => { console.error(error.message); process.exitCode = 1; shutdown(); });
    child.once('exit', code => { if (!closing && code !== 0) process.exitCode = code || 1; shutdown(); });
    bridge = await createOverlayBridge({input:child.stdout,output:child.stdin,paths,engineOptions:{skin},overlayOverrides:options,onQuit:shutdown});
    if (closing) { bridge.stop(); return; }
    process.on('SIGUSR1',()=>bridge?.setVisibility('toggle'));
    process.on('SIGUSR2',()=>{
      const message = /** @type {{mode?: string} | null} */ (readJson(signalPath));
      try { unlinkSync(signalPath); } catch {}
      bridge?.setVisibility(message?.mode === 'hide' ? 'hide' : 'show');
    });
    process.on('SIGINT',shutdown); process.on('SIGTERM',shutdown);
    bridge.start();
  } catch (error) { shutdown(); throw error; }
}
function isMainEntry() {
  if (!process.argv[1]) return false;
  try { return realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url)); }
  catch { return resolve(process.argv[1]) === fileURLToPath(import.meta.url); }
}
if (isMainEntry()) main(process.argv.slice(2)).catch(error => { console.error(error.message); process.exitCode = /Invalid (?:skin|option)/.test(error.message) ? 2 : 1; });
