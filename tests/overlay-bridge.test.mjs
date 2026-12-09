import test from 'node:test';
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { PassThrough } from 'node:stream';
import { getPaths, writeJsonAtomic } from '../src/paths.mjs';
import { createOverlayBridge, validateOverlayPatch } from '../src/overlay-bridge.mjs';
import { isPidAlive, readOverlayPid } from '../bin/gemini-chan-overlay.mjs';

function fixture() {
  const dir = mkdtempSync(join(tmpdir(),'gchan-overlay-'));
  return {dir, paths:{...getPaths(),runtimeDir:dir,hookStatePath:join(dir,'state.json'),hookHintPath:join(dir,'hint.json'),telemetryPath:join(dir,'telemetry.json'),tuiConfigPath:join(dir,'tui.json'),overlayConfigPath:join(dir,'overlay.json'),overlayPidPath:join(dir,'overlay.pid'),customQuotesPath:join(dir,'quotes.json'),quotaSnapshotPath:join(dir,'quota.json'),frameCacheDir:join(dir,'frames')}};
}

test('bridge validates config, emits snapshots and handles commands without losing saved overrides', async () => {
  const {dir, paths} = fixture();
  const input = new PassThrough(); const output = new PassThrough();
  /** @type {any[]} */
  const messages = [];
  let buf = '';
  output.on('data', chunk => { buf += chunk; let end; while ((end=buf.indexOf('\n')) >= 0) { messages.push(JSON.parse(buf.slice(0,end))); buf=buf.slice(end+1); } });
  try {
    writeJsonAtomic(paths.overlayConfigPath,{size:900,anchor:'invalid',showCtx:false,marginX:-4,showQuota:false,futureSetting:'preserved'});
    let quit = false;
    const bridge = await createOverlayBridge({input,output,paths,engineOptions:{enableQuotaPolling:false,presenceDetector:()=>false},overlayOverrides:{size:160,alwaysShow:true},onQuit:()=>{quit=true;}});
    assert.equal(bridge.getOverlayConfig().size,160);
    assert.equal(bridge.getOverlayConfig().anchor,'bottom-right');
    assert.equal(bridge.getOverlayConfig().marginX,0);
    bridge.start();
    assert.equal(messages[0].type,'snapshot');
    assert.equal(messages[0].characterVisible,true);
    assert.equal(messages[0].antigravityRunning,false);
    assert.equal(messages[0].visibilityOverride,'shown');
    assert.ok(messages[0].labels.pet);
    input.write('{"type":"set_visibility","mode":"hide"}\n');
    assert.equal(messages.at(-1).characterVisible,false);
    input.write('{"type":"set_visibility","mode":"show"}\n');
    assert.equal(messages.at(-1).characterVisible,true);
    bridge.handleCommand({type:'set_visibility',mode:'toggle'});
    assert.equal(messages.at(-1).characterVisible,false);
    bridge.handleCommand({type:'action',name:'pet'});
    assert.equal(messages.at(-1).config.petCount,1);
    bridge.handleCommand({type:'set_config',patch:{size:80,marginY:-12,showBubble:false,anchor:'top-left',layer:'bad'}});
    const saved = JSON.parse(readFileSync(paths.overlayConfigPath,'utf8'));
    assert.equal(saved.size,120); assert.equal(saved.marginY,0); assert.equal(saved.showCtx,false); assert.equal(saved.showQuota,false); assert.equal(saved.layer,'top'); assert.equal(saved.futureSetting,'preserved');
    assert.equal(bridge.getOverlayConfig().size,120);
    assert.deepEqual(validateOverlayPatch({size:NaN,marginX:Infinity,layer:'bad',showCtx:'yes'}),{});
    bridge.handleCommand({type:'quit'}); assert.equal(quit,true);
  } finally { input.destroy(); output.destroy(); rmSync(dir,{recursive:true,force:true}); }
});

