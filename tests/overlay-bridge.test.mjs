import test from 'node:test';
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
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

test('headless Cairo rendering records interactive regions', t => {
  const check = spawnSync('python3',['-c',"from ctypes import CDLL; CDLL('libgtk4-layer-shell.so.0'); import gi, cairo; gi.require_version('Gtk','4.0'); gi.require_version('Gtk4LayerShell','1.0'); gi.require_foreign('cairo')"],{encoding:'utf8'});
  if (check.status !== 0) { t.skip('GTK4 layer shell and PyGObject Cairo bindings not installed'); return; }
  const result = spawnSync('python3',['tests/overlay-headless.py'],{encoding:'utf8'});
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