test('overlay positions validate independently and reset cleanly', async () => {
  assert.deepEqual(validateOverlayPatch({ctxPos:{marginX:-1.4,marginY:12.6},quotaPos:{marginX:3.2,marginY:4.8},ctxReadout:'tokens'}), {ctxPos:{marginX:0,marginY:13},quotaPos:{marginX:3,marginY:5},ctxReadout:'tokens'});
  assert.deepEqual(validateOverlayPatch({ctxPos:null,quotaPos:null,ctxReadout:'percent'}), {ctxPos:null,quotaPos:null,ctxReadout:'percent'});
  assert.deepEqual(validateOverlayPatch({ctxPos:{marginX:Infinity,marginY:1},quotaPos:[],ctxReadout:'bad'}), {});
  const {dir, paths} = fixture();
  const input = new PassThrough(); const output = new PassThrough();
  try {
    const bridge = await createOverlayBridge({input,output,paths,engineOptions:{enableQuotaPolling:false},overlayOverrides:{ctxPos:{marginX:77,marginY:88},quotaPos:{marginX:12,marginY:13},marginX:90}});
    bridge.handleCommand({type:'set_config',patch:{ctxReadout:'tokens',showQuota:false}});
    bridge.handleCommand({type:'reset_positions'});
    assert.deepEqual([bridge.getOverlayConfig().marginX,bridge.getOverlayConfig().marginY,bridge.getOverlayConfig().ctxPos,bridge.getOverlayConfig().quotaPos],[24,24,null,null]);
    const saved = JSON.parse(readFileSync(paths.overlayConfigPath,'utf8'));
    assert.equal(saved.ctxReadout,'tokens'); assert.equal(saved.showQuota,false); assert.equal(saved.ctxPos,null); assert.equal(saved.quotaPos,null);
    bridge.stop();
  } finally { input.destroy(); output.destroy(); rmSync(dir,{recursive:true,force:true}); }
});

test('bridge menu commands update state and localized metadata', async () => {
  const {dir, paths} = fixture();
  const input = new PassThrough(); const output = new PassThrough();
  /** @type {any[]} */
  const messages = [];
  let buffer = '';
  output.on('data', chunk => { buffer += chunk; let end; while ((end=buffer.indexOf('\n')) >= 0) { messages.push(JSON.parse(buffer.slice(0,end))); buffer=buffer.slice(end+1); } });
  try {
    const bridge = await createOverlayBridge({input,output,paths,engineOptions:{enableQuotaPolling:false,presenceDetector:()=>false}});
    bridge.start();
    assert.equal(messages.at(-1).logoPath,join(paths.pluginDir,'assets','logo.png'));
    assert.ok(messages.at(-1).actions.some((/** @type {any} */ action)=>action.id === 'idle' && action.label && typeof action.oneShot === 'boolean'));
    assert.ok(messages.at(-1).labels['anchor.top-left']);
    for (const language of ['en','ja','zh','ko']) {
      bridge.handleCommand({type:'set_language',language});
      assert.equal(messages.at(-1).config.language,language);
      assert.ok(messages.at(-1).labels.ctxCardTitle);
      assert.notEqual(messages.at(-1).labels.ctxCardTitle,'overlay.ctxCardTitle');
    }
    bridge.handleCommand({type:'select_pose',poseId:'idle'});
    assert.equal(messages.at(-1).config.pinned,'idle');
    bridge.handleCommand({type:'select_pose',poseId:null});
    assert.equal(messages.at(-1).config.autoMode,true);
    bridge.handleCommand({type:'set_quota_pool',poolId:'gemini:weekly'});
    assert.equal(JSON.parse(readFileSync(paths.tuiConfigPath,'utf8')).quotaSelection,'gemini:weekly');
    bridge.handleCommand({type:'cycle_quota_pool',delta:1});
    assert.equal(JSON.parse(readFileSync(paths.tuiConfigPath,'utf8')).quotaSelection,'gemini:5h');
    bridge.handleCommand({type:'cycle_quota_pool',delta:-1});
    assert.equal(JSON.parse(readFileSync(paths.tuiConfigPath,'utf8')).quotaSelection,'gemini:weekly');
    bridge.handleCommand({type:'set_toy',kind:'yarn'}); assert.equal(messages.at(-1).toy.kind,'yarn');
    bridge.handleCommand({type:'set_toy',kind:null}); assert.equal(messages.at(-1).toy.kind,null);
    bridge.handleCommand({type:'set_config',patch:{alwaysShow:true}}); assert.equal(messages.at(-1).characterVisible,true);
    bridge.handleCommand({type:'set_config',patch:{alwaysShow:false}}); assert.equal(messages.at(-1).characterVisible,false);
    bridge.handleCommand({type:'set_always_show',enabled:true}); assert.equal(messages.at(-1).characterVisible,true);
    bridge.handleCommand({type:'set_always_show',enabled:false}); assert.equal(messages.at(-1).characterVisible,false);
    bridge.handleCommand({type:'pop_bubble'}); assert.equal(messages.at(-1).bubble,null);
    bridge.stop();
  } finally { input.destroy(); output.destroy(); rmSync(dir,{recursive:true,force:true}); }
});

test('headless Cairo rendering records interactive regions', t => {
  const check = spawnSync('python3',['-c',"from ctypes import CDLL; CDLL('libgtk4-layer-shell.so.0'); import gi, cairo; gi.require_version('Gtk','4.0'); gi.require_version('Gtk4LayerShell','1.0'); gi.require_foreign('cairo')"],{encoding:'utf8'});
  if (check.status !== 0) { t.skip('GTK4 layer shell and PyGObject Cairo bindings not installed'); return; }
  const result = spawnSync('python3',['-B','tests/overlay-headless.py'],{encoding:'utf8'});
  assert.equal(result.status,0,result.stderr);
});

test('overlay CLI help and stale/live remote signaling', {timeout:10000}, async () => {
  const {dir,paths} = fixture();
  const env = {...process.env,GEMINI_CHAN_DATA_DIR:dir,WAYLAND_DISPLAY:''};
  try {
    const help = spawnSync(process.execPath,['bin/gemini-chan-overlay.mjs','--help'],{env,encoding:'utf8'});
    assert.equal(help.status,0); assert.match(help.stdout,/--toggle/); assert.match(help.stdout,/COSMIC/);
    writeFileSync(paths.overlayPidPath,'99999999\n');
    assert.equal(spawnSync(process.execPath,['bin/gemini-chan-overlay.mjs','--toggle'],{env,encoding:'utf8'}).status,1);
    const child = spawn(process.execPath,['-e',"process.on('SIGUSR1',()=>console.log('toggle')); process.on('SIGUSR2',()=>console.log('visibility')); process.on('SIGTERM',()=>process.exit()); console.log('ready'); setInterval(()=>{},1000)"],{stdio:['ignore','pipe','pipe']});
    try {
      await new Promise(resolve=>child.stdout.once('data',resolve));
      assert.ok(child.pid); writeFileSync(paths.overlayPidPath,`${child.pid}\n`);
      assert.equal(readOverlayPid(paths.overlayPidPath),child.pid); assert.equal(isPidAlive(child.pid),true);
      let got = new Promise(resolve=>child.stdout.once('data',resolve));
      assert.equal(spawnSync(process.execPath,['bin/gemini-chan-overlay.mjs','--toggle'],{env,encoding:'utf8'}).status,0);
      assert.match(String(await got),/toggle/);
      got = new Promise(resolve=>child.stdout.once('data',resolve));
      assert.equal(spawnSync(process.execPath,['bin/gemini-chan-overlay.mjs','--hide'],{env,encoding:'utf8'}).status,0);
      assert.match(String(await got),/visibility/);
      assert.equal(JSON.parse(readFileSync(join(dir,'overlay-signal.json'),'utf8')).mode,'hide');
    } finally { child.kill('SIGTERM'); await new Promise(resolve=>child.once('exit',resolve)); }
  } finally { rmSync(dir,{recursive:true,force:true}); }
});

test('bridge handles grab_start and grab_end for dangling and pout_turn', async () => {
  const {dir, paths} = fixture();
  const input = new PassThrough(); const output = new PassThrough();
  /** @type {any[]} */
  const messages = [];
  let buf = '';
  output.on('data', chunk => { buf += chunk; let end; while ((end=buf.indexOf('\n')) >= 0) { messages.push(JSON.parse(buf.slice(0,end))); buf=buf.slice(end+1); } });
  try {
    const bridge = await createOverlayBridge({input,output,paths,engineOptions:{enableQuotaPolling:false,presenceDetector:()=>true},overlayOverrides:{alwaysShow:true}});
    bridge.start();
    bridge.handleCommand({type:'grab_start'});
    assert.equal(messages.at(-1).pose, 'dangling');
    bridge.handleCommand({type:'grab_end'});
    assert.equal(messages.at(-1).pose, 'pout_turn');
    bridge.stop();
  } finally { input.destroy(); output.destroy(); rmSync(dir,{recursive:true,force:true}); }
});

test('overlay CLI runs when invoked via a symlink', () => {
  const dir = mkdtempSync(join(tmpdir(),'gchan-overlay-link-'));
  try {
    const linkPath = join(dir, 'gemini-chan-overlay');
    symlinkSync(resolve('bin/gemini-chan-overlay.mjs'), linkPath);
    const res = spawnSync(process.execPath, [linkPath, '--help'], { encoding: 'utf8' });
    assert.equal(res.status, 0);
    assert.match(res.stdout, /Usage: gemini-chan-overlay/);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
